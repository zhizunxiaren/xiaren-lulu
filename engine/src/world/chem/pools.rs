//! 地上两种液体流到一起，会反应的就反应：酸碱中和、碱水遇油成皂。锅里的见 vessel.rs。
use super::*;

/// 薄到这么多（米）就不算碰上了
const FILM: f32 = 1e-5;
/// 搅在一起的液体反应得比表面快这么多倍
const STIR: f32 = 4.0;

impl Sim {
    /// 这几格里混着的液体反应 ct 秒
    pub(super) fn pools_react(&mut self, cells: &[usize], ct: f32) {
        let pg = self.pg.clone();
        let lib = &pg.lib;
        let wet: Vec<usize> = (0..self.field.kinds.len()).filter(|k| !self.field.liq[*k].is_dry()).collect();
        for (n, &a) in wet.iter().enumerate() {
            for &b in &wet[n + 1..] {
                let (ma, mb) = (self.field.kinds[a], self.field.kinds[b]);
                let Some(&r) = lib.pair.get(&(ma, mb)) else { continue };
                let rx = &lib.reactions[r];
                let part = |m: MatId| rx.input.iter().find(|x| x.0 == m).map_or(1.0, |x| x.1);
                let (ka, kb) = (part(ma), part(mb));
                let each = [lib.get(ma).density * AREA, lib.get(mb).density * AREA];
                for &i in cells {
                    let (da, db) = (self.field.liq[a][i], self.field.liq[b][i]);
                    if da <= FILM || db <= FILM || self.field.t[i] < rx.at {
                        continue;
                    }
                    let most = (da * each[0] / ka).min(db * each[1] / kb);
                    // 剩一点点就一次反应完，不拖尾巴
                    let x = if most < 0.002 { most } else { most * (1.0 - (-rx.rate * STIR * ct).exp()) };
                    self.field.liq[a][i] = (da - x * ka / each[0]).max(0.0);
                    self.field.liq[b][i] = (db - x * kb / each[1]).max(0.0);
                    let p = self.field.pos(i);
                    let at = vec3(p.x, self.field.h[i] + self.field.depth(i) + 0.02, p.y);
                    let steam = self.field.heat(lib, i, x * rx.heat);
                    self.signs.vent(at, steam);
                    let t = self.field.t[i];
                    for (o, w) in &rx.out {
                        if lib.get(*o).phase == Phase::Liquid {
                            self.field.blend(lib, i, *o, x * w, t);
                        } else {
                            self.emit(*o, x * w, at, t);
                        }
                    }
                    self.react_event(r, at);
                }
            }
        }
    }
}
