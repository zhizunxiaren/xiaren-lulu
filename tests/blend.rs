//! 化开的几样东西流到一处：混得开的凝成一整块，混不开的分层；混合物的性质由成分推。
//! 考的是规律，所以好几样都不是游戏里的材料。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;
use engine::world::stream::renew::{fits, Draft};
use lulu::{people::People, save, story::Story, wild::Wild};

const STUFF: &str = r#"
material tin "锡块" { density = 7300; tough = 300; hard = 0.1; break = ductile; look = metal; metal = 1; melt = 232; active = 0.14; share = 59.3; grip = 145; ohm = 0.11; }
material cu "紫铜" { density = 8900; tough = 700; hard = 0.35; break = ductile; look = metal; metal = 1; melt = 1085; active = -0.34; share = 31.8; grip = 79; ohm = 0.017; }
material lard "猪油" { density = 900; tough = 20; hard = 0.02; fat = 1; soften = 28; melt = 40; }
"#;
/// 挖个浅坑，把化开的几样各 kg 公斤倒在 at 处，凉 secs 秒
fn pour(pg: &Arc<Program>, mix: &[(&str, f32, f32)], t: f32, secs: f32) -> Sim {
    let mut s = world(pg);
    let g = s.ground(0.0, 0.0);
    s.reshape(vec3(0.0, g, 0.0), 1.2, -0.15);
    for (n, kg, x) in mix {
        let m = pg.lib.find(n).unwrap_or_else(|| panic!("没有 {n}"));
        s.field.add_liquid(&pg.lib, vec3(*x, g, 0.0), m, *kg, t);
    }
    let mut bad = vec![];
    work(&mut s, None, secs, &mut bad, |_, _| ());
    assert!(bad.is_empty(), "{bad:?}");
    s
}
/// 除了坑外那片水，一共多少公斤
fn poured(s: &Sim) -> f32 {
    total(s) - stock(s)[s.lib().find("water").unwrap().0 as usize]
}
/// 地上的块：什么材料，多少公斤
fn lumps(s: &Sim) -> Vec<(Material, f32)> {
    let mut v: Vec<_> = s.parts.iter().filter(|p| p.alive).map(|p| (s.lib().get(p.mat).clone(), p.mass)).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v
}
fn total(s: &Sim) -> f32 {
    stock(s).iter().sum()
}
fn tell(s: &Sim) -> String {
    let left: Vec<String> = stock(s).iter().enumerate().filter(|x| *x.1 > 1e-3).map(|(k, x)| format!("{} {x:.2}", s.lib().mats[k].name)).collect();
    left.join("，")
}
/// 几块东西互相穿着多少：叠着的体积比最小那块的体积
fn overlap(s: &Sim, v: &[usize]) -> f32 {
    let step = 0.02;
    let (mut both, mut each) = (0, vec![0; v.len()]);
    let (lo, hi) = v.iter().map(|i| s.part_aabb(*i)).fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
    let n = ((hi - lo) / step).ceil();
    for k in 0..(n.x * n.y * n.z) as usize {
        let (x, y) = (k % n.x as usize, k / n.x as usize);
        let p = lo + (vec3(x as f32, (y % n.y as usize) as f32, (y / n.y as usize) as f32) + 0.5) * step;
        let inside: Vec<usize> = (0..v.len()).filter(|a| {
            s.parts[v[*a]].lump.as_ref().unwrap().holds(s.pose(v[*a]).inverse().transform_point(p))
        }).collect();
        inside.iter().for_each(|a| each[*a] += 1);
        both += (inside.len() > 1) as i32;
    }
    both as f32 / each.into_iter().min().unwrap().max(1) as f32
}
/// 混合物里某样原料占几成
fn part(s: &Sim, m: &Material, n: &str) -> f32 {
    let id = s.lib().find(n).unwrap();
    m.blend.iter().filter(|x| x.0 == id).map(|x| x.1).sum()
}
/// 奶酪和巧克力一起化开，凝成一整块：成分、颜色、化点都在两样当中，还能吃；分量一两不少
#[test]
fn cheese_and_chocolate_become_one() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("cheese~melt", 6.0, 0.0), ("chocolate~melt", 6.0, 0.0)], 95.0, 200.0);
    let v = lumps(&s);
    eprintln!("{}", tell(&s));
    assert!((poured(&s) - 12.0).abs() < 0.05, "{}", tell(&s));
    let (m, kg) = &v[0];
    assert!(v.len() == 1 && *kg > 11.9 && m.blended() && !m.veined, "{}", tell(&s));
    assert!((part(&s, m, "cheese") - 0.5).abs() < 0.07 && (part(&s, m, "chocolate") - 0.5).abs() < 0.07);
    let (a, b) = (pg.lib.get(pg.lib.find("cheese").unwrap()), pg.lib.get(pg.lib.find("chocolate").unwrap()));
    let between = |x: f32, p: f32, q: f32| x > p.min(q) && x < p.max(q);
    assert!(between(m.melt, a.melt, b.melt) && between(m.density, a.density, b.density) && (0..3).all(|i| between(m.color[i], a.color[i], b.color[i])));
    assert!((m.made.fat - (a.made.fat + b.made.fat) / 2.0).abs() < 0.03 && m.food() > 1000.0);
    // 再推下去的样子也都有：化开、烤干、着火
    let find = |t: &str| s.lib().find(&format!("{}{t}", m.name));
    assert!(m.melts == find("~melt") && m.melts.is_some() && find("~dry").is_some() && s.lib().burns(find("~dry").unwrap()).is_some());
}
/// 用火把两块挨着的烤化，再等它凉：和玩的时候一样
#[test]
fn melted_side_by_side_under_a_flame() {
    let pg = compile(STUFF.into());
    let mut s = world(&pg);
    let g = s.ground(0.0, 0.0);
    s.reshape(vec3(0.0, g, 0.0), 1.0, -0.12);
    for (n, x) in [("cheese", -0.11), ("chocolate", 0.11)] {
        let m = pg.lib.get(pg.lib.find(n).unwrap()).clone();
        s.spawn_piece(pg.lib.find(n).unwrap(), Shape::Box, Vec3::splat(0.1), Pose::from_translation(vec3(x, s.ground(0.0, 0.0) + 0.105, 0.0)), m.density * 0.008, Vec3::ZERO, 18.0);
    }
    let was = total(&s);
    let mut bad = vec![];
    let mut k = 0;
    work(&mut s, None, 50.0, &mut bad, |s, _| {
        k += 1;
        // 两块都化光就把火拿开
        let live = s.parts.iter().position(|p| p.alive && p.mass > 0.5);
        if let Some(i) = live.filter(|_| k < 2400) {
            let at = s.pos(i);
            s.tool_fire(at, DT);
        }
    });
    work(&mut s, None, 200.0, &mut bad, |_, _| ());
    eprintln!("{was:.1}：{}；{:?}", tell(&s), s.happened);
    let v = lumps(&s);
    assert!(bad.is_empty() && v[0].0.blended() && v[0].1 > 0.7 * v.iter().map(|x| x.1).sum::<f32>(), "{}", tell(&s));
}
/// 蜡和奶酪混得开（蛋白把油和水拉在一起），但掺了蜡就不能吃了
#[test]
fn wax_spoils_the_cheese() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("cheese~melt", 6.0, 0.0), ("wax~melt", 3.0, 0.0)], 110.0, 200.0);
    let v = lumps(&s);
    assert!(v[0].0.blended() && v[0].1 > 8.5 && v[0].0.food() == 0.0, "{}", tell(&s));
}
/// 铜和锡熔成青铜：化点在当中，比铜和锡都硬，还导电
#[test]
fn copper_and_tin_make_bronze() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("cu~melt", 70.0, 0.0), ("tin~melt", 10.0, 0.0)], 1500.0, 240.0);
    let v = lumps(&s);
    let m = &v[0].0;
    eprintln!("{} {} {:.0} 度 硬 {:.2}", m.name, m.title, m.melt, m.hard);
    assert!(v[0].1 > 79.0 && m.blended() && m.conducts && m.hard > 0.35 && (900.0..1050.0).contains(&m.melt), "{}", tell(&s));
}
/// 油脂和水、金属和油脂都混不开：各是各的，也不穿在一起
#[test]
fn unlike_things_stay_apart() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("lard~melt", 5.0, 0.0), ("water", 60.0, 0.0)], 45.0, 200.0);
    assert!(s.lib().blends().count() == 0 && stock(&s)[pg.lib.find("lard").unwrap().0 as usize] > 4.5, "{}", tell(&s));
    let s = pour(&pg, &[("lard~melt", 8.0, 0.0), ("sugar_lump~melt", 12.0, 0.0)], 190.0, 260.0);
    eprintln!("{}", tell(&s));
    assert!(s.lib().blends().count() == 0, "{}", tell(&s));
    let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mass > 1.0).collect();
    let kinds: std::collections::BTreeSet<MatId> = v.iter().map(|i| s.parts[*i].mat).collect();
    assert!(kinds.len() == 2, "{}", tell(&s));
    // 谁也不穿进谁里头：一根根竖线往下探，猪油的底不低于糖的顶
    let sunk = overlap(&s, &v);
    assert!(sunk < 0.1, "叠了 {sunk:.2}");
}
/// 三样一起：奶酪、巧克力、蜡，还是一整块，三样都记着
#[test]
fn three_at_once() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("cheese~melt", 6.0, 0.0), ("chocolate~melt", 3.0, 0.0), ("lard~melt", 3.0, 0.0)], 110.0, 220.0);
    let v = lumps(&s);
    assert!(v[0].1 > 11.8 && v[0].0.blend.len() == 3 && (poured(&s) - 12.0).abs() < 0.05, "{}", tell(&s));
}
/// 刚碰上就凉了的，没混匀，留着花纹；烫的时候久了就看不出来
#[test]
fn half_mixed_leaves_veins() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("cheese~melt", 5.0, 0.0), ("chocolate~melt", 5.0, 0.0)], 60.0, 160.0);
    let v = lumps(&s);
    eprintln!("{}", tell(&s));
    assert!(v[0].0.veined && v[0].0.title.contains("花纹"), "{}", tell(&s));
}
/// 凝好的再烤化，还是那种混合物；再添一样，照原料重新算
#[test]
fn it_melts_and_mixes_again() {
    let pg = compile(STUFF.into());
    let s = pour(&pg, &[("cheese~melt", 6.0, 0.0), ("chocolate~melt", 6.0, 0.0)], 95.0, 200.0);
    let one = lumps(&s)[0].0.clone();
    let pg = s.pg.clone();
    let melt = format!("{}~melt", one.name);
    let s = pour(&pg, &[(&melt, 8.0, 0.0)], 95.0, 200.0);
    assert!(lumps(&s)[0].0.name == one.name && s.lib().mats.len() == pg.lib.mats.len());
    let s = pour(&pg, &[(&melt, 8.0, 0.0), ("chocolate~melt", 8.0, 0.0)], 95.0, 220.0);
    let m = lumps(&s)[0].0.clone();
    assert!((part(&s, &m, "chocolate") - 0.75).abs() < 0.07 && m.blend.len() == 2, "{}", tell(&s));
}
/// 锅里走同一条规则
#[test]
fn the_same_in_a_pot() {
    let pg = compile(STUFF.into());
    let mut s = world(&pg);
    s.spawn_asset("cauldron", vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
    s.run(1.0);
    let i = (0..s.parts.len()).find(|i| s.parts[*i].mix.is_some()).unwrap();
    let id = |n: &str| pg.lib.find(n).unwrap();
    s.parts[i].mix.as_mut().unwrap().items = vec![(id("cheese~melt"), 3.0), (id("chocolate~melt"), 3.0)];
    s.parts[i].t = 90.0;
    s.run(300.0);
    let x = s.parts[i].mix.as_ref().unwrap();
    let list: Vec<_> = x.items.iter().map(|q| (s.lib().get(q.0).name.clone(), q.1)).collect();
    assert!((x.mass() - 6.0).abs() < 0.01 && x.items.iter().any(|q| s.lib().get(q.0).blended() && q.1 > 5.9), "{list:?} {} 度", s.parts[i].t);
}
/// 软了的两块压在一起，粘成一件；凉的不粘
#[test]
fn soft_lumps_cling() {
    let pg = compile(STUFF.into());
    for (t, one) in [(33.0, true), (18.0, false)] {
        let mut s = world(&pg);
        let g = s.ground(0.0, 0.0);
        let id = pg.lib.find("chocolate").unwrap();
        for y in [0.1, 0.3] {
            s.spawn_piece(id, Shape::Box, Vec3::splat(0.1), Pose::from_translation(vec3(0.0, g + y + 0.002, 0.0)), 10.0, Vec3::ZERO, t);
        }
        s.run(1.5);
        let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].alive).collect();
        assert_eq!(s.parts[v[0]].body == s.parts[v[1]].body, one, "{t} 度");
    }
}
/// 存了再读、走远了再回来，混合物都还是它；老存档没有混合物，照旧
#[test]
fn blends_live_through_a_save() {
    let pg = compile(STUFF.into());
    let mut s = Sim::vacant(pg.clone(), "island");
    s.arrive(vec3(0.0, 1.0, 0.0));
    s.sky.hold = true;
    let g = s.ground(0.0, 0.0);
    s.reshape(vec3(0.0, g, 0.0), 1.2, -0.15);
    for n in ["cheese~melt", "chocolate~melt"] {
        s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), pg.lib.find(n).unwrap(), 6.0, 95.0);
    }
    s.run(200.0);
    let name = lumps(&s).into_iter().find(|x| x.0.blended()).unwrap().0.name;
    let m = s.lib().find(&format!("{name}~melt")).unwrap();
    let (g, lib) = (s.ground(3.0, 3.0), s.pg.clone());
    s.reshape(vec3(3.0, g, 3.0), 1.2, -0.2);
    s.field.add_liquid(&lib.lib, vec3(3.0, g, 3.0), m, 5.0, 90.0);
    let of = |s: &Sim, n: &str| s.lib().find(n).map_or(0.0, |m| stock(s)[m.0 as usize]);
    let both = [name.clone(), format!("{name}~melt")];
    let was = both.each_ref().map(|n| of(&s, n));
    let same = |s: &Sim, why: &str| both.iter().zip(was).for_each(|(n, w)| assert!(w > 4.0 && (of(s, n) - w).abs() < 0.02, "{why}：{n} {w} {}", of(s, n)));
    // 地上的一块、坑里的一滩，走远了再回来
    let home = vec3(0.0, 1.0, 0.0);
    let mut pl = save::Player { pos: home, ..Default::default() };
    let i = s.parts.iter().position(|p| p.alive && s.lib().get(p.mat).blended()).unwrap();
    let copy = s.spawn_piece(s.parts[i].mat, Shape::Box, Vec3::splat(0.05), Pose::from_translation(vec3(-3.0, g + 0.5, 0.0)), 1.0, Vec3::ZERO, 18.0);
    pl.bag.items.push(s.pocket(copy).ok().unwrap());
    s.arrive(vec3(0.0, 0.0, 400.0));
    s.arrive(home);
    same(&s, "走远再回来");
    // 存了，读进一份从没熔过这东西的新开的游戏
    let (mut pp, mut wd, mut st) = (People::new(&mut s), Wild::new(&s), Story::new(false));
    s.arrive(vec3(0.0, 0.0, 400.0));
    let d = save::pack(&mut s, &mut pp, &mut wd, &mut st, &mut pl);
    let (mut r, _, _, _, pl) = save::unpack(pg.clone(), d).unwrap_or_else(|e| panic!("{e}"));
    r.arrive(home);
    same(&r, "读档以后");
    let p = pl.bag.items.into_iter().next().unwrap();
    assert_eq!(r.lib().get(p.mat).name, name);
    // 玩到一半换内容，也还在
    let fresh = compile(STUFF.replace("hard = 0.35", "hard = 0.36"));
    assert!(fits(&r.pg, &fresh, "island").is_empty());
    let mut d = Draft::new(fresh, r.base());
    r.renew(&mut d);
    same(&r, "换内容以后");
    r.run(5.0);
}
/// 做满了就用最像的一种，不会没完没了
#[test]
fn there_is_a_limit() {
    let pg = compile(STUFF.into());
    let mut s = world(&pg);
    let names: Vec<&str> = "cheese chocolate lard wax butter bacon honey rubber".split(' ').filter(|n| pg.lib.find(n).is_some()).collect();
    let mut all = vec![];
    for a in &names {
        for b in names.iter().filter(|b| *a < **b) {
            for k in 1..8 {
                all.push(format!("blend:{a}*{k}+{b}*{}", 8 - k));
            }
        }
    }
    assert!(all.len() > 60, "{names:?}");
    let t = std::time::Instant::now();
    s.learn(all.iter().take(48).map(|n| n.as_str()));
    eprintln!("四十八种 {:.1} 毫秒", t.elapsed().as_secs_f32() * 1e3);
    let g = s.ground(0.0, 0.0);
    s.reshape(vec3(0.0, g, 0.0), 1.2, -0.15);
    let (pg, was) = (s.pg.clone(), s.lib().mats.len());
    for n in ["cheese~melt", "cu~melt", "chocolate~melt"].iter().filter(|n| !n.starts_with("cu")) {
        s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), pg.lib.find(n).unwrap(), 5.0, 95.0);
    }
    s.run(200.0);
    assert!(s.lib().mats.len() == was && lumps(&s)[0].0.blended(), "{}", tell(&s));
}
/// 现做一种不能打乱原来的材料，也不能慢；做多了有上限
#[test]
fn new_blends_do_not_disturb_the_table() {
    let pg = compile(STUFF.into());
    let mut s = world(&pg);
    let t = std::time::Instant::now();
    s.learn(["blend:cheese*4+chocolate*4", "marble:cheese*4+chocolate*4", "blend:没有的*4+cheese*4"].into_iter());
    eprintln!("做两种 {:.1} 毫秒，原来 {} 种", t.elapsed().as_secs_f32() * 1e3, pg.lib.mats.len());
    assert!(s.lib().blends().count() == 2);
    for (a, b) in pg.lib.mats.iter().zip(&s.lib().mats) {
        assert!(a == b, "{} 变了", a.name);
    }
    for (k, r) in &pg.lib.pair {
        let now = &s.lib().reactions[s.lib().pair[k]];
        assert_eq!(now.name, pg.lib.reactions[*r].name);
    }
}
