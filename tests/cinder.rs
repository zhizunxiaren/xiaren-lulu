//! 第六章的样子：烬山上飘灰，火山口冒烟；大灯点亮后，只有玩家点过的地方跟着亮，按先后一处处来。
use engine::base::math::*;
use engine::view::fx::{fumes, Effects};
use engine::world::sim::Cloud;
use lulu::game::film::Reel;
use lulu::game::{Game, Input, Mode};

fn island(x: f32, z: f32) -> Game {
    let mut g = Game::new(false);
    g.mode = Mode::Island;
    g.sim.hour = 14.0;
    g.sim.sky.hold = true;
    g.sim.arrive(vec3(x, 0.0, z));
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.cam.pivot = g.me.pos.y;
    (0..3).for_each(|_| g.update(&Input::default(), 1.0 / 60.0));
    g
}
#[test]
fn only_the_ash_mountain_smokes() {
    let count = |x: f32, z: f32| {
        let g = island(x, z);
        let (mut ash, mut smoke) = (vec![], vec![]);
        g.cinders(g.me.pos, &mut ash);
        g.plume(g.me.pos, &mut smoke);
        (g.scorch(g.me.pos), ash.len(), smoke.len())
    };
    let (there, home, far) = (count(500.0, 490.0), count(0.0, 0.0), count(-20.0, -651.0));
    assert!(there.0 > 0.9 && there.1 > 20 && there.2 >= 18, "{there:?}");
    // 灰湾没有灰，但望得见烟柱；雪山太远，看不见
    assert!(home.0 == 0.0 && home.1 == 0 && home.2 >= 18, "{home:?}");
    assert_eq!((far.1, far.2), (0, 0));
}
#[test]
fn lamps_answer_one_by_one() {
    let mut g = island(579.0, 531.0);
    assert!(g.hearths(99.0).is_empty(), "一处都没点过，不该有灯");
    for q in ["q6", "w5", "b2"] {
        g.story.done.push(q.into());
    }
    // 灯还没着时都不亮；光一处处扫过去，一处一处多起来
    let n: Vec<usize> = (0..12).map(|t| g.hearths(t as f32).len()).collect();
    assert!(n[..3].iter().all(|n| *n == 0) && n[11] == 3 && n.is_sorted() && n.contains(&1), "{n:?}");
    g.story.done.push("d1".into());
    g.story.done.push("f1".into());
    assert_eq!(g.hearths(11.0).len(), 5);
    // 五处都在画面里，没有被山挡住；再长也会自己放完
    g.roll(Reel::Great);
    let mut seen = false;
    for k in 0..60 * 14 {
        g.update(&Input::default(), 1.0 / 60.0);
        if k == 60 * 10 {
            let v = g.view();
            let right = v.dir.cross(Vec3::Y).normalize();
            for (p, ..) in g.hearths(10.0) {
                let d = p - v.eye;
                let side = d.dot(right) / d.dot(v.dir);
                assert!(d.dot(v.dir) > 0.0 && side.abs() < 0.8, "{p} 在画面外 {side}");
                // 山顶离得远，只看前两百米有没有近处的山挡着
                assert!((2..100).all(|n| { let q = v.eye + d.normalize() * n as f32 * 2.0; g.sim.ground(q.x, q.z) < q.y }), "{p} 被山挡住");
            }
            seen = true;
        }
    }
    assert!(seen && g.reel().is_none());
}
/// 毒烟趴在地上，散完了不画，远处少画
#[test]
fn fumes_hug_the_ground() {
    let c = |kg: f32| Cloud { p: Vec3::ZERO, v: Vec3::ZERO, r: 1.5, mat: engine::content::matter::MatId(0), kg, t: 60.0, age: 1.0 };
    let near = fumes(&c(0.8), 0, 5.0);
    let low = near.iter().filter(|i| i.ps[1] < 0.0).count();
    assert!(low * 2 > near.len() && fumes(&c(0.8), 0, 60.0).len() < near.len() && fumes(&c(0.001), 0, 5.0).is_empty());
}
/// 交透镜、交灯油：自己放完，按键能跳过；装箱处还没有的时候不切过去，也不出错
#[test]
fn lens_and_oil_get_packed() {
    use lulu::game::film::Reel;
    for (reel, quest, place, x, z) in [(Reel::Lens, "d2", "sand_crate", 552.0, -135.0), (Reel::Oil, "f1", "marsh_crate", -508.0, -196.0)] {
        let mut g = island(x + 3.0, z);
        let run = |g: &mut Game, i: &Input, s: f32| (0..(s * 60.0) as usize).for_each(|_| g.update(i, 1.0 / 60.0));
        // 站稳了才放
        run(&mut g, &Input::default(), 1.0);
        g.roll(reel);
        run(&mut g, &Input::default(), 2.0);
        assert_eq!(g.reel(), Some(reel));
        run(&mut g, &Input::default(), 4.0);
        assert_eq!(g.reel(), None);
        g.roll(reel);
        run(&mut g, &Input::default(), 1.0);
        run(&mut g, &Input { jump: true, ..Default::default() }, 0.1);
        assert_eq!(g.reel(), None);
        run(&mut g, &Input::default(), 1.0);
        let there = g.sim.pg.def("place", place).is_some();
        g.story.done.push(quest.into());
        run(&mut g, &Input::default(), 0.2);
        assert_eq!(g.reel() == Some(reel), there, "{place}");
    }
}
/// 一大池熔岩：把四周照亮，偶尔冒点火星，不出着火那样的大股浓烟；结了壳就暗下去
#[test]
fn a_lava_pool_glows_without_burning() {
    let mut g = island(486.0, 512.0);
    let at = vec2(486.0, 529.0);
    let s = &mut g.sim;
    let k = s.field.slot(s.lib().find("lava").unwrap()).unwrap();
    let cells: Vec<usize> = s.field.around(at, 20.0).into_iter().collect();
    let top = cells.iter().map(|i| s.field.h[*i]).fold(f32::MIN, f32::max) + 0.3;
    let eye = vec3(at.x, top + 2.0, at.y + 18.0);
    let mut look = |t: f32| {
        for i in &cells {
            (s.field.liq[k][*i], s.field.t[*i]) = (top - s.field.h[*i], t);
        }
        s.field.wake_all();
        let mut fx = Effects::new();
        let mut lamp = 0.0;
        let clock = std::time::Instant::now();
        for n in 0..180 {
            lamp = fx.update(s, 1.0 / 60.0, n as f32 / 60.0, eye).0.iter().map(|l| l.c.x).sum::<f32>();
        }
        (lamp, fx.instances(s, eye, Vec3::NEG_Z).len(), clock.elapsed().as_secs_f32() * 1000.0 / 180.0)
    };
    let (hot, cold) = (look(1150.0), look(500.0));
    println!("{} 格。敞着：光 {:.0}，粒子 {}，每帧 {:.2} 毫秒；结壳：光 {:.0}，粒子 {}", cells.len(), hot.0, hot.1, hot.2, cold.0, cold.1);
    // 池边烧着的枯树还有一点光
    assert!(hot.0 > cold.0 * 3.0 + 5.0 && hot.1 > cold.1 && hot.1 < 150);
}
/// 大灯那一段放完接着出片尾的字：自己会收，按一下也能收；没放大灯就没有片尾
#[test]
fn coda_follows_the_great_lamp() {
    let mut g = island(579.0, 531.0);
    g.story.done.push("q6".into());
    let step = |g: &mut Game, i: &Input, secs: f32| (0..(secs * 60.0) as u32).for_each(|_| g.update(i, 1.0 / 60.0));
    let idle = Input::default();
    g.roll(Reel::Great);
    assert!(g.coda_at().is_none());
    step(&mut g, &idle, 14.0);
    // 画面还停在大灯那里，天是黑的，不听玩家的
    assert!(g.reel().is_none() && g.coda_at().is_some() && g.filming());
    assert!(g.view().hour > 19.0);
    // 两页字放完自己收，接着说一声还有多少没见过
    step(&mut g, &idle, 27.0);
    assert!(g.coda_at().is_none() && !g.filming());
    assert!(g.said("没见过"));
    // 按一下跳到片尾，再按一下回到游戏
    let tap = Input { jump: true, ..Default::default() };
    g.roll(Reel::Great);
    step(&mut g, &idle, 2.0);
    g.update(&tap, 1.0 / 60.0);
    assert!(g.reel().is_none() && g.coda_at().is_some());
    step(&mut g, &idle, 2.0);
    assert!(g.coda_at().is_some());
    g.update(&tap, 1.0 / 60.0);
    assert!(!g.filming());
    // 别的场面放完不出片尾
    g.roll(Reel::Bridge);
    step(&mut g, &idle, 4.0);
    assert!(g.coda_at().is_none());
}
/// 主菜单背后：镜头在地面以上，灯塔在菜单右边，一直是傍晚，也不动玩家那座岛的时辰
#[test]
fn title_looks_at_the_lighthouse() {
    let mut g = Game::new(false);
    let was = g.sim.hour;
    for k in 0..60 * 40 {
        g.update(&Input::default(), 1.0 / 60.0);
        if k % 300 == 0 {
            let v = g.view();
            assert!(v.eye.y > g.sim.ground(v.eye.x, v.eye.z) + 2.0 && (17.0..18.0).contains(&v.hour));
            let d = vec3(5.0, g.sim.ground(5.0, -71.0) + 4.0, -71.0) - v.eye;
            let x = d.dot(v.dir.cross(Vec3::Y).normalize()) / d.dot(v.dir) / (v.fov.to_radians() * 0.5).tan() / (16.0 / 9.0);
            assert!((0.05..0.6).contains(&x), "灯塔在 {x}");
        }
    }
    assert!((g.sim.hour - was).abs() < 2.0);
}
