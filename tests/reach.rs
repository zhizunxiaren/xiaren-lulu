//! 隔空手：抓起、推远拉近、转动、粘合、拆开，照王国之泪的路数。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;

struct Yard {
    g: Game,
    at: Vec3,
}
/// 实验场边上铲平的一块空地，人站在正中，脸朝北（-z）
fn yard() -> Yard {
    let mut g = Game::new(false);
    g.start_lab();
    let c = vec2(-24.0, 0.0);
    let y = g.sim.ground(c.x, c.y);
    for i in g.sim.field.around(c, 14.0) {
        g.sim.field.h[i] = y;
    }
    // 旁边池子里的水别淌过来
    for l in &mut g.sim.field.liq {
        for i in 0..l.len() {
            l[i] = 0.0;
        }
    }
    for k in 0..15 * 15 {
        g.sim.reshape(vec3(c.x + (k % 15) as f32 * 2.0 - 14.0, y, c.y + (k / 15) as f32 * 2.0 - 14.0), 1.5, 0.0);
    }
    g.me.pos = vec3(c.x, y + 0.9, c.y);
    g.me.vel = Vec3::ZERO;
    (g.me.yaw, g.me.pitch) = (0.0, 0.0);
    let mut v = Yard { g, at: vec3(c.x, y, c.y) };
    v.go(&Input::default(), 0.5);
    v
}
impl Yard {
    fn go(&mut self, i: &Input, s: f32) {
        for _ in 0..(s / DT).round() as usize {
            self.g.update(i, DT);
        }
    }
    fn wait(&mut self, s: f32) {
        self.go(&Input::default(), s);
    }
    /// 按一下
    fn tap(&mut self, f: impl Fn(&mut Input)) {
        let mut i = Input::default();
        f(&mut i);
        self.go(&i, DT);
        self.wait(DT);
    }
    /// 摆一件，返回它的第一个部件
    fn put(&mut self, name: &str, x: f32, z: f32, y: f32) -> usize {
        let e = self.g.sim.spawn_asset(name, self.at + vec3(x, y, z), 0.0).unwrap();
        let i = (0..self.g.sim.parts.len()).find(|i| self.g.sim.parts[*i].alive && self.g.sim.parts[*i].ent == e).unwrap();
        self.wait(0.6);
        i
    }
    fn face(&mut self, p: Vec3) {
        for _ in 0..40 {
            let o = self.g.view().eye;
            let d = p - o;
            self.g.me.yaw = (-d.x).atan2(-d.z);
            self.g.me.pitch = d.y.atan2(vec2(d.x, d.z).length());
            self.wait(DT);
        }
    }
    /// 整件东西的中心
    fn mid(&self, i: usize) -> Vec3 {
        let s = &self.g.sim;
        s.phys.bodies[s.parts[i].body].center_of_mass()
    }
    fn grab(&mut self, i: usize) {
        self.face(self.mid(i));
        if !self.g.reaching() {
            self.tap(|k| k.reach = true);
        } else {
            self.tap(|k| k.lmb_down = true);
        }
        let own = self.g.reached().unwrap_or_else(|| panic!("没抓起来，眼睛 {:?}，朝 {:?}，东西在 {:?}", self.g.view().eye - self.at, self.g.view().dir, self.mid(i) - self.at));
        assert_eq!(self.g.sim.parts[own].body, self.g.sim.parts[i].body);
    }
    fn one(&self, a: usize, b: usize) -> bool {
        self.g.sim.parts[a].body == self.g.sim.parts[b].body
    }
    fn whole(&self, i: usize) -> f32 {
        self.g.sim.body_mass(i)
    }
}
#[test]
fn lifts_moves_and_turns_from_afar() {
    let mut v = yard();
    let c = v.put("crate", 0.0, -7.0, 0.05);
    let kg = v.whole(c);
    v.grab(c);
    v.g.me.pitch = 0.25;
    v.wait(1.5);
    let p = v.mid(c) - v.at;
    assert!(p.y > 1.8 && (-9.0..-4.0).contains(&p.z), "没提起来：{p:?}");
    // 停在空中不晃
    let a = v.mid(c);
    v.wait(0.5);
    assert!(v.mid(c).distance(a) < 0.03, "还在晃 {:?}", v.mid(c) - a);
    // 滚轮推远、拉近，有头有尾
    for _ in 0..5 {
        v.tap(|k| k.wheel = 1.0);
    }
    v.wait(1.0);
    let far = v.mid(c).distance(v.g.me.pos);
    for _ in 0..40 {
        v.tap(|k| k.wheel = -1.0);
    }
    v.wait(2.0);
    let near = v.mid(c).distance(v.g.me.pos);
    assert!(far > 8.5 && (1.3..4.0).contains(&near), "推远 {far}，拉近 {near}");
    // 人转身它跟着
    v.g.me.yaw = 1.5;
    v.wait(1.5);
    let d = v.mid(c) - v.g.me.pos;
    assert!(d.x < -1.0 && d.z.abs() < 1.8, "没跟着转身 {d:?}");
    // 按住右键按 D，转一格；人不动
    let (r, at) = (v.g.sim.pose(c).rotation, v.g.me.pos);
    v.go(&Input { rmb: true, side: 1.0, ..Default::default() }, 0.7);
    v.go(&Input { rmb: true, ..Default::default() }, 0.2);
    let turned = r.angle_between(v.g.sim.pose(c).rotation).to_degrees();
    assert!((turned - 45.0).abs() < 8.0 && v.g.me.pos.distance(at) < 0.1, "转了 {turned} 度，人走了 {}", v.g.me.pos.distance(at));
    // 松手就掉下去，没有甩出去，也没碎
    v.tap(|k| k.lmb_down = true);
    assert!(v.g.reached().is_none() && v.g.reaching());
    v.wait(1.5);
    assert!(v.mid(c).y - v.at.y < 0.6 && (v.whole(c) - kg).abs() < 1.0);
    v.tap(|k| k.reach = true);
    assert!(!v.g.reaching());
}
/// 两只箱子靠近就亮，一按粘成一件；提起来一起走；晃几下就拆开
#[test]
fn two_things_become_one_and_part_again() {
    let mut v = yard();
    let a = v.put("crate", -1.0, -6.0, 0.05);
    let b = v.put("crate", 1.2, -6.0, 0.05);
    let kg = (v.whole(a), v.whole(b));
    v.grab(a);
    v.g.me.pitch += 0.05;
    let to = v.mid(b);
    v.face(to + vec3(-0.75, 0.25, 0.0));
    v.wait(1.2);
    let other = v.g.joinable().expect("挨近了没亮");
    assert!(v.one(other, b));
    v.tap(|k| k.lmb_down = true);
    assert!(v.one(a, b), "没粘上");
    assert!((v.whole(a) - kg.0 - kg.1).abs() < 3.0, "{} 和 {kg:?}", v.whole(a));
    // 面对面贴平
    let (ra, rb) = (v.g.sim.pose(a).rotation, v.g.sim.pose(b).rotation);
    let off = Vec3::AXES.into_iter().map(|x| Vec3::AXES.into_iter().map(|y| (ra * x).dot(rb * y).abs()).fold(0.0, f32::max)).fold(1.0, f32::min);
    assert!(off > 0.995, "歪着 {off}");
    v.wait(0.5);
    v.grab(b);
    v.g.me.pitch = 0.3;
    v.wait(1.5);
    assert!(v.mid(a).y - v.at.y > 1.8, "另一只没跟着起来");
    // 左右快晃
    for k in 0..24 {
        let s = if k / 4 % 2 == 0 { 0.10 } else { -0.10 };
        v.go(&Input { look: vec2(s, 0.0), ..Default::default() }, DT);
    }
    assert!(!v.one(a, b), "没晃开");
    assert!(v.g.reached().is_some_and(|p| v.one(p, b)), "手上那只掉了");
    v.wait(1.5);
    assert!(v.mid(a).y - v.at.y < 0.7 && v.mid(b).y - v.at.y > 1.5);
    // 掉下去的那只可能磕掉一根角木
    assert!((v.whole(a) - kg.0).abs() < 7.0 && (v.whole(b) - kg.1).abs() < 1.5, "{} {} 本来 {kg:?}", v.whole(a), v.whole(b));
}
/// 不经手直接粘
fn joined(v: &mut Yard, a: &str, b: &str, far: f32) -> (usize, usize) {
    let i = v.put(a, 0.0, -5.0, 0.05);
    let j = v.put(b, far, -5.0, 0.05);
    let m = v.g.sim.mate(i, 0.6).expect("隔得太远");
    v.g.sim.glue(&m).unwrap();
    v.wait(0.4);
    assert!(v.one(i, j));
    (i, j)
}
/// 粘好的从两米高掉下来不散；砸几锤就开
#[test]
fn holds_a_fall_but_not_a_hammer() {
    let mut v = yard();
    let (i, j) = joined(&mut v, "crate", "crate", 1.0);
    let h = v.g.sim.parts[i].body;
    let b = &mut v.g.sim.phys.bodies[h];
    b.set_translation(b.translation() + Vec3::Y * 2.0, true);
    v.wait(2.0);
    assert!(v.one(i, j), "摔散了");
    let g = (0..v.g.sim.parts.len()).find(|k| v.g.sim.parts[*k].alive && v.g.sim.describe(*k)[0].contains("粘胶")).unwrap();
    let mut n = 0;
    while v.g.sim.parts[g].alive && v.one(i, j) && n < 12 {
        v.g.sim.tool_hit(g, v.g.sim.pos(g), Vec3::NEG_Y);
        v.wait(0.3);
        n += 1;
    }
    eprintln!("砸了 {n} 锤");
    assert!((1..=8).contains(&n), "砸了 {n} 锤");
}
/// 火一烤胶就化，两件散开；存了再读还粘着
#[test]
fn fire_melts_it_and_saves_keep_it() {
    let mut v = yard();
    let (i, j) = joined(&mut v, "lime_block", "lime_block", 0.9);
    let mut bin = engine::world::store::Bin::writer();
    engine::world::store::world(&mut bin, &mut v.g.sim, true);
    let mut read = engine::world::store::Bin::reader(bin.finish());
    let mut old = engine::world::sim::Sim::vacant(v.g.sim.pg.clone(), "lab");
    engine::world::store::world(&mut read, &mut old, true);
    old.arrive(v.at);
    let same = (0..old.parts.len()).filter(|k| old.parts[*k].alive && old.siblings(*k).len() == v.g.sim.siblings(i).len()).any(|k| (old.body_mass(k) - v.whole(i)).abs() < 0.5);
    assert!(same, "读回来散了：{:?}", (0..old.parts.len()).filter(|k| old.parts[*k].alive && old.siblings(*k).len() == 3).map(|k| old.body_mass(k)).collect::<Vec<_>>());
    let g = (0..v.g.sim.parts.len()).find(|k| v.g.sim.parts[*k].alive && v.g.sim.describe(*k)[0].contains("粘胶")).unwrap();
    let mut t = 0.0;
    while v.one(i, j) && t < 60.0 {
        let p = v.g.sim.pos(g);
        v.g.sim.tool_fire(p, DT);
        v.wait(DT);
        t += DT;
    }
    eprintln!("烤了 {t:.1} 秒");
    assert!(!v.one(i, j), "烤了一分钟还粘着，胶 {} ℃", v.g.sim.parts[g].t);
}
/// 三块木板接成一条桥，架在沟上走过去
#[test]
fn a_bridge_of_planks_holds_a_man() {
    let mut v = yard();
    let mut own = vec![];
    for k in 0..3 {
        own.push(v.put("plank", 0.0, -4.0 - k as f32 * 1.0, 0.05));
    }
    // 一块接一块：对准前一块的头
    for k in 1..3 {
        let (a, b) = (own[k - 1], own[k]);
        let s = &mut v.g.sim;
        let end = s.pose(a).transform_point(Vec3::ZERO) + vec3(3.05, 0.0, 0.0);
        let h = s.parts[b].body;
        let by = end - s.pos(b);
        let body = &mut s.phys.bodies[h];
        body.set_translation(body.translation() + by, true);
        v.wait(DT);
        let m = v.g.sim.mate(b, 0.3).expect("没挨上");
        v.g.sim.glue(&m).unwrap();
    }
    v.wait(0.5);
    assert!(v.one(own[0], own[2]));
    let (a, b) = (v.g.sim.pos(own[0]), v.g.sim.pos(own[2]));
    assert!((a.distance(b) - 6.0).abs() < 0.25, "接出来 {}", a.distance(b));
    // 两头垫高
    let y = v.at.y;
    let h = v.g.sim.parts[own[0]].body;
    for x in [a.x - 1.2, b.x + 1.2] {
        v.g.sim.spawn_asset("lime_block", vec3(x, y, a.z), 0.0).unwrap();
    }
    v.wait(0.3);
    let body = &mut v.g.sim.phys.bodies[h];
    body.set_translation(body.translation() + Vec3::Y * 1.3, true);
    v.wait(1.0);
    let top = v.g.sim.pos(own[1]).y;
    assert!(top - y > 0.3, "桥没架起来 {}", top - y);
    v.g.me.pos = v.g.sim.pos(own[1]) + Vec3::Y * 1.0;
    v.wait(1.5);
    assert!(v.g.me.pos.y - y > 1.1 && v.one(own[0], own[2]), "踩塌了 {}", v.g.me.pos.y - y);
}
/// 墙挡得住；固定的抓不动；站在上面不能把自己托起来
#[test]
fn it_is_not_magic() {
    let mut v = yard();
    let c = v.put("crate", 0.0, -5.0, 0.05);
    let kg = v.whole(c);
    // 拿它去撞墙：停在墙这边，箱子没碎
    let src = "asset wall_t \"墙\" () { stone() anchor() translate([-3, -0.25, 0]) cube([6, 0.5, 4]); }";
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), src.into()));
    v.g.sim.pg = std::sync::Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])));
    let w = v.put("wall_t", 0.0, -8.0, 0.0);
    v.grab(c);
    v.g.me.pitch = 0.1;
    v.wait(0.8);
    for _ in 0..12 {
        v.tap(|k| k.wheel = 1.0);
    }
    v.wait(1.5);
    let z = v.mid(c).z - v.at.z;
    assert!((-7.6..-6.5).contains(&z), "箱子在 {z}");
    assert!((v.whole(c) - kg).abs() < 0.5, "撞碎了");
    assert!(v.g.joinable().is_none(), "墙是固定的，不该亮");
    v.tap(|k| k.lmb_down = true);
    // 对着墙抓不动
    v.wait(1.0);
    v.g.me.yaw = 0.0;
    v.face(v.at + vec3(2.0, 2.0, -7.7));
    v.tap(|k| k.lmb_down = true);
    assert!(v.g.reached().is_none() && v.g.sim.is_fixed(w) && v.g.said("固定"));
    v.tap(|k| k.reach = true);
    // 站在箱子上抓脚下的箱子
    v.g.me.pos = v.mid(c) + Vec3::Y * 1.4;
    v.wait(0.6);
    v.g.me.pitch = -1.5;
    v.tap(|k| k.reach = true);
    v.g.me.pitch = 1.2;
    let mut top = 0f32;
    for _ in 0..180 {
        v.wait(DT);
        top = top.max(v.g.me.pos.y - v.at.y);
    }
    assert!(top < 2.3, "把自己托起来了 {top}");
}
