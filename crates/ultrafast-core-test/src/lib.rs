//! In-memory text fixtures for framework tests. Spring: `spring-core-test`.
#![forbid(unsafe_code)]

use std::fmt;
use std::hash::{Hash, Hasher};

/// A synthetic UTF-8 resource. Spring: `org.springframework.core.test.tools.ResourceFile`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ResourceFile {
    path: String,
    content: String,
}

impl ResourceFile {
    /// Spring: `ResourceFile.of(path, content)`. Paths are opaque fixture keys, not disk paths.
    pub fn new(path: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            content: content.into(),
        }
    }

    /// Spring: `ResourceFile.of(path, WritableContent)`; propagate writer errors.
    pub fn write(
        path: impl Into<String>,
        f: impl FnOnce(&mut dyn fmt::Write) -> fmt::Result,
    ) -> Result<Self, fmt::Error> {
        let mut content = String::new();
        f(&mut content)?;
        Ok(Self::new(path, content))
    }

    /// Spring: `DynamicFile.getPath()`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Spring: `DynamicFile.getContent()`.
    pub fn content(&self) -> &str {
        &self.content
    }
}

/// Wrong cardinality for Spring `ResourceFiles.getSingle()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SingleResourceError {
    /// No resources, equivalent to Spring's `IllegalStateException` for an empty set.
    Empty,
    /// More than one resource, equivalent to Spring's `IllegalStateException`.
    Multiple(usize),
}

impl fmt::Display for SingleResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("expected one resource, found none"),
            Self::Multiple(n) => write!(f, "expected one resource, found {n}"),
        }
    }
}

impl std::error::Error for SingleResourceError {}

/// Small immutable fixture collection in insertion order. Spring: `ResourceFiles`.
#[derive(Clone, Debug, Default)]
pub struct ResourceFiles(Vec<ResourceFile>);

impl ResourceFiles {
    /// Spring: `ResourceFiles.of(...)`; the last file at each path wins.
    pub fn from_files(files: impl IntoIterator<Item = ResourceFile>) -> Self {
        Self::default().with(files)
    }

    /// Spring: `ResourceFiles.and(...)`; replacements keep their existing positions.
    #[must_use]
    pub fn with(&self, files: impl IntoIterator<Item = ResourceFile>) -> Self {
        let mut result = self.clone();
        for file in files {
            if let Some(existing) = result.0.iter_mut().find(|r| r.path == file.path) {
                *existing = file;
            } else {
                result.0.push(file);
            }
        }
        result
    }

    /// Spring: `ResourceFiles.isEmpty()`.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Spring: `ResourceFiles.get(path)`.
    pub fn get(&self, path: &str) -> Option<&ResourceFile> {
        self.0.iter().find(|r| r.path == path)
    }

    /// Spring: `ResourceFiles.getSingle()`.
    pub fn single(&self) -> Result<&ResourceFile, SingleResourceError> {
        match self.0.as_slice() {
            [] => Err(SingleResourceError::Empty),
            [file] => Ok(file),
            files => Err(SingleResourceError::Multiple(files.len())),
        }
    }

    /// Spring: `ResourceFiles.iterator()` / `stream()`.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &ResourceFile> {
        self.0.iter()
    }
}

impl IntoIterator for ResourceFiles {
    type Item = ResourceFile;
    type IntoIter = std::vec::IntoIter<ResourceFile>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl PartialEq for ResourceFiles {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.iter().all(|file| other.get(file.path()) == Some(file))
    }
}

impl Eq for ResourceFiles {}

impl Hash for ResourceFiles {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let mut files: Vec<_> = self.iter().collect();
        files.sort_unstable_by(|a, b| a.path().cmp(b.path()));
        files.hash(state);
    }
}
