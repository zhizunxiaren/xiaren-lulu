//! 画面程序放一份在内容文件夹里（scene.wgsl、post.wgsl），改完存盘就换上，不用重开游戏。
//! 程序放在源码仓库里时，盯的就是源码里的那两份，见 src/home.rs。
//! 没有这两个文件、或者和编进程序里的一样时，什么也不做。写错了照旧画，画面上说错在哪一行。
use std::path::Path;

use engine::host::watch::{read, Watch};
use engine::view::render::{code, Renderer, SHADERS};

use crate::game::Game;

pub const EXT: &str = "wgsl";

pub struct Shades {
    watch: Watch<[String; 2]>,
    want: [String; 2],
}
/// 文件夹里有的用文件夹里的，没有的用编进程序里的
pub fn pick(files: Vec<(String, String)>) -> [String; 2] {
    let mut out = code();
    for (n, s) in files {
        if let Some(k) = SHADERS.iter().position(|x| *x == n) {
            // 换行写法不同不算改过
            out[k] = s.replace("\r\n", "\n");
        }
    }
    out
}
impl Shades {
    pub fn new(dir: &Path) -> Shades {
        Shades { watch: Watch::new(dir, EXT, pick), want: pick(read(dir, EXT)) }
    }
    /// 每帧叫一次。显卡重新打开过也会再换一遍
    pub fn step(&mut self, g: &mut Game, r: &mut Renderer) {
        if let Some(w) = self.watch.take() {
            self.want = w;
        }
        if let Some(done) = r.recoded() {
            g.shades.0 += 1;
            match done {
                Ok(()) => {
                    g.shades.1.clear();
                    g.say("画面程序已更新");
                }
                Err(e) => g.shades.1 = vec![e],
            }
        }
        if *r.coded() != self.want && !r.recoding() {
            r.recode(self.want.clone());
        }
    }
}
