# AI 怎么看、怎么改、怎么验

游戏自带一个给 AI 用的入口：`lulu-ai`（Windows 是 `lulu-ai.exe`，和 `lulu.exe` 放在一起）。它照 MCP 的规矩收发，认得 MCP 的 AI 程序都能接。

## 接上

最省事：把绿色版放在仓库的 `game` 文件夹里，在仓库根目录打开 Claude Code。仓库里的 `.mcp.json` 会把 `game/lulu-ai.exe` 接上，第一次问要不要信任这个文件夹，点同意；`CLAUDE.md` 写了边玩边改时该怎么做。
这样放的时候，游戏读写的是仓库里的 `content` 和 `engine/src/view` 里的两份画面程序，`game` 旁边不用再放一份 `content`。改动都在仓库里，更新用 git 合并，不会丢。

游戏放在别处时，Claude Code 里跑一次 `claude mcp add lulu -- "游戏文件夹/lulu-ai.exe"`。
别的 AI 程序在 MCP 配置里把 command 写成它的完整路径，不用参数。
开发时：`cargo build --release` 以后用 `target/release/lulu-ai`，在仓库根目录里起。

- 游戏开着，就接到正在玩的那一局。画面右下角会写“AI 在看”“AI 在操作”，人一碰键鼠，操作马上还给人。
- 游戏没开，就自己开一个不带窗口的世界，存档是另一份，不碰玩家的。用完自己关。
- 先开了自己的世界，后来游戏才打开：问一次 `health` 就换过去。
- 两边都有时，用 `world` 选 `live`（正在玩的）还是 `own`（自己的）。
- 只听本机的连接，要对上 `ai-door.txt` 里每次开游戏都换的口令。

## 有哪些手段

| 工具 | 用来 |
|---|---|
| health | 先问这个：在哪、快不快、内容有没有错 |
| look | 用文字看世界：周围有什么、一件东西的材料温度干湿、玩家的状态 |
| picture | 用画面看：玩家看到的，或者从任意地方看过去 |
| act | 按键操作，像人一样走、爬、拿、用工具，可以边做边记数 |
| change | 直接摆东西、拿走、推、加热、点火、弄湿 |
| command | 游戏里按 ~ 打的那些指令 |
| content | 读写内容文件：材料、反应、物体、任务、手感、画面程序。写错了不会换上，会说哪一行；能一步步退回 |
| catalog | 查写法和现有的名字。头一次写内容先看 `language` 和 `making` |
| time | 停住、走几秒、接着走 |
| moment | 存一个时刻、回到那个时刻 |

## 改了多久看得到

| 改什么 | 在哪 | 多久 |
|---|---|---|
| 材料、反应、物体、地图、人物、任务 | `content/*.lulu` | 约 1 秒 |
| 走、爬、镜头、飞、手柄的手感 | `content/feel.lulu` | 约 1 秒 |
| 画面 | `content/scene.wgsl`、`content/post.wgsl`（程序在仓库的 `game` 里时是 `engine/src/view` 里的） | 几秒，看显卡 |
| 程序本身（Rust） | 换掉 `lulu.exe` | 编好以后几秒，窗口自己换，人站在原地 |

都是存盘就行，世界、位置、身上的东西都留着。写错了照旧玩，画面上说哪个文件哪一行。

换 `lulu.exe`：正开着的程序盖不掉，但可以改名。先放好 `content`，把 `lulu.exe` 改名为 `lulu-old.exe`，再把新的放进来。安装程序就是这样做的。

## 验一件事

1. `moment save` 存住现在；
2. `content` 或 `change` 改；
3. `act`、`time` 让事情发生；
4. `look` 看数，`picture` 看样子；
5. `moment back` 回去，换个写法再来，两次的起点一模一样。

代码在 `src/ai`、`src/ai.rs`、`src/bin/lulu-ai.rs`，测试在 `tests/ai.rs`。加一种新手段：在 `src/ai/tools.rs` 写说明，在 `src/ai.rs` 的 `answer` 里接上。
