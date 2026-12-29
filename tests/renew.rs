//! 内容热更新：玩到一半改了 content 里的文件，世界原地更新。
use engine::base::math::*;
use lulu::game::{Game, Goal, Input, Mode};
use std::path::PathBuf;
use std::time::Instant;

/// 一局正在玩的游戏，和它盯着的内容文件夹
struct Desk {
    g: Game,
    dir: PathBuf,
}
impl Desk {
    fn new(name: &str, lab: bool) -> Desk {
        let dir = std::env::temp_dir().join(format!("lulu-renew-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (f, s) in lulu::content::builtin() {
            std::fs::write(dir.join(f), s).unwrap();
        }
        let mut g = if lab { Game::lab(false) } else { Game::new(false) };
        g.save_path = dir.join("a.sav").to_string_lossy().into();
        if !lab {
            g.start_new();
        }
        g.watch(&dir);
        let mut d = Desk { g, dir };
        d.play(1.0);
        d
    }
    fn play(&mut self, s: f32) {
        for _ in 0..(s * 60.0) as usize {
            self.g.update(&Input::default(), 1.0 / 60.0);
        }
    }
    fn put(&mut self, x: f32, y: f32) {
        let at = |g: &Game| vec3(x, g.sim.ground(x, -y) + 0.95, -y);
        self.g.me.pos = at(&self.g);
        self.g.sim.arrive(self.g.me.pos);
        self.g.me.pos = at(&self.g);
        self.g.me.vel = Vec3::ZERO;
    }
    fn edit(&self, file: &str, from: &str, to: &str) {
        let p = self.dir.join(file);
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.contains(from), "{file} 里没有 {from}");
        std::fs::write(p, s.replacen(from, to, 1)).unwrap();
    }
    /// 等新内容换上，或者报错。时间停着，前后能逐项比较；返回换的那一帧用了多少毫秒
    fn wait(&mut self) -> f32 {
        self.until(|g, was| !std::sync::Arc::ptr_eq(&g.sim.pg, was))
    }
    fn wait_wrong(&mut self) -> String {
        self.until(|g, _| !g.errors().is_empty());
        self.g.errors()[0].clone()
    }
    fn until(&mut self, ok: impl Fn(&Game, &std::sync::Arc<engine::content::lang::Program>) -> bool) -> f32 {
        let (t, was) = (Instant::now(), self.g.sim.pg.clone());
        loop {
            let f = Instant::now();
            self.g.update(&Input::default(), 0.0);
            if ok(&self.g, &was) {
                println!("等了 {:.2} 秒，换的那一帧 {:.1} 毫秒", t.elapsed().as_secs_f32(), f.elapsed().as_secs_f32() * 1000.0);
                return f.elapsed().as_secs_f32() * 1000.0;
            }
            assert!(t.elapsed().as_secs_f32() < 10.0, "一直没有更新");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    /// 离 (x, y) 不到 r 米的这种东西，各在哪
    fn find(&self, name: &str, x: f32, y: f32, r: f32) -> Vec<Vec3> {
        let s = &self.g.sim;
        let near = (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == name);
        let mut seen = std::collections::BTreeMap::new();
        for i in near.filter(|i| vec2(s.pos(*i).x, -s.pos(*i).z).distance(vec2(x, y)) < r) {
            seen.entry(s.parts[i].ent).or_insert(s.pos(i));
        }
        seen.into_values().collect()
    }
    fn part(&self, name: &str, x: f32, y: f32) -> usize {
        let s = &self.g.sim;
        let at = |i: &usize| vec2(s.pos(*i).x, -s.pos(*i).z).distance(vec2(x, y));
        (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.ents[s.parts[*i].ent].name == name).min_by(|a, b| at(a).total_cmp(&at(b))).unwrap()
    }
    /// 世界里每件东西此刻的样子
    fn all(&self) -> Vec<String> {
        let s = &self.g.sim;
        (0..s.parts.len()).filter(|i| s.parts[*i].alive).map(|i| format!("{} {:?} {:?} {} {} {}", i, s.pose(i), s.parts[i].mat, s.parts[i].mass, s.parts[i].t, s.parts[i].char)).collect()
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 挪一件：没动过的换到新地方，别的一样不变，人、任务和工具都在
#[test]
fn moved_placement() {
    let mut d = Desk::new("move", false);
    d.put(6.0, -12.0);
    d.g.story.tools[3] = true;
    d.g.story.active.insert("roof".into(), 5.0);
    d.play(1.0);
    let (me, n) = (d.g.me.pos, d.all());
    let folk: Vec<_> = d.g.people.npcs.iter().map(|n| (n.name.clone(), n.pos)).collect();
    d.edit("island.lulu", "at([8, -13], rot = 20) crate();", "at([5, -10], rot = 20) crate();");
    d.wait();
    assert_eq!((d.find("crate", 8.0, -13.0, 0.4).len(), d.find("crate", 5.0, -10.0, 0.4).len()), (0, 1));
    assert!(d.g.said("改了 1 件"));
    let new = d.all();
    let lost = n.iter().filter(|x| !new.contains(x)).count();
    let crate_parts = d.g.sim.pg.build("crate", 1).unwrap().parts.len();
    assert_eq!((lost, new.len()), (crate_parts, n.len()), "别的东西也变了");
    assert!(d.g.me.pos == me && d.g.mode == Mode::Island && d.g.story.tools[3] && d.g.story.active.contains_key("roof"));
    assert!(folk.iter().zip(&d.g.people.npcs).all(|(a, b)| a.0 == b.name && a.1 == b.pos));
    // 存一次再读出来，也还是新的样子
    d.play(1.0);
    d.g.save_now();
    d.g.resume();
    d.play(0.5);
    assert_eq!((d.find("crate", 8.0, -13.0, 0.4).len(), d.find("crate", 5.0, -10.0, 0.4).len()), (0, 1));
}
/// 动过的东西是这一局的经历：内容里挪它、删它，它都留在玩家弄成的样子
#[test]
fn touched_things_stay() {
    let mut d = Desk::new("touched", false);
    d.put(6.0, -12.0);
    let i = d.part("crate", 8.0, -13.0);
    let at = vec2(d.g.sim.pos(i).x, -d.g.sim.pos(i).z);
    let b = d.g.sim.parts[i].body;
    let up = d.g.sim.phys.bodies[b].translation() + vec3(-1.5, 0.3, 0.0);
    d.g.sim.phys.bodies[b].set_translation(up, true);
    d.play(1.5);
    d.edit("island.lulu", "at([8, -13], rot = 20) crate();", "at([5, -10], rot = 20) crate();");
    d.wait();
    assert!(d.g.said("1 件已经动过"));
    d.play(0.5);
    assert_eq!((d.find("crate", at.x - 1.5, at.y, 0.5).len(), d.find("crate", 5.0, -10.0, 0.4).len()), (1, 0), "多出一件或者不见了");
    d.edit("island.lulu", "at([5, -10], rot = 20) crate();", "");
    d.wait();
    d.play(0.5);
    assert_eq!(d.find("crate", at.x - 1.5, at.y, 0.5).len(), 1);
}
/// 改材料的数值：没动过的、动过的、收在远处的都按新的算
#[test]
fn material_value() {
    let mut d = Desk::new("mat", false);
    d.put(6.0, -12.0);
    d.play(1.0);
    let i = d.part("crate", 8.0, -13.0);
    let m = d.g.sim.lib().find("wood").unwrap();
    assert_eq!(d.g.sim.parts[i].mat, m);
    let (kg, hp) = (d.g.sim.parts[i].mass, d.g.sim.parts[i].hp);
    let b = d.g.sim.parts[i].body;
    let weigh = |d: &Desk| d.g.sim.phys.bodies[b].mass();
    let whole = weigh(&d);
    // 推一下，再走远，让它收起来
    let to = d.g.sim.phys.bodies[b].translation() + Vec3::Y * 0.3 - Vec3::X * 0.8;
    d.g.sim.phys.bodies[b].set_translation(to, true);
    d.play(1.0);
    d.edit("materials.lulu", "density = 600; cp = 1.7;", "density = 1200; cp = 1.7;");
    d.wait();
    d.play(0.2);
    let p = &d.g.sim.parts[i];
    assert!((p.mass / kg - 2.0).abs() < 0.01 && p.hp / hp > 1.5 && (weigh(&d) / whole - 2.0).abs() < 0.05, "{} {}", p.mass / kg, weigh(&d) / whole);
    // 房子不会因为变重就散架，浮在水上的规则也没坏
    d.play(3.0);
    assert!(!d.g.sim.happened.contains("collapse"));
    // 走远收起来以后再改回去，回来时也是新的
    d.put(5.0, 300.0);
    d.play(0.5);
    d.edit("materials.lulu", "density = 1200; cp = 1.7;", "density = 600; cp = 1.7;");
    d.wait();
    d.put(6.0, -12.0);
    d.play(0.5);
    let i = d.part("crate", 7.2, -13.0);
    assert!((d.g.sim.parts[i].mass / kg - 1.0).abs() < 0.01);
}
/// 删一件：没动过的就此不见，压在上面的东西落下来
#[test]
fn removed_thing() {
    let mut d = Desk::new("del", true);
    let base = "for (r = [0:3]) for (i = [0:3 - r])";
    let pile = |d: &Desk| d.find("crate", -7.7, 7.5, 3.0);
    d.play(1.0);
    assert_eq!(pile(&d).len(), 10);
    // 去掉最下面一排，上面三排还在原来的高度
    let i = d.part("crate", -8.57, 7.5);
    d.edit("lab.lulu", base, "for (r = [1:3]) for (i = [0:3 - r])");
    d.wait();
    assert!(d.g.said("拿走 4 件"));
    assert_eq!(pile(&d).len(), 6);
    let _ = i;
    d.play(2.5);
    let low = pile(&d).iter().map(|p| p.y - d.g.sim.ground(p.x, p.z)).fold(9.0, f32::min);
    assert!(low < 0.6, "上面的还悬着：{low}");
}
/// 写错了：世界照常走，画面上说清哪个文件哪一行，改对就接着更新
#[test]
fn mistakes_are_told() {
    let mut d = Desk::new("wrong", false);
    d.put(6.0, -12.0);
    let line = |d: &Desk, f: &str, s: &str| 1 + std::fs::read_to_string(d.dir.join(f)).unwrap().lines().position(|l| l.contains(s)).unwrap();
    let ok = "at([8, -13], rot = 20) crate();";
    let at = line(&d, "island.lulu", ok);
    for (bad, want) in [("at([8, -13], rot = 20) crate(;", ""), ("at([8, -13], rot = 20) crte();", "crte"), ("for (i = [0:0:1]) at([8, -13], rot = 20) crate();", "循环")] {
        d.edit("island.lulu", ok, bad);
        let e = d.wait_wrong();
        assert!(e.starts_with(&format!("island.lulu:{at} ")) && e.contains(want), "{e}");
        let (t, pg) = (d.g.sim.ticks, d.g.sim.pg.clone());
        d.play(0.5);
        assert!(d.g.sim.ticks > t + 20 && std::sync::Arc::ptr_eq(&pg, &d.g.sim.pg) && d.find("crate", 8.0, -13.0, 0.4).len() == 1);
        // 改回原样，错就消掉
        d.edit("island.lulu", bad, ok);
        d.wait();
        assert!(d.g.errors().is_empty());
    }
    // 没有熔点的添上熔点，会多出一种化开的样子，换不了，也要说出是哪一行
    let new = "material mystery \"怪\" { density = 1100; water = 0.8; sugar = 0.17; protein = 0.03; }\n";
    d.edit("materials.lulu", "material wood \"木头\"", &format!("{new}material wood \"木头\""));
    d.wait();
    let at = line(&d, "materials.lulu", "material mystery");
    d.edit("materials.lulu", "protein = 0.03; }", "protein = 0.03; melt = 40; }");
    let e = d.wait_wrong();
    assert!(e.starts_with(&format!("materials.lulu:{at} ")) && e.contains("mystery") && e.contains("重新进入"), "{e}");
    d.edit("materials.lulu", "protein = 0.03; melt = 40; }", "protein = 0.03; }");
    d.wait();
    // 没有住处的人
    let s = std::fs::read_to_string(d.dir.join("story.lulu")).unwrap();
    std::fs::write(d.dir.join("story.lulu"), format!("{s}\nnpc ghost \"鬼\" {{ size = 1; }}\n")).unwrap();
    let e = d.wait_wrong();
    assert!(e.contains("ghost") && e.starts_with("story.lulu:"), "{e}");
}
/// 新材料插在材料表中间也换得上，已经有的东西还是原来的料；删掉的材料，这一局里用它做的还在
#[test]
fn materials_come_and_go() {
    let mut d = Desk::new("mats", true);
    let mats = |d: &Desk| d.g.sim.parts.iter().filter(|p| p.alive).map(|p| d.g.sim.lib().get(p.mat).name.clone()).collect::<Vec<_>>();
    let was = mats(&d);
    let new = "material mystery \"怪\" { density = 700; tough = 80; hard = 1; }\n";
    d.edit("materials.lulu", "material wood \"木头\"", &format!("{new}material wood \"木头\""));
    d.wait();
    assert_eq!(mats(&d), was);
    let id = d.g.sim.lib().find("mystery").unwrap();
    let i = d.part("crate", -8.57, 7.5);
    d.g.sim.parts[i].mat = id;
    d.edit("materials.lulu", new, "");
    d.wait();
    assert!(d.g.errors().is_empty());
    assert_eq!(mats(&d).iter().filter(|n| *n == "mystery").count(), 1);
    d.play(0.5);
}
/// 正在着火时更新：火接着烧，烧掉的不会回来
#[test]
fn while_burning() {
    let mut d = Desk::new("fire", true);
    for p in d.g.sim.near(vec3(-9.0, 0.0, -16.0), vec3(-3.0, 4.0, -10.0)) {
        let q = d.g.sim.pos(p);
        (0..8).for_each(|_| d.g.sim.tool_fire(q, 0.1));
    }
    d.play(4.0);
    let hot = |d: &Desk| (0..d.g.sim.parts.len()).filter(|i| d.g.sim.parts[*i].alive && d.g.sim.parts[*i].burning).collect::<Vec<_>>();
    let soot = |d: &Desk| (d.g.sim.field.soot.clone(), d.g.sim.field.fire.clone());
    let (was, ground, all) = (hot(&d), soot(&d), d.all());
    println!("{} 件在烧", was.len());
    assert!(was.len() > 3, "没烧起来");
    // 改别处的摆放，也改这座木屋本身
    d.edit("lab.lulu", "at([-2.5, 8.8]) boulder();", "at([-2.5, 9.8]) boulder();");
    d.edit("lab.lulu", "at([-6, 13]) hut();", "at([-6, 14]) hut();");
    d.wait();
    assert!(hot(&d) == was && soot(&d) == ground, "火变了");
    let new = d.all();
    assert!(all.iter().filter(|x| !new.contains(x)).count() <= 1 && d.g.said("1 件已经动过"));
    // 改木头本身：火也不灭
    d.edit("materials.lulu", "density = 600; cp = 1.7;", "density = 660; cp = 1.7;");
    d.wait();
    assert!(hot(&d) == was);
    d.play(5.0);
    assert!(!hot(&d).is_empty() && d.find("hut", -6.0, 14.0, 3.0).len() == 1);
}
/// 手里拿着东西时更新：还拿在手里
#[test]
fn while_holding() {
    let mut d = Desk::new("hold", true);
    let i = d.part("ice_block", -0.5, 5.8);
    let p = d.g.sim.pos(i);
    d.put(p.x, -p.z - 1.6);
    d.g.cam.third = false;
    let to = p - d.g.me.eye();
    d.g.me.yaw = (-to.x).atan2(-to.z);
    d.g.me.pitch = (to.y / to.length()).asin();
    d.play(0.2);
    d.g.update(&Input { lmb_down: true, lmb: true, ..Default::default() }, 1.0 / 60.0);
    let held = d.g.held_part().expect("没抓起来");
    // 刚抓起来还没离开原处，内容里就把它删了，同时改材料
    d.edit("lab.lulu", "at([-0.5, 5.8]) ice_block();", "");
    d.edit("materials.lulu", "density = 600; cp = 1.7;", "density = 700; cp = 1.7;");
    d.wait();
    assert_eq!(d.g.held_part(), Some(held));
    assert!(d.g.sim.parts[held].alive);
    d.play(1.0);
    assert_eq!(d.g.held_part(), Some(held));
}
/// 新东西正好摆在人身上：人站到旁边，不被压住也不飞出去
#[test]
fn makes_room_for_people() {
    let mut d = Desk::new("room", false);
    d.put(6.0, -12.0);
    d.play(1.0);
    let k = d.g.people.npcs.iter().position(|n| !n.beast && d.g.sim.awake_at(vec2(n.pos.x, n.pos.z))).unwrap();
    let (me, him) = (d.g.me.pos, d.g.people.npcs[k].pos);
    let ok = "at([8, -13], rot = 20) crate();";
    let new = format!("{ok} at([{}, {}]) boulder(); at([{}, {}]) crate();", me.x, -me.z, him.x, -him.z);
    d.edit("island.lulu", ok, &new);
    d.wait();
    assert!(d.g.said("新摆 2 件") && !d.g.said("改了"), "后面的摆放跟着变了");
    let (a, b) = (d.g.me.pos, d.g.people.npcs[k].pos);
    for (p, was) in [(a, me), (b, him)] {
        assert!(!d.g.sim.squeezed(p) && p.distance(was) > 0.3 && p.distance(was) < 4.0, "{was} 到 {p}");
    }
    d.play(1.0);
    assert!(d.g.me.pos.distance(a) < 0.6 && d.g.me.grounded, "{a} 到 {}", d.g.me.pos);
    assert!(d.find("boulder", me.x, -me.z, 0.8).len() == 1);
}
/// 改地形：东西跟着地面走，烧过的地方还是焦的，人站在新的地面上
#[test]
fn new_ground() {
    let mut d = Desk::new("land", false);
    d.put(6.0, -12.0);
    d.play(1.0);
    let c = d.g.sim.field.cell(4.0, 14.0).unwrap();
    d.g.sim.field.soot[c] = 1.0;
    let (h, me) = (d.g.sim.ground(6.0, 12.0), d.g.me.pos);
    let i = d.part("crate", 8.0, -13.0);
    let b = d.g.sim.parts[i].body;
    let to = d.g.sim.phys.bodies[b].translation() - Vec3::X * 1.0;
    d.g.sim.phys.bodies[b].set_translation(to, true);
    d.play(1.0);
    let sit = |d: &Desk, i: usize| d.g.sim.pos(i).y - d.g.sim.ground(d.g.sim.pos(i).x, d.g.sim.pos(i).z);
    let was = sit(&d, i);
    let s = std::fs::read_to_string(d.dir.join("island.lulu")).unwrap();
    std::fs::write(d.dir.join("island.lulu"), format!("{s}\nland island {{ brush = [[\"flat\", 6, -12, 30, {}]]; }}\n", h + 2.0)).unwrap();
    d.wait();
    assert!((d.g.sim.ground(6.0, 12.0) - h - 2.0).abs() < 0.3);
    assert!(d.g.me.pos.y - me.y > 1.5 && d.g.sim.field.soot[c] > 0.9);
    assert!((sit(&d, i) - was).abs() < 0.1, "动过的木箱没跟上：{} {}", sit(&d, i), was);
    d.play(3.0);
    assert!(d.g.me.grounded && (d.g.me.pos.y - 0.9 - d.g.sim.ground(d.g.me.pos.x, d.g.me.pos.z)).abs() < 0.3);
    let house = d.part("house", 13.0, -8.0);
    assert!(sit(&d, house) > -0.6 && !d.g.sim.happened.contains("collapse"));
    // 眼前的木箱都落在新地面上
    assert!(d.find("crate", 6.0, -12.0, 8.0).iter().all(|p| (p.y - d.g.sim.ground(p.x, p.z) - 0.4).abs() < 0.5));
}
/// 主菜单上、正在载入时也能更新
#[test]
fn on_title_and_while_loading() {
    let mut d = Desk::new("title", false);
    d.g.to_title_unsaved();
    d.edit("island.lulu", "at([8, -13], rot = 20) crate();", "at([5, -10], rot = 20) crate();");
    d.wait();
    d.g.begin(Goal::New);
    d.edit("island.lulu", "at([5, -10], rot = 20) crate();", "at([4, -10], rot = 20) crate();");
    for _ in 0..1500 {
        d.g.update(&Input::default(), 0.0);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(d.g.mode == Mode::Island);
    d.put(6.0, -12.0);
    assert_eq!((d.find("crate", 5.0, -10.0, 0.3).len(), d.find("crate", 4.0, -10.0, 0.3).len()), (0, 1));
}
/// 计时的，要单独跑。改动最大的几种：全岛的材料、整片地形、几十件摆放一起变
#[test]
fn big_changes_are_quick() {
    let mut d = Desk::new("big", false);
    d.put(0.0, 0.0);
    d.play(2.0);
    let mut worst: Vec<(&str, f32)> = vec![];
    d.edit("materials.lulu", "density = 600; cp = 1.7;", "density = 650; cp = 1.7;");
    worst.push(("材料", d.wait()));
    d.play(1.0);
    d.edit("island.lulu", "asset house \"木屋\" (w = 4.6, d = 3.8, h = 2.5", "asset house \"木屋\" (w = 4.6, d = 3.8, h = 2.6");
    worst.push(("所有木屋", d.wait()));
    let n = d.g.sim.pg.scene("island").unwrap().iter().filter(|p| p.asset == "house").count();
    assert!(n > 5 && d.g.said(&format!("改了 {n} 件")));
    d.play(1.0);
    let s = std::fs::read_to_string(d.dir.join("island.lulu")).unwrap();
    std::fs::write(d.dir.join("island.lulu"), format!("{s}\nland island {{ brush = [[\"hill\", 0, 0, 90, 1.5]]; }}\n")).unwrap();
    worst.push(("整片地形", d.wait()));
    for (what, ms) in worst {
        println!("{what}：{ms:.1} 毫秒");
        assert!(ms < 50.0, "{what} 用了 {ms} 毫秒");
    }
    // 之后把远处的树一块块摆出来，每帧也不长
    let mut most = 0.0f32;
    for _ in 0..240 {
        let t = Instant::now();
        d.play(1.0 / 60.0 + 1e-4);
        most = most.max(t.elapsed().as_secs_f32() * 1000.0);
    }
    println!("之后最长一帧 {most:.1} 毫秒");
    assert!(d.g.people.npcs.iter().all(|n| n.pos.y > d.g.sim.ground(n.pos.x, n.pos.z) - 0.2));
}
/// 原样再读一遍、只加一行注释：什么都不变；中间加一件、删一件：别的不变
#[test]
fn only_what_changed() {
    for (name, lab, file) in [("same", false, "island.lulu"), ("same-lab", true, "lab.lulu")] {
        let mut d = Desk::new(name, lab);
        d.put(6.0, -12.0);
        d.play(1.0);
        let head = if lab { "scene lab {" } else { "scene island {" };
        let was = d.all();
        d.edit(file, head, &format!("// 多一行\n\n{head}"));
        d.wait();
        assert!(d.all() == was, "{name}");
        d.edit(file, head, &format!("{head} at([3, -12]) crate();"));
        d.wait();
        assert!(d.g.said("新摆 1 件") && !d.g.said("改了"));
        let new = d.all();
        assert!(was.iter().all(|x| new.contains(x)));
        d.edit(file, " at([3, -12]) crate();", "");
        d.wait();
        assert!(d.g.said("拿走 1 件") && !d.g.said("改了"));
        assert!(d.all().len() == was.len() && was.iter().all(|x| new.contains(x)));
        // 加在结尾一堆随机摆放的前面、再挪走，也一样
        let last = if lab { "at([-3.4, 11.3], rot = 70) hay();" } else { "at([-1.6, 58.6], rot = 70) crate();" };
        d.edit(file, last, &format!("{last} at([3, -12]) crate();"));
        d.wait();
        assert!(d.g.said("新摆 1 件") && !d.g.said("改了"));
        d.edit(file, "at([3, -12]) crate();", "at([4, -12]) crate();");
        d.wait();
        assert!(d.g.said("改了 1 件"));
    }
}

/// 带绳子和布的东西：摆上、改样子、挪走都不留下多余的绳布；玩家拴过绳子的算动过
#[test]
fn ropes_and_cloth() {
    use engine::world::soft::Knot;
    let mut d = Desk::new("soft", false);
    d.put(6.0, -12.0);
    let had = (d.g.sim.strands().len(), d.g.sim.sheets().len());
    let count = |d: &Desk| (d.g.sim.strands().len() - had.0, d.g.sim.sheets().len() - had.1);
    let flag = |v: f32| {
        format!(
            "asset t_flag \"旗\" () {{\n  wood() anchor() translate([-0.05, -0.05, 0]) cube([0.1, 0.1, 3]);\n  cloth() translate([0, 0, 2]) drape(u = [0, 0, 0.9], v = [{v:.1}, 0, 0], r = 0.001);\n  rope() cord(from = [0, 0, 2.9], to = [0, 2, 0.02]);\n}}\n"
        )
    };
    let place = "at([8, -13], rot = 20) crate();";
    d.edit("assets.lulu", "asset crate", &(flag(1.4) + "asset crate"));
    d.wait();
    assert_eq!(count(&d), (0, 0));
    d.edit("island.lulu", place, &format!("{place} at([5, -9]) t_flag();"));
    d.wait();
    d.play(2.0);
    assert_eq!(count(&d), (1, 1), "旗没有摆出来");
    d.edit("assets.lulu", &flag(1.4), &flag(1.0));
    d.wait();
    d.play(1.0);
    assert_eq!(count(&d), (1, 1), "改了样子，旧的绳布没有收走");
    d.edit("island.lulu", "at([5, -9]) t_flag();", "");
    d.wait();
    d.play(1.0);
    assert_eq!(count(&d), (0, 0), "拿掉以后还留着绳布");
    // 把绳子系在箱子上再从内容里挪它：箱子和绳子都留着
    let i = d.part("crate", 8.0, -13.0);
    let p = d.g.sim.pos(i);
    let g = p + vec3(1.5, 0.0, 0.0);
    let g = vec3(g.x, d.g.sim.ground(g.x, g.z), g.z);
    d.g.sim.tie(Knot { part: Some(i), at: p }, Knot { part: None, at: g }, 2.5).expect("系不住");
    d.play(0.5);
    d.edit("island.lulu", place, "at([5, -10], rot = 20) crate();");
    d.wait();
    d.play(0.5);
    assert_eq!((count(&d).0, d.find("crate", 8.0, -13.0, 0.6).len(), d.find("crate", 5.0, -10.0, 0.4).len()), (1, 1, 0));
}
/// 地面抬高了，系在地上的绳子跟着抬，不会把东西往下拽
#[test]
fn ropes_ride_the_ground() {
    use engine::world::soft::Knot;
    let mut d = Desk::new("ropeland", false);
    d.put(6.0, -12.0);
    let i = d.part("crate", 8.0, -13.0);
    let p = d.g.sim.pos(i);
    let g = vec3(p.x + 1.5, d.g.sim.ground(p.x + 1.5, p.z), p.z);
    let id = d.g.sim.tie(Knot { part: Some(i), at: p }, Knot { part: None, at: g }, 2.0).expect("系不住");
    d.play(0.5);
    let up = d.g.sim.ground(6.0, 12.0) + 2.0;
    d.edit("island.lulu", "scene island", &format!("land island {{ brush = [[\"flat\", 6, -12, 30, {up}]]; }}\nscene island"));
    d.wait();
    d.play(1.0);
    let s = d.g.sim.strands().into_iter().find(|s| s.id == id).expect("绳子没了");
    let over = |p: &Vec3| p.y - d.g.sim.ground(p.x, p.z);
    assert!(s.pts.iter().all(|p| over(p) > -0.1), "绳子埋在地里");
    assert!(over(s.pts.last().unwrap()).abs() < 0.1 || over(&s.pts[0]).abs() < 0.1, "地上那头没有跟着抬");
    assert!(d.g.sim.pos(i).y > p.y + 1.0, "箱子没有跟着抬");
}
/// 整片地形换掉时，远处的东西一步一块重新摆，摆完一件不少
#[test]
fn far_things_come_back() {
    let mut d = Desk::new("far", false);
    d.put(0.0, 0.0);
    d.play(8.0);
    let was = d.all().len();
    let s = std::fs::read_to_string(d.dir.join("island.lulu")).unwrap();
    std::fs::write(d.dir.join("island.lulu"), format!("{s}\nland island {{ brush = [[\"hill\", 0, 0, 90, 1.5]]; }}\n")).unwrap();
    d.wait();
    let now = d.all().len();
    assert!(now < was, "没有排队，一帧里全摆了：{now} 件");
    d.play(4.0);
    assert!(d.g.sim.unpacked());
    assert_eq!(d.all().len(), was);
}
