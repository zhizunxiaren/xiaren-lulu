#!/bin/bash
# 打包 Windows 版到 dist/：绿色版 win64.zip 和安装程序 灰湾岛-版本-安装.exe。先跑过 tools/check.sh 和 tools/setup.sh win
set -e
cd "$(dirname "$0")/.."
cargo build --release --bin lulu --bin lulu-ai --target x86_64-pc-windows-gnu
rm -rf dist/huiwan-island dist/*安装.exe && mkdir -p dist/huiwan-island
cp -r content docs/说明.txt docs/换一种显示方式.bat dist/huiwan-island/
# 画面程序也放一份在内容文件夹里，改了马上换上
cp engine/src/view/{scene,post}.wgsl dist/huiwan-island/content/
# lulu-ai 是 AI 用来连游戏的
cp target/x86_64-pc-windows-gnu/release/{lulu,lulu-ai}.exe dist/huiwan-island/
x86_64-w64-mingw32-strip dist/huiwan-island/{lulu,lulu-ai}.exe
(cd dist && rm -f win64.zip && python3 -m zipfile -c win64.zip huiwan-island)
ver=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# 说明里有中文文件名，语言环境不是 UTF-8 时 makensis 会崩
LC_ALL=C.UTF-8 makensis -V2 -DVER="$ver" -DDIR="$PWD/dist/huiwan-island" -DOUT="$PWD/dist/灰湾岛-$ver-安装.exe" tools/setup.nsi
ls -la dist/win64.zip "dist/灰湾岛-$ver-安装.exe" dist/huiwan-island
