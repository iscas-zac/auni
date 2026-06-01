use std::io;
use std::path::Path;

pub trait FileSystem: Send + Sync {
    fn read_file(&self, path: &Path) -> io::Result<String>;
    fn file_exists(&self, path: &Path) -> bool;
}

pub struct RealFs;

impl FileSystem for RealFs {
    fn read_file(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn file_exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

#[cfg(test)]
pub struct MockFs {
    files: std::collections::HashMap<String, String>,
}

#[cfg(test)]
impl MockFs {
    pub fn new() -> Self {
        Self {
            files: std::collections::HashMap::new(),
        }
    }

    pub fn insert(&mut self, path: &str, content: String) {
        self.files.insert(path.to_string(), content);
    }

    pub fn update(&mut self, path: &str, content: String) {
        self.files.insert(path.to_string(), content);
    }

    pub fn remove(&mut self, path: &str) {
        self.files.remove(path);
    }
}

#[cfg(test)]
impl FileSystem for MockFs {
    fn read_file(&self, path: &Path) -> io::Result<String> {
        let path_str = path.to_string_lossy();
        self.files
            .get(path_str.as_ref())
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "File not found"))
    }

    fn file_exists(&self, path: &Path) -> bool {
        let path_str = path.to_string_lossy();
        self.files.contains_key(path_str.as_ref())
    }
}

#[cfg(test)]
impl Default for MockFs {
    fn default() -> Self {
        Self::new()
    }
}
