//! 排版：说清楚哪些东西横着排、哪些竖着排、谁占剩下的地方，位置由 taffy 算。
//! 页面自己不用数坐标，添一行、换一句长话，后面的会跟着挪，整页也跟着变高。
//!
//! 一页写成一棵 `Block`，要画的都带一个名字；`place` 给出每个名字在哪，页面照着画、照着认鼠标。
use engine::base::math::*;
use taffy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Area {
    pub fn has(&self, m: Vec2) -> bool {
        m.x >= self.x && m.x < self.x + self.w && m.y >= self.y && m.y < self.y + self.h
    }
}
pub(super) struct Block<T> {
    style: Style,
    name: Option<T>,
    kids: Vec<Block<T>>,
}
/// 一样东西，宽高固定
pub(super) fn item<T>(name: T, w: f32, h: f32) -> Block<T> {
    Block { style: Style { size: Size::from_lengths(w, h), flex_shrink: 0.0, ..Default::default() }, name: Some(name), kids: vec![] }
}
/// 一样东西，横着占剩下的地方；几个这样的平分
pub(super) fn rest<T>(name: T, h: f32) -> Block<T> {
    Block { style: Style { size: Size { width: auto(), height: length(h) }, flex_grow: 1.0, flex_basis: length(0.0), ..Default::default() }, name: Some(name), kids: vec![] }
}
/// 横着排，上下居中
pub(super) fn row<T>(gap: f32, kids: Vec<Block<T>>) -> Block<T> {
    Block { style: Style { gap: length(gap), align_items: AlignItems::CENTER, ..Default::default() }, name: None, kids }
}
/// 竖着排，每一样都和这一列一样宽
pub(super) fn col<T>(gap: f32, kids: Vec<Block<T>>) -> Block<T> {
    Block { style: Style { gap: length(gap), flex_direction: FlexDirection::Column, ..Default::default() }, name: None, kids }
}
impl<T> Block<T> {
    /// 四边留空：上、左右、下
    pub fn pad(mut self, top: f32, side: f32, bottom: f32) -> Self {
        self.style.padding = Rect { left: length(side), right: length(side), top: length(top), bottom: length(bottom) };
        self
    }
    pub fn wide(mut self, w: f32) -> Self {
        self.style.size.width = length(w);
        self
    }
    /// 整块放在屏幕（宽高是 screen）正中。返回整块在哪，和每样有名字的东西在哪
    pub fn place(self, screen: Vec2) -> (Area, Vec<(T, Area)>) {
        let mut tree = TaffyTree::<()>::new();
        // 字和框本来就按窗口大小放大，不必凑成整数
        tree.disable_rounding();
        let mut names = vec![];
        let root = grow(&mut tree, self, &mut names);
        const FINE: &str = "刚建好的树，每一节都在";
        tree.compute_layout(root, Size::MAX_CONTENT).expect(FINE);
        let l = tree.layout(root).expect(FINE).size;
        let at = (screen - vec2(l.width, l.height)) / 2.0;
        let mut out = vec![];
        let mut todo = vec![(root, at)];
        while let Some((n, p)) = todo.pop() {
            let l = tree.layout(n).expect(FINE);
            if let Some(k) = names.iter().position(|(id, _)| *id == n) {
                out.push((names.swap_remove(k).1, Area { x: p.x, y: p.y, w: l.size.width, h: l.size.height }));
            }
            for c in tree.children(n).expect(FINE) {
                let q = tree.layout(c).expect(FINE).location;
                todo.push((c, p + vec2(q.x, q.y)));
            }
        }
        (Area { x: at.x, y: at.y, w: l.width, h: l.height }, out)
    }
}
fn grow<T>(tree: &mut TaffyTree<()>, b: Block<T>, names: &mut Vec<(NodeId, T)>) -> NodeId {
    let kids: Vec<_> = b.kids.into_iter().map(|k| grow(tree, k, names)).collect();
    let id = tree.new_with_children(b.style, &kids).expect("都是刚建的");
    names.extend(b.name.map(|n| (id, n)));
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_share_the_width_and_pages_grow() {
        let page = |rows: usize| {
            let line = |k: usize| row(8.0, vec![item((k, 0), 100.0, 20.0), rest((k, 1), 30.0), rest((k, 2), 30.0)]);
            col(10.0, (0..rows).map(line).collect()).pad(50.0, 20.0, 5.0).wide(300.0).place(vec2(1000.0, 500.0))
        };
        let (all, list) = page(3);
        assert_eq!(all, Area { x: 350.0, y: 167.5, w: 300.0, h: 165.0 });
        let at = |n| list.iter().find(|(m, _)| *m == n).unwrap().1;
        assert_eq!(at((1, 0)), Area { x: 370.0, y: 262.5, w: 100.0, h: 20.0 });
        assert_eq!(at((2, 1)), Area { x: 478.0, y: 297.5, w: 72.0, h: 30.0 });
        assert_eq!(at((0, 2)).x, 558.0);
        assert_eq!(page(4).0.h, all.h + 40.0);
    }
}
