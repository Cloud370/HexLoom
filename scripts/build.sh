#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
CEF_HEADERS_COMMIT="2a1ccec5de889b0977b4963c1d29f371affb1516"

if [ -z "${LIBCLANG_PATH:-}" ]; then
  found_libclang="$(find /usr/lib /usr/local/lib -maxdepth 4 -name 'libclang*.so*' 2>/dev/null | head -n 1 || true)"
  if [ -n "${found_libclang}" ]; then
    export LIBCLANG_PATH="$(dirname "${found_libclang}")"
  fi
fi

if [ ! -f third_party/cef/include/cef_version.h ]; then
  echo "[0/2] Fetching pinned CEF 5359 CAPI headers (${CEF_HEADERS_COMMIT})..."
  mkdir -p third_party/cef
  git -C third_party/cef init -q
  git -C third_party/cef remote add origin https://github.com/PenguLoader/cef-headers.git
  git -C third_party/cef fetch --depth 1 -q origin "${CEF_HEADERS_COMMIT}"
  git -C third_party/cef checkout -q --detach FETCH_HEAD
fi

mkdir -p dist

echo "[1/2] Building version.dll (CEF runtime core + entry library)..."
cargo build --locked --release --target x86_64-pc-windows-gnu -p hexloom-entry-version
cp "${TARGET_DIR}/x86_64-pc-windows-gnu/release/version.dll" dist/version.dll

echo "[2/2] Building single-file hexloom.exe (native Win32 GUI + CLI, embeds version.dll)..."
cargo build --locked --release --target x86_64-pc-windows-gnu -p hexloom-app
cp "${TARGET_DIR}/x86_64-pc-windows-gnu/release/hexloom.exe" dist/hexloom.exe

ls -lh dist/version.dll dist/hexloom.exe
