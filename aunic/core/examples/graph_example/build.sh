#!/bin/bash

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
JAVA_SRC="$SCRIPT_DIR/java-src"
BUILD_DIR="$SCRIPT_DIR/build"
JAR_FILE="$SCRIPT_DIR/graph-example.jar"

rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR"

echo "Compiling Java sources..."
find "$JAVA_SRC" -name "*.java" > "$BUILD_DIR/sources.txt"

javac -d "$BUILD_DIR" @"$BUILD_DIR/sources.txt"

if [ $? -eq 0 ]; then
    echo "Creating JAR file..."
    jar cf "$JAR_FILE" -C "$BUILD_DIR" .
    echo "JAR file created: $JAR_FILE"
else
    echo "Compilation failed"
    exit 1
fi

rm -rf "$BUILD_DIR"
echo "Done."
