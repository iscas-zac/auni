#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
BUILD_DIR="${SCRIPT_DIR}/build"
GENERATED_DIR="${SCRIPT_DIR}/generated"
mkdir -p "${BUILD_DIR}"

CONDA_PREFIX="${CONDA_PREFIX:-$(pixi run bash -c 'echo $CONDA_PREFIX')}"
if [ -z "${CONDA_PREFIX}" ]; then
    CONDA_PREFIX="${HOME}/auni/auni_pixi/.pixi/envs/default"
fi

CLANG_CXX="${CONDA_PREFIX}/bin/clang++"
if [ ! -x "${CLANG_CXX}" ]; then
    echo "ERROR: clang++ not found at ${CLANG_CXX}" >&2
    exit 1
fi

export PKG_CONFIG_PATH="${CONDA_PREFIX}/lib/pkgconfig:${CONDA_PREFIX}/share/pkgconfig"

# Generate protobuf/gRPC C++ code if not already present
if [ ! -f "${GENERATED_DIR}/aunic.grpc.pb.h" ]; then
    echo "Generating protobuf/gRPC C++ code..."
    mkdir -p "${GENERATED_DIR}"
    protoc --proto_path="${SCRIPT_DIR}/../proto" \
        --cpp_out="${GENERATED_DIR}" \
        --grpc_out="${GENERATED_DIR}" \
        --plugin=protoc-gen-grpc="$(which grpc_cpp_plugin)" \
        "${SCRIPT_DIR}/../proto/aunic.proto"
fi

echo "Building auni-clang-worker with ${CLANG_CXX}..."

# Use pkg-config to get correct link flags for grpc++ and protobuf
GRPC_LIBS=$(pkg-config --libs grpc++)
PROTOBUF_LIBS=$(pkg-config --libs protobuf)

"${CLANG_CXX}" -std=c++17 \
    -O2 \
    -I"${CONDA_PREFIX}/include" \
    -I"${GENERATED_DIR}" \
    -o "${BUILD_DIR}/auni-clang-worker" \
    "${SCRIPT_DIR}/clang_worker.cpp" \
    "${SCRIPT_DIR}/aunic_worker.cpp" \
    "${SCRIPT_DIR}/cfg_builder.cpp" \
    "${SCRIPT_DIR}/stmt_processor.cpp" \
    "${SCRIPT_DIR}/cfg_utils.cpp" \
    "${GENERATED_DIR}/aunic.pb.cc" \
    "${GENERATED_DIR}/aunic.grpc.pb.cc" \
    -lclang \
    ${GRPC_LIBS} \
    ${PROTOBUF_LIBS} \
    -Wl,-rpath,"${CONDA_PREFIX}/lib" \
    -lpthread

echo "Build complete: ${BUILD_DIR}/auni-clang-worker"
