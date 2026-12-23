//! 绑绳子的操作：系上一头、走过去系另一头、解开、收起来、太远会滑掉。
use engine::base::math::*;
use engine::world::soft::Knot;
use lulu::game::rope::{Did, Rope, Ropes, Sight};
use lulu::game::{Game, Input};

/// 假的世界：几件会挪动的东西，和系上的绳子
#[derive(Default)]
struct Fake {
    things: Vec<Option<Vec3>>,
    tied: Vec<(Knot, Knot, f32)>,
    fussy: bool,
    hauled: Vec<Vec3>,
}
impl Ropes for Fake {
    fn tie(&mut self, a: Knot, b: Knot, len: f32) -> Option<usize> {
        if self.fussy {
            return None;
        }
        self.tied.push((a, b, len));
        Some(self.tied.len() - 1)
    }
    fn untie(&mut self, id: usize) -> bool {
        id < self.tied.len() && {
            self.tied.remove(id);
            true
        }
    }
    fn strand_at(&self, _: Vec3, _: Vec3, _: f32) -> Option<(usize, Vec3)> {
        None
    }
    fn haul(&mut self, id: usize, end: usize, at: Vec3) -> bool {
        self.hauled.push(at);
        end == 1 && id < self.tied.len()
    }
    fn at(&self, part: usize, local: Vec3) -> Option<Vec3> {
        self.things[part].map(|p| p + local)
    }
    fn local(&self, part: usize, at: Vec3) -> Vec3 {
        at - self.things[part].unwrap()
    }
}
fn spot(part: Option<usize>, at: Vec3) -> Sight {
    Sight { spot: Some((part, at)), strand: None }
}

#[test]
fn tie_and_untie() {
    let mut w = Fake { things: vec![Some(Vec3::ZERO), Some(vec3(5.0, 0.0, 0.0))], ..Default::default() };
    let mut r = Rope::default();
    assert_eq!(r.press(&mut w, Sight::default()), Did::Nothing);
    assert_eq!(r.press(&mut w, spot(Some(0), vec3(0.0, 1.0, 0.0))), Did::Began);
    // 系上以后东西挪了地方，绳头跟着走
    w.things[0] = Some(vec3(1.0, 0.0, 0.0));
    assert_eq!(r.end(&w), Some(vec3(1.0, 1.0, 0.0)));
    assert_eq!(r.press(&mut w, spot(Some(0), vec3(1.2, 1.0, 0.0))), Did::Same);
    assert!(r.holding(), "点错了一下，绳子就没了");
    r.pay_out(0.5);
    assert_eq!(r.press(&mut w, spot(Some(1), vec3(5.0, 1.0, 0.0))), Did::Tied(0));
    assert!(!r.holding());
    let (a, b, len) = w.tied[0];
    assert_eq!((a.part, b.part, a.at), (Some(0), Some(1), vec3(1.0, 1.0, 0.0)));
    assert!((len - 4.55).abs() < 1e-4, "{len}");
    // 对着绳子按就是解开
    assert_eq!(r.press(&mut w, Sight { strand: Some(0), ..spot(None, Vec3::ZERO) }), Did::Untied);
    assert!(w.tied.is_empty() && !r.holding());
}
#[test]
fn too_far_and_refused() {
    let mut w = Fake { things: vec![Some(Vec3::ZERO)], ..Default::default() };
    let mut r = Rope::default();
    r.press(&mut w, spot(Some(0), Vec3::ZERO));
    assert_eq!(r.press(&mut w, spot(None, vec3(14.0, 0.0, 0.0))), Did::TooFar);
    w.fussy = true;
    assert_eq!(r.press(&mut w, spot(None, vec3(4.0, 0.0, 0.0))), Did::Refused);
    assert!(r.holding() && r.keep(&w, vec3(5.0, 0.0, 0.0)));
    assert!(!r.keep(&w, vec3(20.0, 0.0, 0.0)) && !r.holding(), "走远了还拿着");
    // 系着的东西烧没了
    r.press(&mut w, spot(Some(0), Vec3::ZERO));
    w.things[0] = None;
    assert!(!r.keep(&w, Vec3::ZERO));
}
/// 拽着走：攥紧时系一根临时的，松开就没了，再系别处不会多出一根
#[test]
fn pull_and_let_go() {
    let mut w = Fake { things: vec![Some(Vec3::ZERO)], ..Default::default() };
    let mut r = Rope::default();
    r.press(&mut w, spot(Some(0), Vec3::ZERO));
    assert!(r.grip(&mut w, vec3(3.0, 0.0, 0.0)) && r.pulling() == Some(3.0));
    assert!(r.tug(&mut w, vec3(3.5, 0.0, 0.0)) && w.hauled.len() == 1);
    r.ease(&mut w);
    assert!(w.tied.is_empty() && r.holding());
    r.grip(&mut w, vec3(3.0, 0.0, 0.0));
    assert_eq!(r.press(&mut w, spot(None, vec3(0.0, 0.0, 4.0))), Did::Tied(0));
    assert!(w.tied.len() == 1 && !r.holding());
    // 拉得太狠，脱手
    r.press(&mut w, spot(Some(0), Vec3::ZERO));
    r.grip(&mut w, vec3(3.0, 0.0, 0.0));
    assert!(!r.tug(&mut w, vec3(5.0, 0.0, 0.0)) && !r.holding() && w.tied.len() == 1);
}
/// 在真的游戏里：看着地面按 G 拿起绳子，有提示，右键收起来，不会顺带用了手里的工具
#[test]
fn in_the_game() {
    let mut g = Game::lab(false);
    let step = |g: &mut Game, i: Input| g.update(&i, 1.0 / 60.0);
    (0..30).for_each(|_| step(&mut g, Input::default()));
    g.me.pitch = -0.7;
    (0..30).for_each(|_| step(&mut g, Input::default()));
    g.me.tool = 1;
    step(&mut g, Input { tie: true, ..Default::default() });
    assert!(g.rope.holding());
    let zoom = g.settings.zoom;
    step(&mut g, Input { wheel: 2.0, ..Default::default() });
    assert_eq!(g.settings.zoom, zoom, "放绳子时镜头也跟着动了");
    step(&mut g, Input { rmb_down: true, ..Default::default() });
    assert!(!g.rope.holding() && !g.me.dig);
}
fn frame(g: &mut Game, i: &Input, s: f32) {
    (0..(s * 60.0) as usize).for_each(|_| g.update(i, 1.0 / 60.0));
}
/// 站到 at 旁边，看着 at
fn face(g: &mut Game, from: Vec3, at: Vec3) {
    g.me.pos = from.with_y(g.sim.ground(from.x, from.z) + 0.95);
    g.me.vel = Vec3::ZERO;
    for _ in 0..40 {
        // 镜头在肩膀后面，照准星的位置反复修正
        let d = at - g.cam.origin(&g.me);
        g.me.yaw = (-d.x).atan2(-d.z);
        g.me.pitch = (d.y / d.length()).asin();
        g.update(&Input::default(), 1.0 / 60.0);
    }
}
fn press() -> Input {
    Input { tie: true, ..Default::default() }
}
fn find(g: &Game, name: &str) -> Vec<usize> {
    (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.ents[g.sim.parts[*i].ent].name == name).collect()
}
/// 吊架旁边的小木箱
fn small(g: &Game) -> usize {
    find(g, "crate").into_iter().min_by(|a, b| g.sim.body_mass(*a).total_cmp(&g.sim.body_mass(*b))).unwrap()
}
/// 实验场的吊桥：板子是平的，人能从这头走到那头
#[test]
fn walk_over_the_bridge() {
    let mut g = Game::lab(false);
    frame(&mut g, &Input::default(), 4.0);
    let v = find(&g, "bridge");
    let planks: Vec<usize> = v.into_iter().filter(|i| !g.sim.parts[*i].anchor).collect();
    let tilt = planks.iter().map(|i| (g.sim.pose(*i).rotation * Vec3::Y).y).fold(1.0, f32::min);
    let (a, b) = (g.sim.pos(planks[0]), g.sim.pos(*planks.last().unwrap()));
    println!("{} 块板，最斜的朝上 {tilt:.2}，{a:?} 到 {b:?}", planks.len());
    assert!(planks.len() == 11 && tilt > 0.85, "桥板翻了");
    let d = (b - a).with_y(0.0).normalize();
    g.me.pos = a + Vec3::Y * 1.1;
    g.me.vel = Vec3::ZERO;
    g.me.yaw = (-d.x).atan2(-d.z);
    let mut low = f32::MAX;
    for _ in 0..60 * 6 {
        g.update(&Input { fwd: 1.0, ..Default::default() }, 1.0 / 60.0);
        let l = (g.me.pos - a).dot(d);
        if l > 0.5 && l < (b - a).dot(d) {
            low = low.min(g.me.pos.y - 0.87);
        }
        if l > (b - a).dot(d) {
            break;
        }
    }
    println!("走过去最低 {low:.2}，水面 {:?}，停在 {:?}", g.sim.field.level(a.x + d.x * 3.0, a.z + d.z * 3.0), g.me.pos);
    assert!((g.me.pos - a).dot(d) > (b - a).dot(d) && low > a.y - 0.9, "从桥上掉下去了");
}
/// 从头到尾按键：把木箱拴在吊架上，再用锤子砸断
#[test]
fn tie_a_crate_then_cut_it() {
    let mut g = Game::lab(false);
    frame(&mut g, &Input::default(), 2.0);
    let beam = find(&g, "gallows").into_iter().find(|i| !g.sim.parts[*i].anchor).unwrap();
    let hung = small(&g);
    let c = g.sim.pos(hung);
    face(&mut g, c + vec3(0.0, 0.0, 1.8), c);
    g.update(&press(), 1.0 / 60.0);
    assert!(g.rope.holding(), "对着木箱按 G 没反应");
    let b = g.sim.pos(beam);
    face(&mut g, b + vec3(0.0, 0.0, 2.2), b);
    g.update(&press(), 1.0 / 60.0);
    let v = g.sim.strands();
    assert!(!g.rope.holding() && g.sim.happened.contains("tie"), "没系到横梁上：准星 {:?}", g.target());
    let s = v.last().unwrap();
    let (id, n) = (s.id, v.len());
    frame(&mut g, &Input::default(), 3.0);
    let s = g.sim.strands().into_iter().find(|s| s.id == id).expect("自己断了");
    let mid = s.pts[s.pts.len() / 2];
    g.me.tool = 1;
    face(&mut g, mid + vec3(1.0, 0.0, 1.0), mid);
    println!("绳子中间 {mid:?} 准星 {:?} 绳子 {:?}", g.target(), g.sim.strand_at(g.cam.origin(&g.me), g.me.dir(), 5.0));
    g.update(&Input { lmb_down: true, lmb: true, ..Default::default() }, 1.0 / 60.0);
    frame(&mut g, &Input::default(), 1.0);
    assert!(g.sim.happened.contains("cut_rope"), "锤子没砸断，绳子还有 {} 根（原来 {n}）", g.sim.strands().len());
}
/// 木箱系上绳子，拽着走它就跟来；松手以后不留下临时的绳子
#[test]
fn drag_a_crate() {
    let mut g = Game::lab(false);
    frame(&mut g, &Input::default(), 2.0);
    let ball = small(&g);
    let c = g.sim.pos(ball);
    let n = g.sim.strands().len();
    println!("木箱 {:.0} 公斤", g.sim.body_mass(ball));
    face(&mut g, c + vec3(-1.2, 0.0, 1.2), c);
    g.update(&press(), 1.0 / 60.0);
    assert!(g.rope.holding());
    let away = g.me.pos - c;
    g.me.yaw = (-away.x).atan2(-away.z);
    g.update(&Input { lmb: true, lmb_down: true, ..Default::default() }, 1.0 / 60.0);
    assert!(g.rope.pulling().is_some() && g.sim.strands().len() == n + 1);
    for k in 0..60 * 8 {
        g.update(&Input { lmb: true, fwd: 1.0, ..Default::default() }, 1.0 / 60.0);
        if k % 60 == 0 {
            println!("{} 秒 它走了 {:.2} 人走了 {:.2} 拽着 {:?}", k / 60, g.sim.pos(ball).distance(c), g.me.pos.distance(c + away), g.rope.pulling());
        }
    }
    let far = g.sim.pos(ball).distance(c);
    frame(&mut g, &Input::default(), 0.1);
    assert!(far > 1.0 && g.sim.happened.contains("haul"), "只拖动了 {far:.2} 米");
    assert!(g.sim.strands().len() == n && g.sim.pos(ball).is_finite());
}
