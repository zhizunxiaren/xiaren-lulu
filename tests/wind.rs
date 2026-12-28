//! 风：薄的、大的托得起来，石头吹不动；角度太大就失速；湿了破了力就小；力气不会凭空多出来。
use std::sync::Arc;

use engine::base::math::*;
use engine::world::sim::*;
use engine::world::soft::Knot;

const KIT: &str = r#"
asset t_kite "架子上绷着布" (w = 4.6, l = 2.2) {
  wood() { for (y = [-w/2, 0, w/2]) translate([-l/2, y - 0.01, 0]) cube([l, 0.02, 0.02]); for (x = [-l/2, l/2 - 0.02]) translate([x, -w/2, 0.02]) cube([0.02, w, 0.02]); }
  cloth() translate([-l/2, -w/2, 0.02]) drape(u = [l, 0, 0], v = [0, w, 0], step = 0.2, r = 0.0004);
}
asset t_tailed "带尾翼的风筝" (w = 3, l = 1.6) {
  wood() { translate([-l/2, -0.015, 0]) cube([l + 2.4, 0.03, 0.03]); for (x = [-l/2, l/2 - 0.02]) translate([x, -w/2, 0.03]) cube([0.02, w, 0.02]); translate([l/2 + 2.35, -0.015, -0.9]) cube([0.03, 0.03, 0.9]); }
  cloth() translate([-l/2, -w/2, 0.03]) drape(u = [l, 0, 0], v = [0, w, 0], step = 0.2, r = 0.0004);
  wood() translate([l/2 + 1.5, -0.005, -0.9]) cube([0.9, 0.01, 0.9]);
}
asset t_vee "两翼上翘的大风筝" (w = 5.6, l = 2.6, up = 0.7) {
  wood() { translate([-l/2, -0.02, 0]) cube([l + 3.4, 0.04, 0.04]); for (x = [-l/2, l/2 - 0.03]) for (a = [-1, 1]) translate([x, 0, 0.04]) rotate([a * 14, 0, 0]) translate([0, a * w/4 - w/4, 0]) cube([0.03, w/2, 0.03]); translate([l/2 + 3.35, -0.02, -1.4]) cube([0.04, 0.04, 1.4]); }
  cloth() for (a = [-1, 1]) translate([-l/2, 0, 0.06]) drape(u = [l, 0, 0], v = [0, a * w/2 * 0.97, w/2 * 0.242], step = 0.2, r = 0.0004);
  wood() translate([l/2 + 2.0, -0.005, -1.4]) cube([1.4, 0.01, 1.4]);
}
asset t_sheet "薄板" (w = 1, l = 1, h = 0.01) { wood() translate([-l/2, -w/2, 0]) cube([l, w, h]); }
asset t_stone "石头" () { stone() sphere(0.15); }
asset t_wall "一堵墙" () { stone() anchor() translate([-0.2, -4, 0]) cube([0.4, 8, 4]); }
"#;
fn world() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), KIT.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Arc::new(pg));
    s.focus = vec3(0.0, 1.0, 0.0);
    s
}
fn put(s: &mut Sim, name: &str, p: Vec3) -> usize {
    let e = s.spawn_asset(name, p, 0.0).unwrap();
    s.parts.iter().position(|p| p.alive && p.ent == e).unwrap()
}
/// 风往东吹 v，迎着风抬头 deg 度
fn nose_up(deg: f32) -> Quat {
    Quat::from_rotation_z(-deg.to_radians())
}
fn gale(s: &mut Sim, x: f32) {
    s.sky.gale = Some(vec2(x, 0.0));
    s.field.wind = vec2(x, 0.0);
}

/// 十平方米、每秒十二米、迎角合适，托得起九十公斤上下；风速加倍力是四倍；抬头太多就失速
#[test]
fn ten_square_metres_lift_a_man() {
    let mut s = world();
    let k = put(&mut s, "t_kite", vec3(0.0, 6.0, 0.0));
    let q = |s: &Sim, v: f32, deg: f32| s.aero_as(k, nose_up(deg), vec3(-v, 0.0, 0.0));
    let kgf = |n: f32| n / 9.81;
    for d in [0.0, 2.0, 5.0, 8.0, 10.0, 12.0, 15.0, 18.0, 20.0, 25.0, 30.0, 45.0, 60.0, 90.0] {
        let b = q(&s, 12.0, d);
        eprintln!("抬头 {d:>2} 度：升 {:>5.1} 阻 {:>5.1} 公斤力，迎角 {:.0}，{:.1} 平方米，失速 {}，力矩 {:.0?}", kgf(b.lift), kgf(b.drag), b.attack.to_degrees(), b.area, b.stall, b.torque.to_array());
    }
    let best = q(&s, 12.0, 17.0);
    assert!((9.5..11.0).contains(&best.area));
    assert!((75.0..110.0).contains(&kgf(best.lift)), "升力 {:.0} 公斤力", kgf(best.lift));
    assert!(!q(&s, 12.0, 12.0).stall && q(&s, 12.0, 30.0).stall);
    assert!(q(&s, 12.0, 32.0).lift < best.lift * 0.8, "过了头要失速");
    assert!((q(&s, 12.0, 10.0).lift / q(&s, 6.0, 10.0).lift - 4.0).abs() < 0.05);
    // 正对着风只有阻力；贴着风几乎没有力
    let flat = q(&s, 12.0, 90.0);
    assert!(flat.lift < flat.drag * 0.05 && (90.0..125.0).contains(&kgf(flat.drag)));
    assert!(q(&s, 12.0, 0.0).force.length() < best.lift * 0.1);
    // 力的方向：抬头往上托，低头往下压
    assert!(q(&s, 12.0, 10.0).force.y > 0.0 && q(&s, 12.0, -10.0).force.y < 0.0);
}

/// 没风的时候平板比石头落得慢，摆着的什么都不会自己动；大风里箱子、石头吹不动，薄板吹得走
#[test]
fn light_and_wide_feels_the_air() {
    let mut s = world();
    let (sheet, stone) = (put(&mut s, "t_sheet", vec3(0.0, 12.0, 0.0)), put(&mut s, "t_stone", vec3(4.0, 12.0, 0.0)));
    s.run(1.3);
    let fell = |s: &Sim, i: usize| 12.0 - s.pos(i).y;
    eprintln!("1.3 秒：薄板落了 {:.2} 米，石头 {:.2} 米", fell(&s, sheet), fell(&s, stone));
    assert!(fell(&s, stone) > 7.6 && fell(&s, sheet) < fell(&s, stone) - 1.0);
    let mut s = world();
    let all: Vec<usize> = [("t_sheet", 0.0), ("t_kite", 5.0), ("crate", 10.0), ("t_stone", 13.0)].iter().map(|(n, z)| put(&mut s, n, vec3(-6.0, 0.05, *z))).collect();
    s.run(3.0);
    let was: Vec<Vec3> = all.iter().map(|i| s.pos(*i)).collect();
    s.run(5.0);
    let moved = |s: &Sim| all.iter().zip(&was).map(|(i, p)| s.pos(*i).distance(*p)).collect::<Vec<_>>();
    assert!(moved(&s).iter().all(|d| *d < 0.05), "没风自己动了 {:?}", moved(&s));
    // 暴风雨也才五米每秒：什么都不挪窝
    gale(&mut s, 5.0);
    s.run(8.0);
    eprintln!("五米每秒 {:.2?}", moved(&s));
    assert!(moved(&s)[2] < 0.02 && moved(&s)[3] < 0.02);
    // 掀起来的就跟着大风走，沉的原地不动
    gale(&mut s, 15.0);
    for i in &all {
        let b = s.parts[*i].body;
        let p = *s.phys.bodies[b].position();
        s.phys.bodies[b].set_position(rapier3d::prelude::Pose::from_parts(p.translation + Vec3::Y * 1.5, nose_up(20.0) * p.rotation), true);
    }
    s.run(3.0);
    let along: Vec<f32> = all.iter().zip(&was).map(|(i, p)| s.pos(*i).x - p.x).collect();
    eprintln!("十五米每秒，掀起来再放手，顺风走了 {along:.1?}");
    assert!(along[0] > 2.0 && along[1] > 4.0 && along[2].abs() < 1.0 && along[3].abs() < 1.5);
}
/// 撕破的格子不兜风；淋湿了更重，净剩的升力就小
#[test]
fn holes_and_water_cost_lift() {
    let mut s = world();
    let k = put(&mut s, "t_kite", vec3(0.0, 6.0, 0.0));
    let up = |s: &Sim| s.aero_as(k, nose_up(12.0), vec3(-12.0, 0.0, 0.0));
    let whole = up(&s);
    let id = s.sheets()[0].id;
    for (x, z) in [(-0.6, -1.5), (-0.6, -0.5), (-0.2, 0.7), (0.3, 1.4), (0.5, 0.0), (0.1, -1.0)] {
        let at = s.pos(k) + vec3(x, 0.0, z);
        let near = s.sheets()[0].pts.iter().copied().min_by(|a, b| a.distance(at).total_cmp(&b.distance(at))).unwrap();
        s.cut(id, near);
    }
    let torn = up(&s);
    eprintln!("升力 {:.0} 牛，破了几处 {:.0} 牛；面积 {:.1}、{:.1}", whole.lift, torn.lift, whole.area, torn.area);
    assert!(torn.lift < whole.lift * 0.95 && (torn.lift / whole.lift - torn.area / whole.area).abs() < 0.08);
    // 顶着风站着放手的那一下，往上能有多快：淋透了就慢
    let after = |s: &Sim| s.ride(k, nose_up(15.0), vec3(-14.0, 0.0, 0.0), 80.0, 0.1).0.y;
    let dry = after(&s);
    for _ in 0..900 {
        s.field.rain = 1.0;
        s.step();
    }
    assert!(s.sheets()[0].wet.iter().sum::<f32>() > 0.5 * s.sheets()[0].wet.len() as f32);
    let wet = after(&s);
    eprintln!("十分之一秒后往上 {dry:.3}，淋湿 {wet:.3}");
    assert!(wet < dry - 0.01);
}
/// 在平稳的风里滑翔：相对空气的总能量只会少，不会多；平地上飞不高，迎着上升气流才升得上去
#[test]
fn no_energy_from_nothing() {
    let mut s = world();
    let k = put(&mut s, "t_kite", vec3(0.0, 40.0, 0.0));
    let kg = 80.0;
    let all = kg + s.body_mass(k);
    for wind in [0.0, 12.0] {
        gale(&mut s, wind);
        let (mut v, mut y) = (vec3(-4.0, 0.0, 0.0), 0.0);
        let air = s.wind_at(s.pos(k));
        let e = |v: Vec3, y: f32| 0.5 * all * (v - air).length_squared() + all * 9.81 * y;
        let (from, mut last) = (e(v, y), f32::MAX);
        let mut top = 0.0f32;
        for n in 0..1800 {
            // 晃来晃去地拉杆，想占便宜也占不到
            let turn = Quat::from_rotation_y((n as f32 * 0.011).sin() * 2.0) * nose_up(8.0 + 14.0 * (n as f32 * 0.07).sin());
            let was = v;
            v = s.ride(k, turn, v, kg, DT).0;
            y += (was.y + v.y) * 0.5 * DT;
            top = top.max(y);
            let now = e(v, y);
            assert!(now <= last + from.abs().max(100.0) * 1e-4, "第 {n} 步能量从 {last:.1} 涨到 {now:.1}");
            last = now;
        }
        eprintln!("风 {wind}：半分钟后速度 {:.1?}，高度 {y:.0} 米，最高 {top:.1} 米", v.to_array());
        assert!(y < -20.0);
    }
}
/// 拴在地上的风筝顶着风自己飞得住，绳子绷着；风停了就落下来
#[test]
fn a_kite_on_a_string_stays_up() {
    let mut s = world();
    let k = put(&mut s, "t_tailed", vec3(4.0, 5.0, 0.0));
    let b = s.parts[k].body;
    gale(&mut s, 11.0);
    let p = *s.phys.bodies[b].position();
    s.phys.bodies[b].set_position(rapier3d::prelude::Pose::from_parts(p.translation, nose_up(8.0)), true);
    // 前后两根提线、左右各一头，汇到地上一点
    let foot = vec3(-6.0, s.ground(-6.0, 0.0), 0.0);
    let bars: Vec<usize> = s.siblings(k).to_vec();
    let at = |s: &Sim, i: usize, z: f32| s.pose(i).transform_point(vec3(0.0, 0.0, z));
    let mut ids = vec![];
    for i in &bars[1..3] {
        for z in [-1.4, 1.4] {
            let q = at(&s, *i, z);
            ids.extend(s.tie(Knot { part: Some(*i), at: q }, Knot { part: None, at: foot }, q.distance(foot) + 0.01));
        }
    }
    eprintln!("{} 根提线", ids.len());
    let mut low = f32::MAX;
    for n in 0..900 {
        s.step();
        if n % 90 == 0 {
            eprintln!("{:.1} 秒：{:.1?}", n as f32 / 60.0, s.pos(k).to_array());
        }
        if n > 300 {
            low = low.min(s.pos(k).y);
        }
    }
    assert!(low > 2.0, "掉下来了：{low:.1}");
    gale(&mut s, 0.0);
    s.run(8.0);
    assert!(s.pos(k).y < 1.5);
}
/// 爬上迎风坡、翻过墙、在火上：风各处不同
#[test]
fn wind_knows_the_place() {
    let mut s = world();
    gale(&mut s, 10.0);
    put(&mut s, "t_wall", vec3(5.0, 0.0, 0.0));
    s.run(0.2);
    let at = |s: &Sim, x: f32, up: f32, z: f32| s.wind_at(vec3(x, s.ground(x, z) + up, z));
    let (front, behind, over) = (at(&s, 0.0, 1.5, 0.0), at(&s, 6.5, 1.5, 0.0), at(&s, 6.5, 7.0, 0.0));
    eprintln!("墙前 {front:.1?} 墙后 {behind:.1?} 墙顶上方 {over:.1?}");
    assert!(behind.x < front.x * 0.4 && over.x > front.x * 0.9);
    let calm = at(&s, 0.0, 6.0, 9.0).y;
    for i in 0..9 {
        s.spawn_asset("crate", vec3((i % 3) as f32 * 1.3 - 1.3, 0.05, 7.7 + (i / 3) as f32 * 1.3), 0.0).unwrap();
    }
    gale(&mut s, 0.0);
    for i in 0..s.parts.len() {
        s.parts[i].t = 500.0;
        s.ignite_part(i);
    }
    s.run(3.0);
    let hot = at(&s, 0.0, 6.0, 9.0).y;
    eprintln!("火上方 {hot:.1}，原来 {calm:.1}；{:?}", s.blazes().iter().map(|b| b.kw).sum::<f32>());
    assert!(hot > calm + 1.0);
}
/// 岛上真的山：迎风坡上风往上走，背风坡往下
#[test]
fn hills_turn_the_wind_up() {
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let mut s = Sim::vacant(pg, "island");
    s.arrive(vec3(0.0, 0.0, 0.0));
    gale(&mut s, 10.0);
    let (mut up, mut down) = (vec![], vec![]);
    for k in 0..400 {
        let (x, z) = ((k % 20) as f32 * 9.0 - 90.0, (k / 20) as f32 * 9.0 - 90.0);
        let slope = (s.ground(x + 6.0, z) - s.ground(x - 6.0, z)) / 12.0;
        let w = s.wind_at(vec3(x, s.ground(x, z) + 4.0, z));
        assert!(w.is_finite() && w.length() < 20.0);
        if slope > 0.3 { up.push(w.y) } else if slope < -0.3 { down.push(w.y) }
    }
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    eprintln!("迎风坡 {} 处往上 {:.1}，背风坡 {} 处 {:.1}", up.len(), mean(&up), down.len(), mean(&down));
    assert!(up.len() > 5 && mean(&up) > 1.0 && mean(&down) < 0.0);
}

/// 不用部件的一块布，和真摆着的一块算得一样；山坡上常年的大风托得住人
#[test]
fn a_windy_slope_holds_a_man_up() {
    let s0 = world();
    let turn = nose_up(15.0) * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let (_, b) = s0.ride_sheet(vec3(0.0, 9.0, 0.0), vec2(4.6, 2.2), turn, vec3(-12.0, 0.0, 0.0), 90.0, DT);
    eprintln!("升 {:.0} 阻 {:.0} 公斤力，迎角 {:.0}，力矩 {:.0?}", b.lift / 9.81, b.drag / 9.81, b.attack.to_degrees(), b.torque.to_array());
    assert!((65.0..90.0).contains(&(b.lift / 9.81)) && b.force.y > 0.0);
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), r#"land island { brush = [["gale", 56, 40, 35, 12, 180], ["gale", 632, 285, 30, 13.5, 90]]; }"#.into()));
    let mut s = Sim::vacant(Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]))), "island");
    let (x0, n0) = (66.0, 40.0);
    s.arrive(vec3(x0, 0.0, -n0));
    // 面朝东顶着风，前后倾着身子不让自己被吹走，别的都不管
    let (from, mut v) = (vec3(x0, s.ground(x0, -n0) + 4.0, -n0), Vec3::ZERO);
    let mut p = from;
    for n in 0..1800 {
        let lean = ((from.x - p.x) * 0.06 - v.x * 0.08).clamp(-0.35, 0.35);
        let turn = Quat::from_rotation_z(-lean) * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
        v = s.ride_sheet(p, vec2(4.6, 2.2), turn, v, 90.0, DT).0;
        p += v * DT;
        if n % 180 == 0 {
            eprintln!("{} 秒：东 {:.0}，离地 {:.1}，速度 {:.1?}", n / 60, p.x, p.y - s.ground(p.x, p.z), v.to_array());
        }
        assert!(p.y > s.ground(p.x, p.z), "第 {n} 步落地了");
    }
    assert!(p.y - s.ground(p.x, p.z) > 3.0 && vec2(p.x - from.x, p.z - from.z).length() < 6.0);
}
/// 吊在线上的人：站着时脚蹬得住，离了地就跟着绳子走。返回每步的位置和绳子拉他的劲
struct Man {
    p: Vec3,
    v: Vec3,
    kg: f32,
    lines: Vec<(usize, usize)>,
    pull: f32,
}
impl Man {
    fn step(&mut self, s: &mut Sim) {
        for (id, end) in &self.lines {
            s.haul(*id, *end, self.p);
        }
        s.hang(self.p, self.v, self.kg);
        s.step();
        let (v, f) = s.hung().unwrap();
        (self.v, self.pull) = (v, f.length());
        let floor = s.ground(self.p.x, self.p.z) + 1.0;
        if self.p.y + self.v.y * DT <= floor {
            // 脚底的摩擦力看压在地上多重
            let load = -self.v.y.min(0.0) * self.kg;
            let grip = (load * 0.8 / self.kg).max(0.0);
            let slide = vec3(self.v.x, 0.0, self.v.z);
            self.v = slide - slide.clamp_length_max(grip);
            self.p.y = floor;
        }
        self.p += self.v * DT;
    }
}
const DT: f32 = 1.0 / 60.0;
/// 放出一只大风筝，四根提线汇到人手里。wind 是风速，stake 是要不要再拿一根绳子拴在地上
fn aloft(wind: f32, stake: bool, kg: f32, tilt: f32) -> (Sim, usize, Man) {
    let mut s = world();
    let k = put(&mut s, "t_vee", vec3(-13.0, 14.0, 0.0));
    let b = s.parts[k].body;
    gale(&mut s, wind);
    let p = *s.phys.bodies[b].position();
    s.phys.bodies[b].set_position(rapier3d::prelude::Pose::from_parts(p.translation, nose_up(tilt)), true);
    let hand = vec3(-25.0, 1.0 + s.ground(-25.0, 0.0), 0.0);
    let mut lines = vec![];
    for x in [-1.28, 1.28] {
        for y in [-2.2, 2.2f32] {
            // 头一个部件是龙骨，中心在 (1.7, 0, 0.02)
            let q = s.pose(k).transform_point(vec3(x - 1.7, y.abs() * 0.25 + 0.03, -y));
            let on = s.siblings(k).to_vec();
            lines.push((on.iter().find_map(|i| s.tie(Knot { part: Some(*i), at: q }, Knot { part: None, at: hand }, q.distance(hand) + 0.01)).unwrap(), 1));
        }
    }
    if stake {
        let foot = vec3(-37.0, s.ground(-37.0, 0.0), 0.0);
        let id = s.tie(Knot { part: None, at: foot }, Knot { part: None, at: hand }, 16.0).unwrap();
        lines.push((id, 1));
    }
    (s, k, Man { p: hand, v: Vec3::ZERO, kg, lines, pull: 0.0 })
}
/// 风筝拉着线，线拉着人：再拿一根绳子拴在地上，人就吊在半空。不拴地的一路被带着往下风跑；太重的拉不动
#[test]
fn a_kite_lifts_a_man_on_its_line() {
    let go = |stake: bool, kg: f32| {
        let (mut s, k, mut m) = aloft(12.5, stake, kg, 14.0);
        let (from, mut top, mut up, mut most) = (m.p.x, 0.0f32, 0, 0.0f32);
        for n in 0..1200 {
            m.step(&mut s);
            let h = m.p.y - 1.0 - s.ground(m.p.x, m.p.z);
            (top, most, up) = (top.max(h), most.max(m.pull), up + (h > 0.3) as i32);
            if n % 120 == 119 {
                eprintln!("  {:.0} 秒：人 {:.1?}，风筝 {:.1?}，拉 {:.0} 牛", n as f32 / 60.0, m.p.to_array(), s.pos(k).to_array(), m.pull);
            }
        }
        eprintln!("拴地 {stake}，{kg} 公斤：最高离地 {top:.1} 米，{:.0}% 的时间在空中，往下风 {:.1} 米，最大拉力 {most:.0} 牛", up as f32 / 12.0, m.p.x - from);
        (top, up, m.p.x - from)
    };
    let (tied, free, heavy) = (go(true, 75.0), go(false, 75.0), go(true, 400.0));
    assert!(tied.0 > 3.0 && tied.1 > 600 && tied.2.abs() < 8.0);
    assert!(free.2 > 12.0 && heavy.0 < 0.1);
}
/// 收线、放线：手往回收，风筝就近；没有风时人和风筝一起往下掉，谁也托不住谁，能量只会少
#[test]
fn reeling_and_calm() {
    let (mut s, k, mut m) = aloft(9.0, true, 400.0, 6.0);
    let far = |s: &Sim, m: &Man| s.pos(k).distance(m.p);
    for _ in 0..180 {
        m.step(&mut s);
    }
    let was = far(&s, &m);
    let lens: Vec<f32> = m.lines[..4].iter().map(|l| s.taut(l.0)).collect();
    let mut len: Vec<f32> = m.lines[..4].iter().map(|l| s.length(l.0)).collect();
    for _ in 0..300 {
        for (l, x) in m.lines[..4].iter().zip(&mut len) {
            *x -= 1.5 / 60.0;
            assert!(s.pay(l.0, *x));
        }
        m.step(&mut s);
    }
    let near = far(&s, &m);
    eprintln!("收线五秒：风筝从 {was:.1} 米近到 {near:.1} 米；原来绷 {lens:.3?}，现在 {:.3?}，绳长 {len:.1?}", m.lines.iter().map(|l| s.taut(l.0)).collect::<Vec<_>>());
    assert!((was - near - 7.5).abs() < 1.5);
    let (mut s, k, mut m) = aloft(0.0, false, 75.0, 6.0);
    m.p.y += 12.0;
    let b = s.parts[k].body;
    let kite = s.body_mass(k);
    let energy = |s: &Sim, m: &Man| m.kg * (9.81 * m.p.y + 0.5 * m.v.length_squared()) + kite * (9.81 * s.pos(k).y + 0.5 * s.phys.bodies[b].linvel().length_squared());
    let from = energy(&s, &m);
    let mut worst = f32::MIN;
    for _ in 0..90 {
        m.step(&mut s);
        worst = worst.max(energy(&s, &m) - from);
    }
    eprintln!("没有风：{from:.0} 焦，中途最多多出 {worst:.0} 焦，一秒半后人在 {:.1}", m.p.y);
    assert!(worst < from * 0.01 && m.p.y < 3.0);
}
