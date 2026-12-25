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
