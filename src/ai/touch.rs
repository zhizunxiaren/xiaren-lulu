//! 直接改世界里的东西。先把要改的全看懂，再动手，写错一处就一处也不改。
use engine::base::math::*;
use serde_json::Value;

use super::look::{self, Id};
use super::{inside, num, nums, Said};
use crate::game::Game;

pub enum Todo {
    Set { id: Id, t: Option<f32>, wet: Option<f32>, vel: Option<Vec3>, pos: Option<Vec3>, burn: bool, remove: bool },
    Add { name: String, at: Vec3, yaw: f32, n: usize },
    Boom { at: Vec3, kj: f32 },
    Me { at: Vec2 },
}
pub fn parse(g: &Game, a: &Value) -> Result<Vec<Todo>, String> {
    let l = a["list"].as_array().filter(|l| !l.is_empty()).ok_or("`list` 里要写至少一件")?;
    l.iter().enumerate().map(|(k, v)| one(g, v).map_err(|e| format!("第 {} 件：{e}。一件也没有改", k + 1))).collect()
}
fn one(g: &Game, v: &Value) -> Result<Todo, String> {
    const KNOWN: [&str; 13] = ["id", "temp", "wet", "vel", "pos", "fire", "remove", "add", "at", "yaw", "count", "boom", "me"];
    let o = v.as_object().ok_or("要写成 {…}")?;
    if let Some(k) = o.keys().find(|k| !KNOWN.contains(&k.as_str())) {
        return Err(format!("没有 `{k}`，只有 {}", KNOWN.join(" ")));
    }
    let edge = g.sim.terrain().bound();
    let near = |p: Vec3| if p.x.abs() < edge && p.z.abs() < edge && p.y.abs() < 2000.0 { Ok(p) } else { Err(format!("出了地图，东和北每个数最多 {edge:.0}")) };
    // 只写两个数时放在地上
    let at = |k: &str| match v[k].as_array().map(|l| l.len()) {
        Some(2) => nums::<2>(v, k)?.map(|p| near(vec3(p[0], g.sim.ground(p[0], -p[1]) + 0.05, -p[1]))).transpose(),
        _ => nums::<3>(v, k)?.map(inside).map(near).transpose(),
    };
    if let Some(name) = v["add"].as_str() {
        if !g.sim.pg.assets.contains_key(name) {
            return Err(format!("没有资产 `{name}`，见 catalog 的 assets"));
        }
        return Ok(Todo::Add { name: name.into(), at: at("at")?.ok_or("少了 `at`")?, yaw: num(v, "yaw")?.unwrap_or(0.0).to_radians(), n: num(v, "count")?.unwrap_or(1.0).clamp(1.0, 50.0) as usize });
    }
    if let Some(kj) = num(v, "boom")? {
        return Ok(Todo::Boom { at: at("at")?.ok_or("少了 `at`")?, kj: kj.clamp(0.0, 1e6) });
    }
    if let Some(p) = at("me")? {
        return Ok(Todo::Me { at: vec2(p.x, p.z) });
    }
    let id = look::find(g, v["id"].as_str().ok_or("要写 `id`、`add`、`boom` 或 `me`")?)?;
    let pos = at("pos")?;
    if pos.is_some() && id.parts(g).any(|i| g.sim.is_fixed(i)) {
        return Err(format!("{id} 是固定着的，挪不动"));
    }
    Ok(Todo::Set { id, t: num(v, "temp")?.map(|t| t.clamp(-270.0, 4000.0)), wet: num(v, "wet")?.map(|w| w.clamp(0.0, 1.0)), vel: nums::<3>(v, "vel")?.map(|p| inside(p).clamp_length_max(300.0)), pos, burn: v["fire"].as_bool().unwrap_or(false), remove: v["remove"].as_bool().unwrap_or(false) })
}
pub fn apply(g: &mut Game, l: Vec<Todo>) -> Said {
    let mut out = vec![];
    let mut cut = false;
    for x in l {
        match x {
            Todo::Add { name, at, yaw, n } => {
                for k in 0..n {
                    // 一样的往上摞，不挤在一起
                    let first = g.sim.parts.len();
                    let e = g.sim.spawn_asset(&name, at + Vec3::Y * (k as f32 * 1.2), yaw)?;
                    let _ = first;
                    out.push(format!("摆上了 {} {}", Id::of(g, e), g.sim.ents[e].title));
                }
            }
            Todo::Boom { at, kj } => {
                g.sim.explode_next(at, kj);
                out.push(format!("在 {} 炸了 {kj:.0} 千焦，下一步生效", look::at(at)));
            }
            Todo::Me { at } => {
                g.stand_at(at);
                out.push(look::state(g));
            }
            Todo::Set { id, t, wet, vel, pos, burn, remove } => {
                let all: Vec<usize> = id.parts(g).collect();
                let s = &mut g.sim;
                if remove {
                    if g.me.held.as_ref().is_some_and(|h| all.contains(&h.part)) {
                        (g.me.held, s.held) = (None, None);
                    }
                    all.iter().for_each(|i| s.remove(*i));
                    cut = true;
                    out.push(format!("拿掉了 {id}"));
                    continue;
                }
                let mut bodies = vec![];
                for i in &all {
                    let (mat, area) = (s.parts[*i].mat, s.parts[*i].area);
                    if let Some(t) = t {
                        s.parts[*i].t = t;
                    }
                    if let Some(w) = wet {
                        s.parts[*i].wet = w * (s.lib().get(mat).absorb * s.parts[*i].mass).min(area * 1.2);
                    }
                    if burn {
                        // 晾干，烧到刚过燃点
                        let at = s.lib().solo.get(&mat).map_or(400.0, |r| s.lib().reactions[*r].at);
                        s.parts[*i].wet = 0.0;
                        s.parts[*i].t = s.parts[*i].t.max(at + 40.0);
                        s.ignite_part(*i);
                    }
                    if !bodies.contains(&s.parts[*i].body) {
                        bodies.push(s.parts[*i].body);
                    }
                }
                let by = pos.zip(id.middle(g)).map(|(p, m)| p - m);
                for b in bodies {
                    let Some(b) = g.sim.phys.bodies.get_mut(b) else { continue };
                    if let Some(d) = by {
                        b.set_translation(b.translation() + d, true);
                    }
                    if let Some(v) = vel {
                        b.set_linvel(v, true);
                    }
                    b.wake_up(true);
                }
                out.push(format!("改了 {id} {}，{} 块", g.sim.ents[id.0].title, all.len()));
            }
        }
    }
    if cut {
        g.sim.rebuild();
    }
    Ok(out.join("\n"))
}
