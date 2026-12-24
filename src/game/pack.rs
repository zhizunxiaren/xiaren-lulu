//! 背包的用法：收起眼前或手里的东西，打开看一眼，拿到手里或放到脚边。
use engine::base::math::*;
use engine::view::render::Ui;
use engine::world::sim::{groups, G_SOLID, G_TERRAIN};
use engine::world::stream::pocket::Pocketed;
use rapier3d::parry::shape::Cuboid;
use rapier3d::prelude::{Pose, QueryFilter};

use super::camera::Aim;
use super::cues::Cue;
use super::hud::wrap;
use super::{Game, Input};
use crate::bag::{gear, Guard};
use crate::hero::Deed;

/// 伸手够得着多远
const REACH: f32 = 4.2;

impl Game {
    /// 收起手里的东西；空着手就收起准星指着的那件
    pub(super) fn stow(&mut self) {
        if let Some(k) = self.left_near() {
            return self.regain(k);
        }
        let aimed = || self.pointed(REACH).and_then(|a: Aim| a.part);
        let Some(i) = self.held_part().or_else(aimed) else {
            if !self.pluck() {
                self.say("对准一件东西再按 F 收起来");
            }
            return;
        };
        if self.sim.is_fixed(i) {
            return self.say("它是固定住的，砸断或烧断才拿得走");
        }
        let (kg, half, t) = self.heft(i);
        if let Err(e) = self.me.bag.takes(kg, half, t) {
            return self.say(e);
        }
        let name = self.nickname(i);
        match self.sim.pocket(i) {
            Ok(mut p) => {
                p.title = name.unwrap_or(p.title);
                let pg = self.sim.pg.clone();
                let gear = gear(&pg, &p).is_some();
                self.say(if gear { format!("收好了：{}。按 B 打开背包，点它就穿戴上", p.title) } else { format!("收好了：{} {:.1} 公斤", p.title, p.kg) });
                self.me.bag.items.push(p);
                self.me.held = None;
                self.do_now(Deed::Bag, 0.8);
                self.cue(Cue::Grab);
            }
            Err(e) => self.say(e),
        }
    }
    /// 整件东西多重、半边长多少、最烫的地方多少度
    fn heft(&self, i: usize) -> (f32, Vec3, f32) {
        let ids = self.sim.siblings(i).iter().filter(|j| self.sim.parts[**j].alive);
        let t = ids.map(|j| self.sim.parts[*j].t).fold(self.sim.parts[i].t, f32::max);
        (self.sim.body_mass(i), self.extent(i).1, t)
    }
    /// 把背包里第 k 件拿到手里，或者放到脚边
    pub fn draw_out(&mut self, k: usize, hold: bool) {
        if k >= self.me.bag.items.len() {
            return;
        }
        let half = self.me.bag.items[k].half;
        let Some(at) = self.room(half) else { return self.say("这里太挤，换个宽敞的地方再拿") };
        let p = self.me.bag.items.remove(k);
        let title = p.title.clone();
        let ids = self.sim.unpocket(p, at);
        self.do_now(Deed::Bag, 0.8);
        let Some(i) = ids.first().copied() else { return self.say(format!("{title}已经化光了")) };
        if hold {
            self.me.held = None;
            self.take_hold(i, self.sim.pos(i), 1.3);
        } else {
            self.cue(Cue::Place);
        }
    }
    /// 身前哪里放得下这么大的东西
    fn room(&self, half: Vec3) -> Option<Vec3> {
        let r = vec2(half.x, half.z).length();
        let shape = Cuboid::new((half - Vec3::splat(0.02)).max(Vec3::splat(0.02)));
        let q = QueryFilter::default().groups(groups(u32::MAX, G_TERRAIN | G_SOLID));
        let turns = [0.0, 0.6, -0.6, 1.2, -1.2, 2.0, -2.0, 3.1];
        let lifts = [0.0, 0.35, 0.8, 1.3];
        lifts.iter().flat_map(|y| turns.iter().map(move |a| (*y, *a))).find_map(|(y, a)| {
            let d = Quat::from_rotation_y(self.me.yaw + a) * Vec3::NEG_Z;
            let at = self.me.pos + d * (0.45 + r) + Vec3::Y * y;
            let at = at.with_y(at.y.max(self.sim.ground(at.x, at.z) + half.y + 0.05));
            // 不能隔着墙递过去
            let open = self.sim.ray(self.me.pos + Vec3::Y * 0.3, (at - self.me.pos).normalize_or(d), at.distance(self.me.pos)).is_none();
            (open && self.sim.phys.intersect_shape(Pose::from_translation(at), &shape, q).next().is_none()).then_some(at)
        })
    }
    /// 背包：左键拿到手里，右键放到脚边
    pub(super) fn bag_page(&mut self, u: &mut Ui, input: &Input) {
        let (cols, cw, ch) = (5usize, 132.0, 132.0);
        let n = self.me.bag.items.len();
        let rows = n.div_ceil(cols).max(1);
        let worn = self.me.bag.worn.len();
        let wear = if worn > 0 { 62.0 } else { 0.0 };
        let (bw, bh) = (cols as f32 * cw + 32.0, rows as f32 * ch + 100.0 + wear);
        let (x0, y0) = (u.w() / 2.0 - bw / 2.0, u.h() / 2.0 - bh / 2.0 - 20.0);
        let (gold, ink, dim) = ([0.98, 0.76, 0.36, 1.0], [0.96, 0.95, 0.92, 1.0], [0.78, 0.78, 0.75, 1.0]);
        u.rect(x0, y0, bw, bh, 14.0, [0.05, 0.055, 0.065, 0.90]);
        u.label(x0 + 20.0, y0 + 14.0, 20.0, gold, "背包");
        let (kg, max) = (self.me.bag.kg(), self.me.bag.holds());
        // 空的加起来是负零，加 0 才不会写成 -0
        let s = format!("{:.0} / {max:.0} 公斤", kg + 0.0);
        let tw = u.width(&s, 15.0);
        u.label(x0 + bw - tw - 20.0, y0 + 17.0, 15.0, if kg > max { [0.95, 0.5, 0.3, 1.0] } else { ink }, &s);
        u.rect(x0 + 80.0, y0 + 24.0, bw - tw - 120.0, 5.0, 2.5, [1.0, 1.0, 1.0, 0.14]);
        u.rect(x0 + 80.0, y0 + 24.0, (bw - tw - 120.0) * (kg / max).min(1.0), 5.0, 2.5, gold);
        if n == 0 {
            u.label(x0 + 20.0, y0 + 74.0, 16.0, dim, "还是空的。对准能搬动的东西按 F，就收进来");
        }
        u.label(x0 + 20.0, y0 + bh - 32.0, 14.0, dim, "左键拿到手里　右键放到脚边　B 或 Esc 关上");
        let m = input.mouse / u.scale;
        let pg = self.sim.pg.clone();
        // 身上穿戴着的，排成一行小格
        let mut off = None;
        for k in 0..worn {
            let (x, y) = (x0 + 16.0 + k as f32 * cw, y0 + bh - wear - 44.0);
            let hot = m.x >= x && m.x < x + cw && m.y >= y && m.y < y + 58.0;
            u.rect(x + 3.0, y + 3.0, cw - 6.0, 52.0, 8.0, if hot { [0.93, 0.70, 0.30, 0.95] } else { [0.36, 0.52, 0.40, 0.55] });
            let c = if hot { [0.1, 0.08, 0.05, 1.0] } else { ink };
            u.label(x + 13.0, y + 9.0, 16.0, c, &self.me.bag.worn[k].title);
            u.label(x + 13.0, y + 32.0, 13.0, if hot { c } else { dim }, if hot { "点一下脱下来" } else { "穿戴着" });
            if hot && input.lmb_down {
                off = Some(k);
            }
        }
        if let Some(k) = off {
            self.me.bag.take_off(k, &pg);
            self.cue(Cue::Grab);
        }
        let mut pick = None;
        for k in 0..n {
            let (x, y) = (x0 + 16.0 + (k % cols) as f32 * cw, y0 + 50.0 + (k / cols) as f32 * ch);
            let hot = m.x >= x && m.x < x + cw && m.y >= y && m.y < y + ch;
            u.rect(x + 3.0, y + 3.0, cw - 6.0, ch - 6.0, 8.0, if hot { [0.93, 0.70, 0.30, 0.95] } else { [1.0, 1.0, 1.0, 0.08] });
            let Some(p) = self.me.bag.items.get(k) else { break };
            let c = if hot { [0.1, 0.08, 0.05, 1.0] } else { ink };
            u.icon(x + cw / 2.0 - 32.0, y + 10.0, 64.0, &p.ghosts);
            if let Some(l) = wrap(u, &p.title, 15.0, cw - 20.0).first() {
                let tw = u.width(l, 15.0);
                u.label(x + (cw - tw) / 2.0, y + 78.0, 15.0, c, l);
            }
            let s = weight(p);
            let tw = u.width(&s, 13.0);
            u.label(x + (cw - tw) / 2.0, y + ch - 30.0, 13.0, if hot { c } else { dim }, &s);
            if hot {
                if let Some(d) = gear(&pg, p) {
                    u.label(x0 + 300.0, y0 + bh - 32.0, 14.0, gold, &format!("左键穿上：{}", virtue(&Guard::of(d))));
                }
            }
            if hot && (input.lmb_down || input.rmb_down) {
                pick = Some((k, input.lmb_down));
            }
        }
        if let Some((k, true)) = pick.filter(|p| gear(&pg, &self.me.bag.items[p.0]).is_some()) {
            self.me.bag.wear(k, &pg);
            self.do_now(Deed::Bag, 0.8);
            self.cue(Cue::Grab);
        } else if let Some((k, hold)) = pick {
            self.draw_out(k, hold);
            self.packing = !hold && !self.me.bag.items.is_empty();
        }
    }
}
/// 穿上有什么用
fn virtue(g: &Guard) -> String {
    let all = [(g.warm > 0.0, "不怕冷"), (g.shock > 0.0, "不怕电"), (g.smoke > 0.0, "不怕烟"), (g.fire > 0.0, "耐火"), (g.climb > 0.0, "爬山省力"), (g.hold > 0.0, "多背东西")];
    all.iter().filter(|a| a.0).map(|a| a.1).collect::<Vec<_>>().join("，")
}
fn weight(p: &Pocketed) -> String {
    if p.kg < 10.0 { format!("{:.1} 公斤", p.kg) } else { format!("{:.0} 公斤", p.kg) }
}
