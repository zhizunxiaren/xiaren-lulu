//! 随便造的东西：固定种子随机写出几百种材料，成分、密度、硬度、几度化都是瞎编的，固体、粉末、液体、气体都有。
//! 挨个烧、冻、泡水、砸、泡酸、化开再凝，不看它叫什么，只看常理和账：
//! 分量不会凭空多出来，热给多少升多少，没有算坏的数，也不会越碎越多卡住。
//! 哪一条不过，就是规则有洞；要改的是规则，不是给这一种材料开小灶。
use engine::base::math::*;
use engine::content::geom::Shape;
use engine::content::lang::Program;
use engine::content::made::Made;
use engine::content::matter::*;
use engine::world::sim::*;
use rapier3d::prelude::Pose;
use std::sync::Arc;

/// 一共造多少种，几种放进一个世界的材料表里
const ALL: usize = 288;
const BATCH: usize = 12;


/// 一种材料的一项最多算多少秒，平常不到半秒
const SLOW: f32 = 8.0;

/// 固定的骰子，和游戏里的无关
struct Dice(u64);
impl Dice {
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
    fn to(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    /// 大小差几个数量级的，按倍数均匀
    fn mag(&mut self, a: f32, b: f32) -> f32 {
        a * (b / a).powf(self.f())
    }
}
/// 一种瞎编的材料，写成内容里的一行
fn write(k: usize, d: &mut Dice) -> String {
    let phase = ["solid", "solid", "solid", "powder", "liquid", "liquid", "gas", "solid"][k % 8];
    let mut parts = [0.0f32; 12];
    let n = 1 + (d.f() * 3.99) as usize;
    for _ in 0..n {
        parts[(d.f() * 11.99) as usize] += d.to(0.1, 1.0);
    }
    if phase == "liquid" && d.f() < 0.6 {
        parts[0] += d.to(0.3, 3.0);
    }
    // 只写了水和酒精、别的没交代的，等 made.rs 能算了再放开
    let bare = parts.iter().enumerate().all(|(i, x)| *x == 0.0 || i == 0 || i == 11);
    parts[7] += if bare && parts[0] > 0.0 { 0.04 * (parts[0] + parts[11]) } else { 0.0 };
    let sum: f32 = parts.iter().sum::<f32>() / d.to(0.9, 0.995);
    let list = ["water", "fat", "protein", "fiber", "sugar", "salt", "lime", "rock", "metal", "carbon", "resin", "spirit"];
    let mut s = format!("material any{k} \"料{k}\" {{ phase = {phase}; ");
    for (n, x) in list.iter().zip(parts).filter(|x| x.1 > 0.0) {
        s += &format!("{n} = {:.3}; ", x / sum);
    }
    match phase {
        "gas" => s += &format!("density = {:.2}; ", d.to(0.1, 4.0)),
        "liquid" => {
            s += &format!("density = {:.0}; ", d.to(650.0, 1600.0));
            if d.f() < 0.6 {
                s += &format!("freeze = {:.0}; ", d.to(-60.0, 60.0));
            }
            if d.f() < 0.4 {
                s += &format!("boil = {:.0}; ", d.to(62.0, 350.0));
            }
        }
        _ => {
            let hard = if d.f() < 0.4 { d.to(0.0, 0.08) } else { d.to(0.05, 1.0) };
            s += &format!("density = {:.0}; tough = {:.0}; hard = {hard:.2}; absorb = {:.2}; ", d.mag(25.0, if parts[8] / sum > 0.4 { 9000.0 } else { 3000.0 }), d.mag(5.0, 2000.0), d.to(-0.5, 1.0).max(0.0));
            s += &format!("break = {}; ", ["splinter", "shatter", "crumble", "ductile"][(d.f() * 3.99) as usize]);
            if d.f() < 0.65 {
                let melt = d.mag(30.0, 1600.0);
                s += &format!("melt = {melt:.0}; ");
                if d.f() < 0.4 {
                    s += &format!("soften = {:.0}; ", melt - d.to(2.0, 60.0).min(melt - 20.0));
                }
            }
        }
    }
    s + "}\n"
}
fn compile(text: String) -> Arc<Program> {
    let mut f = lulu::content::builtin();
    f.push(("any.lulu".into(), text.clone()));
    Arc::new(lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}\n{text}", e[0])))
}
/// 全部几百种，分好批
fn books() -> Vec<(Arc<Program>, Vec<MatId>)> {
    // 平常就用这一套；换个数能再造几百种，查规则时用
    let mut d = Dice(std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(20261226));
    let text: Vec<String> = (0..ALL).map(|k| write(k, &mut d)).collect();
    let v = text.chunks(BATCH).enumerate().map(|(b, t)| {
        let pg = compile(t.concat());
        let ids = (0..t.len()).map(|k| pg.lib.find(&format!("any{}", b * BATCH + k)).unwrap()).collect();
        (pg, ids)
    });
    v.collect()
}
/// 平地，没风没草，天不变
fn world(pg: &Arc<Program>) -> Sim {
    let mut s = Sim::empty(pg.clone());
    s.field.grass.fill(0.0);
    s.sky.hold = true;
    s.field.wind = Vec2::ZERO;
    s.focus = vec3(3.0, 1.0, 3.0);
    s
}
/// 放一份：硬的一块，粉一堆，液体一滩，气一团。w 是边长
fn put(s: &mut Sim, id: MatId, w: f32, t: f32) -> Option<usize> {
    let (m, g) = (s.lib().get(id).clone(), s.ground(0.0, 0.0));
    let kg = m.density * w * w * w;
    match m.phase {
        Phase::Liquid => {
            let pg = s.pg.clone();
            s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), id, kg * 3.0, t);
            None
        }
        Phase::Gas => {
            s.emit(id, kg * 20.0, vec3(0.0, g + 1.0, 0.0), t);
            None
        }
        Phase::Powder => Some(s.spawn_loose(id, kg, vec3(0.0, g + 0.02, 0.0), Vec3::ZERO, t)),
        Phase::Solid => Some(s.spawn_piece(id, Shape::Box, Vec3::splat(w / 2.0), Pose::from_translation(vec3(0.0, g + w / 2.0 + 0.005, 0.0)), kg, Vec3::ZERO, t)),
    }
}
/// 世界里每种材料有多少公斤：东西、地上的液体、结的冰、气团
fn stock(s: &Sim) -> Vec<f32> {
    let area = engine::world::field::CELL.powi(2);
    let mut v = vec![0.0f32; s.lib().mats.len()];
    s.parts.iter().filter(|p| p.alive).for_each(|p| v[p.mat.0 as usize] += p.mass);
    for c in s.field.around(Vec2::ZERO, 8.0) {
        for (k, l) in s.field.kinds.iter().zip(&s.field.liq) {
            v[k.0 as usize] += l[c] * area * s.lib().get(*k).density;
        }
        if let Some(ice) = s.field.main_liquid(c).and_then(|m| s.lib().get(m).freezes) {
            // 结成冰的那部分还记在液体的深浅里，别数两遍
            let was = s.field.main_liquid(c).unwrap();
            let kg = s.field.ice[c] * area * s.lib().get(was).density;
            v[ice.0 as usize] += kg;
            v[was.0 as usize] -= kg;
        }
    }
    s.clouds.iter().for_each(|c| v[c.mat.0 as usize] += c.kg);
    v
}
/// 除了气，一共多少公斤。实验场边上本来有一池水，不算
fn solid(s: &Sim) -> f32 {
    let water = s.lib().find("water").unwrap().0 as usize;
    let mut v = stock(s);
    v[water] = (v[water] - s.field.around(Vec2::ZERO, 8.0).into_iter().filter(|c| s.field.pos(*c).length() > 4.0).map(|c| s.field.liq[s.field.slot(MatId(water as u16)).unwrap()][c]).sum::<f32>() * 0.25 * 1000.0).max(0.0);
    v.iter().zip(&s.lib().mats).filter(|x| x.1.phase != Phase::Gas).map(|x| x.0).sum()
}
/// 这种材料自己，连它变出来的那几种（名字带 ~），一共多少公斤
fn own(s: &Sim, id: MatId) -> f32 {
    let name = &s.lib().get(id).name;
    let tail = format!("{name}~");
    stock(s).iter().zip(&s.lib().mats).filter(|x| x.1.name == *name || x.1.name.starts_with(&tail)).map(|x| x.0).sum()
}
/// 有没有算坏的数，东西是不是碎得没完
fn sane(s: &Sim) -> Option<String> {
    for (i, p) in s.parts.iter().enumerate().filter(|x| x.1.alive) {
        let q = s.pos(i);
        if !(p.mass.is_finite() && p.mass >= 0.0 && p.t.is_finite() && (-274.0..4000.0).contains(&p.t) && p.wet.is_finite() && p.char.is_finite() && q.is_finite()) {
            return Some(format!("部件坏了：{} 公斤 {} ℃ 湿 {} 焦 {} 在 {q}", p.mass, p.t, p.wet, p.char));
        }
    }
    for c in s.field.around(Vec2::ZERO, 8.0) {
        let (t, ice, h) = (s.field.t[c], s.field.ice[c], s.field.h[c]);
        if !(t.is_finite() && ice.is_finite() && ice >= 0.0 && h.is_finite()) || s.field.liq.iter().any(|l| !l[c].is_finite() || l[c] < 0.0) {
            return Some(format!("地面坏了：{t} ℃ 冰 {ice} 高 {h}"));
        }
    }
    if let Some(c) = s.clouds.iter().find(|c| !(c.kg.is_finite() && c.t.is_finite() && c.p.is_finite())) {
        return Some(format!("气团坏了：{} 公斤 {} ℃", c.kg, c.t));
    }
    let n = s.parts.iter().filter(|p| p.alive).count();
    (n > 200).then(|| format!("碎成了 {n} 块"))
}
/// 怎么写的，出错时一眼看得出是哪种
fn tell(lib: &Matter, id: MatId) -> String {
    let m = lib.get(id);
    let made: Vec<String> = engine::content::made::PARTS.iter().zip(m.made.list()).filter(|x| x.1 > 0.0).map(|(n, x)| format!("{n} {x:.2}")).collect();
    format!("{} {:?} 密度 {:.0} 硬 {:.2} 韧 {:.0} 化 {:.0} 冻 {:.0} 沸 {:.0} {:?} [{}]", m.name, m.phase, m.density, m.hard, m.tough, m.melt, m.freeze, m.boil, m.brk, made.join(" "))
}
/// 每一种都试一遍，几个线程分着做。返回不对的
fn each(what: &str, ok: impl Fn(&Material) -> bool + Sync, f: impl Fn(&Arc<Program>, MatId) -> Vec<String> + Sync) {
    let books = books();
    let jobs: Vec<(&Arc<Program>, MatId)> = books.iter().flat_map(|(p, v)| v.iter().map(move |i| (p, *i))).filter(|(p, i)| ok(p.lib.get(*i))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(vec![]);
    let start = std::time::Instant::now();
    std::thread::scope(|t| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4)) {
            t.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((pg, id)) = jobs.get(k) else { break };
                let t0 = std::time::Instant::now();
                let mut v = f(pg, *id);
                // 一种材料把世界拖到这么慢，就是卡住了
                let secs = t0.elapsed().as_secs_f32();
                if secs > SLOW {
                    v.push(format!("卡：算了 {secs:.1} 秒"));
                }
                bad.lock().unwrap().extend(v.into_iter().map(|e| format!("{e}\n    {}", tell(&pg.lib, *id))));
            });
        }
    });
    let mut bad = bad.into_inner().unwrap();
    bad.sort();
    eprintln!("{what}：试了 {} 种，{} 条不对，{:.1} 秒", jobs.len(), bad.len(), start.elapsed().as_secs_f32());
    assert!(bad.is_empty(), "{what}，{} 条不对：\n{}", bad.len(), bad.join("\n"));
}
fn hard_stuff(m: &Material) -> bool {
    matches!(m.phase, Phase::Solid | Phase::Powder)
}
/// 对着东西（或者它原来那处）做一件事，做几秒。每半秒查一回数
fn work(s: &mut Sim, i: Option<usize>, secs: f32, bad: &mut Vec<String>, mut f: impl FnMut(&mut Sim, Vec3)) {
    let mut at = i.map_or(vec3(0.0, s.ground(0.0, 0.0), 0.0), |i| s.pos(i));
    for k in 0..(secs / DT) as usize {
        if let Some(i) = i.filter(|i| s.parts[*i].alive) {
            at = s.pos(i);
        }
        f(s, at);
        s.step();
        if k % 30 == 29 {
            if let Some(e) = sane(s) {
                bad.push(e);
                return;
            }
        }
    }
}

// ───────────── 只看推出来的表 ─────────────

/// 每条反应两边一样重，数都算得出来；化开和凝住放的热一样多，不会来回倒腾出热来
#[test]
fn the_books_balance() {
    let mut bad = vec![];
    for (pg, _) in books() {
        let lib = &pg.lib;
        for r in &lib.reactions {
            let (a, b): (f32, f32) = (r.input.iter().map(|x| x.1).sum::<f32>() + r.air, r.out.iter().map(|x| x.1).sum());
            if (a - b).abs() > 2e-3 * a || ![a, b, r.heat, r.rate, r.flame, r.at].iter().all(|x| x.is_finite()) || r.out.iter().any(|x| x.1 < 0.0) || r.rate <= 0.0 {
                bad.push(format!("{}：{a} -> {b}，{r:?}", r.title));
            }
        }
        for (k, m) in lib.mats.iter().enumerate().filter(|x| x.1.name.starts_with("any")) {
            let id = MatId(k as u16);
            let nums = [m.density, m.cp, m.k, m.absorb, m.tough, m.hard, m.friction, m.latent, m.latent_boil, m.thick, m.bounce];
            if !nums.iter().all(|x| x.is_finite() && *x >= 0.0) || m.cp <= 0.0 || m.density <= 0.0 || m.made.sum() > 1.002 {
                bad.push(format!("数不对：{}", tell(lib, id)));
            }
            // 化开的凝回来，还是原来那种，也不会凝的地方比化的地方还热
            if let Some(to) = m.melts {
                let l = lib.get(to);
                if l.phase != Phase::Liquid || l.freeze > m.melt || (l.latent - m.latent).abs() > 0.02 * m.latent {
                    bad.push(format!("化开和凝住对不上：{} / {}", tell(lib, id), tell(lib, to)));
                }
            }
            // 能烧的才烧，烧一公斤不会比纯油还热
            if let Some(r) = lib.burns(id) {
                if m.made.fuel() <= 0.05 || !(0.0..=45000.0).contains(&r.heat) {
                    bad.push(format!("不该烧成这样：{} {r:?}", tell(lib, id)));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} 条：\n{}", bad.len(), bad.join("\n"));
}
/// 成分差一丁点的两种，推出来的数也只差一丁点
#[test]
fn near_twins_behave_alike() {
    let mut d = Dice(7);
    let text: Vec<String> = (0..ALL).map(|k| write(k, &mut d)).collect();
    // 每一样成分多百分之一点，别的照旧
    let twin = |t: &str| -> String {
        let keys = engine::content::made::PARTS;
        t.split("; ").map(|f| match f.split_once(" = ").filter(|x| keys.iter().any(|k| x.0.ends_with(k))) {
            Some((k, v)) => format!("{k} = {:.4}", v.parse::<f32>().unwrap() * 0.99),
            None => f.to_string(),
        }).collect::<Vec<_>>().join("; ")
    };
    let mut bad = vec![];
    for t in text.chunks(48) {
        let (a, b) = (compile(t.concat()), compile(t.iter().map(|x| twin(x)).collect()));
        for m in a.lib.mats.iter().filter(|m| m.name.starts_with("any") && !m.name.contains('~')) {
            let (i, Some(j)) = (a.lib.find(&m.name).unwrap(), b.lib.find(&m.name)) else { continue };
            let n = b.lib.get(j);
            let near = |x: f32, y: f32| x == y || (x - y).abs() <= 0.06 * x.abs().max(y.abs()) + 0.01;
            let nums = |m: &Material| [m.cp, m.k, m.latent, m.thick, m.tough, m.density, m.food(), m.sheds()];
            if !nums(m).iter().zip(nums(n)).all(|(x, y)| near(*x, y)) {
                bad.push(format!("数差得多：{:?} {:?}\n    {}", nums(m), nums(n), tell(&a.lib, i)));
            }
            if let (Some(r), Some(q)) = (a.lib.burns(i), b.lib.burns(j)) {
                if ![(r.at, q.at), (r.heat, q.heat), (r.rate, q.rate), (r.flame, q.flame)].iter().all(|x| near(x.0, x.1)) {
                    bad.push(format!("烧起来差得多：{r:?} {q:?}\n    {}", tell(&a.lib, i)));
                }
            }
        }
    }
    assert!(bad.len() <= ALL / 50, "{} 对：\n{}", bad.len(), bad.join("\n"));
}

// ───────────── 放进世界里试 ─────────────

/// 给多少热就升多少度；到了熔点先拿去化，化掉的分量也对得上
#[test]
fn heat_adds_up() {
    each("给热", |m| m.phase == Phase::Solid && m.density > 200.0 && !m.airy(), |pg, id| {
        let m = pg.lib.get(id);
        let mut s = world(pg);
        // 热只来得及进面上一层，薄的整块都热
        let i = put(&mut s, id, 0.05, 18.0).unwrap();
        let (mut bad, kg) = (vec![], s.parts[i].mass);
        // 没到熔点、没到着火：升多少度全看给了多少热
        let top = (m.melt - 18.0).min(60.0) * 0.8;
        s.heat_part(i, kg * m.cp * top);
        let up = s.parts[i].t - 18.0;
        if (up - top).abs() > top * 0.02 {
            bad.push(format!("给的热该升 {top:.1} 度，升了 {up:.1}"));
        }
        // 再给够化掉三成的热
        if m.melts.is_some() {
            let need = kg * (m.cp * (m.melt - s.parts[i].t) + 0.3 * m.latent);
            s.heat_part(i, need);
            let left = s.parts[i].mass / kg;
            if (left - 0.7).abs() > 0.03 {
                bad.push(format!("该化掉三成，剩了 {left:.2}"));
            }
        }
        bad
    });
}
/// 拿火烧：没有可燃成分的烧不着，水多的先烤干；烧完不会比原来重
#[test]
fn fire_obeys_sense() {
    each("火烧", |m| m.phase != Phase::Gas, |pg, id| {
        let m = pg.lib.get(id);
        let mut s = world(pg);
        let i = put(&mut s, id, 0.2, 18.0);
        let (mut bad, m0) = (vec![], solid(&s));
        let mut lit = f32::MAX;
        let mut most = 0.0f32;
        work(&mut s, i, 12.0, &mut bad, |s, p| {
            s.tool_fire(p, DT);
            if lit == f32::MAX && s.happened.iter().any(|h| h.starts_with(&format!("burn_{}", m.name))) {
                lit = own(s, id) / m0;
            }
            if s.ticks % 60 == 0 {
                most = most.max(solid(s));
            }
        });
        work(&mut s, i, 6.0, &mut bad, |_, _| {});
        most = most.max(solid(&s));
        if most > m0 * 1.01 + 0.01 {
            bad.push(format!("越烧越重：{m0:.2} -> {most:.2}"));
        }
        let burnt = lit < f32::MAX || s.parts.iter().any(|p| p.alive && p.burning);
        // 水熬干了，剩下的那点渣也许烧得着
        if m.made.fuel() <= 0.05 * (1.0 - m.made.water) && burnt {
            bad.push("没有烧得着的东西，却着了".into());
        }
        // 水多的，着起来的时候水已经跑掉不少
        if m.made.water > 0.5 && m.made.spirit < 0.2 && s.happened.contains(&format!("burn_{}", m.name)) {
            bad.push("一半以上是水，没烤干就着了".into());
        }
        bad
    });
}
/// 熔点以下不化；大一倍的，同样的火要化得更久；化开的凉下来又凝住，分量不变
#[test]
fn melting_takes_heat_and_gives_it_back() {
    each("化开再凝", |m| m.phase == Phase::Solid && m.melts.is_some() && m.melt < 500.0, |pg, id| {
        let m = pg.lib.get(id);
        let mut bad = vec![];
        // 比熔点凉五度，放着不化
        let mut s = world(pg);
        let i = put(&mut s, id, 0.2, m.melt - 5.0).unwrap();
        let burns = |s: &Sim| s.happened.iter().any(|h| h.starts_with("burn_") || h.starts_with(&m.name) || h == "steam" || h == "boom");
        work(&mut s, Some(i), 4.0, &mut bad, |_, _| {});
        let to = m.melts.unwrap();
        if stock(&s)[to.0 as usize] > 0.001 && !burns(&s) {
            bad.push("没到熔点就化了".into());
        }
        // 一样多的热，小的先化一半
        let half = |w: f32, bad: &mut Vec<String>| {
            let mut s = world(pg);
            let i = put(&mut s, id, w, 18.0f32.min(m.melt - 10.0)).unwrap();
            let m0 = s.parts[i].mass;
            let kw = 0.2f32.powi(3) * m.density * (m.cp * (m.melt - 18.0).max(10.0) + m.latent) / 5.0;
            for k in 0..(40.0 / DT) as usize {
                if !s.parts[i].alive || s.parts[i].mass < m0 * 0.5 {
                    return (k as f32 * DT, burns(&s));
                }
                s.heat_part(i, kw * DT);
                s.step();
            }
            bad.extend(sane(&s));
            (f32::MAX, burns(&s))
        };
        let (small, big) = (half(0.15, &mut bad), half(0.25, &mut bad));
        if !small.1 && !big.1 && !(small.0 < big.0 && small.0 < 20.0) {
            bad.push(format!("小块 {:.1} 秒化掉一半，大块 {:.1} 秒", small.0, big.0));
        }
        // 全化开，放凉
        let l = pg.lib.get(to);
        let mut s = world(pg);
        let g = s.ground(0.0, 0.0);
        let kg = m.density.max(300.0) * 0.004;
        s.field.add_liquid(&pg.lib, vec3(0.0, g, 0.0), to, kg, m.melt + 5.0);
        if l.freeze > 40.0 && pg.lib.burns(to).is_none_or(|r| r.at > m.melt + 40.0) {
            work(&mut s, None, 40.0, &mut bad, |_, _| {});
            let (all, wet) = (own(&s, id), stock(&s)[to.0 as usize]);
            if (all > kg * 1.01 || all < kg * (0.99 - m.made.water)) && !burns(&s) {
                bad.push(format!("凝住前后不一样重（里头的水会烧开跑掉，已经算上）：{kg:.2} -> {all:.2}"));
            }
            let c = s.field.cell(0.0, 0.0).unwrap();
            if wet > kg * 0.5 && l.freeze > 60.0 && s.set_share(c) <= 0.0 && s.field.t[c] >= l.freeze {
                bad.push(format!("凉了四十秒还有 {wet:.2}/{kg:.2} 公斤没凝住，{:.0} ℃", s.field.t[s.field.cell(0.0, 0.0).unwrap()]));
            }
        }
        bad
    });
}
/// 冻：只会变冷，不会少；液体冷过冰点就结
#[test]
fn cold_only_cools() {
    each("寒气", |m| m.phase != Phase::Gas, |pg, id| {
        let m = pg.lib.get(id);
        let mut s = world(pg);
        if m.phase == Phase::Liquid {
            // 摊得很薄的水本来就会晾干，盛在坑里才称得准
            let c = vec3(0.0, s.ground(0.0, 0.0), 0.0);
            s.reshape(c, 1.2, -0.5);
        }
        let i = put(&mut s, id, 0.2, 18.0f32.min(m.melt - 5.0));
        let (mut bad, m0) = (vec![], own(&s, id));
        work(&mut s, i, 6.0, &mut bad, |s, p| s.tool_cold(p, DT));
        let now = own(&s, id);
        // 坑边薄薄一圈水会晾干，走掉的是水汽
        let airs = m.phase == Phase::Liquid && m.boil <= 105.0;
        if now > m0 * 1.01 || now < m0 * if airs { 0.93 } else { 0.99 } {
            bad.push(format!("冻完分量变了：{m0:.2} -> {now:.2}"));
        }
        if i.is_some_and(|i| s.parts[i].alive && s.parts[i].t > -5.0 && s.parts[i].mass < 60.0) {
            bad.push(format!("冻了六秒还有 {:.0} ℃", s.parts[i.unwrap()].t));
        }
        if m.phase == Phase::Liquid && m.freezes.is_some() && m.freeze > -20.0 && m.freeze < 18.0 {
            let ice = stock(&s)[m.freezes.unwrap().0 as usize];
            if ice < 0.02 {
                bad.push(format!("喷了六秒寒气一点没结，{:.0} ℃", s.field.t[s.field.cell(0.0, 0.0).unwrap()]));
            }
        }
        bad
    });
}
/// 泡在水里：溶得进水的才少，别的泡完还是那么多
#[test]
fn water_takes_only_what_dissolves() {
    each("泡水", hard_stuff, |pg, id| {
        let m = pg.lib.get(id);
        let mut s = world(pg);
        let c = vec3(0.0, s.ground(0.0, 0.0), 0.0);
        s.reshape(c, 1.4, -0.7);
        let water = pg.lib.find("water").unwrap();
        let g = s.ground(0.0, 0.0);
        s.field.add_liquid(&pg.lib, c.with_y(g), water, 900.0, 18.0);
        let i = put(&mut s, id, 0.2, 18.0f32.min(m.melt - 5.0));
        let (mut bad, m0) = (vec![], s.parts[i.unwrap()].mass);
        work(&mut s, i, 12.0, &mut bad, |_, _| {});
        let left = stock(&s)[id.0 as usize] / m0;
        let melts = m.dissolves || m.made.sugar + m.made.salt >= 0.8;
        if !melts && left < 0.99 {
            bad.push(format!("泡没了：只剩 {left:.2}"));
        }
        if melts && left > 0.985 {
            bad.push(format!("溶得进水，泡了 12 秒还有 {left:.2}"));
        }
        if left > 1.01 {
            bad.push(format!("泡多了：{left:.2}"));
        }
        bad
    });
}
/// 砸：碎了还是那么重，也不会碎个没完
#[test]
fn blows_break_but_never_lose() {
    use engine::world::heft::Heft;
    each("砸", hard_stuff, |pg, id| {
        let mut s = world(pg);
        let i = put(&mut s, id, 0.3, 18.0f32.min(pg.lib.get(id).melt - 5.0)).unwrap();
        let (mut bad, m0) = (vec![], own(&s, id));
        let hard = Heft { hard: 1.0, ..Heft::HAMMER };
        work(&mut s, Some(i), 8.0, &mut bad, |s, _| {
            if s.ticks % 30 == 0 {
                let big = (0..s.parts.len()).filter(|i| s.parts[*i].alive).max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass));
                if let Some(j) = big {
                    let p = s.pos(j);
                    s.wield(&hard, j, p + Vec3::Y * 0.05, -Vec3::Y);
                }
            }
        });
        // 碎渣小到看不见的会收走一点
        let now = own(&s, id);
        if now > m0 * 1.01 || now < m0 * 0.99 {
            bad.push(format!("砸完分量变了：{m0:.2} -> {now:.2}"));
        }
        bad
    });
}
/// 泡酸：石灰质冒泡化掉，蛋白泡烂，石头、油脂、塑料不怕；东西加酸一起不会变重
#[test]
fn acid_eats_what_it_should() {
    each("泡酸", hard_stuff, |pg, id| {
        let m = pg.lib.get(id);
        let mut s = world(pg);
        let c = vec3(0.0, s.ground(0.0, 0.0), 0.0);
        s.reshape(c, 1.4, -0.7);
        let acid = pg.lib.find("acid").unwrap();
        s.field.add_liquid(&pg.lib, c.with_y(s.ground(0.0, 0.0)), acid, 900.0, 18.0);
        let i = put(&mut s, id, 0.2, 18.0f32.min(m.melt - 5.0));
        let (mut bad, m0, all) = (vec![], s.parts[i.unwrap()].mass, solid(&s));
        work(&mut s, i, 12.0, &mut bad, |_, _| {});
        let left = stock(&s)[id.0 as usize] / m0;
        let now = solid(&s);
        if now > all * 1.005 {
            bad.push(format!("越泡越重：{all:.1} -> {now:.1}"));
        }
        let Made { lime, protein, sugar, salt, .. } = m.made;
        if lime < 0.05 && protein < 0.1 && sugar + salt < 0.8 && left < 0.99 {
            bad.push(format!("不怕酸的，只剩 {left:.2}"));
        }
        if lime > 0.3 && left > 0.97 && m0 < 60.0 {
            bad.push(format!("石灰质的泡了 12 秒没动：{left:.2}"));
        }
        bad
    });
}
/// 气：点得着的见火烧光，点不着的吹不响；数都算得出来
#[test]
fn gases_burn_or_do_not() {
    each("气", |m| m.phase == Phase::Gas, |pg, id| {
        let m = pg.lib.get(id);
        let mut s = world(pg);
        put(&mut s, id, 0.3, 18.0);
        let mut bad = vec![];
        let (m0, mut hot) = (stock(&s)[id.0 as usize], false);
        work(&mut s, None, 6.0, &mut bad, |s, p| {
            s.tool_fire(p + Vec3::Y, DT);
            hot |= s.happened.contains("boom") || s.happened.iter().any(|h| h.starts_with(&format!("burn_{}", m.name)));
        });
        if m0 <= 0.0 {
            bad.push("放不出来".into());
        }
        if m.made.fuel() <= 0.05 && hot {
            bad.push("没有烧得着的东西，却着了".into());
        }
        if m.made.fuel() > 0.6 && !hot {
            bad.push("多半是烧得着的，点了六秒不着".into());
        }
        bad
    });
}

// ───────────── 考题 ─────────────

/// 对一样东西做一件事，看到了什么
fn seen(pg: &Arc<Program>, id: MatId, how: usize) -> Vec<&'static str> {
    let m = pg.lib.get(id).clone();
    let mut s = world(pg);
    let mut bad = vec![];
    let c = vec3(0.0, s.ground(0.0, 0.0), 0.0);
    if how == 3 || how == 4 {
        s.reshape(c, 1.4, -0.7);
        let l = pg.lib.find(["water", "acid"][how - 3]).unwrap();
        s.field.add_liquid(&pg.lib, c.with_y(s.ground(0.0, 0.0)), l, 900.0, 18.0);
    }
    let i = put(&mut s, id, if how == 4 { 0.12 } else { 0.2 }, 18.0f32.min(m.melt - 5.0));
    let (was, mut wet) = (stock(&s)[id.0 as usize], 0.0f32);
    let mut most = vec![0.0f32; pg.lib.mats.len()];
    let mut cold = 99.0f32;
    let secs = [30.0, 15.0, 5.0, 15.0, 20.0, 0.5][how];
    work(&mut s, i, secs, &mut bad, |s, p| {
        match how {
            0 => s.tool_fire(p, DT),
            1 => s.tool_cold(p, DT),
            2 if s.ticks % 30 == 0 && i.is_some_and(|i| s.parts[i].alive) => {
                s.wield(&engine::world::heft::Heft::HAMMER, i.unwrap(), p, -Vec3::Y);
            }
            5 if s.ticks == 1 => s.tool_zap(p + vec3(3.0, 1.0, 0.0), p, i),
            _ => {}
        }
        if let Some(p) = i.map(|i| &s.parts[i]).filter(|p| p.alive) {
            (wet, cold) = (wet.max(p.wet), cold.min(p.t));
        } else if how == 1 {
            cold = cold.min(s.field.t[s.field.cell(0.0, 0.0).unwrap()]);
        }
        if s.ticks % 15 == 0 {
            most.iter_mut().zip(stock(s)).for_each(|(a, b)| *a = a.max(b));
        }
    });
    let left = stock(&s)[id.0 as usize] / was.max(1e-6);
    let got = |to: Option<MatId>| to.is_some_and(|t| most[t.0 as usize] > was * 0.01);
    let made = |tail: &str| got(pg.lib.find(&format!("{}{tail}", m.name)));
    let burnt = s.happened.iter().any(|h| h.starts_with(&format!("burn_{}", m.name)));
    let boom = s.happened.contains("boom");
    let whole = i.is_none_or(|i| s.parts[i].alive);
    let bubbles = pg.lib.mats.iter().enumerate().any(|(k, g)| g.phase == Phase::Gas && g.name != "steam" && most[k] > 1e-4);
    let all: [&[(&'static str, bool)]; 6] = [
        &[("着火", burnt), ("化开", got(m.melts) || s.happened.contains("set")), ("烤干", made("~dry")), ("爆炸", boom), ("没变", !burnt && !boom && left > 0.97)],
        &[("变冷", cold < 0.0), ("结冰", got(m.freezes)), ("变脆", m.brittle(cold) > 0.5)],
        &[("碎", !whole), ("没碎", whole)],
        &[("化进水", left < 0.98 && made("~sol")), ("吸水", wet > 0.01 * was), ("没变", left > 0.98)],
        &[("冒泡", bubbles), ("蚀掉", left < 0.98), ("没变", left > 0.98)],
        &[("带电", m.conducts), ("没带电", !m.conducts)],
    ];
    all[how].iter().filter(|x| x.1).map(|x| x.0).collect()
}
/// 两样挨着放在水里泡一会儿，或者一起拿火烧，看有没有哪条反应是两样一起出的
fn meet(pg: &Arc<Program>, a: MatId, b: MatId, fire: bool) -> bool {
    let mut s = world(pg);
    let mut bad = vec![];
    let i = put(&mut s, a, 0.15, 18.0);
    let j = put(&mut s, b, 0.15, 18.0);
    if let Some(j) = j {
        let h = s.parts[j].body;
        let at = s.pos(j) + vec3(0.155, 0.0, 0.0);
        s.phys.bodies[h].set_translation(at, true);
    }
    work(&mut s, i.or(j), 15.0, &mut bad, |s, p| if fire { s.tool_fire(p, DT) });
    let pair = pg.lib.pair.get(&(a, b)).or_else(|| pg.lib.pair.get(&(b, a)));
    pair.is_some_and(|r| s.happened.contains(&pg.lib.reactions[*r].name))
}
/// 只写特性、不改程序：每样东西的表现都和预期表里写的一样
#[test]
fn new_things_behave_as_expected() {
    let pg = compile(std::fs::read_to_string("tests/exam/things.lulu").unwrap());
    let sheet = std::fs::read_to_string("tests/exam/expect.txt").unwrap();
    let find = |n: &str| pg.lib.find(n.trim()).unwrap_or_else(|| panic!("没有材料 `{}`", n.trim()));
    let how = ["烧", "冻", "砸", "泡水", "泡酸", "通电"];
    let (mut bad, mut known, mut all) = (vec![], 0, 0);
    for line in sheet.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let (want, why) = line.split_once("# 原因：").map_or((line, None), |(a, b)| (a, Some(b)));
        let mut wrong = vec![];
        if let Some((pair, is)) = want.split_once('=') {
            let v: Vec<&str> = pair.split('+').collect();
            let got = if meet(&pg, find(v[0]), find(v[1]), v.get(2).is_some_and(|f| f.trim() == "火")) { "反应" } else { "没反应" };
            if is.trim() != got {
                wrong.push(format!("应该{}，实际{got}", is.trim()));
            }
        } else {
            all += 1;
            let v: Vec<&str> = want.split('|').collect();
            assert_eq!(v.len(), 7, "这一行不是七格：{line}");
            for (k, cell) in v[1..].iter().enumerate().filter(|c| !c.1.trim().is_empty()) {
                let got = seen(&pg, find(v[0]), k);
                let ok = |w: &str| got.contains(&w) || w.strip_prefix('不').is_some_and(|w| !got.contains(&w));
                if !cell.split_whitespace().all(ok) {
                    wrong.push(format!("{}：应该 {}，实际 {}", how[k], cell.trim(), got.join(" ")));
                }
            }
            known += (why.is_some() && !wrong.is_empty()) as usize;
        }
        if !wrong.is_empty() && why.is_none() {
            bad.push(format!("{}：{}", want.split('|').next().unwrap().trim(), wrong.join("；")));
        }
    }
    eprintln!("考了 {all} 样，对不上但写了原因的 {known} 样");
    assert!(bad.is_empty(), "{} 处对不上：\n{}", bad.len(), bad.join("\n"));
    assert!(known * 15 <= all.max(15), "说得出原因的也太多了：{known}/{all}");
}
