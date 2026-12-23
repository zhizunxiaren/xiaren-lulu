//! 镜头：越肩跟随、避开遮挡、横走时转到身后，以及准星指着什么。
use engine::base::math::*;
use engine::world::sim::Sim;

use super::player::Player;
use super::Input;

pub struct Aim {
    pub part: Option<usize>,
    pub at: Vec3,
    pub n: Vec3,
    pub dist: f32,
}
pub struct Camera {
    pub at: Vec3,
    /// 越肩视角；关掉就是第一人称
    pub third: bool,
    /// 离角色的当前距离
    pub boom: f32,
    /// 往肩膀旁边让开多少
    side: f32,
    /// 平滑过的角色高度，上台阶时不颠
    pub pivot: f32,
    pub fov: f32,
    /// 多久没动鼠标了
    looked: f32,
    /// 自动跟随的转速
    drift: f32,
    /// 镜头跟着的水平位置，比人慢一点点，跑起来能看出人在往前冲
    base: Vec2,
    /// 开场绕着主角看一圈，走到几成；到 1 就结束
    intro: f32,
    /// 开场时画面用的位置和方向。准星和玩法仍按平时的镜头算
    pub shot: Option<(Vec3, Vec3)>,
}
impl Camera {
    pub fn new(third: bool) -> Camera {
        Camera { at: Vec3::ZERO, third, boom: 3.0, side: 0.55, pivot: 0.0, fov: 60.0, looked: 0.0, drift: 0.0, base: Vec2::ZERO, intro: 1.0, shot: None }
    }
    /// 开始或取消开场镜头
    pub fn open(&mut self, on: bool) {
        self.intro = if on { 0.0 } else { 1.0 };
        self.shot = None;
    }
    /// 横着走时镜头慢慢转过去跟在身后；手动转镜头、拿东西、用工具时不插手
    pub fn trail(&mut self, me: &mut Player, i: &Input, dt: f32) {
        self.looked = if i.look.length() > 1e-4 { 0.0 } else { self.looked + dt };
        // 开场镜头约五秒；玩家一动手就赶紧收回来
        let hurry = i.look.length() > 1e-4 || i.fwd != 0.0 || i.side != 0.0 || i.jump || i.lmb || i.take;
        self.intro = (self.intro + dt / if hurry { 0.6 } else { 5.0 }).min(1.0);
        let busy = !self.third || me.held.is_some() || me.using > 0.0 || self.looked < 0.4;
        let v = (me.pace / 3.9).min(1.3);
        let to = if busy { 0.0 } else { -i.side / vec2(i.side, i.fwd).length().max(1.0) * v * 1.6 };
        self.drift += (to - self.drift) * (1.0 - (-dt * if busy { 14.0 } else { 4.0 }).exp());
        me.yaw += self.drift * dt;
        // 看天看地走了一阵又没碰鼠标：慢慢放平，好看见路
        let flat = me.pitch.clamp(-0.34, 0.12);
        if !busy && self.looked > 1.5 && me.grounded && me.pace > 1.5 {
            me.pitch += (flat - me.pitch) * (1.0 - (-dt * 1.2).exp());
        }
    }
    /// 越肩镜头：跟着角色，被墙挡住时立刻收近，之后慢慢拉远
    pub fn follow(&mut self, me: &Player, sim: &Sim, talk: bool, dt: f32) {
        // 上台阶时镜头高度平滑过渡
        let gap = me.pos.y - self.pivot;
        self.pivot = if gap.abs() > 1.2 || dt == 0.0 { me.pos.y } else { self.pivot + gap * (1.0 - (-14.0 * dt).exp()) };
        let close = me.held.is_some() || me.using > 0.0;
        // 拿着东西或用工具时跟紧，瞄得准
        let now = vec2(me.pos.x, me.pos.z);
        let lag = now - self.base;
        self.base = if dt == 0.0 || lag.length() > 3.0 || !self.third {
            now
        } else {
            now - (lag * (-dt * if close { 30.0 } else { 11.0 }).exp()).clamp_length_max(0.6)
        };
        if !self.third {
            self.at = me.eye();
            self.shot = None;
            return;
        }
        let (d, r) = (me.dir(), me.right());
        let head = vec3(self.base.x, self.pivot + 0.50, self.base.y);
        let want = if close || talk { 2.6 } else { 3.3 };
        // 说话时镜头再往旁边让，免得挡住对方
        let out = if talk { 1.0 } else { 0.55 };
        self.side += ((Camera::clear(sim, head, r, out + 0.25) - 0.25).clamp(0.0, out) - self.side) * if dt == 0.0 { 1.0 } else { 1.0 - (-dt * 7.0).exp() };
        let side = self.side;
        let o = head + r * side + Vec3::Y * 0.10;
        let u = r.cross(d);
        let (mut l, mut thin): (f32, bool) = (want, true);
        for (x, y) in [(0.0, 0.0), (0.2, 0.0), (-0.2, 0.0), (0.0, 0.2), (0.0, -0.2)] {
            let (far, slim) = Camera::sight(sim, o, (-d * want + r * x + u * y).normalize(), want + 0.2);
            l = l.min(far - 0.2);
            thin &= slim;
        }
        let l = l.max(0.15);
        // 墙挡住时必须立刻收近，免得看穿；树干扫过时快速滑近，不跳
        let rate = if l > self.boom { 4.0 } else { 16.0 };
        self.boom = if l < self.boom && !thin || dt == 0.0 { l } else { self.boom + (l - self.boom) * (1.0 - (-dt * rate).exp()) };
        self.at = o - d * self.boom;
        self.at.y = self.at.y.max(sim.field.ground(self.at.x, self.at.z) + 0.15);
        self.shot = (self.intro < 1.0).then(|| {
            // 从脸前绕到背后，最后正好接上平时的镜头
            let k = self.intro * self.intro * (3.0 - 2.0 * self.intro);
            let turn = Quat::from_rotation_y((1.0 - k) * 2.7);
            let v = turn * d;
            let c = head + turn * r * side * k + Vec3::Y * (0.10 * k - 0.15 * (1.0 - k));
            let l = self.boom + (2.3 - self.boom) * (1.0 - k);
            let l = (Camera::clear(sim, c, -v, l + 0.2) - 0.2).max(0.3).min(l);
            let mut eye = c - v * l;
            eye.y = eye.y.max(sim.field.ground(eye.x, eye.z) + 0.15);
            (eye, v)
        });
    }
    /// 镜头能否穿过去：叶子和能踢开的小东西不挡镜头
    fn clear(sim: &Sim, o: Vec3, d: Vec3, max: f32) -> f32 {
        Camera::sight(sim, o, d, max).0
    }
    /// 同上，另外说明挡住的是不是树干、柱子这类细东西
    fn sight(sim: &Sim, o: Vec3, d: Vec3, max: f32) -> (f32, bool) {
        let mut s = 0.0;
        for _ in 0..4 {
            let Some((p, at, _)) = sim.ray(o + d * s, d, max - s) else { return (max, true) };
            let l = at.distance(o);
            let skip = p.is_some_and(|i| {
                sim.lib().get(sim.parts[i].mat).soft || !sim.is_fixed(i) && sim.body_mass(i) < 20.0
            });
            if !skip {
                return (l, sim.slim(o + d * s, d, max - s));
            }
            s = l + 0.05;
            if s >= max {
                return (max, true);
            }
        }
        (max, true)
    }
    /// 准星射线的起点：第三人称时从镜头出发，但跳过镜头和角色之间的东西
    pub fn origin(&self, me: &Player) -> Vec3 {
        if !self.third {
            return me.eye();
        }
        let d = me.dir();
        self.at + d * ((me.eye() - self.at).dot(d) + 0.25).max(0.0)
    }
    /// 视线命中的部件、地面或液面
    /// 距离按角色的眼睛算，和镜头远近无关
    pub fn aim(&self, me: &Player, sim: &Sim, max: f32) -> Option<Aim> {
        let reach = max;
        let max = if self.third { max + 1.5 } else { max };
        self.look_at(me, sim, max).filter(|a| a.at.distance(me.eye()) <= reach + 0.2)
    }
    fn look_at(&self, me: &Player, sim: &Sim, max: f32) -> Option<Aim> {
        let (o, d) = (self.origin(me), me.dir());
        let hit = sim.ray(o, d, max);
        let end = hit.map_or(max, |h| h.1.distance(o));
        let mut s = 0.2;
        while s < end {
            let p = o + d * s;
            if let Some((lv, _)) = sim.field.level(p.x, p.z) {
                if p.y <= lv && sim.field.ground(p.x, p.z) < lv - 0.03 {
                    return Some(Aim { part: None, at: p, n: Vec3::Y, dist: s });
                }
            }
            s += 0.12;
        }
        hit.map(|(part, at, n)| Aim { part, at, n, dist: end })
    }
}
