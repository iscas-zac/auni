mod java;

pub use java::JavaSourceAnalyzer;
pub use java::JavaMethodInfo;
pub use java::JavaClassInfo;
pub use java::JavaFieldInfo;
pub use java::JavaSourceAnalysisTask;

use crate::graph::Graph;
use crate::location::FileId;

pub trait SourceAnalyzer {
    fn parse_file(&self, source_code: &str, file_id: FileId, graph: &Graph) -> Result<(), String>;
    
    fn get_language_name(&self) -> &str;
}
