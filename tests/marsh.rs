//! 沼气：从泥里冒，没风就积着，风一吹就淡，水、土盖得住；点着了一团接一团烧过去。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
/// 沙漠里一片空地，离驿站的旧窑远远的，免得引着那里的木炭
const HERE: Vec3 = vec3(700.0, 0.0, -100.0);
/// 四米见方的一片冒泡的泥
const SRC: &str = "asset mire \"泥塘\" () { marsh_mud() anchor() for (x = [-2, 0]) for (y = [-2, 0]) translate([x, y, -0.3]) cube([2, 2, 0.33]); }";

/// 一片平地，中间是泥。lay 在放泥以前改地形
fn mire() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), SRC.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(HERE);
    s.sky.hold = true;
    let top = s.ground(HERE.x, HERE.z);
    for i in s.field.around(vec2(HERE.x, HERE.z), 14.0) {
        s.field.h[i] = top;
    }
    s.reshape(HERE.with_y(top), 1.0, 0.0);
    s.field.grass.fill(0.0);
    s.spawn_asset("mire", HERE.with_y(top), 0.0).unwrap();
    s
}
/// 刮着从西边来的风，过 secs 秒
fn go(s: &mut Sim, wind: f32, secs: f32) {
    for _ in 0..(secs * 60.0) as usize {
        s.field.wind = vec2(wind, 0.0);
        s.step();
    }
}
fn up(s: &Sim, h: f32) -> Vec3 {
    HERE.with_y(s.ground(HERE.x, HERE.z) + h)
}
fn thick(s: &Sim) -> f32 {
    s.fumes(HERE, 4.0)
}
/// 在 p 处点火，看它烧完：最长一步多少毫秒
fn light(s: &mut Sim, p: Vec3, wind: f32) -> f32 {
    let mut ms = 0.0f32;
    for k in 0..240 {
        s.field.wind = vec2(wind, 0.0);
        if k < 10 {
            s.tool_fire(p, DT);
        }
        let t = std::time::Instant::now();
        s.step();
        ms = ms.max(t.elapsed().as_secs_f32() * 1000.0);
    }
    ms
}
#[test]
fn wind_thins_it() {
    let at = |wind: f32| {
        let mut s = mire();
        go(&mut s, wind, 60.0);
        thick(&s)
    };
    let v = [0.0, 0.5, 1.2, 2.2, 5.0].map(at);
    eprintln!("风 0、0.5、1.2、2.2、5 米每秒，一片有多浓：{v:.2?}");
    assert!(v[0] > 0.9 && v[1] > 0.35 && v[2] < 0.25 && v[3] < 0.15 && v[4] < 0.1);
    assert!(v.is_sorted_by(|a, b| a >= b));
}
/// 上风头堆一道土坎，气就积起来；挖开一个口子就吹散了
#[test]
fn a_bank_holds_it() {
    let mut s = mire();
    let y = up(&s, 0.0).y;
    for i in s.field.around(vec2(HERE.x - 3.5, HERE.z), 6.0) {
        let p = s.field.pos(i);
        if (p.x - HERE.x + 3.5).abs() < 0.6 {
            s.field.h[i] = y + 1.4;
        }
    }
    s.reshape(vec3(HERE.x - 3.5, y, HERE.z), 1.0, 0.0);
    go(&mut s, 2.2, 60.0);
    let kept = thick(&s);
    for z in -6..=6 {
        s.reshape(vec3(HERE.x - 3.5, y, HERE.z + z as f32), 1.4, -1.4);
    }
    go(&mut s, 2.2, 30.0);
    let gone = thick(&s);
    eprintln!("风 2.2，坎后面 {kept:.2}，挖开半分钟后 {gone:.2}");
    assert!(kept > 0.35 && gone < 0.2);
}
#[test]
fn water_and_earth_stop_it() {
    for how in ["水", "土"] {
        let mut s = mire();
        go(&mut s, 0.0, 40.0);
        let was = thick(&s);
        let y = up(&s, 0.0).y;
        if how == "水" {
            s.reshape(HERE.with_y(y), 6.0, -0.4);
            for i in s.field.around(vec2(HERE.x, HERE.z), 4.0) {
                s.field.h[i] = y - 0.02;
            }
            for i in s.field.around(vec2(HERE.x, HERE.z), 9.0) {
                if s.field.pos(i).distance(vec2(HERE.x, HERE.z)) > 5.0 {
                    s.field.h[i] = y + 0.6;
                }
            }
            s.reshape(HERE.with_y(y), 1.0, 0.0);
            let pg = s.pg.clone();
            let w = pg.lib.find("water").unwrap();
            for x in -4..=4 {
                for z in -4..=4 {
                    s.field.add_liquid(&pg.lib, HERE + vec3(x as f32, y, z as f32), w, 200.0, 18.0);
                }
            }
        } else {
            s.reshape(HERE.with_y(y), 6.0, 0.9);
        }
        go(&mut s, 0.0, 90.0);
        let now = thick(&s);
        eprintln!("盖上{how}：{was:.2} -> {now:.2}");
        assert!(was > 0.9 && now < 0.2, "{how} {now}");
    }
}
/// 一团接一团烧过去，地上不留坑，躲远了没事；过一阵泥里又冒出来
#[test]
fn it_burns_in_a_row() {
    let mut s = mire();
    go(&mut s, 0.5, 60.0);
    let y = up(&s, 0.0).y;
    let was = thick(&s);
    let (near, far) = (HERE.with_y(y), (HERE + vec3(0.0, 0.0, 14.0)).with_y(y));
    let mut hot = [0.0f32; 2];
    let mut lit = 0;
    let p = up(&s, 0.4);
    let mut last = 0;
    for k in 0..240 {
        s.field.wind = vec2(0.5, 0.0);
        if k < 10 {
            s.tool_fire(p, DT);
        }
        s.step();
        let n = s.clouds.iter().filter(|c| c.age < 0.0).count();
        lit = lit.max(n);
        if n > 0 {
            last = k;
        }
        // 火团落在哪儿不一定，泥里前后左右各站一处量
        for (x, z) in [(0.0, 0.0), (1.2, 0.0), (-1.2, 0.0), (0.0, 1.2), (0.0, -1.2)] {
            hot[0] = hot[0].max(s.touch(near + vec3(x, 0.0, z), 1.75).heat);
        }
        hot[1] = hot[1].max(s.touch(far, 1.75).heat);
    }
    let left = thick(&s);
    eprintln!("{was:.2} 点着：烧了 {:.1} 秒，剩 {left:.2}；中间热 {:.0}，十四米外 {:.1}", last as f32 / 60.0, hot[0], hot[1]);
    assert!(s.happened.contains("burn_marsh_gas") && last > 40 && left < was * 0.5);
    assert!(hot[0] > 10.0 && hot[1] < 1.0);
    assert!((up(&s, 0.0).y - y).abs() < 0.02, "炸出坑了");
    go(&mut s, 0.5, 60.0);
    assert!(thick(&s) > was * 0.7);
}
/// 积得最满的时候点着，也不卡
#[test]
fn a_big_burst_is_quick() {
    // 别的程序抢着用机器时偶尔会慢，三回里看最顺的一回
    let ms = (0..3).map(|_| {
        let mut s = mire();
        go(&mut s, 0.0, 90.0);
        let p = up(&s, 0.4);
        light(&mut s, p, 0.0)
    });
    let ms = ms.fold(f32::MAX, f32::min);
    eprintln!("最长一步 {ms:.1} 毫秒");
    assert!(ms < 16.0);
}
