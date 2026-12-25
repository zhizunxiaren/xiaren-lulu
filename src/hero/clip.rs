//! 动作片段：内容文件里写好的动作，叠在实时算出来的身子上。人、羊、野兽都能用。
//!
//! 一条片段只写它要管的部位，没写的照旧由实时的那一套去算，所以走着也能挥手。写法见 content/moves.lulu 开头。
//! 别的软件做的动作只要能换成“时刻加三个数”，就能直接写进那个文件，程序不用改。
use super::smooth;
use engine::base::math::*;
use engine::content::lang::{Program, Schema};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, RwLock};

/// 叠加的部位，三个数各是什么见 moves.lulu
const PARTS: [&str; 5] = ["hips", "chest", "head", "tail", "face"];
/// 手的位置从哪里量起
const FROM: [&str; 3] = ["shoulder", "head", "knee"];
/// 定义里能写的字段，和 src/content.rs 里登记的一致
const FIELDS: Schema = Schema { kinds: &[("clip", &["len", "cycle", "fade", "hips", "chest", "head", "tail", "face", "right", "left"])], links: &[] };

#[derive(Clone, Debug, PartialEq)]
struct Key {
    t: f32,
    /// 从 FROM 里的哪一处量
    from: usize,
    v: Vec3,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub name: String,
    pub len: f32,
    /// 一直做的时候反复走这一段
    cycle: Option<(f32, f32)>,
    /// 融进来、融出去各要多久
    fade: (f32, f32),
    parts: [Vec<Key>; PARTS.len()],
    /// 0 是左手，1 是右手
    hands: [Vec<Key>; 2],
}
/// 手该在哪：几处起点各占几成，再加上各自坐标里的偏移
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    share: [f32; FROM.len()],
    off: [Vec3; FROM.len()],
}
impl Spot {
    /// frames 依次是肩、头、膝：原点、朝向、一个单位多长（米）。s 是哪一侧，左边是 -1
    pub(super) fn place(&self, frames: &[(Vec3, Quat, f32); FROM.len()], s: f32) -> Vec3 {
        // 起点按占的成数合起来，成数加起来是 1
        (0..FROM.len()).map(|i| frames[i].0 * self.share[i] + frames[i].1 * (self.off[i] * vec3(s, 1.0, -1.0) * frames[i].2)).sum()
    }
}
/// 这些关键帧在 t 时刻各占多少。三次曲线，经过每一帧时不停顿；头尾和循环的接头处停一下
fn weigh(keys: &[Key], cycle: Option<(f32, f32)>, t: f32, mut add: impl FnMut(&Key, f32)) {
    let n = keys.partition_point(|k| k.t <= t);
    if n == 0 || n == keys.len() {
        return add(&keys[n.min(keys.len() - 1)], 1.0);
    }
    let (a, b) = (n - 1, n);
    let h = keys[b].t - keys[a].t;
    let u = (t - keys[a].t) / h;
    add(&keys[a], 1.0 - u * u * (3.0 - 2.0 * u));
    add(&keys[b], u * u * (3.0 - 2.0 * u));
    let seam = |t: f32| cycle.is_some_and(|c| t == c.0 || t == c.1);
    for (i, k) in [(a, u * (1.0 - u) * (1.0 - u)), (b, -u * u * (1.0 - u))] {
        if i > 0 && i + 1 < keys.len() && !seam(keys[i].t) {
            let k = k * h / (keys[i + 1].t - keys[i - 1].t);
            add(&keys[i + 1], k);
            add(&keys[i - 1], -k);
        }
    }
}
impl Clip {
    fn part(&self, n: usize, t: f32) -> Vec3 {
        let mut v = Vec3::ZERO;
        weigh(&self.parts[n], self.cycle, t, |k, w| v += k.v * w);
        v
    }
    fn hand(&self, k: usize, t: f32) -> Spot {
        let mut o = Spot::default();
        weigh(&self.hands[k], self.cycle, t, |k, w| {
            o.share[k.from] += w;
            o.off[k.from] += k.v * w;
        });
        o
    }
}
/// 一整套动作，按名字找
#[derive(Default, Debug)]
pub struct Moves(BTreeMap<String, Arc<Clip>>);
impl Moves {
    /// 读出内容里的所有片段；写错的连文件和行号一起说清
    pub fn read(pg: &Program) -> Result<Moves, Vec<String>> {
        let (mut all, mut bad) = (BTreeMap::new(), vec![]);
        for d in pg.defs("clip") {
            let mut wrong = |s: String| bad.push(format!("{}:{} 动作 `{}`：{s}", d.file, d.line, d.name));
            let pair = |k: &str| -> Option<(f32, f32)> {
                let v: Vec<f32> = d.str(k).split_whitespace().filter_map(|x| x.parse().ok()).collect();
                (v.len() == 2).then(|| (v[0], v[1]))
            };
            let len = d.num("len", 0.0);
            if len <= 0.0 {
                wrong("要写 len，这个动作有多少秒".into());
                continue;
            }
            let cycle = pair("cycle");
            if !d.str("cycle").is_empty() && cycle.is_none_or(|(a, b)| a < 0.0 || b <= a || b > len) {
                wrong("cycle 要写成“从几秒 到几秒”，都在 len 以内".into());
                continue;
            }
            let mut track = |name: &str, hand: bool| -> Vec<Key> {
                let mut keys: Vec<Key> = vec![];
                for line in d.lines(name) {
                    let mut w: Vec<&str> = line.split_whitespace().collect();
                    let named = (hand && w.len() == 5).then(|| w.remove(1));
                    let from = named.map_or(Some(0), |x| FROM.iter().position(|f| *f == x));
                    let v: Vec<f32> = w.iter().filter_map(|x| x.parse().ok()).filter(|x: &f32| x.is_finite()).collect();
                    match from {
                        Some(from) if v.len() == 4 && w.len() == 4 && (0.0..=len).contains(&v[0]) && keys.last().is_none_or(|k| k.t < v[0]) => keys.push(Key { t: v[0], from, v: vec3(v[1], v[2], v[3]) }),
                        _ => wrong(format!("{name} 里的“{line}”看不懂。要写成“时刻 三个数”，时刻一个比一个晚、不超过 len")),
                    }
                }
                // 循环的两头要对得上，不然每转一圈就跳一下
                if let (Some((a, b)), false) = (cycle, keys.is_empty()) {
                    let at = |t: f32| {
                        let mut o = [Vec3::ZERO; 2 * FROM.len()];
                        weigh(&keys, cycle, t, |k, w| {
                            o[k.from] += k.v * w;
                            o[FROM.len() + k.from] += Vec3::X * w;
                        });
                        o
                    };
                    if at(a).iter().zip(at(b)).any(|(x, y)| x.distance(y) > 1e-3) {
                        wrong(format!("{name} 在 cycle 的开头和末尾不一样，循环起来会跳"));
                    }
                }
                keys
            };
            let parts = PARTS.map(|p| track(p, false));
            let hands = ["left", "right"].map(|p| track(p, true));
            all.insert(d.name.clone(), Arc::new(Clip { name: d.name.clone(), len, cycle, fade: pair("fade").unwrap_or((0.16, 0.24)), parts, hands }));
        }
        if bad.is_empty() { Ok(Moves(all)) } else { Err(bad) }
    }
    pub fn get(&self, name: &str) -> Option<&Arc<Clip>> {
        self.0.get(name)
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(|k| k.as_str())
    }
}
/// 现在用的这一套。一开始是程序自带的，改了内容文件就换新的
static NOW: LazyLock<RwLock<Arc<Moves>>> = LazyLock::new(|| {
    let own = [("moves.lulu".to_string(), include_str!("../../content/moves.lulu").to_string())];
    let pg = Program::compile(&own, &FIELDS).unwrap_or_else(|e| panic!("自带的动作编译不过：{:?}", e.iter().map(|e| &e.msg).collect::<Vec<_>>()));
    RwLock::new(Arc::new(Moves::read(&pg).unwrap_or_else(|e| panic!("自带的动作写错了：{e:?}"))))
});
fn now() -> Arc<Moves> {
    NOW.read().unwrap_or_else(|e| e.into_inner()).clone()
}
/// 换成这份内容里的动作。有写错的就整套不换，把错处还回去
pub fn learn(pg: &Program) -> Result<(), Vec<String>> {
    let m = Moves::read(pg)?;
    if !m.0.is_empty() {
        *NOW.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(m);
    }
    Ok(())
}

/// 这一刻所有片段叠起来的样子。身子那几样是加上去的，手是往那边带
#[derive(Clone, Debug, Default)]
pub struct Pose {
    pub hips: Vec3,
    pub chest: Vec3,
    pub head: Vec3,
    pub tail: Vec3,
    pub face: Vec3,
    /// 左手、右手：依次往这些地方带，各带几成
    hands: [Vec<(f32, Spot)>; 2],
}
impl Pose {
    /// 手（或前蹄）从 at 出发，被片段带到哪。most 是最多听片段几成
    pub(super) fn hand(&self, k: usize, at: Vec3, most: f32, frames: &[(Vec3, Quat, f32); FROM.len()]) -> Vec3 {
        self.hands[k].iter().fold(at, |p, (w, o)| p.lerp(o.place(frames, k as f32 * 2.0 - 1.0), w * most))
    }
    /// 四条腿的第 n 条腿（左前、右前、左后、右后）的蹄子。片段里的手管前面两只，一条腿长 leg 米。
    /// 走得越开（go）越听步子的，不会抬着前蹄跑
    pub(super) fn fore(&self, n: usize, foot: Vec3, go: f32, top: Vec3, q: Quat, leg: f32) -> Vec3 {
        if n < 2 && self.moves(n) { self.hand(n, foot, 1.0 - go, &[(top, q, leg); FROM.len()]) } else { foot }
    }
    pub(super) fn moves(&self, k: usize) -> bool {
        !self.hands[k].is_empty()
    }
}
struct Layer {
    clip: Arc<Clip>,
    t: f32,
    /// 融进来几成，直线走
    w: f32,
    /// 还在做；否则正在融出去
    on: bool,
    /// 有人一直按着才继续
    held: bool,
}
/// 一个身子正在放的片段。后放的盖在先放的上面，进出都是渐渐融过去
#[derive(Default)]
pub struct Playing {
    layers: Vec<Layer>,
}
impl Playing {
    /// 放一遍。正在放同一条时从头再来，旧的那条融出去
    pub fn play(&mut self, name: &str) {
        self.put(name, false);
    }
    fn put(&mut self, name: &str, held: bool) {
        let Some(clip) = now().get(name).cloned() else { return };
        self.layers.iter_mut().filter(|l| l.clip.name == name).for_each(|l| l.on = false);
        if self.layers.len() >= 6 {
            self.layers.remove(0);
        }
        self.layers.push(Layer { clip, t: 0.0, w: 0.0, on: true, held });
    }
    /// on 的时候一直做，不 on 了就融出去。每一帧都要说
    pub fn hold(&mut self, name: &str, on: bool) {
        match self.layers.iter_mut().rev().find(|l| l.held && l.clip.name == name) {
            Some(l) => l.on = on,
            None if on => self.put(name, true),
            None => {}
        }
    }
    /// 不做了，融出去
    pub fn stop(&mut self, name: &str) {
        self.layers.iter_mut().filter(|l| l.clip.name == name).for_each(|l| l.on = false);
    }
    pub fn busy(&self, name: &str) -> bool {
        self.layers.iter().any(|l| l.on && l.clip.name == name)
    }
    pub fn update(&mut self, dt: f32) {
        for l in &mut self.layers {
            l.t += dt;
            match l.clip.cycle {
                Some((a, b)) if l.held && l.t >= b => l.t = a + (l.t - a) % (b - a),
                _ => l.t = l.t.min(l.clip.len),
            }
            if !l.held && l.t >= l.clip.len - l.clip.fade.1 {
                l.on = false;
            }
            let (i, o) = l.clip.fade;
            l.w = (l.w + if l.on { dt / i.max(1e-3) } else { -dt / o.max(1e-3) }).clamp(0.0, 1.0);
        }
        self.layers.retain(|l| l.on || l.w > 0.0);
    }
    /// tooled：右手握着工具。只用右手的动作换左手做，两只手的照旧
    pub fn pose(&self, tooled: bool) -> Pose {
        let mut o = Pose::default();
        for l in &self.layers {
            let w = smooth(0.0, 1.0, l.w);
            for (n, v) in [&mut o.hips, &mut o.chest, &mut o.head, &mut o.tail, &mut o.face].into_iter().enumerate() {
                if !l.clip.parts[n].is_empty() {
                    *v = v.lerp(l.clip.part(n, l.t), w);
                }
            }
            let swap = tooled && l.clip.hands[0].is_empty();
            for k in 0..2 {
                let from = if swap { 1 - k } else { k };
                if !l.clip.hands[from].is_empty() {
                    o.hands[k].push((w, l.clip.hand(from, l.t)));
                }
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(s: &str) -> Result<Moves, Vec<String>> {
        Moves::read(&Program::compile(&[("t.lulu".into(), s.into())], &FIELDS).map_err(|e| e.into_iter().map(|e| e.msg).collect::<Vec<_>>()).unwrap())
    }
    /// 写错的地方要说得清：少了时长、数不对、循环接不上、起点不认识
    #[test]
    fn mistakes_are_named() {
        for (s, say) in [
            (r#"clip a "甲" { hips = ["0 0 0 0"]; }"#, "len"),
            (r#"clip a "甲" { len = 1; hips = ["0 0 0"]; }"#, "看不懂"),
            (r#"clip a "甲" { len = 1; hips = ["0.5 0 0 0", "0.2 0 0 0"]; }"#, "看不懂"),
            (r#"clip a "甲" { len = 1; right = ["0 toe 0 0 0"]; }"#, "看不懂"),
            (r#"clip a "甲" { len = 1; cycle = "0 1"; hips = ["0 0 0 0", "1 0 1 0"]; }"#, "会跳"),
            (r#"clip a "甲" { len = 1; cycle = "0.5 3"; }"#, "cycle"),
        ] {
            let e = read(s).expect_err(s);
            assert!(e[0].contains(say) && e[0].contains("t.lulu:1"), "{e:?}");
        }
    }
    /// 关键帧处正好是写的数，中间不断开，也不会冲出去太多；换起点时成数加起来总是 1
    #[test]
    fn curves_pass_through_the_keys() {
        let m = read(r#"clip a "甲" { len = 1; hips = ["0 0 0 0", "0.3 0 1 0", "0.5 0 0.8 0", "1 0 0 0"]; right = ["0 0 0 1", "0.4 head 1 0 0", "1 knee 0 1 0"]; }"#).unwrap();
        let c = m.get("a").unwrap();
        for (t, y) in [(0.0, 0.0), (0.3, 1.0), (0.5, 0.8), (1.0, 0.0)] {
            assert!((c.part(0, t).y - y).abs() < 1e-4);
        }
        let mut last = c.part(0, 0.0).y;
        for i in 1..=1000 {
            let t = i as f32 / 1000.0;
            let y = c.part(0, t).y;
            assert!((y - last).abs() < 0.008 && (-0.05..1.12).contains(&y), "{t}：{last} 到 {y}");
            last = y;
            assert!((c.hand(1, t).share.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
    }
}
