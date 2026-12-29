//! 从外面操纵这局游戏要用的几样：停住、把整局收成一份字节、再照着放回来。
use engine::base::math::*;

use super::load::{Goal, World};
use super::{Game, Mode};
use crate::save;

/// 开头写着这是什么，免得把别的文件当成它
const HEAD: &str = "lulu-moment 1";

impl Game {
    /// 世界停着的一帧：内容改了照样换，说过的话照样慢慢消失
    pub(super) fn wait(&mut self, dt: f32) {
        self.arrive(dt);
        self.renew();
        self.toasts.iter_mut().for_each(|t| t.age += dt);
        self.toasts.retain(|t| t.age < 6.0);
    }
    /// 站到这里来，脚踩在最近的空地上
    pub fn stand_at(&mut self, to: Vec2) {
        (self.me.held, self.sim.held) = (None, None);
        self.put_down(to, 0.0);
        self.veil = 0.0;
    }
    /// 把这一刻整个收起来：世界、人物、任务、身上的东西、镜头。和存档不同，用过 GM 指令的、实验场里的也收
    pub fn freeze(&mut self) -> Result<Vec<u8>, String> {
        if self.mode == Mode::Title {
            return Err("还在主菜单，没有进到世界里".into());
        }
        self.rope.ease(&mut self.sim);
        let line = self.park();
        let me = &mut self.me;
        let mut p = save::Player { pos: me.pos, yaw: me.yaw, pitch: me.pitch, tool: me.tool, state: me.state, fed: me.fed, rest: me.life.rest, bag: std::mem::take(&mut me.bag), left: std::mem::take(&mut me.left) };
        let d = save::draft(&mut self.sim, &mut self.people, &mut self.wild, &mut self.story, &mut p).done();
        (self.me.bag, self.me.left) = (p.bag, p.left);
        self.unpark(line);
        let v = self.me.vel;
        let b = |x: bool| x as u8;
        let mut done: Vec<&str> = self.done.iter().map(|s| s.as_str()).collect();
        done.sort();
        let head = format!(
            "{HEAD}\n{}\n{} {} {} {} {} {} {} {} {} {}\n{}\n.\n",
            self.sim.land, b(self.mode == Mode::Lab), b(self.apart), b(self.gm.used), b(self.gm.god), b(self.gm.fly), b(self.cam.third), v.x, v.y, v.z, self.since, done.join(" ")
        );
        Ok([head.into_bytes(), d].concat())
    }
    /// 回到收起来的那一刻。内容改过也能回：和读旧存档一样，按现在的内容放
    pub fn thaw(&mut self, d: &[u8]) -> Result<(), String> {
        let bad = || "这份东西读不懂，可能是别的版本留下的".to_string();
        let at = d.windows(3).position(|w| w == b"\n.\n").ok_or_else(bad)?;
        let head = std::str::from_utf8(&d[..at]).map_err(|_| bad())?;
        let v: Vec<&str> = head.split('\n').collect();
        let [HEAD, land, nums, ..] = v[..] else { return Err(bad()) };
        let n: Vec<f32> = nums.split(' ').filter_map(|x| x.parse().ok()).collect();
        let [lab, apart, used, god, fly, third, x, y, z, since] = n[..] else { return Err(bad()) };
        let (mut sim, people, wild, story, me) = save::unpack_on(self.sim.pg.clone(), d[at + 3..].to_vec(), land)?;
        super::load::blow(&mut sim);
        let _ = self.desk.finish();
        self.stay();
        let hud = self.hud;
        let goal = if lab > 0.0 { Goal::Lab } else if apart > 0.0 { Goal::Again } else { Goal::Resume };
        self.land(goal, Ok(World { sim, people, wild, story, me: Some(me), note: None }));
        self.toasts.clear();
        self.done = v.get(3).unwrap_or(&"").split(' ').filter(|s| !s.is_empty()).map(String::from).collect();
        (self.gm.used, self.gm.god, self.gm.fly) = (used > 0.0, god > 0.0, fly > 0.0);
        (self.cam.third, self.since, self.hud) = (third > 0.0, since, hud);
        self.me.vel = vec3(x, y, z);
        self.apply_settings();
        self.aim_camera();
        Ok(())
    }
}
