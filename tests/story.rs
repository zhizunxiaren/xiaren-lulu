//! 自动通关：机器人用和玩家一样的输入走路、说话、用工具，把每个主线任务用两种以上办法做完。
use lulu::game::{Game, Input};
use engine::base::math::*;
use engine::view::render::{instance, Renderer};

struct Bot {
    g: Game,
    log: bool,
    eyes: Option<Renderer>,
    shots: u32,
    name: String,
}
type R = Result<(), String>;
impl Bot {
    fn new(name: &str) -> Bot {
        let mut g = Game::new(false);
        let d = std::env::temp_dir().join(format!("lulu-test-{}-{name}.sav", std::process::id()));
        g.save_path = d.to_string_lossy().into();
        g.start_new();
        // 设了 BOT_PIC 就在关键处截图到那个文件夹
        let eyes = std::env::var("BOT_PIC").ok().map(|_| {
            Renderer::new(None, &instance(None, engine::view::render::all()), Some(engine::view::render::shot_format())).unwrap()
        });
        Bot { g, log: std::env::var("BOT").is_ok(), eyes, shots: 0, name: name.into() }
    }
    fn pic(&mut self) {
        let Some(r) = &mut self.eyes else { return };
        let dir = std::env::var("BOT_PIC").unwrap();
        self.g.snap(r, 800, 450, &format!("{dir}/{}-{}.png", self.name, self.shots), &Input::default());
        self.shots += 1;
    }
    /// 直接从某个任务开始，前面的算完成
    fn at(name: &str, quest: &str) -> Bot {
        let mut b = Bot::new(name);
        let give = [("q2", 4), ("q3", 3), ("q5", 5)];
        for q in ["q1", "q2", "q3", "q4", "q5", "q6"] {
            if q == quest {
                break;
            }
            b.g.story.done.push(q.into());
        }
        for (q, t) in give {
            if quest >= q {
                b.g.story.tools[t] = true;
                b.g.story.tools[2] = true;
            }
        }
        if quest > "q2" {
            b.put(-2.0, -6.0);
            b.wait(0.5);
        }
        b
    }
    /// 打印一片地面能不能站人，排查走不通的原因
    fn map(&mut self, x: (f32, f32), y: (f32, f32)) {
        if !self.log {
            return;
        }
        let mut b = y.1;
        while b >= y.0 {
            let mut l = format!("{b:6.1} ");
            let mut a = x.0;
            while a <= x.1 {
                let c = self.g.sim.field.cell(a, -b).unwrap();
                l += &self.g.sim.stand(c).map_or(" .. ".into(), |v| format!("{v:4.1}"));
                a += 0.5;
            }
            println!("{l}");
            b -= 0.5;
        }
    }
    fn note(&self, s: impl AsRef<str>) {
        if self.log {
            println!("[{:5.0}s {:?}] {}", self.g.story.played, self.g.me.pos, s.as_ref());
        }
    }
    fn ground(&self, x: f32, y: f32) -> Vec3 {
        let f = &self.g.sim.field;
        // 结了冰的水面当作地面
        let ice = f.cell(x, -y).filter(|c| f.ice[*c] > 0.08).map_or(0.0, |c| f.depth(c));
        vec3(x, self.g.sim.ground(x, -y) + ice + 0.95, -y)
    }
    /// 直接站到某处，周围立刻准备好
    fn put(&mut self, x: f32, y: f32) {
        self.g.me.pos = self.ground(x, y);
        self.g.sim.arrive(self.g.me.pos);
        self.g.me.pos = self.ground(x, y);
    }
    /// 一直按着 D
    fn hold_side(&mut self, s: f32) {
        for _ in 0..(s * 60.0) as usize {
            self.tick(&Input { side: 1.0, ..Default::default() });
        }
    }
    fn tick(&mut self, i: &Input) {
        let had = self.g.holding().is_some() && !i.lmb_down && !i.rmb_down && i.tool.is_none();
        self.g.update(i, 1.0 / 60.0);
        if had && self.g.holding().is_none() {
            self.note("路上脱手");
        }
    }
    fn wait(&mut self, s: f32) {
        for _ in 0..(s * 60.0) as usize {
            self.tick(&Input::default());
        }
    }
    fn face(&mut self, p: Vec3) {
        for _ in 0..6 {
            self.g.aim_camera();
            let d = p - self.g.cam.at;
            self.g.me.yaw = (-d.x).atan2(-d.z);
            self.g.me.pitch = d.y.atan2(vec2(d.x, d.z).length());
        }
    }
    fn dist(&self, x: f32, y: f32) -> f32 {
        vec2(self.g.me.pos.x - x, self.g.me.pos.z + y).length()
    }
    fn walk(&mut self, x: f32, y: f32, r: f32) -> R {
        for _ in 0..8 {
            if self.dist(x, y) < r + 0.3 {
                return Ok(());
            }
            let feet = self.g.me.pos - Vec3::Y * 0.87;
            let route = self.g.sim.path(feet, vec2(x, -y), r);
            if !route.ok {
                self.wait(1.0);
                continue;
            }
            self.follow(&route.pts);
        }
        if self.dist(x, y) < r + 1.0 { Ok(()) } else { Err(format!("走不到 {x},{y}，停在 {:?}", self.g.me.pos)) }
    }
    /// 慢慢挪到准确的位置
    fn stand(&mut self, x: f32, y: f32) {
        for _ in 0..400 {
            let d = vec2(x - self.g.me.pos.x, -y - self.g.me.pos.z);
            if d.length() < 0.08 {
                break;
            }
            self.g.me.yaw = (-d.x).atan2(-d.y);
            self.tick(&Input { fwd: (d.length() * 1.5).min(1.0), ..Default::default() });
        }
        self.wait(0.3);
    }
    fn follow(&mut self, pts: &[Vec3]) {
        for p in pts {
            let mut last = f32::MAX;
            let mut stuck = 0;
            for _ in 0..3600 {
                let d = vec2(p.x - self.g.me.pos.x, p.z - self.g.me.pos.z);
                if d.length() < 0.3 {
                    break;
                }
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.g.me.pitch = -0.1;
                let run = self.g.holding().is_none();
                self.tick(&Input { fwd: 1.0, run, jump: stuck > 40, ..Default::default() });
                stuck = if d.length() < last - 0.01 { 0 } else { stuck + 1 };
                last = last.min(d.length());
                if stuck > 100 {
                    return;
                }
            }
        }
    }
    fn talk(&mut self, name: &str) -> R {
        for _ in 0..30 {
            let k = self.g.people.npcs.iter().position(|n| n.name == name).unwrap();
            let p = self.g.people.npcs[k].pos;
            self.walk(p.x, -p.z, 1.6)?;
            let p = self.g.people.npcs[k].pos;
            self.face(p + Vec3::Y * 0.3);
            if self.g.facing() == Some(k) {
                let e = Input { take: true, ..Default::default() };
                self.tick(&e);
                let mut n = 0;
                while self.g.story.talk.is_some() && n < 200 {
                    self.tick(&e);
                    self.wait(0.05);
                    n += 1;
                }
                self.note(format!("和{name}说完话"));
                return Ok(());
            }
            self.wait(0.3);
        }
        Err(format!("没能和 {name} 说上话"))
    }
    fn tool(&mut self, t: usize) {
        self.tick(&Input { tool: Some(t), ..Default::default() });
        assert_eq!(self.g.me.tool, t, "工具 {t} 还没解锁");
    }
    fn spray(&mut self, t: usize, p: Vec3, s: f32) {
        self.tool(t);
        for k in 0..(s * 60.0) as usize {
            if k % 12 == 0 {
                self.face(p);
            }
            self.tick(&Input { lmb: true, lmb_down: k == 0, ..Default::default() });
        }
    }
    fn click(&mut self) {
        self.tick(&Input { lmb_down: true, ..Default::default() });
        self.wait(0.1);
    }
    /// 名字和材料都符合、离某点最近的部件
    fn part(&self, ent: &str, mat: &str, x: f32, y: f32) -> Option<usize> {
        let s = &self.g.sim;
        (0..s.parts.len())
            .filter(|i| s.parts[*i].alive && s.parts[*i].mix.is_none())
            .filter(|i| ent.is_empty() || s.ents[s.parts[*i].ent].name == ent)
            .filter(|i| mat.is_empty() || s.lib().get(s.parts[*i].mat).name == mat)
            .min_by(|a, b| {
                let d = |i: usize| vec2(s.pos(i).x, s.pos(i).z).distance(vec2(x, -y));
                d(*a).total_cmp(&d(*b))
            })
    }
    /// 走过去，把一个部件抓在手里
    fn grab(&mut self, i: usize) -> R {
        for r in [1.7, 1.2, 2.2] {
            let p = self.g.sim.pos(i);
            let _ = self.walk(p.x, -p.z, r);
            self.tool(0);
            for o in [0.0, 0.08, -0.08, 0.2] {
                let p = self.g.sim.pos(i);
                self.face(p + Vec3::Y * o);
                self.click();
                if self.g.holding().is_some() {
                    self.wait(0.4);
                    return Ok(());
                }
            }
        }
        Err(format!("抓不起来 {:?}", self.g.sim.describe(i)))
    }
    fn drop_at(&mut self, p: Vec3) {
        // 东西平时收在手边，用滚轮推到要放的地方上方
        let flat = |a: Vec3| vec2(a.x, a.z);
        // 长条本来就伸在前面，不用推
        let short = self.g.held_part().is_some_and(|i| !["plank", "iron_bar"].contains(&self.g.sim.ents[self.g.sim.parts[i].ent].name.as_str()));
        for _ in 0..if short { 12 } else { 0 } {
            self.face(p);
            let me = flat(self.g.me.pos);
            let Some(h) = self.g.holding() else { break };
            if flat(h).distance(me) > flat(p).distance(me) - 0.15 {
                break;
            }
            self.tick(&Input { wheel: 1.0, ..Default::default() });
            self.wait(0.3);
        }
        for _ in 0..60 {
            self.face(p);
            self.tick(&Input::default());
        }
        self.click();
        self.wait(0.8);
    }
    fn until(&mut self, q: &str, s: f32) -> R {
        for _ in 0..(s * 4.0) as usize {
            if self.g.story.done.iter().any(|d| d == q) {
                self.note(format!("完成 {q}"));
                return Ok(());
            }
            self.wait(0.25);
        }
        Err(format!("{q} 没有完成"))
    }

    // ───── 每个任务的不同做法 ─────
    fn q1_dry(&mut self) -> R {
        self.talk("ahe")?;
        self.walk(4.0, -61.0, 2.6)?;
        let p = self.ground(4.0, -61.0) - Vec3::Y * 0.7;
        for _ in 0..12 {
            self.spray(2, p, 3.0);
            if self.g.story.done.iter().any(|d| d == "q1") {
                break;
            }
        }
        self.until("q1", 6.0)
    }
    fn q1_hay(&mut self) -> R {
        self.talk("ahe")?;
        let h = self.part("hay", "straw", -5.0, -63.0).unwrap();
        self.grab(h)?;
        self.walk(4.0, -61.0, 2.2)?;
        let p = self.ground(4.0, -61.0);
        self.drop_at(p);
        self.spray(2, p - Vec3::Y * 0.4, 2.0);
        self.until("q1", 40.0)
    }
    fn q2_ice(&mut self) -> R {
        self.talk("song")?;
        // 从岸边一路冻过去
        for k in 0..30 {
            let y = -45.5 + k as f32 * 0.6;
            let me = self.g.me.pos;
            if y > -29.5 {
                break;
            }
            let _ = me;
            let p = vec3(3.6, 0.0, -y);
            if self.g.sim.field.ground(p.x, p.z) < 0.1 {
                let _ = self.walk(3.6, y - 2.6, 0.7);
                self.spray(4, p, 2.0);
            }
        }
        self.pic();
        self.map((-1.0, 8.0), (-47.0, -28.0));
        self.until("q2", 15.0)
    }
    fn q2_plank(&mut self) -> R {
        self.talk("song")?;
        for n in 0..2 {
            let i = self.part("plank", "wood", -2.0, -49.5).unwrap();
            self.grab(i)?;
            self.pic();
            self.walk(0.0, -48.0, 0.8)?;
            self.note(format!("到桥头，手里 {:?}", self.g.holding()));
            let x = [-0.25, 0.25][n];
            // 走上桥头，把木板顺着桥伸过缺口
            for _ in 0..240 {
                let d = vec2(x - self.g.me.pos.x, 41.0 - self.g.me.pos.z);
                if d.length() < 0.25 {
                    break;
                }
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.tick(&Input { fwd: 1.0, ..Default::default() });
                if self.g.holding().is_none() {
                    self.note(format!("路上脱手 {:?}", self.g.sim.pos(i)));
                    break;
                }
            }
            self.pic();
            self.drop_at(vec3(x, 1.7, 37.0));
            self.pic();
            self.note(format!("木板落在 {:?}", self.g.sim.pos(i)));
        }
        self.wait(2.0);
        self.map((-4.0, 5.0), (-45.0, -30.0));
        let a = self.ground(0.0, -47.0);
        let r = self.g.sim.path(a - Vec3::Y * 0.95, vec2(0.0, 2.0), 4.0);
        self.note(format!("路线 {:.1?}", r.pts));
        self.until("q2", 12.0)
    }
    fn q2_tree(&mut self) -> R {
        self.talk("song")?;
        self.walk(6.6, -47.4, 0.5)?;
        self.stand(6.6, -47.1);
        self.tool(1);
        for k in 0..80 {
            // 从树干朝南的一面砸根部
            let (s, near) = (&self.g.sim, |p: Vec3| vec2(p.x - 6.6, p.z - 45.4).length() < 0.6);
            let up = (0..s.parts.len()).any(|i| s.parts[i].alive && s.lib().get(s.parts[i].mat).name == "wood" && near(s.pos(i)) && s.pos(i).y > 4.0 && s.is_fixed(i));
            if !up {
                self.note(format!("砍了 {k} 下"));
                break;
            }
            self.face(vec3(6.6, self.g.me.pos.y, 45.4));
            self.click();
            self.wait(0.6);
        }
        for _ in 0..4 {
            self.pic();
            self.wait(1.5);
            for i in 0..self.g.sim.parts.len() {
                let s = &self.g.sim;
                if self.log && s.parts[i].alive && s.lib().get(s.parts[i].mat).name == "wood" && s.pos(i).distance(vec3(6.6, 0.0, 38.0)) < 9.0 && s.ents[s.parts[i].ent].name == "tall_pine" {
                    println!("  树段 {:.1} {:.1?} 固定 {}", s.pos(i), s.pose(i).rotation * Vec3::Y, s.is_fixed(i));
                }
            }
        }
        self.map((3.0, 10.0), (-45.0, -29.0));
        self.until("q2", 25.0)
    }

    fn throw(&mut self, p: Vec3) {
        for _ in 0..20 {
            self.face(p);
            self.tick(&Input::default());
        }
        self.tick(&Input { rmb_down: true, ..Default::default() });
        self.wait(1.0);
    }
    /// 矿口栅栏正前方 d 米处
    fn gate(&self, d: f32) -> (f32, f32) {
        let a = 22.0f32.to_radians();
        (-36.4 + d * a.cos(), 12.2 - d * a.sin())
    }
    fn q3_acid(&mut self) -> R {
        self.talk("haipo")?;
        let i = self.part("acid_jar", "glass", -29.0, 8.6).unwrap();
        self.grab(i)?;
        let (x, y) = self.gate(3.4);
        self.walk(x, y, 0.6)?;
        let p = self.ground(-36.4, 12.2) + Vec3::Y * 0.3;
        self.pic();
        self.throw(p);
        self.pic();
        self.wait(6.0);
        self.pic();
        self.until("q3", 60.0)
    }
    fn q3_powder(&mut self) -> R {
        self.talk("haipo")?;
        let i = self.part("powder_keg", "wood", -25.8, 12.0).unwrap();
        self.grab(i)?;
        let (x, y) = self.gate(2.4);
        self.walk(x, y, 0.5)?;
        let p = self.ground(-36.0, 12.0);
        self.drop_at(p);
        self.pic();
        let (x, y) = self.gate(8.5);
        self.walk(x, y, 0.6)?;
        let k = self.part("powder_keg", "wood", -36.4, 12.2).unwrap();
        let (x, y) = self.gate(6.2);
        self.walk(x, y, 0.5)?;
        for _ in 0..8 {
            if !self.g.sim.parts[k].alive || self.g.story.done.iter().any(|d| d == "q3") {
                break;
            }
            let p = self.g.sim.pos(k);
            self.spray(2, p, 2.0);
            self.note(format!("{:?} {:?}", self.g.sim.parts.iter().filter(|p| p.alive && p.mix.is_some() && self.g.sim.ents[p.ent].name == "powder_keg").map(|p| (p.mass, p.t, p.bonds.len())).collect::<Vec<_>>(), self.g.sim.happened));
        }
        self.wait(3.0);
        self.pic();
        self.wait(4.0);
        if self.until("q3", 8.0).is_ok() {
            return Ok(());
        }
        // 碎石堆得高，跳着翻过去
        self.note("翻碎石");
        for (x, y) in [(-36.4, 12.2), (-42.0, 15.0), (-50.0, 20.0)] {
            for _ in 0..500 {
                let d = vec2(x - self.g.me.pos.x, -y - self.g.me.pos.z);
                if d.length() < 0.8 {
                    break;
                }
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.tick(&Input { fwd: 1.0, jump: true, ..Default::default() });
            }
        }
        self.pic();
        self.until("q3", 5.0)
    }
    fn q3_hammer(&mut self) -> R {
        self.talk("haipo")?;
        let (x, y) = self.gate(1.6);
        self.walk(x, y, 0.4)?;
        self.tool(1);
        for k in 0..60 {
            if self.g.story.done.iter().any(|d| d == "q3") {
                break;
            }
            let s = &self.g.sim;
            let at = vec3(-36.4, 2.5, -12.2);
            let i = (0..s.parts.len())
                .filter(|i| s.parts[*i].alive && s.is_fixed(*i) && s.ents[s.parts[*i].ent].name == "mine_gate" && s.parts[*i].mass < 20.0)
                .min_by(|a, b| s.pos(*a).distance(at).total_cmp(&s.pos(*b).distance(at)));
            let Some(i) = i else { break };
            if k % 10 == 0 {
                self.note(format!("第 {k} 锤"));
            }
            let mut p = self.g.sim.pos(i);
            p.y = p.y.min(self.g.me.pos.y + 1.0);
            self.face(p);
            self.click();
            self.wait(0.6);
        }
        self.pic();
        self.until("q3", 10.0)
    }
    /// 列出附近的零件，排查用
    fn around(&self, p: Vec3, r: f32) {
        let s = &self.g.sim;
        for i in (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.pos(*i).distance(p) < r) {
            let q = s.pos(i);
            self.note(format!("  {} 重{:.1}/{:.1} 温{:.0} 在 {:.2},{:.2} 高{:.2}", s.lib().get(s.parts[i].mat).name, s.parts[i].mass, s.parts[i].mass0, s.parts[i].t, q.x, -q.z, q.y));
        }
    }
    /// 把一件铁拿到铁砧旁
    fn iron_to_anvil(&mut self, i: usize) -> R {
        self.grab(i)?;
        self.note(format!("拿着 {:?}", self.g.sim.describe(i)));
        self.walk(29.8, 0.0, 0.6)?;
        let p = self.ground(30.6, 1.2);
        self.drop_at(p);
        self.around(p, 5.0);
        Ok(())
    }
    fn q4_scrap(&mut self) -> R {
        self.talk("tiesheng")?;
        let i = self.part("ship_anchor", "iron", -30.5, -22.5).unwrap();
        self.iron_to_anvil(i)?;
        self.pic();
        self.until("q4", 6.0)
    }
    fn q4_thermite(&mut self) -> R {
        self.talk("tiesheng")?;
        let r = self.part("rust_pile", "rust", -50.6, 23.4).unwrap();
        let a = self.part("aluminum_pile", "aluminum", -54.5, 24.0).unwrap();
        self.grab(a)?;
        let p = self.g.sim.pos(r);
        self.walk(p.x, -p.z, 1.4)?;
        self.drop_at(p + Vec3::Y * 0.4);
        self.pic();
        self.walk(-52.6, 20.5, 0.6)?;
        let p = self.g.sim.pos(r);
        self.spray(2, p, 6.0);
        self.pic();
        self.wait(25.0);
        self.pic();
        self.around(p, 2.5);
        for _ in 0..3 {
            let s = &self.g.sim;
            let i = (0..s.parts.len())
                .filter(|i| s.parts[*i].alive && s.lib().get(s.parts[*i].mat).name == "iron" && s.parts[*i].mix.is_none() && !s.is_fixed(*i))
                .filter(|i| s.pos(*i).distance(p) < 4.0 && s.ents[s.parts[*i].ent].name != "cauldron")
                .max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass));
            let Some(i) = i else { return Err("没有炼出铁".into()) };
            self.iron_to_anvil(i)?;
            if self.until("q4", 4.0).is_ok() {
                return Ok(());
            }
        }
        Err("铁不够".into())
    }
    fn fires(&self) -> Vec<Vec3> {
        let s = &self.g.sim;
        let at = vec2(47.0, 17.0);
        let mut v: Vec<Vec3> = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].burning).map(|i| s.pos(i)).collect();
        v.extend(s.field.around(at, 11.0).into_iter().filter(|i| s.field.fire[*i] > 0.0).map(|i| {
            let p = s.field.pos(i);
            vec3(p.x, s.field.h[i], p.y)
        }));
        v.retain(|p| vec2(p.x, p.z).distance(at) < 12.0);
        v
    }
    fn fight(&mut self, t: usize) -> R {
        self.talk("xiaoman")?;
        self.pic();
        for k in 0..90 {
            if self.g.story.done.iter().any(|d| d == "q5") {
                break;
            }
            let me = self.g.me.pos;
            let Some(p) = self.fires().into_iter().min_by(|a, b| a.distance(me).total_cmp(&b.distance(me))) else {
                self.wait(1.0);
                continue;
            };
            if p.distance(me) > 5.0 {
                let to = p + (me - p).normalize() * 4.0;
                let _ = self.walk(to.x, -to.z, 0.8);
            }
            self.spray(t, p, 1.0);
            if k == 4 {
                self.pic();
            }
        }
        self.note(format!("还有 {} 处火", self.fires().len()));
        self.pic();
        let hay = (0..self.g.sim.parts.len()).filter(|i| self.g.sim.parts[*i].alive && self.g.sim.lib().get(self.g.sim.parts[*i].mat).name == "straw").count();
        self.note(format!("剩下干草 {hay} 件"));
        self.until("q5", 5.0)
    }
    fn q5_water(&mut self) -> R {
        self.fight(3)
    }
    fn q5_cold(&mut self) -> R {
        self.fight(4)
    }
    /// 抱着草垛往灯塔上撞，塔不能塌
    fn q6_ram(&mut self) -> R {
        let count = |b: &Bot| b.g.sim.parts.iter().filter(|p| p.alive && b.g.sim.ents[p.ent].name == "lighthouse").count();
        let i = self.part("hay", "straw", -8.6, 66.0).unwrap();
        self.grab(i)?;
        let n = count(self);
        for k in 0..14 {
            let a = (200.0 + k as f32 * 18.0f32).to_radians();
            self.stand(5.0 + 2.85 * a.cos(), 71.0 + 2.85 * a.sin());
        }
        self.pic();
        let gone = n - count(self);
        if gone > 0 || self.g.sim.happened.contains("collapse") {
            return Err(format!("撞坏了 {gone} 件，{:?}", self.g.sim.happened));
        }
        Ok(())
    }
    fn s1_hay(&mut self) -> R {
        self.talk("xiaoman")?;
        let i = self.part("hay", "straw", 42.0, -14.0).unwrap();
        self.grab(i)?;
        self.walk(47.0, 34.0, 1.5)?;
        self.pic();
        for _ in 0..4 {
            // 抱着干草慢慢走，羊跟上来
            for (x, y) in [(47.0, 38.0), (50.0, 26.0), (48.0, 14.0), (47.0, 3.0), (48.0, -9.0), (54.0, -9.5), (54.0, -4.0)] {
                self.walk(x, y, 0.8)?;
                self.wait(3.0);
                let v: Vec<_> = self.g.people.npcs.iter().filter(|n| n.beast).map(|n| format!("{:.0},{:.0}", n.pos.x, -n.pos.z)).collect();
                self.note(format!("羊在 {v:?}"));
            }
            self.pic();
            self.stand(54.0, -1.2);
            if self.until("s1", 14.0).is_ok() {
                return Ok(());
            }
        }
        Err("羊没有回来".into())
    }
    fn soup(&self) -> Vec3 {
        self.ground(-21.5, -17.0) - Vec3::Y * 0.3
    }
    fn s2_fire(&mut self) -> R {
        self.talk("ahai")?;
        self.walk(-21.5, -15.2, 0.5)?;
        let p = self.soup() + Vec3::Y * 0.5;
        self.spray(3, p, 5.0);
        self.pic();
        for _ in 0..12 {
            let p = self.soup();
            self.spray(2, p, 4.0);
            if self.g.story.done.iter().any(|d| d == "s2") {
                break;
            }
        }
        self.pic();
        self.around(self.soup(), 1.5);
        self.until("s2", 3.0)
    }
    fn s2_lime(&mut self) -> R {
        self.talk("ahai")?;
        self.walk(-21.5, -15.2, 0.5)?;
        let p = self.soup() + Vec3::Y * 0.5;
        self.spray(3, p, 4.0);
        for (x, y) in [(-23.0, -14.6), (-22.2, -14.2)] {
            let i = self.part("quicklime_pile", "quicklime", x, y).unwrap();
            self.grab(i)?;
            self.walk(-21.5, -15.2, 0.4)?;
            let p = self.soup() + Vec3::Y * 1.0;
            self.drop_at(p);
            if self.until("s2", 8.0).is_ok() {
                return Ok(());
            }
        }
        self.around(self.soup(), 1.5);
        self.pic();
        self.until("s2", 3.0)
    }
    /// 存档、回到标题、再读回来，世界应该和原来一样
    fn reload(&mut self) -> R {
        let shape = |g: &Game| {
            let s = &g.sim;
            let mut m = 0.0f64;
            let mut v: Vec<(String, f32, f32)> = vec![];
            for p in s.parts.iter().enumerate().filter(|p| p.1.alive) {
                m += p.1.mass as f64;
                let q = s.pos(p.0);
                v.push((format!("{}/{}", s.ents[p.1.ent].name, s.lib().get(p.1.mat).name), q.x, q.z));
            }
            v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)));
            (v, m, s.hour, g.me.pos, g.story.done.clone(), g.story.tools)
        };
        self.g.sim.arrive(self.g.me.pos);
        let a = shape(&self.g);
        self.g.to_title();
        self.wait(1.0);
        self.g.resume();
        if self.g.mode != lulu::game::Mode::Island {
            return Err("读档失败".into());
        }
        let b = shape(&self.g);
        if a.0.len() != b.0.len() || (a.1 - b.1).abs() > 0.5 || (a.2 - b.2).abs() > 0.01 || a.3.distance(b.3) > 0.05 || a.4 != b.4 || a.5 != b.5 {
            return Err(format!("读回来不一样：零件 {} 和 {}，总重 {} 和 {}，时刻 {} 和 {}，位置 {:?} 和 {:?}", a.0.len(), b.0.len(), a.1, b.1, a.2, b.2, a.3, b.3));
        }
        // 没动过的东西是重新摆的，位置允许差几厘米
        let mut left = b.0.clone();
        for x in &a.0 {
            let near = left.iter().position(|y| x.0 == y.0 && (x.1 - y.1).abs() < 0.08 && (x.2 - y.2).abs() < 0.08);
            let Some(k) = near else {
                let v: Vec<_> = b.0.iter().filter(|y| x.0 == y.0 && (x.1 - y.1).abs() + (x.2 - y.2).abs() < 1.0).collect();
                return Err(format!("读回来少了零件：{x:?}，附近有 {v:?}"));
            };
            left.swap_remove(k);
        }
        // 接着玩两秒，东西不能乱飞乱碎
        let n = b.0.len();
        self.wait(2.0);
        let c = shape(&self.g);
        if c.0.len().abs_diff(n) > 6 {
            let tally = |v: &[(String, f32, f32)]| v.iter().fold(std::collections::BTreeMap::new(), |mut m, x| {
                *m.entry(x.0.clone()).or_insert(0i32) += 1;
                m
            });
            let (was, now) = (tally(&b.0), tally(&c.0));
            let diff: Vec<_> = now.iter().map(|(k, v)| (k, v - was.get(k).unwrap_or(&0))).filter(|x| x.1 != 0).collect();
            return Err(format!("读档后零件从 {n} 变成 {}：{diff:?}", c.0.len()));
        }
        self.note(format!("存档读档正常，{n} 件"));
        Ok(())
    }
    fn finale(&mut self) -> R {
        self.wait(3.0);
        self.pic();
        self.wait(17.0);
        self.pic();
        if !self.g.story.ending.is_some_and(|t| t > 9.0) {
            return Err("没有出现结局".into());
        }
        Ok(())
    }
    fn q6_wire(&mut self) -> R {
        self.talk("laodeng")?;
        for x in [12.8, 10.2] {
            if self.part("iron_bar", "iron", 30.0, 3.0).is_none() {
                for y in [3.0, 4.0] {
                    let p = self.ground(30.0, y) - Vec3::Y * 0.6;
                    self.g.sim.spawn_asset("iron_bar", p, 0.3).unwrap();
                }
            }
            let i = self.part("iron_bar", "iron", 30.0, 3.0).unwrap();
            self.grab(i)?;
            // 从东往西对准缺口
            self.walk(x, 64.6, 0.3)?;
            self.stand(x + 1.9, 65.3);
            let g = self.ground(x, 67.0);
            self.g.me.yaw = 0.0;
            self.pic();
            self.drop_at(g - Vec3::Y * 0.3);
            self.note(format!("铁条 {:?}", self.g.sim.pos(i)));
        }
        self.wait(2.0);
        self.pic();
        self.until("q6", 15.0)
    }
    fn q6_fire(&mut self) -> R {
        self.talk("laodeng")?;
        let i = self.part("hay", "straw", -8.6, 66.0).unwrap();
        self.grab(i)?;
        self.note(format!("拿着 {:?} 想拿 {i} 在 {:?}", self.g.holding(), self.g.sim.pos(i)));
        // 沿石阶绕上塔顶
        let a = 180.0f32.to_radians();
        self.walk(5.0 + 3.3 * a.cos(), 71.0 + 3.3 * a.sin(), 0.3)?;
        for k in 0..14 {
            let a = (200.0 + k as f32 * 18.0f32).to_radians();
            self.stand(5.0 + 2.85 * a.cos(), 71.0 + 2.85 * a.sin());
        }
        self.stand(5.2, 69.6);
        self.note("到塔顶");
        self.pic();
        let p = vec3(5.6, self.g.me.pos.y - 0.6, -71.2);
        self.drop_at(p);
        self.stand(4.2, 69.4);
        // 干草落地会滚开一点，对着它现在的位置喷
        let p = self.g.sim.pos(i);
        self.spray(2, p, 3.0);
        self.pic();
        let h = &self.g.sim.parts[i];
        self.note(format!("干草 在 {:?} 活 {} 燃 {} 温 {:.0} 湿 {:.2} 镜头 {:?}", self.g.sim.pos(i), h.alive, h.burning, h.t, h.wet, self.g.cam.at));
        self.until("q6", 20.0)
    }
}

fn run(b: &mut Bot, what: &str, r: R) {
    if let Err(e) = r {
        let l: Vec<_> = b.g.story.active.keys().cloned().collect();
        panic!("{what}：{e}；进行中 {l:?} 已完成 {:?}", b.g.story.done);
    }
}
macro_rules! solve {
    ($($name:ident $q:literal)*) => { $(
        #[test]
        fn $name() {
            let mut b = Bot::at(stringify!($name), $q);
            let r = b.$name();
            run(&mut b, stringify!($name), r);
        }
    )* };
}
/// 从头玩到尾，每一关之后都存档再读档
#[test]
fn whole_a() {
    let mut b = Bot::new("whole_a");
    let r = (|| {
        b.wait(0.5);
        b.q1_dry()?;
        b.reload()?;
        b.q2_plank()?;
        b.reload()?;
        b.q3_acid()?;
        b.reload()?;
        b.q4_thermite()?;
        b.reload()?;
        b.q5_water()?;
        b.reload()?;
        b.q6_wire()?;
        b.finale()?;
        b.reload()
    })();
    run(&mut b, "whole_a", r);
}
/// 换另一套解法，一口气玩到尾
#[test]
fn whole_b() {
    let mut b = Bot::new("whole_b");
    let r = (|| {
        b.wait(0.5);
        b.q1_hay()?;
        b.q2_ice()?;
        b.q3_powder()?;
        b.q4_scrap()?;
        b.q5_cold()?;
        b.q6_fire()?;
        b.finale()
    })();
    run(&mut b, "whole_b", r);
}
/// 镜头：鼠标能绕着人转，横着走时镜头自己跟过去
#[test]
fn camera() {
    let mut b = Bot::new("camera");
    b.wait(0.5);
    b.put(0.0, -58.0);
    b.wait(0.5);
    let (cam, body) = (b.g.view().eye, b.g.me.hero.yaw);
    for _ in 0..60 {
        b.tick(&Input { look: vec2(0.02, 0.0), ..Default::default() });
    }
    assert!(b.g.view().eye.distance(cam) > 2.0, "转鼠标时镜头没绕着人转");
    assert!((b.g.me.hero.yaw - body).abs() < 0.01, "站着转镜头时人不该跟着转");
    let yaw = b.g.me.yaw;
    for _ in 0..150 {
        b.tick(&Input { side: 1.0, ..Default::default() });
    }
    assert!(yaw - b.g.me.yaw > 0.8, "向右走时镜头没跟过去：{}", yaw - b.g.me.yaw);
    b.wait(1.0);
    let yaw = b.g.me.yaw;
    b.wait(1.0);
    assert!((yaw - b.g.me.yaw).abs() < 0.01, "停下以后镜头还在转");
    // 手上在转鼠标时完全听玩家的
    let yaw = b.g.me.yaw;
    for _ in 0..60 {
        b.tick(&Input { side: 1.0, look: vec2(-0.01, 0.0), ..Default::default() });
    }
    assert!((b.g.me.yaw - yaw - 0.6).abs() < 0.03, "手动转镜头时被干扰了");
    // 顶着墙横走：人没动，镜头就不该一直转
    // 被四面围住时人走不动，镜头就不该一直转
    b.put(0.0, -52.0);
    let p = b.g.me.pos;
    for d in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        b.g.sim.spawn_asset("rock", p - Vec3::Y * 0.95 + d * 1.25, 0.0).unwrap();
        b.g.sim.spawn_asset("rock", p - Vec3::Y * 0.35 + d * 1.25, 0.0).unwrap();
    }
    b.hold_side(2.0);
    let yaw = b.g.me.yaw;
    b.hold_side(2.0);
    assert!((yaw - b.g.me.yaw).abs() < 0.8, "人顶着石头没动，镜头却转了 {}", yaw - b.g.me.yaw);
}
/// 新游戏先看见主角的脸，一动手镜头马上回到背后，操作和准星不受影响
#[test]
fn opening() {
    let mut b = Bot::new("opening");
    let front = |b: &Bot| (b.g.view().eye - b.g.me.pos).dot(b.g.me.dir()) > 1.0;
    b.wait(0.3);
    assert!(front(&b), "开场没看见主角正面");
    let mut last = b.g.view();
    // 五秒内平顺绕到背后，不跳
    for _ in 0..330 {
        b.tick(&Input::default());
        let v = b.g.view();
        assert!(v.eye.distance(last.eye) < 0.12 && v.dir.dot(last.dir) > 0.998, "开场镜头跳了一下");
        last = v;
    }
    assert!(!front(&b) && b.g.cam.shot.is_none());
    let mut b = Bot::new("opening2");
    b.wait(0.3);
    let from = b.g.me.pos;
    for _ in 0..42 {
        b.tick(&Input { fwd: 1.0, ..Default::default() });
    }
    assert!(b.g.cam.shot.is_none(), "玩家动了，开场镜头还不收");
    assert!(b.g.me.pos.distance(from) > 1.5, "开场时走不动");
}
/// 跑起来人会冲到镜头前面一点，停下就归位；瞄准时跟紧
#[test]
fn camera_follows_softly() {
    let mut b = Bot::new("soft");
    b.wait(0.3);
    b.put(0.0, -58.0);
    b.g.me.pitch = -1.0;
    let back = |b: &Bot| (b.g.me.pos - b.g.cam.at).dot(vec3(-b.g.me.yaw.sin(), 0.0, -b.g.me.yaw.cos()));
    let off = |b: &Bot| (b.g.me.pos - b.g.cam.at).dot(b.g.me.right());
    b.wait(1.0);
    let still = off(&b);
    for _ in 0..30 {
        b.tick(&Input { side: 1.0, run: true, ..Default::default() });
    }
    let lead = off(&b) - still;
    assert!(lead > 0.2 && lead < 0.75, "人冲出去的距离不对：{lead}");
    b.wait(1.5);
    assert!((off(&b) - still).abs() < 0.05, "停下后没归位");
    b.put(0.0, -62.0);
    b.g.me.yaw = 0.0;
    for _ in 0..240 {
        b.tick(&Input { fwd: 1.0, ..Default::default() });
    }
    assert!(b.g.me.pitch > -0.5, "一直盯着地走，镜头没有放平：{}", b.g.me.pitch);
    assert!(back(&b) > 1.0);
}
/// 拿起来的东西收在手边：不隔空，不穿进身体，不挡准星；滚轮推得远，也收得回来
#[test]
fn held_close() {
    let mut b = Bot::new("held");
    b.wait(0.3);
    for (name, mat) in [("crate", "wood"), ("hay", "straw"), ("empty_barrel", "wood"), ("bench", "wood")] {
        b.put(0.0, -56.0);
        b.g.me.yaw = 0.0;
        let p = b.g.me.pos;
        b.g.sim.spawn_asset(name, p + vec3(0.0, -0.8, -2.6), 0.0).unwrap();
        b.wait(0.8);
        let i = b.part(name, mat, 0.0, -53.4).unwrap();
        assert!(b.g.sim.body_mass(i) < 130.0, "{name} 太重，不归这条测试管");
        b.grab(i).unwrap();
        for pitch in [-0.1, -0.9, 0.5] {
            b.g.me.pitch = pitch;
            b.wait(0.8);
            let me = b.g.me.pos;
            let f = vec3(-b.g.me.yaw.sin(), 0.0, -b.g.me.yaw.cos());
            let ph = &b.g.sim.phys;
            let boxes: Vec<_> = ph.bodies[b.g.sim.parts[i].body].colliders().iter().map(|c| ph.colliders[*c].compute_aabb()).collect();
            // 朝着身体的那一面离身体中轴多远；身体半径 0.3
            let near = boxes.iter().flat_map(|a| a.vertices()).map(|v| (v - me).dot(f)).fold(f32::MAX, f32::min);
            assert!(near > 0.2 && near < 1.0, "{name} 俯仰 {pitch}：离身体 {near:.2}");
            if pitch == -0.1 {
                let hit = b.g.target().is_some_and(|t| boxes.iter().any(|a| a.contains_local_point(t.0)));
                assert!(!hit, "{name} 挡住了准星");
            }
        }
        b.g.me.pitch = 0.0;
        let far = |b: &Bot| vec2(b.g.holding().unwrap().x - b.g.me.pos.x, b.g.holding().unwrap().z - b.g.me.pos.z).length();
        let close = far(&b);
        for _ in 0..20 {
            b.tick(&Input { wheel: 1.0, ..Default::default() });
        }
        b.wait(1.0);
        assert!(far(&b) > 3.7, "{name} 推不远：{}", far(&b));
        for _ in 0..20 {
            b.tick(&Input { wheel: -1.0, ..Default::default() });
        }
        b.wait(1.0);
        assert!((far(&b) - close).abs() < 0.15, "{name} 收不回来");
        b.click();
        for j in b.g.sim.siblings(i).to_vec() {
            b.g.sim.remove(j);
        }
        b.g.sim.rebuild();
    }
}
/// 只看画面上方那句“下一步”来玩：每一步都有话说，照做就能过前三个任务
#[test]
fn guide_leads() {
    for ice in [false, true] {
        let mut b = Bot::new(if ice { "guide_ice" } else { "guide" });
        let mut seen: Vec<String> = vec![];
        for _ in 0..120 {
            if b.g.story.done.iter().any(|d| d == "q3") {
                break;
            }
            b.wait(0.25);
            let s = b.g.guide().to_string();
            assert!(!s.is_empty(), "没有提示，已完成 {:?}", b.g.story.done);
            if seen.last() != Some(&s) {
                b.note(&s);
                seen.push(s.clone());
            }
            let r = b.obey(&s, ice);
            run(&mut b, &s, r);
        }
        assert!(b.g.story.done.iter().any(|d| d == "q3"), "照着提示做没走通：{:#?}", &seen[seen.len().saturating_sub(12)..]);
        assert!(b.g.story.played < 600.0, "照着提示做也要 {} 秒", b.g.story.played);
    }
}
impl Bot {
    /// 照字面做提示说的事
    fn obey(&mut self, s: &str, ice: bool) -> R {
        let has = |k: &str| s.contains(k);
        let (bars, near) = (self.ground(-36.4, 12.2), self.gate(3.4));
        if has("W A S D") {
            for _ in 0..60 {
                self.tick(&Input { fwd: 1.0, look: vec2(0.01, 0.0), ..Default::default() });
            }
        } else if has("说话") {
            let n = self.g.people.npcs.iter().find(|n| s.contains(&n.title)).unwrap().name.clone();
            self.talk(&n)?;
        } else if has("按 3 拿出火杖") {
            self.tool(2);
        } else if has("走到营火旁") {
            self.walk(4.0, -61.0, 2.6)?;
        } else if has("营火里的柴") {
            let p = self.ground(4.0, -61.0) - Vec3::Y * 0.7;
            self.spray(2, p, 3.0);
        } else if has("去看看断桥") || has("游回岸上") {
            self.walk(0.0, -48.0, 0.8)?;
        } else if has("一个办法：抱一块木板") || has("路边有木板") {
            if ice {
                self.tool(4);
            } else {
                let i = self.part("plank", "wood", -2.0, -49.5).unwrap();
                self.grab(i)?;
            }
        } else if has("抱着木板") {
            // 直着走上桥头
            self.walk(0.0, -48.0, 0.8)?;
            for _ in 0..240 {
                if !self.g.guide().contains("抱着木板") {
                    break;
                }
                let d = vec2(-self.g.me.pos.x, 41.0 - self.g.me.pos.z);
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.tick(&Input { fwd: 1.0, ..Default::default() });
            }
        } else if has("让木板搭过缺口") {
            self.drop_at(vec3(0.0, 1.7, 34.5));
        } else if has("走到水边") {
            self.walk(3.6, -48.0, 0.7)?;
        } else if has("冻到对岸") {
            // 对着身前两三米处冻，再往前走
            let me = self.g.me.pos;
            self.spray(4, vec3(3.6, 0.0, me.z - 2.6), 2.0);
            // 和玩家一样直接往前走，不靠找路
            for _ in 0..16 {
                let d = vec2(3.6 - self.g.me.pos.x, -2.0);
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.tick(&Input { fwd: 1.0, ..Default::default() });
            }
        } else if has("矿口") || has("走到铁栅前") {
            self.walk(near.0, near.1, 0.6)?;
        } else if has("铁栅锁死") || has("抱起酸液坛") {
            let i = self.part("acid_jar", "glass", -29.0, 8.6).ok_or("酸液没了")?;
            self.grab(i)?;
        } else if has("按右键扔出去") {
            self.throw(bars + Vec3::Y * 0.3);
            self.until("q3", 60.0)?;
        } else if has("你过来了") {
            // 回头把近岸的薄冰补厚
            let me = self.g.me.pos;
            for d in [1.6, 2.4, 3.2] {
                self.spray(4, vec3(3.6, 0.0, me.z + d), 2.0);
            }
        } else {
            return Err("机器人不知道怎么照做".into());
        }
        Ok(())
    }
}
/// 在水里把自己周围冻住，要能爬到冰上继续走，不会卡在冰里
#[test]
fn climbs_out_of_ice() {
    let mut b = Bot::new("ice_trap");
    b.g.story.tools = [true; 7];
    b.put(-83.2, 36.8);
    b.wait(2.0);
    assert!(b.g.me.swim, "这里应该是水里 {:?}", b.g.me.pos);
    let me = b.g.me.pos;
    b.g.sim.tool_cold(vec3(me.x, 0.0, me.z), 0.1);
    for k in 0..6 {
        let (s, c) = (k as f32 * 1.05).sin_cos();
        (0..40).for_each(|_| b.g.sim.tool_cold(vec3(me.x + s * 0.7, 0.0, me.z + c * 0.7), 0.1));
    }
    (0..40).for_each(|_| b.g.sim.tool_cold(vec3(me.x, 0.0, me.z), 0.1));
    b.wait(2.0);
    assert!(!b.g.me.swim && b.g.me.grounded && b.g.me.pos.y > 0.8, "没有站到冰上 {:?}", b.g.me.pos);
    let from = b.g.me.pos;
    for _ in 0..30 {
        b.tick(&Input { fwd: 1.0, ..Default::default() });
    }
    assert!(b.g.me.pos.distance(from) > 0.8, "站在冰上走不动");
}
/// 坏掉的存档只能报错，不能崩溃
#[test]
fn bad_save() {
    let mut b = Bot::new("bad_save");
    b.wait(0.5);
    b.g.save_now();
    let good = std::fs::read(&b.g.save_path).unwrap();
    for cut in [0, 3, 40, good.len() / 3, good.len() - 1] {
        std::fs::write(&b.g.save_path, &good[..cut]).unwrap();
        b.g.to_title();
        std::fs::write(&b.g.save_path, &good[..cut]).unwrap();
        b.g.resume();
        assert!(b.g.mode == lulu::game::Mode::Title, "截断到 {cut} 字节居然读进去了");
    }
    for k in 0..60 {
        let mut d = good.clone();
        let at = k * (good.len() / 60) + 5;
        d[at] ^= 0xff;
        std::fs::write(&b.g.save_path, &d).unwrap();
        b.g.mode = lulu::game::Mode::Title;
        b.g.resume();
        assert!(b.g.mode == lulu::game::Mode::Title, "改坏第 {at} 字节居然读进去了");
    }
}
solve! {
    q1_dry "q1" q1_hay "q1"
    q2_ice "q2" q2_plank "q2" q2_tree "q2"
    q3_acid "q3" q3_powder "q3" q3_hammer "q3"
    q4_scrap "q4" q5_water "q5" q5_cold "q5"
    q6_wire "q6" q6_fire "q6" q6_ram "q6"
    s1_hay "q4" s2_fire "q4" s2_lime "q4"
}
#[test]
fn q4_thermite() {
    let mut b = Bot::at("q4_thermite", "q3");
    let r = b.q3_acid().and_then(|_| b.q4_thermite());
    run(&mut b, "q4_thermite", r);
}

// ───────── 第三阶段：开放世界 ─────────
fn boxed(name: &str, f: impl FnOnce(&mut Bot) -> R) {
    let mut b = Bot::new(name);
    b.g.story.tools = [true, true, true, true, true, true, false];
    let r = f(&mut b);
    run(&mut b, name, r);
}
impl Bot {
    /// 右键一下，等锤子落下
    fn dig(&mut self, x: f32, y: f32, fill: bool) {
        if self.g.me.tool != 1 {
            self.tool(1);
        }
        let p = self.ground(x, y) - Vec3::Y * 0.95;
        self.face(p);
        self.tick(&Input { rmb_down: true, run: fill, ..Default::default() });
        for _ in 0..24 {
            self.tick(&Input { run: fill, ..Default::default() });
        }
    }
    fn active(&self, q: &str) -> R {
        if self.g.story.active.contains_key(q) { Ok(()) } else { Err(format!("{q} 没有接上")) }
    }
}
#[test]
fn w1_ditch() {
    boxed("w1_ditch", |b| {
        b.put(110.0, 405.0);
        b.wait(0.5);
        b.talk("huabo")?;
        b.active("w1")?;
        b.put(146.0, 406.0);
        // 从田边一路挖到湖里
        for round in 0..3 {
            for k in 0..14 {
                let x = 143.0 + k as f32 * 1.15;
                b.stand(x - 1.6, 407.6);
                // 从湖往田越挖越低，够深就不再挖
                let want = 8.0 - (158.0 - x) * 0.07;
                let mut n = 0;
                while n < 3 && b.ground(x, 409.5).y - 0.95 > want {
                    b.dig(x, 409.5, false);
                    n += 1;
                }
            }
            b.note(format!("挖了 {round} 遍，沟底 {:?}", (0..8).map(|k| b.ground(143.0 + k as f32 * 2.3, 409.5).y - 0.95).collect::<Vec<_>>()));
        }
        b.pic();
        b.put(118.0, 398.0);
        let r = b.until("w1", 90.0);
        b.pic();
        r
    });
}
#[test]
fn w1_spray() {
    boxed("w1_spray", |b| {
        b.put(110.0, 405.0);
        b.wait(0.5);
        b.talk("huabo")?;
        for k in 0..50 {
            let a = k as f32 * 2.4;
            let r = 8.0 * (k as f32 / 50.0).sqrt();
            let (x, y) = (130.0 + r * a.cos(), 405.0 + r * a.sin());
            if k % 5 == 0 {
                b.put(130.0 + r * 0.5 * a.cos(), 401.0 + r * 0.5 * a.sin());
            }
            let p = b.ground(x, y) - Vec3::Y * 0.95;
            b.spray(3, p, 1.6);
            if b.g.story.done.iter().any(|d| d == "w1") {
                return Ok(());
            }
        }
        b.until("w1", 3.0)
    });
}
#[test]
fn w2_fires() {
    boxed("w2_fires", |b| {
        b.put(62.0, 386.0);
        b.wait(0.5);
        b.talk("huaniang")?;
        b.active("w2")?;
        for (x, y) in [(52.0, 412.0), (66.0, 362.0)] {
            b.put(x, y - 3.0);
            let p = b.ground(x, y) - Vec3::Y * 0.7;
            b.spray(2, p, 2.0);
        }
        b.pic();
        b.until("w2", 6.0)
    });
}
fn pass(b: &mut Bot) -> R {
    b.put(560.0, 142.0);
    b.wait(0.5);
    b.talk("shashen")?;
    b.active("w3")?;
    b.put(630.0, 278.0);
    b.wait(3.5);
    b.pic();
    if b.g.story.done.iter().any(|d| d == "w3") {
        return Err("石头没堵住路".into());
    }
    Ok(())
}
#[test]
fn w3_blast() {
    boxed("w3_blast", |b| {
        pass(b)?;
        for x in [630.0, 631.4] {
            let p = b.ground(x, 288.2) - Vec3::Y * 0.9;
            b.g.sim.spawn_asset("powder_keg", p, 0.0).unwrap();
        }
        b.stand(630.0, 276.0);
        let p = b.ground(630.7, 288.2) - Vec3::Y * 0.4;
        b.put(630.7, 279.5);
        b.spray(2, p, 3.0);
        b.wait(1.0);
        b.put(630.0, 280.0);
        b.wait(3.0);
        b.pic();
        b.until("w3", 14.0)
    });
}
#[test]
fn w3_acid() {
    boxed("w3_acid", |b| {
        pass(b)?;
        // 一直用锤子砸
        for k in 0..60 {
            let Some(i) = b.part("rock_fall", "limestone", 630.6, 288.6) else { break };
            let q = b.g.sim.pos(i);
            if q.distance(b.g.me.pos) > 2.6 {
                b.put(q.x, -q.z - 1.9);
            }
            b.tool(1);
            b.face(q);
            b.click();
            b.wait(0.45);
            if k % 6 == 5 && b.g.story.done.iter().any(|d| d == "w3") {
                return Ok(());
            }
        }
        b.pic();
        b.until("w3", 14.0)
    });
}
#[test]
fn w4_w5_snow() {
    boxed("w4_w5_snow", |b| {
        b.put(-22.0, 648.0);
        b.wait(0.5);
        b.talk("xueweng")?;
        b.active("w4")?;
        b.put(-81.0, 665.6);
        b.pic();
        // 先融再砸
        for a in 0..8 {
            let a = a as f32 * 0.785;
            let p = b.ground(-84.0 + 1.5 * a.cos(), 668.0 + 1.5 * a.sin()) - Vec3::Y * 0.95;
            b.spray(2, p, 2.0);
        }
        b.note(format!("还有冰 {:?}", b.g.sim.field.around(vec2(-84.0, -668.0), 2.2).iter().map(|i| (b.g.sim.field.ice[*i] * 100.0) as i32).collect::<Vec<_>>()));
        b.tool(1);
        for a in 0..9 {
            let r = if a < 5 { 0.8 } else { 1.9 };
            let a = a as f32 * if a < 5 { 1.257 } else { 0.698 };
            let p = vec3(-84.0 + r * a.cos(), 21.5, -668.0 - r * a.sin());
            b.face(p);
            b.tick(&Input { rmb_down: true, ..Default::default() });
            b.wait(0.42);
        }
        b.pic();
        b.note(format!("砸完 {:?}", b.g.sim.field.around(vec2(-84.0, -668.0), 2.2).iter().map(|i| (b.g.sim.field.ice[*i] * 100.0) as i32).collect::<Vec<_>>()));
        b.until("w4", 5.0)?;
        b.put(-22.0, 648.0);
        b.wait(0.5);
        b.talk("xueweng")?;
        b.talk("xueweng")?;
        b.active("w5")?;
        b.put(38.0, 793.0);
        let p = b.ground(40.0, 797.0) - Vec3::Y * 0.7;
        b.spray(2, p, 2.5);
        b.pic();
        b.until("w5", 8.0)?;
        if !b.g.sim.happened.contains(lulu::story::GLIDE) {
            return Err("没有得到滑翔布".into());
        }
        Ok(())
    });
}
#[test]
fn w6_ice() {
    boxed("w6_ice", |b| {
        b.put(-503.0, 200.0);
        b.wait(0.5);
        b.talk("wupo")?;
        b.active("w6")?;
        b.put(-527.0, 224.0);
        b.wait(3.0);
        if b.g.story.done.iter().any(|d| d == "w6") {
            return Err("还没搭路就能走过去".into());
        }
        for k in 0..12 {
            let t = k as f32 / 11.0;
            let (x, y) = (-529.5 - 11.0 * t, 226.5 + 9.5 * t);
            let p = vec3(x, 1.6, -y);
            b.spray(4, p, 2.2);
            if k % 3 == 2 {
                b.stand(x + 2.0, y - 1.7);
            }
        }
        b.pic();
        b.wait(4.0);
        for k in 0..16 {
            let t = k as f32 / 15.0;
            let (x, y) = (-528.0 - 15.0 * t, 225.0 + 13.0 * t);
            let c = b.g.sim.field.cell(x, -y).unwrap();
            let s = b.g.sim.stand(c);
            b.note(format!("{x:.1},{y:.1} 深 {:.2} 冰 {:.3} 温 {:.1} 站 {s:?}", b.g.sim.field.depth(c), b.g.sim.field.ice[c], b.g.sim.field.t[c]));
        }
        b.until("w6", 25.0)
    });
}
