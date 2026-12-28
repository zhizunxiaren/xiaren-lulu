//! 天光、镜头和阴影的取景：每帧算一次，后面的步骤都照着它来。
use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Globals {
    pub vp: Mat4,
    pub ivp: Mat4,
    pub svp: Mat4,
    pub cam: Vec4,
    pub sun: Vec4,
    pub sunc: Vec4,
    pub amb: Vec4,
    pub screen: Vec4,
    pub right: Vec4,
    /// 镜头的上方；w 是眼前发黑几成
    pub up: Vec4,
    /// 云量、雨量、地面湿度、闪光
    pub env: Vec4,
    /// 风、是不是海岛
    pub wind: Vec4,
    /// 地表窗口左上角的坐标（米），和它在循环缓冲里的位置（格）
    pub org: Vec4,
    pub lp: [Vec4; 16],
    pub lc: [Vec4; 16],
    /// 大范围的粗阴影
    pub svp2: Mat4,
    /// 清晨的程度、太阳有多低、低处薄雾、画质档
    pub mood: Vec4,
    /// 天顶颜色、光柱强度
    pub zen: Vec4,
    /// 地平线颜色、饱和度
    pub hor: Vec4,
    /// 调色、曝光
    pub grade: Vec4,
    /// 天上有什么：一朵朵的云、高空的细云、压得低的一层、天边烧着的红光，各几成
    pub loft: Vec4,
    /// 草木发黄的地方：中心，黄到多远、多远以外不黄
    pub fall: Vec4,
    /// 多帧合成用的，见 steady.rs
    pub was: Mat4,
    pub old: Mat4,
    pub still: Vec4,
    /// 镜头周围的风，见 breeze.rs
    pub gale: Vec4,
    pub roll: Vec4,
    pub gust: [Vec4; 64],
}
/// 一个时刻的天光。画面的气氛全在这张表里调
struct Mood {
    sun: Vec3,
    amb: Vec3,
    zen: Vec3,
    hor: Vec3,
    tint: Vec3,
    sat: f32,
    mist: f32,
}
impl Mood {
    const NOON: Mood = Mood {
        sun: vec3(1.0, 0.93, 0.80),
        amb: vec3(0.36, 0.49, 0.72),
        zen: vec3(0.075, 0.25, 0.66),
        hor: vec3(0.50, 0.74, 0.92),
        tint: vec3(1.0, 1.0, 1.0),
        sat: 1.16,
        mist: 0.0,
    };
    const DAWN: Mood = Mood {
        sun: vec3(1.0, 0.66, 0.47),
        amb: vec3(0.37, 0.43, 0.62),
        zen: vec3(0.20, 0.34, 0.62),
        hor: vec3(1.0, 0.72, 0.62),
        tint: vec3(1.01, 0.99, 1.03),
        sat: 1.08,
        mist: 1.0,
    };
    const DUSK: Mood = Mood {
        sun: vec3(1.18, 0.52, 0.19),
        amb: vec3(0.35, 0.30, 0.45),
        zen: vec3(0.13, 0.16, 0.43),
        hor: vec3(1.15, 0.50, 0.21),
        tint: vec3(1.05, 0.98, 0.94),
        sat: 1.18,
        mist: 0.18,
    };
    const NIGHT: Mood = Mood {
        sun: vec3(0.17, 0.25, 0.44),
        amb: vec3(0.060, 0.092, 0.175),
        zen: vec3(0.006, 0.012, 0.036),
        hor: vec3(0.030, 0.050, 0.105),
        tint: vec3(0.95, 1.0, 1.07),
        sat: 1.02,
        mist: 0.25,
    };
    fn mix(&self, b: &Mood, k: f32) -> Mood {
        let f = |a: f32, b: f32| a + (b - a) * k;
        Mood {
            sun: self.sun.lerp(b.sun, k),
            amb: self.amb.lerp(b.amb, k),
            zen: self.zen.lerp(b.zen, k),
            hor: self.hor.lerp(b.hor, k),
            tint: self.tint.lerp(b.tint, k),
            sat: f(self.sat, b.sat),
            mist: f(self.mist, b.mist),
        }
    }
}
impl Mood {
    /// 同一个时刻，不同的地方：桦溪的光像隔着黄叶子，雪山的光又薄又冷，沙漠上空蒙着沙尘，沼泽的光发灰发绿。early 是清晨的程度
    fn at(self, [autumn, snow, desert, marsh]: [f32; 4], early: f32) -> Mood {
        let warm = Mood {
            sun: self.sun * vec3(1.12, 0.93, 0.68),
            amb: self.amb * vec3(1.26, 1.00, 0.74),
            zen: self.zen.lerp(vec3(0.26, 0.42, 0.60), 0.50),
            hor: self.hor.lerp(vec3(1.06, 0.80, 0.46), 0.72),
            tint: self.tint * vec3(1.05, 0.995, 0.91),
            sat: self.sat + 0.02,
            mist: self.mist + 0.34 + 0.5 * early,
        };
        let cold = Mood {
            sun: self.sun * vec3(0.60, 0.69, 0.82),
            amb: self.amb * vec3(0.80, 0.94, 1.10),
            zen: self.zen * vec3(0.75, 0.80, 0.86),
            hor: self.hor.lerp(vec3(0.74, 0.90, 1.02), 0.75),
            tint: self.tint * vec3(0.94, 1.0, 1.06),
            sat: self.sat - 0.20,
            mist: self.mist + 0.42,
        };
        let dusty = Mood {
            sun: self.sun * vec3(0.92, 0.80, 0.62),
            amb: self.amb * vec3(1.08, 0.92, 0.76),
            zen: self.zen.lerp(vec3(0.58, 0.46, 0.38), 0.60),
            hor: self.hor.lerp(vec3(1.08, 0.62, 0.34), 0.85),
            tint: self.tint * vec3(1.05, 0.985, 0.92),
            sat: self.sat + 0.02,
            mist: self.mist + 0.40,
        };
        let murky = Mood {
            sun: self.sun * vec3(0.46, 0.50, 0.38),
            amb: self.amb * vec3(0.80, 0.90, 0.74),
            zen: self.zen.lerp(vec3(0.26, 0.34, 0.25), 0.88),
            hor: self.hor.lerp(vec3(0.46, 0.55, 0.36), 0.90),
            tint: self.tint * vec3(0.97, 1.03, 0.92),
            sat: self.sat - 0.12,
            mist: self.mist + 1.10 + 0.5 * early,
        };
        self.mix(&warm, autumn).mix(&cold, snow).mix(&dusty, desert).mix(&murky, marsh)
    }
    /// 火山灰遮着的天：太阳发红发暗，天边一层棕红
    fn ashen(self, k: f32) -> Mood {
        let smoky = Mood {
            sun: self.sun * vec3(1.15, 0.78, 0.56),
            amb: self.amb * vec3(2.30, 1.55, 1.25),
            zen: self.zen.lerp(vec3(0.115, 0.085, 0.085), 0.92),
            hor: self.hor.lerp(vec3(0.62, 0.21, 0.10), 0.88),
            tint: self.tint * vec3(1.06, 0.97, 0.94),
            sat: self.sat - 0.04,
            mist: self.mist + 0.30,
        };
        self.mix(&smoky, k)
    }
    /// 这个地方的夜里：灰湾的夜色，照这个地方白天和灰湾差多少来偏，雾也留着；火山的天边是暗红的
    fn dark(air: [f32; 4], ash: f32) -> Mood {
        let (n, here) = (Mood::NIGHT, Mood::NOON.at(air, 0.0).ashen(ash));
        let lean = |a: Vec3, b: Vec3, k: f32| Vec3::ONE.lerp((a / b).clamp(Vec3::splat(0.25), Vec3::splat(2.6)), k);
        // 只偏颜色，不比灰湾的夜里更黑，看得清路
        let even = |c: Vec3| c / c.dot(vec3(0.3, 0.5, 0.2)).min(1.0);
        let glow = vec3(0.095, 0.022, 0.012) * ash;
        Mood {
            zen: n.zen * lean(here.zen, Mood::NOON.zen, 0.8),
            hor: n.hor * lean(here.hor, Mood::NOON.hor, 0.8) * (1.0 + 0.9 * air[3]) + glow,
            amb: n.amb * even(lean(here.amb, Mood::NOON.amb, 1.0)),
            sun: n.sun * even(lean(here.sun, Mood::NOON.sun, 0.7)),
            tint: n.tint * here.tint,
            mist: n.mist + 0.8 * here.mist,
            ..n
        }
    }
}
/// 天上有什么，和 Globals::loft 同一个次序。灰湾是一朵朵的白云，桦溪少一些、上面有细云，
/// 雪山只有风拉长的细云，沙漠几乎没有云，沼泽和火山顶上压着一层
fn loft([autumn, snow, desert, marsh]: [f32; 4], ash: f32) -> Vec4 {
    let mut k = vec4(1.0, 0.0, 0.0, 0.0);
    for (w, to) in [(autumn, vec4(0.45, 0.75, 0.0, 0.0)), (snow, vec4(0.0, 1.0, 0.0, 0.0)), (desert, vec4(0.0, 0.30, 0.0, 0.0)), (marsh, vec4(0.0, 0.0, 0.85, 0.0)), (ash, vec4(0.0, 0.0, 1.0, 1.0))] {
        k = k.lerp(to, w);
    }
    k
}
/// 粗阴影盖住镜头周围多远（米）
const WIDE: f32 = 115.0;
/// 近处阴影图盖住的半宽（米）
const NEAR: f32 = 27.0;

/// 这一帧从哪里看、光从哪里来
pub(super) struct Frame {
    pub tier: u8,
    pub eye: Vec3,
    /// 一米远处的一米占多少像素
    zoom: f32,
    fwd: Vec3,
    /// 视锥的四个侧面，法线朝里
    planes: [Vec3; 4],
    pub sun: Vec3,
    /// 近处阴影对准的地面点
    near: Vec3,
    /// 近处阴影和粗阴影的投影
    svp: Mat4,
    svp2: Mat4,
    /// 光柱强度，太弱就不画
    pub shaft: f32,
    /// 地表窗口的角（米）
    pub org: Vec2,
}
impl Frame {
    /// 球在不在画面里
    pub fn sees(&self, p: Vec3, r: f32) -> bool {
        self.planes.iter().all(|n| n.dot(p - self.eye) > -r) && self.fwd.dot(p - self.eye) > -r
    }
    /// 这个部件在镜头和 who 之间，会挡住 who。half 是半边长
    pub fn hides(&self, at: Vec3, turn: Quat, half: Vec3, who: Vec3) -> bool {
        let (d, v) = (who - self.eye, at - self.eye);
        let k = v.dot(d) / d.length_squared().max(0.01);
        if k < 1.0 && (v - d * k.max(0.0)).length() < half.length() + 1.0 {
            return true;
        }
        // 长板子的中心可能在人的另一边：看视线穿不穿过它，四周放宽半个身位
        let inv = turn.inverse();
        let (o, l, h) = (inv * -v, inv * d * 0.97 + Vec3::splat(1e-5), half + Vec3::splat(0.5));
        let (a, b) = ((-h - o) / l, (h - o) / l);
        a.min(b).max_element().max(0.0) <= a.max(b).min_element().min(1.0)
    }
    /// 太远太小、在画面里不到一个像素的不画
    pub fn shows(&self, p: Vec3, r: f32) -> bool {
        r > p.distance(self.eye) * 0.0011 && self.sees(p, r)
    }
    /// 这么大的东西用哪种形状画
    pub fn shape(&self, kind: usize, p: Vec3, r: f32) -> usize {
        let px = r * self.zoom / p.distance(self.eye).max(0.1);
        if kind != 2 || px > 60.0 { kind } else if px > 20.0 { 3 } else { 4 }
    }
    /// 会不会往近处的阴影图里投影子
    pub fn casts(&self, p: Vec3, r: f32) -> bool {
        let q = self.svp.transform_point3(p);
        q.x.abs().max(q.y.abs()) < 1.0 + r / NEAR && (p - self.near).dot(self.sun) > -60.0
    }
    /// 会不会往粗阴影图里投影子
    pub fn broad(&self, p: Vec3, r: f32) -> bool {
        let q = self.svp2.transform_point3(p);
        self.tier > 0 && r > 0.25 && q.x.abs().max(q.y.abs()) < 1.0 + r / WIDE
    }
}
/// 镜头的投影，用双精度算：两帧之间差得很小，单精度会抖
pub(super) fn lens(view: &View, aspect: f32) -> DMat4 {
    let fwd = view.dir.normalize();
    let right = fwd.cross(Vec3::Y).normalize();
    let (r, u, f, e) = (right.as_dvec3(), right.cross(fwd).as_dvec3(), fwd.as_dvec3(), view.eye.as_dvec3());
    let look = DMat4::from_cols(
        dvec4(r.x, u.x, -f.x, 0.0),
        dvec4(r.y, u.y, -f.y, 0.0),
        dvec4(r.z, u.z, -f.z, 0.0),
        dvec4(-r.dot(e), -u.dot(e), f.dot(e), 1.0),
    );
    proj::perspective(view.fov.to_radians(), aspect, 0.05, FAR).as_dmat4() * look
}
/// 算出这一帧的取景和传给着色器的全局量
pub(super) fn frame(sim: &Sim, view: &View, lights: &[Light], tier: u8, (air, scorch, fall): ([f32; 4], f32, Vec4), step: &Step, w: u32, h: u32) -> (Frame, Globals) {
    let fwd = view.dir.normalize();
    let right = fwd.cross(Vec3::Y).normalize();
    let cup = right.cross(fwd);
    let vp = step.vp.as_mat4();
    let a = (view.hour - 6.0) / 12.0 * std::f32::consts::PI;
    let raw = vec3(a.cos() * 0.8, a.sin(), 0.45).normalize();
    let night = (1.0 - (raw.y + 0.06) / 0.16).clamp(0.0, 1.0);
    let moon = vec3(-0.45, 0.62, 0.40).normalize();
    let sun = if night > 0.5 { moon } else { vec3(raw.x, raw.y.max(0.06), raw.z).normalize() };
    let low = (1.0 - (raw.y - 0.05) / 0.55).clamp(0.0, 1.0);
    let dawn = if view.hour < 12.0 { 1.0 } else { 0.0 };
    let day = Mood::NOON.mix(if dawn > 0.5 { &Mood::DAWN } else { &Mood::DUSK }, low * low * (3.0 - 2.0 * low));
    let day = day.at(air, low * dawn).ashen(scorch);
    let dark = Mood::dark(air, scorch);
    let mood = day.mix(&dark, night);
    // 日月交替时直射光先暗下去再亮起来，影子换方向才不显眼
    let sc = if night > 0.5 { dark.sun * ((night - 0.5) * 2.0) } else { day.sun * (1.0 - night * 2.0) };
    // 云遮住太阳，光变散变暗；闪电一瞬间照亮一切
    let (cloud, rain) = (sim.sky.cloud, sim.field.rain);
    let sc = sc * (1.0 - 0.9 * cloud);
    let amb = mood.amb;
    let grey = Vec3::splat(amb.dot(vec3(0.3, 0.5, 0.2))) * vec3(0.90, 1.0, 1.12) * (1.0 - 0.18 * rain * (1.0 - night)) * (1.0 + 1.9 * night); // 阴天的夜里没有月光，天光要亮一些，不然看不清路
    let amb = amb.lerp(grey, cloud * 0.85) + vec3(0.8, 0.88, 1.0) * sim.sky.flash * 0.9;
    // 对着太阳看时才有光柱
    let shaft = if tier > 1 { fwd.dot(sun).max(0.0) * (0.10 + 0.50 * low) * (1.0 - cloud) * (1.0 - night).max(0.25) } else { 0.0 };
    let sea = if sim.sea { 1.0 } else { 0.0 };
    let c = view.eye + vec3(fwd.x, 0.0, fwd.z).normalize_or_zero() * 14.0;
    let c = vec3(c.x, 0.0, c.z);
    let su = if sun.y > 0.98 { Vec3::X } else { Vec3::Y };
    let sv = look_to_mat4(c + sun * 60.0, -sun, su);
    // 按纹素对齐，移动时阴影边缘不闪
    let o = sv.transform_point3(Vec3::ZERO);
    let tx = 2.0 * NEAR / 2048.0;
    let snap = Mat4::from_translation(vec3((o.x / tx).round() * tx - o.x, (o.y / tx).round() * tx - o.y, 0.0));
    let svp = proj::orthographic(-NEAR, NEAR, -NEAR, NEAR, 1.0, 130.0) * snap * sv;
    // 粗阴影：山坡、树林和房子的长影子
    let c2 = vec3(view.eye.x + fwd.x * 45.0, 0.0, view.eye.z + fwd.z * 45.0);
    let sv2 = look_to_mat4(c2 + sun * 220.0, -sun, su);
    let o = sv2.transform_point3(Vec3::ZERO);
    let tx = 2.0 * WIDE / 2048.0;
    let snap = Mat4::from_translation(vec3((o.x / tx).round() * tx - o.x, (o.y / tx).round() * tx - o.y, 0.0));
    let svp2 = proj::orthographic(-WIDE, WIDE, -WIDE, WIDE, 1.0, 440.0) * snap * sv2;
    let mut g = Globals {
        svp2,
        mood: vec4(dawn, low, mood.mist * (1.0 - 0.6 * cloud), tier as f32),
        zen: mood.zen.extend(shaft),
        hor: mood.hor.extend(mood.sat * (1.0 - 0.16 * cloud)),
        grade: mood.tint.lerp(vec3(0.97, 1.0, 1.04), cloud).extend(1.0),
        loft: loft(air, scorch),
        fall,
        vp,
        ivp: vp.inverse(),
        was: step.was.as_mat4(),
        old: step.old.as_mat4(),
        still: step.still,
        svp,
        cam: view.eye.extend(view.time),
        sun: sun.extend(3.3),
        sunc: sc.extend(night),
        amb: amb.extend(lights.len().min(16) as f32),
        screen: vec4(w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32),
        right: right.extend(0.0),
        up: cup.extend(0.0),
        env: vec4(cloud, sim.field.rain, sim.field.soak, sim.sky.flash),
        wind: vec4(sim.field.wind.x, sim.field.wind.y, sea, sim.wild_spot(vec2(view.eye.x, view.eye.z)).zone[3]),
        org: vec4(
            sim.field.at.0 as f32 * CELL,
            sim.field.at.1 as f32 * CELL,
            sim.field.at.0.rem_euclid(N as i32) as f32,
            sim.field.at.1.rem_euclid(N as i32) as f32,
        ),
        lp: [Vec4::ZERO; 16],
        lc: [Vec4::ZERO; 16],
        gale: vec4(0.0, 0.0, 1.0, 0.0),
        roll: Vec4::ZERO,
        gust: [Vec4::ZERO; 64],
    };
    for (i, l) in lights.iter().take(16).enumerate() {
        g.lp[i] = l.p.extend(l.r);
        g.lc[i] = l.c.extend(0.0);
    }
    // 视锥的四个侧面，法线朝里
    let (tv, th) = ((view.fov.to_radians() / 2.0).tan(), (view.fov.to_radians() / 2.0).tan() * w as f32 / h as f32);
    let planes = [fwd * th + right, fwd * th - right, fwd * tv + cup, fwd * tv - cup].map(|n| n.normalize());
    let org = vec2(g.org.x, g.org.y);
    (Frame { tier, eye: view.eye, zoom: h as f32 / 2.0 / tv, fwd, planes, sun, near: c, svp, svp2, shaft, org }, g)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 灰湾、桦溪、白牙山、赤砂、雾沼、烬山：白天黑夜，任意两处的天色都差得出来，雾沼的雾最重
    #[test]
    fn six_places_have_six_skies() {
        let places = [("灰湾", [0.0; 4], 0.0), ("桦溪", [1.0, 0.0, 0.0, 0.0], 0.0), ("白牙山", [0.0, 1.0, 0.0, 0.0], 0.0), ("赤砂", [0.0, 0.0, 1.0, 0.0], 0.0), ("雾沼", [0.0, 0.0, 0.0, 1.0], 0.0), ("烬山", [0.0; 4], 1.0)];
        for (when, base, night) in [("中午", Mood::NOON, false), ("傍晚", Mood::DUSK, false), ("夜里", Mood::NOON, true)] {
            let skies: Vec<_> = places.iter().map(|(n, air, ash)| {
                let day = base.mix(&base, 0.0).at(*air, 0.0).ashen(*ash);
                (n, if night { Mood::dark(*air, *ash) } else { day }, loft(*air, *ash))
            }).collect();
            for (i, a) in skies.iter().enumerate() {
                for b in &skies[..i] {
                    // 颜色按占比比，明暗另算，再加上云的样子
                    let hue = |c: Vec3| c / c.element_sum();
                    let gap = hue(a.1.hor).distance(hue(b.1.hor)) + hue(a.1.zen).distance(hue(b.1.zen)) + 0.12 * a.2.distance(b.2);
                    assert!(gap > 0.12, "{when}的{}和{}太像：{gap:.2}", a.0, b.0);
                }
            }
            assert!(skies.iter().all(|s| s.1.mist <= skies[4].1.mist));
        }
    }
}
