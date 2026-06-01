#!/bin/bash

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
JAVA_SRC="$SCRIPT_DIR/java-src"
C_SRC="$SCRIPT_DIR/c-src"
BUILD_DIR="$SCRIPT_DIR/build"
JAR_FILE="$SCRIPT_DIR/jni-example.jar"

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/classes"

echo "Compiling Java sources..."
find "$JAVA_SRC" -name "*.java" > "$BUILD_DIR/sources.txt"
javac -d "$BUILD_DIR/classes" @"$BUILD_DIR/sources.txt"

if [ $? -ne 0 ]; then
    echo "Java compilation failed"
    exit 1
fi

echo "Generating JNI headers..."
javac -h "$C_SRC" -d "$BUILD_DIR/classes" "$JAVA_SRC/com/example/jni/NativeCalculator.java"

echo "Creating JAR file..."
jar cf "$JAR_FILE" -C "$BUILD_DIR/classes" .

echo "JAR file created: $JAR_FILE"
echo "JNI headers generated in: $C_SRC"

rm -rf "$BUILD_DIR"
echo "Done."
