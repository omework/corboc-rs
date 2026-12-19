#![cfg(unix)]
use std::{path::PathBuf, process::Command, sync::OnceLock};
fn executable() -> &'static PathBuf {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = std::env::temp_dir().join(format!("corbo-native-runtime-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("runtime-tests");
        let compile = |sdk: Option<&std::path::Path>| {
            let mut command = Command::new(std::env::var_os("CXX").unwrap_or_else(|| "c++".into()));
            command
                .args([
                    "-std=c++17",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-pthread",
                    "-I",
                ])
                .arg(root.join("stdlib/native/runtime/include"))
                .args([
                    "stdlib/native/runtime/src/platform.cpp",
                    "stdlib/native/runtime/src/memory.cpp",
                    "stdlib/native/runtime/src/async.cpp",
                    "stdlib/native/runtime/tests/runtime.cpp",
                ])
                .arg("-o")
                .arg(&exe)
                .current_dir(&root);
            if let Some(sdk) = sdk {
                command.arg("-isysroot").arg(sdk);
            }
            command
                .output()
                .expect("C++17 compiler required for native runtime tests (set CXX)")
        };
        let output = compile(None);
        #[cfg(target_os = "macos")]
        let mut output = output;
        // Some developer machines have a newer default SDK than their installed
        // Apple linker understands. Honor explicit SDKROOT; otherwise retry only
        // this known SDK-format error with another installed SDK, never code errors.
        #[cfg(target_os = "macos")]
        if !output.status.success()
            && std::env::var_os("SDKROOT").is_none()
            && String::from_utf8_lossy(&output.stderr).contains("unknown architecture")
            && String::from_utf8_lossy(&output.stderr).contains("tapi")
        {
            let sdk = Command::new("xcrun")
                .arg("--show-sdk-path")
                .output()
                .unwrap();
            let sdk = PathBuf::from(String::from_utf8(sdk.stdout).unwrap().trim());
            let mut candidates = std::fs::read_dir(sdk.parent().unwrap())
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("MacOSX")
                        && p.extension().is_some_and(|s| s == "sdk")
                        && p != &sdk
                })
                .collect::<Vec<_>>();
            candidates.sort();
            candidates.reverse();
            for sdk in candidates {
                output = compile(Some(&sdk));
                if output.status.success() {
                    break;
                }
            }
        }
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        exe
    })
}
fn run(args: &[&str]) -> std::process::Output {
    use std::{
        process::Stdio,
        time::{Duration, Instant},
    };
    let mut child = Command::new(executable())
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!(
                "native runtime timed out: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}
#[test]
fn native_memory_and_async_contracts() {
    let output = run(&[]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("native runtime tests passed"));
}
#[test]
fn invalid_memory_and_task_operations_fail_in_isolated_processes() {
    use std::os::unix::process::ExitStatusExt;
    for scenario in [
        "bounds",
        "overflow",
        "capacity",
        "alignment",
        "widen",
        "stale",
        "foreign",
        "live-reset",
        "mark-order",
        "pin",
        "send",
        "double-drop",
        "live-shutdown",
        "late-scheduler",
        "position-no-growth",
        "position-import-no-growth",
        "position-capacity",
        "position-overflow",
        "position-alignment",
        "position-offset",
        "position-limit",
        "position-shrink-limit",
        "position-revoked",
        "position-descriptor-stale",
        "position-foreign",
        "position-nonadjacent",
        "position-foreign-prepared",
        "position-duplicate",
        "position-empty",
        "position-stale",
        "position-static",
        "abi",
    ] {
        let output = run(&["--fatal", scenario]);
        assert!(
            output.status.signal().is_some(),
            "{scenario}: {:?}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("corbo runtime:"),
            "{scenario}"
        );
    }
    let output = run(&["--fatal", "guard"]);
    assert!(
        matches!(output.status.signal(), Some(10 | 11 | 7)),
        "{:?}",
        output.status
    );
}
#[test]
fn native_storage_transitions_match_the_shared_numeric_model() {
    use corboc_rs::memory::CursorModel;
    let output = run(&["--trace"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let mut lines = text.lines();
    let page: u64 = lines
        .next()
        .unwrap()
        .strip_prefix("page ")
        .unwrap()
        .parse()
        .unwrap();
    let actual = lines
        .map(|line| {
            let v = line
                .split_whitespace()
                .map(|n| n.parse::<u64>().unwrap())
                .collect::<Vec<_>>();
            (v[0], v[1])
        })
        .collect::<Vec<_>>();
    let mut model = CursorModel::with_page_size(1 << 24, page).unwrap();
    let mut expected = vec![];
    let mark = model.enter();
    let a = model.reserve_guarded(24, 8, 0).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    let b = model.reserve_guarded(3 * page, page, page).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    let c = model.reserve_guarded(page, page, 0).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model
        .access_address(model.bounded_address(a).unwrap(), 8, 8, 8)
        .unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model
        .access_address(model.bounded_address(c).unwrap(), 0, 1, 1)
        .unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model.release(a).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model.release(c).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model.release(b).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model.reset(mark).unwrap();
    expected.push((model.cursor, model.committed_bytes()));
    model.reclaim_pages();
    expected.push((model.cursor, model.committed_bytes()));
    assert_eq!(actual, expected);
}
