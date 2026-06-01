#include <jni.h>
#include <string.h>
#include <stdlib.h>

class NativeHelper {
public:
    static jint safeAdd(JNIEnv *env, jobject obj, jint a, jint b);
    static jstring formatOutput(JNIEnv *env, jobject obj, jstring input);
};

jint NativeHelper::safeAdd(JNIEnv *env, jobject obj, jint a, jint b) {
    jint result = a + b;
    return result;
}

jstring NativeHelper::formatOutput(JNIEnv *env, jobject obj, jstring input) {
    const char *str = env->GetStringUTFChars(input, NULL);
    std::string result = "CPP: ";
    result += str;
    env->ReleaseStringUTFChars(input, str);
    return env->NewStringUTF(result.c_str());
}
