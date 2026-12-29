//! 镜头：越肩跟随、滚轮调远近、避开遮挡、横走时转到身后，以及准星指着什么。
use engine::base::math::*;
use engine::world::sim::Sim;

use super::feel;
use super::player::Player;
use super::Input;

pub struct Aim {
    pub part: Option<usize>,
    pub at: Vec3,
    pub n: Vec3,
    pub dist: f32,
}
/// 平常离人多远（米），滚轮能调的范围
pub const ZOOM: f32 = 4.5;
pub const ZOOMS: (f32, f32) = (2.5, 8.0);
/// 刚睁眼时视线的俯角
pub const REST: f32 = -0.20;
/// 提前多久看人要去的地方，好在挡住之前就开始收
const AHEAD: [f32; 4] = [0.1, 0.2, 0.35, 0.5];
/// 背贴着墙、身后不到这么多米时，镜头不再往里挤，留在墙后隔着墙看
const TIGHT: f32 = 1.4;
/// 隔着墙看时离人多远
const APART: f32 = 3.4;

/// 从 a 往 b 靠，每秒靠近的快慢是 rate；一帧分成几帧算，结果一样
fn ease(a: f32, b: f32, rate: f32, dt: f32) -> f32 {
    b + (a - b) * (-rate * dt).exp()
}
/// 跟着一个匀速走的目标时落在后面多少。lag 是上一帧落后的量，step 是目标这一帧走的路。
/// 按匀速运动精确求解，所以帧时间忽长忽短时，人在画面里也不会前后晃
fn trail_by(lag: f32, step: f32, rate: f32, dt: f32) -> f32 {
    let steady = step / dt / rate;
    steady + (lag - steady) * (-rate * dt).exp()
}

/// 差多少角度，绕近的一边
fn angle(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    (a + t / 2.0).rem_euclid(t) - t / 2.0
}

pub struct Camera {
    pub at: Vec3,
    /// 越肩视角；关掉就是第一人称
    pub third: bool,
    /// 玩家用滚轮选的远近
    pub zoom: f32,
    /// 不碰鼠标时要不要自己转到身后
    pub auto: bool,
    /// 离角色的当前距离
    pub boom: f32,
    /// 平滑过的 zoom
    dist: f32,
    /// 靠近到几成：0 是平常的远近，1 是用工具时的近景
    near: f32,
    /// 刚才还举着布：1 正举着，收了以后一秒半里减到 0
    soar: f32,
    /// 往肩膀旁边和头顶上方让开多少
    side: f32,
    lift: f32,
    /// 平滑过的角色高度，上台阶时不颠
    pub pivot: f32,
    pub fov: f32,
    /// 多久没动鼠标、没用工具了
    looked: f32,
    idle: f32,
    /// 身后空出来多久了，免得一根根柱子扫过时来回伸缩
    open: f32,
    /// 正转回身后：转到哪个方向，还剩几秒
    back: Option<(f32, f32)>,
    /// 自动跟随的转速
    drift: f32,
    /// 上一帧人在哪，和镜头落在后面多少
    last: Vec3,
    lag: Vec2,
    /// 镜头是不是留在墙后
    apart: bool,
    /// 还要把镜头和人之间的墙藏多少秒；大于 0 时不画它们
    cut: f32,
    /// 开场绕着主角看一圈，走到几成；到 1 就结束
    intro: f32,
    /// 开场时画面用的位置和方向。准星和玩法仍按平时的镜头算
    pub shot: Option<(Vec3, Vec3)>,
}
impl Camera {
    pub fn new(third: bool) -> Camera {
        Camera {
            at: Vec3::ZERO,
            third,
            zoom: ZOOM,
            auto: true,
            boom: ZOOM,
            dist: ZOOM,
            near: 0.0,
            soar: 0.0,
            side: 0.0,
            lift: 0.0,
            back: None,
            pivot: 0.0,
            fov: 60.0,
            looked: 0.0,
            idle: 9.0,
            open: 9.0,
            drift: 0.0,
            last: Vec3::ZERO,
            lag: Vec2::ZERO,
            apart: false,
            cut: 0.0,
            intro: 1.0,
            shot: None,
        }
    }
    /// 开始或取消开场镜头
    pub fn open(&mut self, on: bool) {
        self.intro = if on { 0.0 } else { 1.0 };
        self.shot = None;
    }
    /// 开场走到几成；不在开场时是 None
    pub fn waking(&self) -> Option<f32> {
        (self.intro < 1.0 && self.third).then_some(self.intro)
    }
    /// 开场还躺着没起来
    pub fn asleep(&self) -> bool {
        self.waking().is_some_and(|k| k < 0.24)
    }
    /// 按一下就转到人身后、放平视线；爬墙时转到正对着墙
    fn center(&mut self, me: &mut Player, i: &Input, f: &feel::Camera, dt: f32) {
        if i.center && self.third {
            self.back = Some((me.front(), f.center));
        } else if i.look.length() > 0.004 {
            self.back = None;
        }
        let Some((to, left)) = self.back else { return };
        let k = (dt / left.max(1e-4)).min(1.0);
        // 剩下的角度按剩下的时间分，先快后慢，最后正好转到
        let k = 1.0 - (1.0 - k) * (1.0 - k);
        me.yaw += angle(to - me.yaw) * k;
        me.pitch += (f.rest - me.pitch) * k;
        self.back = (left > dt).then_some((to, left - dt));
    }
    /// 横着走时镜头慢慢转过去跟在身后；手动转镜头、拿东西、用工具时不插手
    pub fn trail(&mut self, me: &mut Player, sim: &Sim, i: &Input, f: &feel::Camera, dt: f32) {
        self.center(me, i, f, dt);
        self.looked = if i.look.length() > 1e-4 { 0.0 } else { self.looked + dt };
        // 开场镜头五秒多；玩家一动手就赶紧收回来
        let hurry = i.look.length() > 1e-4 || i.fwd != 0.0 || i.side != 0.0 || i.jump || i.lmb || i.take;
        self.intro = (self.intro + dt / if hurry { 0.6 } else { 5.4 }).min(1.0);
        // 飞着的时候镜头只归人管，往旁边飞也不自己转
        let busy = !self.third || !self.auto || me.aloft() || me.climb || me.held.is_some() || me.using > 0.0 || self.looked < 0.6;
        let v = (me.pace / 6.0).clamp(0.0, 1.0);
        let to = if busy { 0.0 } else { -i.side / vec2(i.side, i.fwd).length().max(1.0) * v * f.turn };
        // 起得慢，收得快
        let rate = if busy { 14.0 } else if to.abs() > self.drift.abs() { 1.6 } else { 7.0 };
        let was = self.drift;
        self.drift = ease(was, to, rate, dt);
        me.yaw += (was + self.drift) * 0.5 * dt;
        // 爬着绕过墙角时，镜头跟着转到能看清墙面的一边
        if let Some(c) = me.cling.filter(|_| self.third && self.auto && self.looked > 0.6 && i.fwd.abs() + i.side.abs() > 0.3) {
            let off = angle(c.out.x.atan2(c.out.z) - me.yaw);
            me.yaw += off.signum() * (off.abs() - 0.6).clamp(0.0, f.wall * dt);
        }
        // 看天看地走了一阵又没碰鼠标：慢慢放平，好看见路。下坡时多往下看一点，上坡时往上
        if !busy && self.looked > 1.5 && me.grounded && me.pace > 1.5 {
            let go = vec2(me.vel.x, me.vel.z).normalize_or_zero() * 4.0;
            let slope = (sim.field.ground(me.pos.x + go.x, me.pos.z + go.y) - sim.field.ground(me.pos.x, me.pos.z)) / 4.0;
            let rest = (f.rest + slope * 0.4 * i.fwd.max(0.0)).clamp(-0.45, 0.0);
            let flat = me.pitch.clamp(rest - 0.12, rest + 0.16);
            me.pitch = ease(me.pitch, flat, 1.0, dt);
        }
    }
    /// 越肩镜头：跟着角色，被墙挡住时收近，之后慢慢拉远。dt 为 0 时一步到位
    pub fn follow(&mut self, me: &Player, sim: &Sim, talk: bool, f: &feel::Camera, dt: f32) {
        let step = me.pos - self.last;
        self.last = me.pos;
        let snap = dt <= 0.0 || step.length() > 3.0;
        // 举着一面大布时退远，布和前面的路都看得见；飞起来越高越快退得越远，快落地时又收回来
        let sail = me.wing();
        let far = sail.map_or(1.0, |w| if w.aloft > 0.0 {
            let v = me.vel.length();
            // 被热气托起来时再退一点，看得见自己升了多高
            f.fly + f.high * (w.high / 30.0).clamp(0.0, 1.0) + f.fast * ((v - 8.0) / 12.0).clamp(0.0, 1.0) + f.rise * (me.flight.rise / 3.0).clamp(0.0, 1.0)
        } else { 1.45 });
        // 被风筝吊着也退远，看得见头上的风筝和脚下的地
        let far = me.line.as_ref().map_or(far, |l| 1.5 + 0.7 * (l.high / 12.0).clamp(0.0, 1.0));
        // 冲刺、爬墙时也退开一点，看得见要去的地方
        let far = if sail.is_some() || me.line.is_some() { far } else if me.climb { f.climb } else if me.far.is_some() { f.hand[0] } else { 1.0 + (f.run - 1.0) * ((me.pace - 5.0) / 2.0).clamp(0.0, 1.0) };
        let sail = sail.is_some() || me.line.is_some();
        // 收了布以后镜头也慢慢回来，不一下子扑到背上
        self.soar = if sail { 1.0 } else { (self.soar - dt / 1.5).max(0.0) };
        let zoom = self.zoom * far;
        self.idle = if me.held.is_some() && !sail || me.using > 0.0 { 0.0 } else { self.idle + dt };
        // 停手一会儿再退回去，连着敲几下锤子时镜头不来回动
        let close = if self.idle < 0.9 || talk { 1.0 } else { 0.0 };
        if snap {
            (self.pivot, self.lag, self.near, self.dist) = (me.pos.y, Vec2::ZERO, close, zoom);
        } else {
            self.near = ease(self.near, close, 6.0, dt);
            self.dist = ease(self.dist, zoom, 1.8 + 7.2 * (1.0 - self.soar), dt);
            // 上台阶时高度平滑过渡；用工具时跟紧，瞄得准
            let gap = trail_by(me.pos.y - step.y - self.pivot, step.y, 14.0, dt);
            self.pivot = me.pos.y - gap.clamp(-1.2, 1.2);
            let k = 12.0 + 20.0 * self.near;
            self.lag = vec2(trail_by(self.lag.x, step.x, k, dt), trail_by(self.lag.y, step.z, k, dt)).clamp_length_max(0.9);
        }
        if !self.third {
            self.at = me.eye();
            self.shot = None;
            return;
        }
        let (d, r) = (me.dir(), me.right());
        let head = vec3(me.pos.x - self.lag.x, self.pivot + f.head, me.pos.z - self.lag.y);
        // 说话时镜头再往旁边让，免得挡住对方；旁边有墙、头上有梁就少让一点
        let out = if talk { 1.0 } else if me.far.is_some() { f.hand[1] } else { f.side };
        let side = (Camera::clear(sim, head, r, out + 0.25) - 0.25).clamp(0.0, out);
        self.side = if snap { side } else { ease(self.side, side, 7.0, dt) };
        let o = head + r * self.side;
        let lift = (Camera::clear(sim, o, Vec3::Y, f.lift + 0.25) - 0.25).clamp(0.0, f.lift);
        self.lift = if snap { lift } else { ease(self.lift, lift, 7.0, dt) };
        let o = o + Vec3::Y * self.lift;
        // 低头看时退远，看得见四周；抬头看时贴近，不钻进地里
        let (down, up) = (((-me.pitch - 0.3) / 0.9).clamp(0.0, 1.0), (me.pitch / 0.8).clamp(0.0, 1.0));
        let far = self.dist * (1.0 + 0.30 * down - 0.45 * up);
        let want = far + (f.near.min(self.dist) * (1.0 - 0.25 * up) - far) * self.near;
        let (hard, soft) = Camera::room(sim, o, d, r, want);
        let to = hard.min(soft).min(self.coming(me, sim, o, d, want, f.pull));
        // 身后几乎没地方：隔着墙看，墙不画出来，总看得见人。只有地面挡得住
        let land = Camera::land(sim, o, -d, want + 0.2) - 0.2;
        self.apart = self.near < 0.5 && !talk && land > TIGHT + 0.6 && to < if self.apart { TIGHT + 0.8 } else { TIGHT };
        let (to, hard) = if self.apart { (land.min(want).min(APART), land) } else { (to, hard) };
        if snap {
            self.boom = to;
        } else if to < self.boom {
            self.open = 0.0;
            // 看着快被挡住时先慢慢收，真挡住了就赶紧收，都不在一帧里跳过去
            let slow = ease(self.boom, to, if self.near > 0.5 { 7.0 } else { 9.0 }, dt);
            self.boom = slow.min(hard).max(self.boom - f.pull * dt);
        } else {
            self.open += dt;
            if self.open > 0.25 {
                self.boom = ease(self.boom, to, 3.5, dt);
            }
        }
        let wall = Camera::room(sim, o, d, r, self.boom).0 < self.boom - 0.05;
        self.cut = if wall { 0.2 } else { self.cut - dt };
        self.at = o - d * self.boom;
        self.at.y = self.at.y.max(sim.field.ground(self.at.x, self.at.z) + 0.25);
        self.shot = (self.intro < 1.0).then(|| {
            // 先看着人躺在沙滩上，等人起来，从脸前绕到背后，最后正好接上平时的镜头
            let s = ((self.intro - 0.18) / 0.82).max(0.0);
            let k = s * s * (3.0 - 2.0 * s);
            let up = ((self.intro - 0.22) / 0.34).clamp(0.0, 1.0);
            let low = 1.0 - up * up * (3.0 - 2.0 * up);
            let turn = Quat::from_rotation_y((1.0 - k) * 2.7);
            let v = turn * d;
            let c = head + turn * r * self.side * k + Vec3::Y * (self.lift * k - 0.15 * (1.0 - k) - 1.05 * low);
            let l = self.boom + (2.3 + 0.7 * low - self.boom) * (1.0 - k);
            let l = (Camera::clear(sim, c, -v, l + 0.2) - 0.2).max(0.3).min(l);
            let mut eye = c - v * l;
            eye.y = eye.y.max(sim.field.ground(eye.x, eye.z) + 0.15);
            (eye, v)
        });
    }
    /// 照现在的速度走下去，接下来半秒里身后会剩多少地方；还来得及慢慢收的不算
    fn coming(&self, me: &Player, sim: &Sim, o: Vec3, d: Vec3, want: f32, pull: f32) -> f32 {
        let v = vec3(me.vel.x, if me.grounded { 0.0 } else { me.vel.y }, me.vel.z);
        let speed = v.length();
        if speed < 1.0 || me.pace < speed * 0.4 {
            return want;
        }
        // 从头顶出发走两小段：撞上墙角就贴着墙滑过去，和人一样
        let mut p = vec3(me.pos.x, o.y, me.pos.z);
        let (mut v, mut most, mut was) = (v, want, 0.0);
        for t in AHEAD {
            let step = v * (t - was);
            was = t;
            let l = step.length();
            if l < 1e-3 {
                break;
            }
            match sim.ray(p, step / l, l + 0.3) {
                Some((k, at, n)) if !k.is_some_and(|k| !sim.is_fixed(k) || sim.lib().get(sim.parts[k].mat).soft) => {
                    let go = (at.distance(p) - 0.3).max(0.0);
                    p += step / l * go;
                    let left = (l - go).max(0.0) / v.length();
                    v -= n * v.dot(n).min(0.0);
                    v.y = v.y.min(0.0);
                    p += v * left;
                }
                _ => p += step,
            }
            // 沿着坡走时高度跟着地面变
            let y = if me.grounded { p.y + sim.field.ground(p.x, p.z) - sim.field.ground(me.pos.x, me.pos.z) } else { p.y };
            let l = (Camera::clear(sim, vec3(p.x, y, p.z), -d, want + 0.2) - 0.2).max(0.3);
            most = most.min(l + pull * 0.7 * t);
        }
        most
    }
    /// 身后有多少地方：前一个数是墙和地面，不能穿过去；后一个数是最好收到哪里，
    /// 包括树干、大片树叶，以及再转一点或再走几步就会碰到的墙
    fn room(sim: &Sim, o: Vec3, d: Vec3, r: Vec3, want: f32) -> (f32, f32) {
        let u = r.cross(d);
        let (mut hard, mut soft) = (want, want);
        for (x, y) in [(0.0, 0.0), (0.2, 0.0), (-0.2, 0.0), (0.0, 0.2), (0.0, -0.2)] {
            let (l, thin) = Camera::sight(sim, o, (-d * want + r * x + u * y).normalize(), want + 0.2, true);
            let l = (l - 0.2).max(0.15);
            if thin {
                soft = soft.min(l);
            } else {
                hard = hard.min(l);
            }
        }
        // 往两旁和上下探一探，偏得越多越不着急
        for (x, y) in [(0.15, 0.0), (-0.15, 0.0), (0.35, 0.0), (-0.35, 0.0), (0.6, 0.0), (-0.6, 0.0), (0.0, 0.2), (0.0, -0.2)] {
            let (l, thin) = Camera::sight(sim, o, (-d + r * x + u * y).normalize(), want + 0.2, false);
            if !thin {
                // 只是旁边有墙时留一步远，不贴到后脑勺上
                soft = soft.min(((l - 0.2).max(0.15) + want * (f32::abs(x) + f32::abs(y) * 2.0) * 1.4).max(1.6));
            }
        }
        (hard, soft)
    }
    /// 镜头和人之间有墙，画面里要藏起来
    pub fn cuts(&self) -> bool {
        self.third && self.cut > 0.0
    }
    /// 只算地面，离挡住还有多远
    fn land(sim: &Sim, o: Vec3, d: Vec3, max: f32) -> f32 {
        let mut s = 0.0;
        for _ in 0..12 {
            match sim.ray(o + d * s, d, max - s) {
                None => return max,
                Some((None, at, _)) => return at.distance(o),
                Some((_, at, _)) => s = at.distance(o) + 0.05,
            }
            if s >= max {
                return max;
            }
        }
        max
    }
    /// 镜头能否穿过去：叶子和能踢开的小东西不挡镜头
    fn clear(sim: &Sim, o: Vec3, d: Vec3, max: f32) -> f32 {
        Camera::sight(sim, o, d, max, false).0
    }
    /// 同上，另外说明挡住的是不是树干、柱子这类细东西。leaf：大片的树叶也算挡住，和细东西一样对待
    fn sight(sim: &Sim, o: Vec3, d: Vec3, max: f32, leaf: bool) -> (f32, bool) {
        let mut s = 0.0;
        for _ in 0..4 {
            let Some((p, at, _)) = sim.ray(o + d * s, d, max - s) else { return (max, true) };
            let l = at.distance(o);
            let soft = p.is_some_and(|i| sim.lib().get(sim.parts[i].mat).soft);
            if leaf && soft && p.is_some_and(|i| sim.is_fixed(i) && sim.parts[i].size.min_element() > 0.7) {
                return (l, true);
            }
            if !soft && !p.is_some_and(|i| !sim.is_fixed(i) && sim.body_mass(i) < 20.0) {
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
        // 镜头离人多远，视线就多看多远：人够得着的都要点得中，和画面上的提示一致
        let max = if self.third { max + self.origin(me).distance(me.eye()).max(1.5) } else { max };
        self.look_at(me, sim, max).filter(|a| a.at.distance(me.eye()) <= reach + 0.2)
    }
    fn look_at(&self, me: &Player, sim: &Sim, max: f32) -> Option<Aim> {
        let (o, d) = (self.origin(me), me.dir());
        let hit = sim.ray_past(sim.held, o, d, max);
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
