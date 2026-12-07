//! Resource abstraction. Spring: `org.springframework.core.io`.
//!
//! There is no runtime classpath: `classpath:` resources are embedded into the binary at
//! compile time with [`classpath_resource!`](crate::classpath_resource) (which wraps
//! `include_bytes!`) and registered with a [`DefaultResourceLoader`]. `file:` resources and
//! plain paths are read from disk.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

/// Spring: `org.springframework.core.io.Resource`.
pub trait Resource: Send + Sync + fmt::Debug {
    /// Spring: `Resource#exists`.
    fn exists(&self) -> bool;
    /// Spring: `Resource#isReadable`.
    fn is_readable(&self) -> bool {
        self.exists()
    }
    /// Spring: `Resource#isOpen` (true for one-shot streams).
    fn is_open(&self) -> bool {
        false
    }
    /// Spring: `Resource#getContentAsByteArray`.
    fn content_as_bytes(&self) -> io::Result<Vec<u8>>;
    /// Spring: `Resource#getContentAsString` (UTF-8).
    fn content_as_string(&self) -> io::Result<String> {
        String::from_utf8(self.content_as_bytes()?)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
    /// Spring: `Resource#getDescription`.
    fn description(&self) -> String;
    /// Spring: `Resource#getFilename`.
    fn filename(&self) -> Option<String> {
        None
    }
    /// Spring: `Resource#contentLength`.
    fn content_length(&self) -> io::Result<u64> {
        Ok(self.content_as_bytes()?.len() as u64)
    }
    /// Spring: `Resource#createRelative`.
    fn create_relative(&self, relative_path: &str) -> io::Result<Box<dyn Resource>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "Cannot create a relative resource '{relative_path}' for {}",
                self.description()
            ),
        ))
    }
}

/// In-memory resource. Spring: `org.springframework.core.io.ByteArrayResource`.
#[derive(Clone, PartialEq, Eq)]
pub struct ByteArrayResource {
    bytes: Arc<[u8]>,
    description: String,
}

impl ByteArrayResource {
    /// Spring: `new ByteArrayResource(byte[])`.
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self::with_description(bytes, "resource loaded from byte array")
    }

    /// Spring: `new ByteArrayResource(byte[], String)`.
    pub fn with_description(bytes: impl Into<Vec<u8>>, description: &str) -> Self {
        ByteArrayResource {
            bytes: bytes.into().into(),
            description: description.to_string(),
        }
    }
}

impl fmt::Debug for ByteArrayResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.description())
    }
}

impl Resource for ByteArrayResource {
    fn exists(&self) -> bool {
        true
    }
    fn content_as_bytes(&self) -> io::Result<Vec<u8>> {
        Ok(self.bytes.to_vec())
    }
    fn description(&self) -> String {
        format!("Byte array resource [{}]", self.description)
    }
}

/// Normalizes a slash path (removes `.` and resolves `..`). Spring: `StringUtils.cleanPath`.
pub fn clean_path(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let absolute = path.starts_with('/');
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            p => parts.push(p),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else {
        joined
    }
}

/// Spring: `StringUtils.applyRelativePath`.
pub fn apply_relative_path(path: &str, relative: &str) -> String {
    match path.rfind('/') {
        Some(i) => {
            let mut base = path[..i].to_string();
            if !relative.starts_with('/') {
                base.push('/');
            }
            base + relative
        }
        None => relative.to_string(),
    }
}

/// Shared map of embedded `classpath:` resources (normalized path -> bytes).
type EmbeddedMap = Arc<RwLock<HashMap<String, &'static [u8]>>>;

/// A resource compiled into the binary. Spring: `org.springframework.core.io.ClassPathResource`.
#[derive(Clone)]
pub struct ClassPathResource {
    path: String,
    bytes: Option<&'static [u8]>,
    registry: Option<EmbeddedMap>,
}

impl ClassPathResource {
    /// A resource with embedded content (normally created by [`classpath_resource!`](crate::classpath_resource)).
    pub fn embedded(path: &str, bytes: &'static [u8]) -> Self {
        ClassPathResource {
            path: clean_path(path.trim_start_matches('/')),
            bytes: Some(bytes),
            registry: None,
        }
    }

    /// The normalized path (no leading slash). Spring: `ClassPathResource#getPath`.
    pub fn path(&self) -> &str {
        &self.path
    }
}

impl PartialEq for ClassPathResource {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

impl fmt::Debug for ClassPathResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.description())
    }
}

impl Resource for ClassPathResource {
    fn exists(&self) -> bool {
        self.bytes.is_some()
    }
    fn content_as_bytes(&self) -> io::Result<Vec<u8>> {
        self.bytes.map(|b| b.to_vec()).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "{} cannot be opened because it does not exist",
                    self.description()
                ),
            )
        })
    }
    fn description(&self) -> String {
        format!("class path resource [{}]", self.path)
    }
    fn filename(&self) -> Option<String> {
        self.path.rsplit('/').next().map(str::to_string)
    }
    fn create_relative(&self, relative_path: &str) -> io::Result<Box<dyn Resource>> {
        let path = clean_path(&apply_relative_path(&self.path, relative_path));
        let bytes = self.registry.as_ref().and_then(|r| {
            r.read()
                .unwrap_or_else(|e| e.into_inner())
                .get(&path)
                .copied()
        });
        Ok(Box::new(ClassPathResource {
            path,
            bytes,
            registry: self.registry.clone(),
        }))
    }
}

/// Embeds `<crate>/<path>` (relative to the calling crate's `CARGO_MANIFEST_DIR`) as a
/// classpath resource named `name`.
///
/// Spring: replaces loading `classpath:<name>` from the class path at runtime.
#[macro_export]
macro_rules! classpath_resource {
    ($name:literal, $path:literal) => {
        $crate::io::ClassPathResource::embedded(
            $name,
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)),
        )
    };
}

/// File-system resource. Spring: `org.springframework.core.io.FileSystemResource`.
#[derive(Clone, PartialEq, Eq)]
pub struct FileSystemResource {
    path: PathBuf,
    is_dir_path: bool,
}

impl FileSystemResource {
    /// Spring: `new FileSystemResource(String)`; the path is normalized.
    pub fn new(path: impl AsRef<Path>) -> Self {
        let raw = path.as_ref().to_string_lossy();
        FileSystemResource {
            is_dir_path: raw.ends_with('/'),
            path: normalize(path.as_ref()),
        }
    }

    /// Spring: `FileSystemResource#getFilePath`.
    pub fn file_path(&self) -> &Path {
        &self.path
    }
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

impl fmt::Debug for FileSystemResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.description())
    }
}

impl Resource for FileSystemResource {
    fn exists(&self) -> bool {
        self.path.exists()
    }
    fn is_readable(&self) -> bool {
        self.path.is_file() && std::fs::File::open(&self.path).is_ok()
    }
    fn content_as_bytes(&self) -> io::Result<Vec<u8>> {
        std::fs::read(&self.path)
    }
    fn description(&self) -> String {
        let abs = std::path::absolute(&self.path).unwrap_or_else(|_| self.path.clone());
        format!("file [{}]", abs.display())
    }
    fn filename(&self) -> Option<String> {
        self.path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
    }
    fn content_length(&self) -> io::Result<u64> {
        Ok(std::fs::metadata(&self.path)?.len())
    }
    fn create_relative(&self, relative_path: &str) -> io::Result<Box<dyn Resource>> {
        let mut base = self.path.to_string_lossy().replace('\\', "/");
        if self.is_dir_path {
            base.push('/');
        }
        Ok(Box::new(FileSystemResource::new(apply_relative_path(
            &base,
            relative_path,
        ))))
    }
}

/// Spring: `org.springframework.core.io.ResourceLoader`.
pub trait ResourceLoader: Send + Sync {
    /// Spring: `ResourceLoader#getResource`. Never fails; check [`Resource::exists`].
    fn get_resource(&self, location: &str) -> Box<dyn Resource>;
}

/// Spring: `org.springframework.core.io.DefaultResourceLoader`.
///
/// `classpath:x` resolves against embedded resources registered with
/// [`register`](Self::register); `file:x` and plain locations resolve to the file system.
#[derive(Default, Clone)]
pub struct DefaultResourceLoader {
    embedded: EmbeddedMap,
}

impl DefaultResourceLoader {
    /// Empty loader.
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes an embedded resource available under `classpath:<path>`.
    pub fn register(&self, resource: ClassPathResource) {
        if let Some(bytes) = resource.bytes {
            self.embedded
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .insert(resource.path, bytes);
        }
    }
}

impl ResourceLoader for DefaultResourceLoader {
    fn get_resource(&self, location: &str) -> Box<dyn Resource> {
        if let Some(path) = location.strip_prefix("classpath:") {
            let path = clean_path(path.trim_start_matches('/'));
            let bytes = self
                .embedded
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get(&path)
                .copied();
            return Box::new(ClassPathResource {
                path,
                bytes,
                registry: Some(self.embedded.clone()),
            });
        }
        let path = location.strip_prefix("file:").unwrap_or(location);
        Box::new(FileSystemResource::new(path))
    }
}
