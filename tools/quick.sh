#!/bin/bash
# 平时的检查：只跑和这次改动有关的，几分钟。出新版之前跑 tools/check.sh。
#
#   bash tools/quick.sh              看比 main 多改了哪些文件，挑有关的跑
#   bash tools/quick.sh f2 m1        只验这几个任务：从存好的进度开始做
#   bash tools/quick.sh rope wind    只跑这几组，名字就是 tests 里的文件名
#   bash tools/quick.sh src/game/climb.rs   当作只改了这个文件
#   bash tools/quick.sh -l           只说会跑哪些，不跑；后面能接上面任何一种
#   bash tools/quick.sh again        只重跑上一次没过的
#
# 新文件在下面的表里没有对应的也不要紧，每次都跑的那些会带上。
cd "$(dirname "$0")/.." || exit 1
. tools/nextest.sh

# 哪些文件牵动哪几组。左边是路径的正则，右边是 tests 里的文件名；一个文件能对上好几行
table='
^engine/src/base/(pace|os|meter) pace stride
^engine/src/content/(lang|made|mod|cord|pool) carve goods table renew craft
^engine/src/content/(geom|carve) carve goods clash force renew
^engine/src/content/blend blend marble goods
^engine/src/content/firm firm spring odds clash
^engine/src/content/(ions|laws|nature|forms|matter) laws ions forms stuff odds table fume exam
^engine/src/host/pad pad keys
^engine/src/host/(link|look|watch) ai renew
^engine/src/view/audio ears torrent seen clime
^engine/src/view/(render|scene|post|vista|veil|guise|vein) look steady seen marble tread
^engine/src/view/(fx|rubble|spout|torrent|breeze|lure|tread|icon) seen spout torrent gale tread look
^engine/src/world/chem rules laws stuff table
^engine/src/world/chem/(air|dust|haste) fume marsh dust watts
^engine/src/world/chem/anneal glass shock
^engine/src/world/chem/(blend|cast|melt|pools) blend marble lava thaw
^engine/src/world/chem/(flow|season|seep) dry flow douse ice cold thaw brine reed
^engine/src/world/chem/joule watts
^engine/src/world/chem/(kiln|lapse) away glass dry still
^engine/src/world/chem/(press|vessel|swell) steam kettle spout shock
^engine/src/world/chem/(tools|fuse) chapter douse
^engine/src/world/(craft|heft|touch|lump) craft lash tools clash force goods
^engine/src/world/field ice skin thaw still flow lava torrent dust
^engine/src/world/field/magma lava cinder
^engine/src/world/(legs|nav) astray folk pace push scale
^engine/src/world/magnet magnet ferro
^engine/src/world/signs signs seen
^engine/src/world/sim rules force clash push stuff goods stress
^engine/src/world/sim/(aero|wind) wind fly soar gale
^engine/src/world/sim/jet spout steam kettle
^engine/src/world/soft soft rope line lash reach gale
^engine/src/world/store pocket world still renew
^engine/src/world/stream world stride away still
^engine/src/world/stream/(renew|crater|scorch) renew carve
^engine/src/world/stream/pocket pocket
^engine/src/world/terrain world astray stride
^engine/src/world/weather clime cold wind
^src/(ai|relay|tell|home) ai brief
^src/(bag|rest|body) pocket life body
^src/content renew ai
^src/hero motion soar seen
^src/people folk pace life
^src/(save|wild) world mend pocket life
^src/shade steady
^src/glass look
^src/game/(brief|gm|tune|steer) brief gm ai feel
^src/game/(camera|player|feel|hands) camera feel push scale tools stride
^src/game/climb scale feel
^src/game/(fly|line|rope|reach) fly soar line rope reach lash
^src/game/(craft|lay|freight|pack|crops) craft tools lash pocket flow loop
^src/game/(life|vigil|mood|clime) life clime body
^src/game/(cues|fete|film|harbor|folk) film folk harbor ears
^src/game/(front|hud|badge|map|keys|pad|settings) keys pad gm look
^src/game/(load|renew|mod) renew mend world ai loop
^src/game/(scene|skin) motion steady seen look
^content/feel feel camera scale fly
^content/(materials|reactions|ores) rules laws stuff table goods anything exam
^content/lab trials
^content/moves motion
^content/(island|places|assets|wilds) places astray folk harbor goods world
^tests/exam/ exam chain
'

list=; quests=(); groups=(); why=()
has() { local x; for x in "${@:2}"; do [ "$x" = "$1" ] && return 0; done; return 1; }
group() { local g; for g; do [ -f "tests/$g.rs" ] && ! has "$g" "${groups[@]}" && groups+=("$g"); done; }
quest() { local q; for q; do has "$q" "${quests[@]}" || quests+=("$q"); done; }
all=$(sed -n 's/^quest \([a-z0-9]*\) .*/\1/p' content/*.lulu)

[ "$1" = -l ] && { list=1; shift; }
if [ "$1" = again ]; then
  # 上次没挑上的不算没过，所以还要带上那次挑的条件
  { read -r LEG; read -r want; } <target/nextest/last || { echo "还没有跑过"; exit 1; }
  LEG=$LEG exec "${run[@]}" run --release --cargo-quiet -R latest -E "$want"
fi
# 本地的 main 和 origin/main 哪个新就和哪个比
base=$(for r in main origin/main; do b=$(git merge-base HEAD "$r" 2>/dev/null) && echo "$(git rev-list --count "$b..HEAD") $b"; done | sort -n | head -1 | cut -d' ' -f2)
if [ $# -gt 0 ] && [ ! -f "$1" ]; then
  for a; do
    if has "$a" $all; then quest "$a"; elif [ -f "tests/$a.rs" ]; then group "$a"; else echo "没有叫 $a 的任务，也没有这一组"; exit 1; fi
  done
else
  [ $# -gt 0 ] && files=$* || files=$(git diff --name-only "$base"; git ls-files -o --exclude-standard)
  [ -z "$files" ] && { echo "和 main 一样，没有要检查的"; exit 0; }
  code=
  for f in $files; do
    case $f in tests/*.rs) t=${f#tests/}; group "${t%%[/.]*}" ;; esac
    case $f in engine/* | src/* | content/* | Cargo.* | build.rs) code=1 ;; esac
    while read -r re names; do
      [ -n "$re" ] && [[ $f =~ $re ]] && group $names
    done <<<"$table"
    # 剧情里只改了几个任务，就把这几个做细
    if [ "$f" = content/story.lulu ] || [ "$f" = content/wilds.lulu ]; then
      quest $(git diff -U0 "$base" -- "$f" | sed -n 's/^@@ -[0-9,]* +\([0-9]*\),*\([0-9]*\) @@.*/\1 \2/p' | awk 'NR==FNR {a[NR]=$1; n[NR]=$2==""?1:$2; m=NR; next} /^quest /{q=$2; from=FNR} {for (i=1;i<=m;i++) if (q!="" && FNR>=a[i] && FNR<a[i]+(n[i]?n[i]:1)) print q} /^}|; }$/{q=""}' - "$f" | sort -u)
    fi
  done
  # 改了内容或代码，26 个任务都从各自的进度做一遍
  if [ -n "$code" ]; then groups+=(layers); why+=('binary(=story) & test(/^(gm_|old_|player_save)/)' 'package(lulu) & kind(lib)' 'package(lulu-engine) - test(/stone_hammer/)'); fi
  # 整个剧情太久，这里只跑改到的任务；改了机器人本身的话挑几条有代表性的
  if has story "${groups[@]}"; then
    groups=("${groups[@]/story/}"); why+=('binary(=story) & test(/^(gm_|lost_|faint_|guide_[a-z0-9_]*$|opening|pick_)/) - test(/^guide_leads/)')
  fi
fi

for g in "${groups[@]}"; do [ -n "$g" ] && why+=("binary(=$g)"); done
for q in "${quests[@]}"; do why+=("binary(=story) & test(/^(gm|lost|faint|guide)_$q(_|\$)|^${q}_/)"); done
want=$(printf ' + (%s)' "${why[@]}"); want=${want:3}
# 只编译用得上的
part=(--release --workspace --cargo-quiet --lib)
for g in $(printf '%s\n' "${groups[@]}" $([[ $want = *story* ]] && echo story) | sort -u); do part+=(--test "$g"); done
# 从头玩到尾的流程里有这几个任务的，只走这几段
flows=()
for q in "${quests[@]}"; do
  for d in "${LEGS:-target/legs}"/*/; do
    [ -f "$d$q.leg" ] && [ -f "${d}test" ] && ! has "$(cat "${d}test")" "${flows[@]}" && flows+=("$(cat "${d}test")")
  done
done

echo "要跑的组：${groups[*]:-无}"
[ ${#quests[@]} -gt 0 ] && echo "单独做的任务：${quests[*]}；长流程里只走这几段的有 ${#flows[@]} 条"
if [ -n "$list" ]; then "${run[@]}" list "${part[@]}" -E "$want" -T oneline; exit; fi
s=$SECONDS
for t in "${flows[@]}"; do want+=" + (binary(=story) & test(=$t))"; done
printf '%s\n' "${quests[*]}" "$want" >target/nextest/last
LEG="${quests[*]}" "${run[@]}" run "${part[@]}" -E "$want"; bad=$?
echo "用了 $((SECONDS - s)) 秒"
[ $bad = 0 ] && echo "都过了" || { echo "有没过的。改完只重跑它们：bash tools/quick.sh again"; exit 1; }
