//! 灰湾岛。游戏建在 engine 上，只用它公开的接口。
//!
//! - `content` 内容文件夹，以及这个游戏自己的定义种类
//! - `body`    身体状况：着火、湿透、发冷、触电、呛烟，人和动物共用
//! - `people`  村民和动物
//! - `wild`    野生动物
//! - `story`   对话、任务、完成条件
//! - `hero`    人形的动作和外观
//! - `save`    存档
//! - `shade`   画面程序改了，玩着的时候换上
//! - `home`    存档和设置放在哪
//! - `ai`      给 AI 用的门：看世界、动手、改内容、验证
//! - `game`    一局游戏：玩家、镜头、工具、画面、界面
pub mod ai;
pub mod bag;
pub mod body;
pub mod content;
pub mod game;
pub mod hero;
pub mod home;
pub mod people;
pub mod save;
pub mod shade;
pub mod story;
pub mod wild;
