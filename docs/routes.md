# 三条路线怎么分工，怎么组装

代码分三条路线推进，每轮合并一次，打成一个能玩的版本。物理和化学属于同一条路线，因为它们共用同一份部件数据。架构不是一条路线，由负责组装的一方掌握。

## 各自的文件

| 路线 | 分支 | 归它改的文件 |
| --- | --- | --- |
| 世界模拟 | `route/world` | `engine/src/base`、`engine/src/content`、`engine/src/world`；`content/materials.lulu`、`content/reactions.lulu`、`content/lab.lulu`；`tests/rules.rs` |
| 玩法和内容 | `route/play` | `engine/src/host`；`src` 里除下一行以外的文件；`content` 里其余文件；`tests/story.rs`、`tests/world.rs` |
| 表现 | `route/look` | `engine/src/view`；`src/hero.rs`、`src/hero/`、`src/game/scene.rs`、`src/game/cues.rs`、`src/bin/shot.rs`；`tests/motion.rs` |
| 组装 | `main` | `docs`、`tools`、`tests/layers.rs`、`tests/data`、版本号、Windows 打包 |

需要别人的文件配合时，可以做不超过几行的接线改动，并写进交付说明。更大的改动写成请求，交给组装方安排。

角色和声音都分在两条路线里。角色以 `Act` 为界：

- **玩法和内容**管角色能做什么：移动、攀爬、滑翔、拿东西、镜头手感、体力，以及村民和动物的行为。每一步把“角色正在做什么”填进 `Act`。
- **表现**管角色看起来怎样：外观和动作。只读 `Act`，不改变角色的位置和能力。

声音以“提示音的名字”为界：

- **玩法和内容**管什么时候该有声音、它告诉玩家什么：任务完成、拿起放下、危险提醒，以及剧情走到哪里该换什么音乐。
- **表现**管声音听起来怎样：音色、响度、远近、混音，以及跟着动作和物理自动出现的声音（脚步、用力、撞击、火、水）。

提示音的名字列在 `src/game/cues.rs` 的 `Cue` 里。玩法用 `self.cue(Cue::Done)` 这样的写法，需要新提示音时加一个名字和一份暂定的音色；表现负责把音色调好。`tests/layers.rs` 会检查别处没有直接写音色。

第二轮里，积木角色仍在 `route/view` 分支上做完，算表现路线的一部分，交付后并入 `route/look`。在那之前，`src/hero.rs`、`src/hero/`、`src/game/scene.rs`、`view/audio.rs`、`tests/motion.rs` 归 `route/view` 改。

## 接口：改之前先问组装方

下面这些被多条路线使用。**添加**字段或函数可以直接做，写进交付说明；**改名、删除、改变含义**要先得到组装方同意。

| 接口 | 在哪里 | 谁提供，谁使用 |
| --- | --- | --- |
| `Sim`、`Part`、`Fx` 的公开字段和函数 | `world/sim.rs`、`world/chem.rs` 及其子目录 | 模拟提供，其余路线使用 |
| Lulu 语法和 `Def` | `content/lang.rs` | 模拟提供，玩法的内容文件使用 |
| `View`、`Extra`、`Light`、`Ui` | `view/render.rs` | 表现提供，玩法使用 |
| `Voice`、`Puff` | `view/audio.rs` | 表现提供，玩法使用 |
| `Act`、`Look`、`Shape` | `src/hero.rs` | 表现提供，玩法填写角色正在做什么 |
| 存档格式 | `src/save.rs`、`world/store.rs` | 所有人；`tests/data` 里的旧存档必须一直能打开 |

不能破坏的约定：

- 下层不能用上层，`tests/layers.rs` 会检查。
- 质量和热量守恒；同样的输入得到同样的结果，模拟里不用系统时间和无序遍历的结果。
- 材料表只能在末尾添加，否则旧存档读不出来。
- 任务只检查世界状态，不检查玩家用了什么方法。
- 画面改动不能让旧显卡用不了：只用 wgpu 的通用功能，新效果要能随画质档关掉，并量过耗时。
- 不为了通过而删除、跳过或放宽测试。

## 每一轮

1. 从最新的 `main` 开始，只做一个玩家能感觉到的小目标。
2. 新行为要有测试；画面改动要看过截图。
3. 交付前合入最新的 `main`，跑 `bash tools/check.sh`，全部通过。
4. 交付分支，附说明：玩家会感觉到什么、碰了哪些接口、没做完什么。
5. 组装方按“世界模拟、玩法、表现”的顺序合并，重跑全部检查，看画面，打包，发布新的 `main`。
6. 用户试玩后的意见决定下一轮的目标。

每轮向用户汇报时，按四条线分别写清变化：世界模拟、玩法和内容、表现、组装。每条线写玩家能感觉到什么、还有什么没做完或没验证。

## 代码怎么传递

仓库放在共享文件夹 `/mnt/project-files/lulu/repo/`，每个文件是一个完整的 git 包：

```
git clone /mnt/project-files/lulu/repo/main.bundle lulu-engine -b main   # 取代码，克隆到自己机器上，不要在共享文件夹里工作
git pull /mnt/project-files/lulu/repo/main.bundle main                   # 合入最新的 main
git bundle create /tmp/world.bundle main route/world && cp /tmp/world.bundle /mnt/project-files/lulu/repo/   # 交付
```

`main.bundle` 只由组装方写，路线只写自己的那一个包。新机器先跑 `bash tools/setup.sh`。截图用 `cargo run --release --bin shot`，用法见 `src/bin/shot.rs` 开头。
