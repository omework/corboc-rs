//! Inspection-only stage output, scoped to one normal compiler invocation.
//! Loading/resuming typed checkpoints is deliberately deferred.
use std::{
    cell::RefCell,
    fmt::Debug,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
struct State {
    root: PathBuf,
    next: usize,
    entries: Vec<(String, String, Option<PathBuf>, u64)>,
    status: &'static str,
}
thread_local! { static CURRENT:RefCell<Option<State>> = const { RefCell::new(None) }; }
pub(crate) struct Session {
    previous: Option<State>,
    root: PathBuf,
}
impl Session {
    pub(crate) fn start(base: &Path) -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        fs::create_dir_all(base)?;
        let base = base.canonicalize()?;
        let root = loop {
            let root = base.join(format!(
                "compile-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => break root,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        };
        let session_root = root.clone();
        let state = State {
            root,
            next: 0,
            entries: vec![],
            status: "running",
        };
        index(&state)?;
        let previous = CURRENT.with(|slot| slot.replace(Some(state)));
        Ok(Self {
            previous,
            root: session_root,
        })
    }
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
    pub(crate) fn finish(&self, success: bool) -> io::Result<()> {
        CURRENT.with(|slot| {
            let mut slot = slot.borrow_mut();
            let state = slot.as_mut().expect("active dump session");
            state.status = if success { "complete" } else { "failed" };
            index(state)?;
            eprintln!("Stage inspection outputs: {}", state.root.display());
            Ok(())
        })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        CURRENT.with(|slot| {
            slot.replace(self.previous.take());
        });
    }
}
fn atomic(
    path: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    let result = (|| {
        let mut writer = BufWriter::with_capacity(128 * 1024, File::create(&temp)?);
        write(&mut writer)?;
        writer.flush()?;
        drop(writer);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
fn index(state: &State) -> io::Result<()> {
    atomic(&state.root.join("index.tsv"), |writer| {
        writeln!(
            writer,
            "# corboc stage inspection 1; text outputs cannot be reloaded"
        )?;
        writeln!(writer, "# status\t{}", state.status)?;
        writeln!(writer, "# file\tstage\tsource\tbytes")?;
        for (file, stage, source, bytes) in &state.entries {
            writeln!(writer, "{file}\t{stage}\t{source:?}\t{bytes}")?;
        }
        Ok(())
    })
}
pub(crate) fn write<T: Debug + ?Sized>(
    stage: &str,
    source: Option<&Path>,
    value: &T,
) -> io::Result<()> {
    write_with(stage, source, |writer| writeln!(writer, "{value:?}"))
}
pub(crate) fn text(stage: &str, source: Option<&Path>, value: &str) -> io::Result<()> {
    write_with(stage, source, |writer| writer.write_all(value.as_bytes()))
}
pub(crate) fn native(source: &Path) -> io::Result<()> {
    write_with("native", Some(source), |writer| {
        let mut input = File::open(source)?;
        writer
            .get_ref()
            .set_permissions(input.metadata()?.permissions())?;
        io::copy(&mut input, writer)?;
        Ok(())
    })
}
fn write_with(
    stage: &str,
    source: Option<&Path>,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    CURRENT.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(state) = slot.as_mut() else {
            return Ok(());
        };
        let _timing = crate::timing::Span::new(&format!("dump.{stage}"));
        let safe = stage
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' {
                    c
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let name = format!(
            "{:04}-{safe}.{}",
            state.next,
            if stage == "cpp" {
                "cpp"
            } else if stage == "native" {
                if cfg!(windows) { "exe" } else { "bin" }
            } else {
                "txt"
            }
        );
        let path = state.root.join(&name);
        atomic(&path, write)?;
        let bytes = fs::metadata(&path)?.len();
        state.next += 1;
        state
            .entries
            .push((name, stage.into(), source.map(Path::to_owned), bytes));
        index(state)
    })
}
