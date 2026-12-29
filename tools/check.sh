#!/bin/bash
# 出新版之前的全部检查。平时只跑和改动有关的几组，见 docs/routes.md。
cd "$(dirname "$0")/.." || exit 1
out=$(mktemp -d)
cargo test --release --workspace --no-run || exit 1
# world 里有计时的检查，单独先跑，免得被别的测试拖慢；量长途移动的那一项再单独跑
cargo test --release --test world -- --skip travel_is_smooth >"$out/world" 2>&1 || bad=1
cargo test --release --test world travel_is_smooth >"$out/world-timed" 2>&1 || bad=1
# 压力场景量每一步要算多久，一个一个来
cargo test --release --test stress -- --nocapture --test-threads 1 >"$out/stress" 2>&1 || bad=1
# rules 里这一项也计时
cargo test --release --test rules coming_back_is_smooth >"$out/rules-timed" 2>&1 || bad=1
# 内容更新那一帧也计时
cargo test --release --test renew big_changes_are_quick >"$out/renew-timed" 2>&1 || bad=1
# 飞奔时挪窗口那一帧也计时
cargo test --release --test stride running_far_is_smooth >"$out/stride-timed" 2>&1 || bad=1
cargo test --release --test pocket in_and_out_is_quick >"$out/pocket-timed" 2>&1 || bad=1
# 沼气连着烧、一大片熔岩也计时
cargo test --release --test marsh a_big_burst_is_quick >"$out/marsh-timed" 2>&1 || bad=1
cargo test --release --test look a_field_of_marsh_gas_burns_cheaply >"$out/look-timed" 2>&1 || bad=1
cargo test --release --test lava a_big_lake_is_cheap >"$out/lava-timed" 2>&1 || bad=1
# 长绳拉过一堆东西
cargo test --release --test line long_ropes_over_clutter_are_cheap >"$out/line-timed" 2>&1 || bad=1
# 一堆磁铁和铁块挤在一起
cargo test --release --test magnet a_pile_settles >"$out/magnet-timed" 2>&1 || bad=1
cargo test --release --test flow >"$out/flow" 2>&1 || bad=1
cargo test --release -p lulu-engine --lib stone_hammer_points_up_right >"$out/icon-timed" 2>&1 || bad=1
# 村民每一步要算多久
cargo test --release --test pace >"$out/pace" 2>&1 || bad=1
# 随机材料限定每种算多久，也单独跑
cargo test --release --test anything >"$out/anything" 2>&1 || bad=1
# 其余的不计时，一起跑
pids=()
cargo test --release -p lulu-engine --lib -- --skip stone_hammer_points_up_right >"$out/engine" 2>&1 & pids+=($!)
cargo test --release --lib >"$out/game" 2>&1 & pids+=($!)
# 剧情最长，头一批就开始；里面乱走乱试的那几项最慢，单独一份，免得排在最后才轮到
cargo test --release --test story -- wander:: >"$out/story-wander" 2>&1 & pids+=($!)
cargo test --release --test story -- --skip wander:: >"$out/story" 2>&1 & pids+=($!)
# tests 里的每个文件都跑，新加的不用在这里登记
for f in tests/*.rs; do
  t=$(basename "$f" .rs)
  case $t in world | stress | flow | pace | anything | story) continue ;; esac
  # 一项就占几百兆，全挤在一起会把内存用光、被系统杀掉
  while [ "$(jobs -rp | wc -l)" -ge 10 ]; do sleep 1; done
  cargo test --release --test $t -- --skip coming_back_is_smooth --skip running_far_is_smooth --skip big_changes_are_quick --skip in_and_out_is_quick --skip a_big_burst_is_quick --skip a_field_of_marsh_gas_burns_cheaply --skip a_big_lake_is_cheap --skip a_pile_settles --skip long_ropes_over_clutter_are_cheap >"$out/$t" 2>&1 & pids+=($!)
done
for p in "${pids[@]}"; do wait "$p" || bad=1; done
for f in "$out"/*; do echo "$(basename "$f")：$(grep 'test result' "$f" || echo 没有跑完)"; done
grep -h "步，中位" "$out/stress"
if [ -n "$bad" ]; then grep -h -A8 "panicked\|^error" "$out"/*; exit 1; fi
