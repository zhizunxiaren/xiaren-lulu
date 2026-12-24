//! 自动玩家：不接任务，从南滩空手开始，只按键，把玩法循环走完一圈：
//! 采集、加工、砸开危险的地方、拿到奖赏、再走远路去更险的地方、受伤、歇着恢复。
use engine::base::math::*;
use lulu::game::{Game, Input};

struct Bot {
    g: Game,
    /// 玩了多久（秒）
    t: f32,
    /// 路上伤得最重的时候
    worst: f32,
}
impl Bot {
    fn new() -> Bot {
        let mut g = Game::new(false);
        let d = std::env::temp_dir().join(format!("lulu-loop-{}.sav", std::process::id()));
        g.save_path = d.to_string_lossy().into();
        g.start_new();
        g.cam.third = false;
        Bot { g, t: 0.0, worst: 0.0 }
    }
    fn press(&mut self, i: Input) {
        self.g.update(&i, 1.0 / 60.0);
        self.t += 1.0 / 60.0;
        self.worst = self.worst.max(self.g.me.state.hurt);
    }
    fn wait(&mut self, s: f32) {
        for _ in 0..(s * 60.0) as usize {
            self.press(Input::default());
        }
    }
    fn log(&self, s: &str) {
        println!("{:4.0} 秒　{s}　在 {:.0},{:.0}　伤 {:.2}　背包 {:?}　手里 {:?}", self.t, self.g.me.pos.x, -self.g.me.pos.z, self.g.me.state.hurt, self.g.me.bag.items.iter().map(|p| format!("{}{:.1}", p.title, p.kg)).collect::<Vec<_>>(), self.g.holding());
    }
    fn face(&mut self, at: Vec3) {
        for _ in 0..3 {
            let d = (at - self.g.me.eye()).normalize();
            (self.g.me.yaw, self.g.me.pitch) = ((-d.x).atan2(-d.z), d.y.clamp(-1.0, 1.0).asin());
            self.g.aim_camera();
        }
    }
    /// 走到离 to 不到 near 米；走不动了就跳，再不行就绕一下
    fn walk(&mut self, to: Vec2, near: f32) {
        let (mut best, mut stuck, mut side) = (f32::MAX, 0, 1.0);
        for n in 0..60 * 400 {
            let d = to - vec2(self.g.me.pos.x, self.g.me.pos.z);
            if d.length() < near {
                self.wait(0.3);
                return;
            }
            if n % 60 == 0 {
                if d.length() > best - 1.0 { stuck += 1 } else { stuck = 0 }
                best = best.min(d.length());
                if stuck % 6 == 5 { side = -side; }
            }
            let turn = if stuck >= 3 { side * 1.3 } else { 0.0 };
            (self.g.me.yaw, self.g.me.pitch) = ((-d.x).atan2(-d.y) + turn, -0.1);
            self.press(Input { fwd: 1.0, run: true, jump: stuck >= 1, ..Default::default() });
        }
        panic!("走不到 {to}，停在 {}", self.g.me.pos);
    }
    fn find(&self, asset: &str) -> Option<usize> {
        let s = &self.g.sim;
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == asset).min_by(|a, b| s.pos(*a).distance(self.g.me.pos).total_cmp(&s.pos(*b).distance(self.g.me.pos)))
    }
    fn go(&mut self, i: usize, near: f32) {
        let p = self.g.sim.pos(i);
        self.walk(vec2(p.x, p.z), near);
        let p = self.g.sim.pos(i);
        self.face(p);
    }
    /// 找一片密草，拔一把，拿在手里
    fn pluck(&mut self) {
        for _ in 0..6 {
            let f = &self.g.sim.field;
            let me = vec2(self.g.me.pos.x, self.g.me.pos.z);
            let thick = |c: usize| f.around(f.pos(c), 0.8).iter().map(|c| f.grass[*c]).sum::<f32>();
            let v: Vec<usize> = f.around(me, 24.0).into_iter().filter(|c| f.grass[*c] > 0.8 && f.depth(*c) < 0.02 && f.pos(*c).distance(me) > 2.0).collect();
            let c = v.into_iter().max_by(|a, b| (thick(*a) - f.pos(*a).distance(me) * 0.2).total_cmp(&(thick(*b) - f.pos(*b).distance(me) * 0.2))).expect("附近没有草");
            let (p, h) = (f.pos(c), f.h[c]);
            self.walk(p, 1.6);
            self.face(vec3(p.x, h, p.y));
            self.press(Input { stow: true, ..Default::default() });
            self.wait(0.4);
            if self.g.held_part().is_some() {
                return;
            }
        }
        panic!("拔不到草");
    }
    /// 抡手里的工具，砸到 i 前面没有东西挡着
    fn break_to(&mut self, i: usize) {
        for _ in 0..60 {
            let p = self.g.sim.pos(i);
            self.face(p);
            let to = (p - self.g.me.eye()).normalize();
            let held = self.g.held_part().map(|h| self.g.sim.parts[h].body);
            if self.g.sim.ray_past(held, self.g.me.eye(), to, 6.0).is_some_and(|h| h.0.is_some_and(|k| self.g.sim.parts[k].body == self.g.sim.parts[i].body)) {
                return;
            }
            self.press(Input { lmb_down: true, ..Default::default() });
            self.wait(0.9);
        }
        panic!("砸不开");
    }
    fn wear(&mut self, title: &str) {
        let k = self.g.me.bag.items.iter().position(|p| p.title == title).unwrap_or_else(|| panic!("没拿到{title}"));
        let pg = self.g.sim.pg.clone();
        self.g.me.bag.wear(k, &pg);
        assert!(self.g.me.bag.worn.iter().any(|p| p.title == title));
    }
}
#[test]
fn a_whole_round_without_quests() {
    let mut b = Bot::new();
    b.wait(1.0);
    b.log("开局");
    assert!(b.g.me.bag.items.is_empty() && b.g.held_part().is_none());
    // 采集和加工：拔草搓绳，捡木棍和石块，绑成锤
    for _ in 0..2 {
        b.pluck();
        b.press(Input { tie: true, ..Default::default() });
        b.wait(0.5);
    }
    b.log("搓了绳");
    let stick = b.find("stick").expect("没有木棍");
    b.go(stick, 1.5);
    b.press(Input { lmb_down: true, ..Default::default() });
    b.wait(0.5);
    assert_eq!(b.g.held_part(), Some(stick), "没捡起木棍 {:?}", b.g.target());
    let stone = b.find("cobble").expect("没有石块");
    b.go(stone, 1.5);
    b.press(Input { tie: true, ..Default::default() });
    b.wait(1.5);
    let h = b.g.sim.heft(b.g.held_part().unwrap());
    b.log("绑好了锤");
    assert!(h.hard > 0.5 && h.reach > 0.6, "{h:?}");
    // 险地一：砸开堆着火药的货舱，拿到大背包
    let holds = b.g.me.bag.holds();
    b.walk(vec2(31.0, 58.6), 0.8);
    let pack = b.find("big_pack").expect("没有大背包");
    b.break_to(pack);
    let p = b.g.sim.pos(pack);
    b.press(Input { take: true, ..Default::default() });
    b.wait(0.3);
    b.face(p);
    b.press(Input { stow: true, ..Default::default() });
    b.wait(0.5);
    b.log("砸开货舱");
    b.wear("大背包");
    assert!(b.g.me.bag.holds() > holds + 40.0);
    assert!(!b.g.sim.happened.contains("boom"), "把火药弄炸了");
    // 险地二：走去桦林的狼窝，挨着咬把皮袄拿出来
    b.walk(vec2(-246.0, -437.0), 3.0);
    b.log("走到狼窝外面");
    let coat = b.find("fur_coat").expect("没有皮袄");
    b.go(coat, 1.6);
    b.press(Input { stow: true, ..Default::default() });
    b.wait(0.4);
    b.log("拿了皮袄");
    // 贪心，把窝边的木棍也捡了
    let stick = b.find("stick").unwrap();
    b.go(stick, 1.5);
    b.press(Input { stow: true, ..Default::default() });
    b.wait(4.0);
    b.log("又捡了木棍");
    b.wear("皮袄");
    // 跑远了，铺一把干草坐下来，伤慢慢好
    b.walk(vec2(-246.0, -406.0), 3.0);
    b.log("跑出来");
    assert!(b.worst > 0.1, "一点伤都没受，算不上险地");
    b.pluck();
    b.press(Input { take: true, ..Default::default() });
    let hurt = b.g.me.state.hurt;
    b.wait(60.0);
    b.log("歇了一分钟");
    assert!(b.g.me.state.hurt < (hurt - 0.1).max(0.02), "歇着没好 {hurt} {}", b.g.me.state.hurt);
    println!("见闻 {:?}", b.g.noted());
    assert!(["mow", "twist", "hammer"].iter().all(|n| b.g.noted().iter().any(|m| m == n)));
}
