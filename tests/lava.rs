//! 熔岩：放着一直滚烫，浇水、喷寒气结出能站人的黑壳，过几分钟又慢慢化开；走开也一样。
use engine::base::math::*;
use engine::world::field::CRUST;
use engine::world::sim::*;
use engine::world::store::{world as store, Bin};
use lulu::game::*;
use std::sync::Arc;

/// 一直敞着的熔岩停在多少度
const FEED: f32 = 1150.0;
const DT: f32 = 1.0 / 60.0;
/// 沙漠里一片空地，离驿站的旧窑远远的
const HERE: Vec3 = vec3(700.0, 0.0, -100.0);
const AWAY: Vec3 = vec3(-300.0, 0.0, -400.0);

/// 平地上一个半径五米的坑，里面七十厘米深的熔岩，离地面还有二十厘米
fn fill(s: &mut Sim) -> f32 {
    s.sky.hold = true;
    let mid = vec2(HERE.x, HERE.z);
    let top = s.ground(HERE.x, HERE.z);
    for i in s.field.around(mid, 12.0) {
        s.field.h[i] = if s.field.pos(i).distance(mid) < 5.0 { top - 0.9 } else { top };
        s.field.grass[i] = 0.0;
    }
    s.reshape(HERE.with_y(top), 1.0, 0.0);
    let k = s.field.slot(s.lib().find("lava").unwrap()).unwrap();
    for i in s.field.around(mid, 4.95) {
        s.field.liq[k][i] = top - 0.2 - s.field.h[i];
        s.field.t[i] = FEED;
    }
    s.field.wake_all();
    s.run(0.5);
    top - 0.2
}
fn pool() -> (Sim, f32) {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(HERE);
    let y = fill(&mut s);
    (s, y)
}
fn mid(s: &Sim) -> usize {
    s.field.cell(HERE.x, HERE.z).unwrap()
}
/// 对着 p 浇水或者喷寒气 secs 秒
fn cool(s: &mut Sim, p: Vec3, cold: bool, secs: f32) {
    for _ in 0..(secs * 60.0) as usize {
        if cold { s.tool_cold(p, DT) } else { s.tool_water(p, -Vec3::Y, DT) }
        s.step();
    }
}
#[test]
fn it_stays_hot_by_itself() {
    let (mut s, _) = pool();
    s.run(120.0);
    let i = mid(&s);
    assert!((s.field.t[i] - FEED).abs() < 5.0 && s.field.crust(i) == 0.0 && !s.field.holds(i));
}
/// 三四秒结出能站人的壳，几分钟以后又化开
#[test]
fn cooling_makes_a_crust() {
    for cold in [false, true] {
        let (mut s, y) = pool();
        let p = HERE.with_y(y);
        let i = mid(&s);
        let mut took = 0.0;
        while !s.field.holds(i) {
            cool(&mut s, p, cold, 0.25);
            took += 0.25;
            assert!(took < 10.0, "喷了十秒还没结壳");
        }
        cool(&mut s, p, cold, 2.0);
        let thick = s.field.crust(i);
        let mut last = 0;
        while s.field.holds(i) && last < 1200 {
            s.run(1.0);
            last += 1;
        }
        eprintln!("{}：{took:.1} 秒能站人，再两秒壳厚 {thick:.2}，{last} 秒以后化开", if cold { "寒气" } else { "水" });
        assert!((1.0..5.0).contains(&took) && thick > CRUST * 1.5 && (120..1200).contains(&last));
    }
}
#[test]
fn away_is_the_same() {
    let run = |gone: bool| {
        let (mut s, y) = pool();
        cool(&mut s, HERE.with_y(y), true, 6.0);
        if gone {
            let home = s.focus;
            s.journey(AWAY, 150.0);
            s.arrive(home);
        } else {
            s.run(150.0);
        }
        s.field.crust(mid(&s))
    };
    let (a, b) = (run(false), run(true));
    eprintln!("两分半以后：守着壳厚 {a:.2}，走开 {b:.2}");
    assert!(a > CRUST && (a - b).abs() < 0.03);
}
/// 掉进去的木箱烧起来；壳上放着的不烧
#[test]
fn crust_carries_a_crate() {
    for crusted in [false, true] {
        let (mut s, y) = pool();
        if crusted {
            cool(&mut s, HERE.with_y(y), true, 6.0);
            s.run(0.5);
        }
        let e = s.spawn_asset("crate", HERE.with_y(y + 0.05), 0.0).unwrap();
        s.run(6.0);
        let burning = s.parts.iter().any(|p| p.ent == e && (p.burning || !p.alive));
        let low = s.parts.iter().enumerate().filter(|(_, p)| p.alive && p.ent == e).map(|(i, _)| s.part_aabb(i).0.y).fold(f32::MAX, f32::min);
        eprintln!("结了壳 {crusted}：着了 {burning}，箱底离面 {:.2}", low - y);
        assert_eq!(burning, !crusted);
        assert!(!crusted || low > y - 0.05);
    }
}
/// 坡上的熔岩慢慢往下淌，前头冻住了就停
#[test]
fn it_creeps_downhill() {
    let far = |cold: bool| {
        let (mut s, y) = pool();
        // 往东开一条往下斜的沟
        for i in s.field.around(vec2(HERE.x + 8.0, HERE.z), 5.0) {
            let p = s.field.pos(i);
            if (p.y - HERE.z).abs() < 1.2 && p.x > HERE.x + 4.0 {
                s.field.h[i] = y - 0.5 - (p.x - HERE.x - 4.0) * 0.3;
            }
        }
        s.field.wake_all();
        for _ in 0..90 {
            if cold { cool(&mut s, vec3(HERE.x + 5.0, y - 0.4, HERE.z), true, 1.0) } else { s.run(1.0) }
        }
        (0..18).map(|k| k as f32 * 0.5).filter(|d| s.field.cell(HERE.x + 4.0 + d, HERE.z).is_some_and(|c| s.field.molten(c))).fold(0.0, f32::max)
    };
    let (free, stopped) = (far(false), far(true));
    eprintln!("一分半往下淌了 {free:.1} 米；一直喷寒气只有 {stopped:.1} 米");
    assert!(free > 2.0 && stopped < free);
}
/// 真的让人走一遍：没结壳一踏进去就烧伤；站住往前喷几秒、走一步，走得到对面
#[test]
fn a_person_can_cross() {
    for cold in [false, true] {
        let mut g = Game::new(false);
        g.start_new();
        g.me.pos = HERE + Vec3::Y * 40.0;
        g.sim.arrive(HERE);
        let y = fill(&mut g.sim);
        g.me.pos = vec3(HERE.x - 5.6, y + 1.1, HERE.z);
        g.me.vel = Vec3::ZERO;
        g.update(&Input::default(), DT);
        g.me.state.hurt = 0.0;
        g.me.yaw = -std::f32::consts::FRAC_PI_2;
        let (mut worst, mut hot, mut secs) = (0.0f32, 0.0f32, 0.0);
        while g.me.pos.x < HERE.x + 5.6 && worst < 0.6 && secs < 120.0 {
            let from = g.me.pos.x;
            for k in 0..60 * 5 {
                if cold {
                    let d = if k % 2 == 0 { 1.0 } else { 2.2 };
                    g.sim.tool_cold(vec3(from + d, y, HERE.z), DT * 2.0);
                }
                g.update(&Input::default(), DT);
                worst = worst.max(g.me.state.hurt);
                hot = hot.max(g.me.felt.heat);
            }
            for _ in 0..120 {
                if g.me.pos.x > from + 1.3 {
                    break;
                }
                g.update(&Input { fwd: 1.0, ..Default::default() }, DT);
                worst = worst.max(g.me.state.hurt);
                secs += DT;
            }
            secs += 5.0;
        }
        eprintln!("喷寒气 {cold}：{secs:.0} 秒走到 {:.1} 米，伤 {worst:.2}，最热 {hot:.1}", g.me.pos.x - HERE.x);
        assert_eq!(g.me.pos.x > HERE.x + 5.0 && worst < 0.4, cold);
    }
}
/// 地图上放一池，半径 r 米。返回内容和液面高度
fn ashen(r: f32) -> (Arc<engine::content::lang::Program>, f32) {
    pond("lava", r)
}
fn pond(what: &str, r: f32) -> (Arc<engine::content::lang::Program>, f32) {
    let flat = Sim::vacant(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()), "island").wild_spot(vec2(HERE.x, HERE.z)).h;
    let top = flat - 0.4;
    let mut f = lulu::content::builtin();
    let w = f.iter_mut().find(|x| x.0 == "wilds.lulu").unwrap();
    let last = "[\"bare\", -20, 655, 12]\n";
    assert!(w.1.contains(last));
    w.1 = w.1.replace(last, &format!("[\"bare\", -20, 655, 12],\n    [\"{what}\", {}, {}, {r}, {top}, 1.2]\n", HERE.x, -HERE.z));
    (Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]))), top)
}
/// 内容里像放湖一样放一池：一来就是滚烫的，不会自己凉，不长草，认路绕开；结的壳存档读档还在
#[test]
fn a_pool_on_the_map() {
    let (pg, top) = ashen(9.0);
    let mut s = Sim::vacant(pg.clone(), "island");
    let p = vec2(HERE.x, HERE.z);
    assert!(s.wild_spot(p).pool > 1.0 && s.wild_spot(p).water == 0.0 && s.wild_spot(p).grass == 0.0);
    assert!(s.wade(p).is_none());
    s.arrive(HERE);
    s.run(60.0);
    let i = mid(&s);
    eprintln!("深 {:.2}，{:.0} 度，水 {:.2}", s.field.depth(i), s.field.t[i], s.wild_spot(p).water);
    assert!((s.field.t[i] - FEED).abs() < 5.0 && s.field.depth(i) > 1.0);
    assert!(s.pace(p).is_none());
    // 没动过的地方不进存档；池边的地不平，挨着岸的个别格会渗满一点
    let tile = engine::world::terrain::tile_of(p.x, p.y);
    let odd = s.field.patch(&s.terrain(), tile);
    assert!(odd.len() <= 4 && odd.iter().all(|c| c.1[0] > top - 0.5), "{} 格变了：{:?}", odd.len(), &odd[..odd.len().min(3)]);
    cool(&mut s, HERE.with_y(top), true, 6.0);
    let had = s.field.crust(i);
    assert!(had > CRUST && s.wade(p).is_some());
    let mut out = Bin::writer();
    store(&mut out, &mut s, true);
    let mut s = Sim::vacant(pg, "island");
    let mut back = Bin::reader(out.d);
    store(&mut back, &mut s, true);
    s.arrive(HERE);
    s.run(0.2);
    let now = s.field.crust(mid(&s));
    eprintln!("壳：存的时候 {had:.2}，读回来 {now:.2}");
    assert!((had - now).abs() < 0.03 && s.pace(p).is_some());
}
/// 三十米半径的一大片：没人动就歇着，喷开一块也不慢
#[test]
fn a_big_lake_is_cheap() {
    let mut s = Sim::vacant(ashen(30.0).0, "island");
    s.arrive(HERE);
    s.run(20.0);
    let cost = |s: &mut Sim, cold: bool| {
        let t = std::time::Instant::now();
        for _ in 0..120 {
            if cold {
                s.tool_cold(HERE.with_y(s.ground(HERE.x, HERE.z) + 1.0), DT);
            }
            s.step();
        }
        t.elapsed().as_secs_f32() * 1000.0 / 120.0
    };
    let (idle, busy) = (cost(&mut s, false), cost(&mut s, true));
    let awake = s.field.live().len();
    eprintln!("每步：放着 {idle:.2} 毫秒，喷着 {busy:.2} 毫秒，醒着 {awake} 格");
    assert!(idle < 8.0 && busy < 8.0);
}
/// 湖里装什么只要写上那种液体的名字：油湖、酸湖、铁水湖，不用改程序。
/// 一来就是满的，放着不变，没动过的不进存档；油湖点得着，酸湖点不着；只有自带热源的才滚烫、结壳
#[test]
fn a_lake_of_anything() {
    for (what, burns) in [("oil", true), ("acid", false), ("lye", false)] {
        let (pg, _) = pond(what, 9.0);
        let mut s = Sim::vacant(pg.clone(), "island");
        s.sky.hold = true;
        let p = vec2(HERE.x, HERE.z);
        let spot = s.wild_spot(p);
        assert!(spot.pool > 1.0 && spot.water == 0.0 && spot.grass == 0.0, "{what}");
        assert!(s.wade(p).is_none(), "{what}：深得走不过去");
        s.arrive(HERE);
        s.run(30.0);
        let i = mid(&s);
        assert_eq!(s.lib().get(s.field.main_liquid(i).unwrap()).name, what);
        assert!(s.field.depth(i) > 1.0 && !s.field.molten(i) && (s.field.t[i] - s.field.air[i]).abs() < 3.0, "{what} {}", s.field.t[i]);
        let tile = engine::world::terrain::tile_of(p.x, p.y);
        let odd = s.field.patch(&s.terrain(), tile);
        assert!(odd.len() <= 4, "{what}：{} 格自己变了 {:?}", odd.len(), &odd[..odd.len().min(3)]);
        for i in s.field.around(p, 1.5) {
            s.field.t[i] = 500.0;
            s.field.fire[i] = 1.0;
            s.field.wake(i);
        }
        s.run(10.0);
        // 油面上的火苗一闪一闪，看着了的那一大片热不热
        let lit = s.field.around(p, 8.0).into_iter().filter(|i| s.field.t[*i] > 300.0).count();
        eprintln!("{what}：点火十秒后 {lit} 格烧着");
        assert_eq!(lit > 40, burns, "{what}");
        let d = s.field.depth(i);
        let mut out = Bin::writer();
        store(&mut out, &mut s, true);
        let mut s = Sim::vacant(pg, "island");
        store(&mut Bin::reader(out.d), &mut s, true);
        s.arrive(HERE);
        let i = mid(&s);
        assert!((s.field.depth(i) - d).abs() < 0.01, "{what}：读档变了");
    }
}
/// 海里装的是什么也由内容说；写了不是液体的会报错
#[test]
fn a_sea_of_anything() {
    let sea = |what: &str| {
        let mut f = lulu::content::builtin();
        let w = f.iter_mut().find(|x| x.0 == "island.lulu").unwrap();
        w.1 = w.1.replacen("  bound = 98;\n", &format!("  bound = 98;\n  sea = {what};\n"), 1);
        lulu::content::compile(&f)
    };
    let e = sea("wood").err().unwrap();
    assert!(e.iter().any(|e| e.msg.contains("sea 要写一种液体")), "{}", e[0]);
    let s = Sim::vacant(Arc::new(sea("oil").unwrap_or_else(|e| panic!("{}", e[0]))), "island");
    let deep: Vec<usize> = (0..s.field.h.len()).filter(|i| s.field.depth(*i) > 0.5).collect();
    assert!(deep.len() > 500 && deep.iter().all(|i| s.lib().get(s.field.main_liquid(*i).unwrap()).name == "oil"));
}
/// 边玩边改：把熔岩池改成油湖，没动过的换成冷的油
#[test]
fn a_lake_can_change_its_mind() {
    let ((lava, _), (oil, _)) = (ashen(9.0), pond("oil", 9.0));
    let mut s = Sim::vacant(lava, "island");
    s.arrive(HERE);
    s.run(2.0);
    let i = mid(&s);
    assert!(s.field.molten(i));
    let base = s.base();
    s.renew(&mut engine::world::stream::renew::Draft::new(oil, base));
    assert!(!s.field.molten(i) && s.lib().get(s.field.main_liquid(i).unwrap()).name == "oil" && s.field.t[i] < 80.0, "{} 度", s.field.t[i]);
}
