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
