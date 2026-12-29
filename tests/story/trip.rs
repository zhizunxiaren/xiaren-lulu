//! 长流程一段一段走。每段开头把整个世界收起来，在一局新开的游戏里原样放回去，再往下做；收起来的那份留在磁盘上。
//! 所以单独从某一段开始，和从头走到这里是同一局，走不通的地方不用从头再等：
//!
//! ```text
//! cargo test --release --test story                      从头走到尾，顺便把每段开头存好
//! LEG=f2 cargo test --release --test story wander_c5     只走 f2 这一段
//! LEG=f2.. cargo test --release --test story wander_c5   从 f2 一直走到尾
//! ```
//!
//! 存在 `target/legs`，设了 LEGS 就在那里。改过程序或内容以后照样能用，和读旧存档一样。
use super::*;

pub struct Trip {
    pub b: Bot,
    name: String,
    /// 只要这几段；空的就是全程
    want: Vec<String>,
    /// 从点名的那一段起，后面的都要
    on: bool,
    /// 已经从存好的开头放回来过
    back: bool,
    walked: usize,
}
fn shelf() -> std::path::PathBuf {
    std::env::var_os("LEGS").map_or("target/legs".into(), Into::into)
}
impl Trip {
    /// start 是走第一段之前的样子
    pub fn new(name: &str, start: impl FnOnce() -> Bot) -> Trip {
        let v = std::env::var("LEG").unwrap_or_default();
        let on = v.ends_with("..");
        let want = v.trim_end_matches("..").split_whitespace().map(String::from).collect::<Vec<_>>();
        // 只走后面几段时，开头那一局用不着摆好
        let b = if want.is_empty() { start() } else { Bot::new(name) };
        // 记下是哪一项检查存的，tools/quick.sh 照着找
        if let Some(t) = std::env::var("NEXTEST_TEST_NAME").ok().or_else(|| std::thread::current().name().map(String::from)).filter(|t| t != "main") {
            let dir = shelf().join(name);
            std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("test"), t)).unwrap();
        }
        Trip { b, name: name.into(), want, on, back: false, walked: 0 }
    }
    /// 走一段。没点到名的跳过去
    pub fn leg(&mut self, leg: &str, f: impl FnOnce(&mut Bot) -> R) {
        let file = shelf().join(&self.name).join(format!("{leg}.leg"));
        if self.want.is_empty() {
            let d = self.b.pack();
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            // 写好再改名，写到一半停了不会留下半截的
            let half = file.with_extension("tmp");
            std::fs::write(&half, &d).and_then(|_| std::fs::rename(&half, &file)).unwrap();
            self.b.unpack(&d);
        } else if self.want.iter().any(|w| w == leg) {
            let d = std::fs::read(&file).unwrap_or_else(|e| panic!("{} 没存过，先不带 LEG 走一遍全程：{e}", file.display()));
            self.b.unpack(&d);
            self.back = true;
        } else if !(self.on && self.back) {
            return;
        }
        self.walked += 1;
        let t = (std::time::Instant::now(), self.b.g.story.played);
        let r = f(&mut self.b);
        self.b.note(format!("{} 走完 {leg}：游戏里 {:.0} 秒，算了 {:.1} 秒", self.name, self.b.g.story.played - t.1, t.0.elapsed().as_secs_f32()));
        if r.is_err() {
            self.b.pic();
        }
        run(&mut self.b, &format!("{} 的 {leg} 这一段（单独再走：LEG={leg}）", self.name), r);
    }
    /// 是不是从头走到了尾。只走了几段的话，量全程的那些数就不能查
    pub fn whole(&self) -> bool {
        self.want.is_empty()
    }
}
impl Drop for Trip {
    fn drop(&mut self) {
        if self.walked == 0 && !std::thread::panicking() {
            println!("{} 里没有 {}，什么也没走", self.name, self.want.join("、"));
        }
    }
}
impl Bot {
    /// 整个世界，和机器人自己记着的几样
    fn pack(&mut self) -> Vec<u8> {
        let d = self.g.freeze().unwrap();
        [format!("{} {} {} {}\n", self.ice, self.axe, self.lean, self.steps).into_bytes(), d].concat()
    }
    /// 换一局新的，把收起来的放回去
    fn unpack(&mut self, d: &[u8]) {
        let at = d.iter().position(|b| *b == b'\n').unwrap();
        let v: Vec<&str> = std::str::from_utf8(&d[..at]).unwrap().split(' ').collect();
        (self.ice, self.axe, self.lean, self.steps) = (v[0] == "true", v[1] == "true", v[2].parse().unwrap(), v[3].parse().unwrap());
        self.swoon = false;
        let mut g = Game::new(false);
        g.sim.pg = self.g.sim.pg.clone();
        g.save_path = self.g.save_path.clone();
        g.settings = self.g.settings.clone();
        g.thaw(&d[at + 1..]).unwrap();
        self.g = g;
    }
}
