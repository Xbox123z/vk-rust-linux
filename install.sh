#!/usr/bin/env bash
# 安装 vk-rust-linux 到 ~/.local（无需 root）
set -euo pipefail
cd "$(dirname "$0")"
BIN_SRC=""
if [ -x "./vk-rust-linux" ]; then BIN_SRC="./vk-rust-linux";
elif [ -x "./target/release/vk-rust-linux" ]; then BIN_SRC="./target/release/vk-rust-linux";
else echo "找不到二进制：请先 cargo build --release，或在解压的发布包目录运行本脚本"; exit 1; fi
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
install -m 755 "$BIN_SRC" "$HOME/.local/bin/vk-rust-linux"
install -m 644 assets/vk-rust-linux.desktop "$HOME/.local/share/applications/vk-rust-linux.desktop"
install -m 644 assets/vk-rust-linux.svg "$HOME/.local/share/icons/hicolor/scalable/apps/vk-rust-linux.svg"
echo "安装完成：$HOME/.local/bin/vk-rust-linux"
echo "确保 ~/.local/bin 在 PATH 里，然后运行 vk-rust-linux；或在应用菜单找 VK Rust Linux。"
echo "自检：vk-rust-linux --check"
