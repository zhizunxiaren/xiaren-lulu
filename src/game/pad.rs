//! 手柄：哪个键做什么，照塞尔达的位置排；拿起手柄时，画面上写的键名换成手柄上印的字。
//! 打开页面时左摇杆推着光标走，右边的键点下去，下面的键退回去。
use engine::base::math::*;
use engine::host::pad::*;

use super::{Game, Input};

/// 手里这只手柄
#[derive(Default)]
pub(super) struct Hold {
    /// 最近用的是手柄，不是键盘鼠标
    pub on: bool,
    pub make: Make,
    /// 上一帧按着哪些
    was: u32,
}
/// 键上印的字：下、右、左、上，肩键，扳机，中间两个
fn label(m: Make, b: u32) -> &'static str {
    let k = b.trailing_zeros() as usize;
    if let 8..14 = k {
        return ["按下左摇杆", "按下右摇杆", "十字键上", "十字键下", "十字键左", "十字键右"][k - 8];
    }
    let k = if k > 8 { k - 6 } else { k };
    let all = match m {
        Make::Xbox => ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "菜单键", "视图键"],
        Make::Nintendo => ["B", "A", "Y", "X", "L", "R", "ZL", "ZR", "加号键", "减号键"],
        Make::Sony => ["叉", "圈", "方块", "三角", "L1", "R1", "L2", "R2", "OPTIONS", "SHARE"],
    };
    all[k]
}
/// 键盘上的动作在手柄上是哪个键。free：打开着页面；full：手里有东西
fn button(act: &str, free: bool, full: bool, far: bool) -> Option<u32> {
    Some(match act {
        // 隔空手打开着：右边的键抓和粘，左边的键拆，下面的键收起
        "use" if far => EAST,
        "take" if far => WEST,
        "reach" if far => SOUTH,
        "use" if free => EAST,
        "use" => WEST,
        "alt" => R1,
        "take" => EAST,
        "jump" => NORTH,
        "run" => SOUTH,
        "reach" => L1,
        "tie" => L3,
        "center" => L2,
        "stow" if full => LEFT,
        "stow" => DOWN,
        "bag" => UP,
        "notes" if free => WEST,
        "notes" => UP,
        "map" => SELECT,
        _ => return None,
    })
}
/// 画面上的一段话，照手柄的说法讲
pub(super) fn tell(m: Make, s: &str, free: bool, full: bool, far: bool) -> String {
    let mut s = s.to_string();
    for (a, b) in [("W A S D ", "左摇杆"), ("W A S D", "左摇杆"), ("WASD", "左摇杆"), ("移动鼠标", "推右摇杆"), ("滚轮", "十字键上下")] {
        s = s.replace(a, b);
    }
    let start = label(m, START);
    s = s.replace(" Esc", start).replace("Esc", start).replace("数字键", "十字键左右");
    super::keys::swap(&s, &|act, _| Some(label(m, button(act?, free, full, far)?).into()))
}
impl Game {
    /// 手柄这一帧要做的事加进 i。返回页面上的光标挪多少（像素），high 是窗口多高
    pub fn pad(&mut self, s: &State, i: &mut Input, high: f32, dt: f32) -> Vec2 {
        let f = self.feel.pad.clone();
        let (left, right) = (stick(s.left, f.dead[0], 1.0), stick(s.right, f.dead[1], f.curve));
        // 最近动的是哪一样，提示就照哪一样写
        if s.held != 0 || left != Vec2::ZERO || right != Vec2::ZERO {
            (self.pads.on, self.pads.make) = (true, s.make);
        }
        let new = s.held & !std::mem::replace(&mut self.pads.was, s.held);
        let (down, tap) = (|b: u32| s.held & b != 0, |b: u32| new & b != 0);
        i.esc |= tap(START);
        if self.free() {
            i.lmb |= down(EAST);
            i.lmb_down |= tap(EAST);
            i.esc |= tap(SOUTH);
            i.map |= tap(SELECT) && self.front.map;
            // 背包和见闻本来回翻
            (i.bag, i.notes) = (i.bag || tap(WEST) && self.front.packing && self.front.reading, i.notes || tap(WEST) && self.front.packing && !self.front.reading);
            i.wheel += right.y * dt * 8.0;
            let step = |a: u32, b: u32| tap(a) as i32 as f32 - tap(b) as i32 as f32;
            let nudge = vec2(step(RIGHT, LEFT) * 90.0, step(DOWN, UP) * 58.0) * (high / 900.0).max(0.6);
            return vec2(left.x, -left.y) * high * f.cursor * dt + nudge;
        }
        if left != Vec2::ZERO {
            (i.side, i.fwd) = (left.x, left.y);
        }
        i.look += vec2(right.x * f.turn[0], -right.y * f.turn[1]) * dt;
        i.jump |= down(NORTH);
        if self.reach.on {
            // 照王国之泪：右边的键抓起、粘上，下面的键收起，按住 R 再按十字键转动
            i.lmb_down |= tap(EAST);
            i.take |= tap(WEST);
            i.reach |= tap(SOUTH | L1);
            i.rmb |= down(R1);
            i.center |= tap(L2);
            let cross = vec2(down(RIGHT) as i32 as f32 - down(LEFT) as i32 as f32, down(UP) as i32 as f32 - down(DOWN) as i32 as f32);
            if i.rmb {
                (i.side, i.fwd) = (cross.x, cross.y);
            } else {
                i.wheel += cross.y * dt * 8.0;
            }
            i.map |= tap(SELECT);
            return Vec2::ZERO;
        }
        i.run |= down(SOUTH);
        // 贴着墙、飞在半空时，下面的键是松手
        i.take |= tap(EAST) || tap(SOUTH) && (self.me.climb || self.me.aloft());
        i.lmb |= down(WEST | R2);
        i.lmb_down |= tap(WEST | R2);
        i.rmb |= down(R1);
        i.rmb_down |= tap(R1);
        i.reach |= tap(L1);
        i.tie |= tap(L3);
        i.center |= tap(L2);
        i.map |= tap(SELECT);
        if self.me.held.is_some() || self.rope.holding() {
            // 手里有东西：上下推远收近，左边收进背包
            i.wheel += (down(UP) as i32 - down(DOWN) as i32) as f32 * dt * 8.0;
            i.stow |= tap(LEFT);
        } else {
            i.bag |= tap(UP);
            i.stow |= tap(DOWN);
            let step = tap(RIGHT) as usize + tap(LEFT) as usize * 6;
            if step > 0 {
                let ok = |t: &usize| self.story.tools[*t];
                i.tool = (1..7).map(|k| (self.me.tool + k * step) % 7).find(ok);
            }
        }
        if tap(R3) {
            // 镜头远近三档轮着换
            let z = self.settings.zoom;
            self.settings.zoom = if z < 3.6 { 4.5 } else if z < 5.6 { 6.8 } else { 3.0 };
            self.keep_settings();
        }
        Vec2::ZERO
    }
    /// 碰了键盘或鼠标，提示换回键盘的说法
    pub fn hands_off(&mut self) {
        self.pads.on = false;
    }
}
