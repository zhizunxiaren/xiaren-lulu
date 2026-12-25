//! 新材料在岛上派上用场：蜡封的铁箱、引羊的糖、小满的羊奶酪。
//! 都没有单独写规则，全从成分推出来。
use engine::base::math::*;
use engine::world::heft::Heft;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
fn at(name: &str, x: f32, y: f32) -> Game {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-goods-{}-{name}.sav", std::process::id())).to_string_lossy().into();
    g.start_new();
    g.sim.sky.hold = true;
    g.sim.arrive(vec3(x, 0.0, -y));
    g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
    g.me.state = Default::default();
    g.sim.run(1.0);
    g
}
fn named(g: &Game, asset: &str) -> Vec<usize> {
    (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == asset && g.sim.pos(*i).distance(g.me.pos) < 12.0).collect()
}
fn made_of(g: &Game, asset: &str, mat: &str) -> Vec<usize> {
    named(g, asset).into_iter().filter(|i| g.sim.lib().get(g.sim.parts[*i].mat).name == mat).collect()
}
/// 箱盖：最高的那块铁
fn lid(g: &Game) -> usize {
    made_of(g, "sealed_box", "iron").into_iter().max_by(|a, b| g.sim.pos(*a).y.total_cmp(&g.sim.pos(*b).y)).unwrap()
}
/// 铁箱不动它就一直封着。沿着封口快快烤一圈，盖子就松，里头的吃的还在；烤个没完，吃的跟着化掉
#[test]
fn heat_opens_the_seal() {
    let mut whole = vec![];
    for long in [false, true] {
        let mut g = at(if long { "long" } else { "short" }, -12.0, 575.6);
        g.sim.run(20.0);
        let top = lid(&g);
        assert!(g.sim.is_fixed(top) && made_of(&g, "sealed_box", "wax").len() == 4, "没人碰就开了");
        let c = g.sim.pos(top);
        let mut took = 0.0;
        for k in 0..(40.0 / DT) as usize {
            let a = k as f32 * 0.05;
            let p = c + vec3(a.cos() * 0.36, -0.03, a.sin() * 0.26);
            g.sim.tool_fire(p, DT);
            g.sim.step();
            took = k as f32 * DT;
            if !long && !g.sim.is_fixed(lid(&g)) {
                break;
            }
        }
        g.sim.run(3.0);
        assert!(!g.sim.is_fixed(lid(&g)), "烤了 {took} 秒还封着");
        let food = (named(&g, "cheese_wheel").len(), named(&g, "chocolate_brick").len());
        eprintln!("烤 {took:.1} 秒，盖子 {:.0} 公斤 {:.0} ℃，剩下的吃的 {food:?}，铁刃 {}", g.sim.body_mass(lid(&g)), g.sim.parts[lid(&g)].t, named(&g, "iron_blade").len());
        assert!(named(&g, "iron_blade").len() == 1);
        whole.push((food.0 + food.1, took));
    }
    assert!(whole[0].0 == 3 && whole[0].1 < 8.0, "快快烤一圈，吃的也没了：{whole:?}");
    assert!(whole[1].0 < 3, "一直烤，里头的吃的居然没事：{whole:?}");
}
/// 随身的旧锤砸不开铁，敲得掉蜡
#[test]
fn hammer_chips_the_seal() {
    let mut g = at("chip", -12.0, 575.6);
    let old = Heft::HAMMER;
    let (iron, wax) = (lid(&g), made_of(&g, "sealed_box", "wax")[0]);
    let bite = |g: &mut Game, i: usize| {
        let p = g.sim.pos(i);
        g.sim.wield(&old, i, p, Vec3::X).bite
    };
    let (hard, soft) = (bite(&mut g, iron), bite(&mut g, wax));
    eprintln!("旧锤敲铁盖 {hard:.2}，敲蜡 {soft:.2}");
    assert!(soft > 0.9 && hard < 0.1);
    let mut n = 0;
    while let Some(i) = made_of(&g, "sealed_box", "wax").first().copied() {
        let p = g.sim.pos(i);
        g.sim.damage(i, 150.0, p);
        g.sim.run(0.2);
        n += 1;
        assert!(n < 40, "敲不掉");
    }
    g.sim.run(1.0);
    eprintln!("敲了 {n} 下");
    assert!(!g.sim.is_fixed(lid(&g)) && named(&g, "chocolate_brick").len() == 2 && named(&g, "cheese_wheel").len() == 1);
}
/// 架子上的奶酪摆得住，拿起来就能吃
#[test]
fn cheese_from_the_rack() {
    let mut g = at("rack", 43.8, -4.6);
    g.sim.run(20.0);
    let v = made_of(&g, "cheese_wheel", "cheese");
    assert!(v.len() == 2 && v.iter().all(|i| g.sim.pos(*i).y > g.sim.ground(42.6, 4.6) + 0.6), "奶酪没在架子上");
    let p = g.sim.pos(v[0]);
    g.take_hold(v[0], p, 0.9);
    g.update(&Input { take: true, ..Default::default() }, DT);
    assert!(g.me.fed > 60.0, "没吃成");
}
/// 羊认草料和糖，不认木头、石头和肉
#[test]
fn what_sheep_like() {
    let g = at("fodder", 0.0, 0.0);
    let likes = |m: &str| g.sim.lib().get(g.sim.lib().find(m).unwrap()).fodder();
    for m in ["straw", "leaf", "cut_reed", "sugar_lump"] {
        assert!(likes(m), "{m}");
    }
    for m in ["wood", "stone", "meat", "cheese", "wax", "rubber", "rope", "cloth", "charcoal", "chocolate"] {
        assert!(!likes(m), "{m}");
    }
}
