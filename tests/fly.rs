//! 举着大风筝、张开滑翔布飞：空格张开收起，按哪往哪飞，别的都自己来。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn game(name: &str) -> Game {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-fly-{}-{name}.sav", std::process::id())).to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    g
}
fn high(g: &Game) -> f32 {
    g.me.pos.y - 0.95 - g.sim.ground(g.me.pos.x, g.me.pos.z)
}
/// 在 (x, z) 举起一只 kind，面朝 yaw
fn lift(g: &mut Game, kind: &str, x: f32, z: f32, yaw: f32) -> usize {
    g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
    g.me.yaw = yaw;
    g.sim.run(0.5);
    let e = g.sim.spawn_asset(kind, vec3(x, g.sim.ground(x, z) + 0.5, z) + Quat::from_rotation_y(yaw) * vec3(0.0, 0.0, -3.4), yaw).unwrap();
    g.sim.run(0.5);
    let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap();
    g.take_hold(p, g.sim.pos(p), 1.5);
    for _ in 0..60 {
        g.update(&Input::default(), DT);
    }
    p
}
/// 连人带风筝搬到那么高，给个初速，再按一下空格张开
fn toss(g: &mut Game, by: Vec3, v: Vec3) {
    hoist(g, by, v);
    let i = Input::default();
    fly(g, &i, 0.2, Vec2::ZERO, |_| false);
    if !g.flight().open {
        tap(g, &i, Vec2::ZERO);
    }
    assert!(g.flight().open, "没张开");
}
fn hoist(g: &mut Game, by: Vec3, v: Vec3) {
    g.me.pos += by;
    g.me.vel = v;
    g.me.grounded = false;
    let h = g.sim.parts[g.held_part().unwrap()].body;
    let b = &mut g.sim.phys.bodies[h];
    b.set_translation(b.translation() + by, true);
    b.set_linvel(v, true);
}
/// 按着 i 飞 secs 秒，每帧看一眼；look 返回 true 就停
fn fly(g: &mut Game, i: &Input, secs: f32, wind: Vec2, mut look: impl FnMut(&Game) -> bool) {
    for _ in 0..(secs / DT) as usize {
        g.sim.sky.gale = Some(wind);
        g.sim.field.wind = wind;
        g.update(i, DT);
        if look(g) {
            return;
        }
    }
}
fn key(fwd: f32, side: f32, jump: bool) -> Input {
    Input { fwd, side, jump, run: fwd > 0.0, ..Default::default() }
}
/// 沙漠里一片开阔地，面朝西
const OPEN: (f32, f32, f32) = (540.0, 0.0, std::f32::consts::FRAC_PI_2);
fn open(name: &str) -> Game {
    let mut g = game(name);
    lift(&mut g, "great_kite", OPEN.0, OPEN.1, OPEN.2);
    assert!(g.flying().is_some(), "没有双手举起来");
    g.me.state.hurt = 0.0;
    g
}
fn area(g: &Game) -> f32 {
    g.sim.sail(g.held_part().unwrap()).iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum()
}

/// 风筝只写了木架和布：十来平方米，八公斤以内，整个是一件；小的举不动人，当普通东西拿
#[test]
fn a_kite_is_wood_and_cloth() {
    let mut g = game("made");
    for (q, m2, kg) in [("great_kite", 12.0..14.5, 8.5), ("small_kite", 0.3..1.2, 1.0)] {
        let p = lift(&mut g, q, OPEN.0, OPEN.1, OPEN.2);
        assert!(m2.contains(&area(&g)) && g.sim.body_mass(p) < kg, "{q} {:.1} 平方米 {:.1} 公斤", area(&g), g.sim.body_mass(p));
        assert_eq!(g.flying().is_some(), q == "great_kite", "{q}");
        assert!(g.sim.parts.iter().filter(|i| i.alive && i.ent == g.sim.parts[p].ent).all(|i| i.body == g.sim.parts[p].body), "{q} 散了");
        g.sim.remove(p);
        g.sim.rebuild();
        g.update(&Input::default(), DT);
    }
}
/// 按一下空格，松开
fn tap(g: &mut Game, i: &Input, wind: Vec2) {
    fly(g, &Input { jump: true, ..i.clone() }, DT * 1.5, wind, |_| false);
    fly(g, i, DT * 1.5, wind, |_| false);
}
fn flat(v: Vec3) -> Vec2 {
    vec2(v.x, v.z)
}
/// 背着滑翔布站在开阔地
fn cloth(name: &str) -> Game {
    let mut g = game(name);
    g.sim.happened.insert(lulu::story::GLIDE.into());
    g.sim.arrive(vec3(OPEN.0, 0.0, OPEN.1));
    g.me.pos = vec3(OPEN.0, g.sim.ground(OPEN.0, OPEN.1) + 0.95, OPEN.1);
    g.me.yaw = OPEN.2;
    fly(&mut g, &Input::default(), 0.5, Vec2::ZERO, |_| false);
    g.me.state = Default::default();
    g
}
/// 到 up 米高的半空，按一下空格张开。kite 是手里举着大风筝，不然用背上的滑翔布
fn soar(name: &str, kite: bool, up: f32, i: &Input) -> Game {
    let mut g = if kite { open(name) } else { cloth(name) };
    if kite {
        hoist(&mut g, Vec3::Y * up, Vec3::ZERO);
    } else {
        (g.me.pos.y, g.me.grounded) = (g.me.pos.y + up, false);
    }
    fly(&mut g, i, 0.4, Vec2::ZERO, |_| false);
    tap(&mut g, i, Vec2::ZERO);
    assert!(g.flight().open, "{name}：按了空格没张开");
    g
}
/// 一：按一下张开，再按一下或按 E 收起，不用按住。风筝收起来还在手里，再按 E 才松手
#[test]
fn one_press_opens_one_press_folds() {
    for kite in [false, true] {
        let mut g = soar(&format!("tap{kite}"), kite, 80.0, &Input::default());
        fly(&mut g, &Input::default(), 2.0, Vec2::ZERO, |_| false);
        assert!(g.flight().open && g.me.vel.y > -3.0, "松开空格就收起了");
        for take in [false, true] {
            if take {
                g.update(&Input { take: true, ..Default::default() }, DT);
            } else {
                tap(&mut g, &Input::default(), Vec2::ZERO);
            }
            assert!(!g.flight().open && g.held_part().is_some() == kite, "没收起来，E {take}");
            fly(&mut g, &Input::default(), 0.6, Vec2::ZERO, |_| false);
            assert!(g.me.vel.y < -7.0, "收起来以后没往下掉 {}", g.me.vel.y);
            tap(&mut g, &Input::default(), Vec2::ZERO);
            fly(&mut g, &Input::default(), 1.0, Vec2::ZERO, |_| false);
            assert!(g.flight().open && g.me.vel.y > -3.0, "再张开没接住 {}", g.me.vel.y);
        }
        // 半空误点鼠标不脱手
        fly(&mut g, &Input { lmb: true, lmb_down: true, rmb: true, rmb_down: true, ..Default::default() }, 0.2, Vec2::ZERO, |_| false);
        assert!(g.flight().open);
        if kite {
            g.update(&Input { take: true, ..Default::default() }, DT);
            g.update(&Input { take: true, ..Default::default() }, DT);
            assert!(g.held_part().is_none(), "按两下 E 没松手");
        }
    }
}
/// 二：按镜头方向走，想去哪按哪，半秒内跟上；不按键慢慢往下飘；光转镜头不拐弯
#[test]
fn you_go_where_you_press() {
    for kite in [false, true] {
        let mut g = soar(&format!("steer{kite}"), kite, 110.0, &key(1.0, 0.0, false));
        fly(&mut g, &key(1.0, 0.0, false), 3.0, Vec2::ZERO, |_| false);
        for (fwd, side) in [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
            let i = key(fwd, side, false);
            let yaw = g.me.yaw;
            let to = vec2(-yaw.sin(), -yaw.cos()) * fwd + vec2(yaw.cos(), -yaw.sin()) * side;
            let off = |g: &Game| flat(g.me.vel).angle_to(to).abs().to_degrees();
            let mut t = 0.0;
            fly(&mut g, &i, 3.0, Vec2::ZERO, |g| {
                t += DT;
                off(g) < 25.0
            });
            println!("风筝 {kite} 往 {fwd} {side}：{t:.2} 秒转过去");
            assert!(t < 0.65, "转得太慢：{t}");
            fly(&mut g, &i, 1.2, Vec2::ZERO, |_| false);
            assert!(off(&g) < 6.0 && flat(g.me.vel).length() > 6.5, "偏 {} 度，{:?}", off(&g), g.me.vel);
            assert!((g.me.yaw - yaw).abs() < 0.01, "飞着飞着镜头自己转了");
        }
        // 不按键：慢下来，慢慢往下
        fly(&mut g, &Input::default(), 4.0, Vec2::ZERO, |_| false);
        let was = flat(g.me.vel);
        assert!(was.length() < 6.5 && (-2.0..-0.3).contains(&g.me.vel.y), "不按键 {:?}", g.me.vel);
        // 光转镜头，人照旧往那边飘
        for _ in 0..90 {
            g.me.yaw += 0.03;
            fly(&mut g, &Input::default(), DT * 1.5, Vec2::ZERO, |_| false);
        }
        assert!(was.angle_to(flat(g.me.vel)).abs() < 0.1, "转镜头把人带拐了");
    }
}
/// 三：前沿、倾斜都不用管，怎么乱按都不失速，画面上也不教人压低抬起。直着飞每秒约八米，落一米半
#[test]
fn it_flies_itself() {
    for kite in [false, true] {
        let mut g = soar(&format!("self{kite}"), kite, 150.0, &key(1.0, 0.0, false));
        fly(&mut g, &key(1.0, 0.0, false), 3.0, Vec2::ZERO, |_| false);
        let from = g.me.pos;
        fly(&mut g, &key(1.0, 0.0, false), 5.0, Vec2::ZERO, |_| false);
        let d = (g.me.pos - from) / 5.0;
        println!("风筝 {kite}：每秒 {:.1} 米，落 {:.1} 米", flat(d).length(), -d.y);
        assert!((7.0..9.0).contains(&flat(d).length()) && (1.0..2.0).contains(&-d.y), "{d:?}");
        let mut worst = 0.0f32;
        for k in 0..60 {
            let a = k as f32 * 2.4;
            fly(&mut g, &key(a.cos(), a.sin(), false), 0.25, Vec2::ZERO, |g| {
                worst = worst.min(g.me.vel.y);
                false
            });
        }
        println!("乱按十五秒，最快往下 {:.1}", -worst);
        assert!(worst > -4.5, "乱按就往下栽 {worst}");
        assert!(!kite || area(&g) > 10.0, "布破了");
    }
}
/// 四：不用按什么，快落地自己减速，站稳自己收起，不受伤；按着往前的接着就跑
#[test]
fn it_lands_itself() {
    for kite in [false, true] {
        for run in [false, true] {
            let i = key(run as u32 as f32, 0.0, false);
            let mut g = soar(&format!("land{kite}{run}"), kite, 14.0, &i);
            let mut hit = Vec3::ZERO;
            fly(&mut g, &i, 20.0, Vec2::ZERO, |g| {
                if !g.me.grounded { hit = g.me.vel; }
                g.me.grounded
            });
            fly(&mut g, &i, 0.3, Vec2::ZERO, |_| false);
            println!("风筝 {kite} 跑着 {run}：落地前 {hit:.1?}，之后 {:.1?}，伤 {:.2}", g.me.vel, g.me.state.hurt);
            assert!(g.me.grounded && !g.flight().open && g.me.state.hurt < 0.01 && hit.y > -2.5, "落得不好 {hit:?}");
            let v = flat(g.me.vel).length();
            assert!(if run { v > 5.0 } else { v < 1.0 }, "落地以后 {v}");
            assert_eq!(g.held_part().is_some(), kite);
        }
    }
}
/// 五：平地跳起来就能张开，不用迎风助跑；风大时顺势被托起来；光举着跑不会离地
#[test]
fn a_jump_is_enough() {
    let hop = |kite: bool, wind: f32, press: bool| {
        let mut g = if kite { open("hop") } else { cloth("hop") };
        let i = key(1.0, 0.0, false);
        let w = vec2(wind, 0.0);
        fly(&mut g, &i, 0.8, w, |_| false);
        let y = g.me.pos.y;
        let (mut on, mut most) = (0.0, 0.0f32);
        if press {
            tap(&mut g, &i, w);
            fly(&mut g, &i, 0.2, w, |_| false);
            tap(&mut g, &i, w);
            assert!(g.flight().open, "跳起来没张开");
        }
        fly(&mut g, &i, 6.0, w, |g| {
            on += g.flight().open as u32 as f32 * DT;
            most = most.max(g.me.pos.y - y);
            press && g.me.grounded
        });
        println!("风筝 {kite} 风 {wind} 按 {press}：张开 {on:.1} 秒，最高 {most:.1} 米");
        (on, most)
    };
    for kite in [false, true] {
        let (a, b) = (hop(kite, 0.0, true), hop(kite, 13.0, true));
        assert!(a.0 > 0.3 && b.0 > a.0 * 1.5 && b.1 > a.1 + 1.0, "风大没托起来 {a:?} {b:?}");
        assert!(hop(kite, 13.0, false).0 == 0.0);
    }
}
/// 六：慢慢耗体力，用完就掉；收起来往下落一段再张开，省下来的能多飞一阵
#[test]
fn it_tires_you() {
    let mut g = soar("tire", false, 190.0, &key(1.0, 0.0, false));
    let mut t = 0.0;
    fly(&mut g, &key(1.0, 0.0, false), 80.0, Vec2::ZERO, |g| {
        t += DT;
        !g.flight().open
    });
    println!("一口气飞了 {t:.0} 秒，还有 {:.0} 米高", high(&g));
    assert!((25.0..60.0).contains(&t) && high(&g) > 10.0 && g.me.breath < 0.05);
    fly(&mut g, &Input::default(), 0.3, Vec2::ZERO, |_| false);
    tap(&mut g, &Input::default(), Vec2::ZERO);
    assert!(!g.flight().open, "没力气了还张得开");
    let mut g = soar("save", false, 100.0, &Input::default());
    fly(&mut g, &Input::default(), 3.0, Vec2::ZERO, |_| false);
    tap(&mut g, &Input::default(), Vec2::ZERO);
    let was = g.me.breath;
    fly(&mut g, &Input::default(), 1.0, Vec2::ZERO, |_| false);
    assert!(g.me.breath >= was && was < 0.98, "收着也在耗体力");
}
/// 七：顺风快、逆风慢；底下的草烧起来，热气把人越托越高
#[test]
fn wind_and_fire_carry_you() {
    let go = |wind: f32| {
        let mut g = soar("blown", false, 60.0, &key(1.0, 0.0, false));
        let w = vec2(wind, 0.0);
        fly(&mut g, &key(1.0, 0.0, false), 4.0, w, |_| false);
        let x = g.me.pos.x;
        fly(&mut g, &key(1.0, 0.0, false), 4.0, w, |_| false);
        (x - g.me.pos.x) / 4.0
    };
    // 面朝西：往西吹的是顺风
    let (tail, calm, head) = (go(-6.0), go(0.0), go(6.0));
    println!("顺风 {tail:.1}，没风 {calm:.1}，逆风 {head:.1}");
    assert!(tail > calm + 3.0 && head < calm - 3.0 && head > 0.0);
    let burn = |fire: bool| {
        let mut g = game("grass");
        g.sim.happened.insert(lulu::story::GLIDE.into());
        let (x, z) = (40.0, -10.0);
        g.sim.arrive(vec3(x, 0.0, z));
        g.me.pos = vec3(x, g.sim.ground(x, z) + 0.95, z);
        fly(&mut g, &Input::default(), 0.5, Vec2::ZERO, |_| false);
        if fire {
            for i in g.sim.field.around(vec2(x, z), 4.0) {
                g.sim.field.ignite(i);
            }
            // 站远一点等它烧旺
            g.me.pos = vec3(x + 14.0, g.sim.ground(x + 14.0, z) + 0.95, z);
            fly(&mut g, &Input::default(), 1.5, Vec2::ZERO, |_| false);
        }
        // 从火上头七米张开
        g.me.pos = vec3(x, g.sim.ground(x, z) + 7.0, z);
        g.me.grounded = false;
        g.me.vel = Vec3::ZERO;
        g.me.state = Default::default();
        fly(&mut g, &Input::default(), 0.2, Vec2::ZERO, |_| false);
        tap(&mut g, &Input::default(), Vec2::ZERO);
        assert!(g.flight().open);
        let y = g.me.pos.y;
        let (mut most, mut hot) = (0.0f32, 0.0f32);
        fly(&mut g, &Input::default(), 8.0, Vec2::ZERO, |g| {
            most = most.max(g.me.pos.y - y);
            hot = hot.max(g.flight().rise);
            false
        });
        println!("着火 {fire}：最高又升了 {most:.1} 米，热气 {hot:.1}");
        most
    };
    assert!(burn(false) < 1.0 && burn(true) > 4.0);
}
/// 大侧风里一直往一边飞：身子朝着要去的方向，不跟着阵风左右来回歪
#[test]
fn steady_across_the_wind() {
    for kite in [false, true] {
        for wind in [6.0, 13.0, -13.0] {
            let i = Input { fwd: 1.0, ..Default::default() };
            let mut g = soar(&format!("side{kite}{wind}"), kite, 60.0, &i);
            let w = vec2(0.0, wind);
            fly(&mut g, &i, 3.0, w, |_| false);
            let (mut yaw, mut bank) = ((f32::MAX, f32::MIN), (f32::MAX, f32::MIN));
            fly(&mut g, &i, 6.0, w, |g| {
                let note = g.fly_note();
                let b: f32 = note.split(' ').skip_while(|w| *w != "歪").nth(1).unwrap().parse().unwrap();
                let y = g.flight().yaw;
                yaw = (yaw.0.min(y), yaw.1.max(y));
                bank = (bank.0.min(b), bank.1.max(b));
                false
            });
            println!("风筝 {kite} 侧风 {wind}：朝向来回 {:.2}，歪来回 {:.2}", yaw.1 - yaw.0, bank.1 - bank.0);
            assert!(yaw.1 - yaw.0 < 0.12 && bank.1 - bank.0 < 0.4);
        }
    }
}
/// 站在草地上点一把火，跑过去跳起来张开，不按键就被托上去；草地上有点风也行
#[test]
fn light_the_grass_and_go_up() {
    for wind in [0.0, 1.5] {
        let mut g = game(&format!("up{wind}"));
        g.sim.happened.insert(lulu::story::GLIDE.into());
        let (x, z) = (40.0, -10.0);
        g.sim.arrive(vec3(x, 0.0, z));
        g.me.pos = vec3(x, g.sim.ground(x, z + 7.0) + 0.95, z + 7.0);
        g.me.yaw = 0.0;
        let w = vec2(0.0, wind);
        g.me.state = Default::default();
        fly(&mut g, &Input::default(), 0.5, w, |_| false);
        for i in g.sim.field.around(vec2(x, z), 3.0) {
            g.sim.field.ignite(i);
        }
        fly(&mut g, &Input::default(), 1.0, w, |_| false);
        let run = Input { fwd: 1.0, run: true, ..Default::default() };
        fly(&mut g, &run, 0.5, w, |_| false);
        fly(&mut g, &Input { jump: true, ..run.clone() }, 0.15, w, |_| false);
        fly(&mut g, &run, 0.15, w, |_| false);
        tap(&mut g, &run, w);
        assert!(g.flight().open);
        let mut most = 0.0f32;
        fly(&mut g, &Input::default(), 9.0, w, |g| {
            most = most.max(high(g));
            false
        });
        println!("风 {wind}：从地上点火起飞，升到 {most:.1} 米，伤 {:.2}", g.me.state.hurt);
        assert!(most > 6.0);
    }
}
/// 拿火杖来回扫三秒，点着四米来宽的一片草，在火边跳起来张开，不按键就被托上去。天气照岛上当时的来，换几个地方都行
#[test]
fn sweep_a_patch_and_rise() {
    for (x, z) in [(-10.0, -30.0), (40.0, -10.0), (12.0, -10.0), (30.0, 0.0), (60.0, -10.0)] {
        let mut g = game(&format!("patch{x}{z}"));
        g.sim.happened.insert(lulu::story::GLIDE.into());
        g.sim.arrive(vec3(x, 0.0, z));
        g.me.pos = vec3(x, g.sim.ground(x, z + 5.0) + 0.95, z + 5.0);
        g.me.yaw = 0.0;
        g.me.state = Default::default();
        let go = |g: &mut Game, i: &Input, secs: f32, fire: bool| {
            let mut most = 0.0f32;
            for k in 0..(secs / DT) as usize {
                if fire {
                    let t = k as f32 * DT;
                    let q = vec2(x + (t * 4.0).sin() * 2.0, z + t - 1.5);
                    g.sim.tool_fire(vec3(q.x, g.sim.ground(q.x, q.y), q.y), DT);
                }
                g.update(i, DT);
                most = most.max(high(g));
            }
            most
        };
        go(&mut g, &Input::default(), 3.0, true);
        go(&mut g, &Input::default(), 1.0, false);
        let run = Input { fwd: 1.0, run: true, ..Default::default() };
        go(&mut g, &run, 0.35, false);
        go(&mut g, &Input { jump: true, ..run.clone() }, 0.05, false);
        go(&mut g, &run, 0.25, false);
        go(&mut g, &Input { jump: true, ..run.clone() }, 0.03, false);
        assert!(g.flight().open);
        let most = go(&mut g, &Input::default(), 6.0, false);
        println!("在 {x} {z} 扫着一片草：升到 {most:.1} 米，伤 {:.2} 烫 {:.2}", g.me.state.hurt, g.me.state.burn);
        assert!(most > 8.0);
    }
}
/// 从高处直着掉下来，离地四米才张开也刹得住，不受伤
#[test]
fn a_late_opening_saves_you() {
    for drop in [15.0, 30.0] {
        let mut g = game(&format!("late{drop}"));
        g.sim.happened.insert(lulu::story::GLIDE.into());
        g.sim.arrive(vec3(OPEN.0, 0.0, OPEN.1));
        g.me.pos = vec3(OPEN.0, g.sim.ground(OPEN.0, OPEN.1) + drop, OPEN.1);
        g.me.vel = Vec3::ZERO;
        g.me.grounded = false;
        g.me.state = Default::default();
        fly(&mut g, &Input::default(), 6.0, Vec2::ZERO, |g| high(g) < 4.4);
        let fast = g.me.vel.y;
        tap(&mut g, &Input::default(), Vec2::ZERO);
        fly(&mut g, &Input::default(), 3.0, Vec2::ZERO, |g| g.me.grounded);
        println!("掉 {drop} 米，张开时每秒 {fast:.1}，伤 {:.2}", g.me.state.hurt);
        assert!(g.me.grounded && g.me.state.hurt < 0.05);
    }
}
/// 迎面撞上石壁：停下来，不会穿过去；掉进水里就松开架子
#[test]
fn walls_and_water() {
    let mut g = open("wall");
    // 山口东边的石壁，南面是陡的
    let (x, z) = (655.0, -225.0);
    let by = vec3(x, g.sim.ground(x, z) + 14.0, z) - g.me.pos;
    g.sim.arrive(vec3(x, 0.0, z));
    toss(&mut g, by, vec3(0.0, 0.0, -13.0));
    g.me.yaw = 0.0;
    let mut most = 0.0f32;
    fly(&mut g, &Input::default(), 8.0, Vec2::ZERO, |g| {
        most = most.max(g.me.vel.length());
        assert!(g.me.pos.y > g.sim.ground(g.me.pos.x, g.me.pos.z), "钻进石壁里了");
        false
    });
    println!("撞墙：停在 {:?} 伤 {:.2} 最快 {most:.1} {}", g.me.pos, g.me.state.hurt, g.fly_note());
    assert!(g.me.pos.z > -290.0, "飞过了石壁");
    let mut g = open("sea");
    let by = vec3(0.0, 14.0, 220.0) - g.me.pos;
    g.sim.arrive(vec3(0.0, 0.0, 220.0));
    toss(&mut g, by, vec3(-10.0, 0.0, 0.0));
    fly(&mut g, &Input::default(), 30.0, Vec2::ZERO, |g| g.me.swim && g.flying().is_none());
    println!("落水 {:?} 游着 {} {}", g.me.pos, g.me.swim, g.fly_note());
    assert!(g.me.swim && g.flying().is_none() && g.me.state.hurt < 0.05);
}
/// 布着了火越烧越小，托不住人；没烧到的照样飞
#[test]
fn burning_cloth_drops_you() {
    let run = |fire: bool| {
        let mut g = open(&format!("fire{fire}"));
        toss(&mut g, Vec3::Y * 110.0, vec3(-10.0, 0.0, 0.0));
        if fire {
            for _ in 0..90 {
                let p = g.held_part().unwrap();
                let at = g.sim.sail(p)[40][0];
                g.sim.tool_fire(at, DT);
                fly(&mut g, &Input::default(), DT * 1.5, Vec2::ZERO, |_| false);
            }
        }
        let y = g.me.pos.y;
        fly(&mut g, &Input::default(), 9.0, Vec2::ZERO, |_| false);
        println!("着火 {fire}：九秒落了 {:.0} 米，剩 {:.1} 平方米 {}", y - g.me.pos.y, g.held_part().map_or(0.0, |_| area(&g)), g.fly_note());
        y - g.me.pos.y
    };
    let (a, b) = (run(false), run(true));
    assert!(b > a * 1.5, "着火以后还飞得一样好：{a} {b}");
}
/// 一口气飞出去一公里：脚下的地一直在，不会一跳一跳
#[test]
fn far_and_fast() {
    let mut g = open("far");
    toss(&mut g, Vec3::Y * 200.0, vec3(-26.0, 0.0, 0.0));
    // 只看远近，不看力气
    g.me.tire = 0.0;
    let from = g.me.pos;
    let mut last = g.me.pos;
    fly(&mut g, &Input::default(), 60.0, vec2(-12.0, 0.0), |g| {
        assert!(g.sim.ray(g.me.pos, Vec3::NEG_Y, 600.0).is_some(), "脚下没有地 {:?}", g.me.pos);
        assert!(last.distance(g.me.pos) < 1.0, "跳了一下");
        last = g.me.pos;
        g.me.grounded
    });
    let d = g.me.pos.distance(from);
    println!("飞了 {d:.0} 米，还有 {:.0} 米高", high(&g));
    assert!(d > 700.0, "只飞了 {d}");
}
/// 朝着 to 飞的真人会按什么：镜头对着它按前；还没张开就按空格；到了头顶还太高就收起来落一段
fn steer(g: &mut Game, to: Vec2, k: usize) -> Input {
    let d = to - vec2(g.me.pos.x, g.me.pos.z);
    g.me.yaw = (-d.x).atan2(-d.y);
    let (open, up) = (g.flight().open, high(g));
    let press = if g.me.grounded { k % 20 == 0 } else if open { d.length() < 3.0 && up > 6.0 } else { up > 1.0 && (d.length() > 3.0 || up < 5.0) && k % 2 == 0 && g.me.vel.y < 1.0 };
    Input { fwd: (d.length() > 1.0) as u32 as f32, run: true, jump: press, ..Default::default() }
}
/// 剧情里靠滑翔布过的地方：从烬山高处跳下来，张开布越过熔岩，落在大灯的石台上，不受伤
#[test]
fn cloth_crosses_the_lava() {
    let mut g = game("lava");
    g.sim.happened.insert(lulu::story::GLIDE.into());
    let to = vec2(490.0, 456.0);
    g.sim.arrive(vec3(to.x, 0.0, to.y));
    // 周围六十米里高出石台二十多米的坡顶
    let floor = g.sim.ground(to.x, to.y);
    let ring = (0..72).flat_map(|a| [40.0, 50.0, 60.0].map(|r| to + Vec2::from_angle(a as f32 * 0.0873) * r));
    let from = ring.filter(|p| (18.0..32.0).contains(&(g.sim.ground(p.x, p.y) - floor))).min_by(|a, b| a.distance(to).total_cmp(&b.distance(to))).expect("附近没有高处");
    g.me.pos = vec3(from.x, g.sim.ground(from.x, from.y) + 0.95, from.y);
    let d = to - from;
    g.me.yaw = (-d.x).atan2(-d.y);
    fly(&mut g, &Input::default(), 0.5, Vec2::ZERO, |_| false);
    g.me.state = Default::default();
    println!("从 {from:?} 高出 {:.0} 米，离石台 {:.0} 米", g.me.pos.y - floor, d.length());
    let (mut open, mut burn) = (0.0, 0.0f32);
    for k in 0..60 * 30 {
        let i = steer(&mut g, to, k);
        open += g.flight().open as u32 as f32 * DT;
        fly(&mut g, &i, DT * 1.5, Vec2::ZERO, |_| false);
        burn = burn.max(g.me.state.burn);
        if g.me.grounded && vec2(g.me.pos.x, g.me.pos.z).distance(to) < 10.5 {
            break;
        }
    }
    let far = vec2(g.me.pos.x, g.me.pos.z).distance(to);
    println!("张着布 {open:.1} 秒，落在离石台中心 {far:.1} 米，伤 {:.2} 烫 {burn:.2}", g.me.state.hurt);
    assert!(far < 10.5 && open > 1.0 && g.me.state.hurt < 0.1, "没飞过去：离 {far} 米，伤 {}", g.me.state.hurt);
}
/// 从白牙峰顶跑下来张开布，一路飞出去几百米
#[test]
fn cloth_from_the_summit() {
    let mut g = game("summit");
    g.sim.happened.insert(lulu::story::GLIDE.into());
    let s = g.people.spots.iter().find(|s| s.name == "summit").unwrap().at;
    g.sim.arrive(vec3(s.x, 0.0, s.y));
    let mut best = (0.0f32, 0.0);
    for a in 0..8 {
        g.me.pos = vec3(s.x, g.sim.ground(s.x, s.y) + 0.95, s.y);
        g.me.vel = Vec3::ZERO;
        g.me.yaw = a as f32 * 0.785;
        g.me.state = Default::default();
        let from = g.me.pos;
        for k in 0..60 * 60 {
            // 跑下去，脚离了地、底下够深就张开
            let i = Input { fwd: 1.0, run: true, jump: !g.flight().open && k % 2 == 0 && (g.me.grounded && k % 40 < 4 || high(&g) > 2.5), ..Default::default() };
            fly(&mut g, &i, DT * 1.5, Vec2::ZERO, |_| false);
            if g.me.glide { best.1 = f32::max(best.1, g.me.pos.distance(from)); }
        }
        let d = g.me.pos.distance(from);
        println!("朝 {a}：{d:.0} 米，低了 {:.0} 米，伤 {:.2}", from.y - g.me.pos.y, g.me.state.hurt);
        best.0 = best.0.max(d);
    }
    assert!(best.1 > 250.0, "最远只飞了 {} 米", best.1);
}
/// 第一次起飞的地方：在东山坡脚拿起摆着的风筝，走上坡顶，迎着海风跳起来张开，往上越飞越高
#[test]
fn first_flight_on_the_hill() {
    let mut g = game("hill");
    g.sim.arrive(vec3(49.0, 0.0, -9.0));
    g.me.pos = vec3(49.0, g.sim.ground(49.0, -5.0) + 0.95, -5.0);
    g.me.yaw = 0.0;
    g.sim.run(1.0);
    let near = |g: &Game| (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "great_kite" && g.sim.pos(*i).distance(g.me.pos) < 9.0);
    let p = near(&g).expect("坡脚没有风筝");
    g.take_hold(p, g.sim.pos(p), 1.5);
    // 不另外定风，吹的就是这山头上的风
    let sea = Vec2::ZERO;
    // 从石圈的口子出来，举着走上坡顶
    for _ in 0..60 * 5 {
        let d = vec2(49.0, -16.0) - vec2(g.me.pos.x, g.me.pos.z);
        if d.length() < 0.5 {
            break;
        }
        g.me.yaw = (-d.x).atan2(-d.y);
        fly(&mut g, &Input { fwd: 1.0, ..Default::default() }, DT * 1.5, Vec2::ZERO, |_| false);
    }
    for _ in 0..60 * 25 {
        let d = vec2(54.0, -40.0) - vec2(g.me.pos.x, g.me.pos.z);
        if d.length() < 1.5 {
            break;
        }
        g.me.yaw = (-d.x).atan2(-d.y);
        fly(&mut g, &Input { fwd: 1.0, ..Default::default() }, DT * 1.5, sea * 0.3, |_| false);
    }
    println!("到了 {:?} {}", g.me.pos, g.fly_note());
    assert!(g.flying() == Some(0.0) && vec2(g.me.pos.x, g.me.pos.z).distance(vec2(54.0, -40.0)) < 2.0, "没举着走到坡顶 {:?}", g.me.pos);
    g.me.yaw = -std::f32::consts::FRAC_PI_2;
    fly(&mut g, &Input::default(), 1.0, sea, |_| false);
    let (mut most, mut on) = (0.0f32, 0.0);
    for k in 0..60 * 30 {
        let i = key((g.me.pos.x < 67.0) as u32 as f32, 0.0, leap(&g, k));
        fly(&mut g, &i, DT * 1.5, sea, |_| false);
        most = most.max(g.me.pos.y);
        on += (g.flying().unwrap_or(0.0) > 0.0) as u32 as f32 * DT;
        if k % 180 == 0 { println!("{} 秒 在 {:?} 离地 {:.0} {}", k / 60, g.me.pos, high(&g), g.fly_note()); }
    }
    println!("最高 {most:.0} 米，离地 {on:.0} 秒");
    assert!(on > 15.0 && most > 14.0, "没有飞起来：最高 {most} 离地 {on}");
    assert!(g.sim.happened.contains("soar"), "见闻没有记");
}
#[test]
#[ignore]
fn survey() {
    let mut g = game("survey");
    let mut flat = vec![];
    for x in 36..64 { for z in 4..30 {
        let y = |a: f32, b: f32| g.sim.ground(x as f32 + a, -(z as f32) + b);
        let c = y(0.0, 0.0);
        let v = [(-3.5, 0.0), (3.5, 0.0), (0.0, -1.5), (0.0, 1.5), (-2.0, 1.0), (2.0, -1.0), (-2.0, -1.0), (2.0, 1.0)].map(|(a, b)| y(a, b) - c);
        flat.push((v.iter().fold(0.0f32, |a, b| a.max(b.abs())), x, z));
    } }
    flat.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("平 {:?}", &flat[..24]);
    for z in (270..=306).step_by(4) {
        let l: String = (776..=850).step_by(4).map(|x| format!("{:>5.0}", g.sim.ground(x as f32, -(z as f32)))).collect();
        println!("崖 北{z:>4} {l}");
    }
    for z in (-320..=-215).step_by(7) {
        let l: String = (570..=665).step_by(7).map(|x| format!("{:>5.0}", g.sim.ground(x as f32, z as f32))).collect();
        println!("北{:>4} {l}", -z);
    }
    for (from, step, n) in [(vec2(40.0, -40.0), vec2(4.0, 0.0), 14), (vec2(812.0, -288.0), vec2(4.0, 0.0), 14)] {
        g.sim.arrive(vec3(from.x, 0.0, from.y));
        g.sim.sky.gale = Some(Vec2::ZERO);
        g.sim.run(0.5);
        for k in 0..n {
            let p = from + step * k as f32;
            let y = g.sim.ground(p.x, p.y);
            print!("{:?} 地 {y:.1}：", p);
            for h in [2.0, 5.0, 10.0, 20.0, 35.0] {
                let w = g.sim.wind_at(vec3(p.x, y + h, p.y));
                print!("  {:.0}/{:.1}", vec2(w.x, w.z).length(), w.y);
            }
            println!();
        }
    }
}
/// 地上就跳，跳起来还没张开就再按一下
fn leap(g: &Game, k: usize) -> bool {
    !g.flight().open && k % 12 == 0
}
/// 实验场那只风筝也飞得起来；一直往外飞，到边上自己兜回来
#[test]
fn kite_in_the_lab() {
    let mut g = Game::lab(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-fly-{}-lab.sav", std::process::id())).to_string_lossy().into();
    g.sim.sky.hold = true;
    let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "great_kite").expect("没有风筝");
    let at = g.sim.pos(p);
    let wind = Vec2::ZERO;
    g.me.pos = vec3(at.x - 3.0, g.sim.ground(at.x - 3.0, at.z) + 0.95, at.z);
    g.take_hold(p, at, 1.5);
    g.me.yaw = -std::f32::consts::FRAC_PI_2;
    fly(&mut g, &Input::default(), 1.0, wind, |_| false);
    let mut on = 0.0;
    for k in 0..60 * 40 {
        let i = key((g.me.pos.x < -20.0) as u32 as f32, 0.0, leap(&g, k));
        fly(&mut g, &i, DT * 1.5, wind, |_| false);
        on += (g.flying().unwrap_or(0.0) > 0.0) as u32 as f32 * DT;
        if k % 60 == 0 { println!("{} 秒 在 {:?} 速 {:.1?} 离地 {:.0} 伤 {:.2} {}", k / 60, g.me.pos, g.me.vel, high(&g), g.me.state.hurt, g.fly_note()); }
        assert!(g.me.pos.x.abs().max(g.me.pos.z.abs()) < 40.0, "飞出场外 {:?}", g.me.pos);
    }
    assert!(on > 6.0 && g.sim.happened.contains("soar"), "没有飞起来 {on}");
    assert!(g.me.state.hurt < 0.3, "摔伤 {}", g.me.state.hurt);
}
/// 飞到世界边上：自己兜回来，不撞那堵看不见的墙
#[test]
fn turned_back_at_the_rim() {
    let mut g = open("rim");
    let edge = g.sim.terrain().bound();
    for (at, v) in [(vec2(edge - 70.0, 0.0), vec3(12.0, -1.0, 0.0)), (vec2(-20.0, -edge + 70.0), vec3(0.0, -1.0, -12.0))] {
        let by = vec3(at.x, 150.0, at.y) - g.me.pos;
        toss(&mut g, by, v);
        let mut far = 0.0f32;
        fly(&mut g, &key(0.0, 0.0, false), 14.0, Vec2::ZERO, |g| {
            far = far.max(g.me.pos.x.abs().max(g.me.pos.z.abs()));
            false
        });
        println!("边 {edge} 最远 {far:.0}，现在 {:?} 速 {:.1?}", g.me.pos, g.me.vel);
        assert!(far < edge - 3.0 && g.flying() > Some(0.0), "没有兜回来 {far} / {edge}");
        assert!(g.me.pos.x.abs().max(g.me.pos.z.abs()) < far - 5.0, "还在边上打转");
    }
}
/// 沙漠东头的海崖：拿起摆着的风筝，迎着海风走到崖边跳起来张开，被翻上来的风托到比崖顶高得多的地方，再落回崖上
#[test]
fn soaring_over_the_sea_cliff() {
    let mut g = game("cliff");
    g.sim.arrive(vec3(784.0, 0.0, -302.0));
    g.me.pos = vec3(780.6, g.sim.ground(780.6, -302.0) + 0.95, -302.0);
    g.me.yaw = -std::f32::consts::FRAC_PI_2;
    g.sim.run(1.0);
    let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "great_kite" && g.sim.pos(*i).distance(g.me.pos) < 9.0).expect("崖上没有风筝");
    g.take_hold(p, g.sim.pos(p), 1.5);
    println!("拿着 {:.1} {:?} 破 {} 近旁 {:?}", area(&g), g.sim.pos(p), g.sim.happened.contains("rip"), g.sim.parts.iter().enumerate().filter(|q| q.1.alive && g.sim.pos(q.0).distance(g.sim.pos(p)) < 6.0).map(|q| (g.sim.ents[q.1.ent].name.clone(), g.sim.pos(q.0) - g.sim.pos(p))).filter(|q| q.0 != "great_kite").collect::<Vec<_>>());
    for _ in 0..6 { fly(&mut g, &Input::default(), 0.25, Vec2::ZERO, |_| false); println!("举着 {:.1} 破 {}", area(&g), g.sim.happened.contains("rip")); }
    // 放在背风处的风筝不会自己跑；举着绕过坳口走到崖上
    for to in [vec2(804.0, -298.0), vec2(814.0, -288.0)] {
        for _ in 0..60 * 20 {
            let d = to - vec2(g.me.pos.x, g.me.pos.z);
            if d.length() < 1.5 { break; }
            g.me.yaw = (-d.x).atan2(-d.y);
            fly(&mut g, &Input { fwd: 1.0, ..Default::default() }, DT * 1.5, Vec2::ZERO, |_| false);
        }
        println!("走到 {:?} {}", g.me.pos, g.fly_note());
    }
    assert!(g.flying().is_some(), "半路脱了手");
    g.me.yaw = -std::f32::consts::FRAC_PI_2;
    let top = g.me.pos.y;
    g.me.state = Default::default();
    fly(&mut g, &Input::default(), 1.0, Vec2::ZERO, |_| false);
    let (mut most, mut on) = (0.0f32, 0.0);
    for k in 0..60 * 60 {
        // 四十秒以前守在崖口外几步、风往上翻得最厉害的地方，之后往回飞到崖上落下
        let x = g.me.pos.x;
        let i = if k < 2400 { key((x < 822.0) as u32 as f32, 0.0, leap(&g, k)) } else { key(-1.0, 0.0, false) };
        fly(&mut g, &i, DT * 1.5, Vec2::ZERO, |_| false);
        most = most.max(g.me.pos.y);
        on += (g.flying().unwrap_or(0.0) > 0.0) as u32 as f32 * DT * 1.5;
        if k % 120 == 0 { println!("{} 秒 在 {:?} 速 {:.1?} 离地 {:.0} 伤 {:.2} {}", k / 60, g.me.pos, g.me.vel, high(&g), g.me.state.hurt, g.fly_note()); }
        if k > 2400 && g.me.grounded { break; }
    }
    println!("崖顶 {top:.0}，最高 {most:.0}，离地 {on:.0} 秒，停在 {:?} 伤 {:.2}", g.me.pos, g.me.state.hurt);
    assert!(most > top + 10.0 && on > 25.0, "没托起来");
    assert!(g.me.state.hurt < 0.3, "落得太重 {}", g.me.state.hurt);
}
/// 摆着的风筝在背风处，平常天气、暴风雨里都不会自己被吹跑
#[test]
fn placed_kites_stay_put() {
    for (x, y) in [(784.0, 302.0), (49.0, 9.0)] {
        for storm in [None, Some(vec2(-6.0, 0.0)), Some(vec2(0.0, 6.0)), Some(vec2(4.3, -4.3)), Some(vec2(0.0, -6.0)), Some(vec2(6.0, 0.0))] {
            let mut g = game("stays");
            g.sim.arrive(vec3(x, 0.0, -y));
            let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "great_kite" && (g.sim.pos(*i).x - x).abs() < 6.0).unwrap();
            let at = g.sim.pos(p);
            g.sim.sky.gale = storm;
            g.sim.run(60.0);
            let d = g.sim.pos(p).distance(at);
            println!("{x} {storm:?} 挪了 {d:.2} 米");
            // 石圈里最多滑到墙根
            assert!(d < 6.0, "被吹跑了 {d}");
        }
    }
}
/// 地上的风筝朝哪边放着都一样：从哪边走过去拿起来，布都不破
#[test]
fn picked_up_from_any_side() {
    for k in 0..8 {
        let mut g = game("any side");
        g.sim.arrive(vec3(49.0, 0.0, -9.0));
        let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "great_kite" && g.sim.pos(*i).distance(vec3(49.0, 6.0, -9.0)) < 9.0).expect("坡脚没有风筝");
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        let d = vec2(a.sin(), a.cos());
        let at = vec2(49.0, -9.0) + d * 3.0;
        g.me.pos = vec3(at.x, g.sim.ground(at.x, at.y) + 0.95, at.y);
        g.me.yaw = a;
        g.sim.run(1.0);
        let area = |g: &Game| g.sim.sail(p).iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0).sum::<f32>();
        let was = area(&g);
        g.take_hold(p, g.sim.pos(p), 1.5);
        // 拿起来就走，走两步再转身往回走
        fly(&mut g, &Input { fwd: 1.0, ..Default::default() }, 1.2, Vec2::ZERO, |_| false);
        g.me.yaw += std::f32::consts::PI;
        fly(&mut g, &Input { fwd: 1.0, ..Default::default() }, 1.8, Vec2::ZERO, |_| false);
        let now = area(&g);
        println!("从 {k} 拿 {was:.1} 变 {now:.1} 还拿着 {}", g.flying().is_some());
        assert!(g.flying().is_some() && now > was * 0.97, "从第 {k} 边拿起来扯破了：{was} 变 {now}");
    }
}
/// 真的用准星点着布按一下左键：站近站远、哪边走过去都拿得起来
#[test]
fn clicked_from_where_you_stand() {
    for k in 0..12 {
        let mut g = game("click");
        g.sim.arrive(vec3(784.0, 0.0, -302.0));
        let a = k as f32 * std::f32::consts::FRAC_PI_6;
        let at = vec2(784.0, -302.0) + vec2(a.sin(), a.cos()) * 3.6;
        g.me.pos = vec3(at.x, g.sim.ground(at.x, at.y) + 1.4, at.y);
        g.sim.run(1.0);
        let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == "great_kite" && g.sim.pos(*i).distance(g.me.pos) < 8.0).expect("石圈里没有风筝");
        let mid = g.sim.sail(p).iter().flatten().sum::<Vec3>() / (g.sim.sail(p).len() * 3) as f32;
        fly(&mut g, &Input::default(), 0.5, Vec2::ZERO, |_| false);
        for _ in 0..8 {
            g.aim_camera();
            let d = mid - if g.cam.third { g.cam.at } else { g.me.eye() };
            g.me.yaw = (-d.x).atan2(-d.z);
            g.me.pitch = d.y.atan2(vec2(d.x, d.z).length());
        }
        g.update(&Input { lmb: true, lmb_down: true, ..Default::default() }, DT);
        assert!(g.flying().is_some(), "第 {k} 处点着布拿不起来");
    }
}
