//! 地表只算会变的格子，结果必须和每格都算一遍完全一样。
use engine::{base::math::*, world::sim::*};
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
        for (name, x, y) in [("温度", &a.t, &b.t), ("冰", &a.ice, &b.ice), ("草", &a.grass, &b.grass), ("湿", &a.damp, &b.damp), ("火", &a.fire, &b.fire), ("水", &a.liq[0], &b.liq[0])] {
            let bad = (0..x.len()).find(|i| x[*i].to_bits() != y[*i].to_bits());
            assert!(bad.is_none(), "第 {k} 步，{name} 在第 {} 格不一样", bad.unwrap());
        }
        assert!(a.awake == b.awake, "第 {k} 步，醒着的区块不一样");
    }
    assert!(a.t != start && a.fire.iter().zip(&s.field.fire).any(|(x, y)| x != y), "什么都没发生，等于没查");
}
