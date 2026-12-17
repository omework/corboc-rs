use super::*;
use crate::driver::{self, watch::Tracker};
use std::sync::atomic::{AtomicUsize, Ordering};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "corbo-package-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    fn options(&self) -> LoadOptions {
        LoadOptions {
            stdlib: None,
            cache: self.0.join("cache"),
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn manifests_match_the_reference_dialect_and_reject_ambiguous_configuration() {
    let p = Path::new("package.toml");
    let m=Manifest::parse(p,"[bin]\nname='app-run'\n[dependencies]\nhelper={ path='../lib # one' } # comment\n[package]\nname='app'\n").unwrap();
    assert_eq!(m.name, "app");
    assert_eq!(m.binary.as_deref(), Some("app-run"));
    assert_eq!(
        m.dependencies["helper"],
        Dependency::Path("../lib # one".into())
    );
    for input in [
        "",
        "[package]\nname='std'",
        "[package]\nname='bad-name'",
        "[package]\nname='app'\nname='app'",
        "[package]\nname='app'\n[package]",
        "[package]\nname='app'\n[bin]\nname='../escape'",
        "[package]\nname='app'\n[dependencies]\napp={path='.'}",
        "[package]\nname='app'\n[dependencies]\nlib={git='repo',rev='main'}",
        "[package]\nname='app'\n[dependencies]\nlib={path='repo',git='repo'}",
        "[package]\nname='app'\nversion='1'",
        "[package]\nname='app'\n[bin]\nname='..'",
    ] {
        assert!(Manifest::parse(p, input).is_err(), "{input}");
    }
}
#[test]
fn scaffold_is_exclusive_and_names_cannot_escape_the_destination() {
    let t = Temp::new();
    let root = create(&t.0, "hello").unwrap();
    let original = std::fs::read(root.join("package.toml")).unwrap();
    assert!(create(&t.0, "hello").is_err());
    assert_eq!(std::fs::read(root.join("package.toml")).unwrap(), original);
    for name in ["../escape", "bad-name", "1bad", "std", "runtime", ""] {
        assert!(create(&t.0, name).is_err());
    }
    std::fs::create_dir(t.0.join("empty")).unwrap();
    assert!(create(&t.0, "empty").is_err());
}
#[test]
fn companions_modules_and_source_locations_reuse_built_asts() {
    let t = Temp::new();
    t.write("package.toml", "[package]\nname='app'");
    t.write(
        "src/main.crb",
        "use app::math::value;fn main()i64{return value();}",
    );
    t.write("src/math/a.crb", "pub fn value()i64{return helper();}");
    t.write("src/math/b.crb", "fn helper()i64{return 42;}");
    let mut tracker = Tracker::default();
    let checked = driver::check(&t.0, &t.options(), &mut tracker).unwrap();
    assert_ne!(
        checked.loaded.program.module_id("app"),
        checked.loaded.program.module_id("")
    );
    assert!(checked.loaded.program.module_id("app::math").is_some());
    assert_eq!(
        checked.loaded.program.entry_module(),
        checked.loaded.program.module_id("app").unwrap()
    );
    assert_eq!(checked.loaded.sources.files.len(), 3);
    t.write("src/math/b.crb", "fn helper()i64{\nreturn missing;\n}");
    let error = driver::check(&t.0, &t.options(), &mut Tracker::default())
        .unwrap_err()
        .remove(0);
    assert!(error.path.ends_with("src/math/b.crb"));
    assert_eq!(error.span.line, 2);
    assert!(error.to_string().contains("return missing"));
}
#[test]
fn selected_file_checks_its_context_before_unrelated_modules() {
    let t = Temp::new();
    t.write("package.toml", "[package]\nname='app'");
    t.write("src/main.crb", "this is broken");
    t.write("src/other/bad.crb", "broken unrelated syntax");
    t.write(
        "src/selected/a.crb",
        "use app::needed::value;fn selected()i64{return value();}",
    );
    t.write("src/selected/companion.crb", "fn other(){}");
    t.write("src/needed/a.crb", "pub fn value()i64{return 2;}");
    let input = t.0.join("src/selected/a.crb");
    let checked = driver::check(&input, &t.options(), &mut Tracker::default()).unwrap();
    assert_eq!(checked.loaded.sources.files.len(), 3);
    assert!(driver::check(&t.0, &t.options(), &mut Tracker::default()).is_err());
    t.write("src/needed/a.crb", "pub fn value()i64{return unknown;}");
    let e = driver::check(&input, &t.options(), &mut Tracker::default()).unwrap_err();
    assert!(e[0].path.ends_with("src/needed/a.crb"));
}
#[test]
fn local_graph_detects_cycles_name_conflicts_and_unlisted_transitive_imports() {
    let t = Temp::new();
    t.write(
        "app/package.toml",
        "[package]\nname='app'\n[dependencies]\nlib={path='../lib'}",
    );
    t.write(
        "app/src/main.crb",
        "use hidden::value;fn main()i64{return value();}",
    );
    t.write(
        "lib/package.toml",
        "[package]\nname='lib'\n[dependencies]\nhidden={path='../hidden'}",
    );
    t.write("lib/src/a.crb", "pub fn helper(){}");
    t.write("hidden/package.toml", "[package]\nname='hidden'");
    t.write("hidden/src/a.crb", "pub fn value()i64{return 1;}");
    let e = driver::check(&t.0.join("app"), &t.options(), &mut Tracker::default()).unwrap_err();
    assert!(
        e.iter().any(|e| e.message.contains("direct dependency")),
        "{e:?}"
    );
    t.write(
        "hidden/package.toml",
        "[package]\nname='hidden'\n[dependencies]\napp={path='../app'}",
    );
    let e = Graph::load(&t.0.join("app"), &t.options(), &mut |_| Ok(())).unwrap_err();
    assert!(e.message.contains("cycle"));
    t.write("hidden/package.toml", "[package]\nname='different'");
    let e = Graph::load(&t.0.join("app"), &t.options(), &mut |_| Ok(())).unwrap_err();
    assert!(e.message.contains("match package name"));
}
#[test]
fn standalone_std_modules_use_explicit_sources_and_no_neighboring_files() {
    let t = Temp::new();
    t.write(
        "standalone.crb",
        "use std::math::value;fn answer()i64{return value();}",
    );
    t.write("unrelated.crb", "broken syntax");
    t.write("stdlib/math/value.crb", "pub fn value()i64{return 2;}");
    let options = LoadOptions {
        stdlib: Some(t.0.join("stdlib")),
        ..t.options()
    };
    let mut tracker = Tracker::default();
    let p = driver::check(&t.0.join("standalone.crb"), &options, &mut tracker).unwrap();
    assert_eq!(p.loaded.sources.files.len(), 2);
    assert!(!tracker.inputs.roots.contains(&t.0));
}
#[test]
fn namespace_import_aliases_load_children_without_resolving_symbols_twice() {
    let t = Temp::new();
    t.write("package.toml", "[package]\nname='app'");
    t.write("src/main.crb", "broken unrelated main");
    t.write(
        "src/selected/a.crb",
        "use app::group::tools;use tools::math::value;fn selected()i64{return value();}",
    );
    t.write("src/group/tools/math/a.crb", "pub fn value()i64{return 7;}");
    driver::check(
        &t.0.join("src/selected/a.crb"),
        &t.options(),
        &mut Tracker::default(),
    )
    .unwrap();
}

#[test]
fn package_scope_is_distinct_from_its_declarations_and_entry_policy_is_saved() {
    let t = Temp::new();
    t.write("package.toml", "[package]\nname='app'");
    t.write(
        "src/main.crb",
        "fn app()i64{return 2;}fn main()i64{return app();}",
    );
    let checked = driver::check(&t.0, &t.options(), &mut Tracker::default()).unwrap();
    assert_ne!(
        checked.loaded.program.entry_scope(),
        Some(checked.loaded.program.root_scope())
    );
    t.write("src/main.crb", "broken unrelated main");
    t.write("src/tool/main.crb", "#(datastack:size=1K)fn main(){}");
    let mut checked = driver::check(
        &t.0.join("src/tool/main.crb"),
        &t.options(),
        &mut Tracker::default(),
    )
    .unwrap();
    assert_eq!(
        crate::runtime::RuntimeConfig::from_program(&checked.loaded.program)
            .unwrap()
            .datastack_capacity,
        1024
    );
    driver::emit(&mut checked).unwrap();
    assert!(checked.loaded.program.backend().is_some());
    checked
        .loaded
        .program
        .set_entry_module(crate::program::ModuleId::new(0))
        .unwrap();
    assert!(checked.loaded.program.has_ownership_validation());
    assert!(checked.loaded.program.memory().is_none());
    assert!(checked.loaded.program.backend().is_none());
}

#[test]
fn namespace_discovery_keeps_import_contexts_separate() {
    let t = Temp::new();
    t.write("package.toml", "[package]\nname='app'");
    t.write("src/main.crb", "broken unrelated main");
    t.write("src/selected/a.crb","use app::one::tools;use tools::sub::value;use app::b::other;fn selected(){other();value();}");
    t.write("src/b/a.crb", "use app::two::tools;pub fn other(){}");
    t.write("src/one/tools/sub/a.crb", "pub fn value()i64{return 2;}");
    t.write("src/two/tools/sub/a.crb", "broken unrelated source");
    driver::check(
        &t.0.join("src/selected/a.crb"),
        &t.options(),
        &mut Tracker::default(),
    )
    .unwrap();
}
