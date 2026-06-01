mod naming;
mod matching;

pub use naming::{
    jni_func_name_to_java_fqn,
    java_fqn_to_jni_func_name_prefix,
    is_jni_bridge_function,
    is_llvm_impl_function,
    split_java_fqn,
    JniNameComponents,
};

pub use matching::{
    jni_func_matches_java_method,
    find_jni_bridge_for_java_method,
    find_llvm_impl_for_jni_bridge,
    find_java_method_for_jni_bridge,
    find_callee_function_by_name,
};
