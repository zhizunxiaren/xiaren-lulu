//! 沿主线走的路两边随便撒点，每个点都要走得回路上。
//! 走路的人只会朝着路走、遇坎就跳、陡处就爬、前面是断崖就偏开、走不动就换个方向试，不会找路。
use engine::base::math::*;
use lulu::game::{Game, Input};

type Road = (&'static str, &'static [(f32, f32)]);
/// 第一到第五章任务之间要走的路，坐标是 东、北
const ROADS: &[Road] = &[
    ("南滩到村里", &[(0.0, -60.0), (1.0, -46.0)]),
    ("断桥到村里", &[(0.0, -26.0), (0.0, 0.0)]),
    ("村里到矿口", &[(0.0, 0.0), (-16.0, 6.0), (-30.0, 10.0), (-34.0, 11.5)]),
    ("村里到牧场", &[(0.0, 0.0), (20.0, -8.0), (34.0, -10.0), (46.0, -8.0)]),
    ("村里到灯塔", &[(0.0, 0.0), (2.0, 22.0), (-2.0, 42.0), (4.0, 60.0), (5.0, 66.0)]),
    ("村里到码头", &[(0.0, 0.0), (-12.0, -10.0), (-24.0, -20.0)]),
    ("村里到沙堤", &[(0.0, 0.0), (26.0, 4.0), (47.0, 40.0), (62.0, 54.0)]),
    ("沙堤到桦溪", &[(62.0, 54.0), (96.0, 96.0), (122.0, 150.0), (118.0, 210.0), (96.0, 268.0), (84.0, 310.0), (66.0, 352.0), (60.0, 388.0)]),
    ("桦溪到田里", &[(60.0, 388.0), (112.0, 402.0), (150.0, 407.0)]),
    ("田里到木工场", &[(112.0, 402.0), (108.0, 380.0), (100.0, 376.0)]),
    ("桦溪到雪线营地", &[(60.0, 388.0), (30.0, 450.0), (-10.0, 520.0), (-30.0, 590.0), (-20.0, 655.0)]),
    ("营地到冰面和冰谷", &[(-84.0, 662.0), (-20.0, 655.0), (-14.0, 674.0), (-17.0, 700.0)]),
    ("桦溪到赤砂", &[(60.0, 388.0), (128.0, 398.0), (260.0, 452.0), (380.0, 420.0), (470.0, 330.0), (540.0, 230.0), (560.0, 150.0)]),
    ("赤砂到山口", &[(560.0, 150.0), (600.0, 200.0), (628.0, 250.0), (630.0, 280.0)]),
    ("山口到商路", &[(631.0, 300.0), (634.0, 330.0)]),
    ("桦溪到雾沼", &[(60.0, 388.0), (-60.0, 380.0), (-190.0, 400.0), (-330.0, 420.0), (-430.0, 330.0), (-470.0, 250.0), (-500.0, 205.0)]),
    ("雾沼到沼泽边", &[(-500.0, 205.0), (-527.0, 224.0)]),
    ("赤砂到旧窑和装箱处", &[(560.0, 146.0), (570.0, 145.0), (560.0, 139.0), (552.0, 135.0)]),
    ("烬山路碑到卸货处", &[(528.0, -496.0), (510.0, -478.0)]),
    ("雾沼到瘴气洼", &[(-500.0, 205.0), (-508.0, 196.0), (-523.0, 182.0), (-529.0, 176.0)]),
];
/// 每隔几米撒一个，撒到路两边多远
const STEP: f32 = 8.0;
const WIDE: f32 = 40.0;

struct Walker {
    g: Game,
    lean: f32,
}
impl Walker {
    fn new(n: usize) -> Walker {
        let mut g = Game::new(false);
        g.save_path = std::env::temp_dir().join(format!("lulu-astray-{}-{n}.sav", std::process::id())).to_string_lossy().into();
        g.start_new();
        Walker { g, lean: 0.0 }
    }
    fn put(&mut self, at: Vec2) {
        self.g.me.pos = vec3(at.x, 0.0, -at.y);
        self.g.sim.arrive(self.g.me.pos);
        self.g.me.pos.y = self.g.sim.ground(at.x, -at.y).max(-0.6) + 0.95;
        self.g.me.vel = Vec3::ZERO;
        self.g.me.state = Default::default();
        self.lean = 0.0;
    }
    /// 朝 to 走，到了四米以内算走到
    fn home(&mut self, to: Vec2) -> bool {
        let (mut mark, mut tries) = ((0, self.g.me.pos), 0);
        for k in 0..90 * 60 {
            let me = self.g.me.pos;
            let d = vec2(to.x - me.x, -to.y - me.z);
            if d.length() < 4.0 {
                return true;
            }
            // 摔昏了不算走到
            if self.g.me.state.hurt >= 1.0 {
                return false;
            }
            let d = d.normalize();
            let drop = |a: f32| {
                let v = Vec2::from_angle(a).rotate(d);
                !self.g.me.swim && [1.2, 2.2, 3.2].iter().any(|r| me.y - 0.95 - self.g.sim.ground(me.x + v.x * r, me.z + v.y * r).max(-1.0) > 1.2 + r * 0.9)
            };
            if k - mark.0 > 240 {
                // 四秒没挪开两米，换个方向走一阵
                tries = if me.distance(mark.1) < 2.0 { tries + 1 } else { 0 };
                self.lean = [0.0, 1.0, -1.0, 1.8, -1.8, 2.6, -2.6, 3.1][tries % 8];
                mark = (k, me);
            } else if tries == 0 && k % 10 == 0 {
                let turns = [0.0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.6, -1.6, 2.0, -2.0];
                self.lean = if self.lean != 0.0 && k % 60 != 0 && !drop(self.lean) { self.lean } else { turns.into_iter().find(|a| !drop(*a)).unwrap_or(0.0) };
            }
            let v = Vec2::from_angle(self.lean).rotate(d);
            self.g.me.yaw = (-v.x).atan2(-v.y);
            let rest = self.g.me.grounded && self.g.me.breath < 0.9 && !self.g.me.climb;
            let slow = self.g.me.pace < 1.5;
            // 走不动就松开再按，像人一下下跳
            let jump = !rest && (self.g.me.climb || self.g.me.swim || slow && k % 40 < 30);
            self.g.update(&Input { fwd: if rest { 0.0 } else { 1.0 }, jump, ..Default::default() }, 1.0 / 60.0);
        }
        false
    }
}
/// 一条路上每隔几米一个点：撒在哪、要走回哪、路名
fn drops() -> Vec<(Vec2, Vec2, &'static str)> {
    let mut v = vec![];
    for (name, pts) in ROADS {
        for w in pts.windows(2) {
            let (a, b) = (vec2(w[0].0, w[0].1), vec2(w[1].0, w[1].1));
            let n = (a.distance(b) / STEP).ceil() as usize;
            for k in 0..n {
                // 黄金分割撒点，均匀又每次一样
                let off = ((v.len() as f32 * 0.618_034).fract() - 0.5) * WIDE;
                let on = a.lerp(b, k as f32 / n as f32);
                v.push((on + (b - a).normalize().perp() * off, a.lerp(b, ((k as f32 + 1.5) / n as f32).min(1.0)), *name));
            }
        }
    }
    v
}
#[test]
fn every_road_can_be_found_again() {
    let all = drops();
    let all = &all;
    let bad: Vec<String> = std::thread::scope(|t| {
        let v: Vec<_> = (0..4)
            .map(|n| {
                t.spawn(move || {
                    let mut w = Walker::new(n);
                    let (mut bad, mut shut) = (vec![], 0);
                    for (at, to, name) in all.iter().skip(n * all.len() / 4).take((n + 1) * all.len() / 4 - n * all.len() / 4) {
                        w.put(*at);
                        // 比路高出十几米的崖顶，走路走不上去，不算路边
                        if w.g.me.pos.y > w.g.sim.ground(to.x, -to.y) + 15.0 {
                            shut += 1;
                            continue;
                        }
                        // 正好落在屋里、树里、石头里的不算
                        w.g.update(&Input::default(), 1.0 / 60.0);
                        let p = w.g.me.pos;
                        if !w.g.sim.near(p - vec3(0.2, 0.7, 0.2), p + vec3(0.2, 0.9, 0.2)).is_empty() {
                            shut += 1;
                            continue;
                        }
                        let ok = w.home(*to) || {
                            // 停手的时候可能正扒在墙上，按 E 松手，落地站稳
                            for k in 0..90 {
                                w.g.update(&Input { take: k == 0 && w.g.me.climb, ..Default::default() }, 1.0 / 60.0);
                            }
                            // 屋里要绕到门口才出得去：找得到路就不算困住
                            let feet = w.g.me.pos - Vec3::Y * 0.87;
                            w.g.sim.path(feet, vec2(to.x, -to.y), 3.0).ok
                        };
                        if !ok {
                            bad.push(format!("{name}：从 {at:.0} 走不到 {to:.0}，停在 {:.1}", w.g.me.pos));
                        }
                    }
                    assert!(shut * 5 < all.len() / 4, "落在东西里的太多：{shut}");
                    bad
                })
            })
            .collect();
        v.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    println!("撒了 {} 个点", all.len());
    assert!(bad.is_empty(), "{} 个点走不回路上：{bad:#?}", bad.len());
}
/// 掉进井圈里也迈得出来
#[test]
fn out_of_the_well() {
    let mut w = Walker::new(9);
    for (x, y) in [(60.0, 390.0), (-1.0, 9.5), (560.0, 150.0)] {
        for a in 0..6 {
            w.put(vec2(x, y));
            w.g.me.pos.y += 0.6;
            let to = vec2(x, y) + Vec2::from_angle(a as f32 * 1.047) * 7.0;
            assert!(w.home(to), "从 {x} {y} 的井里出不来，停在 {:.1}", w.g.me.pos);
        }
    }
}
