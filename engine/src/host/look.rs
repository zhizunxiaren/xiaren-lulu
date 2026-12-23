//! 把鼠标报来的移动变成镜头转角。
//! 普通鼠标报相对位移；远程桌面、虚拟机、数位板报的是 0 到 65535 的绝对位置，要自己求差。
use glam::*;

#[derive(Default)]
pub struct Mouse {
    /// 上一个绝对位置
    last: Option<Vec2>,
    /// 连续像绝对位置（或像相对位移）的次数
    far: u32,
    near: u32,
    absolute: bool,
}
impl Mouse {
    /// 返回这次移动的像素数；screen 是屏幕大小
    pub fn moved(&mut self, d: Vec2, screen: Vec2) -> Vec2 {
        if d.abs().max_element() >= 500.0 {
            self.far += 1;
            self.near = 0;
            self.absolute |= self.far >= 3;
        } else {
            self.near += 1;
            self.far = 0;
            self.absolute &= self.near < 30;
        }
        if !self.absolute {
            self.last = (self.far > 0).then_some(d);
            return if self.far > 0 { Vec2::ZERO } else { d };
        }
        let step = self.last.map_or(Vec2::ZERO, |l| (d - l) / 65535.0 * screen);
        self.last = Some(d);
        // 指针被系统挪回去时会跳一大下，不算转头
        if step.length() > screen.y * 0.3 { Vec2::ZERO } else { step }
    }
    /// 绝对位置顶到屏幕边就再也报不出移动，这时朝那边匀速转。返回每秒像素数
    pub fn edge(&self) -> Vec2 {
        let Some(p) = self.last.filter(|_| self.absolute) else { return Vec2::ZERO };
        let side = |v: f32| if v < 700.0 { -1.0 } else if v > 64835.0 { 1.0 } else { 0.0 };
        vec2(side(p.x), side(p.y)) * vec2(900.0, 450.0)
    }
    /// 重新抓住鼠标时从新位置算起
    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Vec2 = vec2(1920.0, 1080.0);
    #[test]
    fn relative_mouse_passes_through() {
        let mut m = Mouse::default();
        assert_eq!(m.moved(vec2(12.0, -3.0), S), vec2(12.0, -3.0));
        // 偶尔一次离谱的跳变不能把镜头甩出去
        assert_eq!(m.moved(vec2(9000.0, 0.0), S), Vec2::ZERO);
        assert_eq!(m.moved(vec2(5.0, 1.0), S), vec2(5.0, 1.0));
    }
    #[test]
    fn absolute_pointer_turns_too() {
        let mut m = Mouse::default();
        let mut sum = Vec2::ZERO;
        for k in 0..60 {
            sum += m.moved(vec2(30000.0 + k as f32 * 100.0, 32000.0), S);
        }
        assert!((sum.x - 57.0 * 100.0 / 65535.0 * 1920.0).abs() < 4.0 && sum.y == 0.0, "{sum}");
        assert_eq!(m.edge(), Vec2::ZERO);
        // 顶到右边以后继续向右转，移回来就停
        m.moved(vec2(65535.0, 32000.0), S);
        assert!(m.edge().x > 0.0 && m.edge().y == 0.0);
        m.moved(vec2(60000.0, 32000.0), S);
        assert_eq!(m.edge(), Vec2::ZERO);
    }
}
