//! Lulu 引擎。分五层，上面的层可以用下面的层，反过来不行（tests/layers.rs 会检查）：
//!
//! - `host`    接窗口和鼠标的原始输入
//! - `view`    渲染、粒子、声音。读世界、取走效果事件，不改变物理和化学
//! - `world`   物理、化学、地表、天气、寻路、世界存取
//! - `content` Lulu 语言、材料与反应、几何
//! - `base`    数学、随机数、计时和节拍
//!
//! 引擎不认识人物、任务、工具这些游戏概念。
pub mod base;
pub mod content;
pub mod host;
pub mod view;
pub mod world;

/// 内存分配器。Windows 自带的对半兆以上的大块每次都向系统现要、现还，地表那些大数组每步都碰上
#[global_allocator]
static POOL: mimalloc::MiMalloc = mimalloc::MiMalloc;
