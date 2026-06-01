#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JniNameComponents {
    pub package: String,
    pub class_name: String,
    pub method_name: String,
}

pub fn is_jni_bridge_function(func_name: &str) -> bool {
    let before_paren = func_name.split('(').next().unwrap_or(func_name);
    before_paren.starts_with("Java_")
}

pub fn is_llvm_impl_function(func_name: &str) -> bool {
    let before_paren = func_name.split('(').next().unwrap_or(func_name);
    before_paren.starts_with("llvm_")
}

pub fn jni_func_name_to_java_fqn(jni_func_name: &str) -> Option<JniNameComponents> {
    let before_paren = jni_func_name.split('(').next().unwrap_or(jni_func_name);

    if !before_paren.starts_with("Java_") {
        return None;
    }

    let after_java = &before_paren[5..];
    let parts: Vec<&str> = after_java.split('_').collect();
    if parts.len() < 3 {
        return None;
    }

    let method_name = parts.last()?.to_string();
    let class_parts = &parts[..parts.len() - 1];

    let (package_parts, class_name) = if class_parts.len() > 1 {
        (
            class_parts[..class_parts.len() - 1].to_vec(),
            class_parts[class_parts.len() - 1].to_string(),
        )
    } else {
        (vec![], class_parts[0].to_string())
    };

    let package = package_parts.join(".");

    Some(JniNameComponents {
        package,
        class_name,
        method_name,
    })
}

pub fn java_fqn_to_jni_func_name_prefix(package: &str, class_name: &str, method_name: &str) -> String {
    let package_part = package.replace('.', "_");
    if package_part.is_empty() {
        format!("Java_{}_{}", class_name, method_name)
    } else {
        format!("Java_{}_{}_{}", package_part, class_name, method_name)
    }
}

pub fn split_java_fqn(fqn: &str) -> Option<(String, String, String)> {
    let before_paren = fqn.split('(').next().unwrap_or(fqn);

    let dot_pos = before_paren.rfind('.')?;
    let method_and_sig = &before_paren[dot_pos + 1..];

    let class_fqn = &before_paren[..dot_pos];
    let class_dot_pos = class_fqn.rfind('.')?;
    let package = class_fqn[..class_dot_pos].to_string();
    let class_name = class_fqn[class_dot_pos + 1..].to_string();

    Some((package, class_name, method_and_sig.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_jni_func_name_to_java_fqn() {
        let jni_name = "Java_org_opalj_fpcf_fixtures_xl_llvm_controlflow_interprocedural_unidirectional_NativeIdentityFunction_identity(JNIEnv*,jclass,jobject):jobject";
        let result = jni_func_name_to_java_fqn(jni_name).unwrap();
        assert_eq!(result.package, "org.opalj.fpcf.fixtures.xl.llvm.controlflow.interprocedural.unidirectional");
        assert_eq!(result.class_name, "NativeIdentityFunction");
        assert_eq!(result.method_name, "identity");
    }

    #[test]
    fn test_is_jni_bridge_function() {
        assert!(is_jni_bridge_function("Java_org_opalj_Foo_bar(int):int"));
        assert!(!is_jni_bridge_function("llvm_controlflow_Foo_bar(void*):void*"));
        assert!(!is_jni_bridge_function("regular_func(int):int"));
    }

    #[test]
    fn test_is_llvm_impl_function() {
        assert!(is_llvm_impl_function("llvm_controlflow_intraprocedural_unidirectional_NativeIdentityFunction_identity(void*):void*"));
        assert!(!is_llvm_impl_function("Java_org_opalj_Foo_bar(int):int"));
    }

    #[test]
    fn test_java_fqn_to_jni_prefix() {
        let prefix = java_fqn_to_jni_func_name_prefix(
            "org.opalj.fpcf.fixtures.xl.llvm.controlflow.interprocedural.unidirectional",
            "NativeIdentityFunction",
            "identity",
        );
        assert_eq!(prefix, "Java_org_opalj_fpcf_fixtures_xl_llvm_controlflow_interprocedural_unidirectional_NativeIdentityFunction_identity");
    }

    #[test]
    fn test_split_java_fqn() {
        let fqn = "org.opalj.fpcf.fixtures.xl.llvm.controlflow.interprocedural.unidirectional.NativeIdentityFunction.identity(Object):Object";
        let (package, class_name, method) = split_java_fqn(fqn).unwrap();
        assert_eq!(package, "org.opalj.fpcf.fixtures.xl.llvm.controlflow.interprocedural.unidirectional");
        assert_eq!(class_name, "NativeIdentityFunction");
        assert_eq!(method, "identity");
    }
}
