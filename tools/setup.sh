#!/bin/bash
# 在一台新的 Linux 机器上装好编译和截图需要的东西。装过的会跳过。
set -e
if ! command -v cargo >/dev/null; then
  curl -sSf https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init -o /tmp/rustup-init
  chmod +x /tmp/rustup-init && /tmp/rustup-init -y --profile minimal
fi
. "$HOME/.cargo/env" 2>/dev/null || true
apt-get update -qq
apt-get install -y --no-install-recommends mesa-vulkan-drivers fonts-noto-cjk libasound2-dev pkg-config
# 只有打包 Windows 版才需要：sh tools/setup.sh win
if [ "$1" = win ]; then
  rustup target add x86_64-pc-windows-gnu
  apt-get install -y --no-install-recommends gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 nsis
fi
