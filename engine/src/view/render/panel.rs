//! 耗时面板和日志：每 10 秒往文件里写一段，玩一次就有真实的数字。
//! 名字前有点的段落，时间已经算在它外面那一段里。
use std::io::Write;

use super::*;
use crate::base::meter::{self, add, Spans};
use crate::base::os::{self, Screen};

const EVERY: f32 = 10.0;
/// 忙了这么多毫秒还没画完，就算卡了一下
const SLOW: f32 = 12.0;

pub struct Panel {
    /// 显不显示在画面上。日志一直写
    pub on: bool,
    cpu: Meter,
    /// 这一段日志里的每一帧
    frames: Vec<Took>,
    /// 刚画完的一帧各段花的时间；它一共多长，要到下一帧开头才知道
    done: Spans,
    /// 正在画的一帧、刚画完的一帧所在的核
    core: Core,
    now: Core,
    cycles: Option<u64>,
    /// 屏幕换到第几次了；刚画完的一帧里它换了几次、合成器拼了几次
    screen: Option<Screen>,
    turns: Option<Turns>,
    since: f32,
    age: f32,
    /// 刚画完的一帧跑了多少周期
    spent: Option<u64>,
    /// 刚画完的是第几次画；这一段里每次画显卡忙了多久
    turn: u32,
    gpu: Vec<Drawn>,
    /// 上一段结束时整台机器忙了多久
    busy: Option<os::Busy>,
    /// 最近一段的帧耗时：中位数、最慢的百分之一
    last: (f32, f32),
    log: Option<Log>,
    /// 这一段里窗口出过的事，和是什么时候
    events: Vec<(f32, String)>,
}
/// 要写的一行；或者去问显卡现在怎么样，写下它说的
enum Line {
    Say(String),
    Ask,
}
/// 在后台写日志的人。硬盘忙、杀毒软件要先查一遍的时候，画面不跟着停
struct Log(Option<std::sync::mpsc::Sender<Line>>, Option<std::thread::JoinHandle<()>>);
impl Log {
    /// 上一次运行的日志改名留一份。写不了文件时是 None
    fn open(path: &str) -> Option<Log> {
        let (tx, rx) = std::sync::mpsc::channel::<Line>();
        let path = path.to_string();
        let job = move || {
            os::later();
            let _ = std::fs::rename(&path, format!("{path}.old"));
            let Ok(mut f) = std::fs::File::create(&path) else { return };
            let mut gauge = None;
            for l in rx {
                let s = match l {
                    Line::Say(s) => s,
                    Line::Ask => match gauge.get_or_insert_with(os::Gauge::open) {
                        Some(g) => g.read(),
                        None => continue,
                    },
                };
                let _ = writeln!(f, "{s}");
            }
        };
        std::thread::Builder::new().name("log".into()).spawn(job).ok().map(|h| Log(Some(tx), Some(h)))
    }
}
impl Drop for Log {
    /// 退出前把手上的写完
    fn drop(&mut self) {
        self.0 = None;
        self.1.take().map(|h| h.join());
    }
}
/// 一帧用了多少毫秒，处理器跑了多少周期，时间花在哪
struct Took {
    ms: f32,
    cycles: Option<u64>,
    spans: Spans,
    core: Core,
    /// 从上一帧等完屏幕到这一帧等完，屏幕换了几次、合成器拼了几次
    turns: Option<Turns>,
    /// 这是第几次画；等画布时排在前面的几张里，显卡画得最久的一张用了多少毫秒
    turn: u32,
    gpu: Option<f32>,
}
/// 两次等完屏幕之间，屏幕那一头走了多少
#[derive(Clone, Copy)]
struct Turns {
    /// 系统数的：屏幕换了几次、合成器拼了几次
    shown: u64,
    made: u64,
    /// 按换画面的时刻算，过了几拍
    beats: f32,
}
impl Took {
    /// 除掉等屏幕，真正在忙的毫秒数
    fn busy(&self) -> f32 {
        self.ms - self.spans.iter().filter(|s| s.0 == "等画布").map(|s| s.1).sum::<f32>()
    }
}
/// 这一帧在哪个核上、那个核跑得多快
#[derive(Clone, Copy, Default)]
struct Core {
    id: Option<u32>,
    /// 刚从别的核搬过来
    moved: bool,
    /// 算一小段固定的题用了多少微秒，开头和结尾取慢的
    sprint: f32,
}
/// 比平常多等了半拍以上，屏幕上就会顿一下
fn late(ms: f32, usual: f32) -> bool {
    ms > usual * 1.5
}
/// 最花时间的 n 段。包在别人外面的大段不算，免得说了等于没说
fn worst(spans: &Spans, n: usize) -> String {
    let mut v: Vec<_> = spans.iter().filter(|s| !["更新", "画"].contains(&s.0) && s.1 >= 0.1).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.iter().take(n).map(|s| format!("{} {:.1}", s.0, s.1)).collect::<Vec<_>>().join("  ")
}
/// 这一帧里没有哪一段认领的时间
fn lost(t: &Took) -> f32 {
    t.ms - t.spans.iter().filter(|s| !s.0.starts_with('·')).map(|s| s.1).sum::<f32>()
}
/// 看得出来的停顿逐次记下：什么时候、多久、忙在哪。另外数一数等屏幕多等了一拍的帧，
/// 紧接着的一帧马上补回来的，说明屏幕没有真的少换一次
fn hitches(f: &[Took], usual: f32, start: f32) -> String {
    let (mut at, mut out, mut long) = (start, String::new(), vec![]);
    let (mut waits, mut caught) = (0, 0);
    for (k, t) in f.iter().enumerate() {
        at += t.ms / 1000.0;
        if t.busy() > SLOW {
            long.push((at, t));
        } else if late(t.ms, usual) {
            waits += 1;
            caught += f.get(k + 1).is_some_and(|n| n.ms < usual * 0.6) as u32;
        }
    }
    // 只写最长的几次，按发生的先后
    let all = long.len();
    long.sort_by(|a, b| b.1.ms.total_cmp(&a.1.ms));
    long.truncate(8);
    long.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (at, t) in long {
        out += &format!("\n  停顿 {}:{:05.2}　{:.1} 毫秒：{}  没量到的 {:.1}", at as u32 / 60, at % 60.0, t.ms, worst(&t.spans, 5), lost(t).max(0.0));
    }
    if all > 8 {
        out += &format!("\n  这样的停顿一共 {all} 次");
    }
    if waits > 0 {
        out += &format!("\n  不忙却晚了一拍的 {waits} 帧，其中下一帧马上补回来的 {caught} 帧");
    }
    out
}
/// 窗口出过的事，一件一行太长，排成一行
fn happened(l: &[(f32, String)]) -> String {
    if l.is_empty() {
        return String::new();
    }
    let one = |(at, s): &(f32, String)| format!("{}:{:05.2} {s}", *at as u32 / 60, at % 60.0);
    let more = if l.len() > 16 { format!("……一共 {} 件", l.len()) } else { String::new() };
    format!("\n  窗口动静　{}{more}", l.iter().take(16).map(one).collect::<Vec<_>>().join("；"))
}
/// 显卡用了一拍的这么多还没画完，下一张就多半赶不上了
const HEAVY: f32 = 0.8;

/// 不忙却晚的帧，晚在哪一头。先看显卡是不是超时了；不是的话，再看屏幕按时刻走了几拍。
/// 系统数的次数只抄下来参考：程序独占屏幕时，它数的就是程序交了几张，永远对得上，看不出漏没漏
fn screen(f: &[Took], usual: f32, start: f32, hz: f32) -> String {
    let all: Vec<Turns> = f.iter().filter_map(|t| t.turns).collect();
    let mut out = String::new();
    if !all.is_empty() {
        let (shown, made) = all.iter().fold((0, 0), |a, b| (a.0 + b.shown, a.1 + b.made));
        let beats: f32 = all.iter().map(|t| t.beats).sum();
        let uneven = all.iter().filter(|t| (t.beats - t.beats.round()).abs() > 0.1).count();
        out = format!("\n  屏幕每秒换 {hz:.2} 次；这一段按时刻走了 {beats:.0} 拍（不是整拍的 {uneven} 帧），系统数到换了 {shown} 次、合成 {made} 次，这个程序交了 {} 帧", f.len());
    }
    let (mut at, mut when) = (start, vec![]);
    let (mut heavy, mut top) = (0, 0.0f32);
    let (mut both, mut own, mut odd) = (0, 0, 0);
    for t in f {
        at += t.ms / 1000.0;
        if !late(t.ms, usual) || t.busy() > SLOW {
            continue;
        }
        if let Some(g) = t.gpu.filter(|g| *g > usual * HEAVY) {
            heavy += 1;
            top = top.max(g);
            continue;
        }
        when.push(format!("{at:.2}"));
        match t.turns {
            Some(n) if n.beats > 1.5 && (n.made as f32) < n.beats - 0.5 => both += 1,
            Some(n) if n.beats > 1.5 => own += 1,
            Some(_) => odd += 1,
            None => {}
        }
    }
    if heavy > 0 {
        out += &format!("\n  不忙却晚的帧里，显卡没画完的 {heavy} 帧，显卡最长 {top:.1} 毫秒");
    }
    if !when.is_empty() {
        out += &format!("\n  {}不忙却晚的帧在第 {} 秒", if heavy > 0 { "其余" } else { "" }, when.iter().take(12).cloned().collect::<Vec<_>>().join("、"));
        if both + own + odd > 0 {
            out += &format!("：屏幕过了两拍、合成器也少拼的 {both}，屏幕过了两拍、合成器照常的 {own}，屏幕的时刻看不出来的 {odd}");
        }
    }
    out
}
/// 待得最久的核
fn usual_core(f: &[Took]) -> Option<u32> {
    let mut l: Vec<u32> = f.iter().filter_map(|t| t.core.id).collect();
    l.sort();
    l.chunk_by(|a, b| a == b).max_by_key(|c| c.len()).map(|c| c[0])
}
/// 一张交给显卡以后，过了多久动手、多久画完。晚的那些帧里也和平时一样快，就不是显卡忙不过来，是送上屏幕那一头慢；
/// 晚的帧里迟迟没动手，就是别的程序占着显卡
fn queued(f: &[Took], gpu: &[Drawn], usual: f32) -> String {
    let Some(zero) = gpu.iter().map(|d| d.start).reduce(f64::min) else { return String::new() };
    let mid = |l: &[&Drawn], of: &dyn Fn(&Drawn) -> f64, k: f32| {
        let mut v: Vec<f32> = l.iter().map(|d| (of(d) - zero) as f32).collect();
        v.sort_by(f32::total_cmp);
        rank(&v, k)
    };
    let late_on: Vec<u32> = f.iter().filter(|t| late(t.ms, usual) && t.busy() <= SLOW).map(|t| t.turn).collect();
    // 晚的那一帧等的，是前面排着的几张
    let (bad, good): (Vec<&Drawn>, Vec<&Drawn>) = gpu.iter().partition(|d| late_on.iter().any(|t| d.turn <= *t && d.turn + 2 >= *t));
    let say = |l: &[&Drawn]| format!("动手 {:.1}/{:.1}，画完 {:.1}/{:.1}", mid(l, &|d| d.start, 0.5), mid(l, &|d| d.start, 1.0), mid(l, &|d| d.end, 0.5), mid(l, &|d| d.end, 1.0));
    let mut out = format!("\n  交给显卡以后，多少毫秒（中位/最长）　平时 {}", say(&good));
    if !bad.is_empty() {
        out += &format!("；晚的帧前后 {}（{} 张）", say(&bad), bad.len());
    }
    out
}
/// 晚了的帧占多少，那时主要在忙什么，最慢的一帧是怎么回事
fn tardy(f: &[Took], usual: f32) -> String {
    let slow: Vec<&Took> = f.iter().filter(|t| late(t.ms, usual)).collect();
    let Some(top) = slow.iter().max_by(|a, b| a.ms.total_cmp(&b.ms)) else { return "没有晚的帧".into() };
    let mut sum = Spans::new();
    slow.iter().flat_map(|t| &t.spans).for_each(|(n, ms)| add(&mut sum, n, ms / slow.len() as f32));
    // 等屏幕的时候处理器本来就闲着，只和真正在算的那段时间比
    let mut pace: Vec<f32> = f.iter().filter_map(|t| Some(t.cycles? as f32 / t.busy().max(0.1))).collect();
    pace.sort_by(f32::total_cmp);
    let own = top.cycles.map_or(String::new(), |c| format!("，其中处理器真在跑的占 {:.0}%", (c as f32 / top.busy().max(0.1) / rank(&pace, 0.5).max(1.0) * 100.0).min(100.0)));
    // 平时跑一趟要多久，最慢的一帧是它的几成快
    let mut run: Vec<f32> = f.iter().map(|t| t.core.sprint).collect();
    run.sort_by(f32::total_cmp);
    let usual_run = rank(&run, 0.5);
    let speed = |t: &Took| usual_run / t.core.sprint.max(0.01);
    let limp = f.iter().filter(|t| speed(t) < 0.5).collect::<Vec<_>>();
    let limping = if limp.is_empty() || usual_run <= 0.0 {
        String::new()
    } else {
        let moved = limp.iter().filter(|t| t.core.moved).count();
        format!("\n  处理器跑不到平时一半快的有 {} 帧，其中刚换核的 {moved} 帧；最慢那帧是平时的 {:.0}%{}{}", limp.len(), (speed(top) * 100.0).min(100.0),
            top.core.id.map_or(String::new(), |c| format!("，在 {c} 号核")), if top.core.moved { "，刚换来" } else { "" })
    };
    format!("晚一拍的帧占 {:.1}%，平均忙在 {}；最慢 {:.1}{own}：{}{limping}", 100.0 * slow.len() as f32 / f.len() as f32, worst(&sum, 4), top.ms, worst(&top.spans, 6))
}
/// 从小到大排好以后，第 k（0 到 1）处的值
fn rank(v: &[f32], k: f32) -> f32 {
    v.get(((v.len() as f32 * k) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0.0)
}
impl Panel {
    /// 写不了文件也照常运行
    pub fn new(path: &str, title: &str) -> Panel {
        let p = Panel { on: false, cpu: Meter::default(), frames: vec![], done: vec![], core: Core::default(), now: Core::default(), cycles: os::cycles(), screen: os::screen(), turns: None, since: 0.0, age: 0.0, spent: None, last: (0.0, 0.0), turn: 0, gpu: vec![], busy: os::busy(), log: Log::open(path), events: vec![] };
        p.say(&format!("{title}\n每 {EVERY:.0} 秒一段。每项是“平均/最长”，单位毫秒；名字前有点的，时间已算在外面那一段里"));
        p
    }
    /// 往日志里写一行
    pub fn say(&self, s: &str) {
        if let Some(Log(Some(tx), _)) = &self.log {
            let _ = tx.send(Line::Say(s.to_string()));
        }
    }
    /// 上一帧画完以后、这一帧开始以前花的时间：处理窗口消息、存东西。
    /// own 是其中我们自己的活，其余是在等系统
    pub fn between(&mut self, ms: f32, own: f32) {
        add(&mut self.done, "窗口消息", ms);
        add(&mut self.done, "·自己处理", own);
    }
    /// 窗口出了什么事：切走、切回、换大小。和停顿对着看，就知道是不是它带来的
    pub fn note(&mut self, s: String) {
        self.events.push((self.age, s));
    }
    /// 开始歇着：把手上的先写出来，歇着的时候不记
    pub fn rest(&mut self, r: &mut Renderer) {
        if self.since > 0.5 {
            self.write(r, &|| "没画满十秒就歇了".into());
        }
        self.say("\n歇着：没人看或没人动，一秒只画五张");
    }
    /// 窗口最小化了，这段时间什么也没画，不算数
    pub fn skip(&mut self) {
        meter::take();
        self.done.clear();
        self.cycles = os::cycles();
        self.screen = os::screen();
        (self.spent, self.turns) = (None, None);
    }
    /// 出画面之前的事单独记一行，不混进每帧的统计
    pub fn started(&mut self, note: &str) {
        self.say(note);
        self.done = meter::take();
        self.done.clear();
        self.cycles = os::cycles();
        self.screen = os::screen();
        self.core = Core { id: os::core(), moved: false, sprint: os::sprint() };
    }
    /// 一帧的活干完、还没开始等屏幕时调用：看看这个核跑得多快
    pub fn sprint(&mut self) {
        self.core.sprint = self.core.sprint.max(os::sprint());
    }
    /// 每帧最后调用一次。dt 是从上一帧开头到这一帧开头的秒数，note 说明现在的画质、地点
    pub fn frame(&mut self, r: &mut Renderer, dt: f32, note: &dyn Fn() -> String) {
        let spans = std::mem::replace(&mut self.done, meter::take());
        self.cpu.frame(&self.done);
        let was = std::mem::replace(&mut self.cycles, os::cycles());
        let id = os::core();
        let next = Core { id, moved: id != self.core.id, sprint: os::sprint() };
        let core = std::mem::replace(&mut self.now, std::mem::replace(&mut self.core, next));
        self.frames.push(Took { ms: dt * 1000.0, cycles: self.spent.take(), spans, core, turns: self.turns.take(), turn: std::mem::replace(&mut self.turn, r.turn), gpu: None });
        self.spent = was.zip(self.cycles).map(|(a, b)| b.saturating_sub(a));
        let was = std::mem::replace(&mut self.screen, os::screen());
        self.turns = was.zip(self.screen).map(|(a, b)| Turns { shown: b.shown.saturating_sub(a.shown), made: b.made.saturating_sub(a.made), beats: (b.at - a.at) as f32 });
        self.gpu.append(&mut r.took);
        self.since += dt;
        self.age += dt;
        if self.since >= EVERY {
            self.write(r, note);
        }
    }
    fn write(&mut self, r: &mut Renderer, note: &dyn Fn() -> String) {
        // 最多有三张排着队，等画布等的是它们里最慢的一张
        for t in &mut self.frames {
            let near = self.gpu.iter().filter(|g| g.turn <= t.turn && g.turn + 2 >= t.turn);
            t.gpu = near.map(|g| g.ms).reduce(f32::max);
        }
        let mut f: Vec<f32> = self.frames.iter().map(|t| t.ms).collect();
        f.sort_by(f32::total_cmp);
        self.last = (rank(&f, 0.5), rank(&f, 0.99));
        let gpu = match (r.timed(), r.gpu.count()) {
            (false, _) => "不支持计时".to_string(),
            (_, 0) => "还没有数字".to_string(),
            _ => format!("合计 {:.2}  {}", r.gpu.total(), r.gpu.report()),
        };
        let machine = self.machine(r);
        let s = self.age as u32;
        self.say(&format!(
            "\n[{}:{:02}] {:.0} 帧/秒，每帧中位 {:.1}，最慢的百分之一 {:.1}，最长 {:.1}　{}\n  {}\n  显卡 {gpu}\n  处理器 {}{}{}{}{}{}",
            s / 60,
            s % 60,
            f.len() as f32 / self.since,
            self.last.0,
            self.last.1,
            rank(&f, 1.0),
            note(),
            tardy(&self.frames, self.last.0),
            self.cpu.report(),
            hitches(&self.frames, self.last.0, self.age - self.since),
            happened(&self.events),
            screen(&self.frames, self.last.0, self.age - self.since, self.screen.map_or(0.0, |x| x.hz)),
            queued(&self.frames, &self.gpu, self.last.0),
            machine
        ));
        if let (Some(Log(Some(tx), _)), true) = (&self.log, self.since > EVERY * 0.5) {
            let _ = tx.send(Line::Ask);
        }
        self.frames.clear();
        self.events.clear();
        // 最后几张下一段还要用
        self.gpu.drain(..self.gpu.len().saturating_sub(4));
        self.since = 0.0;
        self.cpu.clear();
        r.gpu.clear();
    }
    /// 整台机器有多忙、其中我们占多少；我们手上攥着多少东西。后一样只该在换地方时变，一直涨就是漏了
    fn machine(&mut self, r: &Renderer) -> String {
        let was = std::mem::replace(&mut self.busy, os::busy());
        let mut out = String::new();
        if let Some((a, b)) = was.zip(self.busy).filter(|(a, b)| b.all > a.all) {
            let of = |x: u64, y: u64| y.saturating_sub(x) as f32 * 100.0 / (b.all - a.all) as f32;
            let mut run: Vec<f32> = self.frames.iter().map(|t| t.core.sprint).collect();
            run.sort_by(f32::total_cmp);
            out += &format!("\n  整台机器的处理器忙 {:.0}%，其中我们 {:.0}%；固定的小题平时跑 {:.1} 微秒，在 {} 号核上最多", of(a.used, b.used), of(a.own, b.own), rank(&run, 0.5), usual_core(&self.frames).map_or("？".into(), |c| c.to_string()));
        }
        let (mb, n) = os::held().unwrap_or_default();
        format!("{out}\n  手上的东西　内存 {mb:.0} 兆　句柄 {n}　{}", r.stock())
    }
    pub fn draw(&self, u: &mut Ui, gpu: &Meter, timed: bool) {
        if !self.on {
            return;
        }
        // 靠右放：左上角是任务，下面是工具
        let right = u.w() - 190.0;
        let mut col = |x: f32, title: String, m: &Meter| {
            let rows: Vec<_> = m.rows.iter().filter(|r| r.now >= 0.005).collect();
            u.rect(x, 48.0, 172.0, 34.0 + rows.len() as f32 * 19.0, 8.0, [0.04, 0.045, 0.055, 0.78]);
            u.label(x + 11.0, 55.0, 14.0, [1.0, 0.82, 0.45, 1.0], &title);
            for (k, r) in rows.iter().enumerate() {
                let y = 77.0 + k as f32 * 19.0;
                u.rect(x + 78.0, y + 5.0, (r.now * 6.0).min(46.0), 8.0, 2.0, [0.35, 0.62, 0.85, 0.8]);
                u.label(x + 11.0, y, 13.0, [0.93, 0.93, 0.9, 1.0], r.name);
                let s = format!("{:.2}", r.now);
                let w = u.width(&s, 13.0);
                u.label(x + 161.0 - w, y, 13.0, [0.93, 0.93, 0.9, 1.0], &s);
            }
        };
        col(right - 180.0, if timed { format!("显卡 {:.1} 毫秒", gpu.now()) } else { "显卡不支持计时".into() }, gpu);
        col(right, format!("处理器　慢帧 {:.0}", self.last.1), &self.cpu);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranks() {
        let v: Vec<f32> = (1..=100).map(|x| x as f32).collect();
        assert_eq!((rank(&v, 0.5), rank(&v, 0.99), rank(&v, 1.0), rank(&[], 0.5)), (51.0, 100.0, 100.0, 0.0));
    }
    #[test]
    fn late_frames_name_the_culprit() {
        let mut f: Vec<Took> = (0..99).map(|_| Took { ms: 7.0, cycles: Some(2000), spans: vec![("更新", 1.0), ("等画布", 5.0)], core: Core { id: Some(3), moved: false, sprint: 2.0 }, turns: None, turn: 0, gpu: None }).collect();
        assert_eq!(tardy(&f, 7.0), "没有晚的帧");
        f.push(Took { ms: 25.0, cycles: Some(3000), spans: vec![("更新", 20.0), ("·化学", 18.0), ("等画布", 5.0)], core: Core { id: Some(5), moved: true, sprint: 20.0 }, turns: None, turn: 0, gpu: None });
        assert_eq!(tardy(&f, 7.0), "晚一拍的帧占 1.0%，平均忙在 ·化学 18.0  等画布 5.0；最慢 25.0，其中处理器真在跑的占 15%：·化学 18.0  等画布 5.0\n  处理器跑不到平时一半快的有 1 帧，其中刚换核的 1 帧；最慢那帧是平时的 10%，在 5 号核，刚换来");
    }
    #[test]
    fn hitches_are_listed() {
        let f = |ms: f32, spans: &[(&'static str, f32)]| Took { ms, cycles: None, spans: spans.to_vec(), core: Core::default(), turns: None, turn: 0, gpu: None };
        let v = [f(7.0, &[("等画布", 6.0)]), f(14.0, &[("等画布", 13.0)]), f(1.0, &[]), f(500.0, &[("更新", 1.0), ("窗口消息", 480.0)])];
        assert_eq!(hitches(&v, 7.0, 60.0), "\n  停顿 1:00.52　500.0 毫秒：窗口消息 480.0  没量到的 19.0\n  不忙却晚了一拍的 1 帧，其中下一帧马上补回来的 1 帧");
        assert_eq!(hitches(&v[..1], 7.0, 0.0), "");
    }
    #[test]
    fn window_events_are_listed() {
        assert_eq!(happened(&[]), "");
        assert_eq!(happened(&[(526.4, "切走".into()), (527.0, "切回来".into())]), "\n  窗口动静　8:46.40 切走；8:47.00 切回来");
        let many = vec![(1.0, "换大小".to_string()); 20];
        assert!(happened(&many).ends_with("……一共 20 件"));
    }
    #[test]
    fn late_frames_say_who_was_late() {
        let f = |ms: f32, wait: f32, turns: Option<(u64, u64, f32)>, gpu: f32| {
            let turns = turns.map(|(shown, made, beats)| Turns { shown, made, beats });
            Took { ms, cycles: None, spans: vec![("等画布", wait)], core: Core::default(), turns, turn: 0, gpu: Some(gpu) }
        };
        let v = [
            f(7.0, 6.0, Some((1, 1, 1.0)), 2.0),
            f(14.0, 13.0, Some((2, 1, 2.0)), 2.0),
            // 系统只数到一次，时刻却过了两拍
            f(14.0, 13.0, Some((1, 2, 2.0)), 2.0),
            f(14.0, 13.0, Some((1, 1, 1.0)), 2.0),
            f(14.0, 13.0, Some((1, 1, 2.0)), 9.0),
            f(30.0, 1.0, Some((4, 4, 4.3)), 2.0),
        ];
        let s = screen(&v, 7.0, 10.0, 143.98);
        assert_eq!(s, "\n  屏幕每秒换 143.98 次；这一段按时刻走了 12 拍（不是整拍的 1 帧），系统数到换了 10 次、合成 10 次，这个程序交了 6 帧\n  不忙却晚的帧里，显卡没画完的 1 帧，显卡最长 9.0 毫秒\n  其余不忙却晚的帧在第 10.02、10.03、10.05 秒：屏幕过了两拍、合成器也少拼的 1，屏幕过了两拍、合成器照常的 1，屏幕的时刻看不出来的 1");
        assert_eq!(screen(&[f(7.0, 6.0, None, 2.0)], 7.0, 0.0, 0.0), "");
    }
    #[test]
    fn late_frames_say_if_the_card_was_taken() {
        let f = |ms: f32, turn: u32| Took { ms, cycles: None, spans: vec![("等画布", ms - 1.0)], core: Core { id: Some(turn % 3 / 2), ..Core::default() }, turns: None, turn, gpu: None };
        let d = |turn: u32, start: f64| Drawn { turn, ms: 3.0, start: start - 500.0, end: start - 497.0 };
        let v: Vec<Took> = (0..20).map(|k| f(if k == 10 { 14.0 } else { 7.0 }, k)).collect();
        let calm: Vec<Drawn> = (0..20).map(|k| d(k, 0.1)).collect();
        assert_eq!(queued(&v, &calm, 7.0), "\n  交给显卡以后，多少毫秒（中位/最长）　平时 动手 0.0/0.0，画完 3.0/3.0；晚的帧前后 动手 0.0/0.0，画完 3.0/3.0（3 张）");
        let taken: Vec<Drawn> = (0..20).map(|k| d(k, if (8..=10).contains(&k) { 9.1 } else { 0.1 })).collect();
        assert!(queued(&v, &taken, 7.0).ends_with("晚的帧前后 动手 9.0/9.0，画完 12.0/12.0（3 张）"), "{}", queued(&v, &taken, 7.0));
        assert_eq!((queued(&v, &[], 7.0), usual_core(&v)), (String::new(), Some(0)));
    }
    #[test]
    fn log_is_whole_on_exit() {
        let path = std::env::temp_dir().join(format!("lulu-log-{}", std::process::id()));
        let p = Panel::new(path.to_str().unwrap(), "头");
        (0..100).for_each(|k| p.say(&k.to_string()));
        drop(p);
        let s = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(s.starts_with("头\n") && s.ends_with("\n99\n"), "{s}");
    }
}
