#!/usr/bin/env bash
# 构建 release 并打包 tar.gz 到 dist/
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
ARCH="$(uname -m)"
PKG="vk-rust-linux-${VERSION}-linux-${ARCH}"
mkdir -p "dist/${PKG}/assets"
cp target/release/vk-rust-linux "dist/${PKG}/"
cp README.md install.sh "dist/${PKG}/"
cp assets/vk-rust-linux.desktop assets/vk-rust-linux.svg "dist/${PKG}/assets/"
tar -C dist -czf "dist/${PKG}.tar.gz" "${PKG}"
echo "打包完成：dist/${PKG}.tar.gz"
ls -lh "dist/${PKG}.tar.gz"
