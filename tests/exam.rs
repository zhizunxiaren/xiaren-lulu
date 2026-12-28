//! 考官：读 tests/exam/things.lulu 里游戏没有的东西，挨个烧、冻、砸、泡、通电、摔，跟 expect.txt 里写的逐格对。
//! 对不上的打印成一张表。只能改规则或者补写特性，不能给哪一样开小灶。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;
use engine::world::heft::Heft;
use rapier3d::prelude::RigidBodyType;

/// 表头，依次是 expect.txt 里名字后面的几格
const HOW: [&str; 9] = ["烧", "冻", "砸", "泡水", "泡酸", "通电", "磁铁靠近", "摔下来", "扬起来点火"];
const MAGNET: usize = 6;
const DROP: usize = 7;
const DUST: usize = 8;
/// 格子里写了它就不算分：那条规律还没并进来
const LATER: &str = "待物理";
/// 从多高摔下来；弹起来过一成就算弹
const FALL: f32 = 1.5;
/// 摔在多厚的钢板上
const SLAB: f32 = 0.2;
/// 三公斤的铁锤。随身的旧锤头是软的，敲不动花岗岩
const IRON: Heft = Heft { kg: 3.0, reach: 0.8, hard: 1.0, edge: 0.0 };
/// 说得出原因的对不上，最多占几分之一
const EXCUSED: usize = 15;

/// 一行考题
enum Ask {
    /// 名字，长宽高（米），每格该看到什么
    Thing(String, Vec3, Vec<String>),
    /// 甲、乙、要不要点火、反不反应
    Pair(String, String, bool, bool),
}
/// 考题，和说得出的原因
type Line = (Ask, Option<String>);

fn read(sheet: &str) -> Result<Vec<Line>, String> {
    let mut v = vec![];
    for line in sheet.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        let (want, why) = line.split_once("# 原因：").map_or((line, None), |(a, b)| (a, Some(b.trim().to_owned())));
        if let Some((pair, is)) = want.split_once('=') {
            let x: Vec<&str> = pair.split('+').map(str::trim).collect();
            let react = match is.trim() {
                "反应" => true,
                "没反应" => false,
                _ => return Err(format!("等号后面要写 反应 或 没反应：{line}")),
            };
            if !(x.len() == 2 || x.len() == 3 && x[2] == "火") {
                return Err(format!("要写成 甲 + 乙 或 甲 + 乙 + 火：{line}"));
            }
            v.push((Ask::Pair(x[0].into(), x[1].into(), x.len() == 3, react), why));
            continue;
        }
        let x: Vec<String> = want.split('|').map(|c| c.trim().to_owned()).collect();
        if x.len() < 7 || x.len() > HOW.len() + 1 {
            return Err(format!("这一行有 {} 格，要 7 到 {} 格：{line}", x.len(), HOW.len() + 1));
        }
        for (k, w) in x[1..].iter().enumerate().flat_map(|(k, c)| c.split_whitespace().map(move |w| (k, w))) {
            // 写错一个字就永远对不上，先查出来
            if w != LATER && !WORDS[k].contains(&w) && !w.strip_prefix('不').is_some_and(|w| WORDS[k].contains(&w)) {
                return Err(format!("{}那一格不认得“{w}”，能写 {}：{line}", HOW[k], WORDS[k].join(" ")));
            }
        }
        let (name, size) = x[0].split_once('@').unwrap_or((&x[0], "20x20x20"));
        let size: Vec<f32> = size.split('x').filter_map(|n| n.trim().parse::<f32>().ok()).filter(|n| *n > 0.0).map(|n| n / 100.0).collect();
        let &[a, b, c] = &size[..] else { return Err(format!("大小要写成 @ 长x宽x高（厘米）：{line}")) };
        v.push((Ask::Thing(name.trim().into(), vec3(a, c, b), x[1..].to_vec()), why));
    }
    Ok(v)
}
/// 每一格能写哪些
const WORDS: [&[&str]; 9] = [
    &["着火", "化开", "烤干", "变焦", "爆炸", "凝住", "冒气", "升华", "没变"],
    &["变冷", "结冰", "变硬", "变脆", "冻碎"],
    &["一下碎", "碎", "没碎"],
    &["化进水", "吸水", "浮", "沉", "凝住", "冒泡", "没变"],
    &["冒泡", "蚀掉", "没变"],
    &["带电", "没带电", "着火"],
    &["吸", "不吸"],
    &["弹", "不弹"],
    &["爆炸"],
];
/// 该看到的 want 和看到的 got 合不合
fn fits(want: &str, got: &[&str]) -> bool {
    want.split_whitespace().filter(|w| *w != LATER).all(|w| got.contains(&w) || w.strip_prefix('不').is_some_and(|w| !got.contains(&w)))
}
/// 地上固定一块钢板，给东西往上摔。钢板自己最不吃劲，弹不弹看摔下来的那样
fn slab(s: &mut Sim) {
    let steel = s.lib().find("hard_steel").unwrap();
    let half = vec3(1.0, SLAB / 2.0, 1.0);
    let at = vec3(0.0, s.ground(0.0, 0.0) + SLAB / 2.0, 0.0);
    let i = s.spawn_piece(steel, Shape::Box, half, Pose::from_translation(at), s.lib().get(steel).density * 4.0 * SLAB, Vec3::ZERO, 18.0);
    s.phys.bodies[s.parts[i].body].set_body_type(RigidBodyType::Fixed, true);
}
/// 钕磁铁靠到两厘米。液体会自己摊开，和旁边没放磁铁时比。
fn pulled(pg: &Arc<Program>, id: MatId, size: Vec3) -> bool {
    let neo = pg.lib.find("nd_magnet").unwrap();
    let half = vec3(0.025, 0.01, 0.025);
    let fix = |s: &mut Sim, top: Vec3| {
        let at = top + Vec3::Y * (0.02 + half.y);
        let j = s.spawn_piece(neo, Shape::Box, half, Pose::from_translation(at), 0.375, Vec3::ZERO, 18.0);
        s.phys.bodies[s.parts[j].body].set_body_type(RigidBodyType::Fixed, true);
    };
    let phase = pg.lib.get(id).phase;
    if matches!(phase, Phase::Liquid | Phase::Gas) {
        let measure = |on| {
            let mut s = world(pg);
            put_block(&mut s, id, size, 18.0);
            if phase == Phase::Gas {
                // 轻气本来就往上飘，只比多升了多少
                if on {
                    let c = &s.clouds[0];
                    let top = c.p + Vec3::Y * c.r;
                    fix(&mut s, top);
                }
                s.run(0.25);
                return s.clouds.iter().find(|c| c.mat == id).map_or(0.0, |c| c.p.y);
            }
            let x = engine::world::field::CELL;
            let i = s.field.cell(x, 0.0).unwrap();
            if on {
                let top = s.field.h[i] + s.field.depth(i);
                fix(&mut s, vec3(x, top, 0.0));
            }
            s.run(1.0);
            s.field.liq[s.field.slot(id).unwrap()][i]
        };
        let (before, after) = (measure(false), measure(true));
        eprintln!("{}：无磁铁 {before:.6} 米，有磁铁 {after:.6} 米", pg.lib.get(id).title);
        return after > before + 0.001;
    }
    let mut s = world(pg);
    let Some(i) = put_block(&mut s, id, size, 18.0) else { return false };
    let top = s.pos(i) + Vec3::Y * (size.y / 2.0);
    fix(&mut s, top);
    s.step();
    s.phys.bodies[s.parts[i].body].user_force().length() > 0.05
}
/// 放的时候多少度：室温；室温下就化了、开了的，放冷的
fn start(m: &Material) -> f32 {
    18.0f32.min(m.melt - 5.0).min(if m.phase == Phase::Liquid { m.boil - 5.0 } else { 18.0 })
}
/// 两公斤粉扬在半空，方圆一米多，中间点一把火，炸不炸
fn dusty(pg: &Arc<Program>, id: MatId) -> bool {
    let mut s = world(pg);
    let g = s.ground(0.0, 0.0);
    let i = s.spawn_loose(id, 2.0, vec3(0.0, g + 1.0, 0.0), Vec3::ZERO, 18.0);
    s.scatter(i, Vec3::Y);
    work(&mut s, None, 1.5, &mut vec![], |s, p| s.tool_fire(p + Vec3::Y * 1.2, DT));
    s.happened.contains("boom")
}
/// 对一样东西做一件事，看到了什么
fn seen(pg: &Arc<Program>, id: MatId, size: Vec3, how: usize) -> Vec<&'static str> {
    if how == MAGNET {
        return vec![if pulled(pg, id, size) { "吸" } else { "不吸" }];
    }
    if how == DUST {
        return vec![if dusty(pg, id) { "爆炸" } else { "没变" }];
    }
    let m = pg.lib.get(id).clone();
    let mut s = world(pg);
    let mut bad = vec![];
    let c = vec3(0.0, s.ground(0.0, 0.0), 0.0);
    if how == 3 || how == 4 {
        s.reshape(c, 1.4, -0.7);
        let l = pg.lib.find(["water", "acid"][how - 3]).unwrap();
        s.field.add_liquid(&pg.lib, c.with_y(s.ground(0.0, 0.0)), l, [3000.0, 900.0][how - 3], 18.0);
    }
    let i = put_block(&mut s, id, size, start(&m));
    let (was, mut wet) = (stock(&s)[id.0 as usize], 0.0f32);
    let mut sunk = None;
    let (mut live, mut low, mut up) = (false, f32::MAX, 0.0f32);
    let (mut first, mut frozen, mut char) = (false, None, 0.0f32);
    if let Some(h) = i.filter(|_| how == DROP).map(|i| s.parts[i].body) {
        let at = s.pos(i.unwrap()) + Vec3::Y * FALL;
        s.phys.bodies[h].set_translation(at + Vec3::Y * SLAB, true);
        slab(&mut s);
    }
    let mut most = vec![0.0f32; pg.lib.mats.len()];
    let mut cold = 99.0f32;
    let secs = [60.0, 40.0, 5.5, 60.0, 60.0, 2.0, 0.0, 3.0][how];
    work(&mut s, i, secs, &mut bad, |s, p| {
        let at = p;
        match how {
            0 => {
                // 气飘着，火跟着它
                let p = s.clouds.iter().find(|c| c.mat == id).map_or(p, |c| c.p);
                s.tool_fire(p, DT)
            }
            // 冻到零下六十度，敲一锤
            1 if frozen.is_none() => {
                s.tool_cold(p, DT);
                if let Some(i) = i.filter(|i| s.parts[*i].alive && s.parts[*i].t < -60.0) {
                    s.wield(&IRON, i, p, -Vec3::Y);
                    frozen = Some(s.ticks);
                }
            }
            // 一秒一锤，一共五下
            2 if s.ticks % 60 == 30 && i.is_some_and(|i| s.parts[i].alive) => {
                s.wield(&IRON, i.unwrap(), p, -Vec3::Y);
            }
            5 if s.ticks == 1 => {
                // 气飘在半空，对着它打
                let p = s.clouds.first().map_or(p, |c| c.p);
                s.tool_zap(p + vec3(3.0, 1.0, 0.0), p, i)
            }
            _ => {}
        }
        if s.ticks == 80 {
            // 第一锤之后还在不在
            first = i.is_some_and(|i| !s.parts[i].alive);
        }
        if let Some(p) = i.map(|i| &s.parts[i]).filter(|p| p.alive) {
            (wet, cold, live) = (wet.max(p.wet), cold.min(p.t), live || p.power > 0.0);
            // 落到过最低处以后，又起来多高
            low = low.min(at.y);
            up = up.max(at.y - low);
            // 泡着泡着化没了的，看没了以前是浮是沉
            let (at, (lo, _)) = (s.pos(i.unwrap()), s.part_aabb(i.unwrap()));
            sunk = Some(lo.y < s.ground(at.x, at.z) + 0.04);
        } else if how == 1 {
            cold = cold.min(s.field.t[s.field.cell(0.0, 0.0).unwrap()]);
        }
        if s.ticks % 15 == 0 {
            // 熬干了落成渣的，看渣焦没焦
            char = s.parts.iter().filter(|p| p.alive && pg.lib.get(p.mat).name.split('~').next() == Some(&m.name)).map(|p| p.char).fold(char, f32::max);
            most.iter_mut().zip(stock(s)).for_each(|(a, b)| *a = a.max(b));
        }
    });
    let left = stock(&s)[id.0 as usize] / was.max(1e-6);
    // 多半是水的液体不另记一种“兑了水的”，看它是不是和水混在同样的地方
    let water = pg.lib.find("water").unwrap();
    let blent = |k: MatId| {
        let (Some(a), Some(b), true) = (s.field.slot(k), s.field.slot(water), pg.lib.aqueous(k)) else { return false };
        let cells = s.field.around(Vec2::ZERO, 8.0);
        let all: f32 = cells.iter().map(|c| s.field.liq[a].at(*c)).sum();
        all > 0.0 && cells.iter().filter(|c| s.field.liq[b].at(**c) > s.field.liq[a].at(**c)).map(|c| s.field.liq[a].at(*c)).sum::<f32>() > all * 0.8
    };
    let blent = blent(id) || m.melts.is_some_and(|k| most[k.0 as usize] > was * 0.5 && blent(k));
    let got = |to: Option<MatId>| to.is_some_and(|t| most[t.0 as usize] > was * 0.01);
    let made = |tail: &str| got(pg.lib.find(&format!("{}{tail}", m.name)));
    let burnt = s.happened.iter().any(|h| h.starts_with(&format!("burn_{}", m.name)));
    let boom = s.happened.contains("boom");
    let whole = i.is_none_or(|i| s.parts[i].alive);
    let burnt_black = char > 0.3 || made("~burnt") || got(pg.lib.find("charcoal"));
    let bubbles = pg.lib.mats.iter().enumerate().any(|(k, g)| k != id.0 as usize && g.phase == Phase::Gas && g.name != "steam" && most[k] > 1e-4);
    // 电不穿就碎了的、液体，看它是不是导电的
    let live = if i.is_some() && whole { live } else { m.conducts || m.juicy() };
    // 粉结成了硬块
    let solid = m.phase == Phase::Powder && most.iter().enumerate().any(|(k, kg)| pg.lib.mats[k].phase == Phase::Solid && *kg > was * 0.5);
    let all: [&[(&'static str, bool)]; 9] = [
        &[("着火", burnt), ("化开", got(m.melts) || s.happened.contains("set")), ("烤干", made("~dry")), ("变焦", burnt_black), ("爆炸", boom), ("凝住", s.happened.contains("set") || made("~set")), ("冒气", bubbles && !burnt), ("升华", made("~gas") && !got(m.melts)), ("没变", !burnt && !boom && left > 0.97)],
        &[("变冷", cold < 0.0), ("结冰", got(m.freezes)), ("变脆", m.brittle(cold) > 0.5 || m.brk == Break::Ductile && temper(cold, m.hard) < 0.5), ("变硬", m.hard_at(cold) > m.hard_at(18.0) + 0.05), ("冻碎", frozen.is_some() && !whole)],
        &[("一下碎", first && !whole), ("碎", !whole), ("没碎", whole)],
        &[("化进水", left < 0.98 && made("~sol") || how == 3 && blent), ("吸水", wet > 0.01 * was), ("浮", sunk == Some(false)), ("沉", sunk == Some(true)), ("凝住", solid), ("冒泡", bubbles), ("没变", left > 0.98)],
        &[("冒泡", bubbles), ("蚀掉", left < 0.98), ("没变", left > 0.98)],
        &[("带电", live), ("没带电", !live), ("着火", burnt || boom)],
        &[],
        &[("弹", up > FALL * 0.1), ("不弹", up <= FALL * 0.1)],
        &[],
    ];
    all[how].iter().filter(|x| x.1).map(|x| x.0).collect()
}
/// 两样挨着放在水里泡一会儿，或者一起拿火烧，看有没有哪条反应是两样一起出的
fn meet(pg: &Arc<Program>, a: MatId, b: MatId, fire: bool) -> bool {
    let mut s = world(pg);
    let mut bad = vec![];
    let airy = |m: MatId| pg.lib.get(m).phase == Phase::Gas;
    // 拿气去通烫着的固体：先把固体烧热十秒，再放气，和课本上的实验一样
    let late = fire && airy(a) != airy(b);
    let (a, b) = if airy(a) { (b, a) } else { (a, b) };
    let i = put(&mut s, a, 0.15, start(pg.lib.get(a)));
    if late {
        work(&mut s, i, 10.0, &mut bad, |s, p| s.tool_fire(p, DT));
    }
    let j = put(&mut s, b, 0.15, start(pg.lib.get(b)));
    if let Some(j) = j {
        let h = s.parts[j].body;
        // 两样粉倒在一堆
        let both = [a, b].iter().all(|m| pg.lib.get(*m).phase == Phase::Powder);
        let at = s.pos(j) + vec3(if both { 0.05 } else { 0.151 }, 0.0, 0.0);
        s.phys.bodies[h].set_translation(at, true);
    }
    // 气也要挨着，不能放在头顶上飘走
    let low = s.ground(0.0, 0.0) + 0.3;
    s.clouds.iter_mut().for_each(|c| c.p.y = low);
    work(&mut s, i.or(j), 15.0, &mut bad, |s, p| if fire { s.tool_fire(p, DT) });
    // 化开了、跑成气了、烤焦了还是它
    let coal = pg.lib.find("charcoal");
    let forms = |x: MatId| {
        let m = pg.lib.get(x);
        let burnt = pg.lib.burns(x).and_then(|r| r.out.iter().map(|o| o.0).find(|o| Some(*o) == coal));
        [Some(x), m.melts, m.boils, burnt].into_iter().flatten()
    };
    forms(a).any(|a| forms(b).any(|b| pg.lib.pair.get(&(a, b)).is_some_and(|r| s.happened.contains(&pg.lib.reactions[*r].name))))
}
/// 考一行：对不上的几格，（哪一格，应该，实际）；不算分的有几格
fn mark(pg: &Arc<Program>, ask: &Ask) -> (Vec<(&'static str, String, String)>, usize) {
    let find = |n: &str| pg.lib.find(n).unwrap_or_else(|| panic!("things.lulu 和游戏里都没有材料 `{n}`"));
    match ask {
        Ask::Pair(a, b, fire, want) => {
            let say = |x: bool| if x { "反应" } else { "没反应" }.to_owned();
            let got = meet(pg, find(a), find(b), *fire);
            (if got == *want { vec![] } else { vec![("放一起", say(*want), say(got))] }, 0)
        }
        Ask::Thing(name, size, cells) => {
            let id = find(name);
            let asked = || cells.iter().enumerate().filter(|c| !c.1.is_empty());
            let wrong = asked().filter(|c| !c.1.contains(LATER)).filter_map(|(k, want)| {
                let got = seen(pg, id, *size, k);
                (!fits(want, &got)).then(|| (HOW[k], want.clone(), got.join(" ")))
            });
            (wrong.collect(), asked().filter(|c| c.1.contains(LATER)).count())
        }
    }
}
/// 汉字占两格，对齐用
fn pad(s: &str, w: usize) -> String {
    let n: usize = s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    format!("{s}{}", " ".repeat(w.saturating_sub(n)))
}
/// 三份考题里的东西，一起编译
fn things() -> Arc<Program> {
    compile(["things", "things2", "things3"].map(|f| std::fs::read_to_string(format!("tests/exam/{f}.lulu")).unwrap()).join("\n"))
}
/// 只写特性、不改程序：每样东西的表现都和预期表里写的一样
#[test]
fn new_things_behave_as_expected() {
    sit("expect.txt");
}
/// 换三十样没见过的，看规律是不是只对第一份管用
#[test]
fn other_things_behave_as_expected() {
    sit("expect2.txt");
}
/// 题库先写死、规律提交以后才抽的三十样
#[test]
fn drawn_things_behave_as_expected() {
    sit("expect3.txt");
}
/// 从剩下的题里再抽三十对，只考两样放在一起
#[test]
fn drawn_pairs_behave_as_expected() {
    sit("expect4.txt");
}
fn sit(sheet: &str) {
    let pg = things();
    let asks = read(&std::fs::read_to_string(format!("tests/exam/{sheet}")).unwrap()).unwrap_or_else(|e| panic!("{e}"));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(vec![]);
    std::thread::scope(|t| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 4)) {
            t.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((ask, _)) = asks.get(k) else { break };
                let r = mark(&pg, ask);
                done.lock().unwrap().push((k, r));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|d| d.0);
    let (mut table, mut bad, mut known, mut things, mut later) = (vec![], 0, [0; 2], 0, 0);
    for (k, (wrong, wait)) in &done {
        let (ask, why) = &asks[*k];
        let name = match ask {
            Ask::Thing(n, ..) => format!("{n}（{}）", pg.lib.get(pg.lib.find(n).unwrap()).title),
            Ask::Pair(a, b, fire, _) => format!("{a} + {b}{}", if *fire { " + 火" } else { "" }),
        };
        let pair = matches!(ask, Ask::Pair(..)) as usize;
        things += 1 - pair;
        later += wait;
        if wrong.is_empty() {
            continue;
        }
        if why.is_some() { known[pair] += 1 } else { bad += 1 }
        for (how, want, got) in wrong {
            table.push(format!("{} {} {} {} {}", pad(&name, 30), pad(how, 10), pad(want, 20), pad(if got.is_empty() { "什么都没看到" } else { got }, 20), why.as_deref().unwrap_or("")));
        }
    }
    let head = format!("{} {} {} {} 原因", pad("东西", 30), pad("怎么试", 10), pad("应该", 20), pad("实际", 20));
    let cells: usize = asks.iter().map(|a| match &a.0 {
        Ask::Thing(_, _, c) => c.iter().filter(|c| !c.is_empty() && !c.contains(LATER)).count(),
        Ask::Pair(..) => 1,
    }).sum();
    let sum = format!("考了 {things} 样东西、{} 对，共 {cells} 格，错 {} 格。对不上的 {bad} 行，对不上但写了原因的 {} 行；等物理的 {later} 格不算分", asks.len() - things, table.len(), known[0] + known[1]);
    eprintln!("{sum}{}", if table.is_empty() { String::new() } else { format!("\n{head}\n{}", table.join("\n")) });
    assert!(bad == 0, "{sum}\n{head}\n{}", table.join("\n"));
    for (k, n) in known.into_iter().zip([things, asks.len() - things]) {
        assert!(k * EXCUSED <= n.max(EXCUSED), "说得出原因的也太多了：{k}/{n}");
    }
}
/// 考官自己不能糊涂：写错的考题要挑出来，对不上的不能放过去
#[test]
fn the_examiner_is_strict() {
    for wrong in ["a | 着火 | 变冷", "a | 着货 | | | | | ", "a + b = 也许", "a + b + 水 = 反应", "a | | | | | | | 飞 | ", "a @ 3x4 | | | | | | "] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
    assert!(read("# 注\n\na | 不着火 | | | | | | 吸 | 弹\na + b + 火 = 没反应 # 原因：试试").is_ok_and(|v| v.len() == 2 && v[1].1.is_some()));
    assert!(fits("化开 不着火", &["化开"]) && !fits("化开", &[]) && !fits("不着火", &["着火"]) && fits("", &["碎"]));
    // 答案故意写反，要能考出来
    let pg = things();
    let ask = read("copper | 着火 | 结冰 | 碎 | 化进水 浮 | 蚀掉 | 没带电 | 吸 待物理 | 弹 待物理").unwrap();
    let (wrong, later) = mark(&pg, &ask[0].0);
    assert!(wrong.len() == 6 && later == 2, "{wrong:?}");
    assert!(!mark(&pg, &read("copper + acid = 反应").unwrap()[0].0).0.is_empty());
}
