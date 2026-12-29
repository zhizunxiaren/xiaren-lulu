//! 攀爬、冲刺和体力：照塞尔达的路数，走过去就贴上墙，上下左右都能爬。
use engine::base::math::*;
use lulu::game::{Game, Input};

const DT: f32 = 1.0 / 60.0;
/// 空地上砌一面墙和一间屋，墙厚一米，朝南的一面在 z = 墙心 + 0.5
const SRC: &str = "asset tall_wall \"高墙\" (h = 6, w = 6) { stone() anchor() translate([-w/2, -0.5, 0]) cube([w, 1, h]); }";

struct Yard {
    g: Game,
    at: Vec3,
}
/// 站在墙南边两米，脸朝墙。h 是墙多高
fn yard(h: f32) -> Yard {
    built(h, "")
}
fn built(h: f32, more: &str) -> Yard {
    let mut g = Game::new(false);
    g.start_lab();
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), format!("{SRC} asset wall_now \"墙\" () {{ tall_wall(h = {h}); {more} }}")));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    g.sim.pg = std::sync::Arc::new(pg);
    let c = vec2(-24.0, 0.0);
    let y = g.sim.ground(c.x, c.y);
    for i in g.sim.field.around(c, 9.0) {
        g.sim.field.h[i] = y;
    }
    g.sim.reshape(vec3(c.x, y, c.y), 1.0, 0.0);
    g.sim.spawn_asset("wall_now", vec3(c.x, y, c.y), 0.0).unwrap();
    g.me.pos = vec3(c.x, y + 0.9, c.y + 2.0);
    g.me.vel = Vec3::ZERO;
    g.me.yaw = 0.0;
    let mut v = Yard { g, at: vec3(c.x, y, c.y) };
    v.go(&Input::default(), 0.5);
    v
}
impl Yard {
    fn go(&mut self, i: &Input, s: f32) {
        for _ in 0..(s / DT).round() as usize {
            self.g.update(i, DT);
        }
    }
    fn tap(&mut self, i: &Input) {
        self.go(&Input { jump: true, ..i.clone() }, DT);
        self.go(&Input { jump: false, ..i.clone() }, DT);
    }
    /// 脚离地多高、往东多少
    fn feet(&self) -> f32 {
        self.g.me.pos.y - 0.87 - self.at.y
    }
    fn east(&self) -> f32 {
        self.g.me.pos.x - self.at.x
    }
}
fn fwd() -> Input {
    Input { fwd: 1.0, ..Default::default() }
}
#[test]
fn walks_onto_the_wall_and_over_the_top() {
    let mut v = yard(6.0);
    v.go(&fwd(), 1.2);
    assert!(v.g.me.climb, "走到墙边没贴上去：{:?}", v.g.me.pos - v.at);
    let mut t = 0.0;
    while v.g.me.climb && t < 8.0 {
        v.go(&fwd(), DT);
        t += DT;
    }
    let left = v.g.me.breath;
    v.go(&fwd(), 0.15);
    v.go(&Input::default(), 0.6);
    eprintln!("六米的墙爬了 {t:.1} 秒，体力剩 {left:.2}，站在 {:?}", v.g.me.pos - v.at);
    assert!(v.g.me.grounded && (v.feet() - 6.0).abs() < 0.15, "没翻上墙头：{:?}", v.g.me.pos - v.at);
    assert!((1.5..4.5).contains(&t) && left < 0.8);
}
#[test]
fn moves_every_way_and_hangs_for_free() {
    let mut v = yard(6.0);
    v.go(&fwd(), 2.4);
    let (h, e) = (v.feet(), v.east());
    assert!(v.g.me.climb && h > 1.0);
    v.go(&Input { side: 1.0, ..Default::default() }, 0.8);
    assert!(v.g.me.climb && v.east() > e + 0.8 && (v.feet() - h).abs() < 0.3, "没往右挪：{} {}", v.east() - e, v.feet() - h);
    v.go(&Input { side: -1.0, ..Default::default() }, 1.2);
    assert!(v.g.me.climb && v.east() < e - 0.2);
    // 挂着不动：不掉、不费力，也缓不过来
    let (b, y) = (v.g.me.breath, v.feet());
    v.go(&Input::default(), 4.0);
    assert!(v.g.me.climb && (v.feet() - y).abs() < 0.08 && (v.g.me.breath - b).abs() < 0.01, "{} {}", v.feet() - y, v.g.me.breath - b);
    // 往下爬到地上，自己站稳
    v.go(&Input { fwd: -1.0, ..Default::default() }, 3.0);
    assert!(!v.g.me.climb && v.g.me.grounded);
}
#[test]
fn leaps_kicks_off_and_lets_go() {
    let mut v = yard(9.0);
    v.go(&fwd(), 1.4);
    let (h, b) = (v.feet(), v.g.me.breath);
    v.tap(&Input::default());
    v.go(&Input::default(), 0.6);
    eprintln!("蹿了 {:.2} 米，花了 {:.2} 体力", v.feet() - h, b - v.g.me.breath);
    assert!(v.g.me.climb && (1.0..2.2).contains(&(v.feet() - h)) && b - v.g.me.breath > 0.08);
    // 往下加空格：蹬开墙
    v.tap(&Input { fwd: -1.0, ..Default::default() });
    v.go(&Input::default(), 0.25);
    assert!(!v.g.me.climb && v.g.me.vel.z > 1.0, "没蹬开：{:?}", v.g.me.vel);
    v.go(&Input::default(), 1.5);
    // 再贴上去，按 E 松手掉下来
    v.go(&fwd(), 2.2);
    assert!(v.g.me.climb);
    v.go(&Input { take: true, ..Default::default() }, DT);
    v.go(&Input::default(), 0.1);
    assert!(!v.g.me.climb && !v.g.me.grounded);
}
#[test]
fn grabs_the_wall_from_the_air() {
    let mut v = yard(9.0);
    v.g.me.pos.y += 4.0;
    v.g.me.pos.z -= 0.9;
    v.g.me.vel = Vec3::ZERO;
    v.g.me.grounded = false;
    v.go(&fwd(), 0.6);
    assert!(v.g.me.climb && v.feet() > 1.5, "半空里没抓住：{:?}", v.g.me.pos - v.at);
}
#[test]
fn catches_the_wall_in_a_long_fall() {
    // 掉得再快也抓得住，只是先往下蹭一段、费一截体力；没体力就抓不住
    let fall = |breath: f32| {
        let mut v = yard(40.0);
        v.g.me.pos.y += 34.0;
        v.g.me.pos.z -= 0.9;
        v.g.me.vel = vec3(0.0, -20.0, 0.0);
        v.g.me.grounded = false;
        v.g.me.breath = breath;
        let h = v.feet();
        v.go(&fwd(), 1.2);
        (v.g.me.climb, h - v.feet(), breath - v.g.me.breath)
    };
    let (on, down, cost) = fall(1.0);
    eprintln!("每秒掉二十米时抓住：蹭下去 {down:.1} 米，花了 {cost:.2} 体力");
    assert!(on && (2.0..5.0).contains(&down) && (0.3..0.6).contains(&cost), "{on} {down} {cost}");
    assert!(!fall(0.2).0, "没体力不该抓得住");
}
#[test]
fn goes_round_the_corner() {
    let mut v = yard(6.0);
    v.go(&fwd(), 2.0);
    v.go(&Input { side: 1.0, ..Default::default() }, 3.4);
    let p = v.g.me.pos - v.at;
    assert!(v.g.me.climb && p.z < 0.5 && (p.x > 3.2 || p.z < -0.8), "没绕过墙角：{p:?} 贴着 {}", v.g.me.climb);
}
#[test]
fn runs_out_of_breath() {
    // 爬不完的高墙：没力气了就掉下来，缓满以前贴不上去、也冲不动
    let mut v = yard(30.0);
    v.g.me.harm = 0.0;
    let mut top = 0.0f32;
    for _ in 0..60 * 14 {
        v.go(&fwd(), DT);
        top = top.max(v.feet());
        if v.g.me.spent {
            break;
        }
    }
    eprintln!("一口气爬了 {top:.1} 米");
    assert!(v.g.me.spent && (13.0..20.0).contains(&top));
    v.go(&Input::default(), DT);
    assert!(!v.g.me.climb);
    while !v.g.me.grounded {
        v.go(&Input::default(), DT);
    }
    v.go(&Input { fwd: -1.0, run: true, ..Default::default() }, 0.8);
    assert!(v.g.me.spent && v.g.me.pace < 4.3, "累垮了还跑得动：{}", v.g.me.pace);
    v.go(&Input::default(), 3.5);
    assert!(!v.g.me.spent && v.g.me.breath > 0.99);
}
#[test]
fn no_sticking_indoors() {
    // 屋里挨着墙走，不会一下子爬到墙上去；要爬得按空格
    let mut v = built(6.0, "stone() anchor() translate([-2, -4, 3]) cube([4, 3.8, 0.3]);");
    v.go(&fwd(), 1.5);
    assert!(!v.g.me.climb && v.g.me.grounded);
    v.go(&Input { jump: true, ..fwd() }, 0.1);
    assert!(v.g.me.climb);
}
#[test]
fn a_low_wall_is_no_climb() {
    // 齐腰的矮墙：走过去只是挡住，按住空格翻过去
    let mut v = yard(1.0);
    v.go(&fwd(), 1.5);
    assert!(!v.g.me.climb && v.g.me.grounded);
    v.go(&Input { jump: true, ..fwd() }, 1.2);
    v.go(&Input::default(), 0.4);
    assert!(v.g.me.pos.z < v.at.z + 0.6, "没翻过矮墙：{:?}", v.g.me.pos - v.at);
}
