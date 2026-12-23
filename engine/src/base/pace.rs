//! 世界每秒走 60 步，屏幕每秒刷新的次数和它不一样。
//! `Pace` 把忽长忽短的帧间隔理平；`Glide` 让画面走在两步之间，不跟着一顿一顿。
//! 两者都只影响画面和手感，不进存档，不改变世界怎么走。
use super::math::*;

/// 超过这么久就是真的卡住了，照实交出去
const HITCH: f32 = 0.05;
/// 这么多步没动过，再动时算重新起步
const IDLE: u64 = 8;

/// 帧间隔的节拍器。屏幕按固定的节拍换画面，量到的间隔却会抖；
/// 交出去的间隔对准节拍，差掉的那一点慢慢补上，总时间不变
#[derive(Default)]
pub struct Pace {
    past: std::collections::VecDeque<f32>,
    /// 量到了但还没交出去的时间
    owed: f32,
}
impl Pace {
    /// 量到的秒数进，用来推进镜头和世界的秒数出。不等下一帧，按键不会因此变慢
    pub fn step(&mut self, raw: f32) -> f32 {
        if raw > HITCH {
            *self = Pace::default();
            return raw;
        }
        self.past.push_back(raw);
        if self.past.len() > 15 {
            self.past.pop_front();
        }
        self.owed += raw;
        let mut v: Vec<f32> = self.past.iter().copied().collect();
        v.sort_by(f32::total_cmp);
        let beat = v[v.len() / 2];
        // 节拍换了（换显示器、画质变化），从头数
        if self.past.len() < 8 || (self.owed - beat).abs() > beat * 1.5 && (raw - beat).abs() > beat * 0.3 && v[v.len() / 4] < beat * 0.7 {
            let dt = self.owed.max(raw * 0.5);
            self.owed -= dt;
            return dt;
        }
        let n = (self.owed / beat).round().max(1.0);
        let left = self.owed - n * beat;
        let dt = n * beat + (left * 0.1).clamp(-beat * 0.1, beat * 0.1);
        self.owed -= dt;
        dt
    }
}

/// 每隔几步才换一次位置的东西，画的时候走在新旧位置之间
#[derive(Clone, Copy)]
pub struct Glide {
    from: (Vec3, f32),
    to: (Vec3, f32),
    /// 从哪一步开始走向 `to`，走几步
    at: u64,
    span: f32,
}
impl Glide {
    pub fn new(pos: Vec3, yaw: f32) -> Glide {
        Glide { from: (pos, yaw), to: (pos, yaw), at: 0, span: 1.0 }
    }
    /// 现在是第 tick 步、又过了 blend 步，它在 pos，朝着 yaw；返回画在哪、朝哪
    pub fn see(&mut self, tick: u64, blend: f32, pos: Vec3, yaw: f32) -> (Vec3, f32) {
        if (pos, yaw) != self.to {
            let gap = tick.saturating_sub(self.at).max(1);
            let here = self.place(tick, 0.0);
            // 一步迈出去太远的是被搬走的，不从半路划过去
            let far = pos.distance(self.to.0) > 1.0 * gap.min(IDLE) as f32;
            self.from = if far || tick < self.at { (pos, yaw) } else { here };
            self.span = if gap <= IDLE { gap as f32 } else { 1.0 };
            (self.to, self.at) = ((pos, yaw), tick);
        }
        self.place(tick, blend)
    }
    fn place(&self, tick: u64, blend: f32) -> (Vec3, f32) {
        // blend 是 1 时，画的就是刚走到的位置
        let k = ((tick.saturating_sub(self.at) as f32 + blend) / self.span).min(1.0);
        if k >= 1.0 {
            return self.to;
        }
        let turn = (self.to.1 - self.from.1 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        (self.from.0.lerp(self.to.0, k), self.from.1 + turn * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 间隔的平均抖动：相邻两个差多少
    fn shake(v: &[f32]) -> f32 {
        v.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f32>() / (v.len() - 1) as f32
    }
    #[test]
    fn steady_beat_keeps_total_time() {
        let mut rng = Rng::new(7);
        let mut p = Pace::default();
        // 144 赫兹，量到的时刻有两毫秒以内的早晚，偶尔漏掉一拍
        let (mut beat, mut was, mut raw) = (0.0f32, 0.0f32, vec![]);
        for _ in 0..3000 {
            beat += if rng.f() < 0.03 { 2.0 } else { 1.0 } / 144.0;
            let now = beat + rng.r(0.0, 0.002);
            raw.push(now - was);
            was = now;
        }
        let out: Vec<f32> = raw.iter().map(|r| p.step(*r)).collect();
        assert!((out.iter().sum::<f32>() - was).abs() < 0.01, "时间对不上");
        let one = |v: &[f32]| v.iter().copied().filter(|x| *x < 0.0095).collect::<Vec<_>>();
        assert!(shake(&one(&out[20..])) < shake(&one(&raw[20..])) * 0.25, "还是忽长忽短");
        assert!(out.iter().all(|x| *x > 0.002));
    }
    #[test]
    fn hitches_and_new_beats_pass_through() {
        let mut p = Pace::default();
        (0..50).for_each(|_| assert!(p.step(0.007) < 0.008));
        assert_eq!(p.step(0.2), 0.2);
        for beat in [0.0167, 0.007, 0.0333, 0.0042] {
            let sum: f32 = (0..200).map(|_| p.step(beat)).sum();
            assert!((sum - beat * 200.0).abs() < beat * 2.0, "{beat} 走成了 {}", sum / 200.0);
            assert!((p.step(beat) - beat).abs() < beat * 0.02);
        }
    }
    #[test]
    fn glides_evenly_but_never_across_a_jump() {
        // 每 3 步才走一次的动物，按 144 帧画
        for every in [1u64, 3] {
            let (mut g, mut was, mut gaps) = (Glide::new(Vec3::ZERO, 0.0), 0.0, vec![]);
            for f in 0..600 {
                let t = f as f64 * 60.0 / 144.0;
                let (tick, blend) = (t as u64 + 10, t.fract() as f32);
                let x = (tick / every * every) as f32 * 0.05;
                let p = g.see(tick, blend, vec3(x, 0.0, 0.0), 0.0).0.x;
                if f > 60 {
                    gaps.push(p - was);
                }
                was = p;
            }
            let even = 0.05 * 60.0 / 144.0;
            assert!(gaps.iter().all(|d| (d - even).abs() < even * 0.05), "{every}：{gaps:?}");
            let far = vec3(500.0, 0.0, 0.0);
            assert_eq!(g.see(5000, 0.1, far, 1.0), (far, 1.0));
        }
    }
}
