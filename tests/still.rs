//! 地表只算会变的格子，结果必须和每格都算一遍完全一样。没人碰的地方不会自己变，玩久了要记的东西不会越来越多。
use engine::{base::math::*, world::sim::*, world::store::{world as store, Bin}};
use std::sync::Arc;

#[test]
fn skipping_still_cells_changes_nothing() {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(vec3(-26.0, 0.0, 25.0));
    s.run(1.0);
    let c = vec3(-20.0, s.ground(-20.0, 18.0) + 0.5, 18.0);
    for k in 0..60 {
        let q = c + vec3((k % 8) as f32, 0.0, (k / 8) as f32);
        (0..8).for_each(|_| s.tool_fire(q, 0.1));
    }
    let lib = s.lib();
    let (mut a, mut b) = (s.field.clone(), s.field.clone());
    let (mut ra, mut rb) = (s.rng.clone(), s.rng.clone());
    let start = a.t.clone();
    // 依次：草烧起来、泼一大片水让它流、上冻、化冻、暴雨
    for k in 0..500 {
        for f in [&mut a, &mut b] {
            match k {
                100 => {
                    let i = f.cell(c.x, c.z).unwrap();
                    (0..12).for_each(|d| f.liq[0][i + d] += 0.6);
                    f.wake(i);
                }
                200 => {
                    f.air.fill(-25.0);
                    f.wake_all();
                }
                300 => {
                    f.air.fill(30.0);
                    f.wake_all();
                }
                400 => f.rain = 1.0,
                _ => {}
            }
        }
        a.step(lib, 4.0 / 60.0, &mut ra);
        b.step_every(lib, 4.0 / 60.0, &mut rb);
        for (name, x, y) in [("温度", &a.t[..], &b.t[..]), ("冰", &a.ice[..], &b.ice[..]), ("草", &a.grass[..], &b.grass[..]), ("湿", &a.damp[..], &b.damp[..]), ("火", &a.fire[..], &b.fire[..]), ("水", &a.liq[0][..], &b.liq[0][..])] {
            let bad = (0..x.len()).find(|i| x[*i].to_bits() != y[*i].to_bits());
            assert!(bad.is_none(), "第 {k} 步，{name} 在第 {} 格不一样", bad.unwrap());
        }
        assert!(a.awake == b.awake, "第 {k} 步，醒着的区块不一样");
    }
    assert!(a.t != start && a.fire.iter().zip(&s.field.fire).any(|(x, y)| x != y), "什么都没发生，等于没查");
}

fn isle() -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.sky.hold = true;
    s
}
fn go(s: &mut Sim, x: f32, y: f32) {
    s.arrive(vec3(x, 0.0, -y));
}
fn save(s: &mut Sim) -> Vec<u8> {
    let mut b = Bin::writer();
    store(&mut b, s, true);
    b.d
}
/// 各种地貌里站十秒：草木都立着，水也不往低处漏。以前雾沼的蒲棒一放出来就掉，湖水一直往海里流，走一趟存档就多一兆
#[test]
fn wild_places_keep_still() {
    let bad: Vec<String> = std::thread::scope(|t| {
        let v: Vec<_> = [("雾沼", -496.0, 202.0), ("雾沼西", -620.0, 200.0), ("林子", -160.0, 462.0), ("雪山", -195.0, 760.0), ("赤砂", 660.0, 60.0), ("烬山", 540.0, -470.0)]
            .map(|(name, x, y)| t.spawn(move || {
                let mut s = isle();
                go(&mut s, x, y);
                s.run(10.0);
                let (things, cells) = s.touched();
                (things > 3 || cells > 250).then(|| format!("{name}：{things} 样东西、{cells} 格地表自己变了"))
            }))
            .into_iter()
            .collect();
        v.into_iter().filter_map(|h| h.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{bad:#?}");
}
/// 几个地方来回跑，物体名单和存档都不会一直变长
#[test]
fn going_round_and_round_does_not_pile_up() {
    let mut s = isle();
    let mut seen = vec![];
    for _ in 0..4 {
        for (x, y) in [(60.0, 384.0), (-160.0, 462.0), (-496.0, 202.0), (0.0, 0.0)] {
            go(&mut s, x, y);
            s.run(1.0);
        }
        seen.push((s.ents.len(), s.parts.len(), save(&mut s).len()));
    }
    let (a, b) = (seen[1], seen[3]);
    assert!(b.0 <= a.0 + 5 && b.1 <= a.1 + 20 && b.2 <= a.2 + 3000, "物体、部件、存档字节越来越多：{seen:?}");
}
/// 留到后台写的和当场写的一字不差，读回来再存也一样
#[test]
fn saved_later_is_saved_the_same() {
    let mut s = isle();
    go(&mut s, 60.0, 384.0);
    s.run(1.0);
    let p = vec3(66.0, s.ground(66.0, -390.0), -390.0);
    for k in 0..40 {
        let q = p + vec3((k % 7) as f32, 0.2, (k / 7) as f32);
        (0..8).for_each(|_| s.tool_fire(q, 0.1));
        s.tool_water(q + vec3(-12.0, 1.0, 0.0), Vec3::NEG_Y, 0.1);
        s.tool_cold(q + vec3(-12.0, 0.0, 0.0), 0.1);
        s.step();
    }
    s.reshape(p, 2.0, -0.6);
    s.run(1.0);
    // 走远了，刚才那片收起来
    go(&mut s, -160.0, 462.0);
    s.run(1.0);
    assert!(s.touched().1 > 100, "没有变过的地表，什么也没试到");
    let now = save(&mut s);
    let mut b = Bin::draft();
    store(&mut b, &mut s, true);
    let later = std::thread::spawn(move || b.finish()).join().unwrap();
    assert!(now == later, "后台写的和当场写的不一样");
    let mut t = isle();
    let mut r = Bin::reader(now.clone());
    store(&mut r, &mut t, true);
    assert!(!r.bad && !r.more(), "读不回来");
    assert!(t.touched() == s.touched(), "读回来变过的地方多了或少了：{:?} {:?}", s.touched(), t.touched());
    // 走回去看，每一格都和没存过一模一样
    for w in [&mut s, &mut t] {
        go(w, 60.0, 384.0);
    }
    let all = |s: &Sim| {
        let f = &s.field;
        [&f.h, &f.t, &f.ice, &f.grass, &f.damp, &f.fire, &f.soot].into_iter().map(|v| &v[..]).chain(f.liq.iter().map(|v| &v[..])).map(|v| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    let (a, b) = (all(&s), all(&t));
    for k in 0..a.len() {
        assert!(a[k] == b[k], "读回来以后第 {k} 层地表不一样");
    }
}
