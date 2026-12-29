//! 自动通关：机器人用和玩家一样的输入走路、说话、用工具，把每个主线任务用两种以上办法做完。
use lulu::game::{Game, Input};
use engine::base::math::*;
use engine::view::render::{instance, Renderer};

#[path = "story/trip.rs"]
mod trip;
#[path = "story/wander.rs"]
mod wander;
use trip::Trip;

struct Bot {
    g: Game,
    log: bool,
    eyes: Option<Renderer>,
    shots: u32,
    name: String,
    /// 断桥用冻水的办法
    ice: bool,
    /// 路上学着绑一把石斧，用它放倒大树
    axe: bool,
    /// 上山时为躲断崖偏开了多少
    lean: f32,
    /// 照这一句做的时候昏倒过
    swoon: bool,
    /// 照着提示做了几步
    steps: usize,
}
type R = Result<(), String>;
impl Bot {
    fn new(name: &str) -> Bot {
        let seed = std::env::var("BOT_SEED").ok().and_then(|s| s.parse().ok());
        Bot::from_seed(name, seed.unwrap_or(42))
    }
    /// 换一个随机开头。设了 BOT_SEED，没有点名开头的测试都用它
    fn from_seed(name: &str, seed: u32) -> Bot {
        let mut g = Game::new(false);
        let Ok(mut pg) = lulu::content::compile(&lulu::content::sources()) else { panic!("内容编译不过") };
        pg.seed = seed;
        g.sim.pg = std::sync::Arc::new(pg);
        let d = std::env::temp_dir().join(format!("lulu-test-{}-{name}.sav", std::process::id()));
        g.save_path = d.to_string_lossy().into();
        g.start_new();
        // 设了 BOT_PIC 就在关键处截图到那个文件夹
        let eyes = std::env::var("BOT_PIC").ok().map(|_| {
            Renderer::new(None, &instance(None, engine::view::render::all()), Some(engine::view::render::shot_format())).unwrap()
        });
        Bot { g, log: std::env::var("BOT").is_ok(), eyes, shots: 0, name: name.into(), ice: false, axe: false, lean: 0.0, swoon: false, steps: 0 }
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
        // 醒来时带着的伤，做完第一个任务就歇好了
        if quest > "q1" {
            b.g.me.state = Default::default();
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
            println!("[{:5.0}s {:?} 伤 {:.2}] {}", self.g.story.played, self.g.me.pos, self.g.me.state.hurt, s.as_ref());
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
        self.swoon |= self.g.fainted();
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
            // 正有人跟我说话就走不动，先听完
            for _ in 0..200 {
                if self.g.story.talk.is_none() {
                    break;
                }
                self.tick(&Input { take: true, ..Default::default() });
                self.wait(0.05);
            }
            let feet = self.g.me.pos - Vec3::Y * 0.87;
            let route = self.g.sim.path(feet, vec2(x, -y), r);
            if !route.ok {
                // 在水里就先朝那边游，站在板凳之类的东西上就先下来
                let me = self.g.me.pos;
                if self.g.me.swim || me.y - 0.95 > self.g.sim.ground(me.x, me.z) + 0.25 {
                    self.push(vec3(x, 0.0, -y), if self.g.me.swim { 2.0 } else { 0.6 });
                }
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
                if d.length() < 0.18 {
                    break;
                }
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.g.me.pitch = -0.1;
                let run = self.g.holding().is_none();
                self.tick(&Input { fwd: 1.0, run, jump: stuck > 40, ..Default::default() });
                stuck = if d.length() < last - 0.01 { 0 } else { stuck + 1 };
                last = last.min(d.length());
                if stuck > 100 {
                    // 顶住了就退回来，再往旁边让开，下回从那里再走
                    for k in 0..240 {
                        let (fwd, side) = if k < 90 { (-1.0, 0.0) } else { (0.0, 1.0) };
                        self.tick(&Input { fwd, side, ..Default::default() });
                    }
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
            // 手里拿着家伙时，低头看地按 E 是放下它，要抬头看着人
            self.face(p + Vec3::Y * if self.g.wielding() { 0.6 } else { 0.3 });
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
            if self.g.facing().is_some() {
                // 有别人站在中间，挡着了：往旁边绕开一点再找
                (0..25).for_each(|_| self.tick(&Input { side: 1.0, ..Default::default() }));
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
    /// 照圆点瞄，火却从细柴边上擦过去、烧在后面的石头上：和真人一样，看着火挪到柴上
    fn onto_wood(&mut self, p: Vec3) -> Vec3 {
        let logs: Vec<(usize, Vec3)> = {
            let s = &self.g.sim;
            let wood = s.lib().find("wood");
            let near = |i: &usize| vec2(s.pos(*i).x - p.x, s.pos(*i).z - p.z).length() < 1.2;
            (0..s.parts.len()).filter(|i| s.parts[*i].alive && Some(s.parts[*i].mat) == wood).filter(near).map(|i| (i, s.pos(i))).collect()
        };
        for at in std::iter::once(p).chain(logs.iter().map(|l| l.1)) {
            self.face(at);
            self.g.aim_camera();
            let hit = self.g.cam.aim(&self.g.me, &self.g.sim, 9.0).and_then(|a| a.part);
            if logs.iter().any(|l| Some(l.0) == hit) {
                return at;
            }
        }
        p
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
            // 隔着河没有干路，就和玩家一样朝它直着游过去
            if self.walk(p.x, -p.z, r).is_err() && self.dist(p.x, -p.z) > 5.0 {
                self.push(p, 25.0);
                let _ = self.walk(p.x, -p.z, r);
            }
            self.tool(0);
            // 东西就在脚底下，谁都瞄不着：像人一样先退两步
            for _ in 0..40 {
                let p = self.g.sim.pos(i);
                if vec2(p.x - self.g.me.pos.x, p.z - self.g.me.pos.z).length() > 0.5 {
                    break;
                }
                self.face(p);
                self.tick(&Input { fwd: -1.0, ..Default::default() });
            }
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
        self.note(format!("目标在 {:?}，对着 {:?}，场面 {}", self.g.sim.pos(i), self.g.target(), self.g.filming()));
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
        // 被锅沿挡着时推多了，翻过去以后就偏到那头：看见过了就收回来
        for _ in 0..if short { 6 } else { 0 } {
            for _ in 0..40 {
                self.face(p);
                self.tick(&Input::default());
            }
            let me = flat(self.g.me.pos);
            if self.g.holding().is_none_or(|h| flat(h).distance(me) < flat(p).distance(me) + 0.25) {
                break;
            }
            self.tick(&Input { wheel: -1.0, ..Default::default() });
        }
        for _ in 0..60 {
            self.face(p);
            self.tick(&Input::default());
        }
        // 有柄的东西左键是挥动，按 E 才是放下
        if self.g.wielding() {
            self.tick(&Input { take: true, ..Default::default() });
        } else {
            self.click();
        }
        self.wait(0.8);
    }
    /// 截图时把桥通、矿口打开的镜头从头放一遍，看这种做法挡不挡镜头
    fn film(&mut self, q: &str) {
        use lulu::game::film::Reel;
        let Some(reel) = [("q2", Reel::Bridge), ("q3", Reel::Gate)].into_iter().find(|r| r.0 == q).filter(|_| self.eyes.is_some()) else { return };
        self.g.roll(reel.1);
        for _ in 0..3 {
            self.wait(1.0);
            self.pic();
        }
        self.wait(2.0);
    }
    fn until(&mut self, q: &str, s: f32) -> R {
        for _ in 0..(s * 4.0) as usize {
            if self.g.story.done.iter().any(|d| d == q) {
                self.note(format!("完成 {q}"));
                self.film(q);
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
        // 从岸边一路冻过去；先冻的可能化开，没连上就再走一遍补上
        for k in 0..60 {
            let y = -45.5 + (k % 30) as f32 * 0.6;
            if y > -29.5 || self.g.story.done.iter().any(|d| d == "q2") {
                continue;
            }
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
        if self.until("q3", 20.0).is_ok() {
            return Ok(());
        }
        // 铁条化开了，碎玻璃和盐渣还堆在口子上：和真人一样趟过去，路就通了
        self.note("趟过碎玻璃");
        self.hop(&[(-36.4, 12.2), (-42.0, 15.0), (-50.0, 20.0)]);
        self.pic();
        self.until("q3", 5.0)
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
            self.note(format!("桶在 {p:?}"));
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
        self.hop(&[(-36.4, 12.2), (-42.0, 15.0), (-50.0, 20.0)]);
        self.pic();
        self.until("q3", 5.0)?;
        self.climb_out();
        Ok(())
    }
    /// 从矿坑原路翻回来
    fn climb_out(&mut self) {
        self.hop(&[(-42.0, 15.0), (-36.4, 12.2), self.gate(6.2)]);
    }
    /// 一路跳着直走，翻过找路不认的乱石；翻不动就砸几锤挡路的
    fn hop(&mut self, way: &[(f32, f32)]) {
        for &(x, y) in way {
            let (mut best, mut stuck) = (f32::MAX, 0);
            for _ in 0..1500 {
                let d = vec2(x - self.g.me.pos.x, -y - self.g.me.pos.z);
                if d.length() < 0.8 {
                    break;
                }
                stuck = if d.length() < best - 0.05 { 0 } else { stuck + 1 };
                best = best.min(d.length());
                if stuck > 150 {
                    let ahead = self.g.me.pos + vec3(d.x, 0.0, d.y).normalize() * 1.2;
                    self.tool(1);
                    let s = &self.g.sim;
                    let bar = |i: &usize| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "mine_gate" && s.lib().get(s.parts[*i].mat).name == "iron" && s.pos(*i).distance(ahead) < 1.3;
                    // 拦在身前的是铁栅，就照提示说的砸它
                    if let Some(i) = (0..s.parts.len()).filter(bar).min_by(|a, b| s.pos(*a).distance(ahead).total_cmp(&s.pos(*b).distance(ahead))) {
                        for _ in 0..6 {
                            self.face(self.g.sim.pos(i));
                            self.click();
                            self.wait(0.6);
                        }
                    }
                    for low in [0.0, 0.4, 0.8] {
                        self.face(ahead - Vec3::Y * low);
                        self.click();
                        self.wait(0.6);
                    }
                    (best, stuck) = (f32::MAX, 0);
                }
                self.g.me.yaw = (-d.x).atan2(-d.y);
                self.tick(&Input { fwd: 1.0, jump: true, ..Default::default() });
            }
            self.note(format!("翻到 {x},{y}"));

        }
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
        // 上面压着炉渣时先拿到的是渣，扔到一边再拿
        for _ in 0..5 {
            if self.g.held_part().is_none_or(|h| self.g.sim.siblings(i).contains(&h)) {
                break;
            }
            let me = self.g.me.pos;
            let away = (me - self.g.sim.pos(i)) * vec3(1.0, 0.0, 1.0);
            self.throw(me + away.normalize_or_zero() * 5.0 - Vec3::Y);
            self.grab(i)?;
        }
        self.note(format!("拿着 {:?}", self.g.sim.describe(i)));
        self.walk(29.8, 0.0, 0.6)?;
        // 半路被东西挂掉了，就回头捡起来再走
        for _ in 0..3 {
            if self.g.holding().is_some() {
                break;
            }
            self.note(format!("掉在 {:?}", self.g.sim.pos(i)));
            self.grab(i)?;
            self.walk(29.8, 0.0, 0.6)?;
        }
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
            // 刚炼出来的铁上千度，抱着走半路就烫昏了，先用水浇凉
            let at = self.g.sim.pos(i);
            self.spray(3, at, 6.0);
            self.note(format!("浇过水 {:.0} 度", self.g.sim.parts[i].t));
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
        // 藏在草垛芯里的火浇不着，二三十秒自己就烧完了：真人在旁边等一等也是这样
        self.until("q5", 60.0)
    }
    /// 救火时昏倒会在南岸营地醒来，冰桥早化了：照画面上的提示再冻一条过河
    fn back_north(&mut self) -> R {
        self.wait(8.0);
        for _ in 0..160 {
            let s = self.g.guide().to_string();
            if !s.contains("桥又断了") && !s.contains("一直冻到北岸") {
                return Ok(());
            }
            self.obey(&s)?;
            self.wait(0.25);
        }
        Err("照提示冻冰，没过得了河".into())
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
        self.s1_bait("hay", "straw", 42.0, -14.0)
    }
    /// 不抱干草，拿架子上那块糖
    fn s1_sugar(&mut self) -> R {
        self.s1_bait("sugar_brick", "sugar_lump", 42.6, -4.2)
    }
    fn s1_bait(&mut self, what: &str, mat: &str, x: f32, y: f32) -> R {
        self.talk("xiaoman")?;
        let i = self.part(what, mat, x, y).unwrap();
        self.grab(i)?;
        self.walk(47.0, 34.0, 1.5)?;
        self.pic();
        for _ in 0..4 {
            // 拿着吃的慢慢走，羊跟上来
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
            // 几粒挤在一起时，各找离自己最近的那一粒
            let off = |y: &(String, f32, f32)| (x.1 - y.1).abs().max((x.2 - y.2).abs());
            let near = (0..left.len()).filter(|k| left[*k].0 == x.0 && off(&left[*k]) < 0.08).min_by(|a, b| off(&left[*a]).total_cmp(&off(&left[*b])));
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
    /// 这里的火堆还烧着没有
    fn lit(&self, x: f32, y: f32) -> bool {
        let at = vec3(x, 0.0, -y);
        let s = &self.g.sim;
        (0..s.parts.len()).any(|i| s.parts[i].alive && s.parts[i].burning && s.pos(i).with_y(0.0).distance(at) < 0.6)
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
    let mut t = Trip::new("whole_a", || Bot::new("whole_a"));
    t.leg("q1", |b| {
        b.wait(0.5);
        b.q1_dry()?;
        b.reload()
    });
    t.leg("q2", |b| b.q2_plank().and_then(|_| b.reload()));
    t.leg("q3", |b| b.q3_acid().and_then(|_| b.reload()));
    t.leg("q4", |b| b.q4_thermite().and_then(|_| b.reload()));
    t.leg("q5", |b| b.q5_water().and_then(|_| b.reload()));
    t.leg("q6", |b| {
        b.q6_wire()?;
        b.finale()?;
        b.reload()
    });
}
/// 换另一套解法，一口气玩到尾
#[test]
fn whole_b() {
    let mut t = Trip::new("whole_b", || Bot::new("whole_b"));
    t.leg("q1", |b| {
        b.wait(0.5);
        b.q1_hay()
    });
    t.leg("q2", |b| b.q2_ice());
    t.leg("q3", |b| {
        // 火药偶尔没把碎石全崩开，剩下的照提示用锤子砸，和真人一样
        b.q3_powder().or_else(|e| {
            b.note(format!("火药没全崩开：{e}"));
            b.led("q3", 300)?;
            if b.dist(-52.0, 21.0) < 12.0 {
                b.climb_out();
            }
            Ok(())
        })
    });
    t.leg("q4", |b| b.q4_scrap());
    t.leg("q5", |b| b.q5_cold());
    t.leg("q6", |b| {
        b.back_north()?;
        b.q6_fire()?;
        b.finale()
    });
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
    // 跟得慢，每秒最多转三十来度，但走一阵总会跟到身后
    let mut last = yaw;
    for _ in 0..330 {
        b.tick(&Input { side: 1.0, ..Default::default() });
        assert!((b.g.me.yaw - last).abs() * 60.0 < 0.6, "横着走时镜头转得太快");
        last = b.g.me.yaw;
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
/// 只看画面上方那句“下一步”来玩：从开局做完前三个任务，每一步都有话说
fn from_the_top(name: &str, seed: Option<u32>, ice: bool) {
    let name = seed.map_or(name.to_string(), |n| format!("{name}_{n}"));
    let t = by_prompts(&name, &FIRST[..3], 150, || {
        let mut b = seed.map_or_else(|| Bot::new(&name), |n| Bot::from_seed(&name, n));
        b.ice = ice;
        b
    });
    let s = t.b.g.story.played;
    assert!(!t.whole() || s < 600.0, "照着提示做也要 {s} 秒");
}
#[test]
fn guide_leads() {
    from_the_top("guide", None, false);
    from_the_top("guide_ice", None, true);
}
/// 整章从醒来到点亮灯塔，中间只看提示，不问人；没有哪句话要盯着看太久
#[test]
fn chapter_by_prompts() {
    let t = by_prompts("chapter", &FIRST, 900, || Bot::new("chapter"));
    let s = t.b.g.story.played;
    t.b.note(format!("整章用时 {s:.0} 秒"));
    assert!(!t.whole() || s < 1500.0, "整章照着提示做要 {s:.0} 秒");
}
const FIRST: [&str; 6] = ["q1", "q2", "q3", "q4", "q5", "q6"];
/// 只看提示，一个任务一段地做，步数一起算
fn by_prompts(name: &str, quests: &[&str], steps: usize, start: impl FnOnce() -> Bot) -> Trip {
    let mut t = Trip::new(name, start);
    for q in quests {
        t.leg(q, |b| b.led_on(q, steps));
    }
    t
}
/// 灯塔亮了以后
fn after_light(name: &str, done: &[&str]) -> Bot {
    let mut b = Bot::at(name, "zz");
    b.g.story.done.extend(done.iter().map(|d| d.to_string()));
    b.g.story.tools = [true, true, true, true, true, true, false];
    b
}
/// 桦溪的木工场，前面的都做完了，直接接下一个
fn yard_work(name: &str, q: &str, f: impl FnOnce(&mut Bot) -> R) {
    let mut done = vec!["o1", "o2", "w1"];
    if q == "b2" {
        done.push("b1");
    }
    let mut b = after_light(name, &done);
    b.put(113.0, 392.0);
    b.wait(0.5);
    if q == "b2" {
        b.parch();
    }
    let r = b.talk("huabo").and_then(|_| f(&mut b)).and_then(|_| b.until(q, 30.0));
    run(&mut b, name, r);
    b.note(format!("用时 {:.0} 秒", b.g.story.played));
}
impl Bot {
    /// 推着灯轴滚：它只能朝垂直于轴的方向走，歪了就去顶该往前的那只轮子
    fn roll(&mut self, i: usize, x: f32, y: f32, secs: f32) {
        let flat = |p: Vec3| vec2(p.x, -p.z);
        let t0 = self.g.story.played;
        // 顶在石壁上滚不动，就绕到前面把它往回推几秒
        let (mut mark, mut back) = ((t0, flat(self.g.sim.pos(i))), t0);
        while self.g.story.played - t0 < secs && self.g.sim.parts[i].alive {
            let p = flat(self.g.sim.pos(i));
            let now = self.g.story.played;
            if now - mark.0 > 4.0 {
                if p.distance(mark.1) < 0.4 {
                    back = now + 3.0;
                }
                mark = (now, p);
            }
            let d = (vec2(x, y) - p).normalize_or(Vec2::Y) * if now < back { -1.0 } else { 1.0 };
            // 轴的朝向、滚的方向、离要去的方向还差多少、人相对轴心在哪
            let see = |b: &Bot| {
                let axis = flat(b.wheels(i)).normalize_or(Vec2::X);
                let n = if axis.perp().dot(d) < 0.0 { -axis.perp() } else { axis.perp() };
                (axis, n, n.angle_to(d), flat(b.g.me.pos) - flat(b.g.sim.pos(i)))
            };
            let (axis, n, _, from) = see(self);
            // 不在它背后，就绕过去站好
            if from.dot(n) > -0.3 || from.dot(axis).abs() > 0.35 {
                if from.dot(n) > -0.6 {
                    let s = if from.dot(axis) < 0.0 { -1.0 } else { 1.0 };
                    self.push(vec3(p.x + axis.x * s * 1.6, 0.0, -(p.y + axis.y * s * 1.6)), 1.0);
                }
                let back = p - n * 1.3;
                self.push(vec3(back.x, 0.0, -back.y), 1.0);
            }
            // 正对着顶上去，再把脸转向要去的地方，它自己慢慢转正
            for _ in 0..60 {
                let (axis, n, turn, from) = see(self);
                if from.dot(axis).abs() > 0.6 {
                    break;
                }
                let lean = if self.g.me.push.is_some() { turn.clamp(-0.5, 0.5) } else { 0.0 };
                let v = Vec2::from_angle(lean).rotate(n);
                self.g.me.yaw = (-v.x).atan2(v.y);
                if !self.step_on() {
                    break;
                }
            }
        }
    }
    /// 灯轴从一只轮子指向另一只的方向
    fn wheels(&self, i: usize) -> Vec3 {
        let s = &self.g.sim;
        let far = (0..s.parts.len())
            .filter(|j| s.parts[*j].alive && s.parts[*j].body == s.parts[i].body)
            .max_by(|a, b| {
                s.pos(*a)
                    .distance(s.pos(i))
                    .total_cmp(&s.pos(*b).distance(s.pos(i)))
            });
        far.map_or(Vec3::X, |j| (s.pos(j) - s.pos(i)).normalize_or(Vec3::X))
    }
    fn timbers(&self) -> Vec<usize> {
        let s = &self.g.sim;
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == "timber").collect()
    }
    /// 上一个任务里已经烤干了
    fn parch(&mut self) {
        for i in self.timbers() {
            let p = &mut self.g.sim.parts[i];
            p.mass -= p.wet * 0.9;
            p.wet *= 0.1;
        }
    }
    fn moist(&self, i: usize) -> f32 {
        self.g.sim.parts[i].wet / self.g.sim.parts[i].mass
    }
}
/// 点着两个火堆，木料搁在旁边一步远；干一根挪走一根，空出来的地方烘最后一根
#[test]
fn b1_by_the_fire() {
    yard_work("b1_ring", "b1", |b| {
        // 没点火先摆好：三堆火，东北边各搁一根
        let set = [(110.6, 380.2), (106.4, 385.2), (113.5, 384.2)];
        // 走直线会踢散柴堆的，先从旁边绕
        let go = |b: &mut Bot, x: f32, y: f32| {
            for _ in 0..3 {
                let (me, to) = (vec2(b.g.me.pos.x, -b.g.me.pos.z), vec2(x, y));
                let d = (to - me).normalize_or(Vec2::X);
                let hit = |f: &&(f32, f32)| {
                    let f = vec2(f.0, f.1) - me;
                    (0.3..me.distance(to)).contains(&f.dot(d)) && f.dot(d.perp()).abs() < 1.7
                };
                let Some(f) = set.iter().filter(hit).min_by(|a, b| vec2(a.0, a.1).distance(me).total_cmp(&vec2(b.0, b.1).distance(me))) else { break };
                let f = vec2(f.0, f.1);
                let s = if (f - me).dot(d.perp()) > 0.0 { -1.0 } else { 1.0 };
                let w = f + d.perp() * s * 2.5;
                b.stand(w.x, w.y);
            }
            b.stand(x, y);
        };
        let logs = b.timbers();
        for (i, (x, y)) in logs.iter().zip(set) {
            for k in 0..5 {
                let p = b.g.sim.pos(*i);
                go(b, p.x + 1.0, -p.z + 1.2);
                b.grab(*i)?;
                go(b, x + 2.0, y + 2.0);
                // 手里的东西停得比准星近一点，没搁到位就再往里放一些
                let r = 0.7 - 0.08 * k as f32;
                b.drop_at(vec3(x + r, b.g.sim.ground(x, -y) + 0.2, -y - r));
                if (0.75..1.15).contains(&b.g.sim.pos(*i).with_y(0.0).distance(vec3(x, 0.0, -y))) {
                    break;
                }
            }
            b.note(format!("木料离火堆 {:.2} 米", b.g.sim.pos(*i).with_y(0.0).distance(vec3(x, 0.0, -y))));
        }
        // 一堆一堆来：点着，等干，搬开。干透了还留在火边会着
        let away = [(107.5, 381.6), (109.2, 386.2), (111.6, 386.2)];
        for ((i, (x, y)), (ax, ay)) in logs.iter().zip(set).zip(away) {
            // 从没有木料的那一边点，火堆烤人，隔几步点，点着就退开
            // 走开一看火没着起来，就和人一样回去再点一次
            for _ in 0..3 {
                go(b, x - 2.4, y - 2.4);
                b.spray(2, vec3(x, b.g.sim.ground(x, -y) + 0.25, -y), 4.0);
                b.tool(0);
                go(b, x + 4.0, y + 4.0);
                for _ in 0..400 {
                    if b.moist(*i) < 0.035 || !b.lit(x, y) {
                        break;
                    }
                    b.wait(0.2);
                }
                if b.moist(*i) < 0.035 {
                    break;
                }
                b.note("火灭了，回去再点");
            }
            if b.moist(*i) >= 0.035 {
                return Err(format!("没烘干，含水 {:.2}", b.moist(*i)));
            }
            b.grab(*i)?;
            go(b, ax + 1.2, ay + 1.2);
            b.drop_at(vec3(ax, b.g.sim.ground(ax, -ay) + 0.2, -ay));
            b.note(format!("烘干一根搬开，人伤 {:.2}", b.g.me.state.hurt));
        }
        Ok(())
    });
}
/// 寒气压灭
#[test]
fn b2_cold() {
    yard_work("b2_cold", "b2", |b| {
        // 别站进草堆中间，从东边灭起
        b.stand(105.6, 378.0);
        b.tool(4);
        b.led("b2", 200)
    });
}
/// 先把木料搬到火够不着的地方，再回头照提示灭火
#[test]
fn b2_haul() {
    yard_work("b2_haul", "b2", |b| {
        for (k, i) in b.timbers().into_iter().enumerate() {
            b.grab(i)?;
            // 离草料五步以外：再近，头一根搬完、第三根还没搬，前面的已经烤着了
            let y = 381.0 - k as f32 * 0.8;
            b.stand(112.8, y);
            b.drop_at(vec3(114.0, b.g.sim.ground(114.0, -y) + 0.3, -y));
        }
        b.led("b2", 400)?;
        match b.timbers().iter().any(|i| b.g.sim.parts[*i].char > 0.01) {
            true => Err("搬走的木料还是烧着了".into()),
            false => Ok(()),
        }
    });
}
/// 火还没灭就把木料全搬到了工场外头：提示会叫人搬回来，不会干等
#[test]
fn b2_left_too_far() {
    yard_work("b2_far", "b2", |b| {
        for (k, i) in b.timbers().into_iter().enumerate() {
            let p = b.ground(121.0 + k as f32 * 0.6, 372.0) - Vec3::Y * 0.6;
            let h = b.g.sim.parts[i].body;
            b.g.sim.phys.bodies[h].set_translation(p, true);
        }
        b.led("b2", 200)
    });
}
/// 木料烧焦了一根，人一直守在旁边：提示会叫人去找桦伯要，不会守着灰干等
#[test]
fn b2_one_burnt() {
    yard_work("b2_one", "b2", |b| {
        let i = b.timbers()[0];
        b.g.sim.parts[i].char = 0.8;
        b.g.sim.parts[i].mass *= 0.35;
        b.led("b2", 200)
    });
}
/// 什么也不管，木料就烧了，这一步不会自己过去；重新烤三根还能接上
#[test]
fn b2_nothing_burns_it() {
    let mut b = after_light("b2_none", &["o1", "o2", "w1", "b1"]);
    b.put(113.0, 392.0);
    b.wait(0.5);
    b.parch();
    b.talk("huabo").unwrap();
    b.put(112.0, 398.0);
    b.wait(150.0);
    let char = b.timbers().iter().map(|i| b.g.sim.parts[*i].char).fold(0.0f32, f32::max);
    b.note(format!("木料还剩 {} 根，最焦 {char:.2}", b.timbers().len()));
    assert!(!b.g.story.done.iter().any(|d| d == "b2"), "什么都没做就过了");
    let r = b.led("b2", 400);
    run(&mut b, "烧了以后重来", r);
}
/// 在木工场昏倒一次，醒来在灯塔，照着提示走回去仍然做得完
fn faint_at_yard(q: &str) {
    yard_work(&format!("faint_{q}"), q, |b| {
        b.wait(6.0);
        b.g.me.state.hurt = 1.0;
        b.wait(6.0);
        if b.g.fainted() || !b.g.story.active.contains_key(q) {
            return Err("醒来以后任务没了".into());
        }
        b.led(q, 400)
    });
}
#[test]
fn faint_b1() {
    faint_at_yard("b1");
}
#[test]
fn faint_b2() {
    faint_at_yard("b2");
}
impl Bot {
    /// 冰谷里的灯轴
    fn axle(&self) -> Option<usize> {
        let s = &self.g.sim;
        let iron = s.lib().find("iron");
        let ok = |i: &usize| {
            s.parts[*i].alive
                && Some(s.parts[*i].mat) == iron
                && s.parts[*i].mass > 100.0
                && s.parts[*i].level == 0
                && ["axle", "axle_ice"].contains(&s.ents[s.parts[*i].ent].name.as_str())
        };
        // 有两根时和提示一样，说的是近的那根
        let far = |i: usize| s.pos(i).distance(self.g.me.pos);
        (0..s.parts.len()).filter(ok).min_by(|a, b| far(*a).total_cmp(&far(*b)))
    }
}
/// 冰里的灯轴：先用一种办法照提示清开冰，再推回营地
fn axle_home(name: &str, tool: usize) {
    let mut b = after_light(name, &["o1", "o2", "w1", "b1", "b2", "w4"]);
    b.put(-22.0, 655.0);
    b.wait(0.5);
    let r = b.talk("xueweng").and_then(|_| {
        b.walk(-17.0, 700.6, 1.0)?;
        b.tool(tool);
        b.led("m1", 420)
    });
    b.note(format!("用时 {:.0} 秒", b.g.story.played));
    run(&mut b, name, r);
    assert!(b.g.story.played < 600.0, "十分钟做不完");
    assert!(
        b.axle().is_none(),
        "灯轴该装上雪橇了，还在 {:?}",
        b.axle()
            .map(|i| (b.g.sim.pos(i), b.g.sim.body_mass(i), b.g.sim.parts[i].t))
    );
}
/// 铁轴冻得太冷会被锤子砸断：走开一趟，原处又有一根，照着提示做得完
#[test]
fn m1_snapped() {
    let mut b = after_light("m1_snapped", &["o1", "o2", "w1", "b1", "b2", "w4"]);
    b.put(-22.0, 655.0);
    b.wait(0.5);
    let r = b.talk("xueweng").and_then(|_| {
        b.walk(-17.0, 700.6, 1.0)?;
        b.wait(0.5);
        let i = b.axle().ok_or("没有灯轴")?;
        let rod = b.g.sim.siblings(i).iter().copied().max_by(|p, q| b.g.sim.parts[*p].mass.total_cmp(&b.g.sim.parts[*q].mass)).unwrap();
        let at = b.g.sim.pos(rod);
        b.g.sim.fracture(rod, at);
        b.wait(1.0);
        b.tool(1);
        b.led("m1", 420)
    });
    run(&mut b, "灯轴断了", r);
}
#[test]
fn m1_hammer() {
    axle_home("m1_hammer", 1);
}
#[test]
fn m1_fire() {
    axle_home("m1_fire", 2);
}
/// 第二章只看提示：船靠岸、见船长、引水、烤木料、护住木料
#[test]
fn chapter_two_by_prompts() {
    let t = by_prompts("two", &["o1", "o2", "w1", "b1", "b2"], 500, || {
        let mut b = after_light("two", &[]);
        b.put(1.0, 62.0);
        b
    });
    t.b.note(format!("第二章用时 {:.0} 秒", t.b.g.story.played));
}
/// 第四章只看提示：从白牙山过来，找到沙婶，打通山口
#[test]
fn chapter_four_by_prompts() {
    let t = by_prompts("four", &["w3", "d1", "d2"], 600, || {
        let mut b = after_light("four", &["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5"]);
        b.put(-20.0, 648.0);
        b
    });
    t.b.note(format!("第四章用时 {:.0} 秒", t.b.g.story.played));
}
/// 第五章只看提示：从赤砂过来，找到雾婆，走上沼心岛，熬出灯油，把瘴气散掉
/// 从主菜单选一章进去，什么也不补，照提示能一直做到 q
fn picked(k: usize, q: &str) {
    let name = format!("pick{}", k + 1);
    let mut b = Bot::new(&name);
    let mine = b.g.file(false);
    std::fs::write(&mine, b"mine").unwrap();
    b.g.to_title_unsaved();
    b.g.start_chapter(k);
    b.wait(1.0);
    let who = b.g.story.main_quest(&b.g.sim).unwrap().0.str("who").to_string();
    let far = b.g.people.npc(&who).map(|n| n.pos.distance(b.g.me.pos)).unwrap();
    b.note(format!("{}：站在 {:?}，离 {who} {far:.0} 米，做完的 {:?}，本事 {:?}，路碑 {:?}", b.g.chapter_name(k), b.g.me.pos, b.g.story.done, b.g.story.tools, b.g.sim.happened.iter().filter(|h| h.starts_with("way:")).collect::<Vec<_>>()));
    b.pic();
    assert!(!b.g.guide().to_string().is_empty(), "一进来没有提示");
    assert!(k == 0 || far < 12.0, "要找的人太远");
    // 退出去再接着玩，还是这一章；自己的进度原样没动
    b.g.to_title();
    assert!(b.g.has_apart() && std::fs::read(&mine).unwrap() == b"mine", "动了自己的存档");
    b.g.go_on(true);
    assert!(b.g.apart && b.g.mode == lulu::game::Mode::Island);
    let r = b.led(q, 900);
    run(&mut b, "照提示往下走", r);
    b.g.save_now();
    b.note(format!("做到 {q} 用时 {:.0} 秒", b.g.story.played));
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine", "动了自己的存档");
    // 回到自己的进度，存档又写回原来那份
    b.g.to_title_unsaved();
    b.g.start_new();
    b.g.save_now();
    assert!(!b.g.apart && std::fs::read(&mine).unwrap() != b"mine");
    let _ = std::fs::remove_file(b.g.file(true));
    let _ = std::fs::remove_file(mine);
}
macro_rules! picked {
    ($($name:ident $k:literal $q:literal)*) => { $(
        #[test]
        fn $name() {
            picked($k, $q);
        }
    )* };
}
picked! { pick_1 0 "q2" pick_2 1 "w1" pick_3 2 "m1" pick_4 3 "d1" pick_5 4 "f1" pick_6 5 "a3" }
/// 新开一局，用控制台直接跳到这个任务，只看提示从头做完它。
/// 前面的任务留下的东西（桥、矿口、灯座）都要在，不然这里就走不下去
fn jumped(q: &str) {
    let mut b = Bot::new(&format!("gm_{q}"));
    assert!(b.g.gm_run(&format!("quest {q}")), "{}", b.g.gm_said());
    b.pic();
    let t = b.g.story.played;
    let r = b.led(q, 900);
    run(&mut b, q, r);
    b.note(format!("{q} 用时 {:.0} 秒，伤 {:.2}", b.g.story.played - t, b.g.me.state.hurt));
}
macro_rules! jumped {
    ($($name:ident $q:literal)*) => { $(
        #[test]
        fn $name() {
            jumped($q);
        }
    )* };
}
jumped! {
    gm_q1 "q1" gm_q2 "q2" gm_q3 "q3" gm_q4 "q4" gm_q5 "q5" gm_q6 "q6" gm_o1 "o1" gm_o2 "o2" gm_s1 "s1" gm_s2 "s2"
    gm_w1 "w1" gm_b1 "b1" gm_b2 "b2" gm_w2 "w2" gm_w4 "w4" gm_m1 "m1" gm_w5 "w5" gm_w3 "w3" gm_d1 "d1" gm_d2 "d2"
    gm_w6 "w6" gm_f1 "f1" gm_f2 "f2" gm_a1 "a1" gm_a2 "a2" gm_a3 "a3"
}
/// 玻璃留在窑里凉着，人去雾沼把灯油、瘴气都做完，回来玻璃是整的，差不多能上手了
#[test]
fn chapter_five_while_it_cools() {
    at_kiln("cools", "d2", |b| {
        b.led("d1", 300)?;
        b.talk("shashen")?;
        b.wait(0.5);
        b.talk("shashen")?;
        b.active("d2")?;
        // 等炭烧完、火自己灭了再走
        b.wait(60.0);
        for (q, title) in [("w6", "沼心岛"), ("f1", "不见火的灯油"), ("f2", "吹散瘴气")] {
            b.pick(title);
            b.led(q, 500)?;
            b.note(format!("做完 {q}：{:.0} 秒", b.g.story.played));
        }
        b.pick("不裂的透镜");
        let back = b.g.story.played;
        b.led("d2", 400)?;
        b.note(format!("回来以后又用了 {:.0} 秒", b.g.story.played - back));
        Ok(())
    });
}
#[test]
fn chapter_five_by_prompts() {
    let t = by_prompts("five", &["w6", "f1", "f2"], 700, || {
        let mut b = after_light("five", &["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5", "w3", "d1", "d2"]);
        b.put(560.0, 142.0);
        b
    });
    t.b.note(format!("第五章用时 {:.0} 秒", t.b.g.story.played));
}
/// 开头十分钟：捡干草引火，火边歇好伤，收一件外套穿上，绑一把石斧放倒大树过河，每样只靠提示学会
#[test]
fn opening_teaches() {
    let mut b = Bot::new("teach");
    b.axe = true;
    assert!(b.g.me.state.hurt > 0.2, "醒来该带着伤");
    let r = b.led("q1", 40).and_then(|_| {
        for _ in 0..60 {
            let s = b.g.guide().to_string();
            if s.contains("老松") {
                break;
            }
            b.note(&s);
            b.obey(&s)?;
            b.wait(0.3);
        }
        Ok(())
    });
    run(&mut b, "照着提示学", r);
    assert!(b.g.me.state.hurt < 0.1, "没歇好 {}", b.g.me.state.hurt);
    assert!(b.g.me.bag.worn.iter().any(|p| p.title == "旧外套"), "外套没穿上");
    assert!(b.g.wielding() && b.g.sim.heft(b.g.held_part().unwrap()).edge > 0.3, "没绑成石斧");
    let r = b.led("q2", 120);
    run(&mut b, "用石斧过河", r);
    b.note(format!("用时 {:.0} 秒", b.g.story.played));
    assert!(b.g.story.played < 420.0, "太慢 {}", b.g.story.played);
}
/// 换几个随机开头再来，免得只在某一个开头上碰巧能过。这几个都曾经走不通：
/// 酸液坛扔完了铁栅还没开、手里抱着的木板挡了路、从木板上掉下去困在桥底、冰面认错了路、被人挤进桥板里
#[test]
fn guide_leads_planks() {
    for n in [4, 22, 36, 37, 65] {
        from_the_top("guide_planks", Some(n), false);
    }
}
/// 断桥底下不管从哪儿掉下去，照着提示朝岸边游，一分钟内都上得了岸
#[test]
fn out_from_under_the_bridge() {
    let gap = vec3(0.0, 0.0, 37.0);
    let mut stuck = vec![];
    for (dx, dy) in (-3..=3).flat_map(|x| [-6.0, -3.0, 0.0, 3.0, 6.0].map(|y| (x as f32 * 3.0, y))) {
        let mut b = Bot::at("under", "q2");
        b.g.story.active.insert("q2".into(), 0.0);
        let (x, z) = (gap.x + dx, gap.z - dy);
        if b.g.sim.ground(x, z) > -1.2 {
            continue;
        }
        b.g.me.pos = vec3(x, -0.6, z);
        b.g.sim.arrive(b.g.me.pos);
        let (mut dry, mut p) = (0, gap);
        for k in 0..3600 {
            if let Some(at) = b.g.guide_at().filter(|_| b.g.guide().contains("上岸")) {
                p = at;
            }
            let d = p - b.g.me.pos;
            b.g.me.yaw = (-d.x).atan2(-d.z);
            b.tick(&Input { fwd: 1.0, jump: true, ..Default::default() });
            dry = if b.g.me.swim || b.g.me.pos.y < 0.9 { 0 } else { dry + 1 };
            if dry > 30 {
                b.note(format!("{dx} {dy} 上岸 {:.0} 秒", k as f32 / 60.0));
                break;
            }
        }
        if dry <= 30 {
            stuck.push(format!("从 {dx},{dy} 困在 {:.1}", b.g.me.pos));
        }
    }
    assert!(stuck.is_empty(), "{stuck:#?}");
}
#[test]
fn guide_leads_ices() {
    for n in [4, 20, 33, 52, 64] {
        from_the_top("guide_ices", Some(n), true);
    }
}
/// 后面的主线和岛上的支线也一样
macro_rules! led {
    ($($name:ident $from:literal $who:literal $q:literal)*) => { $(
        #[test]
        fn $name() {
            let mut b = Bot::at(stringify!($name), $from);
            let r = (|| {
                b.talk($who)?;
                b.led($q, 220)
            })();
            run(&mut b, "照着提示做", r);
        }
    )* };
}
led! {
    guide_q4 "q4" "tiesheng" "q4"
    guide_q5 "q5" "xiaoman" "q5"
    guide_q6 "q6" "laodeng" "q6"
    guide_s1 "q4" "xiaoman" "s1"
    guide_s2 "q4" "ahai" "s2"
}
/// 北岸的六个支线
macro_rules! led_far {
    ($($name:ident $x:literal $y:literal $who:literal $q:literal)*) => { $(
        #[test]
        fn $name() {
            boxed(stringify!($name), |b| {
                b.put($x, $y);
                b.wait(0.5);
                b.talk($who)?;
                b.led($q, 200)
            });
        }
    )* };
}
led_far! {
    guide_w1 110.0 405.0 "huabo" "w1"
    guide_w2 62.0 386.0 "huaniang" "w2"
    guide_w3 560.0 142.0 "shashen" "w3"
    guide_w6 -503.0 200.0 "wupo" "w6"
}
/// 从雪线营地起：收网、灯轴、烽火。船已经来过了
#[test]
fn guide_w4_w5() {
    let mut b = after_light("guide_w4_w5", &["o1", "o2", "w1", "b1", "b2"]);
    b.put(-22.0, 648.0);
    b.wait(0.5);
    let r = b.talk("xueweng").and_then(|_| b.led("w5", 700));
    run(&mut b, "照着提示做", r);
}
/// 从营地各处出发、掉进冰谷里，照着提示都爬得上白牙峰，不会冲下断崖
#[test]
fn many_ways_up_the_peak() {
    let up = |x: f32, y: f32| {
        let mut b = after_light(&format!("up{x}-{y}"), &["o1", "o2", "w1", "b1", "b2", "w4", "m1"]);
        b.g.story.active.insert("w5".into(), 0.0);
        b.put(x, y);
        b.wait(0.5);
        let r = b.led("w5", 60);
        b.note(format!("从 {x} {y} 出发，{:.0} 秒，{:?}", b.g.story.played, r.is_ok()));
        r.is_ok()
    };
    let up = &up;
    let ok: Vec<bool> = std::thread::scope(|t| {
        let v: Vec<_> = [(-24.0, 660.0), (-14.0, 660.0), (-8.0, 660.0), (-14.0, 712.0), (4.0, 750.0)].into_iter().map(|(x, y)| t.spawn(move || up(x, y))).collect();
        v.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(ok.iter().all(|k| *k), "有爬不上去的：{ok:?}");
}
/// 上山的路两边随便落在哪儿，照着提示都走得回路上、到得了顶
#[test]
fn astray_on_the_peak() {
    let road: [(f32, f32); 5] = [(17.0, 684.0), (41.0, 746.0), (45.0, 764.0), (47.0, 782.0), (40.0, 797.0)];
    let up = |n: usize| {
        let mut bad = vec![];
        for k in (n..48).step_by(4) {
            // 黄金分割撒点，均匀又每次一样；头一个点是真困住过的
            let (a, b) = ((k as f32 * 0.618_034).fract() * 3.999, ((k as f32 * 0.754_878).fract() - 0.5) * 40.0);
            let (p, q) = (road[a as usize], road[a as usize + 1]);
            let d = vec2(q.0 - p.0, q.1 - p.1);
            let at = vec2(p.0, p.1) + d * a.fract() + d.normalize().perp() * b;
            let at = if k == 0 { vec2(57.0, 777.0) } else { at };
            let mut b = after_light(&format!("astray{k}"), &["o1", "o2", "w1", "b1", "b2", "w4", "m1"]);
            b.g.story.active.insert("w5".into(), 0.0);
            b.put(at.x, at.y);
            b.wait(0.5);
            if b.led("w5", 60).is_err() {
                bad.push(format!("从 {at:.0} 出发，停在 {:.1}：{}", b.g.me.pos, b.g.guide()));
            }
        }
        bad
    };
    let up = &up;
    let bad: Vec<String> = std::thread::scope(|t| {
        let v: Vec<_> = (0..4).map(|n| t.spawn(move || up(n))).collect();
        v.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{bad:#?}");
}
/// 第三章只看提示：从桦溪村一路上山，直到点着峰顶的烽火
#[test]
fn chapter_three_by_prompts() {
    let t = by_prompts("three", &["w4", "m1", "w5"], 900, || {
        let mut b = after_light("three", &["o1", "o2", "w1", "b1", "b2"]);
        b.put(113.0, 392.0);
        b
    });
    t.b.note(format!("第三章用时 {:.0} 秒", t.b.g.story.played));
}
/// 灯轴冻在谷里的时候昏倒、存档再读，任务都还在，接着做得完
#[test]
fn faint_m1() {
    let mut b = after_light("faint_m1", &["o1", "o2", "w1", "b1", "b2", "w4"]);
    b.put(-22.0, 655.0);
    b.wait(0.5);
    let r = b.talk("xueweng").and_then(|_| {
        b.walk(-17.0, 700.6, 1.0)?;
        b.wait(2.0);
        b.g.me.state.hurt = 1.0;
        b.wait(6.0);
        if b.g.fainted() || !b.g.story.active.contains_key("m1") {
            return Err("醒来以后任务没了".into());
        }
        b.reload()?;
        b.led("m1", 420)
    });
    run(&mut b, "灯轴昏倒以后", r);
}
/// 旧存档里先做完了烽火，或者正做到一半，接上灯轴以后都走得下去
#[test]
fn old_saves_meet_the_axle() {
    for had in ["w5 做完", "w5 做到一半"] {
        let mut b = after_light("old_axle", &["o1", "o2", "w1", "b1", "b2", "w4"]);
        if had == "w5 做完" {
            b.g.story.done.push("w5".into());
        } else {
            b.g.story.active.insert("w5".into(), 0.0);
        }
        b.put(-22.0, 655.0);
        b.wait(0.5);
        let r = b.reload().and_then(|_| b.led("m1", 600)).and_then(|_| b.led("w5", 400));
        run(&mut b, had, r);
    }
}
/// 还没有水的时候，桦溪的田要靠挖沟
#[test]
fn guide_w1_dig() {
    let mut b = Bot::new("guide_w1_dig");
    b.put(110.0, 405.0);
    b.wait(0.5);
    let r = b.talk("huabo").and_then(|_| b.led("w1", 60));
    run(&mut b, "照着提示做", r);
}
/// 断桥没修好就自己过了河：海婆照样派活，提示分清两岸，桥随时能补，存档读回来也一样
#[test]
fn crossed_early() {
    let mut b = Bot::at("crossed", "q2");
    b.talk("song").unwrap();
    // 和玩家存档里一样，断桥挂了十一分钟
    *b.g.story.active.get_mut("q2").unwrap() = 660.0;
    b.put(-28.0, 12.0);
    b.wait(0.5);
    for again in [false, true] {
        if again {
            b.g.save_now();
            b.g.to_title();
            b.g.resume();
            b.wait(0.5);
        }
        assert!(b.g.guide().contains("海婆"), "人在矿口，提示却是：{}", b.g.guide());
    }
    // 走回桥边，说的是桥，而且是北岸能做的事
    b.put(3.0, -26.0);
    b.wait(0.5);
    assert!(b.g.guide().contains("老松还过不来") && b.g.guide().contains("按 5"), "{}", b.g.guide());
    b.put(-2.0, -6.0);
    b.wait(0.5);
    let r = b.led("q3", 80);
    run(&mut b, "先做矿口", r);
    assert!(!b.g.story.done.iter().any(|d| d == "q2"), "断桥不该自己完成");
    b.wait(0.5);
    assert!(b.g.guide().contains("铁生"), "矿口做完该去找铁生：{}", b.g.guide());
    // 按 J 换回断桥，从北岸照着做也能修好
    b.pick("断桥");
    let r = b.led("q2", 80);
    run(&mut b, "从北岸补桥", r);
    assert!(b.g.story.tools[3], "补做断桥也要给水");
    b.wait(0.5);
    assert!(b.g.guide().contains("铁生"), "{}", b.g.guide());
}
/// 在同一步停得越久，说得越具体
#[test]
fn guide_gets_clearer() {
    let mut b = Bot::at("clearer", "q2");
    b.talk("song").unwrap();
    let mut said: Vec<String> = vec![];
    for _ in 0..70 {
        b.wait(1.0);
        let s = b.g.guide().split('（').next().unwrap().to_string();
        if !said.contains(&s) {
            said.push(s);
        }
    }
    assert!(said.len() == 3 && said[2].contains("走到木板旁"), "{said:#?}");
}
/// 存档停在哪一步、人在哪一岸，读回来都有话说，而且不会指着做不了的事
#[test]
fn every_step_resumes() {
    let quests = ["q1", "q2", "q3", "q4", "q5", "q6"];
    let who = ["ahe", "song", "haipo", "tiesheng", "xiaoman", "laodeng"];
    for (k, q) in quests.iter().enumerate() {
        let mut b = Bot::at(&format!("resume_{q}"), q);
        for (x, y) in [(0.0, -52.0), (-2.0, -6.0), (-28.0, 12.0), (2.0, 60.0)] {
            for active in [false, true] {
                b.g.story.active.clear();
                b.g.sim.happened.retain(|h| !h.contains(':') || h.starts_with("way"));
                if active {
                    b.g.story.active.insert(q.to_string(), 600.0);
                }
                b.put(x, y);
                b.g.save_now();
                b.g.to_title_unsaved();
                b.g.resume();
                b.tick(&Input { look: vec2(0.5, 0.0), ..Default::default() });
                b.wait(0.6);
                let s = b.g.guide().to_string();
                assert!(!s.is_empty(), "{q} 停在 ({x},{y})，{active}：没有提示");
                if !active && !(*q == "q1" && s.contains("W A S D")) {
                    let n = b.g.people.npc(who[k]).unwrap().title.clone();
                    // 自己先过了河，就先指后面的海婆
                    let ok = s.contains(&n) || *q == "q2" && y > -30.0 && s.contains("海婆");
                    assert!(ok, "{q} 停在 ({x},{y})：{s}");
                }
            }
        }
    }
}
/// 每一步昏倒一次：任务还在，醒来有提示，照着提示仍然做得完
fn faint_then_go_on(q: &str, who: &str) {
    // 过了河的几步，桥得真的搭好，不然醒在南岸回不来
    let over = q > "q2";
    let mut b = Bot::at(&format!("faint_{q}"), if over { "q2" } else { q });
    let r = (|| {
        if over {
            b.q2_plank()?;
            for (k, d) in ["q1", "q2", "q3", "q4", "q5"].iter().enumerate() {
                if *d < q && k > 1 {
                    b.g.story.done.push(d.to_string());
                }
            }
            b.g.story.active.clear();
            b.g.story.tools = [true, true, true, true, true, q > "q5", false];
            b.put(-2.0, -6.0);
            b.wait(0.5);
        }
        b.talk(who)?;
        b.wait(3.0);
        b.g.me.state.hurt = 1.0;
        b.wait(0.5);
        if !b.g.fainted() {
            return Err("没有昏倒".into());
        }
        b.wait(5.0);
        if b.g.fainted() || !b.g.story.active.contains_key(q) && !b.g.story.done.iter().any(|d| d == q) {
            return Err(format!("醒来以后任务没了，进行中 {:?}", b.g.story.active.keys()));
        }
        b.led(q, 220)
    })();
    run(&mut b, &format!("{q} 昏倒以后"), r);
}
macro_rules! faint {
    ($($name:ident $q:literal $who:literal)*) => { $(
        #[test]
        fn $name() {
            faint_then_go_on($q, $who);
        }
    )* };
}
faint! {
    faint_q1 "q1" "ahe"
    faint_q2 "q2" "song"
    faint_q3 "q3" "haipo"
    faint_q4 "q4" "tiesheng"
    faint_q5 "q5" "xiaoman"
    faint_q6 "q6" "laodeng"
}
/// 互不相干的几局分到四个线程上同时跑，结果按原来的次序排好
fn abreast<T: Send, U: Send>(jobs: Vec<T>, f: impl Fn(T) -> U + Sync) -> Vec<U> {
    let left = std::sync::Mutex::new(jobs.into_iter().enumerate());
    let mut out: Vec<(usize, U)> = std::thread::scope(|t| {
        let v: Vec<_> = (0..4)
            .map(|_| {
                t.spawn(|| {
                    let mut got = vec![];
                    loop {
                        let next = left.lock().unwrap().next();
                        let Some((k, j)) = next else { return got };
                        got.push((k, f(j)));
                    }
                })
            })
            .collect();
        v.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}
/// 任务要用的东西烧光、收进背包、沉进海里、压在大石头底下，走开一会儿都补得回来，而且不会越补越多。
/// 摆在一处的几样在同一局里一起弄没，各查各的
fn lost_things(q: &str) {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let stock = pg.defs("quest").find(|x| x.name == q).unwrap().lines("stock");
    // 每一样，和它头一份摆在哪
    let mut names: Vec<(String, Vec2)> = vec![];
    for l in &stock {
        let v: Vec<&str> = l.split_whitespace().collect();
        if !names.iter().any(|n| n.0 == v[0]) {
            names.push((v[0].into(), vec2(v[1].parse().unwrap(), v[2].parse().unwrap())));
        }
    }
    let mut spots: Vec<Vec<(String, Vec2)>> = vec![];
    for n in names {
        match spots.iter_mut().find(|g| g.iter().all(|o| o.1.distance(n.1) < 12.0)) {
            Some(g) => g.push(n),
            None => spots.push(vec![n]),
        }
    }
    let jobs = spots.iter().flat_map(|g| ["毁掉", "背包", "沉海", "压住"].map(|how| (g.clone(), how))).collect();
    let bad = abreast(jobs, |(group, how)| {
        let mut bad: Vec<String> = vec![];
        let mut b = Bot::at(&format!("lost-{q}-{}-{how}", group[0].0), q);
        b.g.story.active.insert(q.into(), 0.0);
        let mid = group.iter().map(|n| n.1).sum::<Vec2>() / group.len() as f32;
        b.put(mid.x + 3.0, mid.y);
        b.wait(1.0);
        let of = |b: &Bot, name: &str| (0..b.g.sim.parts.len()).filter(|i| b.g.sim.parts[*i].alive && b.g.sim.ents[b.g.sim.parts[*i].ent].name == name).collect::<Vec<_>>();
        let had: Vec<Vec<usize>> = group.iter().map(|n| of(&b, &n.0)).collect();
        for ((_, at), had) in group.iter().zip(&had) {
            let deep = {
                let f = &b.g.sim.field;
                let at = vec2(at.x, -at.y);
                let v = f.around(at, 90.0).into_iter().filter(|c| f.depth(*c) > 2.6);
                v.min_by(|a, c| f.pos(*a).distance(at).total_cmp(&f.pos(*c).distance(at))).map(|c| vec3(f.pos(c).x, f.h[c] + 0.4, f.pos(c).y))
            };
            // 近处没有深水，就没处可沉
            if how == "沉海" && deep.is_none() {
                return bad;
            }
            for i in had.clone() {
                let p = b.g.sim.pos(i);
                // 只动原来摆着的那几件
                if !b.g.sim.parts[i].alive || vec2(p.x, -p.z).distance(*at) > 6.0 {
                    continue;
                }
                match how {
                    "毁掉" => b.g.sim.remove(i),
                    "背包" => {
                        if b.g.sim.pocket(i).is_err() {
                            b.g.sim.remove(i);
                        }
                    }
                    "沉海" => {
                        let Some(d) = deep else { continue };
                        let h = b.g.sim.parts[i].body;
                        b.g.sim.phys.bodies[h].set_translation(d, true);
                    }
                    _ => {
                        let stone = b.g.sim.lib().find("stone").unwrap();
                        b.g.sim.spawn_loose(stone, 900.0, p + Vec3::Y * 1.0, Vec3::ZERO, 18.0);
                    }
                }
            }
        }
        b.wait(3.0);
        let lost: Vec<Vec<usize>> = group.iter().map(|n| of(&b, &n.0)).collect();
        // 走到二十来米外等一会儿，再回来看
        b.put(mid.x + 11.0, mid.y + if q == "q2" { -17.0 } else { 17.0 });
        b.wait(if matches!(how, "毁掉" | "背包") { 24.0 } else { 44.0 });
        for (((name, _), had), lost) in group.iter().zip(&had).zip(&lost) {
            // 同一样东西可能摆在几处，在哪一处补上都算
            let at = |l: &String| {
                let v: Vec<&str> = l.split(' ').collect();
                (v[0] == name).then(|| vec2(v[1].parse().unwrap(), -v[2].parse::<f32>().unwrap()))
            };
            let spots: Vec<Vec2> = stock.iter().filter_map(at).collect();
            let whole = |i: &usize| {
                let p = b.g.sim.pos(*i);
                b.g.sim.parts[*i].level == 0 && !lost.contains(i) && spots.iter().any(|s| vec2(p.x, p.z).distance(*s) < 5.0)
            };
            let new = of(&b, name).into_iter().filter(whole).count();
            let one = b.g.sim.pg.clone().build(name, 1).unwrap().parts.len();
            let want = one * stock.iter().filter(|l| l.split(' ').next() == Some(name)).count();
            eprintln!("{q} {name} {how}：原来 {} 件，剩 {}，补了 {new}，一份 {want}", had.len(), lost.len());
            // 补齐以后这一步当场做完、东西装车运走了，也算补上了
            let loaded = b.g.story.done.iter().any(|d| d == q);
            if how != "压住" && !loaded && new * 2 < want {
                bad.push(format!("{q} {name} {how}：没补回来"));
            }
            if new > want * 2 {
                bad.push(format!("{q} {name} {how}：越补越多，{new} 件"));
            }
        }
        bad
    })
    .concat();
    assert!(bad.is_empty(), "{bad:#?}");
}
macro_rules! lost {
    ($($name:ident $q:literal)*) => { $(
        #[test]
        fn $name() {
            lost_things($q);
        }
    )* };
}
lost! { lost_q1 "q1" lost_q2 "q2" lost_q3 "q3" lost_q4 "q4" lost_q6 "q6" lost_b1 "b1" lost_b2 "b2" lost_m1 "m1" lost_d1 "d1" lost_f1 "f1" lost_a2 "a2" lost_a3 "a3" }
impl Bot {
    /// 按 J 直到看着这个任务
    fn pick(&mut self, title: &str) {
        for _ in 0..12 {
            if self.g.story.focus(&self.g.sim).is_some_and(|f| f.0.title == title) {
                return self.wait(0.3);
            }
            self.tick(&Input { next: true, ..Default::default() });
        }
        panic!("按 J 换不到 {title}");
    }
    /// 一直照提示做，直到完成某个任务
    fn led(&mut self, q: &str, steps: usize) -> R {
        self.steps = 0;
        self.led_on(q, steps)
    }
    /// 接着上一段往下做，步数一起算
    fn led_on(&mut self, q: &str, steps: usize) -> R {
        let mut seen: Vec<String> = vec![];
        while self.steps < steps {
            self.steps += 1;
            if self.g.story.done.iter().any(|d| d == q) {
                return Ok(());
            }
            self.wait(0.25);
            if self.g.story.done.iter().any(|d| d == q) {
                return Ok(());
            }
            let s = self.g.guide().to_string();
            if s.is_empty() {
                return Err(format!("没有提示，已完成 {:?}，前面说过 {seen:#?}", self.g.story.done));
            }
            if seen.last() != Some(&s) {
                self.note(&s);
                self.pic();
                seen.push(s.clone());
            }
            self.swoon = false;
            let r = self.obey(&s);
            if self.swoon {
                // 昏倒醒来换了地方，路断没断要查几秒才知道，真人也要先看一眼四周
                self.wait(8.0);
            }
            match r {
                // 路上被狼咬昏了，醒来在灯塔：照着新的提示重新走
                Err(_) if self.swoon => continue,
                r => r.map_err(|e| format!("{s}：{e}"))?,
            }
        }
        Err(format!("照着提示做没走通：{:#?}", &seen[seen.len().saturating_sub(14)..]))
    }
    /// 走到某点附近；太远的地方直接放过去，找路只管眼前这一片
    fn go(&mut self, p: Vec3, r: f32) -> R {
        if self.dist(p.x, -p.z) > 75.0 {
            let d = vec2(self.g.me.pos.x - p.x, self.g.me.pos.z - p.z).normalize() * (r + 5.0);
            self.put(p.x + d.x, -(p.z + d.y));
            self.wait(0.5);
            return Ok(());
        }
        self.walk(p.x, -p.z, r).or_else(|_| self.walk(p.x, -p.z, r + 2.0))
    }
    /// 不找路，朝一个点直走一小段，和玩家按住 W 一样
    fn push(&mut self, to: Vec3, s: f32) {
        for _ in 0..(s * 60.0) as usize {
            let d = vec2(to.x - self.g.me.pos.x, to.z - self.g.me.pos.z);
            if d.length() < 0.2 {
                break;
            }
            self.g.me.yaw = (-d.x).atan2(-d.y);
            if !self.step_on() {
                break;
            }
        }
    }
    /// 往前迈一步。脚前是发红的熔岩就站住：谁都不会往里走
    fn step_on(&mut self) -> bool {
        let (p, yaw, f) = (self.g.me.pos, self.g.me.yaw, &self.g.sim.field);
        let red = |x: f32, z: f32| f.cell(x, z).is_some_and(|c| f.molten(c) && !f.holds(c) && !f.baked(c));
        let ahead = red(p.x - yaw.sin() * 0.5, p.z - yaw.cos() * 0.5) && !red(p.x, p.z);
        self.tick(&Input { fwd: if ahead { 0.0 } else { 1.0 }, ..Default::default() });
        !ahead
    }
    /// 照字面做提示说的事，去哪、对着哪都用画面上那个圆点
    fn obey(&mut self, s: &str) -> R {
        let has = |k: &str| s.contains(k);
        let at = self.g.guide_at();
        let me = self.g.me.pos;
        let key = s.split("按 ").nth(1).and_then(|r| r.chars().next()?.to_digit(10));
        if has("W A S D") {
            for _ in 0..60 {
                self.tick(&Input { fwd: 1.0, look: vec2(0.01, 0.0), ..Default::default() });
            }
            return Ok(());
        }
        if has("腾不出手") {
            // 先接着往上爬，爬不动就松手
            for _ in 0..120 {
                self.tick(&Input { fwd: 1.0, ..Default::default() });
            }
            if self.g.me.climb {
                self.tick(&Input { take: true, ..Default::default() });
            }
            return Ok(());
        }
        if has("按 E") {
            let n = self.g.people.npcs.iter().find(|n| s.contains(&n.title)).unwrap().name.clone();
            let p = self.g.people.npc(&n).unwrap().pos;
            if self.dist(p.x, -p.z) > 75.0 {
                self.go(p, 4.0)?;
            }
            return self.talk(&n);
        }
        if let (true, Some(n)) = (has("拿出") || has("按 5，"), key) {
            self.tool(n as usize - 1);
            return Ok(());
        }
        if has("朝卸货处喷出") {
            return self.pave_back();
        }
        if has("从这一头扫到那一头") {
            let p = at.unwrap();
            self.walk(p.x, -p.z - 2.4, 0.4)?;
            for d in [0.6, 0.3, 0.0, -0.3, -0.6] {
                self.spray(3, p + Vec3::X * d, 0.7);
            }
            return Ok(());
        }
        if has("对准湿木料按住左键烤") {
            let p = at.unwrap();
            self.spray(2, p, 0.5);
            return Ok(());
        }
        if has("把土刨开") {
            let p = at.unwrap();
            let d = (me - p).with_y(0.0).normalize_or(Vec3::X) * 2.2;
            if self.dist(p.x, -p.z) > 3.0 {
                self.walk(p.x + d.x, -(p.z + d.z), 0.6)?;
            }
            self.dig(p.x, -p.z, false);
            return Ok(());
        }
        if has("先走开二十步") {
            // 往来路退开二十米
            let a = (0..12).map(|k| Vec2::from_angle(k as f32 * 0.52) * 20.0).map(|v| (me.x + v.x, -me.z + v.y));
            for (x, y) in a {
                if self.walk(x, y, 2.0).is_ok() {
                    break;
                }
            }
            self.wait(25.0);
            return Ok(());
        }
        if has("你站在坑里") {
            let p = at.unwrap();
            for _ in 0..120 {
                let d = p - self.g.me.pos;
                self.g.me.yaw = (-d.x).atan2(-d.z);
                self.g.me.pitch = 0.0;
                self.tick(&Input { fwd: 1.0, jump: true, ..Default::default() });
            }
            return Ok(());
        }
        if has("走到坑边上") {
            self.push(at.unwrap(), 0.25);
            return Ok(());
        }
        if has("对准坑底的柴") {
            self.spray(2, at.unwrap(), 4.0);
            return Ok(());
        }
        // 路上教的几样
        if has("松开所有按键") {
            self.wait(4.0);
            return Ok(());
        }
        if has("离得太近，") {
            let away = me + (me - at.unwrap()).with_y(0.0).normalize_or(Vec3::X) * 1.5;
            self.push(away, 0.6);
            return Ok(());
        }
        if has("石阶口：") {
            self.stand(5.7, 73.3);
            return Ok(());
        }
        if has("等田喝饱") {
            self.wait(4.0);
            return Ok(());
        }
        if has("离火太近") {
            let away = me + (me - at.unwrap()).with_y(0.0).normalize_or(Vec3::X) * 1.2;
            self.push(away, 1.0);
            return Ok(());
        }
        if has("离火三步远") {
            let p = at.unwrap();
            return self.walk(p.x, -p.z, 2.4);
        }
        if has("点一下旧外套") {
            let k = self.g.me.bag.items.iter().position(|p| p.title == "旧外套").unwrap();
            let pg = self.g.sim.pg.clone();
            self.g.me.bag.wear(k, &pg);
            return Ok(());
        }
        if has("绑起来就是斧子") && !self.axe {
            return self.talk("song");
        }
        if has("按 F 拔一把") || has("按 F 收进背包") && !has("抱起") {
            let p = at.unwrap();
            self.walk(p.x, -p.z, 1.0)?;
            self.tool(0);
            let p = if has("拔") { self.ground(p.x, -p.z) - Vec3::Y * 0.95 } else { p };
            self.face(p);
            self.tick(&Input { stow: true, ..Default::default() });
            self.wait(0.4);
            return Ok(());
        }
        if has("手里的草搓成绳") || has("对准石片按 G") {
            if let Some(p) = at {
                self.walk(p.x, -p.z, 1.3)?;
                self.face(p);
            }
            self.tick(&Input { tie: true, ..Default::default() });
            self.wait(0.6);
            return Ok(());
        }
        if has("倒在水上就是桥") {
            self.walk(6.6, -47.4, 0.5)?;
            self.stand(6.6, -47.1);
            return Ok(());
        }
        if has("按左键一直砍") {
            self.face(vec3(6.6, self.g.me.pos.y, 45.4));
            self.click();
            self.wait(0.8);
            return Ok(());
        }
        if has("铁条横着搭") {
            let p = at.unwrap();
            self.walk(p.x, 64.6, 0.3)?;
            self.stand(p.x + 1.9, 65.3);
            let g = self.ground(p.x, 67.0);
            self.g.me.yaw = 0.0;
            self.drop_at(g - Vec3::Y * 0.3);
            return Ok(());
        }
        // 断桥有几种办法可选
        if has("一个办法：抱一块木板") || has("路边有木板") {
            if self.ice {
                self.tool(4);
                return Ok(());
            }
            let i = self.part("plank", "wood", -2.0, -49.5).unwrap();
            return self.grab(i);
        }
        if has("抱着木板") {
            self.walk(0.0, -48.0, 0.8)?;
            self.push(vec3(0.0, 0.0, 41.0), 3.0);
            return Ok(());
        }
        if has("让木板搭过缺口") {
            self.drop_at(vec3(0.0, 1.7, 34.5));
            return Ok(());
        }
        // 冻一段，走一段
        if has("往前冻") || has("冻硬了再往前走") || has("一直连到对岸") || has("没冻实") {
            let to = at.unwrap();
            let d = vec3(to.x - me.x, 0.0, to.z - me.z).normalize_or_zero();
            for k in [1.6, 2.6] {
                let p = me + d * k;
                let top = self.g.sim.field.level(p.x, p.z).map(|l| l.0);
                if let Some(y) = top.filter(|y| *y > self.g.sim.field.ground(p.x, p.z) + 0.03) {
                    self.spray(4, vec3(p.x, y, p.z), 1.6);
                }
            }
            self.push(to, 0.3);
            return Ok(());
        }
        if has("走到水边") {
            let p = at.unwrap();
            return self.walk(p.x, -p.z, 0.7);
        }
        if has("石阶") && !has("石阶口") {
            // 从西边起步，绕着塔走上去
            self.walk(1.7, 71.0, 0.3)?;
            for k in 0..14 {
                let a = (200.0 + k as f32 * 18.0f32).to_radians();
                self.stand(5.0 + 2.85 * a.cos(), 71.0 + 2.85 * a.sin());
            }
            self.stand(5.4, 72.6);
            return Ok(());
        }
        if has("走进矿坑就行") {
            self.hop(&[self.gate(0.0), (at.unwrap().x, -at.unwrap().z)]);
            return Ok(());
        }
        if has("往下刨") {
            for _ in 0..3 {
                for k in 0..14 {
                    let x = 143.0 + k as f32 * 1.15;
                    self.stand(x - 1.6, 407.6);
                    for _ in 0..3 {
                        if self.ground(x, 409.5).y - 0.95 > 8.0 - (158.0 - x) * 0.07 {
                            self.dig(x, 409.5, false);
                        }
                    }
                }
            }
            self.put(118.0, 398.0);
            self.wait(60.0);
            return Ok(());
        }
        if has("空锅了") {
            self.stand(564.0, 145.0);
            self.click();
            self.wait(0.5);
            return Ok(());
        }
        if has("对准脚前的空地按右键") || has("一直刨") {
            let d = self.g.me.dir().with_y(0.0).normalize_or(Vec3::Z) * 1.4;
            self.dig(me.x + d.x, -(me.z + d.z), false);
            self.note(format!("背着 {:.1} 方，人在 {me:.1}，对着 {:?}", self.g.me.soil, self.g.target()));
            // 一处刨深了就转个身换一处
            self.g.me.yaw += 1.1;
            self.wait(0.1);
            return Ok(());
        }
        // 这句不带圆点
        if has("先在岸上放下") {
            self.click();
            self.wait(1.0);
            return Ok(());
        }
        let Some(p) = at else {
            self.wait(1.0);
            return Ok(());
        };
        if has("推着它往南滚") || has("推歪了") {
            let Some(i) = self.axle() else { return Ok(()) };
            // 推一阵再看一眼提示
            if self.log {
                let s = &self.g.sim;
                let v: Vec<_> = (0..s.parts.len())
                    .filter(|j| {
                        s.parts[*j].alive
                            && s.pos(*j).distance(s.pos(i)) < 1.6
                            && s.ents[s.parts[*j].ent].name == "axle_ice"
                            && s.parts[*j].mass > 1.0
                            && *j != i
                    })
                    .map(|j| (s.parts[j].mass, s.pos(j) - s.pos(i)))
                    .collect();
                println!(
                    "轴 {:.1} 朝 {:.1} 人 {:.1} 旁边 {v:.1?}",
                    s.pos(i),
                    self.wheels(i),
                    self.g.me.pos
                );
            }
            self.roll(i, p.x, -p.z, 12.0);
            return Ok(());
        }
        if has("寒气够不着") {
            self.push(p, 0.4);
            return Ok(());
        }
        if has("接着喷") || matches!(self.g.me.tool, 3 | 4) && (has("把火浇灭") || has("一处一处灭")) {
            let k = if self.g.me.tool == 3 { 3 } else { 4 };
            // 真人是按着不松手，圆点挪到哪就喷到哪；松开一下，冒烟的又会着
            for _ in 0..25 {
                let t = self.g.guide().to_string();
                let Some(p) = self.g.guide_at() else { break };
                if !["接着喷", "把火浇灭", "一处一处灭"].iter().any(|k| t.contains(k)) {
                    break;
                }
                // 太远了浇不着，再走近两步
                if self.g.me.pos.distance(p) > 4.5 {
                    self.push(p, 0.4);
                }
                // 贴得太近，镜头低着头瞄不准，先退开半步
                let off = (self.g.me.pos - p).with_y(0.0);
                if off.length() < 1.0 {
                    self.push(p + off.normalize_or(Vec3::X) * 1.6, 0.4);
                }
                self.spray(k, p, 0.4);
            }
            return Ok(());
        }
        if has("大块的冰") {
            if self.log {
                let s = &self.g.sim;
                let i = self.axle().unwrap();
                let v: Vec<_> = (0..s.parts.len())
                    .filter(|j| s.parts[*j].alive && s.parts[*j].body == s.parts[i].body && *j != i)
                    .map(|j| {
                        (
                            s.lib().get(s.parts[j].mat).name.clone(),
                            s.parts[j].mass,
                            s.pos(j) - s.pos(i),
                            s.is_fixed(j),
                        )
                    })
                    .collect();
                println!(
                    "目标 {p:.1} 对着 {:.1?} 人 {:.1} 连着 {v:.1?}",
                    self.g.target(),
                    self.g.me.pos
                );
            }
            let k = self.g.me.tool;
            // 隔几秒换一边：绕开灯轴走到冰块的另一侧，离它一步多远
            if has("绕到另一边") {
                let turn = (self.g.sim.time / 5.0).floor() as f32 * 1.9;
                let to = p + vec3(turn.cos(), 0.0, turn.sin()) * 1.4;
                let c = vec3(-17.0, 0.0, -704.0);
                let (from, goal) = ((self.g.me.pos - c).with_y(0.0), (to - c).with_y(0.0));
                if from.angle_between(goal) > 0.9 {
                    let side = Vec3::Y.cross(from).normalize_or(Vec3::X);
                    let side = if side.dot(goal) < 0.0 { -side } else { side };
                    self.push(
                        c + (from.normalize_or(Vec3::X) + side).normalize() * 2.6,
                        0.9,
                    );
                } else {
                    self.push(to, 0.8);
                }
            }
            let p = self.g.guide_at().unwrap_or(p);
            self.face(p);
            if k == 2 {
                self.spray(2, p, 1.0);
            } else {
                self.click();
                self.wait(0.6);
            }
            return Ok(());
        }
        if has("对准铁轴按住左键浇") {
            self.spray(3, p, 1.0);
            return Ok(());
        }
        if has("把这根放回") {
            self.go(p, 2.4)?;
            self.drop_at(self.ground(p.x, -p.z) - Vec3::Y * 0.5);
            return Ok(());
        }
        // 烬山那几步
        if ["a1", "a2", "a3"].iter().any(|q| self.g.story.active.contains_key(*q)) && self.dist(LAMP.0, LAMP.1) < 60.0 {
            let far = self.dist(LAMP.0, LAMP.1);
            if has("对准脚前的熔岩") || has("喷宽一点") {
                return self.pave(4, &[-0.8, 0.8], 5.0);
            }
            if has("往石台退两步") {
                self.push(vec3(LAMP.0, 0.0, -LAMP.1), 1.0);
                return Ok(());
            }
            if has("对准圆点那里的熔岩") {
                // 走到断口跟前，左右各喷一段
                let d = vec2(p.x - me.x, p.z - me.z);
                if d.length() > 3.8 {
                    self.push(p - vec3(d.x, 0.0, d.y).normalize() * 3.3, 4.0);
                }
                let side = vec3(-d.y, 0.0, d.x).normalize_or_zero() * 0.8;
                for o in [-side, side] {
                    self.spray(4, p + o, 4.0);
                }
                return Ok(());
            }
            if has("走到熔岩边上") || has("别踩上去。走到") {
                let (x, y) = self.along(13.8, 0.0);
                return self.go(self.ground(x, y), 0.5);
            }
            if has("到了，") {
                self.drop_at(p - Vec3::Y * 1.0);
                return Ok(());
            }
            if has("放到石台") {
                // 从中间绕过去，别踢着已经放好的
                let d = vec2(p.x - LAMP.0, -p.z - LAMP.1);
                let k = 1.0 - 1.7 / d.length();
                self.stand(LAMP.0 + d.x * k, LAMP.1 + d.y * k);
                return Ok(());
            }
            if has("到石台中间了") {
                let side = [-1.6, 0.0, 1.6][self.g.story.played as usize % 3];
                let (x, y) = self.along(1.0, side);
                self.drop_at(self.ground(x, y) - Vec3::Y * 0.6);
                return Ok(());
            }
            if has("顺着黑壳走到石台") {
                if far > 15.6 {
                    let (x, y) = self.along(15.0, 0.0);
                    self.go(self.ground(x, y), 0.6)?;
                }
                let (x, y) = self.along(3.0, 0.0);
                self.stand(x, y);
                return Ok(());
            }
            if has("推着它滚过去") {
                let i = self.axle().ok_or("没有灯轴")?;
                self.roll(i, LAMP.0, LAMP.1, 4.0);
                return Ok(());
            }
            if has("油盆") {
                self.spray(2, p, 2.0);
                return Ok(());
            }
        }
        // 熬油和瘴气洼那几步
        if has("对准锅口上方") && (has("芦苇") || has("生石灰")) {
            return self.tip();
        }
        if has("换成锤子") {
            self.tool(1);
            return Ok(());
        }
        if has("等油浮上来") {
            self.wait(4.0);
            return Ok(());
        }
        if has("等半分钟") {
            if has("退到外面") {
                self.go(p, 1.0)?;
            }
            self.wait(8.0);
            return Ok(());
        }
        if has("去刨土") {
            // 站在自己堆的土包上、四周是自己刨的坑，找路说过不去；人就直着走下去，爬上来
            if self.go(p, 2.0).is_err() {
                self.push(p, 4.0);
            }
            return Ok(());
        }
        if has("按住 Shift 点右键") && has("烂泥") {
            self.dig(p.x, -p.z, true);
            return Ok(());
        }
        // 旧窑那几步
        if has("对准锅口上方") {
            return self.feed(1.15, 0.1, 0.0);
        }
        if has("架回窑里的铁条上：") {
            return self.feed(0.65, 0.05, 0.0);
        }
        if has("把木炭塞进窑膛") {
            let n = self.named("charcoal_pile").into_iter().filter(|i| self.g.sim.pos(*i).with_y(0.0).distance(vec3(KILN.0, 0.0, -KILN.1)) < 1.0).count();
            let (n, s) = [(0.0, 0.0), (0.0, 0.3), (0.0, -0.3), (0.45, 0.2), (0.45, -0.2)][n % 5];
            return self.feed(0.15, n, s);
        }
        if has("退开两步") || has("还在烧（坩埚") {
            let (x, y) = mouth(5.5);
            self.stand(x, y);
            self.wait(4.0);
            return Ok(());
        }
        if has("对准坩埚底下的木炭") {
            let (x, y) = mouth(3.0);
            self.walk(x, y, 0.4)?;
            self.spray(2, vec3(KILN.0 - 0.3, self.g.sim.ground(KILN.0, -KILN.1) + 0.1, -KILN.1), 5.0);
            return Ok(());
        }
        if has("慢慢凉") {
            self.wait(15.0);
            return Ok(());
        }
        if has("按右键把里头的玻璃倒出来") {
            self.walk(563.0, 141.0, 0.6)?;
            self.face(me.with_y(self.g.me.pos.y - 0.9) + vec3(-6.0, 0.0, 0.0));
            self.tick(&Input { rmb_down: true, ..Default::default() });
            self.wait(2.0);
            return Ok(());
        }
        if has("对准玻璃按住左键") {
            self.walk(p.x, -p.z, 2.0)?;
            self.spray(3, p, 1.0);
            return Ok(());
        }
        // 路上被狼撞碎了玻璃，手里只剩一块碎的：先放下，再照着提示重新化
        if has("先放下：按左键") {
            self.click();
            self.wait(1.0);
            return Ok(());
        }
        if has("轻轻放下") {
            self.drop_at(p - Vec3::Y * 1.2);
            self.wait(2.0);
            return Ok(());
        }
        if has("抱起") || has("捧起来") || has("端起来") || has("端出来") {
            let near = |s: &engine::world::sim::Sim, i: usize| s.pos(i).distance(p);
            let sim = &self.g.sim;
            let i = (0..sim.parts.len()).filter(|i| sim.parts[*i].alive && !sim.is_fixed(*i)).min_by(|a, b| near(sim, *a).total_cmp(&near(sim, *b)));
            if self.dist(p.x, -p.z) > 6.0 {
                self.go(p, 2.0)?;
            }
            // 端坩埚、端玻璃腾不出手，被狼一撞就摔：附近有狼先举着火杖把它们吓跑
            for _ in 0..if has("端出来") || has("端起来") { 60 } else { 0 } {
                let w = &self.g.wild;
                if !w.beasts.iter().any(|b| w.kinds[b.kind].hunter && b.pos.distance(self.g.me.pos) < 35.0) {
                    break;
                }
                self.tool(2);
                self.wait(1.0);
            }
            return self.grab(i.unwrap());
        }
        if has("按右键扔出去") {
            self.throw(p - Vec3::Y * 0.6);
            self.wait(12.0);
        } else if has("按左键放下") || has("把干草放下") {
            let p = if has("塔顶") { vec3(4.3, me.y - 0.6, -70.2) } else { p - Vec3::Y * 1.2 };
            self.drop_at(p);
        } else if has("冰按右键") {
            self.face(p);
            self.tick(&Input { rmb_down: true, ..Default::default() });
            self.wait(0.42);
        } else if has("左键一直砸") {
            for _ in 0..6 {
                let sim = &self.g.sim;
                let hard = |i: &usize| sim.parts[*i].alive && ["rock_fall", "mine_gate"].contains(&sim.ents[sim.parts[*i].ent].name.as_str());
                // 说的是铁栅就砸圆点旁边的铁条，不去碰门柱；石头就近砸
                let bars = has("铁栅");
                let from = if bars { p } else { me };
                let iron = |i: &usize| !bars || sim.lib().get(sim.parts[*i].mat).name == "iron";
                let i = (0..sim.parts.len()).filter(hard).filter(iron).min_by(|a, b| sim.pos(*a).distance(from).total_cmp(&sim.pos(*b).distance(from)));
                let Some(i) = i else { break };
                let q = sim.pos(i);
                if q.distance(self.g.me.pos) > 2.6 {
                    self.push(q, 0.5);
                }
                self.face(q);
                self.click();
                self.wait(0.45);
            }
        } else if has("按住左键") {
            let t = self.g.me.tool;
            // 汤锅对着圆点就行，火堆对着柴
            let p = if has("锅") {
                p
            } else if has("柴") || has("火堆") || has("烽火台") {
                self.ground(p.x, -p.z) - Vec3::Y * 0.7
            } else if has("地") || has("冰") {
                self.ground(p.x, -p.z) - Vec3::Y * 0.95
            } else {
                p
            };
            let p = if t == 2 && has("柴") { self.onto_wood(p) } else { p };
            self.spray(t, p, 1.5);
        } else if has("慢慢走") || has("等羊跟上") {
            // 从南边的门进羊圈，走一段等一等
            let to = if me.x < 53.0 && -me.z > -8.5 && (me.x - 54.0).abs() > 1.0 || -me.z > 2.0 { vec3(48.0, 0.0, 9.0) } else { p };
            let near = vec2(me.x, me.z).distance(vec2(to.x, to.z)) < 1.6;
            let to = if near { vec3(54.0, 0.0, 9.5) } else { to };
            let d = vec2(to.x - me.x, to.z - me.z).clamp_length_max(6.0);
            let _ = self.walk(me.x + d.x, -(me.z + d.y), 0.8);
            self.wait(3.0);
        } else if has("站在羊圈") {
            self.stand(54.0, -1.2);
            self.wait(8.0);
        } else if (has("山脊") || has("石脊") || has("白牙峰") || has("陡壁") || has("断崖") || has("山坡")) && self.dist(p.x, -p.z) < 150.0 {
            // 朝着山顶走，陡的地方按住空格爬，气短了就停下来歇。前面是断崖就偏开，像真人一样不往下跳
            for k in 0..240 {
                let me = self.g.me.pos;
                let d = vec2(p.x - me.x, p.z - me.z);
                if d.length() < 2.0 {
                    break;
                }
                let d = d.normalize();
                let drop = |a: f32| {
                    let v = Vec2::from_angle(a).rotate(d);
                    [1.2, 2.2, 3.2].iter().any(|r| me.y - 0.95 - self.g.sim.ground(me.x + v.x * r, me.z + v.y * r) > 1.2 + r * 0.9)
                };
                if k % 10 == 0 {
                    // 绕开了就先沿着那边走一阵，别来回摆
                    let turns = [0.0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.6, -1.6, 2.0, -2.0];
                    self.lean = if self.lean != 0.0 && k % 60 != 0 && !drop(self.lean) { self.lean } else { turns.into_iter().find(|a| !drop(*a)).unwrap_or(0.0) };
                }
                let v = Vec2::from_angle(self.lean).rotate(d);
                self.g.me.yaw = (-v.x).atan2(-v.y);
                let rest = self.g.me.grounded && self.g.me.breath < 0.9 && !self.g.me.climb;
                let slow = self.g.me.pace < 1.5;
                self.tick(&Input { fwd: if rest { 0.0 } else { 1.0 }, jump: !rest && (slow || self.g.me.climb), ..Default::default() });
            }
            let me = &self.g.me;
            let s = format!("上山 {:?} 还有 {:.0} 米，体力 {:.2}", me.pos, self.dist(p.x, -p.z), me.breath);
            self.note(s);
        } else if has("冒火") && self.dist(p.x, -p.z) < 4.0 {
            // 提示说浇到不冒火：到了跟前就接着浇，不光是走过去
            self.spray(self.g.me.tool, p, 1.5);
        } else if has("米") {
            // 还没到跟前就继续走
            let r = [6.0f32, 4.0, 2.0, 1.4].into_iter().find(|r| self.dist(p.x, -p.z) > r + 1.0).unwrap_or(1.0);
            self.go(p, r)?;
        } else {
            self.wait(1.0);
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
    s1_hay "q4" s1_sugar "q4" s2_fire "q4" s2_lime "q4"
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
    b.g.me.state = Default::default();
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
        // 只用火：三十厘米厚的冰，这么大一片要十几亿焦，火杖得绕着圈烧两三分钟
        let left = |b: &Bot| {
            let f = &b.g.sim.field;
            f.around(vec2(-84.0, -668.0), 2.2).iter().map(|i| f.ice[*i]).sum::<f32>() / 61.0
        };
        let (thick, from) = (left(b), b.g.story.played);
        assert!(thick > 0.28, "冰 {thick}");
        while !b.g.story.done.iter().any(|d| d == "w4") {
            // 对着还最厚的地方烧
            let f = &b.g.sim.field;
            let Some(c) = f.around(vec2(-84.0, -668.0), 2.2).into_iter().max_by(|a, b| f.ice[*a].total_cmp(&f.ice[*b])) else { break };
            let p = vec3(f.pos(c).x, f.h[c] + f.depth(c), f.pos(c).y);
            // 离得远就绕到那一边去，站在圈外还冻着的冰上
            if vec2(p.x, p.z).distance(vec2(b.g.me.pos.x, b.g.me.pos.z)) > 3.2 {
                let out = (vec2(p.x, p.z) - vec2(-84.0, -668.0)).normalize_or(Vec2::X) * 3.4;
                b.put(-84.0 + out.x, 668.0 - out.y);
            }
            b.spray(2, p, 1.0);
            if b.g.story.played - from > 200.0 {
                return Err(format!("烧了 200 秒还剩 {:.2} 米", left(b)));
            }
        }
        b.note(format!("烧了 {:.0} 秒", b.g.story.played - from));
        assert!(b.g.story.played - from > 50.0, "化得太快，能量对不上");
        b.until("w4", 5.0)?;
        b.put(-22.0, 648.0);
        b.wait(0.5);
        b.talk("xueweng")?;
        // 中间的灯轴另有测试，这里当它已经送到了
        b.g.story.done.extend(["o1", "o2", "m1"].map(String::from));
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
/// 真人玩到这里停住了：人在汤锅旁 5 米，背对着它。接着照提示做，两个任务都要能走通
#[test]
fn player_save_goes_on() {
    let mut b = Bot::new("player");
    std::fs::copy("tests/data/player5.sav", &b.g.save_path).unwrap();
    b.g.resume();
    b.wait(0.5);
    let r = b.led("s2", 40).and_then(|_| b.led("q3", 300));
    run(&mut b, "接着玩家的存档玩", r);
}
/// 选了最难的一档，照样爬得上最高的山
#[test]
fn hard_mode_reaches_the_peak() {
    let mut b = after_light("hard", &["o1", "o2", "w1", "b1", "b2"]);
    b.g.settings.ease = lulu::game::settings::Ease::Hard;
    b.g.keep_settings();
    b.put(-22.0, 648.0);
    b.wait(0.5);
    let r = b.talk("xueweng").and_then(|_| b.led("w5", 700));
    run(&mut b, "hard", r);
}

// ───────── 任务的歪办法 ─────────
impl Bot {
    /// 离矿门正中最近的细铁条
    fn bar(&self) -> Option<usize> {
        let s = &self.g.sim;
        let at = vec3(-36.4, 2.5, -12.2);
        let ok = |i: &usize| s.parts[*i].alive && s.is_fixed(*i) && s.parts[*i].mass < 20.0 && s.ents[s.parts[*i].ent].name == "mine_gate" && s.lib().get(s.parts[*i].mat).name == "iron";
        (0..s.parts.len()).filter(ok).min_by(|a, b| s.pos(*a).distance(at).total_cmp(&s.pos(*b).distance(at)))
    }
    /// 先冻透再砸，省力得多
    fn q3_frozen(&mut self) -> R {
        self.talk("haipo")?;
        let (x, y) = self.gate(1.6);
        self.walk(x, y, 0.4)?;
        let mut n = 0;
        while let (Some(i), true) = (self.bar(), n < 24) {
            if self.g.story.done.iter().any(|d| d == "q3") {
                break;
            }
            let mut p = self.g.sim.pos(i);
            p.y = p.y.min(self.g.me.pos.y + 1.0);
            if self.g.sim.parts[i].t > -30.0 {
                self.spray(4, p, 3.0);
                self.tool(1);
            }
            self.face(p);
            self.click();
            self.wait(0.6);
            n += 1;
        }
        self.note(format!("一共砸了 {n} 下"));
        self.until("q3", 10.0)
    }
    /// 铁锈装进背包带回铁匠铺，和木炭一起放锅里烧，浇凉了再舀出来
    fn q4_charcoal(&mut self) -> R {
        self.talk("tiesheng")?;
        self.put(-46.0, 17.0);
        self.wait(0.5);
        let stow = Input { stow: true, ..Default::default() };
        let i = self.part("rust_pile", "rust", -50.6, 23.4).unwrap();
        self.grab(i)?;
        self.tick(&stow);
        self.wait(0.4);
        if self.g.me.bag.items.is_empty() {
            return Err("铁锈收不进背包".into());
        }
        self.put(24.0, 1.0);
        self.wait(0.5);
        let i = self.part("charcoal_pile", "charcoal", 25.6, 0.6).unwrap();
        self.grab(i)?;
        self.tick(&stow);
        self.wait(0.4);
        let pot = self.ground(26.4, 5.2) - Vec3::Y * 0.15;
        self.walk(26.4, 3.4, 0.3)?;
        while !self.g.me.bag.items.is_empty() {
            self.tool(0);
            self.g.draw_out(0, true);
            self.wait(0.4);
            self.drop_at(pot + Vec3::Y * 0.85);
        }
        let c = (0..self.g.sim.parts.len()).filter(|i| self.g.sim.parts[*i].alive && self.g.sim.parts[*i].mix.is_some()).min_by(|a, b| self.g.sim.pos(*a).distance(pot).total_cmp(&self.g.sim.pos(*b).distance(pot))).unwrap();
        self.note(format!("锅里 {:?}", self.g.sim.describe(c)));
        // 烧到上千度的锅，站近了烤得慌
        self.walk(26.4, 1.6, 0.3)?;
        self.spray(2, pot, 30.0);
        self.note(format!("锅里 {:?}", self.g.sim.describe(c)));
        for _ in 0..8 {
            if self.g.sim.parts[c].t < 60.0 {
                break;
            }
            self.spray(3, pot, 4.0);
        }
        self.note(format!("锅里 {:?}", self.g.sim.describe(c)));
        self.walk(26.4, 3.4, 0.3)?;
        self.tool(0);
        self.face(pot + Vec3::Y * 0.1);
        self.tick(&Input { take: true, ..Default::default() });
        self.wait(0.4);
        self.note(format!("手里 {:?}", self.g.held_part().map(|i| self.g.sim.describe(i))));
        self.walk(29.8, 0.0, 0.6)?;
        let p = self.ground(30.6, 1.2);
        self.drop_at(p);
        self.until("q4", 6.0)
    }
    /// 往两处断口轮流泼水，水把铜缆连起来
    fn q6_water(&mut self) -> R {
        self.talk("laodeng")?;
        self.wait(24.0);
        self.walk(11.5, 64.6, 0.4)?;
        for k in 0..6 {
            let x = [12.8, 10.2][k % 2];
            // 从缺口一头扫到另一头
            for d in [0.6, 0.3, 0.0, -0.3, -0.6] {
                let g = self.ground(x + d, 67.0) - Vec3::Y * 0.9;
                self.spray(3, g, 0.7);
            }
            let on = self.g.sim.parts.iter().any(|p| p.alive && p.lamp && p.power > 0.0);
            let f = &self.g.sim.field;
            let c = |x: f32| f.cell(x, -67.0).map(|c| (f.depth(c), f.damp[c]));
            self.note(format!("泼第 {} 下，灯 {on}，东 {:?} 西 {:?}", k + 1, c(12.8), c(10.2)));
            if self.g.story.done.iter().any(|d| d == "q6") {
                break;
            }
        }
        self.pic();
        self.until("q6", 8.0)
    }
    /// 站在断开的铜缆边拿出水，后面照提示泼
    fn q6_led_water(&mut self) -> R {
        self.talk("laodeng")?;
        self.wait(24.0);
        self.walk(11.5, 63.6, 0.4)?;
        self.tool(3);
        self.led("q6", 12)
    }
    /// 去铁匠铺拿铁条，后面照提示把电接上
    fn q6_led_wire(&mut self) -> R {
        self.talk("laodeng")?;
        self.wait(24.0);
        self.put(28.0, -1.0);
        self.wait(0.5);
        self.led("q6", 40)
    }
    /// 砸断的铁栅拿去交差，不够就再砸几根
    fn q4_bars(&mut self) -> R {
        self.talk("tiesheng")?;
        let mut used = vec![];
        for _ in 0..8 {
            for _ in 0..40 {
                let s = &self.g.sim;
                let ok = |i: &usize| s.parts[*i].alive && !s.is_fixed(*i) && !used.contains(i) && s.ents[s.parts[*i].ent].name == "mine_gate" && s.lib().get(s.parts[*i].mat).name == "iron" && s.pos(*i).distance(vec3(-36.4, 2.5, -12.2)) < 9.0;
                let i = (0..s.parts.len()).filter(ok).max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass));
                if let Some(i) = i {
                    self.note(format!("断铁条 {:.1} 公斤", s.parts[i].mass));
                    used.push(i);
                    self.iron_to_anvil(i)?;
                    break;
                }
                let Some(i) = self.bar() else { break };
                let (x, y) = self.gate(1.6);
                self.walk(x, y, 0.4)?;
                self.tool(1);
                let mut p = self.g.sim.pos(i);
                p.y = p.y.min(self.g.me.pos.y + 1.0);
                self.face(p);
                self.click();
                self.wait(0.6);
            }
            if self.until("q4", 3.0).is_ok() {
                return Ok(());
            }
        }
        Err("铁不够".into())
    }
}
/// 桥搭好以后老松自己过得来；掉进水里就游上岸，接着走
#[test]
fn song_gets_across() {
    for way in 0..3 {
        let mut b = Bot::at("song", "q2");
        let r = match way {
            0 => b.q2_plank(),
            1 => b.q2_tree(),
            _ => b.q2_ice(),
        };
        run(&mut b, "过河", r);
        // 让开桥头。老松在哪、泡在水里多久
        b.put(-6.0, -50.0);
        let (mut wet, mut worst, mut home) = (0, 0, None);
        for t in 0..240 {
            b.wait(0.5);
            let p = b.g.people.npc("song").unwrap().pos;
            let deep = b.g.sim.field.level(p.x, p.z).map_or(0.0, |l| l.0 - p.y + 0.87);
            if t % 20 == 0 {
                b.note(format!("  老松 {p:?} 深 {deep:.2}"));
            }
            wet = if deep > 0.95 { wet + 1 } else { 0 };
            worst = worst.max(wet);
            if -p.z > -28.0 {
                home = Some(t / 2);
                break;
            }
        }
        b.note(format!("办法 {way}：{home:?} 秒过河，最久泡了 {} 秒，在 {:?}", worst / 2, b.g.people.npc("song").unwrap().pos));
        assert!(worst < 40, "办法 {way}：在水里泡了 {} 秒", worst / 2);
        assert!(home.is_some(), "办法 {way}：两分钟还没过河，停在 {:?}", b.g.people.npc("song").unwrap().pos);
    }
}
solve! { q6_water "q6" q6_led_water "q6" q3_frozen "q3" q4_charcoal "q4" q6_led_wire "q6" }
#[test]
fn q4_bars() {
    let mut b = Bot::at("q4_bars", "q3");
    let r = b.q3_hammer().and_then(|_| b.q4_bars());
    run(&mut b, "q4_bars", r);
}
/// 拿电杖打断缆，灯只闪一下，不算点亮：那是在告诉人这一头通着塔
#[test]
fn zap_only_blinks_the_lamp() {
    let mut b = Bot::at("blink", "q6");
    b.talk("laodeng").unwrap();
    b.walk(8.0, 65.3, 0.6).unwrap();
    let p = b.g.sim.pos(b.part("", "copper", 9.0, 67.0).unwrap());
    b.tool(5);
    let mut lit = false;
    for _ in 0..25 {
        b.face(p);
        b.click();
        b.wait(0.3);
        lit |= b.g.sim.parts.iter().any(|p| p.alive && p.lamp && p.power > 0.0);
    }
    b.wait(6.0);
    assert!(lit, "灯没有闪");
    assert!(!b.g.story.done.iter().any(|d| d == "q6"), "徒手放电也算点亮了");
}

// ───────── 第四章：旧窑里化玻璃，慢慢凉 ─────────
/// 旧窑，口子朝西北
const KILN: (f32, f32) = (570.0, 141.0);
/// 站在窑口外 d 米
fn mouth(d: f32) -> (f32, f32) {
    (KILN.0 - 0.875 * d, KILN.1 + 0.485 * d)
}
impl Bot {
    fn named(&self, ent: &str) -> Vec<usize> {
        let s = &self.g.sim;
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == ent).collect()
    }
    /// 坩埚里装东西的那一件
    fn pan(&self) -> usize {
        *self.named("crucible").iter().find(|i| self.g.sim.parts[**i].mix.is_some()).expect("坩埚没了")
    }
    fn pan_holds(&self, m: &str) -> f32 {
        let s = &self.g.sim;
        let m = s.lib().find(m);
        s.parts[self.pan()].mix.as_ref().unwrap().items.iter().filter(|q| Some(q.0) == m).map(|q| q.1).sum()
    }
    /// 离窑口外面最近的一堆，抱起来
    fn fetch(&mut self, ent: &str) -> R {
        let far = |b: &Bot, i: usize| b.g.sim.pos(i).with_y(0.0).distance(vec3(KILN.0, 0.0, -KILN.1));
        let me = self.g.me.pos;
        let i = self.named(ent).into_iter().filter(|i| far(self, *i) > 1.4).min_by(|a, b| self.g.sim.pos(*a).distance(me).total_cmp(&self.g.sim.pos(*b).distance(me)));
        self.grab(i.ok_or(format!("没有 {ent}"))?)
    }
    /// 站到窑口，把手里的东西放进窑膛或坩埚：离窑心多近、偏哪边、多高
    fn feed(&mut self, up: f32, near: f32, side: f32) -> R {
        let (x, y) = mouth(2.6);
        self.walk(x, y, 0.4)?;
        let (x, y) = mouth(1.75);
        self.stand(x, y);
        let (x, y) = mouth(near);
        let p = vec3(x + 0.485 * side, self.g.sim.ground(KILN.0, -KILN.1) + up, -(y + 0.875 * side));
        self.drop_at(p);
        let (x, y) = mouth(2.6);
        self.stand(x, y);
        self.face(p);
        Ok(())
    }
    /// 窑膛里每一堆在哪、着没着
    fn hearth(&self) -> String {
        let s = &self.g.sim;
        let at = vec3(KILN.0, s.ground(KILN.0, -KILN.1), -KILN.1);
        let all = ["charcoal_pile", "rust_pile", "aluminum_pile", "sand_heap"].iter().flat_map(|n| self.named(n));
        let near = all.filter(|i| s.pos(*i).distance(at) < 1.8);
        near.map(|i| format!("{} {:.1} 公斤 {:.0} 度{} {:.1?}；", s.lib().get(s.parts[i].mat).title, s.parts[i].mass, s.parts[i].t, if s.parts[i].burning { " 着" } else { "" }, (s.pos(i) - at).to_array())).collect()
    }
    fn sand_in(&mut self) -> R {
        for _ in 0..4 {
            if self.pan_holds("sand") + self.pan_holds("molten_glass") >= 20.0 {
                return Ok(());
            }
            self.fetch("sand_heap")?;
            self.feed(1.15, 0.1, 0.0)?;
            self.wait(0.5);
            self.note(format!("坩埚里有沙 {:.1} 公斤，锅外 {}", self.pan_holds("sand"), self.hearth()));
            self.pic();
        }
        Err("沙子倒不进坩埚".into())
    }
    /// 点着窑膛，等化开
    fn fire_up(&mut self) -> R {
        let (x, y) = mouth(3.0);
        self.walk(x, y, 0.4)?;
        let p = vec3(KILN.0 - 0.3, self.g.sim.ground(KILN.0, -KILN.1) + 0.1, -KILN.1);
        self.spray(2, p, 5.0);
        self.tool(0);
        let (x, y) = mouth(5.5);
        self.stand(x, y);
        for n in 0..240 {
            self.wait(0.5);
            if n % 20 == 0 {
                self.note(format!("坩埚 {:.0} 度，风 {:.1?}，{}", self.g.sim.parts[self.pan()].t, self.g.sim.field.wind.to_array(), self.hearth()));
                self.face(p);
                self.pic();
            }
            if self.g.story.done.iter().any(|d| d == "d1") {
                self.note(format!("化开了，坩埚 {:.0} 度，人伤 {:.2}", self.g.sim.parts[self.pan()].t, self.g.me.state.hurt));
                self.pic();
                return Ok(());
            }
        }
        let i = self.pan();
        self.pic();
        Err(format!("没化开：坩埚 {:.0} 度，沙 {:.1}，玻璃液 {:.1}", self.g.sim.parts[i].t, self.pan_holds("sand"), self.pan_holds("molten_glass")))
    }
    fn melt_with_coal(&mut self) -> R {
        self.sand_in()?;
        for (n, s) in [(0.0, 0.0), (0.0, 0.3), (0.0, -0.3), (0.45, 0.2), (0.45, -0.2)] {
            self.fetch("charcoal_pile")?;
            self.feed(0.15, n, s)?;
        }
        self.pic();
        self.fire_up()
    }
    fn melt_with_thermite(&mut self) -> R {
        self.sand_in()?;
        for (e, s) in [("rust_pile", 0.2), ("aluminum_pile", 0.15), ("rust_pile", -0.2), ("aluminum_pile", -0.15)] {
            self.fetch(e)?;
            self.feed(0.2, 0.2, s)?;
        }
        self.pic();
        self.fire_up()
    }
    /// 最大的一块玻璃，不在锅里的
    fn lens(&self) -> Option<usize> {
        let s = &self.g.sim;
        let glass = s.lib().find("glass");
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && Some(s.parts[*i].mat) == glass && s.parts[*i].mix.is_none() && s.pos(*i).with_y(0.0).distance(vec3(565.0, 0.0, -141.0)) < 40.0).max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass))
    }
    /// 九十度以下不怕水了，浇到不烫手
    fn rinse(&mut self) -> R {
        let p = self.g.sim.pos(self.lens().ok_or("没有玻璃")?);
        self.walk(p.x, -p.z, 2.0)?;
        for _ in 0..10 {
            let i = self.lens().ok_or("玻璃没了")?;
            if self.g.sim.parts[i].t < 55.0 {
                return Ok(());
            }
            let p = self.g.sim.pos(i);
            self.spray(3, p, 1.0);
        }
        Err("浇不凉".into())
    }
    /// 端到装箱处，轻轻放下
    fn ship(&mut self) -> R {
        let i = self.lens().ok_or("没有玻璃")?;
        self.note(format!("一整块 {:.1} 公斤，{:.0} 度", self.g.sim.parts[i].mass, self.g.sim.parts[i].t));
        self.grab(i)?;
        self.note(format!("端起来 {:?}", self.lens().map(|i| (self.g.sim.parts[i].mass, self.g.sim.pos(i)))));
        let glass = self.g.held_part();
        for (x, y) in [(560.0, 139.0), (556.0, 137.0), (553.5, 135.8)] {
            self.stand(x, y);
            self.note(format!("端着 {:?} {:?}", self.g.held_part() == glass, self.lens().map(|i| (self.g.sim.parts[i].mass, self.g.sim.pos(i)))));
        }
        self.note(format!("到了 {:?}", self.lens().map(|i| (self.g.sim.parts[i].mass, self.g.sim.pos(i)))));
        let p = self.ground(552.0, 135.0) - Vec3::Y * 0.6;
        self.drop_at(p);
        self.note(format!("放下以后 {:?}", self.lens().map(|i| (self.g.sim.parts[i].mass, self.g.sim.parts[i].t, self.g.sim.pos(i)))));
        self.pic();
        self.until("d2", 10.0)
    }
}
/// 到赤砂驿，山口已经通了，接下 q
fn at_kiln(name: &str, q: &str, go: impl Fn(&mut Bot) -> R) {
    let mut b = after_light(name, &["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5", "w3"]);
    b.put(558.0, 142.0);
    b.wait(0.5);
    let r = b.talk("shashen").and_then(|_| b.active("d1")).and_then(|_| go(&mut b));
    run(&mut b, name, r);
    assert!(b.g.story.done.iter().any(|d| d == q), "{q} 没完成");
    b.note(format!("用时 {:.0} 秒", b.g.story.played));
}
#[test]
fn d1_coal() {
    at_kiln("d1_coal", "d1", |b| b.melt_with_coal());
}
#[test]
fn d1_thermite() {
    at_kiln("d1_thermite", "d1", |b| b.melt_with_thermite());
}
/// 留在窑里，人走开去别处，回来倒出来
#[test]
fn d2_left_in_kiln() {
    at_kiln("d2_left", "d2", |b| {
        b.melt_with_coal()?;
        b.talk("shashen")?;
        b.wait(0.5);
        b.talk("shashen")?;
        b.active("d2")?;
        for k in 0..20 {
            if b.g.sim.parts[b.pan()].t < 90.0 {
                break;
            }
            b.wait(30.0);
            b.note(format!("{} 秒，坩埚 {:.0} 度，应力 {:.0}", (k + 1) * 30, b.g.sim.parts[b.pan()].t, b.g.sim.strained(b.pan())));
        }
        let i = b.named("crucible")[0];
        b.grab(i)?;
        b.walk(563.0, 141.0, 0.6)?;
        b.face(b.g.me.pos + vec3(-1.5, -0.9, 0.0));
        b.tick(&Input { rmb_down: true, ..Default::default() });
        for _ in 0..8 {
            b.wait(0.25);
            b.note(format!("最大 {:?}", b.lens().map(|i| (b.g.sim.parts[i].mass, b.g.sim.pos(i).y - b.ground(563.0, 141.0).y + 0.95, b.g.sim.strained(i)))));
        }
        b.pic();
        // 锅端到一边放下，别压着玻璃
        b.stand(564.0, 145.0);
        b.click();
        b.wait(0.5);
        b.rinse()?;
        b.ship()
    });
}
/// 趁热倒进沙坑，盖上沙
#[test]
fn d2_sand_pit() {
    at_kiln("d2_pit", "d2", |b| {
        // 先在窑前刨个浅坑
        let (x, y) = mouth(2.2);
        b.walk(x, y, 0.4)?;
        b.dig(566.4, 141.0, false);
        b.pic();
        b.melt_with_coal()?;
        b.talk("shashen")?;
        b.wait(0.5);
        b.talk("shashen")?;
        b.active("d2")?;
        let i = b.named("crucible")[0];
        b.walk(x, y, 0.4)?;
        b.grab(i)?;
        b.note(format!("端起坩埚 {:.0} 度，人伤 {:.2}", b.g.sim.parts[b.pan()].t, b.g.me.state.hurt));
        let hot = |b: &Bot, s: &str| b.note(format!("{s}：人伤 {:.2} 热 {:.0} 火 {} 锅 {:.0} 度", b.g.me.state.hurt, b.g.me.felt.heat, b.g.me.felt.flame, b.g.sim.parts[b.pan()].t));
        b.stand(x, y);
        b.face(b.ground(566.4, 141.0) - Vec3::Y * 0.5);
        b.wait(0.4);
        hot(b, "对准");
        b.tick(&Input { rmb_down: true, ..Default::default() });
        for _ in 0..4 {
            b.wait(0.25);
            hot(b, "倒");
        }
        b.pic();
        // 空锅端远一点再放下，马上把刨出来的沙土填回去，玻璃埋在里头
        b.stand(566.2, 144.6);
        b.click();
        b.stand(566.6, 143.6);
        hot(b, "填土");
        for _ in 0..5 {
            let l = b.g.sim.pos(b.lens().ok_or("没凝成玻璃")?);
            if b.g.sim.ground(l.x, l.z) > l.y + 0.2 {
                break;
            }
            b.dig(l.x, -l.z, true);
            b.note(format!("填到 {:.2}，玻璃在 {:.2}", b.g.sim.ground(l.x, l.z), l.y));
        }
        b.stand(564.0, 148.0);
        let l = b.lens().ok_or("没凝成玻璃")?;
        b.note(format!("倒出来凝成 {:.1} 公斤，{:.0} 度，在 {:?}，地面 {:.2}", b.g.sim.parts[l].mass, b.g.sim.parts[l].t, b.g.sim.pos(l), b.ground(566.4, 141.0).y - 0.95));
        b.pic();
        for k in 0..30 {
            let Some(l) = b.lens() else { return Err("玻璃没了".into()) };
            let p = &b.g.sim.parts[l];
            b.note(format!("{} 秒，{:.1} 公斤 {:.0} 度 应力 {:.0}", k * 30, p.mass, p.t, b.g.sim.strained(l)));
            let t = p.t;
            if t < 90.0 {
                break;
            }
            // 二百五十度以下敞着也不裂了，刨开凉得快
            let at = b.g.sim.pos(l);
            if t < 250.0 && b.g.sim.ground(at.x, at.z) > at.y {
                b.stand(at.x - 0.4, -at.z + 2.4);
                b.dig(at.x, -at.z, false);
                b.pic();
                b.stand(564.0, 148.0);
            }
            b.wait(30.0);
        }
        b.rinse()?;
        b.ship()
    });
}
/// 前几章在同一局里接着打：上一章留下的东西、时辰和风，都不该让下一章走不通
#[test]
fn chapters_in_a_row() {
    let mut t = by_prompts("row", &FIRST, 900, || Bot::new("row"));
    // 后面五章也不停手，一直到大灯点亮
    let rest: [(&[&str], usize); 5] = [(&["o1", "o2", "w1", "b1", "b2"], 900), (&["w4", "m1", "w5"], 900), (&["w3", "d1", "d2"], 1200), (&["w6", "f1", "f2"], 900), (&["a1", "a2", "a3"], 700)];
    for (chapter, steps) in rest {
        for (k, q) in chapter.iter().enumerate() {
            t.leg(q, |b| {
                if k == 0 {
                    b.wait(if *q == "o1" { 45.0 } else { 16.0 });
                    b.tick(&Input { take: *q == "o1", ..Default::default() });
                    b.steps = 0;
                }
                b.led_on(q, steps)
            });
        }
        let b = &t.b;
        b.note(format!("{:.0} 秒，人伤 {:.2}，做完的 {:?}", b.g.story.played, b.g.me.state.hurt, b.g.story.done));
    }
    t.leg("end", |b| {
        b.wait(16.0);
        Ok(())
    });
}

// ───────── 第五章：雾沼 ─────────
/// 瘴气洼中间
const POOL: (f32, f32) = (-536.0, 182.0);
impl Bot {
    fn fumes(&self) -> f32 {
        self.g.sim.fumes(vec3(POOL.0, 0.0, -POOL.1), 4.0)
    }
    /// 等气散干净，任务算成
    fn cleared(&mut self) -> R {
        for k in 0..12 {
            self.wait(10.0);
            self.note(format!("{} 秒，多浓 {:.2}，风 {:.1?}", k * 10 + 10, self.fumes(), self.g.sim.field.wind.to_array()));
            if self.g.story.done.iter().any(|d| d == "f2") {
                return Ok(());
            }
        }
        Err("气没散".into())
    }
}
impl Bot {
    /// 熬油锅里盛东西的那一件
    fn kettle(&self) -> usize {
        *self.named("kettle").iter().find(|i| self.g.sim.parts[**i].mix.is_some()).expect("熬油锅没了")
    }
    fn boil(&self) -> String {
        let (s, i) = (&self.g.sim, self.kettle());
        let all: String = s.parts[i].mix.as_ref().unwrap().items.iter().map(|q| format!("{} {:.1}，", s.lib().get(q.0).title, q.1)).collect();
        format!("锅 {:.0} 度{}：{all}人伤 {:.2}", s.parts[i].t, if s.parts[i].burning { " 着了" } else { "" }, self.g.me.state.hurt)
    }
    /// 把手里的东西倒进熬油锅
    fn tip(&mut self) -> R {
        let p = self.g.sim.pos(self.kettle());
        self.go(p, 2.2)?;
        let d = (self.g.me.pos - p).with_y(0.0).normalize_or(Vec3::Z) * 1.5;
        self.stand(p.x + d.x, -(p.z + d.z));
        let held = self.g.held_part();
        self.face(p + Vec3::Y * 0.8);
        self.drop_at(p + Vec3::Y * 0.8);
        self.wait(0.5);
        if let Some(i) = held.filter(|i| self.g.sim.parts[*i].alive) {
            self.note(format!("没倒进去：人在 {:.1?}，它在 {:.2?}", (self.g.me.pos - p).to_array(), (self.g.sim.pos(i) - p).to_array()));
            self.pic();
        }
        Ok(())
    }
    /// 离熬油锅最近的一堆，抱过来倒进去
    fn load(&mut self, ent: &str) -> R {
        let me = self.g.me.pos;
        let i = self.named(ent).into_iter().min_by(|a, b| self.g.sim.pos(*a).distance(me).total_cmp(&self.g.sim.pos(*b).distance(me)));
        self.grab(i.ok_or(format!("没有 {ent}"))?)?;
        self.tip()
    }
    /// 两大捆芦苇，三十多公斤水
    fn reeds_and_water(&mut self) -> R {
        // 掉在锅外头的捡起来再倒
        for _ in 0..5 {
            if self.reeds_in() < 45.0 {
                self.load("reed_sheaf")?;
            }
        }
        let p = self.g.sim.pos(self.kettle());
        self.go(p, 2.4)?;
        for _ in 0..30 {
            if self.water_in() >= 40.0 {
                break;
            }
            self.spray(3, p, 1.0);
        }
        self.tool(0);
        self.note(self.boil());
        self.pic();
        Ok(())
    }
    fn water_in(&self) -> f32 {
        self.has_in("water")
    }
    fn reeds_in(&self) -> f32 {
        self.has_in("cut_reed")
    }
    fn has_in(&self, mat: &str) -> f32 {
        let s = &self.g.sim;
        let w = s.lib().find(mat);
        s.parts[self.kettle()].mix.as_ref().unwrap().items.iter().filter(|q| Some(q.0) == w).map(|q| q.1).sum()
    }
    fn oiled(&mut self) -> R {
        for _ in 0..12 {
            self.wait(10.0);
            self.note(self.boil());
            if self.g.story.done.iter().any(|d| d == "f1") {
                self.pic();
                return Ok(());
            }
        }
        Err("油没熬出来".into())
    }
}
/// 在雾沼，沼心岛走通了、透镜也装了箱，接下 f1
fn at_kettle(name: &str, go: impl Fn(&mut Bot) -> R) {
    let mut b = after_light(name, &["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5", "w3", "d1", "d2", "w6"]);
    b.put(-506.0, 200.0);
    b.wait(0.5);
    let r = b.talk("wupo").and_then(|_| b.active("f1")).and_then(|_| go(&mut b));
    run(&mut b, name, r);
    b.note(format!("用时 {:.0} 秒，人伤 {:.2}", b.g.story.played, b.g.me.state.hurt));
    assert!(b.g.story.played < 600.0);
}
/// 生石灰遇水发热，不见一点火，在瘴气里熬
#[test]
fn f1_lime() {
    at_kettle("f1_lime", |b| {
        b.reeds_and_water()?;
        b.load("lime_heap")?;
        b.oiled()?;
        assert!(!b.g.sim.happened.contains("burn_marsh_gas"), "把瘴气点着了");
        Ok(())
    });
}
/// 把空锅端到没有瘴气的地方，底下烧一堆木炭
#[test]
fn f1_carried_away() {
    at_kettle("f1_away", |b| {
        let i = b.kettle();
        b.go(b.g.sim.pos(i), 2.4)?;
        b.grab(i)?;
        b.note(format!("空锅 {:.0} 公斤", b.g.sim.body_mass(i)));
        b.go(b.ground(-514.0, 186.0), 0.8)?;
        b.drop_at(b.ground(-514.0, 188.0));
        b.wait(1.0);
        b.pic();
        b.reeds_and_water()?;
        let p = b.g.sim.pos(b.kettle());
        let floor = vec3(p.x, b.g.sim.ground(p.x, p.z), p.z);
        let near = |b: &Bot, to: Vec3| b.named("charcoal_pile").into_iter().min_by(|a, c| b.g.sim.pos(*a).distance(to).total_cmp(&b.g.sim.pos(*c).distance(to))).ok_or("没有木炭");
        let i = near(b, b.g.me.pos)?;
        b.grab(i)?;
        // 从旁边走过去，塞到锅底下
        b.go(floor + vec3(3.0, 0.0, 0.5), 0.5)?;
        b.stand(p.x + 1.7, -p.z);
        b.drop_at(floor + Vec3::X * 0.5 + Vec3::Y * 0.1);
        b.pic();
        b.stand(p.x + 2.4, -p.z);
        let i = near(b, floor)?;
        b.spray(2, b.g.sim.pos(i), 5.0);
        b.tool(0);
        let c = &b.g.sim.parts[i];
        b.note(format!("炭 {:.2?} {:.1} 公斤 {:.0} 度 着 {}，风 {:.1}", (b.g.sim.pos(i) - floor).to_array(), c.mass, c.t, c.burning, b.g.sim.field.wind.length()));
        b.stand(p.x + 5.0, -p.z);
        b.oiled()
    });
}
/// 站在洼地里点火会炸，人被烧伤掀开，锅还在
#[test]
fn f1_fire_goes_off() {
    at_kettle("f1_boom", |b| {
        b.go(b.ground(-534.8, 181.0), 0.6)?;
        // 伤多重看气积了多少，等得越久越重。从 40 秒起每隔 3 秒点一次，共十六次：
        // 43 到 52 秒这一段是 0.43 到 0.67，之后多在 0.75 以上，最后三次炸昏。取这一段的中间
        b.wait(49.0);
        let p = b.g.sim.pos(b.kettle());
        b.note(format!("锅边多浓 {:.2}", b.g.sim.fumes(p, 1.5)));
        for _ in 0..8 {
            b.spray(2, p, 0.25);
        }
        b.note(format!("人伤 {:.2}，锅还在 {}", b.g.me.state.hurt, b.named("kettle").len()));
        assert!(b.g.sim.happened.contains("burn_marsh_gas") && b.g.sim.parts[b.kettle()].alive);
        assert!((0.1..0.7).contains(&b.g.me.state.hurt), "伤 {}", b.g.me.state.hurt);
        Ok(())
    });
}
/// 在雾沼，灯油已经熬好，接下 f2，等气积满
fn at_pool(name: &str, go: impl Fn(&mut Bot) -> R) {
    let mut b = after_light(name, &["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5", "w3", "d1", "d2", "w6", "f1"]);
    b.put(-506.0, 200.0);
    b.wait(0.5);
    let r = b.talk("wupo").and_then(|_| b.active("f2")).and_then(|_| {
        b.wait(60.0);
        b.note(format!("原来多浓 {:.2}", b.fumes()));
        assert!(b.fumes() > 0.3 && b.g.story.active.contains_key("f2"), "气本来就积不起来");
        go(&mut b)
    });
    run(&mut b, name, r);
    b.note(format!("用时 {:.0} 秒，人伤 {:.2}", b.g.story.played, b.g.me.state.hurt));
}
/// 把挡风的土坎刨平
#[test]
fn f2_level_the_bank() {
    at_pool("f2_bank", |b| {
        let mut n = 0;
        for a in (55..=265).step_by(15) {
            let (s, c) = (a as f32).to_radians().sin_cos();
            let (x, y) = (POOL.0 + 5.0 * c, POOL.1 + 5.0 * s);
            // 站在土坎外面，不进洼地
            b.go(vec3(POOL.0 + 7.6 * c, 0.0, -(POOL.1 + 7.6 * s)), 0.5)?;
            for _ in 0..4 {
                if b.g.sim.ground(x, -y) < 3.2 {
                    break;
                }
                b.dig(x, y, false);
                n += 1;
            }
        }
        b.pic();
        b.note(format!("刨了 {n} 下"));
        b.stand(-524.0, 176.0);
        b.cleared()
    });
}
/// 用土把冒气的泥盖住
#[test]
fn f2_bury_the_mud() {
    at_pool("f2_bury", |b| {
        b.walk(-528.0, 178.0, 0.6)?;
        for (x, y) in [(-526.0, 178.5), (-526.5, 176.4), (-528.0, 175.8), (-529.5, 176.0), (-527.0, 180.2)] {
            b.dig(x, y, false);
        }
        b.note(format!("背着 {:.1} 方土", b.g.me.soil));
        b.walk(-532.6, 179.6, 0.5)?;
        for (x, y) in [(-535.1, 181.1), (-536.0, 182.0), (-535.1, 182.9), (-536.9, 181.1), (-536.9, 182.9)] {
            b.stand(-534.0 + (x + 536.0) * 0.8, 180.2 + (y - 182.0) * 0.8);
            b.dig(x, y, true);
        }
        b.pic();
        b.note(format!("还背着 {:.1} 方土，人伤 {:.2}", b.g.me.soil, b.g.me.state.hurt));
        b.stand(-524.0, 176.0);
        b.cleared()
    });
}
/// 一把火点了，只清静一会儿，不算解决
#[test]
fn f2_a_match_is_not_enough() {
    at_pool("f2_match", |b| {
        b.put(-522.0, 172.0);
        let p = vec3(POOL.0 + 1.0, b.g.sim.ground(POOL.0, -POOL.1) + 0.3, -POOL.1);
        for _ in 0..30 {
            b.g.sim.tool_fire(p, 1.0 / 60.0);
            b.wait(0.02);
        }
        b.wait(3.0);
        let low = b.fumes();
        b.wait(75.0);
        b.note(format!("点着以后 {low:.2}，过一分多钟 {:.2}", b.fumes()));
        assert!(low < 0.2 && b.fumes() > 0.25, "{low} {}", b.fumes());
        assert!(b.g.story.active.contains_key("f2"), "一把火就算完成了");
        Ok(())
    });
}

// ───────── 第六章：烬山 ─────────
/// 石台中间
const LAMP: (f32, f32) = (490.0, -456.0);
/// 从卸货处往石台走的方向（东、北），和它右手边的方向
const WAY: (f32, f32) = (-0.685, 0.728);
impl Bot {
    /// 离石台中心 d 米、往右偏 side 米的地方（内容坐标）
    fn along(&self, d: f32, side: f32) -> (f32, f32) {
        (LAMP.0 - WAY.0 * d + WAY.1 * side, LAMP.1 - WAY.1 * d - WAY.0 * side)
    }
    /// 站在岸边往前喷，走一步喷一段，一直到石台上。wide 是左右各喷多宽
    fn pave(&mut self, tool: usize, wide: &[f32], secs: f32) -> R {
        // 站在化剩的一块壳上，就从脚下接着喷
        if self.dist(LAMP.0, LAMP.1) > 14.2 {
            let (x, y) = self.along(13.8, 0.0);
            self.go(self.ground(x, y), 0.5)?;
        }
        for d in [12.4, 11.2, 10.0] {
            for w in wide {
                let (x, y) = self.along(d, *w);
                let p = self.ground(x, y).with_y(self.g.sim.field.level(x, -y).map_or(8.7, |l| l.0));
                self.spray(tool, p, secs);
            }
            let (x, y) = self.along(d + 0.6, 0.0);
            self.stand(x, y);
        }
        // 水凝出来的壳窄一些，挨着石台的那一截再浇一遍
        if tool == 3 {
            let (x, y) = self.along(9.2, 0.0);
            let p = self.ground(x, y);
            self.spray(tool, p, secs);
        }
        self.tool(0);
        self.note(format!("铺到石台，人伤 {:.2}", self.g.me.state.hurt));
        self.pic();
        Ok(())
    }
    /// 从石台往外喷，回卸货处去
    fn pave_back(&mut self) -> R {
        for d in [10.4, 11.6, 12.8] {
            let (x, y) = self.along(d - 1.4, 0.0);
            if d < 11.0 {
                self.go(self.ground(x, y), 0.5)?;
            } else {
                self.stand(x, y);
            }
            let (x, y) = self.along(d, 0.0);
            let p = self.ground(x, y).with_y(self.g.sim.field.level(x, -y).map_or(8.7, |l| l.0));
            self.spray(4, p, 5.0);
        }
        self.tool(0);
        self.note(format!("铺回岸上，人伤 {:.2}", self.g.me.state.hurt));
        self.pic();
        let (x, y) = self.along(17.0, 0.0);
        self.stand(x, y);
        Ok(())
    }
    fn laid_out(&self) -> String {
        ["lamp_frame", "axle", "lamp_lens", "oil_keg"].iter().map(|n| {
            let v = self.named(n);
            let kg: f32 = v.iter().map(|i| self.g.sim.parts[*i].mass).sum();
            let at = v.first().map(|i| self.g.sim.pos(*i));
            format!("{n} {} 件 {kg:.0} 公斤 {:.1?}；", v.len(), at.map(|p| [p.x, p.y, -p.z]))
        }).collect()
    }
}
impl Bot {
    /// 船长已经靠岸，人在码头
    fn at_dock(&mut self) {
        self.put(-24.0, -25.0);
        self.wait(0.5);
        let k = self.g.people.npcs.iter().position(|n| n.name == "captain").unwrap();
        let at = self.g.people.spot("berth").unwrap().at;
        let p = self.ground(at.x + 1.2, -at.y - 0.6);
        self.g.people.place_npc(&mut self.g.sim, k, p);
        let n = &mut self.g.people.npcs[k];
        (n.work, n.eve, n.home) = ("berth".into(), "berth".into(), "berth".into());
    }
}
/// 四样搬齐时黑壳刚好化了，人留在石台上：照着提示也回得去
#[test]
fn a2_melted_behind() {
    at_ash("a2_melted", &["a1"], |b| {
        b.g.story.finish(&mut b.g.sim, &mut b.g.people, "a2");
        b.put(490.0, -451.0);
        b.wait(6.0);
        assert!(b.g.guide().contains("回去的路化开了"), "{}", b.g.guide());
        b.led("a3", 400)?;
        assert!(b.g.me.state.hurt < 0.3, "回来的路上烫伤了 {:.2}", b.g.me.state.hurt);
        Ok(())
    });
}
impl Bot {
    /// 把 a2 的一样东西挪到石台边上放好
    fn set_down(&mut self, name: &str, x: f32, y: f32) {
        let v = self.named(name);
        let c = v.iter().map(|i| self.g.sim.pos(*i)).sum::<Vec3>() / v.len() as f32;
        let to = self.ground(x, y) - Vec3::Y * 0.6;
        let mut seen = vec![];
        for i in v {
            let h = self.g.sim.parts[i].body;
            if !seen.contains(&h) {
                seen.push(h);
                let b = &mut self.g.sim.phys.bodies[h];
                let p = b.translation() + (to - c).with_y(to.y - c.y);
                b.set_translation(p, true);
            }
        }
    }
}
/// 伤重了，提示指的地方真能把伤养好
#[test]
fn a1_badly_hurt() {
    at_ash("a1_hurt", &[], |b| {
        b.g.me.state.hurt = 0.8;
        b.led("a1", 60)
    });
}
/// 灯轴把石台上的油桶撞漏了，桶板还在：船长会再卸一桶，提示也改口叫人去搬，不会一直说推灯轴
#[test]
fn a2_leaky_keg() {
    at_ash("a2_leaky", &["a1"], |b| {
        b.wait(1.0);
        b.set_down("lamp_frame", 487.6, -458.2);
        b.set_down("oil_keg", 492.4, -453.8);
        for i in b.named("oil_keg") {
            b.g.sim.parts[i].mix = None;
        }
        b.led("a2", 400)
    });
}
/// 灯轴滚到路旁的熔岩当中，停在一块壳上：提示叫人铺壳过去，不叫人往熔岩里走
#[test]
fn a2_stranded_axle() {
    at_ash("a2_stranded", &["a1"], |b| {
        b.wait(1.0);
        b.set_down("lamp_frame", 487.6, -458.2);
        b.set_down("oil_keg", 492.4, -453.8);
        // 离正路远一点，找熔岩最宽的一段，放在当中
        let f = &b.g.sim.field;
        let lava = |x: f32, y: f32| f.cell(x, -y).is_some_and(|c| f.molten(c));
        let wide = |a: f32| {
            let v: Vec<f32> = (40..180).map(|k| k as f32 * 0.1).filter(|r| lava(LAMP.0 + a.cos() * r, LAMP.1 + a.sin() * r)).collect();
            (v.len(), v.get(v.len() / 2).copied().unwrap_or(0.0))
        };
        let way = WAY.1.atan2(WAY.0) + std::f32::consts::PI;
        let a = (10..54).map(|k| way + k as f32 * 0.1).max_by_key(|a| wide(*a).0).unwrap();
        let (n, r) = wide(a);
        let (x, y) = (LAMP.0 + a.cos() * r, LAMP.1 + a.sin() * r);
        let p = vec3(x, f.level(x, -y).unwrap().0, -y);
        b.note(format!("放在 {x:.1} {y:.1}，离中心 {r:.1}，那里熔岩宽 {:.1} 米", n as f32 * 0.1));
        for _ in 0..240 {
            b.g.sim.tool_cold(p, 1.0 / 60.0);
            b.wait(0.02);
        }
        let i = b.axle().ok_or("没有灯轴")?;
        let h = b.g.sim.parts[i].body;
        b.g.sim.phys.bodies[h].set_translation(p + Vec3::Y * 0.5, true);
        let mut told = false;
        for _ in 0..400 {
            if b.g.story.done.iter().any(|d| d == "a2") {
                break;
            }
            told |= b.g.guide().contains("对准圆点那里的熔岩");
            let _ = b.led("a2", 1);
        }
        assert!(told, "没有说怎么把灯轴接回来");
        assert!(b.g.me.state.hurt < 0.5, "烫伤了 {:.2}", b.g.me.state.hurt);
        b.until("a2", 1.0)
    });
}
/// 前五章做完，去找船长，坐船到烬山
fn at_ash(name: &str, done: &[&str], go: impl Fn(&mut Bot) -> R) {
    let mut v = vec!["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5", "w3", "d1", "d2", "w6", "f1", "f2"];
    v.extend(done);
    let mut b = after_light(name, &v);
    if done.is_empty() {
        b.at_dock();
    } else {
        b.put(508.0, -476.0);
    }
    b.wait(1.0);
    let r = b.talk("captain").and_then(|_| {
        b.wait(1.0);
        b.note(format!("到了 {:.0}，进行中 {:?}", b.g.me.pos, b.g.story.active.keys()));
        go(&mut b)
    });
    run(&mut b, name, r);
    b.note(format!("用时 {:.0} 秒，人伤 {:.2}", b.g.story.played, b.g.me.state.hurt));
}
#[test]
fn a1_cold() {
    at_ash("a1_cold", &[], |b| b.pave(4, &[0.0], 5.0).and_then(|_| b.until("a1", 10.0)));
}
#[test]
fn a1_water() {
    at_ash("a1_water", &[], |b| b.pave(3, &[0.0], 6.5).and_then(|_| b.until("a1", 10.0)));
}
/// 刨土一路填过去
#[test]
fn a1_earth() {
    at_ash("a1_earth", &[], |b| {
        for n in 0..14 {
            let (x, y) = b.along(17.0 + (n % 3) as f32 * 1.6, -5.0 + (n / 3) as f32 * 2.0);
            b.go(b.ground(x, y), 0.8)?;
            let (x, y) = b.along(18.2 + (n % 3) as f32 * 1.6, -5.0 + (n / 3) as f32 * 2.0);
            b.dig(x, y, false);
        }
        b.note(format!("背着 {:.1} 方", b.g.me.soil));
        for (d, n) in [(11.2, 1), (10.0, 2), (8.8, 2), (7.6, 2), (6.4, 1)] {
            let (x, y) = b.along(d + 2.0, 0.0);
            b.stand(x, y);
            let (x, y) = b.along(d, 0.0);
            for _ in 0..n {
                b.dig(x, y, true);
            }
            b.note(format!("{d} 米处地面 {:.2}，还背着 {:.1} 方，人伤 {:.2}", b.g.sim.field.ground(x, -y), b.g.me.soil, b.g.me.state.hurt));
        }
        b.pic();
        b.stand(LAMP.0, LAMP.1);
        b.until("a1", 10.0)
    });
}
/// 四样东西一样一样搬上去
#[test]
fn a2_haul() {
    at_ash("a2_haul", &["a1"], |b| {
        b.wait(1.0);
        b.note(b.laid_out());
        b.pave(4, &[-0.8, 0.8], 5.0)?;
        for (n, name) in ["lamp_frame", "lamp_lens", "oil_keg"].into_iter().enumerate() {
            let (x, y) = b.along(17.0, 0.0);
            b.go(b.ground(x, y), 1.0)?;
            let i = b.named(name)[0];
            b.go(b.g.sim.pos(i), 2.0)?;
            b.grab(i)?;
            let (x, y) = b.along(15.0, 0.0);
            b.go(b.ground(x, y), 0.6)?;
            let (x, y) = b.along(3.4, 0.0);
            b.stand(x, y);
            let (x, y) = b.along(1.0, n as f32 * 1.6 - 1.6);
            b.drop_at(b.ground(x, y) - Vec3::Y * 0.6);
            b.wait(0.5);
            b.note(format!("{name} 搬到了，人伤 {:.2}，{}", b.g.me.state.hurt, b.laid_out()));
        }
        b.pic();
        let i = b.axle().ok_or("没有灯轴")?;
        for _ in 0..12 {
            b.roll(i, LAMP.0, LAMP.1, 5.0);
            let (p, me) = (b.g.sim.pos(i), b.g.me.pos);
            let c = b.g.sim.field.cell(me.x, me.z).unwrap();
            b.note(format!("轴离中心 {:.1}，轴 {:.1?} 人 {:.1?}，人伤 {:.2}，脚下壳 {:.2}", b.dist(p.x, -p.z).min(p.with_y(0.0).distance(vec3(LAMP.0, 0.0, -LAMP.1))), p.to_array(), me.to_array(), b.g.me.state.hurt, b.g.sim.field.crust(c)));
            if b.g.fainted() || p.with_y(0.0).distance(vec3(LAMP.0, 0.0, -LAMP.1)) < 2.5 {
                break;
            }
        }
        b.pic();
        // 半路停在薄壳上会陷住，硬推没用：照提示走开，等船长再卸一根
        if b.until("a2", 10.0).is_err() {
            b.led("a2", 90)?;
        }
        b.wait(2.0);
        b.pic();
        Ok(())
    });
}
/// 不用法杖：拿根木棍在熔岩里引着，伸进油盆
#[test]
fn a3_stick() {
    at_ash("a3_stick", &["a1", "a2"], |b| {
        b.g.sim.spawn_asset("lamp_bowl", b.ground(LAMP.0, LAMP.1) - Vec3::Y * 0.95, 0.0).unwrap();
        b.pave(4, &[0.0], 5.0)?;
        let (x, y) = b.along(15.0, 0.0);
        b.go(b.ground(x, y), 0.6)?;
        let i = b.named("stick")[0];
        b.grab(i)?;
        let (x, y) = b.along(14.0, 3.0);
        b.go(b.ground(x, y), 0.4)?;
        let (x, y) = b.along(12.9, 3.0);
        b.stand(x, y);
        let (x, y) = b.along(11.4, 3.0);
        for _ in 0..20 {
            b.face(b.ground(x, y) - Vec3::Y * 0.9);
            b.note(format!("人 {:.1?} 对着 {:?} 握着 {}", b.g.me.pos.to_array(), b.g.target(), b.g.wielding()));
            b.click();
            b.wait(1.0);
            if b.g.sim.parts[i].burning {
                break;
            }
        }
        b.note(format!("木棍 {:.0} 度，着了 {}，在 {:.1?}，人伤 {:.2}", b.g.sim.parts[i].t, b.g.sim.parts[i].burning, b.g.sim.pos(i).to_array(), b.g.me.state.hurt));
        b.pic();
        let (x, y) = b.along(15.0, 0.0);
        b.go(b.ground(x, y), 0.4)?;
        let (x, y) = b.along(1.9, 0.0);
        b.stand(x, y);
        for _ in 0..20 {
            b.face(b.ground(LAMP.0, LAMP.1) + Vec3::Y * 0.1);
            b.click();
            b.wait(1.0);
            if b.g.story.done.iter().any(|d| d == "a3") {
                break;
            }
        }
        b.note(format!("木棍 {:.0} 度，着了 {}，在 {:.1?}", b.g.sim.parts[i].t, b.g.sim.parts[i].burning, b.g.sim.pos(i).to_array()));
        b.pic();
        b.until("a3", 10.0)
    });
}
#[test]
fn a3_wand() {
    at_ash("a3_wand", &["a1", "a2"], |b| {
        b.g.sim.spawn_asset("lamp_bowl", b.ground(LAMP.0, LAMP.1) - Vec3::Y * 0.95, 0.0).unwrap();
        b.pave(4, &[0.0], 5.0)?;
        let (x, y) = b.along(3.2, 0.0);
        b.stand(x, y);
        b.spray(2, b.ground(LAMP.0, LAMP.1), 4.0);
        b.pic();
        b.until("a3", 10.0)?;
        b.pic();
        b.wait(14.0);
        b.pic();
        Ok(())
    });
}
/// 任务还没接，盆里的油就烧光了：照提示走开，等船长换一盆
#[test]
fn a3_dry() {
    at_ash("a3_dry", &["a1", "a2"], |b| {
        b.g.sim.spawn_asset("lamp_bowl", b.ground(LAMP.0, LAMP.1) - Vec3::Y * 0.95, 0.0).unwrap();
        for p in b.g.sim.parts.iter_mut().filter(|p| p.alive) {
            if let Some(x) = p.mix.as_mut().filter(|x| x.mass() > 15.0) {
                x.items.clear();
            }
        }
        b.led("a3", 120)
    });
}
/// 第六章只看提示：雾沼的事做完，回灰湾找船长，过熔岩，搬四样东西，点亮大灯
#[test]
fn chapter_six_by_prompts() {
    let t = by_prompts("six", &["a1", "a2", "a3"], 500, || {
        let mut b = after_light("six", &["o1", "o2", "w1", "b1", "b2", "w4", "m1", "w5", "w3", "d1", "d2", "w6", "f1", "f2"]);
        b.at_dock();
        b.put(-506.0, 200.0);
        b
    });
    t.b.note(format!("第六章用时 {:.0} 秒", t.b.g.story.played));
}
/// 搬到一半：透镜和灯架掉进熔岩，人昏倒在灰湾醒来，存了档再读，照着提示仍然点得亮大灯
#[test]
fn a2_mishaps() {
    at_ash("a2_mishap", &["a1"], |b| {
        b.wait(1.0);
        for n in ["lamp_lens", "lamp_frame", "axle"] {
            let (x, y) = b.along(9.4, 6.0);
            let p = b.ground(x, y) + Vec3::Y * 0.2;
            let i = b.named(n)[0];
            let h = b.g.sim.parts[i].body;
            b.g.sim.phys.bodies[h].set_translation(p, true);
        }
        b.wait(6.0);
        b.note(b.laid_out());
        b.g.me.state.hurt = 1.0;
        b.wait(6.0);
        b.note(format!("醒在 {:.0}", b.g.me.pos));
        b.g.save_now();
        b.g.to_title_unsaved();
        b.g.resume();
        b.wait(1.0);
        b.led("a3", 500)
    });
}
/// 0.14 在烬山存的档：后来石台大了一圈、熔岩窄了。站在壳上、石台边、东西搬到一半，读进来都不陷、不烧，接着做得完
fn old_ash(n: &str, q: &str) {
    let mut b = Bot::new(&format!("ash14_{n}"));
    std::fs::copy(format!("tests/data/ash14_{n}.sav"), &b.g.save_path).unwrap();
    b.g.resume();
    let (was, hurt) = (b.g.me.pos, b.g.me.state.hurt);
    for _ in 0..12 {
        b.wait(0.25);
        let p = b.g.me.pos;
        let f = &b.g.sim.field;
        let sunk = f.ground(p.x, p.z) - (p.y - 0.87);
        assert!(sunk < 0.15, "{n} 陷进地里 {sunk:.2} 米，在 {p:.1}");
    }
    b.note(format!("{n}：原来在 {was:.2}，现在 {:.2}，伤 {hurt:.2} 到 {:.2}，进行中 {:?}，{}", b.g.me.pos, b.g.me.state.hurt, b.g.story.active.keys(), b.laid_out()));
    b.pic();
    assert!(b.g.me.pos.distance(was) < 2.0 && b.g.me.state.hurt < hurt + 0.1, "{n} 一读进来就出事：{:.2}，伤 {:.2}", b.g.me.pos, b.g.me.state.hurt);
    let r = b.led(q, 700);
    run(&mut b, &format!("ash14_{n}"), r);
}
#[test]
fn old_ash_crust() {
    old_ash("crust", "a1");
}
#[test]
fn old_ash_rim() {
    old_ash("rim", "a1");
}
#[test]
fn old_ash_haul() {
    old_ash("haul", "a2");
}
#[test]
fn old_ash_bowl() {
    old_ash("bowl", "a3");
}
/// 第一章快完时昏倒，在南岸营地醒来，冰桥早化了：照提示走得回去
#[test]
fn back_over_the_gap() {
    for q in ["q3", "q5", "q6"] {
        let mut b = Bot::at(&format!("gap_{q}"), q);
        b.put(-1.0, -65.5);
        // 路断没断要查几秒才知道，真人醒来看一眼四周也要这么久
        b.wait(8.0);
        let r = b.led(q, 400);
        run(&mut b, q, r);
    }
}
