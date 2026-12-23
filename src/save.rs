//! 存档：世界部分交给引擎，这里接着写玩家、人物和剧情，并负责校验和落盘。
use std::sync::Arc;

use engine::base::math::*;
use engine::content::lang::Program;
use engine::world::sim::Sim;
use engine::world::store::{self, Bin};

use crate::body::Body;
use crate::people::People;
use crate::story::Story;
use crate::wild::Wild;

const MAGIC: u32 = 0x4c55_4c36;
/// 0.6 到 0.8 的格式：没有身体状况
const BODILESS: u32 = 0x4c55_4c35;
/// 0.4 和 0.5 的格式：没有记房子塌到了哪一步
const UNFALLEN: u32 = 0x4c55_4c34;
/// 第三阶段的格式：没有记下每个地方是什么时候离开的
const UNTIMED: u32 = 0x4c55_4c33;
/// 第二阶段只有一座岛时的格式，仍然能读
const OLD: u32 = 0x4c55_4c32;

/// 是不是以前的版本留下的、现在仍能读的存档
pub fn is_old(d: &[u8]) -> bool {
    [OLD, UNTIMED, UNFALLEN, BODILESS].iter().any(|m| d.starts_with(&m.to_le_bytes()))
}

pub struct Player {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub tool: usize,
    pub state: Body,
}

fn frame(b: &mut Bin, x: &mut Body) {
    x.kept().into_iter().for_each(|v| b.f(v));
}
fn walk(b: &mut Bin, s: &mut Sim, pp: &mut People, wd: &mut Wild, st: &mut Story, pl: &mut Player, magic: u32) {
    let old = magic == OLD;
    let pg = s.pg.clone();
    let map = store::names(b, &pg);
    b.v3(&mut pl.pos);
    b.f(&mut pl.yaw);
    b.f(&mut pl.pitch);
    b.n(&mut pl.tool);
    if magic >= MAGIC {
        frame(b, &mut pl.state);
    }
    if old {
        store::old_world(b, s, &map);
    } else {
        // 存档之后材料表只能在后面添新的
        b.bad |= !map.same();
        b.unfallen = magic < BODILESS;
        store::world(b, s, magic != UNTIMED);
    }
    if !b.write && !b.bad {
        s.arrive(pl.pos);
    }
    if b.bad {
        return;
    }

    // ── 人物 ──
    let nn = b.len(pp.npcs.len());
    for k in 0..nn {
        let (mut name, mut pos, mut work, mut eve) = Default::default();
        if b.write {
            let q = &pp.npcs[k];
            (name, pos, work, eve) = (q.name.clone(), q.pos, q.work.clone(), q.eve.clone());
        }
        b.s(&mut name);
        b.v3(&mut pos);
        b.s(&mut work);
        b.s(&mut eve);
        let mut body = if b.write { pp.npcs[k].body } else { Body::default() };
        if magic >= MAGIC {
            frame(b, &mut body);
        }
        if !b.write {
            if let Some(j) = pp.npcs.iter().position(|q| q.name == name) {
                pp.place_npc(s, j, pos);
                pp.npcs[j].work = work;
                pp.npcs[j].eve = eve;
                pp.npcs[j].body = body;
            }
        }
    }

    // ── 剧情 ──
    b.strs(&mut st.done);
    b.strs(&mut st.thanks);
    st.tools.iter_mut().for_each(|t| b.b(t));
    let mut act: Vec<(String, f32)> = st.active.clone().into_iter().collect();
    let n = b.len(act.len());
    act.resize(n, (String::new(), 0.0));
    for (q, t) in &mut act {
        b.s(q);
        b.f(t);
    }
    st.active = act.into_iter().collect();
    let mut e = st.ending.unwrap_or(-1.0);
    b.f(&mut e);
    st.ending = (e >= 0.0).then_some(e);
    b.f(&mut st.played);
    let mut hap: Vec<String> = s.happened.iter().cloned().collect();
    hap.sort();
    b.strs(&mut hap);
    s.happened = hap.into_iter().collect();
    if old {
        return;
    }

    // ── 野生动物：每群少了几只 ──
    let mut lost: Vec<(u32, (u32, u32))> = wd.lost.iter().map(|l| (*l.0, *l.1)).collect();
    let n = b.len(lost.len());
    lost.resize(n, Default::default());
    for (k, (a, t)) in &mut lost {
        b.u(k);
        b.u(a);
        b.u(t);
    }
    wd.lost = lost.into_iter().collect();
}

pub fn pack(s: &mut Sim, pp: &mut People, wd: &mut Wild, st: &mut Story, pl: &mut Player) -> Vec<u8> {
    let mut b = Bin::writer();
    b.u(&mut { MAGIC });
    walk(&mut b, s, pp, wd, st, pl, MAGIC);
    b.u(&mut { MAGIC });
    let h = digest(&table(&b.d), &b.d);
    b.d.extend(h.to_le_bytes());
    b.d
}
/// 文件开头的材料表
fn table(d: &[u8]) -> Vec<String> {
    let mut b = Bin::reader(d.to_vec());
    let mut v = vec![];
    b.u(&mut 0);
    b.strs(&mut v);
    v
}
/// 校验码，连同材料表一起算；存档坏了一个字节也能看出来
fn digest(names: &[String], d: &[u8]) -> u64 {
    let names = names.iter().flat_map(|m| m.bytes().chain([0]));
    names.chain(d.iter().copied()).fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
pub fn unpack(pg: Arc<Program>, mut d: Vec<u8>) -> Result<(Sim, People, Wild, Story, Player), String> {
    let n = d.len().saturating_sub(8);
    let end = d.split_off(n);
    if end != digest(&table(&d), &d).to_le_bytes() {
        return Err("存档已损坏".into());
    }
    let mut b = Bin::reader(d);
    let mut m = 0;
    b.u(&mut m);
    let magic = m;
    if ![MAGIC, BODILESS, UNFALLEN, UNTIMED, OLD].contains(&magic) {
        return Err("存档是旧版本或已损坏".into());
    }
    let mut s = Sim::vacant(pg, "island");
    let mut pp = People::new(&mut s);
    let mut wd = Wild::new(&s);
    let mut st = Story::new(false);
    let mut pl = Player { pos: Vec3::ZERO, yaw: 0.0, pitch: 0.0, tool: 0, state: Body::default() };
    walk(&mut b, &mut s, &mut pp, &mut wd, &mut st, &mut pl, magic);
    b.u(&mut m);
    if b.bad || m != magic {
        return Err("存档不完整".into());
    }
    s.field.wake_all();
    s.rebuild();
    Ok((s, pp, wd, st, pl))
}
/// 先写临时文件再改名，写到一半断电也不会毁掉旧存档
pub fn write(path: &str, d: &[u8]) -> std::io::Result<()> {
    if let Some(p) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(p)?;
    }
    let tmp = format!("{path}.tmp");
    std::fs::write(&tmp, d)?;
    std::fs::rename(&tmp, path)
}

/// 在后台写存档的人。硬盘忙、杀毒软件要先查一遍的时候，画面不跟着停
#[derive(Default)]
pub struct Desk(Option<std::thread::JoinHandle<std::io::Result<()>>>);
impl Desk {
    /// 交出去就回来。上一份还没写完就先等它，两份不会写乱
    pub fn send(&mut self, path: &str, d: Vec<u8>) -> std::io::Result<()> {
        self.finish()?;
        let path = path.to_string();
        self.0 = Some(std::thread::Builder::new().name("save".into()).spawn(move || {
            engine::base::os::later();
            write(&path, &d)
        })?);
        Ok(())
    }
    /// 写完了没有；没写成时说明原因，只说一次
    pub fn check(&mut self) -> std::io::Result<()> {
        if self.0.as_ref().is_some_and(|h| h.is_finished()) { self.finish() } else { Ok(()) }
    }
    /// 等手上这份写完
    pub fn finish(&mut self) -> std::io::Result<()> {
        self.0.take().map_or(Ok(()), |h| h.join().unwrap_or_else(|_| Err(std::io::Error::other("写到一半出错"))))
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_one_wins_and_errors_are_told() {
        let dir = std::env::temp_dir().join(format!("lulu-desk-{}", std::process::id()));
        let path = dir.join("a.sav").to_string_lossy().to_string();
        let mut w = Desk::default();
        (0..20u8).for_each(|k| w.send(&path, vec![k; 5000]).unwrap());
        w.finish().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), vec![19; 5000]);
        // 拿文件当文件夹用，一定写不成
        w.send(&format!("{path}/b.sav"), vec![1]).unwrap();
        assert!(w.finish().is_err() && w.finish().is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
