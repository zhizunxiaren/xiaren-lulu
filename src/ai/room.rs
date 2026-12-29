//! 不带窗口的世界，只有 AI 自己。没人问的时候停着，操作的时候一帧接一帧地算，比真实时间快。
//! 存档放在自己的格子里，玩家的进度只抄来看，不会写回去。
use std::path::Path;
use std::time::{Duration, Instant};

use engine::base::math::*;
use engine::view::render::{all, instance, shot_format, Renderer, Text, Ui};

use super::{Mind, DOOR};
use crate::content;
use crate::shade::Shades;
use crate::game::{Game, Input};

/// 放在存档旁边的这个文件夹里
pub const ROOM: &str = "ai-room";
const DT: f32 = 1.0 / 60.0;
/// 没人连着这么久就自己关掉；刚开的时候多等一会儿
const LONELY: Duration = Duration::from_secs(20);
const FIRST: Duration = Duration::from_secs(120);

/// 开一间，一直到没人连着
pub fn run() -> Result<(), String> {
    let says = |e: std::io::Error| e.to_string();
    // 换了当前目录，内容还从原来的地方读
    content::at(std::path::absolute(content::dir()).map_err(says)?);
    std::fs::create_dir_all(format!("{ROOM}/save")).map_err(says)?;
    for f in ["save/island.sav", "save/settings.txt"] {
        if Path::new(f).is_file() {
            let _ = std::fs::copy(f, Path::new(ROOM).join(f));
        }
    }
    std::env::set_current_dir(ROOM).map_err(says)?;
    let mut g = Game::new(false);
    g.watch(content::dir());
    let mut m = Mind::open(DOOR, true).map_err(says)?;
    let mut w = Room::new();
    let (mut seen, mut alone) = (false, Instant::now());
    let exe = std::env::current_exe().map_err(says)?;
    let stamp = || std::fs::metadata(&exe).and_then(|m| m.modified()).ok();
    let (was, mut checked) = (stamp(), Instant::now());
    loop {
        if m.guests() > 0 {
            (seen, alone) = (true, Instant::now());
        } else if alone.elapsed() > if seen { LONELY } else { FIRST } {
            return Ok(());
        }
        // 程序换过了：手上没事就关掉，下次叫的时候打开的是新的
        if checked.elapsed() > Duration::from_secs(1) {
            checked = Instant::now();
            if !m.busy() && stamp() != was {
                return Ok(());
            }
        }
        if !w.tick(&mut g, &mut m) {
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}
/// 屋里的画板：页面照样能点，要拍照时才去开显卡
pub struct Room {
    ui: Ui,
    r: Option<Option<Renderer>>,
    shades: Shades,
}
impl Default for Room {
    fn default() -> Room {
        Room::new()
    }
}
impl Room {
    pub fn new() -> Room {
        Room { ui: Ui { text: Text::new(), size: vec2(1600.0, 900.0), ..Ui::empty() }, r: None, shades: Shades::new(content::paints()) }
    }
    /// 过一帧。返回是不是正忙着操作，忙就不用歇
    pub fn tick(&mut self, g: &mut Game, m: &mut Mind) -> bool {
        g.still = true;
        let mut i = Input::default();
        m.screen = self.ui.size;
        m.before(g, &mut i, DT, false);
        g.update(&i, DT);
        if m.acting() {
            g.ui(&mut self.ui, &i);
            self.ui.q.clear();
        }
        if m.shooting() || m.painting() {
            let r = self.r.get_or_insert_with(|| Renderer::new(None, &instance(None, all()), Some(shot_format())).ok());
            if let Some(r) = r {
                self.shades.step(g, r);
                // 改过的画面程序换上了再拍
                if r.recoding() {
                    return false;
                }
            }
            m.after(g, r.as_mut());
        }
        m.acting()
    }
}
