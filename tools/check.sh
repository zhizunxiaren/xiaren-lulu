#!/bin/bash
# 出新版之前的全部检查，一项不少。平时用 tools/quick.sh，只跑和改动有关的。
#   bash tools/check.sh          全部
#   bash tools/quick.sh again    改完以后，只重跑没过的
# 怎么排队、哪些要单独计时，写在 .config/nextest.toml。tests 里新加的文件会自己算进来。
cd "$(dirname "$0")/.." || exit 1
. tools/nextest.sh
s=$SECONDS
printf '\nall()\n' >target/nextest/last
"${run[@]}" run --release --workspace --cargo-quiet; bad=$?
echo "用了 $(((SECONDS - s) / 60)) 分钟"
# 压力场景量出来的数，过了也看一眼
cargo test --release --test stress --quiet -- --nocapture --test-threads 1 2>/dev/null | grep "步，中位"
[ $bad = 0 ] && echo "都过了" || { echo "有没过的，上面列出来了。改完只重跑它们：bash tools/quick.sh again"; exit 1; }
