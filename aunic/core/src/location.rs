use lasso::Key;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileId(pub u32);

impl From<FileId> for u32 {
    fn from(file_id: FileId) -> u32 {
        file_id.0
    }
}

impl From<u32> for FileId {
    fn from(id: u32) -> FileId {
        FileId(id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FilePosition {
    pub file_id: FileId,
    pub range: TextRange,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextRange {
    pub start: TextPosition,
    pub end: TextPosition,
}

impl TextRange {
    pub fn new(start: TextPosition, end: TextPosition) -> Self {
        Self { start, end }
    }

    pub fn from_offsets(start_offset: usize, end_offset: usize) -> Self {
        Self {
            start: TextPosition::from_offset(start_offset),
            end: TextPosition::from_offset(end_offset),
        }
    }

    pub fn len(&self) -> usize {
        self.end.offset - self.start.offset
    }

    pub fn is_empty(&self) -> bool {
        self.start.offset == self.end.offset
    }

    pub fn contains(&self, offset: usize) -> bool {
        self.start.offset <= offset && offset < self.end.offset
    }

    pub fn contains_inclusive(&self, offset: usize) -> bool {
        self.start.offset <= offset && offset <= self.end.offset
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextPosition {
    pub line: u32,
    pub column: u32,
    pub offset: usize,
}

impl TextPosition {
    pub fn new(line: u32, column: u32, offset: usize) -> Self {
        Self { line, column, offset }
    }

    pub fn from_offset(offset: usize) -> Self {
        Self {
            line: 0,
            column: 0,
            offset,
        }
    }

    pub fn from_line_col(line: u32, column: u32) -> Self {
        Self {
            line,
            column,
            offset: 0,
        }
    }
}

impl From<lsp_types::Position> for TextPosition {
    fn from(pos: lsp_types::Position) -> Self {
        Self {
            line: pos.line,
            column: pos.character,
            offset: 0,
        }
    }
}

impl From<TextPosition> for lsp_types::Position {
    fn from(pos: TextPosition) -> Self {
        Self {
            line: pos.line,
            character: pos.column,
        }
    }
}

impl From<lsp_types::Range> for TextRange {
    fn from(range: lsp_types::Range) -> Self {
        Self {
            start: TextPosition::from(range.start),
            end: TextPosition::from(range.end),
        }
    }
}

impl From<TextRange> for lsp_types::Range {
    fn from(range: TextRange) -> Self {
        Self {
            start: range.start.into(),
            end: range.end.into(),
        }
    }
}

impl From<lsp_types::Location> for FilePosition {
    fn from(loc: lsp_types::Location) -> Self {
        Self {
            file_id: FileId(0),
            range: TextRange::from(loc.range),
        }
    }
}

pub struct LocationBuilder {
    interner: lasso::Rodeo<lasso::Spur>,
    file_id_counter: u32,
}

impl LocationBuilder {
    pub fn new() -> Self {
        Self {
            interner: lasso::Rodeo::new(),
            file_id_counter: 0,
        }
    }

    pub fn get_or_intern(&mut self, path: &str) -> FileId {
        let key = self.interner.get_or_intern(path);
        FileId(key.into_usize() as u32)
    }

    pub fn resolve(&self, file_id: FileId) -> Option<&str> {
        let spur = lasso::Spur::try_from_usize(file_id.0 as usize)?;
        Some(self.interner.resolve(&spur))
    }

    pub fn file_position(&mut self, path: &str, range: TextRange) -> FilePosition {
        let file_id = self.get_or_intern(path);
        FilePosition { file_id, range }
    }
}

impl Default for LocationBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_id() {
        let id = FileId(42);
        assert_eq!(u32::from(id), 42);
        assert_eq!(FileId::from(42), id);
    }

    #[test]
    fn test_text_range() {
        let range = TextRange::from_offsets(10, 20);
        assert_eq!(range.len(), 10);
        assert!(!range.is_empty());
        assert!(range.contains(15));
        assert!(!range.contains(5));
        assert!(!range.contains(25));
    }

    #[test]
    fn test_location_builder() {
        let mut builder = LocationBuilder::new();
        
        let id1 = builder.get_or_intern("/path/to/file.rs");
        let id2 = builder.get_or_intern("/path/to/file.rs");
        assert_eq!(id1, id2);
        
        let id3 = builder.get_or_intern("/path/to/other.rs");
        assert_ne!(id1, id3);
        
        assert_eq!(builder.resolve(id1), Some("/path/to/file.rs"));
        assert_eq!(builder.resolve(id3), Some("/path/to/other.rs"));
    }
}
