//! 村民闲着时手上的活，和灯塔点亮以后岛上挂的灯。
use engine::base::math::*;
use lulu::game::{Game, Input};
use lulu::hero::Deed;

const HZ: f32 = 1.0 / 60.0;

fn island(name: &str, hour: f32) -> Game {
    let mut g = Game::new(false);
    let d = std::env::temp_dir().join(format!("lulu-folk-{}-{name}.sav", std::process::id()));
    g.save_path = d.to_string_lossy().into();
    g.start_new();
    run(&mut g, 6.0);
    g.sim.hour = hour;
    g
}
fn run(g: &mut Game, s: f32) {
    (0..(s / HZ).round() as usize).for_each(|_| g.update(&Input::default(), HZ));
}
fn put(g: &mut Game, x: f32, y: f32) {
    for _ in 0..2 {
        g.me.pos = vec3(x, g.sim.ground(x, -y) + 0.95, -y);
        g.sim.arrive(g.me.pos);
    }
    g.me.vel = Vec3::ZERO;
}
fn who(g: &Game, n: &str) -> usize {
    g.people.npcs.iter().position(|p| p.name == n).unwrap()
}
/// 白天在自己的地方干活，傍晚围着火坐下，脸都朝着手上的事
#[test]
fn works_by_day_and_sits_by_night() {
    let mut g = island("day", 9.0);
    put(&mut g, 12.0, -4.0);
    let (smith, song, sea, girl) = (who(&g, "tiesheng"), who(&g, "song"), who(&g, "ahai"), who(&g, "xiaoman"));
    let mut seen = [0; 4];
    for _ in 0..240 {
        run(&mut g, 0.5);
        let m = g.manner(smith);
        if let Some((k, at)) = m.swing {
            let p = g.people.npcs[smith].pos;
            assert!((0.0..=1.0).contains(&k) && (0.7..1.7).contains(&vec2(at.x - p.x, at.z - p.z).length()));
            let yaw = m.face.expect("打铁不看铁砧");
            assert!(vec2(-yaw.sin(), -yaw.cos()).dot(vec2(at.x - p.x, at.z - p.z).normalize()) > 0.99);
            seen[0] += 1;
        }
        for (n, k, d) in [(1, song, Deed::Lash), (2, sea, Deed::Lash), (3, girl, Deed::Pick)] {
            seen[n] += (g.manner(k).deed.map(|x| x.0) == Some(d)) as usize;
        }
        for (k, n) in g.people.npcs.iter().enumerate() {
            if vec2(n.vel.x, n.vel.z).length() > 0.5 || n.beast {
                assert_eq!(g.manner(k), Default::default(), "{} 一边走一边比划", n.name);
            }
        }
    }
    println!("两分钟里在干活的次数（每半秒看一次）：{seen:?}");
    assert!(seen.iter().all(|n| *n >= 10), "有人整天不干活：{seen:?}");
    g.sim.hour = 18.1;
    let mut sat = 0;
    for _ in 0..160 {
        run(&mut g, 0.5);
        sat += (0..g.people.npcs.len()).filter(|k| g.manner(*k).deed.map(|x| x.0) == Some(Deed::Rest)).count();
    }
    assert!(sat > 10, "傍晚没有人坐到火边：{sat}");
}
/// 话说着的时候打手势、看着玩家；字出完了手就放下
#[test]
fn talks_with_hands() {
    let mut g = island("talk", 12.0);
    put(&mut g, 1.0, -39.0);
    run(&mut g, 1.0);
    let k = who(&g, "song");
    let n = &g.people.npcs[k];
    let (at, yaw) = (n.pos, n.yaw);
    g.me.pos = at + vec3(-yaw.sin(), 0.1, -yaw.cos()) * 1.5;
    g.me.yaw = yaw + std::f32::consts::PI;
    run(&mut g, 0.2);
    g.update(&Input { take: true, ..Default::default() }, HZ);
    run(&mut g, 0.4);
    assert_eq!(g.story.talk.as_ref().map(|t| t.npc), Some(k), "没有说上话");
    let m = g.manner(k);
    assert_eq!(m.deed.map(|d| d.0), Some(Deed::Talk));
    let (p, yaw) = (g.people.npcs[k].pos, m.face.unwrap());
    assert!(vec2(-yaw.sin(), -yaw.cos()).dot(vec2(g.me.pos.x - p.x, g.me.pos.z - p.z).normalize()) > 0.99);
    run(&mut g, 12.0);
    if g.story.talk.is_some() {
        assert_eq!(g.manner(k).deed, None, "说完了还在比划");
    }
}
/// 灯塔点亮以前没有灯；点亮以后处处有，柱子没了那里的灯也没了
#[test]
fn lanterns_hang_on_what_stands() {
    let mut g = island("lamp", 20.0);
    put(&mut g, 2.0, -6.0);
    run(&mut g, 1.0);
    assert!(g.lanterns().is_empty());
    g.story.ending = Some(1000.0);
    run(&mut g, 1.0);
    let all = g.lanterns();
    let homes = g.sim.ents.iter().filter(|e| e.name == "house").count();
    assert!(all.len() >= homes * 2 && homes >= 5, "{homes} 座房子，{} 盏灯", all.len());
    let near = |g: &Game, p: Vec3| (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive).map(|i| g.sim.pos(i).distance(p)).fold(9.0, f32::min);
    assert!(all.iter().all(|p| near(&g, *p) < 1.5), "有灯挂在半空");
    let post = |g: &Game| (0..g.sim.parts.len()).filter(|i| {
        let p = &g.sim.parts[*i];
        p.alive && p.anchor && g.sim.ents[p.ent].name == "house" && (p.size.x - 0.06).abs() < 0.005
    }).min_by(|a, b| g.sim.pos(*a).distance(g.me.pos).total_cmp(&g.sim.pos(*b).distance(g.me.pos))).unwrap();
    let gone = post(&g);
    g.sim.remove(gone);
    run(&mut g, 1.5);
    assert_eq!(g.lanterns().len(), all.len() - 2, "门柱没了灯还在");
}
/// 站到离 (x, y) 不远的地方，等人都醒过来
fn visit(name: &str, x: f32, y: f32, hour: f32, done: &[&str]) -> Game {
    let mut g = island(name, hour);
    g.sim.set_sky(engine::world::weather::Sky::Clear, true);
    g.story.done = done.iter().map(|q| q.to_string()).collect();
    put(&mut g, x, y);
    run(&mut g, 1.0);
    g
}
const DEEDS: [&str; 7] = ["pick", "lash", "bag", "drink", "eat", "rest", ""];
/// 写进内容里的每一段日子都过得成：地方在，走得到，到了真的在做那件事，脸朝着该朝的地方
fn lives_the_day(home: &str, x: f32, y: f32, names: &[&str]) {
    let all = ["w1", "w2", "b1", "b2", "w4", "m1", "w5", "w3", "d1", "d2", "w6", "f1", "f2", "a1", "a2", "a3"];
    let mut bad = vec![];
    for done in [&all[..0], &all[..]] {
        let mut g = visit(home, x, y, 6.5, done);
        let pg = g.sim.pg.clone();
        for name in names {
            let day = lulu::people::day(pg.def("npc", name).unwrap());
            assert_eq!(day.len(), pg.def("npc", name).unwrap().lines("day").len(), "{name} 有一段没写对");
            for t in &day {
                assert!(g.people.spot(&t.place).is_some() && (t.face.is_empty() || g.people.spot(&t.face).is_some()), "{name}：{t:?}");
                assert!(DEEDS.contains(&t.deed.as_str()), "{name}：{t:?}");
            }
        }
        for hour in [6.5, 11.5, 13.5, 15.5, 18.5] {
            g.sim.hour = hour;
            let mut did = vec![0; names.len()];
            // 走过去、歇口气再动手，给足时间；玩家跟着去看。都做过三回了就看下一段
            for s in 0..180 {
                if did.iter().all(|n| *n >= 3) {
                    break;
                }
                if s % 10 == 0 {
                    let t = g.people.doing(hour, who(&g, names[0])).unwrap().place.clone();
                    let at = g.people.spot(&t).unwrap().at;
                    let me = g.me.pos;
                    if vec2(me.x, me.z).distance(at) > 30.0 {
                        put(&mut g, at.x + 9.0, -at.y - 6.0);
                    }
                }
                run(&mut g, 0.5);
                g.sim.hour = hour;
                for (n, name) in names.iter().enumerate() {
                    let k = who(&g, name);
                    let t = g.people.doing(hour, k).unwrap();
                    let (m, p) = (g.manner(k), &g.people.npcs[k]);
                    let at = g.people.spot(&t.place).unwrap();
                    let want = match t.deed.as_str() {
                        "pick" => Deed::Pick,
                        "lash" => Deed::Lash,
                        "bag" => Deed::Bag,
                        "drink" => Deed::Drink,
                        "eat" => Deed::Eat,
                        _ => Deed::Rest,
                    };
                    if m.deed.is_some_and(|d| d.0 == want) && vec2(p.pos.x, p.pos.z).distance(at.at) < at.r + 1.0 {
                        did[n] += 1;
                    }
                }
            }
            for (n, name) in names.iter().enumerate() {
                let k = who(&g, name);
                let (p, t) = (&g.people.npcs[k], g.people.doing(hour, k).unwrap());
                println!("{name} {hour} 点 {}：{} 次，人在 [{:.1}, {:.1}]，伤 {:.2} {:?}", t.place, did[n], p.pos.x, -p.pos.z, p.body.burn, p.mood);
                if did[n] < 3 {
                    bad.push(format!("{name} {hour} 点 {}", t.place));
                }
            }
        }
    }
    assert!(bad.is_empty(), "没做成：{bad:?}");
}
#[test]
fn a_day_in_the_birches() {
    lives_the_day("birch", 70.0, 372.0, &["huabo", "huaniang"]);
}
#[test]
fn a_day_in_the_sands() {
    lives_the_day("sand", 556.0, 134.0, &["shashen"]);
}
#[test]
fn a_day_in_the_snow() {
    lives_the_day("snow", -10.0, 645.0, &["xueweng"]);
}
#[test]
fn a_day_in_the_marsh() {
    lives_the_day("marsh", -514.0, 206.0, &["wupo"]);
}
/// 听一阵子，记下每个人头顶冒出来的话
fn listen(g: &mut Game, secs: f32) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![];
    for _ in 0..(secs * 5.0) as usize {
        run(g, 0.2);
        for n in &g.people.npcs {
            if let Some((s, _)) = &n.say {
                let x = (n.name.clone(), s.clone());
                if !v.contains(&x) {
                    v.push(x);
                }
            }
        }
    }
    v
}
/// 两个人凑到一起就聊，你一句我一句，脸对着脸；做完任务以后聊的换了
#[test]
fn neighbours_chat() {
    let mut g = visit("chat", 68.0, 384.0, 11.2, &[]);
    let pg = g.sim.pg.clone();
    let of = |n: &str| pg.def("chat", n).unwrap().lines("lines");
    let full = |v: &[(String, String)], n: &str| of(n).iter().all(|l| v.iter().any(|(who, s)| *l == format!("{who} {s}")));
    let v = listen(&mut g, 90.0);
    println!("{v:?}");
    assert!(full(&v, "birch_dry") && !full(&v, "birch_wet"));
    g.story.active.clear();
    g.story.done = ["w1", "b1", "w2"].map(String::from).to_vec();
    // 手上这一段说完
    run(&mut g, 20.0);
    g.sim.hour = 11.2;
    let v = listen(&mut g, 150.0);
    println!("{v:?}");
    assert!(full(&v, "birch_wet") && !full(&v, "birch_dry"));
}
/// 出了新鲜事，玩家走近时招呼一声，只招呼一回；按 E 再问，先说的也是这件事
#[test]
fn news_is_told_once() {
    let mut g = visit("news", 560.0, 140.0, 9.0, &["w3", "d1", "d2"]);
    let k = who(&g, "shashen");
    let line = "那块玻璃我照了一早上，连沙子都好看了。";
    let near = |g: &mut Game| {
        let p = g.people.npcs[k].pos;
        put(g, p.x + 3.0, -p.z - 1.0);
    };
    near(&mut g);
    let said = |v: Vec<(String, String)>| v.iter().filter(|x| x.0 == "shashen" && x.1 == line).count();
    assert_eq!(said(listen(&mut g, 20.0)), 1, "没有招呼");
    run(&mut g, 8.0);
    assert_eq!(said(listen(&mut g, 30.0)), 0, "又说了一遍");
    let mut h = visit("news2", 560.0, 140.0, 9.0, &["w3", "d1", "d2"]);
    let (sim, people) = (&mut h.sim, &mut h.people);
    h.story.talk_to(sim, people, k);
    assert_eq!(h.story.talk.as_ref().unwrap().lines, [line]);
}
/// 内容里的闲话：人都在，每句都写了是谁说的，不长到一眼看不完
#[test]
fn chats_are_well_formed() {
    let g = island("form", 9.0);
    let pg = &g.sim.pg;
    let mut n = 0;
    for d in pg.defs("chat") {
        let who = d.lines("who");
        assert!(!who.is_empty() && who.iter().all(|w| pg.def("npc", w).is_some()), "{}", d.name);
        for l in d.lines("lines") {
            assert!(who.len() == 1 || who.iter().any(|w| l.starts_with(&format!("{w} "))), "{}：{l}", d.name);
            assert!(l.chars().count() < 40, "{}：{l}", d.name);
        }
        n += 1;
    }
    for d in pg.defs("npc") {
        for l in d.lines("now") {
            let (q, s) = l.split_once("=>").unwrap();
            assert!(pg.def("quest", q.trim()).is_some() && s.chars().count() < 40, "{}：{l}", d.name);
        }
    }
    assert!(n >= 15);
}
/// 身边炸了抱头看过去，过两秒缓过来；灯塔点亮大家朝着它欢呼，读档读到的不算
#[test]
fn people_flinch_and_cheer() {
    use engine::world::sim::Fx;
    use lulu::hero::Mien;
    let mut g = island("stir", 12.0);
    put(&mut g, 1.0, -39.0);
    run(&mut g, 1.0);
    let k = who(&g, "song");
    let mien = |g: &Game, k: usize| g.mien(k, &g.manner(k));
    let p = g.people.npcs[k].pos + vec3(8.0, 0.0, 0.0);
    g.sim.fx.push(Fx::Boom { p, r: 1.0 });
    run(&mut g, 0.3);
    assert_eq!(mien(&g, k), (Mien::Fright, false, true), "炸了没有反应");
    run(&mut g, 4.0);
    assert_ne!(mien(&g, k).0, Mien::Fright, "一直缓不过来");
    // 读档：一下子多出好几个做完的任务
    g.story.done = ["q1", "q2", "q3", "q4", "q5"].map(String::from).into();
    run(&mut g, 0.2);
    let glad = |g: &Game| (0..g.people.npcs.len()).filter(|k| g.manner(*k).deed.map(|d| d.0) == Some(Deed::Cheer)).count();
    assert_eq!(glad(&g), 0);
    g.story.done.push("q6".into());
    run(&mut g, 0.5);
    let n = glad(&g);
    println!("灯塔亮了，{n} 个人在欢呼");
    assert!(n >= 3, "灯塔亮了没人高兴");
    let k = (0..g.people.npcs.len()).find(|k| g.manner(*k).deed.map(|d| d.0) == Some(Deed::Cheer)).unwrap();
    let (at, yaw) = (g.people.npcs[k].pos, g.manner(k).face.unwrap());
    let to = g.people.spot("beacon").unwrap().at - vec2(at.x, at.z);
    assert!(vec2(-yaw.sin(), -yaw.cos()).dot(to.normalize()) > 0.99, "没朝着灯塔");
    assert_eq!(mien(&g, k).0, Mien::Glad);
    run(&mut g, 25.0);
    assert_eq!(glad(&g), 0, "高兴起来没完");
}
