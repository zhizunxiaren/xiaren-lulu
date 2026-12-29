//! 把世界和内容写成 AI 读得懂的文字。只读，不改动。坐标一律写成 (东 北 高)，和 content 里的一样。
use std::fmt::Write;

use engine::base::math::*;
use engine::content::matter::{MatId, Phase};
use serde_json::Value;

use super::{nums, num, word, Said};
use crate::game::{Game, Mode};

/// 一件东西的编号：第几个位置，第几步摆出来的。同一个位置换了东西，编号就不一样
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Id(pub usize, u64);
impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "#{}.{}", self.0, self.1)
    }
}
impl Id {
    pub fn of(g: &Game, ent: usize) -> Id {
        Id(ent, g.sim.born(ent))
    }
    pub fn parts<'a>(&self, g: &'a Game) -> impl Iterator<Item = usize> + 'a {
        let e = self.0;
        g.sim.parts.iter().enumerate().filter(move |p| p.1.alive && p.1.ent == e).map(|p| p.0)
    }
    /// 最重的一块
    pub fn part(&self, g: &Game) -> Option<usize> {
        self.parts(g).max_by(|a, b| g.sim.parts[*a].mass.total_cmp(&g.sim.parts[*b].mass))
    }
    pub fn middle(&self, g: &Game) -> Option<Vec3> {
        let (m, p) = self.parts(g).fold((0.0, Vec3::ZERO), |(m, p), i| (m + g.sim.parts[i].mass, p + g.sim.pos(i) * g.sim.parts[i].mass));
        (m > 0.0).then(|| p / m)
    }
}
pub fn find(g: &Game, s: &str) -> Result<Id, String> {
    let bad = || format!("没有编号是 `{s}` 的东西，它可能已经没了；用 look things 重新看");
    let (a, b) = s.trim_start_matches('#').split_once('.').ok_or_else(bad)?;
    let id = Id(a.parse().map_err(|_| bad())?, b.parse().map_err(|_| bad())?);
    if id.0 < g.sim.ents.len() && id == Id::of(g, id.0) && id.part(g).is_some() { Ok(id) } else { Err(bad()) }
}
pub fn at(p: Vec3) -> String {
    let r = |x: f32| (x * 100.0).round() / 100.0 + 0.0;
    format!("({} {} {})", r(p.x), r(-p.z), r(p.y))
}
/// 玩家现在怎样，一行
pub fn state(g: &Game) -> String {
    if g.mode == Mode::Title {
        return "在主菜单。".into();
    }
    let me = &g.me;
    let doing = [(me.climb, "攀爬"), (me.glide, "滑翔"), (me.swim, "游泳"), (!me.grounded && !me.climb && !me.glide && !me.swim, "腾空")].iter().find(|x| x.0).map_or("站在地上", |x| x.1);
    let mut s = format!(
        "{}，玩家在 {}，脚下地面高 {:.2}，{doing}，每秒 {:.1} 米，朝 {:.0}°（0 北 90 东）俯仰 {:.0}°，体力 {:.0}%，伤 {:.0}%，拿着工具“{}”，{:02}:{:02}",
        if g.mode == Mode::Lab { "实验场" } else { "岛上" },
        at(me.pos),
        g.sim.ground(me.pos.x, me.pos.z) + 0.0,
        me.pace,
        super::act::heading(me.yaw),
        me.pitch.to_degrees(),
        me.breath * 100.0,
        me.state.hurt * 100.0,
        crate::game::TOOLS[me.tool].0,
        g.sim.hour as u32,
        (g.sim.hour.fract() * 60.0) as u32,
    );
    if let Some(i) = g.held_part() {
        let _ = write!(s, "，手里拿着 {} {}", Id::of(g, g.sim.parts[i].ent), g.sim.ents[g.sim.parts[i].ent].title);
    }
    for (on, t) in [(g.front.paused, "停在暂停页"), (g.still, "世界停着"), (g.free() && !g.front.paused, "开着一个页面")] {
        if on {
            let _ = write!(s, "，{t}");
        }
    }
    if let Some(t) = &g.story.talk {
        let _ = write!(s, "。正在和{}说话：“{}”（按 take 看下一句，还有 {} 句）", g.people.npcs.get(t.npc).map_or("", |n| &n.title), t.lines.get(t.at).map_or("", |l| l), t.lines.len().saturating_sub(t.at + 1));
    }
    s + "。"
}
/// 这以后发生的事
pub fn events(g: &Game, after: f64) -> String {
    g.events(after).iter().map(|(t, s, n)| format!("- {:.1} 秒 {s}{}", t - after, if *n > 1 { format!(" ×{n}") } else { String::new() })).collect::<Vec<_>>().join("\n")
}
fn has(find: &str, s: &[&str]) -> bool {
    find.is_empty() || s.iter().any(|x| x.to_lowercase().contains(find))
}
pub fn look(g: &Game, a: &Value) -> Said {
    let what = a["what"].as_str().unwrap_or(if a["id"].is_string() { "thing" } else { "scene" });
    let find_ = a["find"].as_str().unwrap_or("").to_lowercase();
    let near = nums::<2>(a, "near")?.map_or(vec2(g.me.pos.x, g.me.pos.z), |p| vec2(p[0], -p[1]));
    let most = num(a, "limit")?.unwrap_or(40.0).clamp(1.0, 400.0) as usize;
    let far = num(a, "radius")?;
    Ok(match what {
        "scene" => format!("{}\n\n{}", state(g), g.brief()),
        "player" => state(g),
        "thing" => thing(g, find(g, word(a, "id")?)?),
        "things" => {
            let far = far.unwrap_or(20.0);
            let s = &g.sim;
            // 每件东西最近的一块有多远，一共多重，最烫的多少度
            let mut all = std::collections::BTreeMap::<usize, (f32, f32, f32, usize, bool, f32)>::new();
            for (i, p) in s.parts.iter().enumerate().filter(|p| p.1.alive) {
                let q = s.pos(i);
                let e = all.entry(p.ent).or_insert((f32::MAX, 0.0, p.t, 0, false, 0.0));
                e.0 = e.0.min(near.distance(vec2(q.x, q.z)));
                e.1 += p.mass;
                e.2 = if (p.t - 18.0).abs() > (e.2 - 18.0).abs() { p.t } else { e.2 };
                e.3 += 1;
                e.4 |= p.burning;
                e.5 += p.wet;
            }
            let title = |k: usize| (s.ents[k].title.as_str(), s.ents[k].name.as_str());
            let mut v: Vec<_> = all.into_iter().filter(|(k, e)| e.0 < far && has(&find_, &[title(*k).0, title(*k).1])).collect();
            v.sort_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
            let n = v.len();
            let mut out = format!("{far:.0} 米内有 {n} 件，从近到远：编号 名字（英文名） 位置 离多远 多重 几块 几度");
            if n == 0 {
                out.push_str("\n远处的东西走近了才摆出来，要看那边先用 command 的 tp 过去");
            }
            for (k, e) in v.into_iter().take(most) {
                let id = Id::of(g, k);
                let (t, m) = title(k);
                let _ = write!(out, "\n{id} {}（{m}） {} {:.1} 米 {:.2} 千克 {} 块 {:.0} ℃", if t.is_empty() { "碎块" } else { t }, id.middle(g).map(at).unwrap_or_default(), e.0, e.1, e.3, e.2);
                let first = id.part(g);
                for (on, w) in [(e.4, "在烧"), (e.5 > 0.05, "湿"), (first.is_some_and(|i| s.is_fixed(i)), "固定着")] {
                    if on {
                        let _ = write!(out, " {w}");
                    }
                }
            }
            if n > most {
                let _ = write!(out, "\n还有 {} 件没写，用 find、radius 缩小或把 limit 写大", n - most);
            }
            out
        }
        "people" => {
            let far = far.unwrap_or(f32::MAX);
            let mut v: Vec<(f32, String)> = vec![];
            for n in &g.people.npcs {
                let d = near.distance(vec2(n.pos.x, n.pos.z));
                if d < far && has(&find_, &[&n.title, &n.name]) {
                    v.push((d, format!("{}（{}） {} {d:.0} 米 {:?}", n.title, n.name, at(n.pos), n.mood)));
                }
            }
            for b in &g.wild.beasts {
                let (d, k) = (near.distance(vec2(b.pos.x, b.pos.z)), &g.wild.kinds[b.kind]);
                if d < far && has(&find_, &[&k.title, &k.name]) {
                    v.push((d, format!("{}（{}） {} {d:.0} 米 {:?}", k.title, k.name, at(b.pos), b.mood)));
                }
            }
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.into_iter().take(most).map(|x| x.1).collect::<Vec<_>>().join("\n")
        }
        x => return Err(format!("没有 {x} 可看，只有 scene、player、things、thing、people")),
    })
}
/// 一件东西的每一块
fn thing(g: &Game, id: Id) -> String {
    let s = &g.sim;
    let e = &s.ents[id.0];
    let mut out = format!("{id} {}（{}） 中心 {}", e.title, e.name, id.middle(g).map(at).unwrap_or_default());
    let all: Vec<usize> = id.parts(g).collect();
    for i in all.iter().take(60) {
        let (p, m) = (&s.parts[*i], s.lib().get(s.parts[*i].mat));
        let v = s.phys.bodies.get(p.body).map_or(Vec3::ZERO, |b| b.linvel());
        let q = s.pose(*i).rotation;
        let _ = write!(out, "\n- 第 {i} 块 {}（{}） {} 半边长 {} 转 {:.2?} {:.3} 千克 {:.1} ℃ 含水 {:.3} 结实 {:.0}/{:.0} 焦 {:.0}% 速度 {}", m.title, m.name, at(s.pos(*i)), at(vec3(p.size.x, p.size.y, -p.size.z)), q.to_array(), p.mass, p.t, p.wet, p.hp, p.hp0, p.char * 100.0, at(v));
        for (on, w) in [(p.burning, "在烧"), (p.power > 0.0, "带电"), (s.is_fixed(*i), "固定着"), (p.battery, "电池"), (p.lamp, "灯")] {
            if on {
                let _ = write!(out, " {w}");
            }
        }
        if let Some(x) = &p.mix {
            let l: Vec<String> = x.items.iter().map(|(m, k)| format!("{} {k:.3} 千克", s.lib().get(*m).title)).collect();
            let _ = write!(out, " 里面：{}", if l.is_empty() { "空".into() } else { l.join("、") });
        }
    }
    if all.len() > 60 {
        let _ = write!(out, "\n还有 {} 块没写", all.len() - 60);
    }
    out
}
/// 内容里定义了什么
pub fn catalog(g: &Game, a: &Value) -> Said {
    let what = word(a, "what")?;
    let f = a["find"].as_str().unwrap_or("").to_lowercase();
    let most = num(a, "limit")?.unwrap_or(80.0).clamp(1.0, 1000.0) as usize;
    let pg = &g.sim.pg;
    let name = |m: Option<MatId>| m.map_or("没有", |m| pg.lib.get(m).name.as_str());
    // 写法说明按“##”分段；写了 find 就只给说到它的那几段
    if let Some(t) = [("language", include_str!("writing.md")), ("making", include_str!("../../docs/lulu.md"))].iter().find(|t| t.0 == what) {
        let l: Vec<&str> = t.1.split("\n## ").filter(|s| has(&f, &[s])).collect();
        return Ok(if l.is_empty() { "没有说到这个，不写 find 看全文".into() } else { l.join("\n## ") });
    }
    let v: Vec<String> = match what {
        "commands" => Game::gm_help().iter().filter(|h| has(&f, &[h.0, h.1])).map(|h| format!("{}　{}", h.0, h.1)).collect(),
        "assets" => pg.order.iter().filter(|n| has(&f, &[n, &pg.assets[*n].title])).map(|n| format!("{n} {}", pg.assets[n].title)).collect(),
        "materials" => {
            let all = pg.lib.mats.iter().enumerate().filter(|(_, m)| has(&f, &[&m.name, &m.title]));
            // 要找某一种时把性质写全，不然只写名字
            all.map(|(k, m)| {
                let phase = match m.phase {
                    Phase::Solid => "固体",
                    Phase::Powder => "粉末",
                    Phase::Liquid => "液体",
                    Phase::Gas => "气体",
                };
                if f.is_empty() {
                    return format!("{} {} {phase}", m.name, m.title);
                }
                let (file, line) = pg.mats_at.get(k).cloned().unwrap_or_default();
                format!(
                    "{} {} {phase} {file}:{line} 密度 {} 比热 {} 导热 {} 吸水 {} 韧 {} 硬 {:.2} 摩擦 {} 弹 {:.2} 硬度模量 {:.1} 屈服 {:.1} 磁 {} 导电 {} 电阻率 {} 熔点 {} 变成 {} 沸点 {} 变成 {} 凝固 {} 变成 {} 稠 {}",
                    m.name, m.title, m.density, m.cp, m.k, m.absorb, m.tough, m.hard, m.friction, m.bounce, m.stiff, m.yields, m.magnetic, m.conducts, m.ohm, m.melt, name(m.melts), m.boil, name(m.boils), m.freeze, name(m.freezes), m.thick
                )
            })
            .collect()
        }
        "reactions" => {
            let side = |v: &[(MatId, f32)]| v.iter().map(|(m, k)| format!("{k:.3} {}", pg.lib.get(*m).name)).collect::<Vec<_>>().join(" + ");
            let all = pg.lib.reactions.iter().filter(|r| has(&f, &[&r.name, &r.title, &side(&r.input), &side(&r.out)]));
            all.map(|r| format!("{} {}：{} -> {}，空气 {:.2}，{:.0} ℃ 起，每千克放热 {:.0} 千焦{}", r.name, r.title, side(&r.input), side(&r.out), r.air, r.at, r.heat, if r.blast { "，会爆炸" } else { "" })).collect()
        }
        "defs" => pg.defs.iter().filter(|d| has(&f, &[&d.kind, &d.name, &d.title])).map(|d| format!("{} {} {} {}:{}", d.kind, d.name, d.title, d.file, d.line)).collect(),
        "fields" => crate::content::SCHEMA.kinds.iter().filter(|k| has(&f, &[k.0])).map(|k| format!("{}：{}", k.0, k.1.join(" "))).collect(),
        x => return Err(format!("没有 {x} 这一类，只有 language、making、commands、assets、materials、reactions、defs、fields")),
    };
    let n = v.len();
    let mut s = v.into_iter().take(most).collect::<Vec<_>>().join("\n");
    if n == 0 {
        s = "没有找到".into();
    } else if n > most {
        let _ = write!(s, "\n还有 {} 条没写，用 find 缩小或把 limit 写大", n - most);
    }
    Ok(s)
}
