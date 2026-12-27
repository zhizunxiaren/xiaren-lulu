//! 考官：读 tests/exam/things.lulu 里游戏没有的东西，挨个烧、冻、砸、泡、通电、摔，跟 expect.txt 里写的逐格对。
//! 对不上的打印成一张表。只能改规则或者补写特性，不能给哪一样开小灶。
#[path = "exam/bench.rs"]
mod bench;
use bench::*;

/// 表头，依次是 expect.txt 里名字后面的几格
const HOW: [&str; 8] = ["烧", "冻", "砸", "泡水", "泡酸", "通电", "磁铁靠近", "摔下来"];
const MAGNET: usize = 6;
const DROP: usize = 7;
/// 磁和弹性的规律还没并进来：填了的先记着，不算分。接上一格就从这里去掉一格，磁还要在 seen 里写怎么看
const WAIT: &[usize] = &[MAGNET, DROP];
/// 从多高摔下来；弹起来过一成就算弹
const FALL: f32 = 1.5;
/// 说得出原因的对不上，最多占几分之一
const EXCUSED: usize = 15;

/// 一行考题
enum Ask {
    /// 名字，每格该看到什么
    Thing(String, Vec<String>),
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
            if !WORDS[k].contains(&w) && !w.strip_prefix('不').is_some_and(|w| WORDS[k].contains(&w)) {
                return Err(format!("{}那一格不认得“{w}”，能写 {}：{line}", HOW[k], WORDS[k].join(" ")));
            }
        }
        v.push((Ask::Thing(x[0].clone(), x[1..].to_vec()), why));
    }
    Ok(v)
}
/// 每一格能写哪些
const WORDS: [&[&str]; 8] = [
    &["着火", "化开", "烤干", "爆炸", "没变"],
    &["变冷", "结冰", "变脆"],
    &["碎", "没碎"],
    &["化进水", "吸水", "没变"],
    &["冒泡", "蚀掉", "没变"],
    &["带电", "没带电"],
    &["吸", "不吸"],
    &["弹", "不弹"],
];
/// 该看到的 want 和看到的 got 合不合
fn fits(want: &str, got: &[&str]) -> bool {
    want.split_whitespace().all(|w| got.contains(&w) || w.strip_prefix('不').is_some_and(|w| !got.contains(&w)))
}
/// 对一样东西做一件事，看到了什么
fn seen(pg: &Arc<Program>, id: MatId, how: usize) -> Vec<&'static str> {
    if how == MAGNET {
        return vec![];
    }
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
    let (mut live, mut low, mut up) = (false, f32::MAX, 0.0f32);
    if let Some(h) = i.filter(|_| how == DROP).map(|i| s.parts[i].body) {
        let at = s.pos(i.unwrap()) + Vec3::Y * FALL;
        s.phys.bodies[h].set_translation(at, true);
    }
    let mut most = vec![0.0f32; pg.lib.mats.len()];
    let mut cold = 99.0f32;
    let secs = [30.0, 15.0, 5.0, 15.0, 20.0, 0.5, 0.0, 3.0][how];
    work(&mut s, i, secs, &mut bad, |s, p| {
        let at = p;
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
            (wet, cold, live) = (wet.max(p.wet), cold.min(p.t), live || p.power > 0.0);
            // 落到过最低处以后，又起来多高
            low = low.min(at.y);
            up = up.max(at.y - low);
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
    // 电不穿就碎了的、液体，看它是不是导电的
    let live = if i.is_some() && whole { live } else { m.conducts };
    let all: [&[(&'static str, bool)]; 8] = [
        &[("着火", burnt), ("化开", got(m.melts) || s.happened.contains("set")), ("烤干", made("~dry")), ("爆炸", boom), ("没变", !burnt && !boom && left > 0.97)],
        &[("变冷", cold < 0.0), ("结冰", got(m.freezes)), ("变脆", m.brittle(cold) > 0.5)],
        &[("碎", !whole), ("没碎", whole)],
        &[("化进水", left < 0.98 && made("~sol")), ("吸水", wet > 0.01 * was), ("没变", left > 0.98)],
        &[("冒泡", bubbles), ("蚀掉", left < 0.98), ("没变", left > 0.98)],
        &[("带电", live), ("没带电", !live)],
        &[],
        &[("弹", up > FALL * 0.1), ("不弹", up <= FALL * 0.1)],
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
/// 考一行：对不上的几格，（哪一格，应该，实际）；不算分的有几格
fn mark(pg: &Arc<Program>, ask: &Ask) -> (Vec<(&'static str, String, String)>, usize) {
    let find = |n: &str| pg.lib.find(n).unwrap_or_else(|| panic!("things.lulu 和游戏里都没有材料 `{n}`"));
    match ask {
        Ask::Pair(a, b, fire, want) => {
            let say = |x: bool| if x { "反应" } else { "没反应" }.to_owned();
            let got = meet(pg, find(a), find(b), *fire);
            (if got == *want { vec![] } else { vec![("放一起", say(*want), say(got))] }, 0)
        }
        Ask::Thing(name, cells) => {
            let id = find(name);
            let asked = || cells.iter().enumerate().filter(|c| !c.1.is_empty());
            let wrong = asked().filter(|c| !WAIT.contains(&c.0)).filter_map(|(k, want)| {
                let got = seen(pg, id, k);
                (!fits(want, &got)).then(|| (HOW[k], want.clone(), got.join(" ")))
            });
            (wrong.collect(), asked().filter(|c| WAIT.contains(&c.0)).count())
        }
    }
}
/// 汉字占两格，对齐用
fn pad(s: &str, w: usize) -> String {
    let n: usize = s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
    format!("{s}{}", " ".repeat(w.saturating_sub(n)))
}
/// 只写特性、不改程序：每样东西的表现都和预期表里写的一样
#[test]
fn new_things_behave_as_expected() {
    let pg = compile(std::fs::read_to_string("tests/exam/things.lulu").unwrap());
    let asks = read(&std::fs::read_to_string("tests/exam/expect.txt").unwrap()).unwrap_or_else(|e| panic!("{e}"));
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
            Ask::Thing(n, _) => format!("{n}（{}）", pg.lib.get(pg.lib.find(n).unwrap()).title),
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
    let sum = format!("考了 {things} 样东西、{} 对。对不上的 {bad} 行，对不上但写了原因的 {} 行；磁和弹性还没接上，{later} 格不算分", asks.len() - things, known[0] + known[1]);
    eprintln!("{sum}{}", if table.is_empty() { String::new() } else { format!("\n{head}\n{}", table.join("\n")) });
    assert!(bad == 0, "{sum}\n{head}\n{}", table.join("\n"));
    for (k, n) in known.into_iter().zip([things, asks.len() - things]) {
        assert!(k * EXCUSED <= n.max(EXCUSED), "说得出原因的也太多了：{k}/{n}");
    }
}
/// 考官自己不能糊涂：写错的考题要挑出来，对不上的不能放过去
#[test]
fn the_examiner_is_strict() {
    for wrong in ["a | 着火 | 变冷", "a | 着货 | | | | | ", "a + b = 也许", "a + b + 水 = 反应", "a | | | | | | | 飞 | "] {
        assert!(read(wrong).is_err(), "{wrong}");
    }
    assert!(read("# 注\n\na | 不着火 | | | | | | 吸 | 弹\na + b + 火 = 没反应 # 原因：试试").is_ok_and(|v| v.len() == 2 && v[1].1.is_some()));
    assert!(fits("化开 不着火", &["化开"]) && !fits("化开", &[]) && !fits("不着火", &["着火"]) && fits("", &["碎"]));
    // 答案故意写反，要能考出来
    let pg = compile(std::fs::read_to_string("tests/exam/things.lulu").unwrap());
    let ask = read("candle | 没变 | 结冰 | | 化进水 | 蚀掉 | 带电 | | 弹").unwrap();
    let wrong = mark(&pg, &ask[0].0).0;
    assert_eq!(wrong.len(), 5, "{wrong:?}");
    let up = |n: &str| seen(&pg, pg.lib.find(n).unwrap(), DROP);
    eprintln!("从一米半掉下来：橡皮 {:?}，锡 {:?}", up("eraser"), up("tin"));
    assert!(!mark(&pg, &read("candle + shell = 反应").unwrap()[0].0).0.is_empty());
}
