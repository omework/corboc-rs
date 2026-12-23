use super::*;
use crate::{
    Program,
    ast::{self, Component, NodeId, Span},
    cst,
    program::{ModuleId, Target as CompilationTarget},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::Arc,
};
#[derive(Clone, Debug)]
pub struct SourceFile {
    pub path: PathBuf,
    pub text: Arc<str>,
}
#[derive(Clone, Debug, Default)]
pub struct SourceMap {
    pub files: Vec<SourceFile>,
    pub nodes: HashMap<NodeId, usize>,
}
impl SourceMap {
    pub fn source(&self, node: NodeId) -> Option<&SourceFile> {
        self.nodes.get(&node).and_then(|i| self.files.get(*i))
    }
}
#[derive(Debug)]
pub struct LoadedProgram {
    pub program: Program,
    pub sources: SourceMap,
}
#[derive(Clone)]
struct ModuleFiles {
    owner: String,
    files: Vec<PathBuf>,
}
struct Content {
    ast: ast::SourceFile,
    origins: Vec<usize>,
}
fn empty() -> ast::SourceFile {
    let span = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    ast::SourceFile {
        items: vec![],
        syntax: cst::Node::from_tree("source_file", vec![], span),
        node_id: None,
        scope_id: None,
        span,
    }
}
fn index(
    dir: &Path,
    key: &str,
    owner: &str,
    depth: usize,
    out: &mut BTreeMap<String, ModuleFiles>,
) -> Result<(), PackageError> {
    if depth > 64 {
        return Err(PackageError::new(
            dir,
            "source directory nesting exceeds 64",
        ));
    }
    let mut files = vec![];
    let mut dirs = vec![];
    for entry in std::fs::read_dir(dir).map_err(|e| PackageError::io(dir, e))? {
        let entry = entry.map_err(|e| PackageError::io(dir, e))?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || matches!(name.as_ref(), "node_modules") {
            continue;
        }
        let ty = entry.file_type().map_err(|e| PackageError::io(&path, e))?;
        if ty.is_file() && is_source(&path) {
            files.push(path);
        } else if ty.is_dir() && identifier(&name) {
            dirs.push(path);
        }
    }
    files.sort();
    dirs.sort();
    if out
        .insert(
            key.into(),
            ModuleFiles {
                owner: owner.into(),
                files,
            },
        )
        .is_some()
    {
        return Err(PackageError::new(
            dir,
            format!("module namespace collision: {key}"),
        ));
    }
    for path in dirs {
        let name = path.file_name().unwrap().to_str().unwrap();
        let next = if key.is_empty() {
            name.into()
        } else {
            format!("{key}::{name}")
        };
        index(&path, &next, owner, depth + 1, out)?;
    }
    Ok(())
}
fn collect(
    node: &dyn Component,
    target: CompilationTarget,
    refs: &mut Vec<Vec<String>>,
    imports: &mut Vec<Vec<String>>,
) {
    if let Some(section) = node
        .as_any()
        .downcast_ref::<ast::ConditionalPackageSection>()
    {
        if !target.matches(&section.condition.condition) {
            return;
        }
    }
    if let Some(section) = node.as_any().downcast_ref::<ast::ConditionalSection>() {
        if !target.matches(&section.condition.condition) {
            return;
        }
    }
    if let Some(import) = node.as_any().downcast_ref::<ast::Import>() {
        fn paths(p: &ast::ImportPath, prefix: &[String], out: &mut Vec<Vec<String>>) {
            let mut full = prefix.to_vec();
            full.extend(p.segments.iter().map(|n| n.text.clone()));
            if let Some(g) = &p.group {
                for path in &g.paths {
                    paths(path, &full, out);
                }
            } else {
                out.push(full);
            }
        }
        paths(&import.path, &[], imports);
        return;
    }
    if let Some(path) = node.as_any().downcast_ref::<ast::Path>() {
        if path.segments.len() > 1 {
            refs.push(path.segments.iter().map(|s| s.name.text.clone()).collect());
        }
    }
    for child in node.children() {
        collect(child, target, refs, imports);
    }
}
fn candidates(
    parts: &[String],
    aliases: &BTreeMap<String, BTreeSet<Vec<String>>>,
) -> Vec<Vec<String>> {
    let mut result = vec![parts.to_vec()];
    if let Some(prefixes) = parts.first().and_then(|p| aliases.get(p)) {
        for prefix in prefixes {
            let mut full = prefix.clone();
            full.extend_from_slice(&parts[1..]);
            result.push(full);
        }
    }
    result
}
fn parse(
    path: &Path,
    text: &str,
    parser: &cst::consumer::CompiledParser<'_>,
) -> Result<ast::SourceFile, PackageError> {
    let mut input = cst::consumer::Source::new(text);
    let tree = crate::timing::measure("cst", || parser.parse(&mut input)).map_err(|e| {
        let start = match &e {
            cst::consumer::ParseError::UnexpectedInput { start, .. }
            | cst::consumer::ParseError::Ambiguous { start, .. } => *start,
            _ => 0,
        };
        let prefix = text.chars().take(start).collect::<Vec<_>>();
        let line = prefix.iter().filter(|c| **c == '\n').count() + 1;
        let column = prefix.iter().rev().take_while(|c| **c != '\n').count() + 1;
        PackageError {
            path: path.to_owned(),
            line,
            column,
            message: format!("syntax: {e}"),
        }
    })?;
    crate::driver::dump::write("cst", Some(path), &tree)
        .map_err(|e| PackageError::new(path, format!("stage output: {e}")))?;
    let built =
        crate::timing::measure("ast", || ast::Builder::new().source_file(&tree)).map_err(|e| {
            PackageError {
                path: path.to_owned(),
                line: e.span.line,
                column: e.span.column,
                message: format!("AST: {e}"),
            }
        })?;
    crate::driver::dump::write("ast", Some(path), &built)
        .map_err(|e| PackageError::new(path, format!("stage output: {e}")))?;
    Ok(built)
}
/// Build ASTs explicitly, merge companion items without source rewriting, then
/// register the complete chosen namespace forest before semantic passes run.
pub fn load_sources(
    target: &Target,
    graph: &Graph,
    compilation: CompilationTarget,
) -> Result<LoadedProgram, PackageError> {
    let mut modules = BTreeMap::new();
    for (name, package) in &graph.packages {
        let key = name.as_str();
        index(&package.source, key, name, 0, &mut modules)?;
    }
    if target.root.is_none() {
        modules.insert(
            "".into(),
            ModuleFiles {
                owner: String::new(),
                files: vec![target.file.clone().unwrap()],
            },
        );
    }
    let selected = if let Some(file) = &target.file {
        if !file.is_file() {
            return Err(PackageError::new(file, "selected source file is missing"));
        }
        modules
            .iter()
            .find(|(_, m)| m.files.contains(file))
            .map(|(k, _)| k.clone())
            .ok_or_else(|| {
                PackageError::new(file, "selected source is excluded from source discovery")
            })?
    } else {
        String::new()
    };
    let mut queue = if target.file.is_some() {
        VecDeque::from([selected.clone()])
    } else {
        modules
            .iter()
            .filter(|(_, m)| m.owner == graph.root_name)
            .map(|(k, _)| k.clone())
            .collect()
    };
    if queue.is_empty() {
        queue.push_back(String::new());
    }
    let grammar = crate::timing::measure("grammar", || {
        let mut parser = crate::grammar::Parser::new(include_str!("../corbo.ebnf"));
        parser
            .parse()
            .map_err(|e| PackageError::new(&target.input, format!("compiler grammar: {e:?}")))?;
        Ok::<_, PackageError>(parser.grammar)
    })?;
    let mut source_map = SourceMap::default();
    crate::driver::dump::write("grammar", None, &grammar)
        .map_err(|e| PackageError::new(&target.input, format!("stage output: {e}")))?;
    let parser = crate::timing::measure("grammar.network", || {
        cst::consumer::CompiledParser::new(&grammar, "source_file")
    })
    .map_err(|e| PackageError::new(&target.input, format!("compiler grammar: {e}")))?;
    let mut loaded: BTreeMap<String, Content> = BTreeMap::new();
    let mut references = vec![];
    let mut imports = vec![];
    let mut aliases: BTreeMap<String, BTreeMap<String, BTreeSet<Vec<String>>>> = BTreeMap::new();
    loop {
        while let Some(key) = queue.pop_front() {
            if loaded.contains_key(&key) {
                continue;
            }
            let module = modules.get(&key).ok_or_else(|| {
                PackageError::new(&target.input, format!("unknown source module {key}"))
            })?;
            let mut files = module.files.clone();
            if let Some(file) = &target.file {
                files.sort_by_key(|p| p != file);
            }
            let mut ast = empty();
            let mut origins = vec![];
            for path in files {
                let text = crate::timing::measure("source_read", || std::fs::read_to_string(&path))
                    .map_err(|e| PackageError::io(&path, e))?;
                let parsed = parse(&path, &text, &parser)?;
                crate::driver::dump::text("source", Some(&path), &text)
                    .map_err(|e| PackageError::new(&path, format!("stage output: {e}")))?;
                let mut local_refs = vec![];
                let mut local_imports = vec![];
                collect(&parsed, compilation, &mut local_refs, &mut local_imports);
                references.extend(local_refs.into_iter().map(|p| (key.clone(), p)));
                imports.extend(local_imports.into_iter().map(|p| (key.clone(), p)));
                let source = source_map.files.len();
                source_map.files.push(SourceFile {
                    path,
                    text: text.into(),
                });
                if ast.items.is_empty() {
                    ast.syntax = parsed.syntax.clone();
                    ast.span = parsed.span;
                }
                origins.extend(std::iter::repeat_n(source, parsed.items.len()));
                ast.items.extend(parsed.items);
            }
            loaded.insert(key, Content { ast, origins });
        }
        let mut changed = false;
        for (context, path) in &imports {
            let local = aliases.get(context).cloned().unwrap_or_default();
            for full in candidates(path, &local) {
                let key = full.join("::");
                if modules.contains_key(&key) {
                    if let Some(last) = path.last() {
                        changed |= aliases
                            .entry(context.clone())
                            .or_default()
                            .entry(last.clone())
                            .or_default()
                            .insert(full.clone());
                    }
                }
            }
        }
        for (context, path) in references.iter().chain(imports.iter()) {
            let local = aliases.get(context).cloned().unwrap_or_default();
            for full in candidates(path, &local) {
                let mut selected = None;
                for len in (1..=full.len()).rev() {
                    let key = full[..len].join("::");
                    if modules.contains_key(&key) {
                        selected = Some(key);
                        break;
                    }
                }
                if let Some(key) = selected {
                    if !loaded.contains_key(&key) && !queue.contains(&key) {
                        queue.push_back(key);
                    }
                }
            }
        }
        if queue.is_empty() && !changed {
            break;
        }
    }
    // Namespace parents carry no fabricated source declarations. Their physical
    // files are parsed only if that module itself belongs to the chosen context.
    let keys = loaded.keys().cloned().collect::<Vec<_>>();
    for key in keys {
        let parts = key.split("::").collect::<Vec<_>>();
        for i in 1..parts.len() {
            loaded
                .entry(parts[..i].join("::"))
                .or_insert_with(|| Content {
                    ast: empty(),
                    origins: vec![],
                });
        }
    }
    let _program_timing = crate::timing::Span::new("program");
    let root = loaded.remove("").unwrap_or(Content {
        ast: empty(),
        origins: vec![],
    });
    let mut origins = BTreeMap::from([(String::new(), root.origins)]);
    let mut program = Program::new(root.ast);
    program.set_target(compilation);
    let mut ordered = loaded.into_iter().collect::<Vec<_>>();
    ordered.sort_by(|(a, _), (b, _)| {
        a.matches("::")
            .count()
            .cmp(&b.matches("::").count())
            .then(a.cmp(b))
    });
    for (path, content) in ordered {
        program
            .add_module(&path, content.ast)
            .map_err(|e| PackageError::new(&target.input, e.to_string()))?;
        origins.insert(path, content.origins);
    }
    fn mark(node: &dyn Component, source: usize, map: &mut HashMap<NodeId, usize>) {
        map.insert(node.node_id().unwrap(), source);
        for child in node.children() {
            mark(child, source, map);
        }
    }
    for (path, items) in &origins {
        let module = program.module_id(path).unwrap();
        let ast = program.module_ast(module).unwrap();
        if !source_map.files.is_empty() {
            source_map
                .nodes
                .insert(ast.node_id.unwrap(), items.first().copied().unwrap_or(0));
        }
        for (item, source) in ast.children().into_iter().zip(items) {
            mark(item, *source, &mut source_map.nodes);
        }
    }
    let all = std::iter::once((ModuleId::new(0), String::new()))
        .chain(program.modules().iter().map(|m| (m.id, m.path.join("::"))))
        .collect::<Vec<_>>();
    for (module, path) in all {
        let owner = modules
            .get(&path)
            .map(|m| m.owner.as_str())
            .unwrap_or(graph.root_name.as_str());
        let root = if path.is_empty() || owner.is_empty() {
            ModuleId::new(0)
        } else {
            program.module_id(owner).unwrap()
        };
        program.module_packages.insert(module, root);
    }
    for (name, package) in &graph.packages {
        let Some(root) = program.module_id(name) else {
            continue;
        };
        let mut allowed = package
            .dependencies
            .iter()
            .filter_map(|d| program.module_id(d))
            .collect::<HashSet<_>>();
        if let Some(std) = program.module_id("std") {
            allowed.insert(std);
        }
        program.package_dependencies.insert(root, allowed);
    }
    let entry = if target.file.is_some() {
        selected.as_str()
    } else {
        graph.root_name.as_str()
    };
    let entry = program
        .module_id(entry)
        .ok_or_else(|| PackageError::new(&target.input, "missing entry source module"))?;
    program
        .set_entry_module(entry)
        .map_err(|e| PackageError::new(&target.input, e.to_string()))?;
    if graph.root_name.is_empty() {
        let std = program.module_id("std").into_iter().collect();
        program.package_dependencies.insert(ModuleId::new(0), std);
    }
    Ok(LoadedProgram {
        program,
        sources: source_map,
    })
}
