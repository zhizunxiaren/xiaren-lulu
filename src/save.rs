//! 存档：世界部分交给引擎，这里接着写玩家、人物和剧情，并负责校验和落盘。
use std::sync::Arc;

use engine::base::math::*;
use engine::content::lang::Program;
use engine::world::sim::Sim;
use engine::world::store::{self, Bin};

use crate::bag::{self, Bag, Left};
use crate::body::Body;
use crate::people::People;
use crate::story::Story;
use crate::wild::Wild;

const MAGIC: u32 = 0x4c55_4c38;
/// 0.10 到 0.12 的格式：变过的地表每格把所有数都写全
const WORDY: u32 = 0x4c55_4c37;
/// 0.9 的格式：没有伤势和背包
const BAGLESS: u32 = 0x4c55_4c36;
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
    [OLD, UNTIMED, UNFALLEN, BODILESS, BAGLESS, WORDY].iter().any(|m| d.starts_with(&m.to_le_bytes()))
}

#[derive(Default)]
pub struct Player {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub tool: usize,
    pub state: Body,
    /// 吃饱了还能顶多少秒
    pub fed: f32,
    /// 上次歇的地方
    pub rest: Option<Vec3>,
    pub bag: Bag,
    /// 倒下时留在各处的背包
    pub left: Vec<Left>,
}

fn frame(b: &mut Bin, x: &mut Body, magic: u32) {
    let n = if magic >= WORDY { 5 } else if magic == BAGLESS { 4 } else { 0 };
    x.kept().into_iter().take(n).for_each(|v| b.f(v));
}
fn walk(b: &mut Bin, s: &mut Sim, pp: &mut People, wd: &mut Wild, st: &mut Story, pl: &mut Player, magic: u32) {
    let old = magic == OLD;
    let map = store::names(b, s);
    let pg = s.pg.clone();
    b.v3(&mut pl.pos);
    b.f(&mut pl.yaw);
    b.f(&mut pl.pitch);
    b.n(&mut pl.tool);
    frame(b, &mut pl.state, magic);
    if old {
        store::old_world(b, s, &map);
    } else {
        // 存档之后材料表添过、插过，都按名字对回来
        b.relabel(map, &pg);
        b.unfallen = magic < BODILESS;
        b.wordy = magic < MAGIC;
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
        frame(b, &mut body, magic);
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
    // 硝石化进水里，原来叫另一个名字
    s.happened = hap.into_iter().map(|h| if h == "melt_niter" { "melt_saltpeter".into() } else { h }).collect();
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
    if magic < WORDY {
        return;
    }

    // ── 背包，和倒下时留在外面的 ──
    b.f(&mut pl.fed);
    let mut known = pl.rest.is_some();
    b.b(&mut known);
    let mut rest = pl.rest.unwrap_or_default();
    b.v3(&mut rest);
    pl.rest = known.then_some(rest);
    bag::keep(b, &mut pl.bag.items);
    bag::keep(b, &mut pl.bag.worn);
    bag::keep_left(b, &mut pl.left);
}

pub fn pack(s: &mut Sim, pp: &mut People, wd: &mut Wild, st: &mut Story, pl: &mut Player) -> Vec<u8> {
    draft(s, pp, wd, st, pl).done()
}
/// 一份内容已经定下、还没写成字节的存档，可以拿到后台去收尾
pub struct Draft(Bin);
pub fn draft(s: &mut Sim, pp: &mut People, wd: &mut Wild, st: &mut Story, pl: &mut Player) -> Draft {
    let mut b = Bin::draft();
    b.u(&mut { MAGIC });
    walk(&mut b, s, pp, wd, st, pl, MAGIC);
    b.u(&mut { MAGIC });
    Draft(b)
}
impl Draft {
    pub fn done(self) -> Vec<u8> {
        let mut d = self.0.finish();
        let h = digest(&table(&d), &d);
        d.extend(h.to_le_bytes());
        d
    }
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
pub fn unpack(pg: Arc<Program>, d: Vec<u8>) -> Result<Loaded, String> {
    unpack_on(pg, d, "island")
}
/// 放回哪片场地。只有同一片场地存下来的才对得上
pub fn unpack_on(pg: Arc<Program>, mut d: Vec<u8>, land: &str) -> Result<Loaded, String> {
    if !whole(&d) {
        return Err("存档已损坏".into());
    }
    d.truncate(d.len() - 8);
    let mut b = Bin::reader(d);
    let mut m = 0;
    b.u(&mut m);
    let magic = m;
    if ![MAGIC, WORDY, BAGLESS, BODILESS, UNFALLEN, UNTIMED, OLD].contains(&magic) {
        return Err("存档是旧版本或已损坏".into());
    }
    let mut s = Sim::vacant(pg, land);
    let mut pp = if land == "lab" { People::default() } else { People::new(&mut s) };
    let mut wd = Wild::new(&s);
    let mut st = Story::new(land != "island");
    let mut pl = Player::default();
    walk(&mut b, &mut s, &mut pp, &mut wd, &mut st, &mut pl, magic);
    b.u(&mut m);
    if b.bad || m != magic {
        return Err("存档不完整".into());
    }
    // 新的存档一片片放回来时，变过的地方已经叫醒了；全部叫醒的话，进来以后头两秒每一步都要多算好几毫秒
    if magic == OLD {
        s.field.wake_all();
    }
    s.rebuild();
    Ok((s, pp, wd, st, pl))
}
/// 校验码对得上，没有坏
fn whole(d: &[u8]) -> bool {
    let (a, end) = d.split_at(d.len().saturating_sub(8));
    end == digest(&table(a), a).to_le_bytes()
}
/// 上一份存档放在哪
fn before(path: &str) -> String {
    format!("{path}.bak")
}
/// 先写临时文件再改名，写到一半断电也不会毁掉旧存档。原来那份留作“上一份”
pub fn write(path: &str, d: &[u8]) -> std::io::Result<()> {
    if let Some(p) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(p)?;
    }
    if let Err(e) = put(path, d, true) {
        // 写了一半的留着只会占地方
        let _ = std::fs::remove_file(format!("{path}.tmp"));
        return Err(e);
    }
    Ok(())
}
fn put(path: &str, d: &[u8], keep: bool) -> std::io::Result<()> {
    let tmp = format!("{path}.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, d)?;
        // 真的落到硬盘上再改名，不然断电以后文件在、内容是空的
        f.sync_all()?;
    }
    // 坏了的不留，免得把好的那份顶掉。留不成也不耽误存新的
    if let Some(old) = keep.then(|| std::fs::read(path).ok()).flatten().filter(|o| whole(o)) {
        let _ = put(&before(path), &old, false);
    }
    // 杀毒软件正在查的时候改不了名，过一会儿就好
    let mut left = 5;
    loop {
        match std::fs::rename(&tmp, path) {
            Err(_) if left > 0 => left -= 1,
            r => return r,
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}
/// 存不了的原因，说成玩家看得懂、知道怎么办的话
pub fn plain(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::StorageFull | K::QuotaExceeded => "硬盘满了，腾出一点空间就会接着存".into(),
        K::PermissionDenied | K::ReadOnlyFilesystem => "游戏文件夹里不让写东西，把游戏挪到桌面这样的地方，或者去掉文件夹的“只读”".into(),
        _ => e.to_string(),
    }
}
type Loaded = (Sim, People, Wild, Story, Player);
/// 读一份存档；坏了就用上一份，并说明白
pub fn read(pg: Arc<Program>, path: &str) -> Result<(Loaded, Option<String>), String> {
    let why = match std::fs::read(path) {
        Err(e) => plain(&e),
        Ok(d) if d.is_empty() || !whole(&d) => "存档已损坏".into(),
        Ok(d) => {
            // 旧存档读进来以后会存成新格式，先留一份原样的
            if is_old(&d) {
                let _ = std::fs::copy(path, format!("{path}.old"));
            }
            // 没有坏却读不出来，多半是更新的版本写的，原样留着
            return Ok((unpack(pg, d)?, None));
        }
    };
    let last = before(path);
    let Some(got) = std::fs::read(&last).ok().and_then(|d| unpack(pg, d).ok()) else { return Err(why) };
    let ago = std::fs::metadata(&last).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    // 坏的那份挪开，换成好的
    let _ = std::fs::rename(path, format!("{path}.bad"));
    let _ = std::fs::copy(&last, path);
    let ago = ago.map_or(String::new(), |t| match t.as_secs() / 60 {
        m @ 0..60 => format!("，是 {} 分钟前的", m.max(1)),
        m @ 60..2880 => format!("，是 {} 小时前的", m / 60),
        m => format!("，是 {} 天前的", m / 1440),
    });
    Ok((got, Some(format!("最近的存档坏了，已经换成上一份{ago}"))))
}

/// 在后台写存档的人。硬盘忙、杀毒软件要先查一遍的时候，画面不跟着停
#[derive(Default)]
pub struct Desk(Option<std::thread::JoinHandle<std::io::Result<()>>>);
impl Desk {
    /// 交出去就回来，d 是怎么得到要写的内容，也在后台做。上一份还没写完就先等它，两份不会写乱
    pub fn send(&mut self, path: &str, d: impl FnOnce() -> Vec<u8> + Send + 'static) -> std::io::Result<()> {
        self.finish()?;
        let path = path.to_string();
        self.0 = Some(std::thread::Builder::new().name("save".into()).spawn(move || {
            engine::base::os::later();
            write(&path, &d())
        })?);
        Ok(())
    }
    /// 手上还有一份没交代
    pub fn busy(&self) -> bool {
        self.0.is_some()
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
        (0..20u8).for_each(|k| w.send(&path, move || vec![k; 5000]).unwrap());
        w.finish().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), vec![19; 5000]);
        // 前一份留着；坏了的不会顶掉它
        assert!(!std::path::Path::new(&before(&path)).exists(), "校验不过的也留了");
        // 拿文件当文件夹用，一定写不成
        w.send(&format!("{path}/b.sav"), || vec![1]).unwrap();
        assert!(w.finish().is_err() && w.finish().is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
