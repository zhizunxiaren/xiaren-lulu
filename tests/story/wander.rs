//! 乱走乱试的玩家：不看提示，随便找人说话、抱东西、乱扔、换着工具乱喷乱砸乱挖。
//! 折腾够了再照着提示往下做，看不管弄坏了什么，主线还走不走得下去。
use super::*;

/// 自己的随机数：同一个种子每次都做一样的事
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
    fn pick(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n.saturating_sub(1))
    }
}
/// 折腾的经过
#[derive(Default, Debug)]
struct Tale {
    /// 昏过几次
    faints: usize,
    /// 画面上没有提示的秒数
    blank: f32,
    /// 哪一步连着使劲都挪不动，在哪
    trapped: Vec<(f32, Vec3)>,
    /// 自己碰巧做完的任务、第几秒
    done: Vec<(String, f32)>,
}
struct Fool {
    d: Dice,
    t: Tale,
}
impl Fool {
    /// 过一帧，顺便记账
    fn tick(&mut self, b: &mut Bot, i: &Input) {
        let (down, n) = (b.g.fainted(), b.g.story.done.len());
        b.tick(i);
        self.t.faints += (!down && b.g.fainted()) as usize;
        for q in &b.g.story.done[n.min(b.g.story.done.len())..] {
            self.t.done.push((q.clone(), b.g.story.played));
        }
        let busy = b.g.fainted() || b.g.story.talk.is_some() || b.g.rolling() || b.g.story.ending.is_some();
        self.t.blank += if b.g.guide().is_empty() && !busy { 1.0 / 60.0 } else { 0.0 };
    }
    fn wait(&mut self, b: &mut Bot, s: f32) {
        for _ in 0..(s * 60.0) as usize {
            self.tick(b, &Input::default());
        }
    }
    /// 朝一个地方直着走，不找路；走不动就跳、换方向。一分钟哪儿都挪不动就算困住
    fn march(&mut self, b: &mut Bot, to: Vec2, near: f32, secs: f32) -> bool {
        let (mut mark, mut lean, mut tries) = ((0, b.g.me.pos), 0.0f32, 0);
        for k in 0..(secs.max(12.0) * 60.0) as usize {
            // 有人在说话、在放片子就看完，和玩家一样按 E
            if b.g.story.talk.is_some() || b.g.rolling() {
                self.wait(b, 0.4);
                self.tick(b, &Input { take: true, ..Default::default() });
                mark = (k, b.g.me.pos);
                continue;
            }
            let me = b.g.me.pos;
            let d = vec2(to.x - me.x, to.y - me.z);
            if d.length() < near || b.g.fainted() {
                return !b.g.fainted();
            }
            if k >= (secs * 60.0) as usize && tries == 0 {
                return false;
            }
            if k - mark.0 > 120 {
                tries = if me.distance(mark.1) < 0.8 { tries + 1 } else { 0 };
                lean = [0.0, 1.0, -1.0, 1.8, -1.8, 2.6, -2.6, 3.1][tries % 8];
                mark = (k, me);
            }
            let v = Vec2::from_angle(lean).rotate(d.normalize());
            b.g.me.yaw = (-v.x).atan2(-v.y);
            b.g.me.pitch = -0.1;
            self.tick(b, &Input { fwd: 1.0, run: k % 600 < 400, jump: tries > 0 && k % 40 < 30, ..Default::default() });
        }
        if tries >= 4 {
            self.t.trapped.push((b.g.story.played, b.g.me.pos));
            b.note(format!("困住：{} {}", b.g.sim.ground(b.g.me.pos.x, b.g.me.pos.z), self.near_parts(b, 1.6, false).iter().map(|i| b.g.sim.describe(*i)[0].clone()).take(3).collect::<String>()));
            b.pic();
        }
        false
    }
    fn near_parts(&self, b: &Bot, r: f32, loose: bool) -> Vec<usize> {
        let (s, me) = (&b.g.sim, b.g.me.pos);
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.pos(*i).distance(me) < r && (!loose || !s.is_fixed(*i) && s.body_mass(*i) < 90.0)).collect()
    }
    fn chat(&mut self, b: &mut Bot) {
        let me = b.g.me.pos;
        let l: Vec<usize> = (0..b.g.people.npcs.len()).filter(|k| b.g.people.npcs[*k].pos.distance(me) < 60.0).collect();
        if l.is_empty() {
            return;
        }
        let k = l[self.d.pick(l.len())];
        let p = b.g.people.npcs[k].pos;
        if self.march(b, vec2(p.x, p.z), 1.6, 25.0) {
            b.face(b.g.people.npcs[k].pos + Vec3::Y * 0.3);
            for _ in 0..12 {
                self.tick(b, &Input { take: true, ..Default::default() });
                self.wait(b, 0.6);
            }
        }
    }
    fn haul(&mut self, b: &mut Bot) {
        let l = self.near_parts(b, 18.0, true);
        if l.is_empty() {
            return;
        }
        let i = l[self.d.pick(l.len())];
        let p = b.g.sim.pos(i);
        if !self.march(b, vec2(p.x, p.z), 1.8, 12.0) {
            return;
        }
        self.tick(b, &Input { tool: Some(0), ..Default::default() });
        b.face(b.g.sim.pos(i));
        self.tick(b, &Input { lmb_down: true, ..Default::default() });
        self.wait(b, 0.6);
        let (a, r) = (self.d.range(0.0, 6.28), self.d.range(2.0, 25.0));
        let me = b.g.me.pos;
        self.march(b, vec2(me.x + a.cos() * r, me.z + a.sin() * r), 1.0, 12.0);
        b.g.me.pitch = self.d.range(-0.8, 0.5);
        let i = match self.d.pick(6) {
            0 | 1 => Input { lmb_down: true, ..Default::default() },
            2 | 3 => Input { rmb_down: true, ..Default::default() },
            4 => Input { stow: true, ..Default::default() },
            _ => Input { tie: true, ..Default::default() },
        };
        self.tick(b, &i);
        self.wait(b, 0.8);
    }
    fn fiddle(&mut self, b: &mut Bot) {
        let own: Vec<usize> = (1..6).filter(|t| b.g.story.tools[*t]).collect();
        let t = own[self.d.pick(own.len())];
        let l = self.near_parts(b, 9.0, false);
        let me = b.g.me.pos;
        let at = if l.is_empty() || self.d.next() < 0.3 { me + vec3(self.d.range(-4.0, 4.0), -0.9, self.d.range(-4.0, 4.0)) } else { b.g.sim.pos(l[self.d.pick(l.len())]) };
        if at.distance(me) > 2.4 {
            self.march(b, vec2(at.x, at.z), 2.2, 6.0);
        }
        self.tick(b, &Input { tool: Some(t), ..Default::default() });
        let (s, dig, fill) = (self.d.range(0.5, 7.0), t == 1 && self.d.next() < 0.4, self.d.next() < 0.3);
        for k in 0..(s * 60.0) as usize {
            if k % 30 == 0 {
                b.face(at);
            }
            let first = k == 0;
            self.tick(b, &Input { lmb: !dig, lmb_down: first && !dig, rmb: dig, rmb_down: first && dig, run: fill && dig, ..Default::default() });
        }
    }
    fn keys(&mut self, b: &mut Bot) {
        let d = Input::default;
        let all = [
            Input { bag: true, ..d() },
            Input { notes: true, ..d() },
            Input { map: true, ..d() },
            Input { camera: true, ..d() },
            Input { help: true, ..d() },
            Input { next: true, ..d() },
            Input { tie: true, ..d() },
            Input { stow: true, ..d() },
            Input { take: true, ..d() },
            Input { jump: true, ..d() },
        ];
        let i = &all[self.d.pick(all.len())];
        self.tick(b, i);
        self.wait(b, 1.5);
        // 页面再按一次就关上
        if i.bag || i.notes || i.map || i.help || i.camera {
            self.tick(b, i);
        }
        self.wait(b, 0.5);
    }
    /// 乱来这么多分钟
    fn play(&mut self, b: &mut Bot, minutes: f32) {
        let end = b.g.story.played + minutes * 60.0;
        let (mut same, mut last) = (0, 0.0);
        while b.g.story.played < end {
            same = if b.g.story.played == last { same + 1 } else { 0 };
            last = b.g.story.played;
            assert!(same < 40, "时间不走了：{}，菜单 {} 晕 {} 片 {} 说话 {} 在 {:?} 提示 {}", b.g.story.played, b.g.menu, b.g.fainted(), b.g.rolling(), b.g.story.talk.is_some(), b.g.me.pos, b.g.guide());
            if b.g.fainted() || b.g.rolling() {
                self.wait(b, 0.5);
                continue;
            }
            match self.d.pick(20) {
                0..=2 => self.chat(b),
                3..=7 => self.haul(b),
                8..=13 => self.fiddle(b),
                14..=17 => {
                    let me = b.g.me.pos;
                    let (a, r) = (self.d.range(0.0, 6.28), self.d.range(5.0, 60.0));
                    let secs = r / 3.0 + 3.0;
                    self.march(b, vec2(me.x + a.cos() * r, me.z + a.sin() * r), 1.0, secs);
                }
                18 => self.keys(b),
                _ => {
                    let s = self.d.range(2.0, 12.0);
                    self.wait(b, s);
                }
            }
        }
        // 收手：把手里的放下，关上页面
        self.wait(b, 4.0);
        if b.g.holding().is_some() {
            let i = if b.g.wielding() { Input { take: true, ..Default::default() } } else { Input { lmb_down: true, ..Default::default() } };
            self.tick(b, &i);
            self.wait(b, 1.0);
        }
        // 话说到一半的说完
        for _ in 0..60 {
            if b.g.story.talk.is_none() && !b.g.rolling() {
                break;
            }
            self.tick(b, &Input { take: true, ..Default::default() });
            self.wait(b, 0.2);
        }
        self.t.done.dedup();
    }
}
/// 找路只看地面，看不见塔外的石阶。人在塔顶就照着上来的路绕下去
fn down(b: &mut Bot) {
    let me = b.g.me.pos;
    if b.dist(5.0, 71.0) > 6.0 || me.y - b.g.sim.ground(2.0, -71.0) < 2.5 {
        return;
    }
    let from = (0..14).min_by(|a, c| b.dist(step(*a).0, step(*a).1).total_cmp(&b.dist(step(*c).0, step(*c).1))).unwrap();
    for k in (0..=from).rev() {
        b.push(vec3(step(k).0, 0.0, -step(k).1), 2.0);
    }
    b.push(vec3(1.0, 0.0, -71.0), 1.0);
}
/// 人在屋里就先从门口出去：真人看得见门，直走只会顶着墙角
fn outdoors(b: &mut Bot) {
    let me = b.g.me.pos;
    if b.g.sim.ray(me + Vec3::Y * 0.5, Vec3::Y, 6.0).is_none() {
        return;
    }
    for k in 0..6 {
        let p = vec2(me.x, -me.z) + Vec2::from_angle(k as f32 * 0.52) * 7.0;
        if b.walk(p.x, p.y, 1.0).is_ok() {
            return b.note("从屋里出来了");
        }
    }
}
/// 塔外第几级石阶在哪，从下往上数
fn step(k: usize) -> (f32, f32) {
    let a = (200.0 + k as f32 * 18.0f32).to_radians();
    (5.0 + 2.85 * a.cos(), 71.0 + 2.85 * a.sin())
}
/// 先乱来几分钟，再照提示做到某个任务
fn mess(b: &mut Bot, seed: u64, minutes: f32, q: &str, steps: usize) -> Result<Tale, String> {
    let mut f = Fool { d: Dice(seed * 7919 + 17), t: Tale::default() };
    for _ in 0..8 {
        f.d.next();
    }
    f.play(b, minutes);
    b.note(format!("乱来完了 {:?}", f.t));
    // 斧子要去对岸找老宋学，乱走的人照字面自己绑
    b.axe = true;
    let at = b.g.story.played;
    let mut r = b.led(q, steps);
    for _ in 0..4 {
        // 画面上先教怎么走路，走过几步、转过视角才指去哪：转转头，等圆点出来再走
        for _ in 0..16 {
            if r.is_err() && b.g.guide_at().is_none() {
                b.tick(&Input { look: vec2(0.2, 0.0), ..Default::default() });
                b.wait(0.5);
            }
        }
        // 找路只会走干地。隔着水就和玩家一样朝圆点直着过去
        down(b);
        outdoors(b);
        let Some(p) = r.as_ref().err().filter(|e| e.contains("走不到")).and_then(|_| b.g.guide_at()) else { break };
        f.march(b, vec2(p.x, p.z), 3.0, 60.0);
        // 乱来时可能先点亮了灯塔，第一章就算过了，往后走一步也算走通
        let to = if b.g.story.done.iter().any(|d| d == "q6") { "o1" } else { q };
        r = b.led(to, steps);
    }
    r.map_err(|e| format!("种子 {seed} 乱来 {minutes} 分钟：{:?}\n{e}", f.t))?;
    b.note(format!("照提示又用了 {:.0} 秒做完 {q}", b.g.story.played - at));
    Ok(f.t)
}
/// SEEDS=1-40 MIN=20 TO=q2 可以多试一些
fn setup(def: (&str, f32, &str)) -> (Vec<u64>, f32, String) {
    let v = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let s = v("SEEDS", def.0);
    let (a, z) = s.split_once('-').unwrap_or((&s, &s));
    ((a.parse().unwrap()..=z.parse().unwrap()).collect(), v("MIN", &def.1.to_string()).parse().unwrap(), v("TO", def.2))
}
/// 醒来以后乱来一通，再照提示走，也能做到通桥
#[test]
fn wander_opening() {
    let (seeds, minutes, to) = setup(("1-3", 4.0, "q2"));
    let bad = abreast(seeds.clone(), |s| {
        let mut b = Bot::from_seed(&format!("wander{s}"), 40 + s as u32);
        let r = mess(&mut b, s, minutes, &to, 260);
        b.pic();
        match r {
            Ok(t) => {
                println!("种子 {s} 走通，{t:?}");
                None
            }
            Err(e) => Some(e),
        }
    });
    let bad: Vec<String> = bad.into_iter().flatten().collect();
    assert!(bad.is_empty(), "{} 个里 {} 个走不通\n{}", seeds.len(), bad.len(), bad.join("\n\n"));
}
/// 从一章的开头接着玩，每个任务做之前都先乱来几分钟
fn chapter(name: &str, quests: &[&str]) {
    chapter_of(name, quests, "1-1");
}
fn chapter_of(name: &str, quests: &[&str], seeds: &str) {
    let (seeds, minutes, _) = setup((seeds, 2.0, ""));
    let only = std::env::var("Q").unwrap_or_default();
    let mut bad = vec![];
    for s in &seeds {
        let mut b = Bot::new(&format!("{name}_{s}"));
        let from = quests.iter().position(|q| *q == only).unwrap_or(0);
        assert!(b.g.gm_run(&format!("quest {}", quests[from])), "{}", b.g.gm_said());
        b.wait(1.0);
        for (k, q) in quests.iter().enumerate().skip(from) {
            match mess(&mut b, *s * 31 + k as u64, minutes, q, 1000) {
                Ok(t) => println!("{name} 种子 {s} 做完 {q}，{:.0} 秒，{t:?}", b.g.story.played),
                Err(e) => {
                    b.pic();
                    bad.push(format!("{q} 种子 {s}：{e}"));
                    break;
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
}
#[test]
fn wander_c1() {
    chapter("wander_c1", &["q1", "q2", "q3", "q4", "q5", "q6"]);
}
#[test]
fn wander_c2() {
    chapter("wander_c2", &["w1", "b1", "b2"]);
}
#[test]
fn wander_c3() {
    chapter("wander_c3", &["w4", "m1", "w5"]);
}
#[test]
fn wander_c4() {
    chapter("wander_c4", &["w3", "d1", "d2"]);
}
#[test]
fn wander_c5() {
    chapter("wander_c5", &["w6", "f1", "f2"]);
}
#[test]
fn wander_c6() {
    chapter("wander_c6", &["a1", "a2", "a3"]);
}

/// 挖一个两米宽、一米多深的坑，坑壁陡
fn pit(b: &mut Bot, x: f32, y: f32) {
    let top = b.g.sim.ground(x, -y);
    for _ in 0..200 {
        let spots = (0..25).map(|k| (x + (k % 5) as f32 * 0.45 - 0.9, y + (k / 5) as f32 * 0.45 - 0.9));
        let high = spots.map(|p| vec3(p.0, b.g.sim.ground(p.0, -p.1), -p.1)).max_by(|a, c| a.y.total_cmp(&c.y)).unwrap();
        if high.y < top - 1.4 {
            break;
        }
        b.g.sim.reshape(high, 1.3, -0.65);
        b.wait(0.1);
    }
    b.wait(2.0);
}
/// 人站在坑里点火，提示叫人先爬出来；柴掉在坑里，提示叫人站到坑边。照着做都点得着
#[test]
fn fire_and_a_pit() {
    for (name, x, y, says) in [("pit_me", -1.0, -62.5, "你站在坑里"), ("pit_wood", 4.0, -61.0, "对准坑底的柴")] {
        let mut b = Bot::from_seed(name, 40);
        assert!(b.g.gm_run("quest q1"));
        b.wait(1.0);
        b.put(x - 2.6, y);
        b.wait(0.3);
        pit(&mut b, x, y);
        let to = if name == "pit_me" { x + 0.7 } else { x - 4.5 };
        b.put(to, y);
        b.tool(2);
        b.wait(1.0);
        let mut heard = false;
        for _ in 0..150 {
            if b.g.story.done.iter().any(|d| d == "q1") {
                break;
            }
            let s = b.g.guide().to_string();
            b.note(&s);
            b.pic();
            heard |= s.contains(says);
            b.obey(&s).unwrap_or_else(|e| panic!("{name}：{s}：{e}"));
            b.wait(0.25);
        }
        assert!(heard, "{name}：没说“{says}”");
        assert!(b.g.story.done.iter().any(|d| d == "q1"), "{name} 没点着");
    }
}
/// 接了任务却跑到岛的另一头：头一句提示总得指个方向，不能光说去哪、画面上又没有圆点
#[test]
fn far_from_the_job() {
    let mut bad = vec![];
    let mut b = Bot::new("far_job");
    let all: Vec<String> = b.g.sim.pg.defs("quest").map(|q| q.name.clone()).collect();
    for q in &all {
        // 灰湾码头、赤砂、雾沼、雪线
        for (x, y) in [(4.0, -90.0), (556.0, 144.0), (-500.0, 202.0), (44.0, 780.0)] {
            assert!(b.g.gm_run(&format!("quest {q}")), "{}", b.g.gm_said());
            b.wait(0.5);
            b.put(x, y);
            b.wait(9.0);
            let s = b.g.guide().to_string();
            let done = b.g.story.done.contains(q);
            if !done && b.g.guide_at().is_none() && !s.contains("按 ") {
                bad.push(format!("{q} 在 {x},{y}：{s}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// 乱来以后正好走到奶酪架子跟前，得说清那块糖怎么拿
#[test]
fn wander_c6_sugar() {
    chapter_of("wander_c6_sugar", &["a1", "a2", "a3"], "104-104");
}
/// 灯轴的轮子陷进壳里又冻住，推不动，得有退路
#[test]
fn wander_c6_dug_in() {
    chapter_of("wander_c6_dug_in", &["a1", "a2", "a3"], "111-111");
}
/// 南岸正中挖了个大坑，桥照样修得通：路从坑边上算
#[test]
fn a_pit_at_the_near_end() {
    let mut b = Bot::at("pit_near", "q2");
    let at = b.g.people.spot("south").unwrap().at;
    pit(&mut b, at.x, -at.y);
    assert!(b.g.sim.ground(at.x, at.y) < b.g.sim.ground(at.x + 3.0, at.y) - 0.9);
    b.talk("song").unwrap();
    b.put(3.6, -49.0);
    b.tool(4);
    b.led("q2", 260).unwrap();
}
/// 带着伤从各个方向走到营火边：照提示几下就坐得下来，不会在“太近”和“过来”之间来回跳
#[test]
fn rest_by_the_fire() {
    let mut b = Bot::at("rest_by_the_fire", "q2");
    let c = b.g.people.spot("fire_camp").unwrap().at;
    for k in 0..6 {
        for i in 0..b.g.sim.parts.len() {
            let q = b.g.sim.pos(i);
            if b.g.sim.parts[i].alive && vec2(q.x, q.z).distance(c) < 1.3 {
                b.g.sim.parts[i].wet = 0.0;
                b.g.sim.parts[i].t = b.g.sim.parts[i].t.max(600.0);
            }
        }
        let (at, r) = (Vec2::from_angle(k as f32 * 1.0472), [1.2, 4.2, 7.0][k % 3]);
        b.put(c.x + at.x * r, -(c.y + at.y * r));
        b.g.me.state.hurt = 0.5;
        let mut said: Vec<String> = vec![];
        while b.g.me.state.hurt >= 0.1 && said.len() < 12 {
            b.wait(0.4);
            let t = b.g.guide().to_string();
            said.push(t.clone());
            if b.g.me.state.hurt >= 0.1 {
                b.obey(&t).unwrap();
            }
        }
        let near = said.iter().filter(|t| t.contains("离火太近")).count();
        assert!(said.len() < 12 && near < 3, "第 {k} 回，还剩 {:.2} 的伤：{said:?}", b.g.me.state.hurt);
    }
}
