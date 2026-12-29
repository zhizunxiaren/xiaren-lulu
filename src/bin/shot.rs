//! 不开窗口的检查工具：按脚本操作游戏并截图。
//! 用法：shot "at 0 1; look 0 -5; tool 2; hold 3; shot a.png"
//!
//! 看动作用连拍：`film 文件 每几帧一格 从哪边看（度）[距离]` 开始，`cut` 结束，拼成一张图，从左到右、从上到下。
//! 例：shot "island; at 0 58; cam 1; face 0 0; film run.png 3 90; do 0.8 w run; wait 0.5; cut"
//! 角度是绕世界竖轴的方位：人朝 face 0 时，90 是右侧面，0 是背后，180 是正面。
//! 画面对比：`scale 1|0.75|0.5` 换画质，`tier 0..2` 单独指定效果档，`steady 1` 多帧合成抗锯齿，`eye` 固定机位，`bench 帧数` 量画一帧的耗时，`meter 帧数` 量每一段的耗时。
//! `folk 文件 从哪边看 [距离]`：主角和全部人物各拍一格，加新角色时用它看长相
//! `zoo 文件 从哪边看 [距离]`：羊和全部野生动物各拍三格：站着、低头、跑
//! `meet 名字 [距离]`：站到这个人面前
//! `rec 文件.wav` 开始录音（画面推进多少就录多少），`mix 音乐 音效` 调两边的音量，`tune calm|birch|peak|night|danger|ending|quiet` 换音乐，`made 音乐 环境` 写 1 的不用录音、现场合成，`stop` 存盘
//! `reel 文件夹 每几帧一张 [宽 高]` 从玩家自己的画面连续截图，并把镜头每帧的位置和朝向记进 track.csv，`wrap` 结束
//! `soft 东 北 秒` 摆出一排样品绳子和布：干的、湿的、冻的、烧焦的、烧出洞的
//! `dose 物体 东 北 温度 湿 焦 蚀 电` 摆一件东西，把它的每个部件设成这个状态，看材料的样子
//! `ail 状况 数 …` 主角身上的状况，如 `ail burn 1 wet 0.5`；`ail` 不带参数就还给玩法。`folk` 拍的人也跟着变，`ails 名字 状况 数 …` 是村民
//! `wind 东 北` 定住风。`fire|wash|chill|rip 东 北 离地高 [秒]`：在一处点火、泼水、冰冻、砍断或撕开，看绳子和布
//! `deed pick|bag|lash|eat|drink|rest 秒` 反复做一件事，每遍这么多秒；`deed` 不带参数就停
//! `lift 物品` 在面前放一件，马上拿起来，如 `lift great_kite`
//! `craft 材料 柄半长` 手里拿上一件绑好的锤子，`chop` 挥一下
//! `pour 材料 东 北 公斤 温度` 在地上倒一摊，`heat 温度` 把身边锅里的东西一下子烧热
//! `roll bridge|gate|cast|bolt|ashore|frame|axle` 放一段场面，`sting 名字` 只响那一句
//! `goods 东 北` 摆出木棍、木柴、干草捆、绳卷
//! `icons 文件.png [边长]` 把每样能收进背包的东西的图标拼成一张
//! `pan 秒 东 北 离地高 键…` 像人一样慢慢把准星转过去，同时按着键，拍片段用
//! `dolly 秒 东 北 离地高 看向东 北 离地高 东 北 离地高 看向东 北 离地高 键…` 机位从前一处慢慢移到后一处；`free` 还给玩家
//! `live` 开始盯着 content 文件夹，`edit 文件 旧 新` 改里面的一处（加号当空格），拍边玩边改用
//! `do 秒 键…` 同时按几个键：w a s d run jump lmb rmb
use lulu::game::{Game, Goal, Input, Mode};
use lulu::hero::{self, Deed};
use engine::base::math::*;
use engine::base::meter::{self, Meter};
use engine::view::audio::{Sting, Tape, Tune, Volume};
use engine::view::render::{all, instance, shot_format, Renderer};
use engine::world::sim::Fx;
use engine::world::soft::{Sheet, Strand};

/// 每样能收进背包的东西画一张图标，加上绑好的石锤，拼成一张大图。side 是图标显示多大
fn tray(path: &str, side: usize) {
    use engine::view::icon::{paint, SIDE};
    let pg = std::sync::Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let mut all = vec![];
    let mut slow = 0.0f32;
    for (k, name) in pg.order.iter().map(|n| n.as_str()).chain(["石锤", "铁锤", "绑着的木板"]).enumerate() {
        let mut s = engine::world::sim::Sim::vacant(pg.clone(), "island");
        let at = vec3(0.0, 30.0, 0.0);
        let make = |s: &mut engine::world::sim::Sim, n: &str, p: Vec3| {
            let first = s.parts.len();
            s.spawn_asset(n, p, 0.4).map(|_| first).map_err(|e| e.to_string())
        };
        let i = if name.is_ascii() { make(&mut s, name, at) } else {
            let mut lump = |mat: &str, he: Vec3, at: Vec3| {
                let m = s.lib().find(mat).unwrap();
                let kg = s.lib().get(m).density * he.element_product() * 8.0;
                s.spawn_piece(m, engine::content::geom::Shape::Box, he, rapier3d::prelude::Pose::from_translation(at), kg, Vec3::ZERO, 18.0)
            };
            let (a, b) = match name {
                "绑着的木板" => (lump("wood", vec3(0.6, 0.02, 0.09), at), lump("wood", vec3(0.09, 0.02, 0.6), at + Vec3::Y * 0.05)),
                _ => (lump("wood", vec3(0.5, 0.022, 0.022), at), lump(if name == "石锤" { "stone" } else { "iron" }, vec3(0.07, 0.06, 0.09), at + vec3(0.42, 0.1, 0.0))),
            };
            s.lash(a, b).map_err(String::from)
        };
        let Ok(i) = i else { continue };
        let Ok(p) = s.pocket(i) else { continue };
        let t = std::time::Instant::now();
        let d = paint(&p.ghosts);
        slow = slow.max(t.elapsed().as_secs_f32() * 1000.0);
        println!("{k} {name} {} {} 件 {:.2} 毫秒", p.title, p.ghosts.len(), t.elapsed().as_secs_f32() * 1000.0);
        all.push(d);
    }
    println!("最慢 {slow:.2} 毫秒");
    let (cols, step) = (12, side + 8);
    let (w, h) = (cols * step, all.len().div_ceil(cols) * step);
    let mut out = [34u8, 36, 40, 255].repeat(w * h);
    for (k, d) in all.iter().enumerate() {
        for y in 0..side {
            for x in 0..side {
                let (o, i) = ((((k / cols) * step + y + 4) * w + (k % cols) * step + x + 4) * 4, (y * SIDE / side * SIDE + x * SIDE / side) * 4);
                (0..3).for_each(|c| out[o + c] = (d[i + c] as f32 + out[o + c] as f32 * (1.0 - d[i + 3] as f32 / 255.0)) as u8);
            }
        }
    }
    Renderer::png(path, &out, w as u32, h as u32);
}
/// 连拍：一格一格攒着，最后拼成一张
struct Film {
    path: String,
    every: usize,
    angle: f32,
    dist: f32,
    tick: usize,
    tiles: Vec<Vec<u8>>,
}
const TILE: (u32, u32) = (256, 288);
const COLS: usize = 7;
impl Film {
    fn frame(&mut self, g: &mut Game, r: &mut Renderer) {
        self.tick += 1;
        if (self.tick - 1) % self.every != 0 {
            return;
        }
        let (mut v, l, fx) = g.render(r);
        // 连拍是给人看动作的，不跟着眼前发黑
        r.dim = 0.0;
        r.extra = g.me.body.clone();
        let mid = g.me.pos - Vec3::Y * 0.02;
        let (s, c) = self.angle.to_radians().sin_cos();
        v.eye = mid + vec3(s, 0.10, c) * self.dist;
        v.eye.y = v.eye.y.max(g.sim.field.ground(v.eye.x, v.eye.z) + 0.2);
        v.dir = (mid - v.eye).normalize();
        v.fov = 40.0;
        r.ui.size = vec2(TILE.0 as f32, TILE.1 as f32);
        self.tiles.push(r.shot(&g.sim, &v, &l, &fx, TILE.0, TILE.1));
    }
    fn save(self) {
        let (w, h) = (TILE.0 as usize * 4, TILE.1 as usize);
        let cols = self.tiles.len().clamp(1, COLS);
        let rows = self.tiles.len().div_ceil(cols);
        let mut out = vec![0u8; w * cols * h * rows];
        for (k, t) in self.tiles.iter().enumerate() {
            for y in 0..h {
                let at = ((k / cols * h + y) * cols + k % cols) * w;
                out[at..at + w].copy_from_slice(&t[y * w..(y + 1) * w]);
            }
        }
        Renderer::png(&self.path, &out, TILE.0 * cols as u32, TILE.1 * rows as u32);
        println!("{} 共 {} 格", self.path, self.tiles.len());
    }
}

/// 样品：五根从横杆垂到横杆的绳子，五块挂着的布
fn samples(at: Vec3, time: f32, mat: engine::content::matter::MatId) -> (Vec<Strand>, Vec<Sheet>) {
    // 温度、湿度、烧焦
    let kinds = [(20.0, 0.0, 0.0), (20.0, 1.0, 0.0), (-40.0, 0.0, 0.0), (60.0, 0.0, 1.0), (700.0, 0.0, 1.0)];
    let mut out = (vec![], vec![]);
    for (n, (t, wet, char)) in kinds.into_iter().enumerate() {
        let o = at + vec3(n as f32 * 1.35, 0.0, 0.0);
        // 后两种只坏了一头
        let part = |k: f32| if n < 3 { 1.0 } else { smooth(0.35, 0.65, k) };
        let k = 12;
        let f = |i: usize| i as f32 / (k - 1) as f32;
        out.0.push(Strand {
            id: n,
            pts: (0..k).map(|i| o + vec3(f(i) * 1.1, 2.75 - 1.5 * f(i) * (1.0 - f(i)), 0.25)).collect(),
            r: 0.022,
            mat,
            color: [0.70, 0.56, 0.34],
            t: (0..k).map(|i| 20.0 + (t - 20.0) * part(f(i))).collect(),
            wet: vec![wet; k],
            char: (0..k).map(|i| char * part(f(i))).collect(),
        });
        let (w, h) = (6, 9);
        let g = |i: usize| ((i % w) as f32 / (w - 1) as f32, (i / w) as f32 / (h - 1) as f32);
        let blow = if wet > 0.0 || t < 0.0 { 0.03 } else { 0.10 };
        out.1.push(Sheet {
            id: n,
            w,
            pts: (0..w * h).map(|i| {
                let (x, y) = g(i);
                o + vec3(x * 1.05, 2.2 - y * 1.55, ((x * 5.0 + y * 3.0 - time * 4.0).sin() * blow + 0.08) * y)
            }).collect(),
            mat,
            color: [0.70, 0.24, 0.18],
            t: (0..w * h).map(|i| 20.0 + (t - 20.0) * part(g(i).1)).collect(),
            wet: vec![wet; w * h],
            char: (0..w * h).map(|i| char * part(g(i).1)).collect(),
            gone: (0..(w - 1) * (h - 1)).map(|i| n == 4 && (i / (w - 1) > 5 && (i * 7) % 5 < 3 || i == 22 || i == 23)).collect(),
        });
    }
    out
}
/// 「状况 数 状况 数」，一个也没写就是不管
fn plight(v: &[&str]) -> Option<hero::Plight> {
    let mut p = hero::Plight::default();
    for w in v.chunks(2) {
        let x = w.get(1).and_then(|x| x.parse().ok()).unwrap_or(1.0);
        match w[0] {
            "burn" => p.burn = x,
            "wet" => p.wet = x,
            "cold" => p.cold = x,
            "hot" => p.hot = x,
            "shock" => p.shock = x,
            "choke" => p.choke = x,
            "hurt" => p.hurt = x,
            o => panic!("没有这种状况：{o}"),
        }
    }
    (!v.is_empty()).then_some(p)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// 存成 16 位立体声 wav
fn wav(path: &str, v: &[[f32; 2]]) {
    let (rate, n) = (Tape::RATE, v.len() as u32 * 4);
    let mut b: Vec<u8> = vec![];
    b.extend(b"RIFF");
    b.extend((36 + n).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 2, 0]);
    b.extend(rate.to_le_bytes());
    b.extend((rate * 4).to_le_bytes());
    b.extend([4, 0, 16, 0]);
    b.extend(b"data");
    b.extend(n.to_le_bytes());
    for x in v.iter().flatten() {
        b.extend(((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, b).expect("写不了 wav");
}

/// 按每秒 144 帧玩 frames 帧，只算处理器，不交给显卡。input 给出第几帧按什么
/// 像真的一样一帧帧玩：显卡也真的画。和真开窗口时一样两边同时干活，显卡最多欠一帧
fn play(g: &mut Game, r: &mut Renderer, (w, h): (u32, u32), frames: usize, i: &Input) {
    let t = screen(r, w, h);
    (r.every, r.steady) = (1, g.settings.steady);
    let (mut all, mut own) = (vec![], vec![]);
    let done = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut t0 = std::time::Instant::now();
    for k in 0..frames + 144 {
        g.update(i, 1.0 / 144.0);
        let (view, l, fx) = g.render(r);
        let mut u = std::mem::replace(&mut r.ui, engine::view::render::Ui::empty());
        g.ui(&mut u, i);
        r.ui = u;
        r.draw(&g.sim, &view, &l, &fx, &t, w, h);
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        let d = done.clone();
        r.queue.on_submitted_work_done(move || { d.fetch_add(1, std::sync::atomic::Ordering::Release); });
        while done.load(std::sync::atomic::Ordering::Acquire) < k {
            let _ = r.dev.poll(wgpu::PollType::Poll);
            std::hint::spin_loop();
        }
        let whole = t0.elapsed().as_secs_f32() * 1000.0;
        t0 = std::time::Instant::now();
        // 头一秒还在传地形、树林
        if k == 143 {
            r.settle();
            r.gpu = Default::default();
            t0 = std::time::Instant::now();
        } else if k > 143 {
            own.push(ms);
            all.push(whole);
        }
    }
    meter::take();
    r.every = 8;
    for (name, v) in [("一帧", &mut all), ("其中处理器", &mut own)] {
        v.sort_by(f32::total_cmp);
        let n = v.len();
        let slow = &v[n - (n / 100).max(1)..];
        println!("{name}：平均 {:.2}　中位 {:.2}　99% {:.2}　最慢 1% 平均 {:.2}　最长 {:.1}　超过 6.9 毫秒 {} / {n}", v.iter().sum::<f32>() / n as f32, v[n / 2], v[n * 99 / 100], slow.iter().sum::<f32>() / slow.len() as f32, v[n - 1], v.iter().filter(|x| **x > 6.9).count());
    }
    println!("显卡平均 {:.2}：{}\n走到东 {:.0} 北 {:.0}", r.gpu.total(), r.gpu.report(), g.me.pos.x, -g.me.pos.z);
}
/// 一张画面大小的底，画上去不看
fn screen(r: &Renderer, w: u32, h: u32) -> wgpu::TextureView {
    r.dev.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: shot_format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    }).create_view(&Default::default())
}
fn pace(g: &mut Game, r: &mut Renderer, (w, h): (u32, u32), frames: usize, input: &mut dyn FnMut(&mut Game, usize) -> Input) {
    let t = screen(r, w, h);
    (r.dry, r.every) = (true, 0);
    let mut all = vec![];
    let mut cpu = Meter::default();
    meter::take();
    for k in 0..frames {
        let t0 = std::time::Instant::now();
        let i = input(g, k);
        meter::time("更新", || g.update(&i, 1.0 / 144.0));
        let (view, l, fx) = meter::time("布景", || g.render(r));
        let mut u = std::mem::replace(&mut r.ui, engine::view::render::Ui::empty());
        meter::time("界面", || g.ui(&mut u, &i));
        r.ui = u;
        meter::time("画", || r.draw(&g.sim, &view, &l, &fx, &t, w, h));
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        let s = meter::take();
        cpu.frame(&s);
        all.push((ms, s, k, g.me.pos));
        // 和真的开机一样，第一帧之后收拾一次
        if k == 0 {
            r.settle();
        }
        let _ = r.dev.poll(wgpu::PollType::Poll);
    }
    (r.dry, r.every) = (false, 8);
    let mut ms: Vec<f32> = all.iter().map(|x| x.0).collect();
    ms.sort_by(f32::total_cmp);
    let at = |k: f32| ms[((ms.len() as f32 * k) as usize).min(ms.len() - 1)];
    let over = |k: f32| ms.iter().filter(|x| **x > k).count();
    println!("每帧处理器：中位 {:.2}　90% {:.2}　99% {:.2}　最长 {:.1}　超过 3.5 毫秒 {}　超过 6.9 毫秒 {}　共 {} 帧，走到 {:?}", at(0.5), at(0.9), at(0.99), at(1.0), over(3.5), over(6.9), ms.len(), g.me.pos);
    println!("{}", cpu.report());
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ms, s, t, p) in all.iter().take(9) {
        let mut s = s.clone();
        s.sort_by(|a, b| b.1.total_cmp(&a.1));
        println!("  最慢 {ms:.1} 第 {t} 帧（{:.0} {:.0}）：{}", p.x, -p.z, s.iter().take(8).map(|x| format!("{} {:.1}", x.0, x.1)).collect::<Vec<_>>().join("  "));
    }
}
/// 给身边的罐子添气，添到离撑破只差几成
fn steep(g: &mut Game, mat: &str, k: f32, hot: f32) {
    let m = g.sim.lib().find(mat).expect("没有这种气");
    for i in 0..g.sim.parts.len() {
        if !g.sim.parts[i].alive || g.sim.parts[i].mix.is_none() || g.sim.pos(i).distance(g.me.pos) > 5.0 {
            continue;
        }
        g.sim.parts[i].t = hot;
        // 按住不让它被推倒，一次次拍出来才好比
        let b = &mut g.sim.phys.bodies[g.sim.parts[i].body];
        b.lock_rotations(true, true);
        b.lock_translations(true, true);
        // 里头换成一堆沙，又沉又烧不开，气有多少全由这里定
        let sand = g.sim.lib().find("sand").unwrap();
        let x = g.sim.parts[i].mix.as_mut().unwrap();
        let kg = x.r * x.r * x.h * 1600.0 * 2.0;
        (x.items, x.gas, x.gases) = (vec![(sand, kg)], 1e-3, vec![(m, 1e-3)]);
        let (Some((_, most)), Some(h)) = (g.sim.pressure(i), g.sim.cooped(i)) else { continue };
        let kg = (most - 101_325.0) * k * h.room / (h.puff.r * h.t);
        let x = g.sim.parts[i].mix.as_mut().unwrap();
        (x.gas, x.gases) = (kg, vec![(m, kg)]);
    }
}
/// 短曲的名字和 Sting 里的一样，不分大小写
fn sting(name: &str) -> Sting {
    Sting::ALL.into_iter().find(|s| format!("{s:?}").eq_ignore_ascii_case(name)).expect("没有这句短曲")
}
fn main() {
    let script = std::env::args().nth(1).expect("缺少脚本");
    let mut g = if script.contains("island") || script.contains("title") { Game::new(false) } else { Game::lab(false) };
    g.save_path = std::env::temp_dir().join("lulu-shot.sav").to_string_lossy().into();
    g.front.help = false;
    g.cam.third = false;
    g.update(&Input::default(), 0.1);
    let mut r = Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
    println!("{}", r.adapter);
    let (mut w, mut h) = (1280u32, 720u32);
    let idle = Input::default();
    let mut last = Input::default();
    let mut film: Option<Film> = None;
    let mut reel: Option<(String, usize, Vec<String>)> = None;
    let mut wide = (640u32, 360u32);
    let still = std::cell::Cell::new(None::<(Vec3, Vec3)>);
    let mut rec: Option<(String, Tape, Vec<[f32; 2]>)> = None;
    let mut brew: Option<(String, f32, f32)> = None;
    let mut tune = None;
    for c in script.split(';') {
        let v: Vec<&str> = c.split_whitespace().collect();
        let n = |i: usize| v.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
        let mut go = |g: &mut Game, i: &Input, s: f32| {
            let mut i = i.clone();
            let (mut sum, mut max, n) = (0.0f32, 0.0f32, (s * 60.0) as usize);
            for _ in 0..n {
                let t = std::time::Instant::now();
                if let Some((mat, k, hot)) = &brew {
                    steep(g, mat, *k, *hot);
                }
                g.update(&i, 1.0 / 60.0);
                if let Some(t) = tune {
                    g.audio.music(t);
                }
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                if still.get().is_some() {
                    g.cam.shot = still.get();
                }
                sum += ms;
                max = max.max(ms);
                if let Some(f) = &mut film {
                    f.frame(g, &mut r);
                }
                if let Some((dir, every, track)) = &mut reel {
                    if track.len() % *every == 0 {
                        g.snap(&mut r, wide.0, wide.1, &format!("{dir}/{:04}.png", track.len() / *every), &idle);
                    }
                    let (v, p) = (g.view(), g.me.pos);
                    track.push(format!("{},{},{},{},{},{},{},{},{}", v.eye.x, v.eye.y, v.eye.z, g.me.yaw, g.me.pitch, p.x, p.y, p.z, g.cam.boom));
                }
                if let Some((_, t, v)) = &mut rec {
                    v.extend(t.roll(1.0 / 60.0 + 1e-6));
                }
                i.lmb_down = false;
                i.rmb_down = false;
            }
            if s >= 1.0 {
                println!("更新一帧平均 {:.1} 毫秒，最长 {max:.1} 毫秒", sum / n as f32);
            }
        };
        match v.first().copied().unwrap_or("") {
            // 位置用内容坐标：x 向东，y 向北
            "at" => {
                g.sim.arrive(vec3(n(1), 0.0, -n(2)));
                g.me.pos = vec3(n(1), g.sim.ground(n(1), -n(2)) + 0.95 + n(3), -n(2));
                g.cam.pivot = g.me.pos.y;
                // 新游戏是带着伤漂上岸的。换了地方拍的是平常的样子，不带伤
                g.me.state.hurt = 0.0;
            }
            "look" => {
                // 第三人称的准星从镜头出发，迭代几次对准
                for _ in 0..8 {
                    g.aim_camera();
                    let d = vec3(n(1), n(3), -n(2)) - if g.cam.third { g.cam.at } else { g.me.eye() };
                    g.me.yaw = (-d.x).atan2(-d.z);
                    g.me.pitch = d.y.atan2(vec2(d.x, d.z).length());
                }
                g.bring();
            }
            "cam" => g.cam.third = n(1) > 0.5,
            "face" => {
                g.me.yaw = n(1).to_radians();
                g.me.pitch = n(2).to_radians();
            }
            "do" => {
                let k = |s: &str| v[2..].contains(&s);
                let ax = |a, b| k(a) as i32 as f32 - k(b) as i32 as f32;
                let i = Input {
                    fwd: ax("w", "s"),
                    side: ax("d", "a"),
                    run: k("run"),
                    jump: k("jump"),
                    lmb: k("lmb"),
                    lmb_down: k("lmb"),
                    rmb: k("rmb"),
                    rmb_down: k("rmb"),
                    ..idle.clone()
                };
                go(&mut g, &i, n(1));
            }
            "pan" => {
                let frames = (n(1) * 60.0).max(1.0) as usize;
                let k = |s: &str| v[5..].contains(&s);
                let ax = |a, b| k(a) as i32 as f32 - k(b) as i32 as f32;
                let from = (g.me.yaw, g.me.pitch);
                let to = vec3(n(2), g.sim.ground(n(2), -n(3)).max(0.0) + n(4), -n(3));
                for f in 0..frames {
                    let d = to - if g.cam.third { g.cam.at } else { g.me.eye() };
                    let turn = (-d.x).atan2(-d.z) - from.0;
                    let t = smooth(0.0, 1.0, (f + 1) as f32 / frames as f32);
                    g.me.yaw = from.0 + turn.sin().atan2(turn.cos()) * t;
                    g.me.pitch = from.1 + (d.y.atan2(vec2(d.x, d.z).length()) - from.1) * t;
                    let i = Input {
                        fwd: ax("w", "s"),
                        side: ax("d", "a"),
                        run: k("run"),
                        jump: k("jump"),
                        lmb: k("lmb"),
                        lmb_down: k("lmb") && f == 0,
                        rmb: k("rmb"),
                        rmb_down: k("rmb") && f == 0,
                        ..idle.clone()
                    };
                    go(&mut g, &i, 1.0 / 59.0);
                }
            }
            "free" => {
                still.set(None);
                g.cam.shot = None;
            }
            "dolly" => {
                let at = |k: usize| vec3(n(k), g.sim.ground(n(k), -n(k + 1)).max(0.0) + n(k + 2), -n(k + 1));
                let (a, b, c, d) = (at(2), at(5), at(8), at(11));
                let k = |s: &str| v[14..].contains(&s);
                let ax = |a, b| k(a) as i32 as f32 - k(b) as i32 as f32;
                let i = Input { fwd: ax("w", "s"), side: ax("d", "a"), run: k("run"), lmb: k("lmb"), rmb: k("rmb"), ..idle.clone() };
                let frames = (n(1) * 60.0).max(1.0) as usize;
                for f in 0..frames {
                    let t = smooth(-0.15, 1.15, f as f32 / frames as f32);
                    let (eye, to) = (a.lerp(c, t), b.lerp(d, t));
                    still.set(Some((eye, (to - eye).normalize())));
                    go(&mut g, &Input { lmb_down: i.lmb && f == 0, ..i.clone() }, 1.0 / 59.0);
                }
            }
            "film" => {
                let dist = if v.len() > 4 { n(4) } else { 3.4 };
                film = Some(Film { path: v[1].into(), every: n(2).max(1.0) as usize, angle: n(3), dist, tick: 0, tiles: vec![] });
            }
            // 真的推几样东西，每排一样：shove 图片 角度 距离 名字…
            "shove" => {
                let g = &mut g;
                g.cam.third = true;
                let mut f = Film { path: v[1].into(), every: 1, angle: n(2), dist: n(3), tick: 0, tiles: vec![] };
                for name in &v[4..] {
                    let at = vec3(0.0, g.sim.ground(0.0, 16.0) + 0.02, 16.0);
                    let e = g.sim.spawn_asset(name, at, 0.0).unwrap();
                    (g.me.pos, g.me.yaw) = (vec3(0.0, g.sim.ground(0.0, 18.2) + 0.9, 18.2), 0.0);
                    for k in 0..300 {
                        g.update(&Input { fwd: f32::from(k > 30), ..idle.clone() }, 1.0 / 60.0);
                        if k >= 60 && k % 38 == 0 {
                            f.frame(g, &mut r);
                            let (roll, drag) = (g.fx.roll.0, g.fx.drag.0);
                            println!("{name} {k} 劲 {:.2} 速 {:.2} 蹭 {drag:.2} 滚 {roll:.2}", g.me.push.map_or(0.0, |p| p.1.hard), g.me.vel.length());
                        }
                    }
                    let gone: Vec<_> = (0..g.sim.parts.len()).filter(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).collect();
                    gone.into_iter().for_each(|i| g.sim.remove(i));
                }
                f.save();
            }
            "folk" => {
                // 主角和内容里的每个人物，从同一个角度各拍一格
                let g = &mut g;
                let dist = if v.len() > 3 { n(3) } else { 3.4 };
                let mut f = Film { path: v[1].into(), every: 1, angle: n(2), dist, tick: 0, tiles: vec![] };
                let feet = g.me.pos - Vec3::Y * 0.87;
                let act = hero::Act { plight: g.me.hero.ail.force.unwrap_or_default(), ..hero::Act::plain(feet, Vec3::ZERO, g.me.yaw) };
                let pg = g.sim.pg.clone();
                let looks = std::iter::once(hero::Look::hero()).chain(pg.defs("npc").filter(|d| d.num("beast", 0.0) == 0.0).map(hero::Look::of));
                for look in looks.collect::<Vec<_>>() {
                    let mut h = hero::Hero::new();
                    h.look = look;
                    h.yaw = g.me.yaw;
                    for _ in 0..90 {
                        h.update(&act, 1.0 / 60.0);
                    }
                    let y = feet.y;
                    g.me.body = h.build(&act, |_, _| y, false);
                    f.frame(g, &mut r);
                }
                f.save();
            }
            // 各种神气一排拍下来：mien 图 角度 距离
            "mien" => {
                use hero::Mien;
                let g = &mut g;
                let mut f = Film { path: v[1].into(), every: 1, angle: n(2), dist: n(3), tick: 0, tiles: vec![] };
                let feet = g.me.pos - Vec3::Y * 0.87;
                let pg = g.sim.pg.clone();
                let looks: Vec<_> = pg.defs("npc").filter(|d| d.num("beast", 0.0) == 0.0).map(hero::Look::of).collect();
                let all = [(Mien::Calm, false, 0.0, None), (Mien::Calm, true, 0.0, Some(Deed::Talk)), (Mien::Work, false, 0.0, Some(Deed::Lash)), (Mien::Glad, false, 0.0, Some(Deed::Cheer)), (Mien::Fright, false, 0.0, None), (Mien::Fright, false, 1.0, None), (Mien::Worry, false, 0.0, None)];
                for (k, (mien, talking, fear, deed)) in all.into_iter().enumerate() {
                    let mut h = hero::Hero::new();
                    h.look = looks[k % looks.len()].clone();
                    h.yaw = g.me.yaw;
                    let act = hero::Act { deed: deed.map(|d| (d, 0.4)), ..hero::Act::plain(feet, Vec3::ZERO, g.me.yaw) };
                    for _ in 0..70 {
                        (h.mood.mien, h.mood.talking, h.mood.fear) = (mien, talking, fear);
                        h.update(&act, 1.0 / 60.0);
                    }
                    g.me.body = h.build(&act, |_, _| feet.y, false);
                    f.frame(g, &mut r);
                }
                f.save();
            }
            // 一条动作片段从头到尾：clip 图 角度 距离 名字 几格 共几秒 [person|walk|sheep|第几种野兽]
            "clip" => {
                let g = &mut g;
                let mut f = Film { path: v[1].into(), every: 1, angle: n(2), dist: n(3), tick: 0, tiles: vec![] };
                let (feet, yaw, name) = (g.me.pos - Vec3::Y * 0.87, g.me.yaw, v[4]);
                let who = v.get(7).copied().unwrap_or("person");
                let vel = if who == "walk" { Quat::from_rotation_y(yaw) * vec3(0.0, 0.0, -1.6) } else { Vec3::ZERO };
                let mut h = hero::Hero::new();
                h.yaw = yaw;
                let deed = [("wave", Deed::Wave), ("cheer", Deed::Cheer), ("talk", Deed::Talk), ("sit", Deed::Rest), ("lean", Deed::Rest), ("hum", Deed::Rest)].into_iter().find(|d| d.0 == name).map(|d| (d.1, 0.5));
                let (tiles, total) = (n(5) as usize, (n(6) * 60.0) as usize);
                let mut at = feet;
                for k in -60..=total as i32 {
                    at += vel / 60.0;
                    let on = k >= 0 && k < total as i32 - 40;
                    // 坐稳了再做坐着的动作
                    if k == 0 && deed.is_none() || k == 70 && matches!(name, "lean" | "hum") {
                        h.clips.play(name);
                    }
                    let act = hero::Act { deed: deed.filter(|_| on), ..hero::Act::plain(at, vel, yaw) };
                    if who == "person" || who == "walk" { h.update(&act, 1.0 / 60.0) } else { h.pace(Vec3::ZERO, 1.0 / 60.0) }
                    let show = k >= 0 && (k as usize * (tiles - 1)).is_multiple_of(total) || k > 0 && k as usize * (tiles - 1) / total != (k as usize - 1) * (tiles - 1) / total;
                    if !show {
                        continue;
                    }
                    g.me.pos = at + Vec3::Y * 0.87;
                    g.me.body = match who {
                        "person" | "walk" => h.build(&act, |_, _| feet.y, false),
                        "sheep" => h.sheep(at, yaw, true),
                        i => {
                            let k = &g.wild.kinds[i.parse::<usize>().unwrap()];
                            let s = hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, hump: k.hump, curl: k.curl, fierce: k.hunter, ear: k.ear, tail: k.tail };
                            let mut out = vec![];
                            hero::animal::posed(&s, at, yaw, 0.0, 0.0, 1.0, 0.0, false, &h.clips.pose(false), &mut out);
                            out
                        }
                    };
                    f.frame(g, &mut r);
                }
                f.save();
            }
            // 一种动物走一圈的步子：trot 图 角度 距离 第几种 速度
            "trot" => {
                let g = &mut g;
                let mut f = Film { path: v[1].into(), every: 1, angle: n(2), dist: n(3), tick: 0, tiles: vec![] };
                let feet = g.me.pos - Vec3::Y * 0.87;
                let k = &g.wild.kinds[n(4) as usize];
                let s = hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, hump: k.hump, curl: k.curl, fierce: k.hunter, ear: k.ear, tail: k.tail };
                g.me.pos.y = feet.y + s.size * (s.legs + 0.10);
                for i in 0..8 {
                    let mut out = vec![];
                    hero::beast(&s, feet, g.me.yaw, i as f32 / 8.0, n(5), 0.8, 0.0, false, &mut out);
                    g.me.body = out;
                    f.frame(g, &mut r);
                }
                g.me.pos = feet + Vec3::Y * 0.87;
                f.save();
            }
            "zoo" => {
                let g = &mut g;
                let dist = if v.len() > 3 { n(3) } else { 3.6 };
                let mut f = Film { path: v[1].into(), every: 1, angle: n(2), dist, tick: 0, tiles: vec![] };
                let feet = g.me.pos - Vec3::Y * 0.87;
                let yaw = g.me.yaw;
                let mut h = hero::Hero::new();
                for (k, alert) in [(0.0f32, true), (0.0, false), (0.8, true)] {
                    for _ in 0..if alert { 40 } else { 240 } {
                        h.pace(vec3(0.0, 0.0, -k), 1.0 / 60.0);
                    }
                    g.me.body = h.sheep(feet, yaw, alert);
                    f.frame(g, &mut r);
                }
                for i in 0..g.wild.kinds.len() {
                    let k = &g.wild.kinds[i];
                    // 大的站远点拍，小的凑近
                    f.dist = dist * (0.35 + 0.65 * k.size * (k.legs + k.neck * 0.6 + 0.35) / 1.2);
                    g.me.pos.y = feet.y + k.size * (k.legs + 0.10);
                    let s = hero::Shape { coat: k.coat, pale: k.pale, size: k.size, legs: k.legs, neck: k.neck, horn: k.horn, hump: k.hump, curl: k.curl, fierce: k.hunter, ear: k.ear, tail: k.tail };
                    for (phase, speed, head) in [(0.0, 0.0, 1.0), (0.2, 1.0, 0.1), (0.55, 6.5, 0.7)] {
                        let mut out = vec![];
                        hero::beast(&s, feet, yaw, phase, speed, head, 0.0, false, &mut out);
                        g.me.body = out;
                        f.frame(g, &mut r);
                    }
                }
                g.me.pos = feet + Vec3::Y * 0.87;
                f.save();
            }
            // 站到某个人面前看着他：meet 名字 [离多远]
            "meet" => {
                let who = g.people.npcs.iter().find(|p| p.name == v[1]).expect("没有这个人");
                let (at, yaw) = (who.pos, who.yaw);
                let far = if v.len() > 2 { n(2) } else { 1.6 };
                g.me.pos = at + vec3(-yaw.sin(), 0.15, -yaw.cos()) * far;
                g.me.vel = Vec3::ZERO;
                g.me.yaw = yaw + std::f32::consts::PI;
            }
            "rec" => rec = Some((v[1].into(), g.audio.tape(), vec![])),
            // 打印耳朵周围有什么
            "ear" => {
                let a = g.audio.heard();
                println!("海 {:.2} 溪 {:.2} 宽 {:.2} 急 {:.2} 顶 {:.0} 屋 {:.2} 谷 {:.2} 回声 {:.2} 秒 火 {:.2} 大 {:.2} 远 {:.0} 米", a.sea.gain, a.brook.gain, a.wide, a.rapid, a.roof, a.room, a.vale, a.gap, a.fire.gain, a.blaze, a.blaze_far);
            }
            "mix" => g.audio.volume(Volume { all: 1.0, music: n(1), sound: n(2) }),
            "tune" => {
                tune = Some(match v[1] {
                    "calm" => Tune::Calm,
                    "night" => Tune::Night,
                    "birch" => Tune::Birch,
                    "peak" => Tune::Peak,
                    "sand" => Tune::Sand,
                    "marsh" => Tune::Marsh,
                    "danger" => Tune::Danger,
                    "ending" => Tune::Ending,
                    _ => Tune::Quiet,
                })
            }
            // 只放音乐，不推进游戏：hum 秒
            "hum" => {
                g.audio.music(tune.unwrap_or_default());
                let (_, t, v) = rec.as_mut().expect("先 rec");
                v.extend(t.roll(n(1)));
            }
            "fanfare" => g.audio.done(),
            "stop" => {
                let (path, _, v) = rec.take().expect("先 rec");
                wav(&path, &v);
                println!("{path} {:.1} 秒", v.len() as f32 / Tape::RATE as f32);
            }
            "reel" => {
                std::fs::create_dir_all(v[1]).unwrap();
                wide = if v.len() > 4 { (n(3) as u32, n(4) as u32) } else { (640, 360) };
                reel = Some((v[1].into(), n(2).max(1.0) as usize, vec![]));
            }
            "wrap" => {
                let (dir, _, track) = reel.take().unwrap();
                std::fs::write(format!("{dir}/track.csv"), track.join("\n")).unwrap();
            }
            "cut" => film.take().unwrap().save(),
            "back" => go(&mut g, &Input { fwd: -1.0, ..idle.clone() }, n(1)),
            "strafe" => go(&mut g, &Input { side: n(2), ..idle.clone() }, n(1)),
            "run" => go(&mut g, &Input { fwd: 1.0, run: true, ..idle.clone() }, n(1)),
            "jump" => go(&mut g, &Input { fwd: 1.0, jump: true, ..idle.clone() }, n(1)),
            "tool" => g.me.tool = n(1) as usize - 1,
            "hour" => g.sim.hour = n(1),
            "title" => {}
            "chapters" => g.front.picking = true,
            "island" => {
                g.start_new();
                g.cam.third = true;
            }
            "give" => g.story.tools = [true; 7],
            "run!" => {
                let s = v[1..].join(" ").replace('|', ";");
                g.story.run(&mut g.sim, &mut g.people, &s);
            }
            "done" => g.story.done.push(v[1].into()),
            "begin" => {
                g.story.active.insert(v[1].into(), 0.0);
            }
            "way" => {
                let s = g.people.spot(v[1]).unwrap().clone();
                g.travel(&s);
            }
            "know" => {
                for s in g.people.spots.iter().filter(|s| s.way) {
                    g.sim.happened.insert(format!("way:{}", s.name));
                }
            }
            "air" => {
                g.sim.happened.insert(lulu::story::GLIDE.into());
                g.me.pos.y += n(1);
            }
            // 飞得怎么样
            "flight" => {
                let (f, p) = (g.flight(), g.me.pos);
                println!("东 {:.0} 北 {:.0} 离地 {:.1} 速度 {:.1?} 朝 {:.2} 转 {:.2} 托 {:.2} 体力 {:.2}", p.x, -p.z, f.high, f.vel.to_array(), f.yaw, f.spin, f.rise, f.breath);
            }
            "roll" => {
                g.roll(lulu::game::film::Reel::of(v[1]).unwrap());
                g.audio.sting(sting(if v[1] == "great" { "light" } else { v[1] }));
            }
            "made" => g.audio.made(n(1) > 0.5, n(2) > 0.5),
            "sting" => g.audio.sting(sting(v[1])),
            "ending" => g.story.ending = Some(n(1)),
            // 开始盯着 content 文件夹；边跑边改里面的一处：edit 文件 旧 新，加号当空格
            "live" => g.watch(lulu::content::dir()),
            "edit" => {
                let f = lulu::content::dir().join(v[1]);
                let (old, s) = (v[2].replace('+', " "), std::fs::read_to_string(&f).unwrap());
                assert!(s.contains(&old), "{} 里没有 {old}", v[1]);
                std::fs::write(&f, s.replace(&old, &v[3].replace('+', " "))).unwrap();
            }
            "rain" => {
                g.sim.sky.cloud = n(1);
                g.sim.field.rain = n(2);
            }
            // soak 0到1：地面湿到几成
            "soak" => g.sim.field.soak = n(1).clamp(0.0, 1.0),
            "wait" => go(&mut g, &idle, n(1)),
            "hold" => go(&mut g, &Input { lmb: true, lmb_down: true, ..idle.clone() }, n(1)),
            "click" => go(&mut g, &Input { lmb_down: true, ..idle.clone() }, 0.5),
            // 只点一下：拿起来，再点一下放下
            "tap" => g.update(&Input { lmb: true, lmb_down: true, ..idle.clone() }, 1.0 / 60.0),
            "rclick" => go(&mut g, &Input { rmb_down: true, ..idle.clone() }, 0.5),
            "walk" => go(&mut g, &Input { fwd: 1.0, ..idle.clone() }, n(1)),
            "key" => {
                let mut i = idle.clone();
                match v[1] {
                    "e" => i.take = true,
                    "f" => i.stow = true,
                    "b" => i.bag = true,
                    "n" => i.notes = true,
                    "g" => i.tie = true,
                    "x" => i.reach = true,
                    "tab" => i.tab = true,
                    "m" => i.map = true,
                    "f1" => i.help = true,
                    "f5" => i.reload = true,
                    "r" => i.reset = true,
                    "esc" => i.esc = true,
                    _ => {}
                }
                g.update(&i, 1.0 / 60.0);
            }
            // 伤到几成
            "hurt" => g.me.state.hurt = n(1),
            "who" => println!("准星 {:?}", g.target()),
            "mouse" => last.mouse = vec2(n(1), n(2)),
            // 在打开着的页面上点一下，坐标按 900 高的屏幕算
            "press" => {
                let k = h as f32 / 900.0;
                (r.ui.size, r.ui.scale) = (vec2(w as f32, h as f32), k);
                g.ui(&mut r.ui, &Input { mouse: vec2(n(1), n(2)) * k, lmb: true, lmb_down: true, ..idle.clone() });
            }
            // 换一个键：bind take KeyL
            "bind" => {
                g.settings.keys.bind(v[1], v[2]);
            }
            // 在界面上点一下：poke 横 竖（像素）
            "poke" => {
                (r.ui.size, r.ui.scale) = (vec2(w as f32, h as f32), h as f32 / 900.0);
                g.ui(&mut r.ui, &Input { mouse: vec2(n(1), n(2)), lmb: true, lmb_down: true, ..idle.clone() });
            }
            "hud" => g.front.hud = n(1) > 0.0,
            "size" => (w, h) = (n(1) as u32, n(2) as u32),
            "spawn" => {
                g.sim.spawn_asset(v[1], vec3(n(2), g.sim.field.ground(n(2), -n(3)) + n(4), -n(3)), 0.0).unwrap();
            }
            // 手里拿上一件自己绑的工具
            "craft" => {
                let at = g.me.pos + g.me.dir() * 1.2;
                let mut lump = |mat: &str, he: Vec3, at: Vec3| {
                    let m = g.sim.lib().find(mat).unwrap();
                    let kg = g.sim.lib().get(m).density * he.element_product() * 8.0;
                    g.sim.spawn_piece(m, engine::content::geom::Shape::Box, he, rapier3d::prelude::Pose::from_translation(at), kg, Vec3::ZERO, 18.0)
                };
                let a = lump("wood", vec3(n(2).max(0.3), 0.02, 0.02), at);
                let b = lump(v[1], vec3(0.07, 0.055, 0.085), at + vec3(n(2).max(0.3) - 0.08, 0.09, 0.0));
                g.sim.lash(a, b).unwrap();
                g.take_hold(a, at, 1.2);
            }
            "chop" => g.me.swing = 0.0,
            "lift" => {
                let e = g.sim.spawn_asset(v[1], g.me.pos + Quat::from_rotation_y(g.me.yaw) * vec3(0.0, -0.4, -3.4), g.me.yaw).unwrap();
                go(&mut g, &idle, 0.3);
                let p = (0..g.sim.parts.len()).find(|i| g.sim.parts[*i].alive && g.sim.parts[*i].ent == e).unwrap();
                g.take_hold(p, g.sim.pos(p), 1.5);
            }
            // 倒一摊烫的液体；把锅里、堆里的东西一下子烧到多热
            "pour" => {
                let m = g.sim.lib().find(v[1]).unwrap();
                let at = vec3(n(2), g.sim.ground(n(2), -n(3)) + 0.05, -n(3));
                g.sim.emit(m, n(4), at, n(5));
            }
            // 说说这里化着的、凝好的各是什么配方：recipe 东 北 半径
            "recipe" => {
                let (at, r, sim) = (vec2(n(1), -n(2)), n(3), &g.sim);
                let tell = |v: &[(engine::content::matter::MatId, f32)]| v.iter().map(|x| format!("{} {:.2}", sim.lib().get(x.0).title, x.1)).collect::<Vec<_>>().join("，");
                for i in 0..sim.field.h.len() {
                    let p = sim.field.pos(i);
                    if p.distance(at) < r && !sim.recipe_at(i).0.is_empty() {
                        let (mix, even) = sim.recipe_at(i);
                        println!("格 {:.2} {:.2}：{}　匀 {even:.2}　{:.0} 度", p.x, -p.y, tell(&mix), sim.field.t[i]);
                    }
                }
                for (i, p) in sim.parts.iter().enumerate().filter(|(i, p)| p.alive && vec2(sim.pos(*i).x, sim.pos(*i).z).distance(at) < r) {
                    let m = sim.lib().get(p.mat);
                    println!("块 {i} {} {:.2} 公斤 {:.0} 度 花纹 {}：{}", m.title, p.mass, p.t, m.veined, tell(&m.blend));
                }
            }
            // 摆出采集来的东西：木棍、木柴、干草捆、绳卷
            "goods" => {
                let (e, z) = (n(1), -n(2));
                let y = |g: &Game, x: f32| g.sim.ground(x, z);
                let mut put = |mat: &str, geo, he: Vec3, x: f32, kg: f32| {
                    let m = g.sim.lib().find(mat).unwrap();
                    let at = vec3(x, y(&g, x) + he.y + 0.01, z);
                    g.sim.spawn_piece(m, geo, he, rapier3d::prelude::Pose::from_translation(at), kg, Vec3::ZERO, 18.0);
                };
                use engine::content::geom::Shape;
                put("wood", Shape::Box, vec3(0.40, 0.022, 0.022), e, 0.6);
                put("wood", Shape::Box, vec3(0.07, 0.07, 0.22), e + 0.7, 2.0);
                put("straw", Shape::Box, vec3(0.20, 0.12, 0.14), e + 1.3, 1.5);
                put("rope", Shape::Cyl(1.0), vec3(0.13, 0.045, 0.13), e + 1.85, 1.2);
            }
            // 放一团气：gas 材料 东 北 离地 公斤 半径 度
            "gas" => {
                let mat = g.sim.lib().find(v[1]).unwrap();
                let p = vec3(n(2), g.sim.ground(n(2), -n(3)).max(g.sim.field.level(n(2), -n(3)).map_or(-9.0, |l| l.0)) + n(4), -n(3));
                g.sim.clouds.push(engine::world::sim::Cloud { p, v: Vec3::ZERO, r: n(6), mat, kg: n(5), t: n(7), age: 1.0 });
            }
            // 刨个浅坑倒进玻璃液：pit 东 北 公斤 度
            "pit" => {
                let at = vec3(n(1), 0.0, -n(2));
                g.sim.reshape(at.with_y(g.sim.ground(at.x, at.z)), 1.0, -0.35);
                let (pg, low) = (g.sim.pg.clone(), g.sim.ground(at.x, at.z));
                g.sim.field.add_liquid(&pg.lib, at.with_y(low), pg.lib.find("molten_glass").unwrap(), n(3), n(4));
            }
            // 身边的锅里装上东西：fill 材料 公斤 度
            // 一池高处的水往东泻进低沟：weir 东 北 [落差] [水深]
            "weir" => {
                let (drop, deep) = (if v.len() > 3 { n(3) } else { 1.6 }, if v.len() > 4 { n(4) } else { 0.6 });
                let c = vec2(n(1), -n(2));
                let base = g.sim.ground(c.x, c.y);
                let water = g.sim.lib().find("water").unwrap();
                let f = &mut g.sim.field;
                let k = f.kinds.iter().position(|k| *k == water).unwrap();
                for i in f.around(c, 16.0) {
                    let p = f.pos(i) - c;
                    let up = p.x < 0.0 && p.x > -11.0 && p.y.abs() < 3.0;
                    let low = p.x >= 0.0 && p.x < 14.0 && p.y.abs() < 3.0;
                    if up || low || p.x.abs() < 11.5 && p.y.abs() < 4.0 {
                        f.h[i] = base + if up { 0.0 } else if low { -drop - p.x * 0.05 } else { 0.7 };
                        f.grass[i] = 0.0;
                        f.liq[k][i] = if up { deep } else { 0.0 };
                        f.wake(i);
                    }
                }
            }
            "fill" => {
                let m = g.sim.lib().find(v[1]).unwrap();
                for i in 0..g.sim.parts.len() {
                    let near = g.sim.pos(i).distance(g.me.pos) < 5.0;
                    if let Some(x) = g.sim.parts[i].mix.as_mut().filter(|_| near) {
                        x.items = vec![(m, n(2))];
                        (g.sim.parts[i].mat, g.sim.parts[i].t) = (m, n(3));
                    }
                }
            }
            // 每块玻璃多热、绷了几成
            "strain" => {
                for i in 0..g.sim.parts.len() {
                    let p = &g.sim.parts[i];
                    if p.alive && g.sim.lib().get(p.mat).name.contains("glass") && g.sim.pos(i).distance(g.me.pos) < 6.0 {
                        println!("玻璃 {:.1} 公斤 {:.0} 度 绷 {:.0}", p.mass, p.t, g.sim.strained(i));
                    }
                }
            }
            // 铺一片熔岩：lava 东 北 半径 深 度。多厚的壳由温度定，950 度以下开始结
            "lava" => {
                let k = g.sim.lib().find("lava").and_then(|m| g.sim.field.slot(m)).unwrap();
                let (at, r) = (vec2(n(1), -n(2)), n(3));
                let f = &mut g.sim.field;
                let low = (0..f.h.len()).filter(|i| f.pos(*i).distance(at) < r).map(|i| f.h[i]).fold(f32::MAX, f32::min);
                for i in 0..f.h.len() {
                    if f.pos(i).distance(at) < r && low + n(4) > f.h[i] {
                        f.liq[k][i] = low + n(4) - f.h[i];
                        f.t[i] = n(5);
                    }
                }
                f.awake.fill(9);
            }
            // 点着最靠近这里的一团沼气：spark 东 北
            "spark" => {
                let p = vec2(n(1), -n(2));
                let far = |c: &engine::world::sim::Cloud| vec2(c.p.x, c.p.z).distance(p);
                let gas = g.sim.lib().find("marsh_gas");
                let near = g.sim.clouds.iter_mut().filter(|c| Some(c.mat) == gas).min_by(|a, b| far(a).total_cmp(&far(b)));
                if let Some(c) = near {
                    println!("点着 {:.2} 公斤，半径 {:.1}，离得 {:.1} 米", c.kg, c.r, far(c));
                    c.t = 900.0;
                }
            }
            // 摆一块圆饼：disc 材料 东 北 半径 半厚 度 [绷了几成]
            "disc" => {
                let m = g.sim.lib().find(v[1]).unwrap();
                let he = vec3(n(4), n(5), n(4));
                let at = vec3(n(2), g.sim.ground(n(2), -n(3)) + n(5) + 0.02, -n(3));
                let kg = g.sim.lib().get(m).density * he.element_product() * std::f32::consts::PI * 2.0;
                let i = g.sim.spawn_piece(m, engine::content::geom::Shape::Cyl(1.0), he, rapier3d::prelude::Pose::from_translation(at), kg, Vec3::ZERO, n(6));
                g.sim.parts[i].char = n(7);
            }
            // 让附近的金属锈掉几成：rust 东 北 半径 几成
            "rust" => {
                let c = vec2(n(1), -n(2));
                for i in 0..g.sim.parts.len() {
                    let q = g.sim.pos(i);
                    let lib = g.sim.lib();
                    let Some(ore) = lib.mats.iter().find(|m| m.nature.ore_of == Some(g.sim.parts[i].mat)) else { continue };
                    if g.sim.parts[i].alive && vec2(q.x, q.z).distance(c) < n(3) {
                        let own = Vec3::from_array(lib.get(g.sim.parts[i].mat).color);
                        let c = own.lerp(Vec3::from_array(ore.color), n(4));
                        g.sim.parts[i].color = Some(c.to_array());
                    }
                }
            }
            // 把一堆粉扬起来：strew 材料 东 北 离地 公斤 [往上多快]
            "strew" => {
                let m = g.sim.lib().find(v[1]).unwrap();
                let at = vec3(n(2), g.sim.ground(n(2), -n(3)) + n(4), -n(3));
                let r = (n(5) / g.sim.lib().get(m).density / 8.0).cbrt();
                let i = g.sim.spawn_piece(m, engine::content::geom::Shape::Box, Vec3::splat(r), rapier3d::prelude::Pose::from_translation(at), n(5), Vec3::ZERO, 18.0);
                g.sim.scatter(i, Vec3::Y * n(6));
            }
            // 摆一块某种材料：block 材料 东 北 离地 半边长 温度 [焦了几成]
            "block" => {
                let m = g.sim.lib().find(v[1]).unwrap();
                let he = Vec3::splat(n(5));
                let at = vec3(n(2), g.sim.ground(n(2), -n(3)) + n(4) + n(5), -n(3));
                let kg = g.sim.lib().get(m).density * he.element_product() * 8.0;
                let i = g.sim.spawn_piece(m, engine::content::geom::Shape::Box, he, rapier3d::prelude::Pose::from_translation(at), kg, Vec3::ZERO, n(6));
                if v.len() > 7 {
                    g.sim.parts[i].char = n(7);
                }
            }
            "heat" => {
                for i in 0..g.sim.parts.len() {
                    if g.sim.parts[i].alive && g.sim.parts[i].mix.is_some() && g.sim.pos(i).distance(g.me.pos) < 5.0 {
                        g.sim.parts[i].t = n(1);
                    }
                }
            }
            // 五米以内的罐子里一直憋着某种气，憋到撑破它的几成，多热：brew steam 0.6 150。brew off 不再添
            "brew" => brew = (v[1] != "off").then(|| (v[1].to_string(), n(2), n(3))),
            // 点着这一带的火药，看爆炸那几帧：fuse 东 北 半径。接着用 pace 量
            "fuse" => {
                let at = vec2(n(1), -n(2));
                for i in 0..g.sim.parts.len() {
                    let q = g.sim.pos(i);
                    if g.sim.parts[i].alive && g.sim.parts[i].mix.is_some() && vec2(q.x, q.z).distance(at) < n(3) {
                        g.sim.parts[i].t = 900.0;
                    }
                }
            }
            // 游戏图标：badge 文件夹 存 island.ico 和一张 512 的 png；再给个图名就把几种大小排在一起看
            "badge" => {
                use lulu::game::badge::{badge, ico, SIZES};
                std::fs::write(format!("{}/island.ico", v[1]), ico()).unwrap();
                if let Some(p) = v.get(2) {
                    Renderer::png(p, &badge(512), 512, 512);
                    let wide = SIZES.iter().map(|n| n + 16).sum::<usize>();
                    let mut o = [44u8, 48, 56, 255].repeat(wide * 272);
                    let mut x = 8;
                    for n in SIZES {
                        for (i, c) in badge(n).chunks(4).enumerate() {
                            let k = ((i / n + 8) * wide + x + i % n) * 4;
                            (0..3).for_each(|j| o[k + j] = ((c[j] as u32 * c[3] as u32 + o[k + j] as u32 * (255 - c[3] as u32)) / 255) as u8);
                        }
                        x += n + 16;
                    }
                    Renderer::png(&p.replace(".png", "-各种大小.png"), &o, wide as u32, 272);
                }
            }
            "icons" => tray(v[1], v.get(2).map_or(96, |k| k.parse().unwrap())),
            "ail" => {
                let p = plight(&v[1..]);
                g.me.hero.ail.force = p;
            }
            "deed" => {
                use hero::Deed::*;
                g.me.hero.doing.force = v.get(1).map(|w| {
                    let all = [("pick", Pick), ("bag", Bag), ("lash", Lash), ("eat", Eat), ("drink", Drink), ("rest", Rest), ("talk", Talk), ("wave", Wave)];
                    (all.iter().find(|d| d.0 == *w).unwrap_or_else(|| panic!("没有这件事：{w}")).1, n(2).max(0.2))
                });
            }
            "ails" => assert!(g.afflict(v[1], plight(&v[2..])), "没有叫 {} 的村民", v[1]),
            "soft" => {
                let at = vec3(n(1), g.sim.ground(n(1), -n(2)), -n(2));
                (r.strands, r.sheets) = samples(at, n(3), g.sim.lib().find("cloth").unwrap());
            }
            "dose" => {
                let first = g.sim.parts.len();
                let e = g.sim.spawn_asset(v[1], vec3(n(2), g.sim.ground(n(2), -n(3)) + 0.02, -n(3)), 0.3).unwrap();
                println!("{} 从第 {first} 件起", v[1]);
                for p in g.sim.parts.iter_mut().filter(|p| p.alive && p.ent == e) {
                    (p.t, p.char) = (n(4), n(6));
                    p.wet = n(5) * (p.area * 0.5).max(0.05);
                    p.mass *= 1.0 - n(7) * 0.38;
                    p.power = if n(8) > 0.0 { 3.0 } else { 0.0 };
                }
            }
            "wind" => {
                g.sim.sky.hold = true;
                g.sim.field.wind = vec2(n(1), -n(2));
            }
            // 直接作用在一处：fire|wash|chill|rip 东 北 离地高 [秒]
            "fire" | "wash" | "chill" | "rip" => {
                let at = vec3(n(1), g.sim.ground(n(1), -n(2)) + n(3), -n(2));
                if v[0] == "rip" {
                    let ids: Vec<usize> = g.sim.strands().iter().map(|s| s.id).chain(g.sim.sheets().iter().map(|s| s.id)).collect();
                    let near = |id: &usize| g.sim.strands().iter().filter(|s| s.id == *id).flat_map(|s| s.pts.clone()).chain(g.sim.sheets().iter().filter(|s| s.id == *id).flat_map(|s| s.pts.clone())).any(|p| p.distance(at) < 0.25);
                    for id in ids.into_iter().filter(near).collect::<Vec<_>>() {
                        println!("撕开或砍断 {id}：{}", g.sim.cut(id, at));
                    }
                }
                for _ in 0..(n(4) * 60.0) as usize {
                    match v[0] {
                        "fire" => g.sim.tool_fire(at, 1.0 / 60.0),
                        "wash" => g.sim.tool_water(at, vec3(0.0, 0.0, -1.0), 1.0 / 60.0),
                        "chill" => g.sim.tool_cold(at, 1.0 / 60.0),
                        _ => {}
                    }
                    go(&mut g, &idle, 1.0 / 59.0);
                }
            }
            "shot" => {
                g.snap(&mut r, w, h, v[1], &last);
                let far = g.sim.far_fires();
                if !far.is_empty() {
                    println!("远处还有 {} 堆火，最近的在 {:?}", far.len(), far[0].0);
                }
            }
            // 画质档：0 低 1 中 2 高
            "tier" => r.tier = Some(n(1) as u8),
            // 内部分辨率，和游戏里的画质一样：高 1，中 0.75，低 0.5。没指定 tier 时画质档跟着走
            "scale" => r.scale = n(1),
            // 界面字号调大一档：large 1
            "large" => g.settings.large = n(1) > 0.0,
            // 多帧合成抗锯齿：steady 1。要接着画十来帧才叠得起来，配 reel 用
            "steady" => r.steady = n(1) > 0.0,
            // 固定时刻画 n 帧，量平均耗时。软件渲染的数字只能前后对比，不能当成显卡上的耗时
            "bench" => {
                let (v, l, fx) = g.render(&mut r);
                r.every = 0;
                r.shot(&g.sim, &v, &l, &fx, w, h);
                let t = std::time::Instant::now();
                for _ in 0..n(1) as usize {
                    r.shot(&g.sim, &v, &l, &fx, w, h);
                }
                println!("画一帧平均 {:.1} 毫秒，粒子 {}", t.elapsed().as_secs_f32() * 1000.0 / n(1), fx.len());
            }
            // 固定时刻画 n 帧，量显卡和处理器每一段的耗时（平均/最长，毫秒）
            "meter" => {
                let (v, l, fx) = g.render(&mut r);
                r.every = 0;
                r.shot(&g.sim, &v, &l, &fx, w, h);
                r.gpu = Default::default();
                r.every = 1;
                let mut cpu = Meter::default();
                meter::take();
                for _ in 0..n(1) as usize {
                    r.shot(&g.sim, &v, &l, &fx, w, h);
                    cpu.frame(&meter::take());
                }
                // 最后一帧的时间戳在下一次画的时候才收
                r.shot(&g.sim, &v, &l, &fx, w, h);
                println!("显卡 {}\n处理器 {}", if r.timed() { r.gpu.report() } else { "不支持计时".into() }, cpu.report());
            }
            // 按每秒 144 帧玩 n 秒，只量处理器：pace 秒 键…（w a s d run jump lmb look）。look 是一直转镜头。
            // play 一样，显卡也真的画，看一帧一共多久
            "pace" | "play" => {
                let k = |s: &str| v[2..].contains(&s);
                let ax = |a, b| k(a) as i32 as f32 - k(b) as i32 as f32;
                let i = Input { fwd: ax("w", "s"), side: ax("d", "a"), run: k("run"), jump: k("jump"), lmb: k("lmb"), look: vec2(k("look") as i32 as f32 * 0.01, 0.0), ..idle.clone() };
                if v[0] == "play" {
                    play(&mut g, &mut r, (w, h), (n(1) * 144.0) as usize, &i);
                } else {
                    pace(&mut g, &mut r, (w, h), (n(1) * 144.0) as usize, &mut |_, _| i.clone());
                }
            }
            // 贴着地面一路跑过去，看每一帧：trek 每秒几米 东 北 东 北 …
            "trek" => {
                let to: Vec<Vec2> = (2..v.len() / 2 * 2).step_by(2).map(|k| vec2(n(k), -n(k + 1))).collect();
                let mut p = to[0];
                g.sim.arrive(vec3(p.x, 0.0, p.y));
                let far: f32 = to.windows(2).map(|w| w[0].distance(w[1])).sum();
                // 量的是帧，不是人受不受得了
                g.me.harm = 0.0;
                let mut next = 1;
                pace(&mut g, &mut r, (w, h), (far / n(1) * 144.0) as usize, &mut |g, _| {
                    let q = to[next.min(to.len() - 1)];
                    if p.distance(q) < 0.5 {
                        next += 1;
                    } else {
                        let d = (q - p).normalize_or_zero();
                        p += d * n(1) / 144.0;
                        // 慢慢转过去，和人转头差不多快
                        let turn = (-d.x).atan2(-d.y) - g.me.yaw;
                        g.me.yaw += turn.sin().atan2(turn.cos()) * 0.03;
                    }
                    g.me.pos = vec3(p.x, g.sim.ground(p.x, p.y).max(0.0) + 0.95, p.y);
                    idle.clone()
                });
            }
            // 像真的开机一样：主菜单停 1 秒，点进游戏再玩 n 秒，看每一帧。open new|lab|go 秒 [run]
            "open" => {
                let path = std::mem::take(&mut g.save_path);
                g = Game::new(false);
                g.save_path = path;
                r = Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
                let run = Input { fwd: 1.0, run: true, ..idle.clone() };
                pace(&mut g, &mut r, (w, h), 144 + (n(2) * 144.0) as usize, &mut |g, k| {
                    if k == 144 {
                        g.begin(match v[1] {
                            "lab" => Goal::Lab,
                            "go" => Goal::Resume,
                            _ => Goal::New,
                        });
                    }
                    if g.mode != Mode::Title && v.contains(&"run") { run.clone() } else { idle.clone() }
                });
            }
            // GM 指令，加号当空格：gm quest+d1；gm open 只打开面板，后面的数是第几页
            "gm" if v[1] == "open" => {
                go(&mut g, &Input { gm: true, ..idle.clone() }, 0.02);
                let click = Input { mouse: {
                    let k = h as f32 / 900.0;
                    let (x, y) = lulu::game::gm::gm_at(w as f32 / k);
                    vec2(x + 24.0 + 122.0 * n(2) + 50.0, y + 80.0) * k
                }, lmb_down: true, ..idle.clone() };
                (r.ui.size, r.ui.scale) = (vec2(w as f32, h as f32), h as f32 / 900.0);
                g.ui(&mut r.ui, &click);
            }
            "gm" => {
                g.gm_run(&v[1].replace('+', " "));
                println!("{}", g.gm_said());
            }
            // 只放爆炸的画面，不炸坏东西
            "boom" => {
                let p = vec3(n(1), g.sim.ground(n(1), -n(2)) + 0.4, -n(2));
                g.sim.fx.push(Fx::Boom { p, r: n(3) });
            }
            // 真炸：blast 东 北 能量（焦）
            "blast" => {
                let p = vec3(n(1), g.sim.ground(n(1), -n(2)) + 0.8, -n(2));
                g.sim.explode(p, n(3));
            }
            // 断掉附近所有落地的柱子，看塌房：fell 东 北 半径
            "fell" => {
                let c = vec2(n(1), -n(2));
                let near = |g: &Game, i: &usize| {
                    let (p, q) = (&g.sim.parts[*i], g.sim.pos(*i));
                    p.alive && p.anchor && vec2(q.x, q.z).distance(c) < n(3)
                };
                let hit: Vec<_> = (0..g.sim.parts.len()).filter(|i| near(&g, i)).collect();
                for i in hit {
                    g.sim.remove(i);
                    go(&mut g, &idle, 0.1);
                }
            }
            // 一下抽掉所有立在地上的件：drop 东 北 半径。接着用 pace 量塌下来那几帧
            "drop" => {
                let c = vec2(n(1), -n(2));
                for i in 0..g.sim.parts.len() {
                    let q = g.sim.pos(i);
                    if g.sim.parts[i].alive && g.sim.parts[i].anchor && vec2(q.x, q.z).distance(c) < n(3) {
                        g.sim.remove(i);
                    }
                }
            }
            // 在面前敲一下：hit 材料 能量（焦），听各种材料的声音
            "hit" => {
                let mat = g.sim.lib().find(v[1]).expect("没有这种材料");
                let p = g.me.eye() + g.me.dir() * 1.5;
                g.sim.fx.push(Fx::Hit { p, mat, e: n(2) });
            }
            "splash" => {
                let y = g.sim.field.level(n(1), -n(2)).map_or(0.0, |l| l.0);
                g.sim.fx.push(Fx::Splash { p: vec3(n(1), y, -n(2)), v: n(3) });
            }
            // 摆成修好的样子再拍：mend bridge 用木板搭好桥，mend gate 拆掉矿口的铁栅
            "mend" => {
                let own = |g: &Game, i: usize, n: &str| g.sim.parts[i].alive && g.sim.ents[g.sim.parts[i].ent].name == n;
                if v[1] == "bridge" {
                    let wood = g.sim.lib().find("wood").unwrap();
                    let at = g.people.spot("gap").unwrap().at;
                    let top = (0..g.sim.parts.len()).filter(|i| own(&g, *i, "broken_bridge") && g.sim.parts[*i].size.min_element() < 0.04).map(|i| g.sim.pos(i).y).fold(-9.0, f32::max);
                    for k in 0..5 {
                        let at = vec3(at.x + (k as f32 - 2.0) * 0.33, top + 0.09, at.y);
                        g.sim.spawn_piece(wood, engine::content::geom::Shape::Box, vec3(0.15, 0.04, 2.9), rapier3d::prelude::Pose::from_translation(at), 20.0, Vec3::ZERO, 18.0);
                    }
                } else {
                    let iron = g.sim.lib().find("iron").unwrap();
                    let bars: Vec<usize> = (0..g.sim.parts.len()).filter(|i| own(&g, *i, "mine_gate") && g.sim.parts[*i].mat == iron).collect();
                    bars.into_iter().for_each(|i| g.sim.remove(i));
                }
            }
            // 把附近的水面冻到多厚，水温多少：freeze 东 北 半径 厚（米） 温度。边上薄一半
            "freeze" => {
                let c = vec2(n(1), -n(2));
                for i in 0..g.sim.field.h.len() {
                    let (d, l) = (g.sim.field.depth(i), g.sim.field.pos(i).distance(c) / n(3));
                    if l < 1.0 && d > 0.02 {
                        g.sim.field.ice[i] = (n(4) * (1.0 - 0.8 * l * l)).min(d);
                        g.sim.field.t[i] = n(5);
                    }
                }
            }
            // 等到一个村民手上有活、已经做了一会儿：busy 名字 最多几秒
            "busy" => {
                let k = g.people.npcs.iter().position(|p| p.name == v[1]).unwrap_or_else(|| panic!("没有叫 {} 的村民", v[1]));
                let mut on = 0;
                for _ in 0..(n(2) * 60.0) as usize {
                    go(&mut g, &idle, 1.0 / 59.0);
                    let m = g.manner(k);
                    on = if m.deed.is_some() || m.swing.is_some() { on + 1 } else { 0 };
                    if on > 70 {
                        break;
                    }
                }
                println!("{} 等到了：{}", v[1], on > 70);
            }
            // 门口的灯挂在哪
            "lanterns" => g.lanterns().iter().for_each(|p| println!("灯在东 {:.1} 北 {:.1} 高 {:.1}", p.x, -p.z, p.y - g.sim.ground(p.x, p.z))),
            // 凑近看一个村民：watch 名字 距离 从哪边看（度，0 是从南边）
            "watch" => {
                let p = g.people.npcs.iter().find(|p| p.name == v[1]).unwrap_or_else(|| panic!("没有叫 {} 的村民", v[1])).pos;
                let a = n(3).to_radians();
                let at = p + vec3(a.sin() * n(2), 0.5, a.cos() * n(2));
                g.cam.shot = Some((at, (p - at).normalize()));
                let k = g.people.npcs.iter().position(|p| p.name == v[1]).unwrap();
                println!("{} 在东 {:.1} 北 {:.1}，{:?}", v[1], p.x, -p.z, g.manner(k));
            }
            // 固定机位：eye 东 北 离地高 看向东 看向北 看向离地高
            "eye" => {
                let at = |g: &Game, k: usize| vec3(n(k), g.sim.ground(n(k), -n(k + 1)).max(0.0) + n(k + 2), -n(k + 1));
                let (a, b) = (at(&g, 1), at(&g, 4));
                g.cam.shot = Some((a, (b - a).normalize()));
            }
            "" => {}
            x => panic!("未知命令 {x}"),
        }
    }
}
