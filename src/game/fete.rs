//! 灯塔点亮以后的岛：家家门口、水井、货摊和棚子都挂上灯和小旗，海上重新有船来往。只画出来，不动世界。
//! 东西都挂在房子还在的门柱上，房子塌了、烧了就跟着没有。
use engine::base::math::*;
use engine::view::render::{Extra, FxInst, Light};

use super::{Game, Mode};
use crate::hero::{self, smooth};

/// 挂灯的地方：什么东西上、柱子的半宽和半厚
const POSTS: [(&str, f32, f32); 4] = [("house", 0.06, 0.07), ("well", 0.06, 0.06), ("stall", 0.05, 0.05), ("shed", 0.09, 0.09)];
/// 每隔多少步重新找一遍门柱
const LOOK: u64 = 45;
#[derive(Default)]
pub(super) struct Fete {
    /// 一处两根柱子的顶，和朝外的方向
    doors: Vec<(Vec3, Vec3, Vec3)>,
    at: Option<u64>,
}
/// 远处来往的船：绕岛的半径、快慢、从哪开始
const SHIPS: [(f32, f32, f32); 3] = [(205.0, 0.010, 0.4), (238.0, -0.0075, 2.6), (225.0, 0.0088, 4.5)];

/// 主菜单背后是什么时辰：太阳刚贴着海面
pub(super) const TITLE_HOUR: f32 = 17.62;

impl Game {
    /// 灯点亮了、结局也看完了
    fn merry(&self) -> bool {
        self.mode == Mode::Island && self.story.ending.is_some()
    }
    /// 天黑到几成，灯就亮几成
    pub(super) fn dusk(&self) -> f32 {
        let h = if self.mode == Mode::Title { TITLE_HOUR } else { self.sim.hour };
        let gloom = smooth(0.5, 1.0, self.sim.sky.cloud) * 0.6;
        (1.0 - smooth(5.6, 6.8, h) * (1.0 - smooth(17.0, 18.6, h))).max(gloom)
    }
    /// 门口的灯挂在哪
    pub fn lanterns(&self) -> Vec<Vec3> {
        if !self.merry() { vec![] } else { self.fete.doors.iter().flat_map(|(a, b, out)| [*a, *b].map(|p| p + *out * 0.24 - Vec3::Y * 0.52)).collect() }
    }
    pub(super) fn find_doors(&mut self) {
        if !self.merry() || self.fete.at.is_some_and(|t| self.sim.ticks < t + LOOK) {
            return;
        }
        self.fete.at = Some(self.sim.ticks);
        let mut posts: Vec<(usize, usize)> = vec![];
        for (i, p) in self.sim.parts.iter().enumerate().filter(|(_, p)| p.alive && p.char < 0.6 && !p.burning) {
            // 认得出门柱、井架、棚柱的粗细；长的那一边是竖着的
            let Some(w) = POSTS.iter().find(|w| w.0 == self.sim.ents[p.ent].name) else { continue };
            let (thick, tall) = (p.size.y.min(p.size.z), p.size.y.max(p.size.z));
            if (p.size.x - w.1).abs() < 0.005 && (thick - w.2).abs() < 0.005 && tall > 0.9 && self.sim.is_fixed(i) {
                posts.push((p.ent, i));
            }
        }
        self.fete.doors.clear();
        for w in posts.chunk_by(|a, b| a.0 == b.0) {
            // 四根柱子的挑同一边的两根；缺了柱子就不挂
            let w = match w {
                [a, b] => [a, b],
                [a, _, b, _] => [a, b],
                _ => continue,
            };
            let (a, b) = (self.sim.pos(w[0].1), self.sim.pos(w[1].1));
            let p = &self.sim.parts[w[0].1];
            let up = Vec3::Y * p.size.y.max(p.size.z);
            let mut out = (b - a).cross(Vec3::Y).normalize_or(Vec3::Z);
            // 朝外：离房子中间更远的那一边
            let (mut c, mut n) = (Vec3::ZERO, 0.0);
            for (i, _) in self.sim.parts.iter().enumerate().filter(|(_, q)| q.alive && q.ent == w[0].0) {
                (c, n) = (c + self.sim.pos(i), n + 1.0);
            }
            if out.dot((a + b) / 2.0 - c / n) < 0.0 {
                out = -out;
            }
            self.fete.doors.push((a + up, b + up, out));
        }
    }
    pub(super) fn trim(&self, out: &mut Vec<Extra>) {
        if !self.merry() {
            return;
        }
        let eye = self.cam.at;
        let lit = self.dusk();
        for (n, (a, b, away)) in self.fete.doors.iter().enumerate().filter(|(_, d)| d.0.distance(eye) < 120.0) {
            for p in [*a, *b] {
                hero::lantern(p, *away, lit, out);
            }
            if a.distance(eye) < 70.0 {
                hero::bunting(*a + *away * 0.10, *b + *away * 0.10, self.time + n as f32, self.sim.field.wind.length(), out);
            }
        }
        for (at, yaw) in self.traffic() {
            out.extend(hero::ship(at, yaw, self.time + at.x));
        }
    }
    /// 船在哪、朝哪
    fn traffic(&self) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        // 点亮那天晚上海上只有那一条船
        let on = self.story.ending.is_some_and(|t| t > 900.0);
        SHIPS.iter().filter(move |_| on).filter_map(|(r, w, from)| {
            let a = from + self.time * w;
            let p = vec3(a.cos() * r, 0.0, a.sin() * r);
            let v = vec2(-a.sin(), a.cos()) * w.signum();
            // 东北角有沙堤和北岸，只走水够深的地方
            (self.sim.ground(p.x, p.z) < -1.0).then_some((p, (-v.x).atan2(-v.y)))
        })
    }
    pub(super) fn trim_lights(&self, eye: Vec3, out: &mut Vec<Light>) {
        let lit = self.dusk();
        if lit < 0.1 || !self.merry() {
            return;
        }
        let mut all: Vec<Vec3> = self.fete.doors.iter().map(|d| (d.0 + d.1) / 2.0 + d.2 * 1.3 - Vec3::Y * 0.4).filter(|p| p.distance(eye) < 45.0).collect();
        all.sort_by(|a, b| a.distance_squared(eye).total_cmp(&b.distance_squared(eye)));
        // 一户一盏就够，最多照六处，不和火抢
        out.extend(all.into_iter().take(6).map(|p| Light { p, r: 14.0, c: vec3(1.7, 0.95, 0.42) * 4.5 * lit }));
        out.truncate(16);
    }
    /// 灯外面的一圈光晕
    pub(super) fn halos(&self, out: &mut Vec<FxInst>) {
        let lit = self.dusk();
        if lit < 0.1 || !self.merry() {
            return;
        }
        let glow = |p: Vec3, s: f32, a: f32| FxInst { ps: [p.x, p.y, p.z, s + p.distance(self.cam.at) * 0.006], c: [3.0, 1.6, 0.6, a * lit], k: [2.0, 0.0, 0.0, 0.0], vel: [0.0; 4] };
        out.extend(self.lanterns().into_iter().filter(|p| p.distance(self.cam.at) < 130.0).map(|p| glow(p, 0.36, 0.75)));
        out.extend(self.traffic().map(|(p, _)| glow(p + Vec3::Y * 3.4, 0.35, 0.9)));
    }
}
