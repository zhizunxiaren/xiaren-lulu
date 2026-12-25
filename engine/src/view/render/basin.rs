//! 分清一摊和一片：海、池子、河的岸线由地形收边，洒在地上的一摊没有地形兜着，边缘要另外画圆。
use super::N;

/// 比这浅的当作没有（米），和着色器里画不画水面的界线一样
const WET: f32 = 0.002;
/// 够大又够深，或者大得不像一摊：连成一片的有几格、最深几米。原来就算一片的，缩到一半才改口，不来回跳
const POND: (usize, f32) = (60, 0.30);
const WIDE: usize = 400;

/// 一行里连着湿的一段
struct Run {
    from: usize,
    to: usize,
    /// 和谁连着；指向自己的是头
    up: usize,
    cells: usize,
    deep: f32,
    was: bool,
}
fn head(runs: &mut [Run], mut i: usize) -> usize {
    while runs[i].up != i {
        runs[i].up = runs[runs[i].up].up;
        i = runs[i].up;
    }
    i
}
/// depth 是每格各种液体加起来多深，was 是上一次的答案。返回每格是不是属于大水面
pub(super) fn basins(depth: &[f32], was: &[bool]) -> Vec<bool> {
    let mut runs: Vec<Run> = vec![];
    let (mut last, mut out) = (0..0, vec![false; was.len()]);
    for z in 0..depth.len() / N {
        let row = &depth[z * N..][..N];
        let from = runs.len();
        // 多半一整行都是干的
        if !row.iter().fold(false, |o, d| o | (*d >= WET)) {
            last = from..from;
            continue;
        }
        let (mut x, mut near) = (0, last.start);
        while let Some(a) = row[x..].iter().position(|d| *d >= WET).map(|k| x + k) {
            let b = row[a..].iter().position(|d| *d < WET).map_or(N, |k| a + k);
            let me = runs.len();
            let deep = row[a..b].iter().fold(0.0, |m, d| d.max(m));
            runs.push(Run { from: z * N + a, to: z * N + b, up: me, cells: b - a, deep, was: was[z * N + a..z * N + b].iter().any(|w| *w) });
            // 上一行挨着的（斜着也算）连到一起
            while near < last.end && runs[near].to - (z - 1) * N < a {
                near += 1;
            }
            let mut k = near;
            while k < last.end && runs[k].from - (z - 1) * N <= b {
                let (i, j) = (head(&mut runs, k), head(&mut runs, me));
                if i != j {
                    let (n, d, w) = (runs[j].cells, runs[j].deep, runs[j].was);
                    runs[j].up = i;
                    (runs[i].cells, runs[i].deep, runs[i].was) = (runs[i].cells + n, runs[i].deep.max(d), runs[i].was || w);
                }
                k += 1;
            }
            x = b;
        }
        last = from..runs.len();
    }
    for i in 0..runs.len() {
        let h = head(&mut runs, i);
        let (n, d) = (runs[h].cells, runs[h].deep);
        let k = if runs[h].was { 2 } else { 1 };
        if n * k >= WIDE || n * k >= POND.0 && d * k as f32 >= POND.1 {
            out[runs[i].from..runs[i].to].fill(true);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pour(d: &mut [f32], (x0, z0, x1, z1): (usize, usize, usize, usize), deep: f32) {
        (z0..z1).for_each(|z| d[z * N + x0..z * N + x1].fill(deep));
    }
    #[test]
    fn puddles_are_not_ponds() {
        let mut d = vec![0.0; N * N];
        // 一片海，边上有个斜着才连得上的浅湾；一个小池子；三摊；一片很浅但很大的沼泽
        pour(&mut d, (0, 0, 40, 40), 2.0);
        pour(&mut d, (40, 40, 44, 44), 0.05);
        pour(&mut d, (100, 10, 110, 20), 0.5);
        pour(&mut d, (60, 10, 66, 16), 0.04);
        pour(&mut d, (N - 3, N - 3, N, N), 0.3);
        pour(&mut d, (60, 60, 68, 68), 0.1);
        pour(&mut d, (200, 200, 225, 225), 0.05);
        let none = vec![false; N * N];
        let o = basins(&d, &none);
        let at = |o: &[bool], x: usize, z: usize| o[z * N + x];
        assert!(at(&o, 5, 5) && at(&o, 42, 42) && at(&o, 105, 15) && at(&o, 210, 210));
        assert!(!at(&o, 62, 12) && !at(&o, N - 1, N - 1) && !at(&o, 64, 64) && !at(&o, 300, 300));
        // 池子浅下去一些还是池子；没当过池子的同样深浅不算
        pour(&mut d, (100, 10, 110, 20), 0.2);
        assert!(at(&basins(&d, &o), 105, 15) && !at(&basins(&d, &none), 105, 15));
        // 弯弯绕绕连着的算一片：两条竖的，最后一行才接上
        let mut d = vec![0.0; N * N];
        pour(&mut d, (10, 10, 12, 60), 0.4);
        pour(&mut d, (20, 10, 22, 60), 0.01);
        pour(&mut d, (10, 60, 22, 61), 0.01);
        assert!(at(&basins(&d, &none), 21, 11));
        let t = std::time::Instant::now();
        let big = vec![1.0; N * N];
        assert!(basins(&big, &none).iter().all(|b| *b));
        println!("全是水时算一遍 {:.2} 毫秒", t.elapsed().as_secs_f32() * 1000.0);
    }
}
