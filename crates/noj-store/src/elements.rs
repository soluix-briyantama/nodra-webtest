//! Element repository (`elements/*.yml`) persistence and `FsElementSource` (E06-S02).
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use noj_core::{
    ElementEntry, ElementFile, ElementRefKey, ElementSource, FileSystem, Locator,
    ELEMENT_SCHEMA_VERSION,
};

use crate::atomic::atomic_write;
use crate::error::StoreError;
use crate::path::WorkspaceRoot;
use crate::yaml::{from_yaml, to_yaml};

pub const ELEMENTS_DIR: &str = "elements";

/// Summary of one element in the repository.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredElement {
    pub key: String,
    pub file: String,
    pub name: String,
    pub entry: ElementEntry,
}

fn element_file_rel(file_stem: &str) -> String {
    format!("{ELEMENTS_DIR}/{file_stem}.yml")
}

/// Reads a single `elements/<file>.yml`, returning an empty `ElementFile` if it does not exist yet.
pub fn read_element_file(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    file_stem: &str,
) -> Result<ElementFile, StoreError> {
    let rel = element_file_rel(file_stem);
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    let bytes = match fs.read(&abs) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ElementFile::default()),
        Err(e) => return Err(StoreError::io(&abs, e)),
    };
    let text = String::from_utf8(bytes).map_err(|_| StoreError::Corrupt {
        path: abs.clone(),
        message: "element file is not valid UTF-8".into(),
    })?;
    let parsed: ElementFile = from_yaml(&rel, &text)?;
    if parsed.schema_version > ELEMENT_SCHEMA_VERSION {
        return Err(StoreError::UnsupportedSchemaVersion {
            path: rel,
            found: parsed.schema_version,
            supported: ELEMENT_SCHEMA_VERSION,
        });
    }
    Ok(parsed)
}

/// Lists every element across `elements/*.yml`, sorted by `<file>.<name>`.
pub fn list_elements(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
) -> Result<Vec<StoredElement>, StoreError> {
    let dir_abs = root.resolve(ELEMENTS_DIR)?.abs().to_path_buf();
    if !fs.is_dir(&dir_abs) {
        return Ok(Vec::new());
    }
    let mut files: Vec<String> = fs
        .read_dir(&dir_abs)
        .map_err(|e| StoreError::io(&dir_abs, e))?
        .into_iter()
        .filter(|e| !e.is_dir)
        .filter_map(|e| e.name.strip_suffix(".yml").map(str::to_owned))
        .collect();
    files.sort();

    let mut out = Vec::new();
    for stem in files {
        let ef = read_element_file(fs, root, &stem)?;
        for (name, entry) in ef.elements {
            out.push(StoredElement {
                key: format!("{stem}.{name}"),
                file: stem.clone(),
                name,
                entry,
            });
        }
    }
    Ok(out)
}

/// Returns the set of all known `<file>.<name>` keys in `elements/*.yml`.
pub fn element_keys(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
) -> Result<BTreeSet<String>, StoreError> {
    Ok(list_elements(fs, root)?
        .into_iter()
        .map(|e| e.key)
        .collect())
}

/// Saves (creates or updates) an element entry in `elements/<file>.yml` atomically.
pub fn save_element(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    key: &str,
    entry: ElementEntry,
) -> Result<StoredElement, StoreError> {
    let parsed_key =
        ElementRefKey::parse(key).map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
    if entry.locators.is_empty() {
        return Err(StoreError::InvalidArgument(
            "element must have at least one locator".into(),
        ));
    }
    let dir_abs = root.resolve(ELEMENTS_DIR)?.abs().to_path_buf();
    fs.create_dir_all(&dir_abs)
        .map_err(|e| StoreError::io(&dir_abs, e))?;

    let mut ef = read_element_file(fs, root, &parsed_key.file)?;
    ef.schema_version = ELEMENT_SCHEMA_VERSION;
    ef.elements.insert(parsed_key.name.clone(), entry.clone());

    let rel = element_file_rel(&parsed_key.file);
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    let bytes = to_yaml(&ef)?.into_bytes();
    atomic_write(fs, &abs, &bytes)?;

    Ok(StoredElement {
        key: parsed_key.full_key(),
        file: parsed_key.file,
        name: parsed_key.name,
        entry,
    })
}

/// Deletes an element entry from `elements/<file>.yml`; removes the file if it becomes empty.
pub fn delete_element(
    fs: &dyn FileSystem,
    root: &WorkspaceRoot,
    key: &str,
) -> Result<(), StoreError> {
    let parsed_key =
        ElementRefKey::parse(key).map_err(|e| StoreError::InvalidArgument(e.to_string()))?;
    let mut ef = read_element_file(fs, root, &parsed_key.file)?;
    if ef.elements.remove(&parsed_key.name).is_none() {
        return Ok(());
    }
    let rel = element_file_rel(&parsed_key.file);
    let abs = root.resolve(&rel)?.abs().to_path_buf();
    if ef.elements.is_empty() && ef.extra.is_empty() {
        match fs.remove_file(&abs) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(StoreError::io(&abs, e)),
        }
    } else {
        let bytes = to_yaml(&ef)?.into_bytes();
        atomic_write(fs, &abs, &bytes)?;
    }
    Ok(())
}

/// Filesystem-backed `ElementSource` snapshot for a run.
pub struct FsElementSource {
    elements: BTreeMap<String, Vec<Locator>>,
}

impl FsElementSource {
    pub fn load(fs: &dyn FileSystem, root: &WorkspaceRoot) -> Result<Self, StoreError> {
        let mut elements = BTreeMap::new();
        for item in list_elements(fs, root)? {
            elements.insert(item.key, item.entry.locators);
        }
        Ok(Self { elements })
    }

    pub fn from_map(elements: BTreeMap<String, Vec<Locator>>) -> Self {
        Self { elements }
    }
}

impl ElementSource for FsElementSource {
    fn locators(&self, element: &str) -> Option<Vec<Locator>> {
        self.elements.get(element).cloned()
    }
}

/// Shared `Arc`-wrapped helper for tests.
pub fn load_element_source(
    fs: &Arc<dyn FileSystem>,
    root: &WorkspaceRoot,
) -> Result<Arc<dyn ElementSource>, StoreError> {
    Ok(Arc::new(FsElementSource::load(&**fs, root)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::StdFileSystem;
    use tempfile::tempdir;

    #[test]
    fn roundtrips_elements_with_stable_key_order() {
        let dir = tempdir().unwrap();
        let root = WorkspaceRoot::open(dir.path()).unwrap();
        let fs = StdFileSystem;

        save_element(
            &fs,
            &root,
            "login.submit",
            ElementEntry {
                description: Some("Submit button".into()),
                locators: vec![
                    Locator::role("button", Some("Sign in".into()), true),
                    Locator::css("button[type=submit]"),
                ],
                extra: Default::default(),
            },
        )
        .unwrap();
        save_element(
            &fs,
            &root,
            "login.email",
            ElementEntry {
                description: None,
                locators: vec![Locator::label("Email", true)],
                extra: Default::default(),
            },
        )
        .unwrap();

        let listed = list_elements(&fs, &root).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].key, "login.email");
        assert_eq!(listed[1].key, "login.submit");

        let src = FsElementSource::load(&fs, &root).unwrap();
        assert_eq!(src.locators("login.submit").unwrap().len(), 2);
        assert!(src.locators("login.missing").is_none());

        delete_element(&fs, &root, "login.email").unwrap();
        assert_eq!(list_elements(&fs, &root).unwrap().len(), 1);
        delete_element(&fs, &root, "login.submit").unwrap();
        assert!(list_elements(&fs, &root).unwrap().is_empty());
    }
}
