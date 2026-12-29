//! 第一章六个任务里火、水、寒气、电、酸、火药要多久见效。每一项都在真的岛上量，跑的时候打印出来。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
fn isle(x: f32, y: f32) -> Sim {
    let pg = lulu::content::compile(&lulu::content::builtin()).unwrap_or_else(|e| panic!("{}", e[0]));
    let mut s = Sim::vacant(Arc::new(pg), "island");
    s.arrive(vec3(x, 0.0, -y));
    s.sky.hold = true;
    s.run(1.0);
    s
}
fn mat<'a>(s: &'a Sim, i: usize) -> &'a str {
    &s.lib().get(s.parts[i].mat).name
}
fn name<'a>(s: &'a Sim, i: usize) -> &'a str {
    &s.ents[s.parts[i].ent].name
}
fn at(s: &Sim, x: f32, y: f32, up: f32) -> Vec3 {
    vec3(x, s.ground(x, -y) + up, -y)
}
fn pick(s: &Sim, x: f32, y: f32, r: f32, f: impl Fn(&Sim, usize) -> bool) -> Vec<usize> {
    (0..s.parts.len()).filter(|i| s.parts[*i].alive && vec2(s.pos(*i).x - x, s.pos(*i).z + y).length() < r && f(s, *i)).collect()
}
fn kg(s: &Sim, v: &[usize]) -> f32 {
    v.iter().filter(|i| s.parts[**i].alive).map(|i| s.parts[*i].mass).sum()
}
fn lit(s: &Sim, v: &[usize]) -> usize {
    v.iter().filter(|i| s.parts[**i].alive && s.parts[**i].burning).count()
}
/// 互不相干的几局分到四个线程上同时跑，结果按原来的次序排好
fn abreast<T: Send, U: Send>(jobs: Vec<T>, f: impl Fn(T) -> U + Sync) -> Vec<U> {
    let left = std::sync::Mutex::new(jobs.into_iter().enumerate());
    let mut out: Vec<(usize, U)> = std::thread::scope(|t| {
        let v: Vec<_> = (0..4)
            .map(|_| {
                t.spawn(|| {
                    let mut got = vec![];
                    loop {
                        let next = left.lock().unwrap().next();
                        let Some((k, j)) = next else { return got };
                        got.push((k, f(j)));
                    }
                })
            })
            .collect();
        v.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}
/// 一直做一件事，直到 done。返回用了几秒
fn until(s: &mut Sim, most: f32, mut act: impl FnMut(&mut Sim, usize), done: impl Fn(&Sim) -> bool) -> f32 {
    for k in 0..(most * 60.0) as usize {
        if done(s) {
            return k as f32 * DT;
        }
        act(s, k);
        s.step();
    }
    f32::INFINITY
}

#[test]
fn q1_wet_logs() {
    let camp = |s: &Sim| pick(s, 4.0, -61.0, 1.6, |s, i| mat(s, i) == "wood");
    let mut s = isle(4.0, -56.0);
    let v = camp(&s);
    eprintln!("湿柴 {} 根 {:.1} 公斤，含水 {:.2}", v.len(), kg(&s, &v), v.iter().map(|i| s.parts[*i].wet).sum::<f32>());
    let w = at(&s, 4.0, -61.0, 0.25);
    let t = until(&mut s, 90.0, |s, _| s.tool_fire(w, DT), |s| lit(s, &v) > 0);
    eprintln!("1 直接烤湿柴：{t:.1} 秒点着，事件 {:?}", s.happened);
    assert!((2.5..8.0).contains(&t) && s.happened.contains("dried"), "湿柴要先冒几秒水汽才着：{t}");
    for k in 1..=12 {
        s.run(20.0);
        eprint!(" {}秒 {}根/{:.0}公斤", k * 20, lit(&s, &v), kg(&s, &v));
    }
    eprintln!();
    // 干草、木箱引火
    for (n, up) in [("hay", 0.9), ("crate", 0.9)] {
        let mut s = isle(4.0, -56.0);
        let v = camp(&s);
        s.spawn_asset(n, at(&s, 4.0, -61.0, 0.5), 0.0).unwrap();
        s.run(1.5);
        // 箱子要多点两秒，火苗才站得住
        let w = at(&s, 4.0, -61.0, up);
        let h = pick(&s, 4.0, -61.0, 2.0, |s, i| name(s, i) == n);
        let t = until(&mut s, 30.0, |s, _| s.tool_fire(w, DT), |s| lit(s, &h) > 0);
        (0..150).for_each(|_| { s.tool_fire(w, DT); s.step() });
        let t2 = until(&mut s, 120.0, |_, _| (), |s| lit(s, &v) > 0);
        let t3 = until(&mut s, 200.0, |_, _| (), |s| lit(s, &h) == 0);
        eprintln!("1 {n} 引火：{t:.1} 秒点着，再 {t2:.1} 秒引着湿柴，{n} 再 {t3:.1} 秒烧完，柴 {} 根在烧", lit(&s, &v));
        assert!(t < 3.0 && t2 < 40.0, "{n} 引不着湿柴：{t} {t2}");
    }
}
#[test]
fn q2_ice_bridge() {
    let mut s = isle(3.6, -42.0);
    let hard = |s: &Sim, p: Vec3| s.field.ice[s.field.cell(p.x, p.z).unwrap()];
    let p = vec3(3.6, 0.0, 38.0);
    eprintln!("水深 {:.2} 米，水温 {:.0}", s.field.depth(s.field.cell(p.x, p.z).unwrap()), s.field.t[s.field.cell(p.x, p.z).unwrap()]);
    let see = until(&mut s, 30.0, |s, _| s.tool_cold(p, DT), |s| hard(s, p) > 0.01);
    let hold = until(&mut s, 30.0, |s, _| s.tool_cold(p, DT), |s| hard(s, p) >= 0.08);
    let wide = |s: &Sim| s.field.around(vec2(p.x, p.z), 2.5).into_iter().filter(|c| s.field.ice[*c] >= 0.08).count() as f32 * 0.25;
    eprintln!("2 冻水面：{see:.1} 秒见冰，再 {hold:.1} 秒能站人，那时 {:.1} 平米", wide(&s));
    assert!(see < 1.0 && see + hold < 3.0);
    (0..60).for_each(|_| { s.tool_cold(p, DT); s.step() });
    eprintln!("  再喷 1 秒 {:.1} 平米，厚 {:.2}", wide(&s), hard(&s, p));
    let t = until(&mut s, 600.0, |_, _| (), |s| hard(s, p) < 0.08);
    eprintln!("  停手后 {t:.0} 秒化到站不住");
    let mut s = isle(3.6, -42.0);
    (0..240).for_each(|_| { s.tool_cold(p, DT); s.step() });
    let t = until(&mut s, 600.0, |s, _| s.tool_fire(p, DT), |s| hard(s, p) < 0.01);
    eprintln!("  喷 4 秒的冰用火 {t:.1} 秒烧穿");
}
#[test]
fn q3_gate() {
    let g = (-36.4, 12.2);
    let bars = |s: &Sim| pick(s, g.0, g.1, 2.2, |s, i| mat(s, i) == "iron" && name(s, i) == "mine_gate");
    let up = |s: &Sim, v: &[usize]| v.iter().filter(|i| s.parts[**i].alive && s.is_fixed(**i)).count();
    // 酸
    let mut s = isle(-30.0, 8.0);
    let v = bars(&s);
    let n = up(&s, &v);
    let jar = pick(&s, -29.0, 8.6, 1.0, |s, i| name(s, i) == "acid_jar");
    let j = *jar.iter().find(|i| s.parts[**i].mix.is_some()).unwrap();
    let b = s.parts[j].body;
    let to = at(&s, g.0 + 0.9, g.1 - 0.35, 1.6);
    s.phys.bodies[b].set_translation(to, true);
    s.phys.bodies[b].set_linvel(vec3(-8.0, 0.0, 3.2), true);
    let all = kg(&s, &v);
    let salt = s.lib().find("salt").unwrap();
    let hiss = until(&mut s, 20.0, |_, _| (), |s| kg(s, &v) < all * 0.99);
    eprint!("3 酸泼铁栅（{n} 根）：{hiss:.1} 秒开始蚀；");
    let mut lasts = vec![];
    for k in 1..=12 {
        s.run(1.0);
        lasts.push(up(&s, &v));
        eprint!(" {}秒 {}根/{:.0}公斤", k, up(&s, &v), kg(&s, &v));
    }
    eprintln!(" {:?}", s.happened);
    assert!(hiss < 2.0 && lasts[0] >= n - 1 && lasts[11] <= n - 2, "酸该在几秒里一根根蚀断：{lasts:?}");
    assert!(s.parts.iter().any(|p| p.alive && p.mat == salt));
    // 火杖烧铁栅、冻脆了砸、锤子
    let mut hits = vec![];
    for (what, pre) in [("锤子", 0), ("先冻三秒", 1), ("先烧十五秒", 2)] {
        let mut s = isle(-33.0, 11.0);
        let v = bars(&s);
        let rod = *v.iter().filter(|i| s.parts[**i].mass < 12.0).min_by(|a, b| s.pos(**a).distance(at(&s, g.0, g.1, 1.3)).total_cmp(&s.pos(**b).distance(at(&s, g.0, g.1, 1.3)))).unwrap();
        let p = s.pos(rod);
        match pre {
            1 => (0..180).for_each(|_| { s.tool_cold(p, DT); s.step() }),
            2 => (0..900).for_each(|_| { s.tool_fire(p, DT); s.step() }),
            _ => {}
        }
        let t = s.parts[rod].t;
        let hp = s.parts[rod].hp;
        let mut k = 0;
        while s.parts[rod].alive && s.parts[rod].hp > 0.0 && s.is_fixed(rod) && k < 60 {
            s.tool_hit(rod, p, vec3(-1.0, 0.0, 0.4).normalize());
            s.run(0.5);
            k += 1;
        }
        eprintln!("3 {what}：铁条 {t:.0} 度，耐久 {hp:.0}，{k} 锤断一根");
        hits.push(k);
    }
    assert!(hits[1] * 2 <= hits[0] && hits[2] * 3 <= hits[0] * 2, "冻透、烧红该好砸得多：{hits:?}");
    let mut s = isle(-33.0, 11.0);
    let v = bars(&s);
    let p = at(&s, g.0, g.1, 1.0);
    for k in 1..=6 {
        (0..300).for_each(|_| { s.tool_fire(p, DT); s.step() });
        let hot = v.iter().filter(|i| s.parts[**i].alive).map(|i| s.parts[*i].t).fold(0.0, f32::max);
        eprint!(" 火烧{}秒 最热{hot:.0} 剩{}根", k * 5, up(&s, &v));
    }
    eprintln!();
    // 火药
    for zap in [false, true] {
        let mut s = isle(-30.0, 8.0);
        let v = bars(&s);
        let k = pick(&s, -25.8, 12.0, 1.0, |s, i| name(s, i) == "powder_keg" && s.parts[i].mix.is_some())[0];
        let b = s.parts[k].body;
        let to = at(&s, g.0 + 0.8, g.1 - 0.3, 0.3);
        s.phys.bodies[b].set_translation(to, true);
        s.run(1.0);
        let p = s.pos(k);
        let t = until(&mut s, 60.0, |s, n| if zap { if n % 30 == 0 { s.tool_zap(p + vec3(8.0, 1.0, 0.0), p, Some(k)) } } else { s.tool_fire(p, DT) }, |s| s.happened.contains("boom"));
        s.run(3.0);
        eprintln!("3 火药桶（{}）：{t:.1} 秒炸，栅栏剩 {} 根，门柱剩 {}", if zap { "电" } else { "火" }, up(&s, &v), pick(&s, g.0, g.1, 5.0, |s, i| mat(s, i) == "limestone" && s.is_fixed(i)).len());
    }
}
#[test]
fn q4_iron() {
    // 铝热：两堆粉挨着
    let mut s = isle(-46.0, 20.0);
    let r = pick(&s, -50.6, 23.4, 0.4, |s, i| mat(s, i) == "rust")[0];
    let a = pick(&s, -54.5, 24.0, 0.4, |s, i| mat(s, i) == "aluminum")[0];
    let b = s.parts[a].body;
    let to = s.pos(r) + vec3(0.05, 0.3, 0.0);
    s.phys.bodies[b].set_translation(to, true);
    s.run(1.0);
    let p = s.pos(r);
    let t = until(&mut s, 40.0, |s, _| s.tool_fire(p, DT), |s| s.happened.contains("thermite"));
    let iron = |s: &Sim| pick(s, p.x, -p.z, 4.0, |s, i| mat(s, i) == "iron" && name(s, i) == "iron");
    eprint!("4 铝热：烧 {t:.1} 秒起反应；");
    assert!(t < 8.0);
    for k in 1..=9 {
        s.run(4.0);
        let v = iron(&s);
        eprint!(" {}秒 铁{:.0}公斤 {:.0}度", k * 4, kg(&s, &v), v.iter().map(|i| s.parts[*i].t).fold(0.0, f32::max));
    }
    eprintln!();
    let v = iron(&s);
    if let Some(i) = v.iter().copied().max_by(|a, b| s.parts[*a].mass.total_cmp(&s.parts[*b].mass)) {
        let q = s.pos(i);
        let t = until(&mut s, 60.0, |s, _| s.tool_water(q, -Vec3::Y, DT), |s| s.parts[i].t < 60.0);
        eprintln!("  浇水 {t:.1} 秒凉到 60 度");
        assert!(t < 10.0);
    }
    // 木炭炼铁：铁匠铺的锅
    let mut s = isle(26.4, 2.0);
    let c = pick(&s, 26.4, 5.2, 1.0, |s, i| s.parts[i].mix.is_some())[0];
    let (rust, coal) = (s.lib().find("rust").unwrap(), s.lib().find("charcoal").unwrap());
    let m = s.parts[c].mix.as_mut().unwrap();
    m.add(rust, 40.0);
    m.add(coal, 8.0);
    let q = s.pos(c);
    let fe = s.lib().find("iron").unwrap();
    let has = move |s: &Sim| s.parts[c].mix.as_ref().map_or(0.0, |m| m.items.iter().filter(|x| x.0 == fe).map(|x| x.1).sum::<f32>());
    eprint!("4 木炭炼铁，火杖烧锅：");
    for k in 1..=12 {
        (0..300).for_each(|_| { s.tool_fire(q, DT); s.step() });
        eprint!(" {}秒 {:.0}度 铁{:.1}", k * 5, s.parts[c].t, has(&s));
    }
    eprintln!();
    assert!(has(&s) > 8.0, "铁锈和木炭在锅里炼不出够用的铁");
}
fn hays(s: &Sim) -> Vec<usize> {
    pick(s, 47.0, -17.0, 11.0, |s, i| mat(s, i) == "straw")
}
#[test]
fn q5_hay_fire() {
    // 火往哪边烧每次差一点：寒气换三个紧挨着的起火点，看用时居中的那次
    let mut cold = abreast(vec![("不管", 0, 0.0), ("水", 1, 0.0), ("寒气", 2, 0.0), ("寒气", 2, 0.05), ("寒气", 2, 0.1)], |(what, tool, off)| {
        let mut say = format!("5 {what}");
        let mut s = isle(47.0, -8.0);
        s.set_sky(engine::world::weather::Sky::Cloudy, true);
        let v = hays(&s);
        let all = kg(&s, &v);
        for p in [(45.2, -17.5), (46.1, -19.4)] {
            let q = at(&s, p.0 + off, p.1, 0.6);
            s.thunder(q, true);
        }
        say += &format!("：{} 垛 {all:.0} 公斤", v.len());
        let mut used = 0.0;
        for k in 1..=120 {
            for _ in 0..60 {
                if tool > 0 && k > 10 {
                    // 站着不走动，对准最近的一处一直喷
                    let f = v.iter().copied().filter(|i| s.parts[*i].alive && s.parts[*i].burning).min_by(|a, b| s.pos(*a).z.total_cmp(&s.pos(*b).z));
                    let g = s.field.around(vec2(47.0, 17.0), 11.0).into_iter().find(|c| s.field.fire[*c] > 0.0).map(|c| { let p = s.field.pos(c); vec3(p.x, s.field.h[c], p.y) });
                    if let Some(p) = f.map(|i| s.pos(i) + Vec3::Y * 0.3).or(g) {
                        used += DT;
                        if tool == 1 { s.tool_water(p, -Vec3::Y, DT) } else { s.tool_cold(p, DT) }
                    }
                }
                s.step();
            }
            if [1, 5, 10, 15, 20, 30, 45, 60, 90, 120].contains(&k) {
                let g = s.field.around(vec2(47.0, 17.0), 11.0).into_iter().filter(|c| s.field.fire[*c] > 0.0).count();
                say += &format!("；{k}秒 {}垛在烧 草火{g} 剩{:.0}", lit(&s, &v), kg(&s, &v));
            }
        }
        eprintln!("{say}；喷了 {used:.0} 秒");
        if tool == 2 {
            return Some((used, kg(&s, &v) / all));
        }
        assert!(tool == 0 || (8.0..45.0).contains(&used) && kg(&s, &v) > all * 0.5, "{what} 灭火用了 {used} 秒，剩 {}", kg(&s, &v));
        None
    }).into_iter().flatten().collect::<Vec<_>>();
    cold.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!((8.0..45.0).contains(&cold[1].0) && cold.iter().all(|c| c.1 > 0.5), "寒气灭火：{cold:?}");
}
#[test]
fn q6_beacon() {
    // 雨里塔顶烧干草、木箱
    abreast(vec!["hay", "crate"], |n| {
        let mut s = isle(5.0, 64.0);
        s.set_sky(engine::world::weather::Sky::Storm, true);
        s.run(5.0);
        let top = 4.55 + s.ground(5.0, -71.0);
        let e = s.spawn_asset(n, vec3(3.9, top + 0.1, -71.6), 0.0).unwrap();
        s.run(45.0);
        let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].ent == e).collect();
        let p = s.pos(v[0]);
        let all = kg(&s, &v);
        let t = until(&mut s, 60.0, |s, _| s.tool_fire(p, DT), |s| lit(s, &v) > 0);
        s.run(2.0);
        let l = lit(&s, &v);
        let out = until(&mut s, 300.0, |_, _| (), |s| lit(s, &v) == 0);
        eprintln!("6 暴雨里塔顶烧{n}（{all:.0} 公斤）：{t:.1} 秒点着，两秒后 {l} 处火，再 {out:.0} 秒灭，剩 {:.0} 公斤", kg(&s, &v));
        assert!(t < 5.0 && l > 0 && out > 20.0);
    });
    // 铁条接铜缆
    let mut s = isle(11.0, 63.0);
    let lamp = (0..s.parts.len()).find(|i| s.parts[*i].lamp).unwrap();
    for x in [12.8, 10.2] {
        s.spawn_asset("iron_bar", at(&s, x, 67.0, 0.5), 0.0).unwrap();
    }
    let t = until(&mut s, 30.0, |_, _| (), |s| s.parts[lamp].power > 0.0);
    eprintln!("6 两根铁条搭上铜缆：{t:.1} 秒灯亮");
    assert!(t < 2.0);
    let mut s = isle(11.0, 63.0);
    let cu = pick(&s, 8.95, 67.0, 1.0, |s, i| mat(s, i) == "copper")[0];
    let p = s.pos(cu);
    s.tool_zap(p + vec3(0.0, 1.0, 5.0), p, Some(cu));
    let t = until(&mut s, 3.0, |_, _| (), |s| s.parts[lamp].power > 0.0);
    let off = until(&mut s, 30.0, |_, _| (), |s| s.parts[lamp].power <= 0.0);
    eprintln!("6 拿法杖电铜缆：{t:.1} 秒灯亮，亮 {off:.1} 秒");
}
