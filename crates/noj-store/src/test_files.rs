//! Test files under `tests/`: path rules, listing, create, read, write and call graph.
use std::collections::BTreeMap;
use std::sync::Arc;

use noj_core::validate::{callee_paths, Callee};
use noj_core::{
    classify_schema, FileSystem, SchemaStatus, Test, TestHeader, TestId, TEST_SCHEMA_VERSION,
};

use crate::atomic::atomic_write;
use crate::error::StoreError;
use crate::path::WorkspaceRoot;
use crate::registry::hash_bytes;
use crate::yaml::{from_yaml, to_yaml};

pub const TESTS_DIR: &str = "tests";
const EXT: &str = ".yml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSummary {
    pub path: String,
    pub name: String,
    pub tags: Vec<String>,
}

#[derive(Debug)]
pub enum TestLoad {
    Current(Box<Test>),
    /// Saved by a newer noj-test: only the header is read.
    Newer {
        found: u32,
        header: Box<TestHeader>,
    },
}

fn bad(path: &str, reason: &'static str) -> StoreError {
    StoreError::InvalidPath {
        path: path.to_owned(),
        reason,
    }
}

/// `/`-separated path relative to `tests/`, without `.yml`. Returns the workspace-relative file.
pub fn test_rel(path: &str) -> Result<String, StoreError> {
    if path.is_empty() {
        return Err(bad(path, "empty test path"));
    }
    if path.contains('\\') {
        return Err(bad(path, "backslash in test path"));
    }
    if path.starts_with('/') || path.ends_with('/') {
        return Err(bad(path, "leading or trailing slash"));
    }
    if path.ends_with(EXT) {
        return Err(bad(path, "test path must not end with .yml"));
    }
    // One spelling per test: graph keys must equal `callee_paths` values.
    if path.split('/').any(|s| matches!(s, "" | "." | "..")) {
        return Err(bad(path, "empty, . or .. path segment"));
    }
    Ok(format!("{TESTS_DIR}/{path}{EXT}"))
}

fn abs_of(root: &WorkspaceRoot, path: &str) -> Result<(String, std::path::PathBuf), StoreError> {
    let rel = test_rel(path)?;
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    Ok((rel, abs))
}

fn parse_err(rel: &str, message: String) -> StoreError {
    StoreError::Parse {
        path: rel.to_owned(),
        line: None,
        column: None,
        message,
    }
}

/// Returns the load result, the hash of the raw bytes and the raw text.
pub fn read_test(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    path: &str,
) -> Result<(TestLoad, u64, String), StoreError> {
    let (rel, abs) = abs_of(root, path)?;
    let bytes = match fs.read(&abs) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(StoreError::TestNotFound {
                path: path.to_owned(),
            })
        }
        Err(e) => return Err(StoreError::io(abs, e)),
    };
    let hash = hash_bytes(&bytes);
    let text =
        String::from_utf8(bytes).map_err(|e| parse_err(&rel, format!("not valid UTF-8: {e}")))?;
    let header: TestHeader = from_yaml(&rel, &text)?;
    let status = classify_schema(header.schema_version, TEST_SCHEMA_VERSION)
        .map_err(|e| parse_err(&rel, e.to_string()))?;
    let load = match status {
        SchemaStatus::Supported => TestLoad::Current(Box::new(from_yaml(&rel, &text)?)),
        SchemaStatus::Newer { found } => TestLoad::Newer {
            found,
            header: Box::new(header),
        },
    };
    Ok((load, hash, text))
}

/// All test paths (relative stems), unsorted. Missing directories are skipped; other
/// `read_dir` errors fail when `strict`, else the directory is skipped.
fn walk(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    strict: bool,
) -> Result<Vec<String>, StoreError> {
    let mut out = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(dir) = stack.pop() {
        let rel = if dir.is_empty() {
            TESTS_DIR.to_owned()
        } else {
            format!("{TESTS_DIR}/{dir}")
        };
        // A link escaping the root fails `resolve` and is skipped (SEC-61).
        let Ok(wp) = root.resolve(&rel) else { continue };
        let entries = match fs.read_dir(wp.abs()) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) if !strict => continue,
            Err(e) => return Err(StoreError::io(wp.abs().to_path_buf(), e)),
        };
        for e in entries {
            let child = if dir.is_empty() {
                e.name.clone()
            } else {
                format!("{dir}/{}", e.name)
            };
            if e.is_dir {
                stack.push(child);
            } else if let Some(stem) = child.strip_suffix(EXT) {
                out.push(stem.to_owned());
            }
        }
    }
    Ok(out)
}

fn file_stem(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn summarize(fs: &dyn FileSystem, root: &WorkspaceRoot, path: &str) -> TestSummary {
    let mut s = TestSummary {
        path: path.to_owned(),
        name: file_stem(path).to_owned(),
        tags: Vec::new(),
    };
    let Ok((rel, abs)) = abs_of(root, path) else {
        return s;
    };
    let Ok(bytes) = fs.read(&abs) else { return s };
    let Ok(text) = String::from_utf8(bytes) else {
        return s;
    };
    let Ok(h) = from_yaml::<TestHeader>(&rel, &text) else {
        return s;
    };
    if let Some(serde_json::Value::String(n)) = h.name {
        s.name = n;
    }
    if let Some(serde_json::Value::Array(a)) = h.tags {
        if a.iter().all(serde_json::Value::is_string) {
            s.tags = a
                .into_iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
        }
    }
    s
}

// ponytail: no cache; reads every header per call, add a header cache if 500 tests exceed 1 s
pub fn list_tests(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
) -> Result<Vec<TestSummary>, StoreError> {
    let mut v: Vec<_> = walk(fs, root, true)?
        .iter()
        .map(|p| summarize(fs, root, p))
        .collect();
    v.sort_by(|a, b| {
        a.path
            .to_lowercase()
            .cmp(&b.path.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    Ok(v)
}

fn sanitize_stem(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        let c = if c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '-') {
            c
        } else {
            '-'
        };
        if !(c == '-' && s.ends_with('-')) {
            s.push(c);
        }
    }
    s.trim_matches(['-', ' ']).to_owned()
}

pub fn create_test_file(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    name: &str,
    id: TestId,
    is_open: &dyn Fn(&str) -> bool,
) -> Result<(String, Test, u64), StoreError> {
    let name = name.trim();
    let len = name.chars().count();
    if !(1..=200).contains(&len) {
        return Err(StoreError::InvalidArgument(
            "name must be 1-200 characters".into(),
        ));
    }
    let stem = sanitize_stem(name);
    if stem.is_empty() {
        return Err(StoreError::InvalidArgument(
            "name has no usable characters".into(),
        ));
    }
    let dir = root.resolve(TESTS_DIR)?.abs().to_path_buf();
    fs.create_dir_all(&dir)
        .map_err(|e| StoreError::io(dir.clone(), e))?;
    let taken: Vec<String> = fs
        .read_dir(&dir)
        .map_err(|e| StoreError::io(dir.clone(), e))?
        .iter()
        .map(|e| e.name.strip_suffix(EXT).unwrap_or(&e.name).to_lowercase())
        .collect();
    let test = Test::new(id, name.to_owned());
    let bytes = to_yaml(&test)?.into_bytes();
    for n in 1..=999u32 {
        let cand = if n == 1 {
            stem.clone()
        } else {
            format!("{stem}-{n}")
        };
        // Case collisions are rejected on every OS (NFR-9); reserved names fail `resolve`.
        if taken.contains(&cand.to_lowercase()) || is_open(&cand) {
            continue;
        }
        let Ok(abs) = abs_of(root, &cand).map(|(_, a)| a) else {
            continue;
        };
        if let Some(parent) = abs.parent() {
            fs.create_dir_all(parent)
                .map_err(|e| StoreError::io(parent, e))?;
        }
        match fs.create_new_synced(&abs, &bytes) {
            Ok(()) => return Ok((cand, test, hash_bytes(&bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(StoreError::io(abs, e)),
        }
    }
    Err(StoreError::InvalidArgument(
        "too many tests with this name".into(),
    ))
}

pub fn write_test(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    path: &str,
    test: &Test,
) -> Result<u64, StoreError> {
    let (_, abs) = abs_of(root, path)?;
    let bytes = to_yaml(test)?.into_bytes();
    atomic_write(fs, &abs, &bytes)?;
    Ok(hash_bytes(&bytes))
}

pub fn callee_info(fs: &dyn FileSystem, root: &WorkspaceRoot, callee: &str) -> Callee {
    match read_test(fs, root, callee) {
        Ok((TestLoad::Current(t), _, _)) => {
            Callee::Params(t.params.iter().map(|p| p.name.clone()).collect())
        }
        Ok((TestLoad::Newer { .. }, _, _)) => Callee::Unreadable,
        Err(StoreError::TestNotFound { .. } | StoreError::InvalidPath { .. }) => Callee::Missing,
        Err(_) => Callee::Unreadable,
    }
}

pub fn call_graph(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    current: (&str, &Test),
) -> BTreeMap<String, Vec<String>> {
    let mut g = BTreeMap::new();
    for p in walk(fs, root, false).unwrap_or_default() {
        if let Ok((TestLoad::Current(t), _, _)) = read_test(fs, root, &p) {
            let edges = callee_paths(&t);
            g.insert(p, edges);
        } else {
            g.insert(p, Vec::new());
        }
    }
    g.insert(current.0.to_owned(), callee_paths(current.1));
    g
}

/// Loads called tests from disk for the engine (`runTest`).
#[derive(Clone)]
pub struct FsTestSource {
    pub fs: Arc<dyn FileSystem>,
    pub root: WorkspaceRoot,
}

impl noj_core::TestSource for FsTestSource {
    fn load(&self, path: &str) -> Result<Test, noj_core::TestLoadError> {
        use noj_core::TestLoadError as E;
        match read_test(&*self.fs, &self.root, path) {
            Ok((TestLoad::Current(t), _, _)) => Ok(*t),
            Ok((TestLoad::Newer { found, .. }, _, _)) => Err(E::Unreadable(format!(
                "{path} has newer schema version {found}"
            ))),
            Err(StoreError::TestNotFound { .. }) => Err(E::NotFound),
            Err(e) => Err(E::Unreadable(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StdFileSystem;
    use noj_core::{ActionKind, Param, Step};

    fn ws() -> (tempfile::TempDir, WorkspaceRoot) {
        let d = tempfile::tempdir().unwrap();
        let r = WorkspaceRoot::open(d.path()).unwrap();
        (d, r)
    }

    fn id() -> TestId {
        crate::ids::new_test_id().unwrap()
    }

    fn put(d: &tempfile::TempDir, rel: &str, text: &str) {
        let p = d.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn call_step(value: &str) -> Step {
        Step {
            id: "s1".into(),
            action: ActionKind::RunTest,
            target: None,
            value: Some(value.into()),
            options: None,
            enabled: true,
            extra: Default::default(),
        }
    }

    #[test]
    fn test_rel_rejects_bad_paths() {
        for p in [
            "", "a\\b", "/a", "a/", "a.yml", "a//b", "a/./b", "./a", "a/../b", "..", ".",
        ] {
            assert!(
                matches!(test_rel(p), Err(StoreError::InvalidPath { .. })),
                "{p}"
            );
        }
        assert_eq!(test_rel("a/b").unwrap(), "tests/a/b.yml");
        let (_d, r) = ws();
        assert!(matches!(
            read_test(&StdFileSystem, &r, "../x"),
            Err(StoreError::InvalidPath { .. })
        ));
    }

    #[test]
    fn list_nested_sorted_with_broken_and_skips_non_yml() {
        let (d, r) = ws();
        assert!(list_tests(&StdFileSystem, &r).unwrap().is_empty());
        put(
            &d,
            "tests/b.yml",
            "schemaVersion: 1\nid: x\nname: Bee\ntags: [t1, t2]\nsteps: []\n",
        );
        put(&d, "tests/A/c.yml", "schemaVersion: 1\nname: Cee\n");
        put(&d, "tests/broken.yml", ": : [\n");
        put(&d, "tests/notes.txt", "x");
        let l = list_tests(&StdFileSystem, &r).unwrap();
        let paths: Vec<_> = l.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(paths, ["A/c", "b", "broken"]);
        assert_eq!(l[1].name, "Bee");
        assert_eq!(l[1].tags, ["t1", "t2"]);
        assert_eq!(l[2].name, "broken");
        assert!(l[2].tags.is_empty());
    }

    #[test]
    fn create_sanitizes_and_avoids_collisions() {
        let (d, r) = ws();
        let c = |n: &str| create_test_file(&StdFileSystem, &r, n, id(), &|_| false);
        let (p, t, h) = c("Valid login!").unwrap();
        assert_eq!(p, "Valid login");
        assert_eq!(t.name, "Valid login!");
        let bytes = std::fs::read(d.path().join("tests/Valid login.yml")).unwrap();
        assert_eq!(bytes, to_yaml(&t).unwrap().into_bytes());
        assert_eq!(h, hash_bytes(&bytes));
        assert_eq!(c("Valid login").unwrap().0, "Valid login-2");
        assert_eq!(c("VALID LOGIN").unwrap().0, "VALID LOGIN-3");
        assert_eq!(c("CON").unwrap().0, "CON-2");
        assert!(matches!(c("///"), Err(StoreError::InvalidArgument(_))));
        assert!(matches!(c("  "), Err(StoreError::InvalidArgument(_))));
    }

    #[test]
    fn read_current_newer_missing() {
        let (d, r) = ws();
        let (p, t, h) = create_test_file(&StdFileSystem, &r, "T", id(), &|_| false).unwrap();
        let (load, hash, text) = read_test(&StdFileSystem, &r, &p).unwrap();
        assert!(matches!(load, TestLoad::Current(b) if *b == t));
        assert_eq!(hash, h);
        assert_eq!(text, to_yaml(&t).unwrap());
        put(&d, "tests/f.yml", "schemaVersion: 3\n{{{ garbage\n");
        // garbage body: header parse must still succeed only if YAML is valid
        put(&d, "tests/f.yml", "schemaVersion: 3\nfuture: [1, 2]\n");
        let (load, _, _) = read_test(&StdFileSystem, &r, "f").unwrap();
        assert!(matches!(load, TestLoad::Newer { found: 3, .. }));
        assert!(matches!(
            read_test(&StdFileSystem, &r, "nope"),
            Err(StoreError::TestNotFound { .. })
        ));
    }

    #[test]
    fn create_skips_open_candidate() {
        let (_d, r) = ws();
        let open = |p: &str| p.eq_ignore_ascii_case("x");
        let (p, _, _) = create_test_file(&StdFileSystem, &r, "x", id(), &open).unwrap();
        assert_eq!(p, "x-2");
    }

    struct DenyDir(StdFileSystem);
    impl FileSystem for DenyDir {
        fn read(&self, p: &std::path::Path) -> std::io::Result<Vec<u8>> {
            self.0.read(p)
        }
        fn create_new_synced(&self, p: &std::path::Path, b: &[u8]) -> std::io::Result<()> {
            self.0.create_new_synced(p, b)
        }
        fn rename(&self, a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
            self.0.rename(a, b)
        }
        fn remove_file(&self, p: &std::path::Path) -> std::io::Result<()> {
            self.0.remove_file(p)
        }
        fn create_dir_all(&self, p: &std::path::Path) -> std::io::Result<()> {
            self.0.create_dir_all(p)
        }
        fn read_dir(&self, _: &std::path::Path) -> std::io::Result<Vec<noj_core::DirEntryInfo>> {
            Err(std::io::ErrorKind::PermissionDenied.into())
        }
        fn is_file(&self, p: &std::path::Path) -> bool {
            self.0.is_file(p)
        }
        fn is_dir(&self, p: &std::path::Path) -> bool {
            self.0.is_dir(p)
        }
    }

    #[test]
    fn list_propagates_read_dir_errors() {
        let (d, r) = ws();
        put(&d, "tests/a.yml", "schemaVersion: 1\n");
        assert!(matches!(
            list_tests(&DenyDir(StdFileSystem), &r),
            Err(StoreError::Io { .. })
        ));
    }

    #[test]
    fn write_roundtrip() {
        let (_d, r) = ws();
        let (p, mut t, _) = create_test_file(&StdFileSystem, &r, "T", id(), &|_| false).unwrap();
        t.steps.push(call_step("x"));
        let h = write_test(&StdFileSystem, &r, &p, &t).unwrap();
        let (load, hash, _) = read_test(&StdFileSystem, &r, &p).unwrap();
        assert_eq!(hash, h);
        assert!(matches!(load, TestLoad::Current(b) if *b == t));
    }

    #[test]
    fn graph_and_callee_info() {
        let (d, r) = ws();
        let mut a = Test::new(id(), "a".into());
        a.steps.push(call_step("b"));
        put(&d, "tests/a.yml", &to_yaml(&a).unwrap());
        let mut b = Test::new(id(), "b".into());
        b.params.push(Param {
            name: "user".into(),
            default_value: None,
            extra: Default::default(),
        });
        put(&d, "tests/b.yml", &to_yaml(&b).unwrap());
        put(&d, "tests/c.yml", "schemaVersion: 9\n");
        let g = call_graph(
            &StdFileSystem,
            &r,
            ("b", &{
                let mut b2 = b.clone();
                b2.steps.push(call_step("a"));
                b2
            }),
        );
        assert_eq!(g["a"], ["b"]);
        assert_eq!(g["b"], ["a"]);
        assert!(g["c"].is_empty());
        assert_eq!(callee_info(&StdFileSystem, &r, "zzz"), Callee::Missing);
        assert_eq!(callee_info(&StdFileSystem, &r, "../x"), Callee::Missing);
        assert_eq!(callee_info(&StdFileSystem, &r, "c"), Callee::Unreadable);
        put(&d, "tests/bad.yml", ": : [\n");
        assert_eq!(callee_info(&StdFileSystem, &r, "bad"), Callee::Unreadable);
        assert_eq!(
            callee_info(&StdFileSystem, &r, "b"),
            Callee::Params(vec!["user".into()])
        );
    }
}
