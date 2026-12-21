//! Suite file (`suites/<name>.yml`) persistence and test resolution (E09).
use noj_core::{
    match_tag_expression, validate_suite, validate_suite_name, FileSystem, SuiteFile,
    SUITE_SCHEMA_VERSION,
};

use crate::atomic::atomic_write;
use crate::error::StoreError;
use crate::path::WorkspaceRoot;
use crate::test_files;
use crate::yaml::{from_yaml, to_yaml};

pub const SUITES_DIR: &str = "suites";

fn suite_rel(name: &str) -> Result<String, StoreError> {
    validate_suite_name(name).map_err(StoreError::InvalidArgument)?;
    Ok(format!("{SUITES_DIR}/{name}.yml"))
}

pub fn read_suite(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
    name: &str,
) -> Result<SuiteFile, StoreError> {
    let rel = suite_rel(name)?;
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    let bytes = fs.read(&abs).map_err(|e| StoreError::io(&abs, e))?;
    let text = String::from_utf8(bytes).map_err(|_| StoreError::Corrupt {
        path: abs.clone(),
        message: "suite file is not valid UTF-8".into(),
    })?;
    let mut parsed: SuiteFile = from_yaml(&rel, &text)?;
    if parsed.schema_version > SUITE_SCHEMA_VERSION {
        return Err(StoreError::UnsupportedSchemaVersion {
            path: rel,
            found: parsed.schema_version,
            supported: SUITE_SCHEMA_VERSION,
        });
    }
    if parsed.name.is_empty() {
        parsed.name = name.to_owned();
    }
    Ok(parsed)
}

pub fn list_suites(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
) -> Result<Vec<SuiteFile>, StoreError> {
    let dir_abs = root.resolve(SUITES_DIR)?.abs().to_path_buf();
    if !fs.is_dir(&dir_abs) {
        return Ok(Vec::new());
    }
    let mut stems: Vec<String> = fs
        .read_dir(&dir_abs)
        .map_err(|e| StoreError::io(&dir_abs, e))?
        .into_iter()
        .filter(|e| !e.is_dir)
        .filter_map(|e| e.name.strip_suffix(".yml").map(str::to_owned))
        .collect();
    stems.sort();

    let mut out = Vec::with_capacity(stems.len());
    for stem in stems {
        if validate_suite_name(&stem).is_err() {
            continue;
        }
        out.push(read_suite(root, fs, &stem)?);
    }
    Ok(out)
}

pub fn save_suite(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
    suite: &SuiteFile,
) -> Result<(), StoreError> {
    let issues = validate_suite(suite);
    if !issues.is_empty() {
        return Err(StoreError::InvalidArgument(issues.join("; ")));
    }
    let rel = suite_rel(&suite.name)?;
    let dir_abs = root.resolve(SUITES_DIR)?.abs().to_path_buf();
    fs.create_dir_all(&dir_abs)
        .map_err(|e| StoreError::io(&dir_abs, e))?;
    let mut to_save = suite.clone();
    to_save.schema_version = SUITE_SCHEMA_VERSION;
    let yaml = to_yaml(&to_save)?;
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    atomic_write(fs, &abs, yaml.as_bytes())?;
    Ok(())
}

pub fn delete_suite(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
    name: &str,
) -> Result<(), StoreError> {
    let rel = suite_rel(name)?;
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    match fs.remove_file(&abs) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(StoreError::io(&abs, e)),
    }
}

/// Resolves a suite to an ordered list of workspace test paths.
pub fn resolve_suite_tests(
    root: &WorkspaceRoot,
    fs: &dyn FileSystem,
    suite: &SuiteFile,
) -> Result<Vec<String>, StoreError> {
    if !suite.tests.is_empty() {
        return Ok(suite.tests.clone());
    }
    let Some(expr) = suite.tag_expression.as_deref() else {
        return Ok(Vec::new());
    };
    let summaries = test_files::list_tests(fs, root)?;
    let mut matched = Vec::new();
    for s in summaries {
        if let Ok((test_files::TestLoad::Current(t), _, _)) =
            test_files::read_test(fs, root, &s.path)
        {
            if match_tag_expression(expr, &t.tags) {
                matched.push(s.path);
            }
        }
    }
    Ok(matched)
}
