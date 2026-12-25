//! 界面的一套样子：颜色、底板、页面、按钮都从这里取，各个页面看着是一家的。
use engine::base::math::*;
use engine::view::render::Ui;

pub(super) type Rgba = [f32; 4];
pub(super) const INK: Rgba = [0.97, 0.96, 0.93, 1.0];
pub(super) const DIM: Rgba = [0.84, 0.83, 0.79, 1.0];
pub(super) const GOLD: Rgba = [0.98, 0.76, 0.36, 1.0];
/// 别的任务用的淡蓝
pub(super) const SKY: Rgba = [0.62, 0.82, 0.95, 1.0];
/// 亮底上的深字
pub(super) const DARK: Rgba = [0.10, 0.08, 0.05, 1.0];
/// 选中的、指着的
pub(super) const HOT: Rgba = [0.93, 0.70, 0.30, 0.96];
/// 页面里没选中的格子
pub(super) const CELL: Rgba = [1.0, 1.0, 1.0, 0.10];
/// 玩的时候浮在画面上的小底板：透一点，字还看得清
pub(super) const PLATE: Rgba = [0.045, 0.050, 0.060, 0.76];
/// 打开一页时的底，不透，后面的人和字不会混进来
const PAGE: Rgba = [0.060, 0.066, 0.078, 0.985];
/// 一页开着时四周压暗多少
const SHADE: Rgba = [0.02, 0.03, 0.05, 0.42];

/// 最小的字，1080p 下是 18 个像素高
pub(super) const SMALL: f32 = 15.0;

/// 四周压暗，把后面的画面推远
pub(super) fn shade(u: &mut Ui) {
    u.rect(0.0, 0.0, u.w(), u.h(), 0.0, SHADE);
}
/// 一页的底和标题：细边、不透的底、金色标题，下面一道细线
pub(super) fn page(u: &mut Ui, x: f32, y: f32, w: f32, h: f32, title: &str) {
    u.rect(x - 1.5, y - 1.5, w + 3.0, h + 3.0, 13.5, [0.98, 0.80, 0.48, 0.34]);
    u.rect(x, y, w, h, 12.0, PAGE);
    u.label(x + 24.0, y + 15.0, 23.0, GOLD, title);
    u.rect(x + 24.0, y + 49.0, w - 48.0, 1.5, 0.7, [0.98, 0.80, 0.48, 0.28]);
}
/// 记号。形状各不相同，分不清颜色也认得出
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mark {
    /// 眼前的事：菱形
    Now,
    /// 别的事：方块，里面写着是任务栏里的第几件
    Side(usize),
    /// 路碑：圆点
    Way,
    /// 落下的背包：圆圈
    Pack,
}
/// 在 p 画一个记号，r 是半径。外面有一圈深边，亮处暗处都看得清
pub(super) fn mark(u: &mut Ui, p: Vec2, r: f32, m: Mark, c: Rgba) {
    let edge = [0.05, 0.05, 0.05, 0.85 * c[3]];
    let dot = |u: &mut Ui, r: f32, round: f32, c| u.rect(p.x - r, p.y - r, r * 2.0, r * 2.0, round * r, c);
    match m {
        Mark::Now => {
            // 一行行叠出来的菱形，每行一个像素高
            let k = u.scale.max(0.01);
            for (r, c) in [(r + 3.5, edge), (r + 1.0, c)] {
                let (n, top) = ((r * 2.0 * k).round().max(1.0), (p.y - r) * k);
                for i in 0..n as usize {
                    let half = r * (1.0 - ((i as f32 + 0.5) / n * 2.0 - 1.0).abs());
                    u.rect(p.x - half, (top.round() + i as f32) / k, half * 2.0, 1.0 / k, 0.0, c);
                }
            }
        }
        Mark::Side(n) => {
            dot(u, r + 2.0, 0.35, edge);
            dot(u, r, 0.25, c);
            let (s, px) = (n.to_string(), r * 1.9);
            let w = u.width(&s, px);
            u.label(p.x - w / 2.0, p.y - px * 0.54, px, [DARK[0], DARK[1], DARK[2], c[3]], &s);
        }
        Mark::Way => {
            dot(u, r + 2.0, 1.0, edge);
            dot(u, r, 1.0, c);
        }
        Mark::Pack => {
            dot(u, r + 2.0, 1.0, edge);
            dot(u, r, 1.0, c);
            dot(u, r * 0.5, 1.0, [0.05, 0.05, 0.05, c[3]]);
        }
    }
}
/// 游戏的名字和片尾的大字：字加粗，底下垫一层影子，下面一道往两头淡出去的金线。x 是正中间，a 是显出几成
pub(super) fn crest(u: &mut Ui, x: f32, y: f32, px: f32, a: f32, s: &str) {
    let w = u.width(s, px);
    let x = x - w / 2.0;
    for (d, k) in [(px * 0.075, 0.16), (px * 0.050, 0.24), (px * 0.028, 0.34)] {
        u.label(x + d * 0.4, y + d, px, [0.04, 0.02, 0.05, k * a], s);
    }
    let bold = px * 0.012;
    for (dx, dy) in [(-bold, 0.0), (bold, 0.0), (0.0, -bold), (0.0, bold)] {
        u.label(x + dx, y + dy, px, [1.0, 0.95, 0.84, a], s);
    }
    let (line, n) = (w * 1.08, 24);
    for k in 0..n {
        let t = (k as f32 + 0.5) / n as f32;
        let c = (1.0 - (t * 2.0 - 1.0).abs()).powf(0.6);
        u.rect(x - w * 0.04 + line * k as f32 / n as f32, y + px * 1.27, line / n as f32 + 0.5, (px * 0.022).max(1.5), 0.0, [0.99, 0.78, 0.40, 0.9 * c * a]);
    }
}
/// 从左边或上边往里淡出去的暗影，字放在上面才看得清
pub(super) fn fade(u: &mut Ui, size: f32, a: f32, down: bool) {
    // 一条挨一条地画，接缝处会露出细线。改成都从边上画起、一层比一层长，叠出来就是想要的深浅
    let n = 48;
    let deep = |i: usize| {
        let t = 1.0 - (i as f32 + 0.5) / n as f32;
        if i == n { 0.0 } else { a * t * t * (3.0 - 2.0 * t) }
    };
    let k = u.scale.max(0.01);
    for i in 0..n {
        let to = (size * (i + 1) as f32 / n as f32 * k).round() / k;
        let c = [0.03, 0.025, 0.06, 1.0 - (1.0 - deep(i)) / (1.0 - deep(i + 1)).max(0.01)];
        if down { u.rect(0.0, 0.0, u.w(), to, 0.0, c) } else { u.rect(0.0, 0.0, to, u.h(), 0.0, c) }
    }
}
/// 一格：指着时亮，选中时半亮。返回上面该用什么颜色的字
pub(super) fn cell(u: &mut Ui, at: (f32, f32, f32, f32), hot: bool, on: bool) -> Rgba {
    let c = if hot { HOT } else if on { [0.93, 0.70, 0.30, 0.38] } else { CELL };
    u.rect(at.0, at.1, at.2, at.3, 7.0, c);
    if hot { DARK } else { INK }
}
/// 地图上的名字放在点的哪一边：下、上、右、左挨个试，和已经放好的都不挤就用它。
/// 每个框是中心和半边长，taken 里先放好各个点本身
pub(super) fn beside(p: Vec2, half: Vec2, gap: f32, taken: &[(Vec2, Vec2)]) -> Option<Vec2> {
    let v = vec2(0.0, half.y + gap);
    let h = vec2(half.x + gap, 0.0);
    let free = |c: &Vec2| taken.iter().all(|(q, e)| (q.x - c.x).abs() >= half.x + e.x || (q.y - c.y).abs() >= half.y + e.y);
    [p + v, p - v, p + h, p - h, p + v * 2.0, p - v * 2.0].into_iter().find(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_on_the_map_do_not_overlap() {
        // 卸货处和灯塔那样几个点挨着，名字各让各的
        let dots = [vec2(0.0, 0.0), vec2(14.0, 12.0), vec2(-10.0, 30.0), vec2(200.0, 0.0)];
        let half = vec2(38.0, 11.0);
        let mut taken: Vec<_> = dots.iter().map(|p| (*p, Vec2::splat(9.0))).collect();
        let mut names: Vec<Vec2> = vec![];
        for p in dots {
            let c = beside(p, half, 11.0, &taken).unwrap();
            assert!(names.iter().all(|q| (q.x - c.x).abs() >= 76.0 || (q.y - c.y).abs() >= 22.0), "{names:?} {c}");
            taken.push((c, half));
            names.push(c);
        }
        assert_eq!(names.len(), 4);
    }
}
