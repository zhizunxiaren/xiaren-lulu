//! 把东西收进背包，再拿出来。收着的是原样的部件：多重、多热、多湿、烧掉多少都在，
//! 拿出来时按过去的时间补算（冰会化，热的会凉），和离开一片地方再回来用同一套算法。
use super::*;
use crate::content::matter::MatId;
use crate::world::store::Bin;

/// 收在背包里的一件东西
#[derive(Clone, Default)]
pub struct Pocketed {
    pub title: String,
    /// 最重的那种材料，用来认它是什么
    pub mat: MatId,
    pub kg: f32,
    /// 收起来时最热的地方多少度
    pub t: f32,
    /// 半长宽高（米）
    pub half: Vec3,
    /// 收起来的时刻（世界时间，秒）
    pub at: f64,
    /// 简单的外形，画图标用。位置从这件东西的中心算起
    pub ghosts: Vec<Ghost>,
    mid: Vec3,
    pub(super) blob: Vec<u8>,
}
impl Pocketed {
    /// 存档读写。材料表后来变过的，编号由 b 按名字换过来
    pub fn keep(&mut self, b: &mut Bin) {
        b.s(&mut self.title);
        let mut m = self.mat.0 as u32;
        b.u(&mut m);
        self.mat = MatId(m as u16);
        b.turn_mat(&mut self.mat);
        b.f(&mut self.kg);
        b.f(&mut self.t);
        b.v3(&mut self.half);
        b.d(&mut self.at);
        b.v3(&mut self.mid);
        let n = b.len(self.blob.len());
        self.blob.resize(n, 0);
        b.raw(&mut self.blob);
        b.turn_blob(&mut self.blob);
        let n = b.len(self.ghosts.len());
        self.ghosts.resize(n, Ghost::default());
        self.ghosts.iter_mut().for_each(|g| store::ghost(b, g));
    }
    /// 装上收好的一组，外形挪到以中心为原点
    pub(super) fn fill(&mut self, n: Nap) {
        self.blob = n.blob;
        self.ghosts = n.ghosts;
        self.ghosts.iter_mut().for_each(|g| g.pos -= self.mid);
    }
}
impl Sim {
    /// 把 i 所在的那件东西连同绑在上面的一起收走。收不了时说明原因，世界不变。
    /// 能装多重、装不装得下由调用的一方先看
    pub fn pocket(&mut self, i: usize) -> Result<Pocketed, &'static str> {
        if !self.parts[i].alive {
            return Err("已经没有了");
        }
        let one: Set<RigidBodyHandle> = [self.parts[i].body].into_iter().collect();
        let ids = self.bundles(&one).into_iter().next().ok_or("收不起来")?.1;
        if ids.iter().any(|i| self.is_fixed(*i)) {
            return Err("它是固定住的");
        }
        if ids.iter().any(|i| self.parts[*i].burning) || self.softs_on(&ids).iter().any(|k| self.softs[*k].lit.contains(&true)) {
            return Err("还在烧，收不起来");
        }
        if self.softs_on(&ids).iter().any(|k| self.softs[*k].pins.iter().any(|p| p.part.is_none())) {
            return Err("还拴在别处");
        }
        let boxes: Vec<_> = ids.iter().map(|i| self.part_aabb(*i)).collect();
        let (lo, hi) = boxes.iter().fold((Vec3::MAX, Vec3::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)));
        let kg = |m: MatId| ids.iter().filter(|i| self.parts[**i].mat == m).map(|i| self.parts[*i].mass).sum::<f32>();
        let main = ids.iter().map(|i| self.parts[*i].mat).max_by(|a, b| kg(*a).total_cmp(&kg(*b)).then(b.0.cmp(&a.0))).unwrap();
        let mut out = Pocketed {
            title: self.ents[self.parts[i].ent].title.clone(),
            mat: main,
            kg: ids.iter().map(|i| self.parts[*i].mass).sum(),
            t: ids.iter().map(|i| self.parts[*i].t).fold(f32::MIN, f32::max),
            half: (hi - lo) / 2.0,
            at: self.time,
            mid: (lo + hi) / 2.0,
            ..Default::default()
        };
        out.fill(self.nap(&ids, None));
        out.ghosts.extend(self.softs_on(&ids).iter().flat_map(|k| self.softs[*k].cords(self.lib())).map(|g| Ghost { pos: g.pos - out.mid, ..g }));
        // 摆放出来的东西被拿走了，走开再回来也不会又长出一个
        for i in &ids {
            if let Some(id) = self.ents[self.parts[*i].ent].src.take() {
                self.stream.src.remove(&id);
                self.stream.gone.insert(id);
            }
        }
        let mut hs: Vec<RigidBodyHandle> = ids.iter().map(|i| self.parts[*i].body).collect();
        hs.sort_by_key(|h| h.into_raw_parts());
        hs.dedup();
        if self.held.is_some_and(|h| hs.contains(&h)) {
            self.hold(None);
        }
        self.vanish(&hs);
        Ok(out)
    }
    /// 把收着的东西放回世界，中心放在 at，不带速度。返回它的部件；路上化光了就是空的
    pub fn unpocket(&mut self, p: Pocketed, at: Vec3) -> Vec<usize> {
        let (first, by) = (self.soft_id, at - p.mid);
        let ids = store::thaw(self, p.blob);
        let mut hs: Vec<RigidBodyHandle> = ids.iter().map(|i| self.parts[*i].body).collect();
        hs.sort_by_key(|h| h.into_raw_parts());
        hs.dedup();
        for h in hs {
            let b = &mut self.phys.bodies[h];
            b.set_translation(b.translation() + by, true);
            b.set_linvel(Vec3::ZERO, true);
            b.set_angvel(Vec3::ZERO, true);
        }
        // 碰撞体要等走一步才跟上刚体。马上有人来量它在哪，先挪过来
        self.phys.bodies.propagate_modified_body_positions_to_colliders(&mut self.phys.colliders);
        self.shift_softs(first, by);
        for id in first..self.soft_id {
            self.soft_lapse(id, (self.time - p.at) as f32);
        }
        self.lapse(ids.iter().map(|i| (*i, p.at)).collect(), &[]);
        self.detonate(&[]);
        ids.into_iter().filter(|i| self.parts[*i].alive).collect()
    }
}
