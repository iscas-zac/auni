#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
BUILD_DIR="${SCRIPT_DIR}/build"
mkdir -p "${BUILD_DIR}"

CONDA_PREFIX="${CONDA_PREFIX:-$(pixi info 2>/dev/null | grep 'Environment path' | awk '{print $NF}')}"
if [ -z "${CONDA_PREFIX}" ]; then
    echo "ERROR: Cannot determine CONDA_PREFIX" >&2
    exit 1
fi

CLANG_CXX="${CONDA_PREFIX}/bin/clang++"
if [ ! -x "${CLANG_CXX}" ]; then
    echo "ERROR: clang++ not found at ${CLANG_CXX}" >&2
    exit 1
fi

echo "Building auni-clang-worker with ${CLANG_CXX}..."

"${CLANG_CXX}" -std=c++17 \
    -O2 \
    -I"${CONDA_PREFIX}/include" \
    -o "${BUILD_DIR}/auni-clang-worker" \
    "${SCRIPT_DIR}/clang_worker.cpp" \
    -lclang \
    -Wl,-rpath,"${CONDA_PREFIX}/lib" \
    -L"${CONDA_PREFIX}/lib"

echo "Build complete: ${BUILD_DIR}/auni-clang-worker"
