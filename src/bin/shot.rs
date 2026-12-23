//! 不开窗口的检查工具：按脚本操作游戏并截图。
//! 用法：shot "at 0 1; look 0 -5; tool 2; hold 3; shot a.png"
use lulu::game::{Game, Input};
use engine::base::math::*;
use engine::view::render::{all, instance, shot_format, Renderer};

fn main() {
    let script = std::env::args().nth(1).expect("缺少脚本");
    let mut g = if script.contains("island") || script.contains("title") { Game::new(false) } else { Game::lab(false) };
    g.save_path = std::env::temp_dir().join("lulu-shot.sav").to_string_lossy().into();
    g.help = false;
    g.cam.third = false;
    g.update(&Input::default(), 0.1);
    let mut r = Renderer::new(None, &instance(None, all()), Some(shot_format())).unwrap();
    println!("{}", r.adapter);
    let (mut w, mut h) = (1280u32, 720u32);
    let idle = Input::default();
    let mut last = Input::default();
    for c in script.split(';') {
        let v: Vec<&str> = c.split_whitespace().collect();
        let n = |i: usize| v.get(i).and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
        let go = |g: &mut Game, i: &Input, s: f32| {
            let mut i = i.clone();
            let (mut sum, mut max, n) = (0.0f32, 0.0f32, (s * 60.0) as usize);
            for _ in 0..n {
                let t = std::time::Instant::now();
                g.update(&i, 1.0 / 60.0);
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                sum += ms;
                max = max.max(ms);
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
            "back" => go(&mut g, &Input { fwd: -1.0, ..idle.clone() }, n(1)),
            "strafe" => go(&mut g, &Input { side: n(2), ..idle.clone() }, n(1)),
            "run" => go(&mut g, &Input { fwd: 1.0, run: true, ..idle.clone() }, n(1)),
            "jump" => go(&mut g, &Input { fwd: 1.0, jump: true, ..idle.clone() }, n(1)),
            "tool" => g.me.tool = n(1) as usize - 1,
            "hour" => g.sim.hour = n(1),
            "title" => {}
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
            "ending" => g.story.ending = Some(n(1)),
            "rain" => {
                g.sim.sky.cloud = n(1);
                g.sim.field.rain = n(2);
            }
            "wait" => go(&mut g, &idle, n(1)),
            "hold" => go(&mut g, &Input { lmb: true, lmb_down: true, ..idle.clone() }, n(1)),
            "click" => go(&mut g, &Input { lmb_down: true, ..idle.clone() }, 0.5),
            "rclick" => go(&mut g, &Input { rmb_down: true, ..idle.clone() }, 0.5),
            "walk" => go(&mut g, &Input { fwd: 1.0, ..idle.clone() }, n(1)),
            "key" => {
                let mut i = idle.clone();
                match v[1] {
                    "e" => i.take = true,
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
            "who" => println!("准星 {:?}", g.target()),
            "mouse" => last.mouse = vec2(n(1), n(2)),
            "hud" => g.hud = n(1) > 0.0,
            "size" => (w, h) = (n(1) as u32, n(2) as u32),
            "spawn" => {
                g.sim.spawn_asset(v[1], vec3(n(2), g.sim.field.ground(n(2), -n(3)) + n(4), -n(3)), 0.0).unwrap();
            }
            "shot" => {
                g.snap(&mut r, w, h, v[1], &last);
            }
            "" => {}
            x => panic!("未知命令 {x}"),
        }
    }
}
