#include <jni.h>
#include <string.h>
#include <stdlib.h>
#include <math.h>

JNIEXPORT jint JNICALL Java_com_example_cfg_PathAnalyzer_classifyValue(JNIEnv *env, jobject obj, jint value) {
    if (value < 0) {
        return -1;
    } else if (value == 0) {
        return 0;
    } else if (value < 100) {
        return 1;
    } else {
        return 2;
    }
}

JNIEXPORT jint JNICALL Java_com_example_cfg_PathAnalyzer_sumWithGuard(JNIEnv *env, jobject obj, jintArray arr) {
    jint *body = (*env)->GetIntArrayElements(env, arr, NULL);
    jint len = (*env)->GetArrayLength(env, arr);
    jint sum = 0;

    for (int i = 0; i < len; i++) {
        if (body[i] > 0) {
            sum += body[i];
        } else {
            sum -= body[i];
        }
    }

    (*env)->ReleaseIntArrayElements(env, arr, body, 0);
    return sum;
}

JNIEXPORT jstring JNICALL Java_com_example_cfg_PathAnalyzer_dispatchCommand(JNIEnv *env, jobject obj, jstring cmd, jint arg) {
    const char *command = (*env)->GetStringUTFChars(env, cmd, NULL);
    char result[256];

    if (arg <= 0) {
        if (strcmp(command, "fibonacci") == 0) {
            jint a = 0, b = 1;
            for (int i = 0; i < -arg; i++) {
                jint tmp = a + b;
                a = b;
                b = tmp;
            }
            snprintf(result, sizeof(result), "fibonacci(%d) = %d", -arg, a);
        } else {
            snprintf(result, sizeof(result), "unsupported: %s for arg=%d", command, arg);
        }
    } else {
        if (strcmp(command, "square") == 0) {
            snprintf(result, sizeof(result), "square(%d) = %d", arg, arg * arg);
        } else if (strcmp(command, "cube") == 0) {
            snprintf(result, sizeof(result), "cube(%d) = %d", arg, arg * arg * arg);
        } else if (strcmp(command, "factorial") == 0) {
            jint fact = 1;
            for (int i = 2; i <= arg; i++) {
                fact *= i;
            }
            snprintf(result, sizeof(result), "factorial(%d) = %d", arg, fact);
        } else {
            snprintf(result, sizeof(result), "unsupported: %s for arg=%d", command, arg);
        }
    }

    (*env)->ReleaseStringUTFChars(env, cmd, command);
    return (*env)->NewStringUTF(env, result);
}

JNIEXPORT jdouble JNICALL Java_com_example_cfg_PathAnalyzer_iterativeSqrt(JNIEnv *env, jobject obj, jdouble value, jint iterations) {
    if (value <= 0.0) {
        return 0.0;
    }

    double guess = value / 2.0;
    int i = 0;

    while (i < iterations) {
        double prev = guess;
        guess = (guess + value / guess) / 2.0;

        double diff = guess - prev;
        if (diff < 0) diff = -diff;

        if (diff < 1e-10) {
            break;
        }
        i++;
    }

    return guess;
}

JNIEXPORT jint JNICALL Java_com_example_cfg_PathAnalyzer_nestedLoopSearch(JNIEnv *env, jobject obj, jintArray data, jint target) {
    jint *body = (*env)->GetIntArrayElements(env, data, NULL);
    jint len = (*env)->GetArrayLength(env, data);
    jint found = -1;

    for (int i = 0; i < len && found == -1; i++) {
        for (int j = i + 1; j < len && found == -1; j++) {
            if (body[i] + body[j] == target) {
                found = i;
            }
        }
    }

    (*env)->ReleaseIntArrayElements(env, data, body, 0);
    return found;
}
