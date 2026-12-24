#!/bin/bash
# 打包 Windows 版到 dist/。先跑过 tools/check.sh 和 tools/setup.sh win
set -e
cd "$(dirname "$0")/.."
cargo build --release --bin lulu --target x86_64-pc-windows-gnu
rm -rf dist/huiwan-island && mkdir -p dist/huiwan-island
cp -r content docs/说明.txt docs/换一种显示方式.bat dist/huiwan-island/
cp target/x86_64-pc-windows-gnu/release/lulu.exe dist/huiwan-island/
x86_64-w64-mingw32-strip dist/huiwan-island/lulu.exe
(cd dist && rm -f win64.zip && python3 -m zipfile -c win64.zip huiwan-island)
ls -la dist/win64.zip dist/huiwan-island
