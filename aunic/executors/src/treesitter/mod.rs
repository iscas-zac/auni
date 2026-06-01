mod java;

pub use java::JavaSourceAnalyzer;
pub use java::JavaMethodInfo;
pub use java::JavaClassInfo;
pub use java::JavaFieldInfo;
pub use java::JavaSourceAnalysisTask;

mod c_cpp;
pub use c_cpp::{CppSourceAnalyzer, CFunctionInfo, CClassInfo, CppSourceAnalysisTask};

use aunic::graph::Graph;
use aunic::location::FileId;

pub trait SourceAnalyzer {
    fn parse_file(&self, source_code: &str, file_id: FileId, graph: &Graph) -> Result<(), String>;
    
    fn get_language_name(&self) -> &str;
}
