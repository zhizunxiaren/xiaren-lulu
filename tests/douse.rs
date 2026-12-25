//! 用寒气、水灭火：明火压灭以后里头还闷着，再喷几秒才灭透。没灭透的冒着烟，过一会儿又着；灭透的不会再着。
use engine::base::math::*;
use engine::world::sim::*;
use std::sync::Arc;

const DT: f32 = 1.0 / 60.0;
struct Fire {
    s: Sim,
    v: Vec<usize>,
}
impl Fire {
    /// 空地上点着一件东西，让它烧旺
    fn new(name: &str) -> Fire {
        let mut s = Sim::empty(Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap()));
        s.sky.hold = true;
        s.field.grass.fill(0.0);
        s.field.wind = Vec2::ZERO;
        let e = s.spawn_asset(name, vec3(0.0, s.ground(0.0, 0.0), 0.0), 0.0).unwrap();
        s.run(1.0);
        let v = (0..s.parts.len()).filter(|i| s.parts[*i].ent == e).collect();
        let mut f = Fire { s, v };
        for _ in 0..180 {
            let p = f.mid();
            f.s.tool_fire(p, DT);
            f.s.step();
        }
        f.s.run(6.0);
        assert!(f.lit() > 0, "{name} 没点着");
        f
    }
    fn mid(&self) -> Vec3 {
        let l: Vec<Vec3> = self.v.iter().filter(|i| self.s.parts[**i].alive).map(|i| self.s.pos(*i)).collect();
        l.iter().sum::<Vec3>() / l.len() as f32
    }
    fn lit(&self) -> usize {
        self.s.parts.iter().filter(|p| p.alive && p.burning).count()
    }
    /// 最热的一块比着火点的一半高多少（几成）；大于 0 就看得见冒烟
    fn heat(&self) -> f32 {
        let lib = self.s.lib();
        let at = |p: &Part| lib.solo.get(&p.mat).map(|r| lib.reactions[*r].at);
        self.s.parts.iter().filter(|p| p.alive && p.mix.is_none() && p.char > 0.03).filter_map(|p| Some(p.t / at(p)? - 0.5)).fold(-1.0, f32::max)
    }
    fn chill(&mut self) {
        let p = self.mid();
        self.s.tool_cold(p, DT);
        self.s.step();
    }
    /// 一直喷，直到 done；返回几秒
    fn until(&mut self, done: impl Fn(&Fire) -> bool) -> f32 {
        for k in 0..1200 {
            if done(self) {
                return k as f32 * DT;
            }
            self.chill();
        }
        panic!("喷了二十秒也不行");
    }
}
#[test]
fn half_done_comes_back_and_done_stays_out() {
    for name in ["hay", "empty_barrel", "crate"] {
        // 明火一灭就停手（桶的铁箍还红着，会快一些）：还冒着烟，半分钟里又着起来
        let mut f = Fire::new(name);
        let flame = f.until(|f| f.lit() == 0);
        assert!(f.heat() > 0.0, "{name} 明火刚灭就凉透了");
        let mut again = 0.0;
        while f.lit() == 0 && again < 40.0 {
            assert!(f.heat() > 0.0, "{name} 看不出要复燃");
            f.s.run(0.5);
            again += 0.5;
        }
        assert!((0.5..30.0).contains(&again), "{name} 过了 {again} 秒复燃");
        // 接着喷到不冒烟：再也不着
        let mut f = Fire::new(name);
        f.until(|f| f.lit() == 0);
        let more = f.until(|f| f.heat() <= 0.0);
        eprintln!("{name}：{flame:.1} 秒压灭明火，再喷 {more:.1} 秒灭透；没灭透的 {again:.1} 秒后复燃");
        assert!((1.5..8.0).contains(&more), "{name} 再喷 {more} 秒才灭透");
        for _ in 0..60 {
            f.s.run(1.0);
            assert_eq!(f.lit(), 0, "{name} 灭透了又着");
        }
    }
}
/// 水也一样：明火一浇就没，里头闷着的热要那么多水才带得走。烧得越久要的水越多，点一下就走不管用
#[test]
fn water_has_to_soak_in() {
    let pour = |f: &mut Fire, on: &dyn Fn(&Fire) -> bool| {
        let mut t = 0.0;
        while on(f) && t < 20.0 {
            // 对准还冒着烟、最热的一块
            let hot = |i: &usize| f.s.parts[*i].alive && (f.s.parts[*i].burning || f.s.ember(*i).is_some());
            let Some(i) = f.v.iter().copied().filter(hot).max_by(|a, b| f.s.parts[*a].t.total_cmp(&f.s.parts[*b].t)) else { break };
            let p = f.s.pos(i);
            f.s.tool_water(p, -Vec3::Y, DT);
            f.s.step();
            t += DT;
        }
        t
    };
    for name in ["hay", "empty_barrel", "crate"] {
        let mut f = Fire::new(name);
        let flame = pour(&mut f, &|f| f.lit() > 0);
        let mut again = 0.0;
        while f.lit() == 0 && again < 60.0 {
            f.s.run(0.5);
            again += 0.5;
        }
        let mut times = vec![];
        for burnt in [0.0, 15.0] {
            let mut f = Fire::new(name);
            f.s.run(burnt);
            times.push(pour(&mut f, &|_| true));
            for _ in 0..60 {
                f.s.run(1.0);
                assert_eq!(f.lit(), 0, "{name} 浇透了又着");
            }
        }
        eprintln!("{name}：{flame:.1} 秒浇灭明火，停手 {again:.1} 秒后复燃；一直浇，{:.1} 秒浇透，多烧十五秒要 {:.1} 秒", times[0], times[1]);
        assert!(again < 60.0, "{name} 点一下就灭透了");
        assert!((1.0..9.0).contains(&times[0]) && times[0] > flame + 0.5, "{name} {times:?}");
    }
}
/// 走开了也一样：没灭透的接着烧掉，灭透的原样留着
#[test]
fn the_same_while_away() {
    let away = vec3(-300.0, 0.0, -400.0);
    let pg = Arc::new(lulu::content::compile(&lulu::content::builtin()).unwrap());
    let left = |done: bool, leave: bool| {
        let mut s = Sim::vacant(pg.clone(), "island");
        let home = vec3(-120.0, 0.0, -470.0);
        s.arrive(home);
        s.sky.hold = true;
        s.field.around(vec2(home.x, home.z), 12.0).into_iter().for_each(|i| s.field.grass[i] = 0.0);
        s.run(1.0);
        let e = s.spawn_asset("crate", home.with_y(s.ground(home.x, home.z)), 0.0).unwrap();
        s.run(1.0);
        let v: Vec<usize> = (0..s.parts.len()).filter(|i| s.parts[*i].ent == e).collect();
        let mid = v.iter().map(|i| s.pos(*i)).sum::<Vec3>() / v.len() as f32;
        for k in 0..960 {
            if k < 240 {
                s.tool_fire(mid, DT);
            } else if k > 480 && (done || s.parts.iter().any(|p| p.alive && p.burning)) {
                s.tool_cold(mid, DT);
            }
            s.step();
        }
        if leave {
            s.journey(away, 60.0);
            s.arrive(home);
        } else {
            s.run(60.0);
        }
        s.parts.iter().filter(|p| p.alive && s.ents[p.ent].name == "crate").fold((0.0, 0), |a, p| (a.0 + p.mass, a.1 + p.burning as usize))
    };
    for done in [false, true] {
        let (a, b) = (left(done, false), left(done, true));
        eprintln!("灭透 {done}：守着剩 {a:?}，走开剩 {b:?}");
        assert!((a.0 - b.0).abs() < 12.0 && (a.1 > 0) == (b.1 > 0) && (a.1 > 0) == !done);
    }
}
