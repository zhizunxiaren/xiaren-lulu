//! 材料检查表：每种固体和液体，还有软绳软布，挨个试砸、火、水、寒气、电，每一格都要和表里写的一样。
//! 表同时写成 docs/材料表.md。改了表以后：LULU_TABLE=1 cargo test --release --test table
use engine::{base::math::*, content::matter::*, world::sim::*, world::soft::Knot};
use engine::content::geom::Shape;
use rapier3d::prelude::Pose;
use std::sync::Arc;
use Kind::*;

/// 材料表里手写的。化开的、烤干的由成分自动得来，在 stuff.rs 里查
fn own(m: &Material) -> bool {
    !m.name.contains('~')
}
const HOW: [&str; 5] = ["砸", "火", "水", "寒气", "电"];
/// 一格里应该发生的事
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// 几下就碎，分量不少
    Breaks,
    /// 一碰就散
    Scatters,
    /// 着火，自己接着烧
    Burns,
    Explodes,
    /// 浇了水化掉一部分
    Melts,
    /// 变成另一种材料
    Turns(&'static str),
    /// 只是变烫，没有别的变化
    Heats,
    Soaks,
    /// 泼完还是原样
    Sheds,
    Chills,
    /// 摸着触电
    Conducts,
    /// 什么也没发生
    Same,
}
type Row = (&'static str, [(Kind, &'static str); 5]);
#[rustfmt::skip]
const TABLE: &[Row] = &[
    ("wood", [(Breaks, "几下就劈开"), (Burns, "着火，烧成木炭"), (Soaks, "吸水，湿了点不着"), (Chills, "变冷"), (Same, "烫一下，点不着")]),
    ("leaf", [(Scatters, "一打就散"), (Burns, "一点就着，烧得很快"), (Soaks, "吸水"), (Chills, "变冷"), (Burns, "着火")]),
    ("straw", [(Breaks, "一下就散开"), (Burns, "一点就着"), (Soaks, "吸水"), (Chills, "变冷"), (Burns, "着火")]),
    ("cloth", [(Breaks, "裂开"), (Burns, "着火"), (Soaks, "吸很多水"), (Chills, "变冷"), (Burns, "着火")]),
    ("rope", [(Same, "成捆的很韧，砸不断"), (Burns, "着火"), (Soaks, "吸水"), (Chills, "变冷"), (Burns, "着火")]),
    ("stone", [(Breaks, "碎成几块"), (Heats, "烧红，不化"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("brick", [(Breaks, "碎成几块"), (Heats, "烧红，不化"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("fireclay", [(Breaks, "砸得重才裂成几块"), (Heats, "烧红，不化，也不裂"), (Sheds, "没变化"), (Chills, "变冷"), (Same, "没事")]),
    ("limestone", [(Breaks, "碎成几块"), (Turns("quicklime"), "烧透了变成生石灰"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("glass", [(Breaks, "一下就碎"), (Turns("molten_glass"), "先发红，再化成玻璃液"), (Sheds, "没变化；烧烫了再泼会炸裂"), (Chills, "变冷；烧烫了再冻会炸裂"), (Breaks, "击碎")]),
    ("ice", [(Breaks, "一下就碎"), (Turns("water"), "化成水"), (Melts, "化得更快"), (Chills, "冻得更硬，不化"), (Same, "化掉一点")]),
    ("iron", [(Same, "很结实，砸很多下才断"), (Heats, "整块慢慢变烫；一千五百度以上才化"), (Sheds, "没变化"), (Chills, "整块变冷"), (Conducts, "带电，摸着会触电")]),
    ("copper", [(Same, "很结实，砸很多下才断"), (Heats, "整块慢慢变烫"), (Sheds, "没变化"), (Chills, "整块变冷"), (Conducts, "带电，摸着会触电")]),
    ("charcoal", [(Same, "砸不散，还是一堆"), (Burns, "慢慢烧，很烫"), (Soaks, "吸水，烧着的会灭"), (Chills, "变冷，烧着的会灭"), (Same, "点不着")]),
    ("sulfur", [(Same, "砸不散，还是一堆"), (Burns, "着火，冒呛人的毒气"), (Sheds, "不吸水"), (Chills, "变冷"), (Same, "火星太小，点不着")]),
    ("white_lees", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水，化不开"), (Chills, "变冷"), (Same, "没事")]),
    ("blue_lees", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水，化不开"), (Chills, "变冷"), (Same, "没事")]),
    ("brown_lees", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水，化不开"), (Chills, "变冷"), (Same, "没事")]),
    ("black_lees", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水，化不开"), (Chills, "变冷"), (Same, "没事")]),
    ("saltpeter", [(Same, "砸不散，还是一堆"), (Heats, "变烫，自己不会着"), (Turns("niter_water"), "化进水里；水晾干、烧干了又析出来"), (Chills, "变冷"), (Same, "没事")]),
    ("gunpowder", [(Same, "砸不响"), (Explodes, "爆炸"), (Soaks, "吸水，湿了要先烤干才会炸"), (Chills, "变冷"), (Explodes, "爆炸")]),
    ("rust", [(Same, "砸不散，还是一堆"), (Heats, "变烫；配上铝粉或木炭能炼出铁"), (Soaks, "吸一点水"), (Chills, "变冷"), (Same, "没事")]),
    ("iron_filings", [(Same, "砸不散，还是一堆；磁铁一靠近就排成一串串"), (Burns, "细得烧得着，慢慢烧红"), (Sheds, "没变化"), (Chills, "变冷"), (Same, "没事")]),
    ("aluminum", [(Same, "砸不散，还是一堆"), (Heats, "发红；配上铁锈会剧烈燃烧"), (Sheds, "没变化"), (Chills, "变冷"), (Conducts, "带电，摸着会触电")]),
    ("quicklime", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Turns("slaked_lime"), "猛烈发热，变成熟石灰"), (Chills, "变冷"), (Same, "没事")]),
    ("slaked_lime", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水"), (Chills, "变冷"), (Same, "没事")]),
    ("sodium", [(Breaks, "很软，一下就断"), (Burns, "着火，留下盐渣"), (Turns("lye"), "猛烈反应，冒氢气，还会爆燃"), (Chills, "变冷"), (Conducts, "带电，摸着会触电")]),
    ("ash", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水"), (Chills, "变冷"), (Same, "没事")]),
    ("alumina", [(Breaks, "碎成几块"), (Heats, "烧红"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("salt", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Turns("brine"), "化进水里；水晾干、烧干了又析出来"), (Chills, "变冷"), (Same, "没事")]),
    ("water", [(Same, "没变化"), (Turns("steam"), "烧开，变成水汽"), (Same, "越来越多"), (Turns("ice"), "结冰，厚了能站人"), (Conducts, "落点附近的水里会触电，越远越弱")]),
    ("oil", [(Same, "没变化"), (Burns, "着火，火沿着油面蔓延"), (Same, "浮在一起；油着了火泼水浇不灭"), (Chills, "变冷，不冻"), (Burns, "着火")]),
    ("acid", [(Same, "没变化"), (Turns("steam"), "烧开，慢慢烧干"), (Same, "混在一起"), (Chills, "变冷，不冻"), (Conducts, "和水一样带电")]),
    ("molten_iron", [(Turns("iron"), "溅不起来，过一会儿自己冷成铁"), (Turns("iron"), "火不够烫，照样冷成铁"), (Turns("iron"), "变成铁，冒大量水汽"), (Turns("iron"), "很快变成铁"), (Conducts, "带电，靠近先被烫伤")]),
    ("lye", [(Same, "没变化"), (Turns("steam"), "烧开，慢慢烧干"), (Same, "混在一起"), (Chills, "变冷，不冻"), (Conducts, "和水一样带电")]),
    ("meat", [(Same, "砸不坏"), (Turns("roast"), "烤熟"), (Sheds, "没变化"), (Chills, "冻硬"), (Conducts, "汁水通电，摸着会触电")]),
    ("roast", [(Same, "砸不坏"), (Burns, "烤焦，再烤就着火"), (Sheds, "没变化"), (Chills, "变冷"), (Conducts, "汁水通电，摸着会触电")]),
    ("molten_glass", [(Turns("glass"), "溅不起来，过一会儿自己冷成玻璃"), (Turns("glass"), "多红热一会儿，最后还是变成玻璃"), (Turns("glass"), "变成玻璃"), (Turns("glass"), "很快变成玻璃"), (Turns("glass"), "没反应，过一会儿自己冷成玻璃")]),
    ("iron_ore", [(Breaks, "先碎成块，再敲成铁锈粉；石头的头敲不动它"), (Heats, "变烫；敲成粉配上木炭能炼出铁"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("sulfur_ore", [(Breaks, "先碎成块，再敲成硫磺粉"), (Burns, "着火，冒呛人的毒气"), (Sheds, "没变化"), (Chills, "变冷"), (Same, "火星太小，点不着")]),
    ("niter", [(Breaks, "先碎成块，再敲成硝石粉"), (Heats, "变烫，自己不会着"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("sand", [(Same, "砸不散，还是一堆"), (Heats, "烧红；火杖不够热，要在迎风的炉子里才化成玻璃液"), (Soaks, "吸水"), (Chills, "变冷"), (Same, "没事")]),
    ("marsh_mud", [(Breaks, "一下就散"), (Heats, "烤热；冒出来的沼气见火就爆燃"), (Soaks, "吸水；盖在水下就不冒气了"), (Chills, "冻住了不冒气"), (Same, "没事")]),
    ("cut_reed", [(Same, "砸不散，还是一堆"), (Burns, "着火；加水在锅里熬能出油"), (Soaks, "吸水"), (Chills, "变冷"), (Burns, "着火")]),
    ("reed_mash", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水"), (Chills, "变冷"), (Same, "没事")]),
    ("pulp", [(Same, "砸不散，还是一堆"), (Heats, "变烫"), (Soaks, "吸水"), (Chills, "变冷"), (Same, "没事")]),
    ("brine", [(Same, "没变化"), (Turns("steam"), "水汽跑掉，盐留下来"), (Same, "冲淡了"), (Same, "变冷，不冻"), (Conducts, "和水一样带电")]),
    ("niter_water", [(Same, "没变化"), (Turns("steam"), "水汽跑掉，硝石留下来"), (Same, "冲淡了"), (Same, "变冷，不冻"), (Conducts, "和水一样带电")]),
    ("lava", [(Same, "溅不起来，一直滚烫"), (Same, "本来就比火烫"), (Same, "面上结一层黑壳，厚了能站人，过几分钟又化开"), (Same, "几秒就结出能站人的黑壳，过几分钟又化开"), (Same, "没事，靠近先被烫伤")]),
    ("cheese", [(Breaks, "砸成几块"), (Turns("cheese~melt"), "先软，再化成一摊，凉了又凝住；接着烤就干成硬块，再烤着火"), (Sheds, "没变化"), (Chills, "冻硬，一敲就碎"), (Breaks, "打裂成两半，点不着")]),
    ("chocolate", [(Breaks, "掰成几块"), (Turns("chocolate~melt"), "手一热就化"), (Sheds, "没变化"), (Chills, "冻硬，一敲就碎"), (Same, "没事")]),
    ("wax", [(Breaks, "裂成几块"), (Turns("wax~melt"), "化成一摊，再烤那一摊着火"), (Sheds, "没变化"), (Chills, "冻硬，一敲就碎"), (Breaks, "打裂，化掉一点")]),
    ("bone", [(Breaks, "砸得重才裂"), (Burns, "先焦黑，小火，最后烧成发白发脆的一块"), (Sheds, "没变化"), (Chills, "变冷"), (Same, "没事")]),
    ("sugar_lump", [(Breaks, "一下就碎"), (Turns("sugar_lump~melt"), "化成焦黄的糖浆，凉了是琥珀色的硬糖；接着熬就焦成炭"), (Turns("sugar_lump~sol"), "化进水里，晾干了又析出来"), (Chills, "变冷"), (Same, "没事")]),
    ("soap", [(Breaks, "裂成几块"), (Burns, "先烤干，再着火"), (Turns("soap~sol"), "慢慢化进水里"), (Chills, "变冷"), (Same, "没事")]),
    ("plastic", [(Same, "很韧，砸不坏"), (Turns("plastic~melt"), "变软，化成一摊，凉了又凝住；再烤着火"), (Sheds, "不吸水"), (Chills, "变冷，冻透了发脆"), (Same, "不导电")]),
    ("rubber", [(Same, "软韧，砸不坏；冻透了一敲就碎"), (Burns, "点得着，火很旺"), (Sheds, "不吸水"), (Chills, "变冷"), (Same, "不导电，电不到人")]),
    ("milk", [(Same, "没变化"), (Turns("steam"), "烧开；煮干了剩一层奶皮"), (Same, "混在一起"), (Turns("milk~ice"), "零下一度就结冰，厚了能站人"), (Conducts, "和水一样带电")]),
    ("wine", [(Same, "没变化"), (Turns("steam"), "烧开，点不着"), (Same, "混在一起"), (Turns("wine~ice"), "零下十一度才结冰，厚了能站人"), (Conducts, "和水一样带电")]),
    ("petrol", [(Same, "没变化"), (Burns, "一点就着，烧得很旺"), (Same, "着了火泼水浇不灭"), (Same, "变冷，不冻；薄薄一层自己会跑光"), (Burns, "着火")]),
    ("black_magnet", [(Breaks, "碎成几块，每块还是磁铁"), (Heats, "变烫；过了三百一十度就没了磁性，凉了也不回来"), (Sheds, "没变化，照样吸铁"), (Chills, "变冷"), (Same, "没事")]),
    ("gum", [(Same, "软韧，砸不坏，弹得很高；冻透了不弹，一敲就碎"), (Burns, "点得着，火很旺"), (Sheds, "不吸水"), (Chills, "变冷"), (Same, "不导电，电不到人")]),
    ("hard_steel", [(Same, "很结实，砸很多下才断"), (Heats, "整块慢慢变烫；烧到七百多度磁铁就吸不动，凉了又吸得动"), (Sheds, "没变化"), (Chills, "整块变冷"), (Conducts, "带电，摸着会触电")]),
    ("earthenware", [(Breaks, "碎成几块"), (Heats, "烧红，不化"), (Soaks, "吸一点水；烧透了再泼会裂"), (Chills, "变冷，烧透了再冻会裂"), (Same, "没事")]),
    ("granite_rock", [(Breaks, "碎成几块"), (Heats, "烧红，不化"), (Sheds, "常温没变化，烧红了再泼会裂"), (Chills, "变冷，烧红了再冻会裂"), (Same, "没事")]),
    ("meal", [(Same, "砸不散，还是一堆"), (Burns, "堆着慢慢烧，扬在空中见火就炸"), (Soaks, "吸水"), (Chills, "变冷"), (Same, "没事")]),
    ("glue", [(Same, "很韧，砸不坏"), (Turns("glue~melt"), "九十度就软，再烤化成一摊"), (Sheds, "没变化"), (Chills, "变冷"), (Same, "没事")]),
];
/// 拴着的绳子和张开的布，和成捆的不一样
const SOFT: &[Row] = &[
    ("rope", [(Breaks, "一下砍断"), (Burns, "几秒就烧断，火沿着绳子走"), (Soaks, "吸水，湿了点不着"), (Chills, "变冷，烧着的会灭"), (Burns, "着火")]),
    ("cloth", [(Breaks, "破一个口子"), (Burns, "十来秒烧光，会点着撑它的细木杆"), (Soaks, "吸水，湿了点不着"), (Chills, "变冷，烧着的会灭"), (Burns, "着火")]),
];
const MIXED: &[(&str, &str)] = &[
    ("水 + 烧着的木头、干草、布、木炭", "浇灭"),
    ("寒气 + 烧着的干草、布、木炭", "冻灭；大块木头要多喷一会儿"),
    ("水 + 着火的油", "浇不灭，油浮在水上接着烧；用寒气能灭"),
    ("水 + 烧烫的玻璃", "炸裂。平时下雨、泼水没事"),
    ("湿火药 + 火", "先冒水汽，烤干以后才炸"),
    ("湿火药 + 电", "不响"),
    ("湿木头 + 电", "会导电"),
    ("石灰石、铁 + 酸液", "慢慢蚀穿，铁还会冒氢气，见火就爆"),
    ("铁锈 + 铝粉 + 火", "剧烈燃烧，流出铁水"),
    ("硝石 + 木炭 + 硫磺，放在一口锅里", "配成火药"),
];

fn program(kit: &str) -> Arc<engine::content::lang::Program> {
    let mut f = lulu::content::builtin();
    f.push(("测试.lulu".into(), kit.into()));
    Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0])))
}
fn world(pg: &Arc<engine::content::lang::Program>) -> Sim {
    let mut s = Sim::empty(pg.clone());
    s.field.grass.fill(0.0);
    s.sky.hold = true;
    s.field.wind = Vec2::ZERO;
    s.focus = vec3(3.0, 1.0, 3.0);
    s
}
fn kit(lib: &Matter) -> String {
    let solid = lib.mats.iter().filter(|m| own(m) && m.phase != Phase::Gas && m.phase != Phase::Liquid);
    let mut s: String = solid.map(|m| {
        let g = if m.phase == Phase::Powder { "cylinder(h = 0.26, r1 = 0.20, r2 = 0.04)" } else { "translate([-0.2, -0.2, 0]) cube([0.4, 0.4, 0.4])" };
        format!("asset t_{0} \"块\" () {{ {0}() {g}; }}\n", m.name)
    }).collect();
    s += r#"
asset t_pane "玻璃板" () { glass() translate([-0.2, -0.2, 0]) cube([0.4, 0.4, 0.05]); }
asset t_beam "绳架" () { iron() anchor() translate([-1, -0.05, 2]) cube([2, 0.1, 0.1]); }
asset t_sail "布架" () {
  iron() anchor() translate([-0.6, -0.05, 2]) cube([1.2, 0.1, 0.1]);
  cloth() translate([-0.5, 0, 2]) drape(u = [1, 0, 0], v = [0, 0, -1]);
}
"#;
    s
}
/// 世界里每种材料一共多少公斤：部件、地上的液体、冰面和气团
fn stock(s: &Sim) -> Vec<f32> {
    let area = engine::world::field::CELL.powi(2);
    let mut v = vec![0.0f32; s.lib().mats.len()];
    s.parts.iter().filter(|p| p.alive && p.mix.is_none()).for_each(|p| v[p.mat.0 as usize] += p.mass);
    // 只看脚边几米，免得海水的零头盖过小变化
    for c in s.field.around(Vec2::ZERO, 6.0) {
        for (k, l) in s.field.kinds.iter().zip(&s.field.liq) {
            v[k.0 as usize] += l[c] * area * s.lib().get(*k).density;
        }
        // 面上结的是哪种液体的冰，就算哪种冰
        if let Some(ice) = s.field.main_liquid(c).and_then(|m| s.lib().get(m).freezes) {
            v[ice.0 as usize] += s.field.ice[c] * area * s.lib().get(ice).density;
        }
    }
    s.clouds.iter().for_each(|c| v[c.mat.0 as usize] += c.kg);
    v
}
#[derive(Debug)]
struct Seen {
    hits: usize,
    pieces: usize,
    /// 原来的材料还剩几成
    left: f32,
    hot: f32,
    cold: f32,
    burnt: f32,
    boom: bool,
    wet: f32,
    shock: f32,
    made: Vec<String>,
}
/// 对着一块材料用一种手段，看半分钟里发生了什么
fn seen(pg: &Arc<engine::content::lang::Program>, name: &str, how: usize) -> Seen {
    let mut s = world(pg);
    let (g, id) = (s.ground(0.0, 0.0), pg.lib.find(name).unwrap());
    let m = pg.lib.get(id);
    let liquid = m.phase == Phase::Liquid;
    if liquid {
        let hot = m.freeze > 400.0;
        s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), id, 0.3 * m.density, if hot { m.freeze + 700.0 } else { 18.0 });
    } else {
        s.spawn_asset(&format!("t_{name}"), vec3(0.0, g, 0.0), 0.0).unwrap();
    }
    if name == "ice" && how != 1 {
        // 只看这一种手段的作用，不算它自己在暖和的地方化掉的
        s.field.air.fill(-1.0);
    }
    s.run(if liquid { 0.05 } else { 0.5 });
    let was = stock(&s);
    let mut o = Seen { hits: 0, pieces: 1, left: 1.0, hot: -99.0, cold: 9999.0, burnt: 0.0, boom: false, wet: 0.0, shock: 0.0, made: vec![] };
    let mut most = was.clone();
    for k in 0..1800 {
        let mine = |s: &Sim| (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == id).collect::<Vec<_>>();
        let v = mine(&s);
        let i = v.iter().copied().max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass));
        let p = i.map_or(vec3(0.0, g, 0.0), |i| s.pos(i));
        match how {
            0 if k % 30 == 0 && k < 600 && v.len() == 1 => {
                // 表里写的是铁头的锤子；随身的旧锤敲不动铜和铁矿
                s.wield(&engine::world::heft::Heft { hard: 1.0, ..engine::world::heft::Heft::HAMMER }, v[0], p + Vec3::Y * 0.1, -Vec3::Y);
                o.hits += 1;
            }
            1 if k < 600 => s.tool_fire(p, DT),
            2 if k < 300 => s.tool_water(p, -Vec3::Y, DT),
            3 if k < 600 => s.tool_cold(p, DT),
            4 if k == 0 => s.tool_zap(p + vec3(3.0, 1.0, 0.0), p, i),
            _ => {}
        }
        s.step();
        let v = mine(&s);
        o.pieces = o.pieces.max(v.len());
        for i in &v {
            let q = &s.parts[*i];
            (o.hot, o.cold, o.wet) = (o.hot.max(q.t), o.cold.min(q.t), o.wet.max(q.wet));
        }
        let c = s.field.cell(0.0, 0.0).unwrap();
        if liquid && s.field.slot(id).is_some_and(|l| s.field.liq[l][c] > 0.0005) {
            (o.hot, o.cold) = (o.hot.max(s.field.t[c]), o.cold.min(s.field.t[c]));
        }
        let lit = v.iter().any(|i| s.parts[*i].burning) || liquid && s.field.around(Vec2::ZERO, 3.0).into_iter().any(|c| s.field.fire[c] > 0.05);
        o.burnt += if lit { DT } else { 0.0 };
        // 头几步是电光本身打在人身上，之后还触电才算导电
        if (4..20).contains(&k) {
            let by = if liquid { vec3(0.5, g, 0.0) } else { vec3(p.x + 0.45, g, p.z) };
            o.shock = o.shock.max(s.touch(by, 1.7).shock);
        }
        if k % 15 == 0 {
            most.iter_mut().zip(stock(&s)).for_each(|(a, b)| *a = a.max(b));
        }
    }
    let now = stock(&s);
    o.left = now[id.0 as usize] / was[id.0 as usize];
    o.boom = s.happened.contains("boom");
    o.made = (0..was.len()).filter(|k| most[*k] > was[*k] + 0.3 && *k != id.0 as usize).map(|k| pg.lib.mats[k].name.clone()).collect();
    if s.happened.contains("steam") || liquid && how == 1 && o.left < 0.997 && o.hot > m.boil - 1.0 && o.burnt == 0.0 {
        o.made.push("steam".into());
    }
    o
}
fn fits(k: Kind, how: usize, o: &Seen) -> bool {
    let calm = !o.boom && o.burnt == 0.0;
    match k {
        Breaks => o.pieces > 1 && o.hits <= 5 && o.left > 0.97 && calm,
        Scatters => o.left < 0.05 && calm,
        Burns => o.burnt > 3.0 || o.burnt > 0.0 && o.left < 0.05 || o.left < 0.01 && !o.boom,
        Explodes => o.boom && o.left < 0.01,
        Turns(to) => o.made.iter().any(|m| m == to),
        Heats => o.hot > 150.0 && o.left > 0.97 && calm && o.pieces >= 1,
        Soaks => o.wet > 0.05 && o.left > 0.97 && calm,
        Sheds => o.wet == 0.0 && o.left > 0.9 && calm && o.pieces == 1 && o.hot < 30.0,
        Melts => o.wet == 0.0 && (0.05..0.85).contains(&o.left) && calm,
        Chills => o.cold < -30.0 && o.left > 0.97 && calm && o.pieces == 1,
        Conducts => o.shock > 0.5 && calm,
        // 摊开的水有一点会渗掉、晾干
        Same => o.pieces == 1 && o.left > 0.8 && calm && o.shock == 0.0 && (how != 0 || o.hits == 20 || o.hits == 0),
    }
}
#[test]
fn every_cell_is_as_written() {
    let bare = lulu::content::compile(&lulu::content::builtin()).unwrap();
    let pg = program(&kit(&bare.lib));
    let all: Vec<&str> = bare.lib.mats.iter().filter(|m| own(m) && m.phase != Phase::Gas).map(|m| m.name.as_str()).collect();
    for m in &all {
        assert_eq!(TABLE.iter().filter(|r| r.0 == *m).count(), 1, "{m} 还没有写进材料表");
    }
    assert_eq!(all.len(), TABLE.len(), "表里有不存在的材料");
    // 每一格各摆各的，分四份同时试
    let cells: Vec<_> = TABLE.iter().flat_map(|(m, row)| row.iter().enumerate().map(move |(how, (k, _))| (*m, how, *k))).collect();
    let bad: Vec<String> = std::thread::scope(|on| {
        let jobs: Vec<_> = (0..4)
            .map(|n| {
                let (cells, pg) = (&cells, &pg);
                on.spawn(move || {
                    let mine = cells.iter().skip(n).step_by(4);
                    mine.filter_map(|(m, how, k)| {
                        let o = seen(pg, m, *how);
                        (!fits(*k, *how, &o)).then(|| format!("{m} × {}：应该 {k:?}，实际 {o:?}", HOW[*how]))
                    })
                    .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{} 格对不上：\n{}", bad.len(), bad.join("\n"));
}
#[test]
fn soft_things_too() {
    let bare = lulu::content::compile(&lulu::content::builtin()).unwrap();
    let pg = program(&kit(&bare.lib));
    let mut bad = vec![];
    for (m, row) in SOFT {
        for (how, (k, _)) in row.iter().enumerate() {
            let mut s = world(&pg);
            let g = s.ground(0.0, 0.0);
            let rope = *m == "rope";
            s.spawn_asset(if rope { "t_beam" } else { "t_sail" }, vec3(0.0, g, 0.0), 0.0).unwrap();
            if rope {
                let i = s.parts.len() - 1;
                s.tie(Knot { part: Some(i), at: vec3(0.0, g + 2.0, 0.0) }, Knot { part: None, at: vec3(0.0, g, 0.6) }, 2.3).unwrap();
            }
            s.run(1.0);
            // 点数、破洞、最湿、最冷、最焦
            let look = |s: &Sim| {
                let v: Vec<_> = s.strands().iter().map(|r| (r.pts.clone(), r.t.clone(), r.wet.clone(), r.char.clone())).chain(s.sheets().iter().map(|c| (c.pts.clone(), c.t.clone(), c.wet.clone(), c.char.clone()))).collect();
                let most = |f: &dyn Fn(&(Vec<Vec3>, Vec<f32>, Vec<f32>, Vec<f32>)) -> f32| v.iter().map(f).fold(-999.0, f32::max);
                let top = |x: &[f32]| x.iter().copied().fold(-999.0, f32::max);
                let holes = s.sheets().iter().map(|c| c.gone.iter().filter(|g| **g).count()).sum::<usize>();
                (v.len(), holes, most(&|x| top(&x.2)), -most(&|x| -x.1.iter().copied().fold(999.0, f32::min)), most(&|x| top(&x.3)))
            };
            let (id, p) = if rope { (s.strands()[0].id, s.strands()[0].pts[8]) } else { let c = &s.sheets()[0]; (c.id, c.pts[c.pts.len() / 2]) };
            let (mut wet, mut cold, mut char, mut cut) = (0.0f32, 99.0f32, 0.0f32, false);
            for k in 0..900 {
                match how {
                    0 if k == 0 => cut = s.cut(id, p),
                    1 if k < 90 => s.tool_fire(p, DT),
                    2 if k < 180 => s.tool_water(p, -Vec3::Y, DT),
                    3 if k < 180 => s.tool_cold(p, DT),
                    4 if k == 0 => s.tool_zap(p + vec3(3.0, 1.0, 0.0), p, None),
                    _ => {}
                }
                s.step();
                let l = look(&s);
                (wet, cold, char) = (wet.max(l.2), cold.min(l.3), char.max(l.4));
            }
            let l = look(&s);
            let whole = l.0 == 1 && l.1 == 0;
            let ok = match k {
                Breaks => cut && !whole && char == 0.0,
                Burns => char > 0.5 && !whole,
                Soaks => wet > 0.3 && whole,
                Chills => cold < -10.0 && whole,
                _ => false,
            };
            if !ok {
                bad.push(format!("拴着的 {m} × {}：应该 {k:?}，实际 剩 {} 块，破 {} 格，湿 {wet:.2}，冷 {cold:.0}，焦 {char:.2}", HOW[how], l.0, l.1));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// 两样东西碰到一起
#[test]
fn pairs_work_as_written() {
    let bare = lulu::content::compile(&lulu::content::builtin()).unwrap();
    let pg = program(&kit(&bare.lib));
    let set = |n: &str| {
        let mut s = world(&pg);
        let g = s.ground(0.0, 0.0);
        s.spawn_asset(&format!("t_{n}"), vec3(0.0, g, 0.0), 0.0).unwrap();
        s.run(0.3);
        let i = s.parts.len() - 1;
        (s, i)
    };
    let hold = |s: &mut Sim, i: usize, secs: f32, tool: usize| {
        for _ in 0..(secs * 60.0) as usize {
            let p = s.pos(i);
            match tool {
                1 => s.tool_fire(p, DT),
                2 => s.tool_water(p, -Vec3::Y, DT),
                _ => s.tool_cold(p, DT),
            }
            s.step();
        }
    };
    // 水和寒气灭火，过一会儿也不会自己又着起来
    for (n, tool, secs) in [("wood", 2, 3.0), ("straw", 2, 3.0), ("cloth", 2, 3.0), ("charcoal", 2, 3.0), ("straw", 3, 3.0), ("cloth", 3, 3.0), ("charcoal", 3, 3.0), ("wood", 3, 9.0)] {
        let (mut s, i) = set(n);
        hold(&mut s, i, 4.0, 1);
        s.run(1.0);
        assert!(s.parts[i].burning, "{n} 没点着");
        hold(&mut s, i, secs, tool);
        s.run(10.0);
        assert!(!s.parts[i].burning && s.parts[i].alive, "{n} 用{}灭不掉，{:.0} 度", HOW[tool], s.parts[i].t);
    }
    // 油火泼水浇不灭，寒气能灭
    for (tool, out) in [(2, false), (3, true)] {
        let mut s = world(&pg);
        let g = s.ground(0.0, 0.0);
        s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), pg.lib.find("oil").unwrap(), 90.0, 18.0);
        s.run(0.2);
        s.tool_zap(vec3(3.0, g + 1.0, 0.0), vec3(0.0, g, 0.0), None);
        s.run(1.5);
        let lit = |s: &Sim| s.field.around(Vec2::ZERO, 1.0).into_iter().filter(|c| s.field.fire[*c] > 0.05).count();
        assert!(lit(&s) > 5, "电没点着油");
        for _ in 0..240 {
            let p = vec3(0.0, g, 0.0);
            if tool == 2 { s.tool_water(p, -Vec3::Y, DT) } else { s.tool_cold(p, DT) }
            s.step();
        }
        assert_eq!(lit(&s) == 0, out, "{} 之后还有 {} 格着着", HOW[tool], lit(&s));
    }
    // 湿火药：电打不响，烤干才炸；下雨也一样会湿
    let (mut s, i) = set("gunpowder");
    hold(&mut s, i, 3.0, 2);
    let p = s.pos(i);
    s.tool_zap(p + vec3(3.0, 1.0, 0.0), p, Some(i));
    s.run(1.0);
    assert!(s.parts[i].alive, "湿火药被电响了");
    let mut t = 0.0;
    while s.parts[i].alive && t < 30.0 {
        hold(&mut s, i, 0.1, 1);
        t += 0.1;
    }
    eprintln!("湿火药烤了 {t:.1} 秒才炸");
    assert!((3.0..20.0).contains(&t));
    // 烧烫的玻璃遇冷炸裂，凉的没事
    for (secs, tool, cracks) in [(4.0, 2, true), (4.0, 3, true), (0.0, 2, false)] {
        let (mut s, i) = set("pane");
        hold(&mut s, i, secs, 1);
        hold(&mut s, i, 0.5, tool);
        assert_eq!(!s.parts[i].alive, cracks, "玻璃 {:.0} 度", s.parts[i].t);
    }
    // 湿木头导电，干的不导
    for (wet, live) in [(4.0, true), (0.0, false)] {
        let (mut s, i) = set("wood");
        hold(&mut s, i, wet, 2);
        let p = s.pos(i);
        s.tool_zap(p + vec3(3.0, 1.0, 0.0), p, Some(i));
        s.run(0.2);
        assert_eq!(s.touch(vec3(p.x + 0.45, s.ground(p.x, p.z), p.z), 1.7).shock > 0.5, live);
    }
    // 水面带电：近处疼，远处没事，一会儿就过去；自己站在水里放电也挨到
    let mut s = world(&pg);
    let deep = |s: &Sim, c: usize| s.field.around(s.field.pos(c), 3.0).into_iter().all(|d| s.field.depth(d) > 0.1);
    let c = s.field.around(Vec2::ZERO, 45.0).into_iter().find(|c| s.field.depth(*c) > 0.15 && deep(&s, *c)).unwrap();
    let p = s.field.pos(c);
    let up = s.field.h[c] + s.field.depth(c);
    s.tool_zap(vec3(p.x + 1.5, up + 1.2, p.y), vec3(p.x, up, p.y), None);
    s.run(0.1);
    let feel = |s: &Sim, d: f32| s.touch(vec3(p.x + d, s.ground(p.x + d, p.y), p.y), 1.7).shock;
    let v: Vec<f32> = [0.5, 1.5, 2.8, 7.0].map(|d| feel(&s, d)).to_vec();
    eprintln!("水面带电，离落点 0.5、1.5、2.8、7 米：{v:?}");
    assert!(v[0] > v[1] && v[1] > v[2] && v[1] > 0.5 && v[3] == 0.0);
    s.run(1.0);
    assert_eq!(feel(&s, 0.5), 0.0);
    // 冰：暖和的地方慢慢化，冷的地方不化
    let (mut s, i) = set("ice");
    s.run(120.0);
    let (left, all) = (s.parts[i].mass, s.parts[i].mass0);
    eprintln!("冰块在 18 度里两分钟：{all:.1} -> {left:.1} 公斤");
    assert!(left < all * 0.8 && left > all * 0.1);
}
/// 会互相撞的材料：成块的固体，布和草叶不算
fn firm(lib: &Matter) -> Vec<MatId> {
    (0..lib.mats.len() as u16).map(MatId).filter(|m| { let m = lib.get(*m); own(m) && m.phase == Phase::Solid && !m.soft && m.tough > 0.0 && !["rope", "straw", "cloth"].contains(&m.name.as_str()) }).collect()
}
/// 两块一样大的迎面撞上，返回各自掉了几成耐久
fn crash(pg: &Arc<engine::content::lang::Program>, a: MatId, b: MatId, speed: f32) -> [f32; 2] {
    let mut s = world(pg);
    // 刚摆好的世界头一会儿不算撞击
    s.run(0.8);
    let he = Vec3::splat(0.1);
    let mut make = |m: MatId, x: f32| {
        let at = Pose::from_translation(vec3(x, 30.0, 0.0));
        s.spawn_piece(m, Shape::Box, he, at, pg.lib.get(m).density * 0.008, vec3(-x.signum() * speed / 2.0, 0.0, 0.0), if pg.lib.get(m).name == "ice" { -4.0 } else { 18.0 })
    };
    let v = [make(a, -0.25), make(b, 0.25)];
    for _ in 0..30 {
        s.step();
    }
    v.map(|i| { let p = &s.parts[i]; if p.alive { (1.0 - p.hp / p.hp0).clamp(0.0, 0.99) } else { 1.0 } })
}
/// 每两种固体对撞一遍。规律只有一条，新加的材料自动算进来：
/// 软的伤不了比自己硬得多的；一样的两块伤得一样；脆的（玻璃、冰）谁都磕得裂
fn crashes(pg: &Arc<engine::content::lang::Program>) -> String {
    let lib = &pg.lib;
    let mats = firm(lib);
    let name = |m: MatId| lib.get(m).title.clone();
    let mut d = format!("\n## 两块撞到一起\n\n一样大的两块（20 厘米见方）以每秒 {CRASH:.0} 米对撞，左边那块怎么样。规律只有一条：比对方软得多就伤不了对方，谁脆谁先裂；数值都来自材料表的密度、硬度和韧性。\n\n| 左边 \\ 撞上 | {} |\n| --- |{}\n", mats.iter().map(|m| name(*m)).collect::<Vec<_>>().join(" | "), " --- |".repeat(mats.len()));
    for a in &mats {
        let mut row = vec![];
        for b in &mats {
            let (x, y) = (lib.get(*a), lib.get(*b));
            let [lost, other] = crash(pg, *a, *b, CRASH);
            if y.hard < x.hard * 0.6 && x.tough >= 15.0 {
                assert!(lost == 0.0, "{} 比 {} 硬得多，却伤了 {lost}", x.title, y.title);
            }
            if a == b {
                assert!((lost - other).abs() < 0.05, "一样的 {}，一边伤 {lost} 一边伤 {other}", x.title);
            }
            row.push(if lost >= 1.0 { "碎" } else if lost > 0.0 { "伤" } else { "没事" });
        }
        d += &format!("| {} | {} |\n", name(*a), row.join(" | "));
    }
    d
}
const CRASH: f32 = 15.0;
/// 表写成文件，给人看的和检查的是同一份
#[test]
fn doc_is_up_to_date() {
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let lib = &pg.lib;
    let mut d = String::from("# 材料表\n\n每种材料碰到五种手段会怎样。每一格都有自动检查：真的在游戏里砸一遍、烧一遍、泼一遍、冻一遍、电一遍，结果和这里写的不一样就不能交付。\n\n这份文件由 `tests/table.rs` 生成，要改请改那里。\n");
    let mut part = |title: &str, rows: Vec<(String, &[(Kind, &str); 5])>| {
        d += &format!("\n## {title}\n\n| 材料 | {} |\n| --- |{}\n", HOW.join(" | "), " --- |".repeat(5));
        for (n, r) in rows {
            d += &format!("| {n} | {} |\n", r.iter().map(|c| c.1).collect::<Vec<_>>().join(" | "));
        }
    };
    let of = |f: &dyn Fn(&Material) -> bool| TABLE.iter().filter(|r| f(lib.get(lib.find(r.0).unwrap()))).map(|r| (lib.get(lib.find(r.0).unwrap()).title.clone(), &r.1)).collect::<Vec<_>>();
    part("固体", of(&|m| m.phase != Phase::Powder && m.phase != Phase::Liquid));
    part("粉末", of(&|m| m.phase == Phase::Powder));
    part("液体", of(&|m| m.phase == Phase::Liquid));
    part("拴着的绳子和张开的布", SOFT.iter().map(|r| (if r.0 == "rope" { "绳子" } else { "布" }.to_string(), &r.1)).collect());
    d += "\n## 碰到一起\n\n| 搭配 | 结果 |\n| --- | --- |\n";
    MIXED.iter().for_each(|(a, b)| d += &format!("| {a} | {b} |\n"));
    d += &crashes(&pg);
    d += "\n## 和真实世界不一样的地方\n\n- 石头和砖烧红了也不会化成岩浆。\n- 铝粉单独烧只发红，不会自己着，要配上铁锈才行。\n- 粉末堆砸不散，也不会被风吹走。\n- 木头、石头碎到很小以后，再受力就成了木屑和灰，不再留在地上。\n";
    let path = "docs/材料表.md";
    if std::env::var("LULU_TABLE").is_ok() {
        std::fs::write(path, &d).unwrap();
    }
    assert!(std::fs::read_to_string(path).unwrap_or_default() == d, "{path} 过时了，运行：LULU_TABLE=1 cargo test --release --test table");
}
