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
            // 有人在说话就看完，和玩家一样按 E
            if b.g.story.talk.is_some() {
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
        while b.g.story.played < end {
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
        self.t.done.dedup();
    }
}
/// 先乱来几分钟，再照提示做到某个任务
fn mess(b: &mut Bot, seed: u64, minutes: f32, q: &str, steps: usize) -> Result<Tale, String> {
    let mut f = Fool { d: Dice(seed * 7919 + 17), t: Tale::default() };
    for _ in 0..8 {
        f.d.next();
    }
    f.play(b, minutes);
    b.note(format!("乱来完了 {:?}", f.t));
    let at = b.g.story.played;
    let mut r = b.led(q, steps);
    for _ in 0..4 {
        // 找路只会走干地。隔着水就和玩家一样朝圆点直着过去
        let Some(p) = r.as_ref().err().filter(|e| e.contains("走不到")).and_then(|_| b.g.guide_at()) else { break };
        f.march(b, vec2(p.x, p.z), 3.0, 60.0);
        r = b.led(q, steps);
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
    let mut bad = vec![];
    for s in &seeds {
        let mut b = Bot::from_seed(&format!("wander{s}"), 40 + *s as u32);
        let r = mess(&mut b, *s, minutes, &to, 260);
        match r {
            Ok(t) => println!("种子 {s} 走通，{t:?}"),
            Err(e) => bad.push(e),
        }
        b.pic();
    }
    assert!(bad.is_empty(), "{} 个里 {} 个走不通\n{}", seeds.len(), bad.len(), bad.join("\n\n"));
}
