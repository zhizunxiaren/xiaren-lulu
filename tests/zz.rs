//! 沙子化成玻璃，玻璃要慢慢凉：炉子够不够热、怎么凉才不裂，走开了也一样。
use engine::base::math::*;
use engine::world::sim::*;
use engine::world::store::{world as store, Bin};
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
/// 赤砂的一块平地，气温三十来度
const HERE: Vec3 = vec3(575.0, 0.0, -135.0);
const AWAY: Vec3 = vec3(-300.0, 0.0, -400.0);
/// 砌炉子的一段砖墙、一块两厘米厚的窗玻璃
const SRC: &str = "asset hearth_wall \"炉墙\" () { brick() anchor() translate([-0.1, -0.29, 0]) cube([0.2, 0.58, 0.8]); }
asset pane \"窗玻璃\" () { glass() translate([-0.3, -0.3, 0]) cube([0.6, 0.6, 0.02]); }";

fn desert() -> Sim {
    let mut f = lulu::content::builtin();
    f.push(("t.lulu".into(), SRC.into()));
    let pg = lulu::content::compile(&f).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(HERE);
    s.sky.hold = true;
    let top = s.ground(HERE.x, HERE.z);
    for i in s.field.around(vec2(HERE.x, HERE.z), 5.0) {
        s.field.h[i] = top;
    }
    s.reshape(HERE.with_y(top), 1.0, 0.0);
    s.run(0.5);
    s
}
fn of(s: &Sim, m: &str) -> Vec<usize> {
    let m = s.lib().find(m).unwrap();
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && s.parts[*i].mat == m && s.parts[*i].mix.is_none() && s.pos(*i).with_y(0.0).distance(HERE) < 4.0).collect()
}
/// 最大的一块玻璃：多少公斤、多少度
fn biggest(s: &Sim) -> (f32, f32) {
    let i = of(s, "glass").into_iter().max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass)).expect("没有玻璃");
    (s.parts[i].mass, s.parts[i].t)
}
/// 地上刨个浅坑，倒二十公斤玻璃液，等它凝住。返回坑底的高度
fn lens(s: &mut Sim) -> f32 {
    s.reshape(HERE.with_y(s.ground(HERE.x, HERE.z)), 1.0, -0.35);
    let low = s.ground(HERE.x, HERE.z);
    let pg = s.pg.clone();
    s.field.add_liquid(&pg.lib, HERE.with_y(low), pg.lib.find("molten_glass").unwrap(), 20.0, 1180.0);
    for _ in 0..10 {
        s.run(0.5);
        if !of(s, "glass").is_empty() {
            assert!(biggest(s).0 > 19.0, "没凝成一整块");
            return low;
        }
    }
    panic!("玻璃液没凝住");
}
fn cover(s: &mut Sim, low: f32, piles: usize) {
    for (x, z) in [(0.0, 0.0), (0.3, 0.0), (-0.3, 0.0), (0.0, 0.3), (0.0, -0.3)].into_iter().take(piles) {
        let _ = s.spawn_asset("sand_pile", vec3(HERE.x + x, low + 0.15, HERE.z + z), 0.0);
    }
}
fn water(s: &mut Sim, p: Vec3, secs: usize) {
    for _ in 0..secs * 60 {
        s.tool_water(p, -Vec3::Y, DT);
        s.step();
    }
}

fn open_air_cracks_it() {
    let mut s = desert();
    lens(&mut s);
    s.run(60.0);
    let (kg, t) = biggest(&s);
    eprintln!("敞着凉一分钟：最大一块 {kg:.1} 公斤，{t:.0} 度");
    assert!(kg < 15.0 && s.happened.contains("crack"));
}

fn buried_keeps_whole() {
    let mut s = desert();
    let low = lens(&mut s);
    s.reshape(HERE.with_y(low), 1.3, 0.5);
    let mut most = 0.0f32;
    let mut dug = 0;
    for k in 0..900 {
        s.run(1.0);
        let i = of(&s, "glass")[0];
        most = most.max(s.strained(i));
        // 凉到二百六十度挖开，剩下的敞着凉
        if dug == 0 && s.parts[i].t < 260.0 {
            dug = k;
            s.reshape(HERE.with_y(low), 1.3, -0.5);
        }
        if s.parts[i].t < 40.0 {
            eprintln!("埋着 {dug} 秒挖开，{k} 秒凉到四十度；应力最大 {most:.0}");
            break;
        }
    }
    let (kg, t) = biggest(&s);
    assert!(kg > 19.0 && t < 40.0, "{kg} 公斤 {t} 度");
    assert!(dug > 60 && most < 90.0, "{dug} {most}");
    // 露出来以后又能搬动
    let b = s.parts[of(&s, "glass")[0]].body;
    assert!(s.phys.bodies[b].is_enabled());
}

fn sand_keeps_whole() {
    for piles in [3, 5] {
        let mut s = desert();
        let low = lens(&mut s);
        cover(&mut s, low, piles);
        let mut most = 0.0f32;
        for _ in 0..240 {
            s.run(1.0);
            most = most.max(s.strained(of(&s, "glass")[0]));
        }
        let (kg, t) = biggest(&s);
        eprintln!("盖 {piles} 堆沙四分钟：{kg:.1} 公斤 {t:.0} 度，应力最大 {most:.0}");
        assert!(kg > 19.0 && most < 90.0);
    }
}
/// 三百度时挖出来，泼水或者喷寒气都会裂

fn quenching_cracks_it() {
    for cold in [false, true] {
        let mut s = desert();
        let low = lens(&mut s);
        s.reshape(HERE.with_y(low), 1.3, 0.5);
        while biggest(&s).1 > 300.0 {
            s.run(1.0);
        }
        s.reshape(HERE.with_y(low), 1.3, -0.5);
        s.run(1.0);
        assert!(biggest(&s).0 > 19.0);
        let p = s.pos(of(&s, "glass")[0]);
        if cold {
            for _ in 0..240 {
                s.tool_cold(p, DT);
                s.step();
            }
        } else {
            water(&mut s, p, 4);
        }
        let (kg, t) = biggest(&s);
        eprintln!("三百度时{}：最大一块 {kg:.1} 公斤，{t:.0} 度", if cold { "喷寒气" } else { "泼水" });
        assert!(kg < 15.0);
    }
}

fn away_is_the_same() {
    for (what, whole) in [("敞着", false), ("埋着", true), ("盖沙", true)] {
        let run = |gone: bool| {
            let mut s = desert();
            let low = lens(&mut s);
            match what {
                "埋着" => {
                    s.reshape(HERE.with_y(low), 1.3, 0.5);
                }
                "盖沙" => cover(&mut s, low, 5),
                _ => {}
            }
            s.run(3.0);
            if gone {
                let home = s.focus;
                s.journey(AWAY, 240.0);
                s.arrive(home);
                s.run(1.0);
            } else {
                s.run(241.0);
            }
            biggest(&s)
        };
        let (a, b) = (run(false), run(true));
        eprintln!("{what}四分钟：守着 {:.1} 公斤 {:.0} 度，走开 {:.1} 公斤 {:.0} 度", a.0, a.1, b.0, b.1);
        assert_eq!((a.0 > 15.0, b.0 > 15.0), (whole, whole));
        assert!(!whole || (a.1 - b.1).abs() < 80.0);
    }
}
/// 埋着的时候存档，读回来还埋在原处，挖开照样是一整块

fn saved_while_buried() {
    let mut s = desert();
    let low = lens(&mut s);
    s.reshape(HERE.with_y(low), 1.3, 0.5);
    s.run(200.0);
    let deep = s.pos(of(&s, "glass")[0]).y;
    let mut w = Bin::writer();
    store(&mut w, &mut s, true);
    let mut n = Sim::vacant(s.pg.clone(), "island");
    store(&mut Bin::reader(w.d), &mut n, true);
    n.arrive(HERE);
    n.sky.hold = true;
    n.run(20.0);
    let (kg, t) = biggest(&n);
    let y = n.pos(of(&n, "glass")[0]).y;
    eprintln!("读档以后二十秒：{kg:.1} 公斤 {t:.0} 度，高低差了 {:.2} 米", y - deep);
    assert!(kg > 19.0 && (y - deep).abs() < 0.03);
    n.reshape(HERE.with_y(low), 1.3, -0.5);
    n.run(60.0);
    assert!(biggest(&n).0 > 19.0);
}
/// 薄玻璃不怕：烤热了敞着凉也不裂

fn thin_glass_is_fine() {
    let mut s = desert();
    s.spawn_asset("pane", HERE.with_y(s.ground(HERE.x, HERE.z) + 0.02), 0.0).unwrap();
    s.run(0.5);
    let i = of(&s, "glass")[0];
    s.parts[i].t = 700.0;
    s.run(120.0);
    let (kg, t) = biggest(&s);
    assert!(kg > 17.0 && t < 200.0 && !s.happened.contains("crack"), "{kg} {t}");
}
/// 锅里二十五公斤 what，锅底下 n 堆炭（或者两份铝热），烧 secs 秒。风从 +x 吹来，砖墙的口子也朝 +x；wind 是负的就是背着风。
/// 返回世界、锅里的部件，和最多化了多少
fn kiln(what: &str, n: usize, walls: bool, wind: f32, secs: usize) -> (Sim, usize, f32) {
    let mut s = desert();
    let y = s.ground(HERE.x, HERE.z);
    let e = s.spawn_asset("cauldron", HERE.with_y(y), 0.0).unwrap();
    for k in 0..n {
        let a = k as f32 * 1.047;
        let _ = s.spawn_asset("charcoal_pile", vec3(HERE.x + 0.32 * a.cos(), y + 0.05, HERE.z + 0.32 * a.sin()), 0.0);
    }
    if n == 0 {
        for (d, up, a) in [(Vec3::X * -0.25, 0.02, "rust_pile"), (Vec3::Z * 0.25, 0.05, "aluminum_pile"), (Vec3::ZERO, 0.02, "rust_pile"), (Vec3::X * 0.2, 0.05, "aluminum_pile")] {
            let _ = s.spawn_asset(a, (HERE + d).with_y(y + up), 0.0);
        }
    }
    if walls {
        for a in 2..9 {
            let a = a as f32 * 0.628;
            let _ = s.spawn_asset("hearth_wall", HERE.with_y(y) + Quat::from_rotation_y(-a) * vec3(0.95, 0.02, 0.0), -a);
        }
    }
    s.run(1.0);
    let c = (0..s.parts.len()).find(|i| s.parts[*i].ent == e && s.parts[*i].mix.is_some()).unwrap();
    let (m, g) = (s.lib().find(what).unwrap(), s.lib().find("molten_glass").unwrap());
    let x = s.parts[c].mix.as_mut().unwrap();
    x.items.clear();
    x.add(m, 25.0);
    let mut most = 0.0f32;
    for k in 0..secs * 60 {
        if k < 720 {
            s.tool_fire(HERE.with_y(y + 0.15), DT);
        }
        s.field.wind = vec2(-wind, 0.0);
        s.step();
        most = most.max(s.parts[c].mix.as_ref().unwrap().items.iter().filter(|x| x.0 == g).map(|x| x.1).sum());
    }
    (s, c, most)
}

fn kiln_wants_wind() {
    let of = |n, walls, wind| kiln("sand", n, walls, wind, 70);
    let (_, _, windy) = of(6, true, 1.2);
    let (lee, _, shut) = of(6, true, -1.2);
    let (_, _, few) = of(3, true, 1.2);
    let left: f32 = self::of(&lee, "charcoal").iter().map(|i| lee.parts[*i].mass).sum();
    eprintln!("六堆炭砖围着：口子迎风化了 {windy:.1} 公斤，背风 {shut:.1}（炭还剩 {left:.0} 公斤）；三堆 {few:.1}");
    assert!(windy > 24.0 && shut < 1.0 && few < 1.0 && left > 25.0);
}

fn thermite_melts_it() {
    let (_, _, q) = kiln("sand", 0, false, 0.0, 20);
    eprintln!("两份铝热：化了 {q:.1} 公斤");
    assert!(q > 24.0);
}
/// 碎玻璃能重新化；锅里慢慢凉的倒出来是一整块，泼了水的是碎的

fn cullet_melts_again() {
    for wet in [false, true] {
        let (mut s, c, q) = kiln("glass", 6, true, 1.2, 100);
        assert!(q > 24.0, "碎玻璃只化了 {q}");
        while s.parts[c].t > 400.0 {
            s.run(1.0);
        }
        if wet {
            let p = s.pos(c) + Vec3::Y * 0.2;
            water(&mut s, p, 6);
        }
        s.run(120.0);
        let t = s.parts[c].t;
        // 就地放倒，不能从高处往下摔
        let b = s.parts[c].body;
        let up = s.phys.bodies[b].translation() + vec3(0.0, 0.15, 0.0);
        s.phys.bodies[b].set_translation(up, true);
        s.phys.bodies[b].set_rotation(Quat::from_rotation_z(2.0), true);
        s.run(0.5);
        let (kg, _) = biggest(&s);
        eprintln!("留在锅里凉，泼水 {wet}，裂了 {}：{t:.0} 度倒出来，最大一块 {kg:.1} 公斤", s.happened.contains("crack"));
        assert_eq!(kg > 15.0, !wet);
    }
}

#[test] fn zz(){ std::thread::scope(|t| { for lim in [300.0f32,350.0,400.0,450.0,500.0] { t.spawn(move|| {
 let mut s=desert(); let low=lens(&mut s); s.reshape(HERE.with_y(low),1.3,0.5); let mut dug=0; let mut most=0.0f32;let mut before=0.0f32; let mut l=String::new();
 for k in 0..900 { s.run(1.0); let i=*of(&s,"glass").iter().max_by(|a,b| s.parts[**a].mass.total_cmp(&s.parts[**b].mass)).unwrap(); let st=s.strained(i); if dug>0 {most=most.max(st)} else {before=before.max(st)}
  if dug==0&&s.parts[i].t<lim {dug=k; s.reshape(HERE.with_y(low),1.3,-0.5);} 
  if k%60==0 {l+=&format!(" {k}s:{:.0}",s.parts[i].t);}
  if s.parts[i].t<90.0||s.parts[i].mass<15.0 { println!("挖{lim}: 挖于{dug} 到{k}秒 {:.1}公斤 {:.0}度 前{before:.0} 后{most:.0} {l}",s.parts[i].mass,s.parts[i].t); break;} } }); }
 for w in [100.0f32,120.0,150.0,180.0,220.0] { t.spawn(move|| { let mut s=desert(); let low=lens(&mut s); s.reshape(HERE.with_y(low),1.3,0.5); while biggest(&s).1>250.0 {s.run(1.0);} s.reshape(HERE.with_y(low),1.3,-0.5); while biggest(&s).1>w {s.run(1.0);} let p=s.pos(of(&s,"glass")[0]); let mut m=0.0f32; for _ in 0..10 {water(&mut s,p,1); m=m.max(s.strained(of(&s,"glass")[0]));} let b=biggest(&s); println!("浇{w}: {:.1}公斤 {:.0}度 应力{m:.0}",b.0,b.1); }); }
 }); }
