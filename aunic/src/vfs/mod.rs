mod filesystem;

use crate::location::FileId;
use dashmap::DashMap;
use line_index::{LineCol, LineIndex, TextSize};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

pub use filesystem::{FileSystem, RealFs};

#[cfg(test)]
pub use filesystem::MockFs;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileState {
    Clean { commit_sha: String },
    UnsavedBuffer { editor_version: u32 },
}

#[derive(Debug, Clone)]
pub struct FileData {
    pub state: FileState,
    pub content: Arc<String>,
    pub line_index: Arc<LineIndex>,
}

impl FileData {
    pub fn new(content: String, state: FileState) -> Self {
        let line_index = Arc::new(LineIndex::new(&content));
        let content = Arc::new(content);
        Self {
            state,
            content,
            line_index,
        }
    }

    pub fn update_content(&mut self, content: String, state: FileState) {
        self.line_index = Arc::new(LineIndex::new(&content));
        self.content = Arc::new(content);
        self.state = state;
    }

    pub fn offset_to_line_col(&self, offset: usize) -> Option<LineCol> {
        Some(self.line_index.line_col(TextSize::from(offset as u32)))
    }

    pub fn line_col_to_offset(&self, line: u32, col: u32) -> Option<usize> {
        let line_col = LineCol { line, col };
        self.line_index
            .offset(line_col)
            .map(|ts| usize::from(ts))
    }
}

pub struct Vfs {
    files: DashMap<FileId, FileData>,
    paths: DashMap<FileId, PathBuf>,
    fs: Arc<dyn FileSystem>,
}

impl Vfs {
    pub fn new(fs: Arc<dyn FileSystem>) -> Self {
        Self {
            files: DashMap::new(),
            paths: DashMap::new(),
            fs,
        }
    }

    pub fn insert(&self, file_id: FileId, path: PathBuf, content: String, state: FileState) {
        let data = FileData::new(content, state);
        self.files.insert(file_id, data);
        self.paths.insert(file_id, path);
    }

    pub fn get(&self, file_id: FileId) -> Option<FileData> {
        if self.files.contains_key(&file_id) {
            return self.files.get(&file_id).map(|v| v.clone());
        }

        let path = self.paths.get(&file_id)?.clone();
        let content = self.fs.read_file(&path).ok()?;
        let data = FileData::new(content, FileState::Clean {
            commit_sha: String::new(),
        });
        self.files.insert(file_id, data.clone());
        Some(data)
    }

    pub fn get_content(&self, file_id: FileId) -> Option<Arc<String>> {
        self.get(file_id).map(|d| d.content)
    }

    pub fn get_line_index(&self, file_id: FileId) -> Option<Arc<LineIndex>> {
        self.get(file_id).map(|d| d.line_index)
    }

    pub fn update(&self, file_id: FileId, content: String, state: FileState) {
        if let Some(mut data) = self.files.get_mut(&file_id) {
            data.update_content(content, state);
        }
    }

    pub fn update_state(&self, file_id: FileId, state: FileState) {
        if let Some(mut data) = self.files.get_mut(&file_id) {
            data.state = state;
        }
    }

    pub fn remove(&self, file_id: FileId) {
        self.files.remove(&file_id);
        self.paths.remove(&file_id);
    }

    pub fn clear(&self) {
        self.files.clear();
        self.paths.clear();
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn contains(&self, file_id: FileId) -> bool {
        self.files.contains_key(&file_id)
    }

    pub fn list_files(&self) -> Vec<FileId> {
        self.files.iter().map(|kv| *kv.key()).collect()
    }
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new(Arc::new(RealFs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_state() {
        let state = FileState::Clean {
            commit_sha: "abc123".to_string(),
        };
        assert!(matches!(state, FileState::Clean { .. }));

        let state = FileState::UnsavedBuffer { editor_version: 1 };
        assert!(matches!(state, FileState::UnsavedBuffer { .. }));
    }

    #[test]
    fn test_file_data() {
        let content = "line1\nline2\nline3".to_string();
        let data = FileData::new(content.clone(), FileState::Clean {
            commit_sha: "abc".to_string(),
        });

        assert_eq!(*data.content, content);

        let line_col = data.offset_to_line_col(0).unwrap();
        assert_eq!(line_col.line, 0);
        assert_eq!(line_col.col, 0);

        let line_col = data.offset_to_line_col(6).unwrap();
        assert_eq!(line_col.line, 1);
        assert_eq!(line_col.col, 0);

        let offset = data.line_col_to_offset(1, 0).unwrap();
        assert_eq!(offset, 6);
    }

    #[test]
    fn test_vfs() {
        let vfs = Vfs::new(Arc::new(MockFs::new()));
        let file_id = FileId(1);
        let content = "test content".to_string();

        vfs.insert(
            file_id,
            PathBuf::from("/test/file.txt"),
            content.clone(),
            FileState::Clean {
                commit_sha: "abc123".to_string(),
            },
        );

        assert_eq!(vfs.len(), 1);
        assert!(vfs.contains(file_id));

        let retrieved = vfs.get_content(file_id).unwrap();
        assert_eq!(*retrieved, content);

        vfs.remove(file_id);
        assert_eq!(vfs.len(), 0);
        assert!(!vfs.contains(file_id));
    }

    #[test]
    fn test_vfs_update() {
        let vfs = Vfs::new(Arc::new(MockFs::new()));
        let file_id = FileId(1);

        vfs.insert(
            file_id,
            PathBuf::from("/test/file.txt"),
            "original".to_string(),
            FileState::Clean {
                commit_sha: "v1".to_string(),
            },
        );

        vfs.update(
            file_id,
            "updated".to_string(),
            FileState::UnsavedBuffer { editor_version: 1 },
        );

        let content = vfs.get_content(file_id).unwrap();
        assert_eq!(*content, "updated");

        let data = vfs.get(file_id).unwrap();
        assert!(matches!(data.state, FileState::UnsavedBuffer { .. }));
    }

    #[test]
    fn test_vfs_caching() {
        let mut mock_fs = MockFs::new();
        mock_fs.insert("/test/file.txt", "original content".to_string());
        let fs = Arc::new(mock_fs);
        
        let vfs = Vfs::new(fs.clone());
        let file_id = FileId(1);
        
        vfs.paths.insert(file_id, PathBuf::from("/test/file.txt"));
        
        let content1 = vfs.get_content(file_id).unwrap();
        assert_eq!(*content1, "original content");
        
        let cached_data = vfs.files.get(&file_id).unwrap();
        assert_eq!(*cached_data.content, "original content");
    }

    #[test]
    fn test_vfs_buffer_modification() {
        let mock_fs = MockFs::new();
        let vfs = Vfs::new(Arc::new(mock_fs));
        let file_id = FileId(1);
        
        vfs.insert(
            file_id,
            PathBuf::from("/test/file.txt"),
            "original".to_string(),
            FileState::Clean {
                commit_sha: "v1".to_string(),
            },
        );
        
        vfs.update(
            file_id,
            "modified in buffer".to_string(),
            FileState::UnsavedBuffer { editor_version: 1 },
        );
        
        let content = vfs.get_content(file_id).unwrap();
        assert_eq!(*content, "modified in buffer");
        
        let data = vfs.get(file_id).unwrap();
        assert!(matches!(data.state, FileState::UnsavedBuffer { editor_version: 1 }));
    }

    #[test]
    fn test_vfs_save_and_discard() {
        let mut mock_fs = MockFs::new();
        mock_fs.insert("/test/file.txt", "original".to_string());
        let fs = Arc::new(mock_fs);
        
        let vfs = Vfs::new(fs);
        let file_id = FileId(1);
        
        vfs.insert(
            file_id,
            PathBuf::from("/test/file.txt"),
            "original".to_string(),
            FileState::Clean {
                commit_sha: "v1".to_string(),
            },
        );
        
        vfs.update(
            file_id,
            "modified".to_string(),
            FileState::UnsavedBuffer { editor_version: 1 },
        );
        
        vfs.files.remove(&file_id);
        vfs.update_state(file_id, FileState::Clean {
            commit_sha: "v2".to_string(),
        });
        
        let data = vfs.get(file_id).unwrap();
        assert!(matches!(data.state, FileState::Clean { .. }));
    }

    #[test]
    fn test_line_col_conversion_with_unicode() {
        let content = "Hello 世界\nLine 2".to_string();
        let data = FileData::new(content.clone(), FileState::Clean {
            commit_sha: "v1".to_string(),
        });
        
        let line_col = data.offset_to_line_col(0).unwrap();
        assert_eq!(line_col.line, 0);
        assert_eq!(line_col.col, 0);
        
        let line_col = data.offset_to_line_col(6).unwrap();
        assert_eq!(line_col.line, 0);
        assert_eq!(line_col.col, 6);
        
        let offset = data.line_col_to_offset(0, 6).unwrap();
        assert_eq!(offset, 6);
    }

    #[test]
    fn test_line_col_conversion_with_emoji() {
        let content = "🎉 Hello\n🌍 World".to_string();
        let data = FileData::new(content.clone(), FileState::Clean {
            commit_sha: "v1".to_string(),
        });
        
        let line_col = data.offset_to_line_col(0).unwrap();
        assert_eq!(line_col.line, 0);
        assert_eq!(line_col.col, 0);
        
        let offset = data.line_col_to_offset(0, 0).unwrap();
        assert_eq!(offset, 0);
    }
}
