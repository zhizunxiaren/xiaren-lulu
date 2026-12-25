//! 压力场景：大规模破坏时每一步要算多久，塌得像不像样。
//! 看数字：cargo test --release --test stress -- --nocapture --test-threads 1
use engine::{base::math::*, world::sim::*};
use std::sync::Arc;

fn world(land: &str, at: Vec3) -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), land);
    s.arrive(at);
    s.sky.hold = true;
    s
}
fn put(s: &mut Sim, n: &str, x: f32, up: f32, z: f32, yaw: f32) -> Vec<usize> {
    let p = vec3(x, s.ground(x, z) + up, z);
    let e = s.spawn_asset(n, p, yaw).unwrap();
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].ent == e).collect()
}
/// 正在动的刚体数、最快的速度、陷进地里最深多少
fn motion(s: &Sim) -> (usize, f32, f32) {
    let v = s.phys.bodies.iter().filter(|(_, b)| b.is_dynamic());
    v.fold((0, 0.0f32, 0.0f32), |a, (_, b)| {
        let p = b.center_of_mass();
        let sunk = s.ground(p.x, p.z) - p.y;
        (a.0 + !b.is_sleeping() as usize, a.1.max(b.linvel().length()), a.2.max(sunk))
    })
}
#[derive(Default)]
struct Log {
    ms: Vec<f32>,
    busy: Vec<usize>,
    fast: f32,
    sunk: f32,
}
impl Log {
    fn run(&mut self, s: &mut Sim, secs: f32) {
        for _ in 0..(secs * 60.0) as usize {
            let t = std::time::Instant::now();
            s.step();
            self.ms.push(t.elapsed().as_secs_f32() * 1000.0);
            let m = motion(s);
            self.busy.push(m.0);
            self.fast = self.fast.max(m.1);
            self.sunk = self.sunk.max(m.2);
        }
    }
    /// 99% 的步不超过多少毫秒
    fn report(&self, name: &str) -> f32 {
        let mut v = self.ms.clone();
        v.sort_by(f32::total_cmp);
        let n = v.len();
        let slow = self.ms.iter().position(|x| *x == v[n - 1]).unwrap();
        eprintln!(
            "{name}：{n} 步，中位 {:.2}，99% {:.2}，最长 {:.2} 毫秒（第 {slow} 步）；同时在动最多 {} 个，结束时 {}；最快 {:.0} 米/秒，最深陷 {:.2} 米",
            v[n / 2], v[n * 99 / 100], v[n - 1], self.busy.iter().max().unwrap(), self.busy[n - 1], self.fast, self.sunk
        );
        v[n * 99 / 100]
    }
    /// 合格线。时间放得很宽，慢机器也过得去，只拦成倍变慢；好坏看打印出来的数字
    fn pass(&self, name: &str, awake: usize) {
        let slow = self.report(name);
        assert!(slow < 14.0, "{name}：99% 的步要 {slow:.1} 毫秒");
        assert!(self.sunk < 0.3, "{name}：有东西陷进地里 {:.2} 米", self.sunk);
        assert!(self.fast < 60.0, "{name}：有东西飞到 {:.0} 米/秒", self.fast);
        let end = *self.busy.last().unwrap();
        assert!(end <= awake, "{name}：到最后还有 {end} 个没静下来");
    }
}
const YARD: Vec3 = vec3(560.0, 0.0, -142.0);

/// 一堆石头、铁球、石灰石和冰从高处落下，边落边碎
fn heap(n: usize) -> Sim {
    let mut s = world("", Vec3::ZERO);
    s.field.grass.fill(0.0);
    for k in 0..n {
        let (x, y, z) = ((k % 6) as f32 * 1.62 - 3.6, 1.6 + (k / 36) as f32 * 1.76, (k / 6 % 6) as f32 * 1.62 - 3.6);
        put(&mut s, ["boulder", "iron_ball", "lime_block", "ice_block"][k % 4], x, y, z, 0.0);
    }
    s
}
#[test]
fn two_hundred_bodies() {
    let mut s = heap(200);
    // 冷天：里面的冰不化，这一堆才有停下来的时候
    s.field.air.fill(-5.0);
    s.field.t.fill(-5.0);
    s.parts.iter_mut().for_each(|p| p.t = -5.0);
    let mut l = Log::default();
    l.run(&mut s, 24.0);
    l.pass("200 个物体", 40);
}
#[test]
fn house_blown_up() {
    let mut s = world("island", YARD);
    let v = put(&mut s, "house", YARD.x, 0.0, YARD.z, 0.3);
    s.run(1.0);
    let c = vec3(YARD.x, s.ground(YARD.x, YARD.z) + 0.8, YARD.z);
    s.explode(c, 90000.0);
    let mut l = Log::default();
    l.run(&mut s, 12.0);
    l.pass(&format!("炸房子（{} 件）", v.len()), 10);
}
/// 站在广场上，四周的房子和脚边一起炸：几百件碎块同时飞、同时落
#[test]
fn village_blown_up() {
    let mut s = world("island", vec3(0.0, 0.0, 0.0));
    s.run(1.0);
    for (x, z) in [(-13.0, 7.0), (13.0, 8.0), (-12.0, -12.0), (10.0, -13.0), (3.0, -3.0)] {
        let c = vec3(x, s.ground(x, z) + 0.8, z);
        s.explode(c, 90000.0);
    }
    let mut l = Log::default();
    l.run(&mut s, 12.0);
    // 草和木头还在烧，不断有东西烧断掉下来，不要求全静下来
    l.pass("炸广场", 80);
}
#[test]
fn forest_on_fire() {
    let at = vec3(-120.0, 0.0, -470.0);
    let mut s = world("island", at);
    // 走一步，火才碰得到刚摆好的树
    s.step();
    for k in 0..60 {
        let a = k as f32 * 2.4;
        let p = at + vec3(a.cos(), 0.0, a.sin()) * (2.0 + k as f32 * 0.5);
        for dy in [0.1, 1.0, 2.5, 4.0] {
            let q = vec3(p.x, s.ground(p.x, p.z) + dy, p.z);
            (0..8).for_each(|_| s.tool_fire(q, 0.1));
        }
    }
    let mut l = Log::default();
    l.run(&mut s, 60.0);
    l.pass("着火的树林", 10);
}
/// 广场四周的房子、树和草全点着。人多半站在这里看，几百件东西一起烧，每一步都要算得完
fn village_fire() -> Sim {
    let at = vec3(4.0, 0.0, 5.0);
    let mut s = world("island", at);
    s.run(1.0);
    for r in 1..=9 {
        for k in 0..r * 6 {
            let p = at + Quat::from_rotation_y(k as f32 / (r * 6) as f32 * std::f32::consts::TAU) * vec3(r as f32 * 2.5, 0.0, 0.0);
            for dy in [0.1, 1.0, 2.5] {
                let q = vec3(p.x, s.ground(p.x, p.z) + dy, p.z);
                (0..8).for_each(|_| s.tool_fire(q, 0.1));
            }
        }
    }
    s
}
#[test]
fn village_on_fire() {
    let mut s = village_fire();
    let mut l = Log::default();
    let (mut most, mut chem) = (0, vec![]);
    engine::base::meter::take();
    for k in 1..=9 {
        for _ in 0..600 {
            l.run(&mut s, 1.0 / 60.0);
            let spans = engine::base::meter::take();
            chem.push(spans.iter().filter(|x| x.0 == "·化学").map(|x| x.1).sum::<f32>());
        }
        let n = s.parts.iter().filter(|p| p.alive && p.burning).count();
        most = most.max(n);
        eprintln!("{} 秒：{n} 件在烧", k * 10);
    }
    chem.sort_by(f32::total_cmp);
    let n = chem.len();
    eprintln!("化学：中位 {:.2}，99% {:.2}，最长 {:.2} 毫秒", chem[n / 2], chem[n * 99 / 100], chem[n - 1]);
    l.pass("全村着火", 60);
    assert!(most > 150, "只烧起来 {most} 件，算不上大火");
    // 一轮化学摊在四步里，不能又挤回同一步：最忙的那些步不到平均的四倍
    let mean = chem.iter().sum::<f32>() / n as f32;
    assert!(chem[n * 99 / 100] < mean * 4.0, "化学又挤到一起了：平均 {mean:.2}，99% {:.2}", chem[n * 99 / 100]);
}
/// 大火中间三十个人和动物每步都问身上的感觉，加起来也要便宜
#[test]
fn crowd_asks_in_a_fire() {
    let mut s = village_fire();
    s.run(30.0);
    let mut ms = vec![];
    let mut hot = 0;
    for _ in 0..240 {
        s.step();
        let t = std::time::Instant::now();
        for k in 0..30 {
            let p = vec2(4.0, 5.0) + Vec2::from_angle(k as f32 * 2.4) * k as f32 * 0.6;
            let q = s.touch(vec3(p.x, s.ground(p.x, p.y), p.y), 1.7);
            hot += (q.heat > 1.0) as usize;
        }
        ms.push(t.elapsed().as_secs_f32() * 1000.0);
    }
    ms.sort_by(f32::total_cmp);
    eprintln!("30 个人问一遍：中位 {:.3}，最长 {:.3} 毫秒；觉得热的 {hot} 次", ms[120], ms[239]);
    assert!(hot > 0 && ms[120] < 1.0);
}
/// 火也一样：同样的开头，两次烧得分毫不差
#[test]
fn same_fire_twice() {
    let go = || {
        let mut s = village_fire();
        s.run(12.0);
        s.parts.iter().map(|p| (p.alive, p.burning, p.mass, p.t)).collect::<Vec<_>>()
    };
    assert!(go() == go());
}
/// 附近最陡的坡顶
fn slope(s: &Sim) -> (Vec2, Vec2) {
    let mut best = (0.0, Vec2::ZERO, Vec2::X);
    for x in -12..12 {
        for z in -12..12 {
            let p = vec2(-120.0 + x as f32 * 6.0, -470.0 + z as f32 * 6.0);
            for k in 0..8 {
                let d = Vec2::from_angle(k as f32 * 0.785);
                let h = |r: f32| s.ground(p.x + d.x * r, p.y + d.y * r);
                let fall = h(0.0) - h(25.0);
                if fall > best.0 && h(25.0) > 1.0 && fall < 16.0 {
                    best = (fall, p, d);
                }
            }
        }
    }
    (best.1, best.2)
}
#[test]
fn crates_roll_downhill() {
    let mut s = world("island", vec3(-120.0, 0.0, -470.0));
    let (p, d) = slope(&s);
    for k in 0..48 {
        let q = p + d.perp() * ((k % 8) as f32 * 1.1 - 3.8) + d * (k / 8 % 2) as f32 * 1.2;
        let v = put(&mut s, "crate", q.x, 0.5 + (k / 16) as f32 * 1.0, q.y, 0.2 * k as f32);
        let h = s.parts[v[0]].body;
        s.phys.bodies[h].set_linvel(vec3(d.x, 0.0, d.y) * 5.0, true);
    }
    let mut l = Log::default();
    l.run(&mut s, 12.0);
    l.pass("48 个木箱滚下坡", 10);
}
/// 柱子一根根断掉：先整个歪过去，再散架，落在原地附近，很快安静
#[test]
fn hut_leans_then_falls_apart() {
    let mut s = world("", Vec3::ZERO);
    let v = put(&mut s, "hut", 0.0, 0.0, 0.0, 0.0);
    s.run(1.0);
    let mut posts: Vec<_> = v.iter().copied().filter(|i| s.parts[*i].anchor).collect();
    posts.sort_by(|a, b| s.pos(*a).x.total_cmp(&s.pos(*b).x));
    assert_eq!(posts.len(), 4);
    let top = |s: &Sim| v.iter().filter(|i| s.parts[**i].alive).map(|i| s.part_aabb(*i).1.y).fold(0.0, f32::max);
    let high = top(&s);
    for i in posts {
        s.remove(i);
        s.run(0.1);
    }
    let mut l = Log::default();
    let count = |s: &Sim| {
        let mut b: Vec<_> = v.iter().filter(|i| s.parts[**i].alive).map(|i| s.parts[*i].body).collect();
        b.sort_by_key(|h| h.into_raw_parts());
        b.dedup();
        b.len()
    };
    for k in 0..8 {
        eprintln!("{:.2} 秒：最高 {:.2} 米，{} 截", k as f32 * 0.25, top(&s), count(&s));
        l.run(&mut s, 0.25);
    }
    l.run(&mut s, 6.0);
    eprintln!("最后：最高 {:.2} / {high:.2}，{} 截", top(&s), count(&s));
    l.pass("断了柱子的木屋", 0);
}
/// 同样的开头，两次算出来分毫不差
#[test]
fn same_wreck_twice() {
    let go = || {
        let mut s = heap(60);
        s.run(1.0);
        s.explode(vec3(0.0, 0.5, 0.0), 40000.0);
        s.run(4.0);
        s.parts.iter().enumerate().filter(|(_, p)| p.alive).map(|(i, _)| (i, s.pose(i))).collect::<Vec<_>>()
    };
    let (a, b) = (go(), go());
    assert!(a.len() > 60);
    assert_eq!(a, b);
}
const CAMP: &str = r#"
asset t_tent "帐篷" () {
  wood() anchor() for (x = [-1.2, 1.2]) for (y = [-1, 1]) translate([x - 0.05, y - 0.05, 0]) cube([0.1, 0.1, 1.8]);
  wood() for (y = [-1, 1]) translate([-1.15, y - 0.05, 1.7]) cube([2.3, 0.1, 0.1]);
  cloth() translate([-1.2, -1, 1.8]) drape(u = [2.4, 0, 0], v = [0, 2, 0], step = 0.2);
}
asset t_span "吊桥" () {
  wood() anchor() for (x = [-4, 4]) for (y = [-0.6, 0.6]) translate([x - 0.1, y - 0.1, 0]) cube([0.2, 0.2, 2.4]);
  rope() for (y = [-0.6, 0.6]) cord(from = [-4, y, 2.3], to = [4, y, 2.3], r = 0.02, len = 8.15, hold = 1);
  wood() for (i = [0:14]) translate([-3.6 + i * 0.5, -0.65, 2.0]) cube([0.4, 1.3, 0.06]);
}
asset t_lamp "吊灯" () {
  wood() anchor() translate([-0.08, -0.08, 0]) cube([0.16, 0.16, 2.6]);
  wood() translate([0, -0.05, 2.5]) cube([0.9, 0.1, 0.1]);
  rope() cord(from = [0.8, 0, 2.5], to = [0.8, 0, 1.8]);
  iron() translate([0.65, -0.15, 1.5]) cube([0.3, 0.3, 0.3]);
}
asset t_banner "旗" () {
  wood() anchor() translate([-0.05, -0.05, 0]) cube([0.1, 0.1, 3]);
  cloth() translate([0, 0, 2]) drape(u = [0, 0, 0.9], v = [1.4, 0, 0], r = 0.001);
}
"#;
/// 一片营地：十顶帐篷、十面旗、十盏吊灯、四座吊桥，风里一直在动，最后全点着
#[test]
fn camp_in_the_wind() {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), CAMP.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::empty(Arc::new(pg));
    s.focus = vec3(0.0, 1.0, 0.0);
    s.sky.hold = true;
    s.field.wind = vec2(5.0, 2.0);
    for i in 0..10 {
        let x = i as f32 * 4.0 - 18.0;
        put(&mut s, "t_tent", x, 0.0, -8.0, 0.0);
        put(&mut s, "t_banner", x, 0.0, -4.0, 0.0);
        put(&mut s, "t_lamp", x, 0.0, 0.0, 0.0);
    }
    for i in 0..4 {
        put(&mut s, "t_span", i as f32 * 10.0 - 15.0, 0.0, 6.0, 0.0);
    }
    let mut a = Log::default();
    a.run(&mut s, 6.0);
    let calm = a.report("营地吹风");
    for i in 0..10 {
        let at = vec3(i as f32 * 4.0 - 18.0, s.ground(i as f32 * 4.0 - 18.0, -8.0) + 1.8, -8.0);
        s.tool_fire(at, 1.0);
    }
    let mut b = Log::default();
    b.run(&mut s, 20.0);
    let fire = b.report("营地着火");
    let left = s.sheets().len();
    eprintln!("剩下 {left} 块布、{} 根绳子", s.strands().len());
    assert!(left <= 10, "帐篷布没烧光");
    assert!(calm < 8.0 && fire < 8.0, "太慢：{calm:.1}、{fire:.1} 毫秒");
}
/// 湖岸炸开一个口，走开五分钟再回来：欠下的水慢慢补着流，不能每一步都卡
#[test]
fn lake_drains_while_away() {
    let mut s = world("island", vec3(130.0, 0.0, -405.0));
    s.run(1.0);
    for k in 0..6 {
        s.reshape(vec3(146.0 + k as f32 * 2.0, 0.0, -409.0), 3.0, -2.5);
    }
    s.run(5.0);
    s.arrive(vec3(0.0, 0.0, 0.0));
    s.run(1.0);
    s.journey(vec3(130.0, 0.0, -405.0), 300.0);
    s.run(1.0);
    let mut log = Log::default();
    log.run(&mut s, 15.0);
    let slow = log.report("湖水补流");
    assert!(slow < 14.0, "补流水时 99% 的步要 {slow:.1} 毫秒");
}
/// 湖决了口，四周的草又烧成一大片：几万格水和火摊在四步里算，不能都挤在同一步
#[test]
fn flood_and_grass_fire() {
    let mut s = world("island", vec3(130.0, 0.0, -405.0));
    s.run(1.0);
    for k in 0..12 {
        for z in [-6.0, 0.0, 6.0] {
            s.reshape(vec3(140.0 + k as f32 * 2.0, 0.0, -409.0 + z), 4.0, -3.5);
        }
    }
    s.run(10.0);
    for i in s.field.around(vec2(120.0, -400.0), 60.0).into_iter().step_by(7) {
        s.field.ignite(i);
    }
    let water = |s: &Sim| s.field.around(vec2(130.0, -405.0), 90.0).iter().map(|i| s.field.depth(*i)).sum::<f32>();
    let full = water(&s);
    let mut turns = vec![vec![]; 4];
    let (mut wide, mut l) = (0, Log::default());
    engine::base::meter::take();
    for _ in 0..600 {
        l.run(&mut s, 1.0 / 60.0);
        wide = wide.max(s.field.fire.iter().filter(|f| **f > 0.0).count());
        let spans = engine::base::meter::take();
        turns[s.ticks as usize % 4].push(spans.iter().filter(|x| x.0 == "·化学").map(|x| x.1).sum::<f32>());
    }
    let mid: Vec<f32> = turns.iter_mut().map(|v| (v.sort_by(f32::total_cmp), v[v.len() / 2]).1).collect();
    eprintln!("最多 {wide} 格草火；化学四步的中位 {mid:.2?} 毫秒");
    l.pass("决口加草火", 60);
    let left = water(&s);
    assert!((left / full - 1.0).abs() < 0.01, "分开算以后水多了或少了：{full:.0} 变成 {left:.0}");
    assert!(wide > 6000, "只烧起来 {wide} 格，算不上大火");
    let (sum, most) = (mid.iter().sum::<f32>(), mid.iter().copied().fold(0.0, f32::max));
    assert!(most < sum * 0.5, "又挤到同一步里了：{mid:.2?}");
}
