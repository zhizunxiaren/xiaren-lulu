//! 多帧合成抗锯齿：走动时闪得少，动得快的东西和粒子不留影子。
use engine::base::math::*;
use engine::view::render::{all, instance, shot_format, Extra, FxInst, Light, Renderer, View};
use lulu::game::{Game, Goal, Input};

const W: u32 = 240;
const H: u32 = 135;
/// 海岛上一片草地、石塔和远山
fn scene() -> (Game, Vec<Light>, View) {
    let mut g = Game::new(false);
    g.save_path = std::env::temp_dir().join(format!("lulu-steady-{}", std::process::id())).to_string_lossy().into();
    g.begin(Goal::New);
    g.update(&Input::default(), 0.02);
    let at = vec3(0.0, 0.0, -58.0);
    g.sim.arrive(at);
    let eye = at + Vec3::Y * (g.sim.ground(at.x, at.z) + 1.7);
    let dir = vec3(40.0, -5.0, -32.0).normalize();
    (g, vec![], View { eye, dir, fov: 60.0, hour: 10.0, time: 0.0 })
}
fn renderer(steady: bool) -> Renderer {
    let mut r = Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
    (r.steady, r.every) = (steady, 0);
    r
}
/// 走到第 f 帧时的镜头
fn walk(v: &View, f: usize) -> View {
    let ahead = vec3(v.dir.x, 0.0, v.dir.z).normalize();
    View { eye: v.eye + ahead * 0.03 * f as f32, time: f as f32 / 144.0, ..*v }
}
/// 和每个像素取十六点的画面比，差多少本身不要紧，差的多少一帧帧变来变去就是闪
#[test]
fn walking_does_not_flicker() {
    let (g, l, v) = scene();
    let (from, to) = (14, 19);
    let mut exact = renderer(false);
    let truth: Vec<Vec<f32>> = (from..to)
        .map(|f| {
            let v = walk(&v, f);
            let right = v.dir.cross(Vec3::Y).normalize();
            let up = right.cross(v.dir);
            let one = 2.0 * 30f32.to_radians().tan() / H as f32;
            let mut sum = vec![0.0; (W * H) as usize];
            for j in 0..16 {
                let d = vec2((j % 4) as f32, (j / 4) as f32) / 4.0 - 0.375;
                let v = View { dir: (v.dir + (right * d.x + up * d.y) * one).normalize(), ..v };
                let s = exact.shot(&g.sim, &v, &l, &[], W, H);
                sum.iter_mut().zip(s.chunks(4)).for_each(|(a, b)| *a += b[1] as f32 / 16.0);
            }
            sum
        })
        .collect();
    let flicker = |steady: bool| {
        let mut r = renderer(steady);
        let mut old: Vec<f32> = vec![];
        let (mut sum, mut n) = (0.0, 0);
        for f in if steady { 0 } else { from }..to {
            let s = r.shot(&g.sim, &walk(&v, f), &l, &[], W, H);
            if f < from {
                continue;
            }
            let off: Vec<f32> = s.chunks(4).zip(&truth[f - from]).map(|(a, b)| a[1] as f32 - b).collect();
            sum += old.iter().zip(&off).map(|(a, b)| (a - b).powi(2)).sum::<f32>();
            n += old.len();
            old = off;
        }
        (sum / n as f32).sqrt()
    };
    let (one, many) = (flicker(false), flicker(true));
    println!("走动时一帧到一帧的闪动：单帧 {one:.2}，多帧 {many:.2}");
    assert!(many < one * 0.65, "合成以后还是闪：{many} 比 {one}");
}
/// 画面上两张图差得明显的像素有多少
fn apart(a: &[u8], b: &[u8]) -> usize {
    a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| (0..3).any(|k| a[k].abs_diff(b[k]) > 24)).count()
}
/// 一个红盒子飞快地横穿画面，后面不拖红影；火星灭了，下一帧就一点不剩
#[test]
fn nothing_leaves_a_trail() {
    let (g, l, v) = scene();
    let (mut with, mut without) = (renderer(true), renderer(true));
    let right = v.dir.cross(Vec3::Y).normalize();
    let spark = FxInst { ps: (v.eye + v.dir * 3.0).extend(0.12).to_array(), c: [9.0, 5.0, 1.0, 1.0], k: [3.0, 0.0, 0.0, 0.0], vel: [0.0; 4] };
    let mut worst = 0;
    for f in 0..30 {
        let at = v.eye + v.dir * 4.0 + right * (f as f32 * 0.16 - 2.4);
        with.extra = vec![Extra { kind: 0, pos: at, rot: Quat::IDENTITY, size: Vec3::splat(0.12), color: [0.9, 0.05, 0.05], look: 11, glow: 0.0, t: 20.0, wet: 0.0, char: 0.0, taper: 2.0 }];
        let lit: &[FxInst] = if f % 4 == 0 { &[spark] } else { &[] };
        let (a, b) = (with.shot(&g.sim, &v, &l, lit, W, H), without.shot(&g.sim, &v, &l, &[], W, H));
        if f == 16 {
            assert!(apart(&a, &b) > 10, "火星没画出来");
        }
        if f > 12 && f % 4 != 0 {
            // 数盒子左边、已经走过的地方。地上有它的影子，只看草地以上
            let edge = W as f32 / 2.0 + ((at - v.eye).dot(right) - 0.30) / 4.0 / 30f32.to_radians().tan() * H as f32 / 2.0;
            let left = |d: &[u8]| -> Vec<u8> {
                d.chunks((W * 4) as usize).take(H as usize * 52 / 100).flat_map(|row| row[..(edge as usize * 4).min((W * 4) as usize)].to_vec()).collect()
            };
            let red = left(&a).chunks(4).zip(left(&b).chunks(4)).filter(|(a, b)| a[0] as i32 - a[1] as i32 > b[0] as i32 - b[1] as i32 + 24).count();
            worst = worst.max(red);
        }
    }
    println!("盒子走过以后最多留下 {worst} 个发红的像素");
    // 不管走没走开都接着叠的话，这里是 47
    assert!(worst <= 10, "拖着影子：{worst} 个像素");
}
/// 关掉再开、换大小，都照常画；单帧时和从没开过一模一样
#[test]
fn it_can_be_switched_off() {
    let (g, l, v) = scene();
    let (mut a, mut b) = (renderer(false), renderer(true));
    let plain = a.shot(&g.sim, &v, &l, &[], W, H);
    b.shot(&g.sim, &v, &l, &[], W, H);
    b.shot(&g.sim, &v, &l, &[], W / 2, H / 2);
    b.steady = false;
    assert_eq!(apart(&b.shot(&g.sim, &v, &l, &[], W, H), &plain), 0);
    b.steady = true;
    let (one, two) = (b.shot(&g.sim, &v, &l, &[], W, H), b.shot(&g.sim, &v, &l, &[], W, H));
    assert!(apart(&one, &two) < (W * H) as usize / 20);
}
/// 换内部分辨率时在后台备画布：备好以前照旧的大小画，备好以后和当场换的一样；换来换去也停在最后要的那个大小上
#[test]
fn changing_detail_does_not_wait() {
    let (g, l, v) = scene();
    let mut now = renderer(false);
    let mut later = renderer(false);
    later.smooth = true;
    let shot = |r: &mut Renderer, scale: f32| {
        r.scale = scale;
        // 几档分辨率的效果不一样多，这里只比大小
        r.tier = Some(2);
        r.shot(&g.sim, &v, &l, &[], W, H)
    };
    let (full, half) = (shot(&mut now, 1.0), shot(&mut now, 0.6));
    assert!(apart(&full, &half) > 100, "两档分不开，比不出来");
    // 头一帧没有旧的可用，当场备
    assert_eq!(shot(&mut later, 1.0), full);
    for to in [0.8, 0.6] {
        shot(&mut later, to);
    }
    let mut seen = vec![];
    for _ in 0..200 {
        seen.push(shot(&mut later, 0.6));
        if *seen.last().unwrap() == half {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(*seen.last().unwrap() == half, "一直没换上");
    // 关着的时候当场就换
    later.smooth = false;
    assert_eq!(shot(&mut later, 1.0), full);
}
/// 窗口的颜色常是蓝在前，拍出来的照片也得和离屏拍的一个样
#[test]
fn a_picture_looks_the_same_from_any_window() {
    let (g, l, v) = scene();
    let take = |f| {
        let mut r = Renderer::new(None, &instance(None, all()), Some(f)).unwrap();
        r.aside(&g.sim, &v, &l, &[], W, H).unwrap()
    };
    let a = take(shot_format());
    assert!(a.iter().any(|x| (30..220).contains(x)));
    for f in [wgpu::TextureFormat::Bgra8Unorm, wgpu::TextureFormat::Rgb10a2Unorm] {
        let far = take(f).iter().zip(&a).filter(|(x, y)| x.abs_diff(**y) > 2).count();
        assert!(far * 500 < a.len(), "{f:?} 有 {far} 处不一样");
    }
}
