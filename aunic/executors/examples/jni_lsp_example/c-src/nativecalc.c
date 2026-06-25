#include <jni.h>
#include <string.h>
#include <stdlib.h>

JNIEXPORT jint JNICALL Java_com_example_jni_NativeCalculator_add(JNIEnv *env, jobject obj, jint a, jint b) {
    return a + b;
}

JNIEXPORT jint JNICALL Java_com_example_jni_NativeCalculator_multiply(JNIEnv *env, jobject obj, jint a, jint b) {
    return a * b;
}

JNIEXPORT jstring JNICALL Java_com_example_jni_NativeCalculator_processString(JNIEnv *env, jobject obj, jstring input) {
    const char *str = (*env)->GetStringUTFChars(env, input, NULL);
    int len = strlen(str);
    char *result = (char *)malloc(len + 4);
    snprintf(result, len + 4, "[%s]", str);
    (*env)->ReleaseStringUTFChars(env, input, str);
    jstring ret = (*env)->NewStringUTF(env, result);
    free(result);
    return ret;
}

JNIEXPORT jdouble JNICALL Java_com_example_jni_NativeCalculator_computeFactorial(JNIEnv *env, jobject obj, jint n) {
    if (n <= 1) return 1.0;
    double result = 1.0;
    for (int i = 2; i <= n; i++) {
        result *= i;
    }
    return result;
}
