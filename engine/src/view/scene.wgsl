struct Globals {
  vp: mat4x4f, ivp: mat4x4f, svp: mat4x4f,
  cam: vec4f,      // xyz, 时间
  sun: vec4f,      // 方向, 强度
  sunc: vec4f,     // 颜色, 夜晚程度
  amb: vec4f,      // 天光颜色, 灯数
  screen: vec4f,   // 宽 高 1/宽 1/高
  right: vec4f, up: vec4f,
  env: vec4f,      // 云量 雨量 地面湿度 闪光
  wind: vec4f,     // 风 xz, 是不是海岛
  org: vec4f,      // 地表窗口的角（米），在循环缓冲里的偏移（格）
  lp: array<vec4f, 16>,  // 位置, 半径
  lc: array<vec4f, 16>,
};
@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var<storage, read> field: array<vec4f>; // 每格两项：高度 深度 温度 冰 | 草 焦 湿 火
@group(0) @binding(2) var shadow_tex: texture_depth_2d;
@group(0) @binding(3) var shadow_smp: sampler_comparison;
@group(0) @binding(4) var<storage, read> liquid: array<vec4f>; // 每格液体颜色与自发光
@group(0) @binding(5) var<storage, read> zones: array<u32>;    // 每格地貌：雪 沙漠 灰 沼泽
@group(0) @binding(6) var<storage, read> far: array<vec4f>;    // 远景每 4 米一点：地面 水面 草与树 地貌
@group(1) @binding(0) var depth_tex: texture_depth_2d;

const N = 416;
const CELL = 0.5;
const SIZE = 207.5;
// 窗口里第 x 列第 z 行的数据放在哪
fn at(x: i32, z: i32) -> i32 { return ((z + i32(G.org.w)) % N) * N + (x + i32(G.org.z)) % N; }

fn h31(p: vec3f) -> f32 { var q = fract(p * 0.1031); q += dot(q, q.zyx + 31.32); return fract((q.x + q.y) * q.z); }
fn noise(p: vec3f) -> f32 {
  let i = floor(p); let f = fract(p); let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(mix(h31(i), h31(i + vec3f(1,0,0)), u.x), mix(h31(i + vec3f(0,1,0)), h31(i + vec3f(1,1,0)), u.x), u.y),
             mix(mix(h31(i + vec3f(0,0,1)), h31(i + vec3f(1,0,1)), u.x), mix(h31(i + vec3f(0,1,1)), h31(i + vec3f(1,1,1)), u.x), u.y), u.z);
}
fn fbm(p: vec3f) -> f32 { return noise(p) * 0.5 + noise(p * 2.03 + 11.0) * 0.27 + noise(p * 4.1 + 5.0) * 0.15 + noise(p * 8.3) * 0.08; }
fn qrot(q: vec4f, v: vec3f) -> vec3f { return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v); }

fn sky(d: vec3f) -> vec3f { return skyd(d, 1.0); }
fn skyd(d: vec3f, disc: f32) -> vec3f {
  let night = G.sunc.w;
  let up = clamp(d.y, 0.0, 1.0);
  let s = max(dot(d, G.sun.xyz), 0.0);
  let low = 1.0 - smoothstep(0.05, 0.5, G.sun.y);
  let zen = mix(vec3f(0.16, 0.34, 0.68), vec3f(0.17, 0.24, 0.46), low);
  let hor = mix(vec3f(0.66, 0.78, 0.88), vec3f(0.98, 0.62, 0.38), low);
  var c = mix(hor, zen, pow(up, 0.42));
  c += G.sunc.xyz * (pow(s, 900.0) * 14.0 * disc + pow(s, 24.0) * 0.22 + pow(s, 5.0) * 0.14 * low);
  let nightc = mix(vec3f(0.035, 0.05, 0.095), vec3f(0.008, 0.014, 0.036), pow(up, 0.5));
  c = mix(c, nightc, night);
  if (d.y > 0.01) {
    let p = d.xz / (d.y + 0.12) * 1.3;
    let cl = smoothstep(0.50, 0.78, fbm(vec3f(p + G.cam.w * 0.004, 3.0)));
    let lit = mix(vec3f(1.0, 0.97, 0.93), vec3f(1.0, 0.72, 0.55), low) * (0.75 + 0.5 * pow(s, 3.0));
    c = mix(c, mix(lit, vec3f(0.03, 0.035, 0.055), night), cl * smoothstep(0.01, 0.2, d.y) * 0.75);
    let st = h31(floor(d * 210.0));
    c += disc * vec3f(step(0.9975, st)) * night * (1.0 - cl) * 0.8 * smoothstep(0.02, 0.3, d.y);
  }
  // 阴天：一整层云，厚薄不匀
  let ov = G.env.x;
  if (ov > 0.01) {
    let p = d.xz / (up + 0.18);
    let k = fbm(vec3f(p * 1.1 + G.wind.xy * G.cam.w * 0.003, 7.0));
    let grey = G.amb.xyz * mix(1.25, 0.70 + 0.75 * k, smoothstep(0.0, 0.25, up)) * (1.0 - 0.25 * G.env.y);
    c = mix(c, grey, min(ov * 1.1, 0.98));
  }
  return c;
}
fn fog(c: vec3f, p: vec3f) -> vec3f {
  let v = p - G.cam.xyz; let d = length(v);
  let dir = vec3f(v.x, max(v.y, 0.0) + d * 0.04, v.z) / max(d, 0.001);
  // wind.w：沼泽里的雾气，贴着地面更浓
  let low = G.wind.w * exp(-max(p.y, 0.0) * 0.05);
  let f = 1.0 - exp(-d * (0.0013 + 0.0060 * G.env.y + 0.0085 * low));
  let far = skyd(normalize(dir), 0.0);
  return mix(c, mix(far, vec3f(dot(far, vec3f(0.3, 0.5, 0.2))) * vec3f(0.92, 1.02, 0.94), low * 0.7), f * mix(0.85, 0.95, low));
}
fn shade_shadow(p: vec3f, n: vec3f) -> f32 {
  let q = G.svp * vec4f(p + n * 0.035, 1.0);
  let uv = q.xy * vec2f(0.5, -0.5) + 0.5;
  let e = max(abs(q.x), abs(q.y));
  if (e > 0.99 || q.z > 1.0) { return 1.0; }
  var s = 0.0;
  let a = h31(vec3f(floor(p * 90.0))) * 6.28;
  for (var i = 0; i < 8; i++) {
    let r = sqrt((f32(i) + 0.5) / 8.0) * 1.9 / 2048.0;
    let t = a + f32(i) * 2.4;
    s += textureSampleCompareLevel(shadow_tex, shadow_smp, uv + vec2f(cos(t), sin(t)) * r, q.z - 0.0006);
  }
  return mix(s / 8.0, 1.0, smoothstep(0.85, 0.99, e));
}
struct Surf { alb: vec3f, rough: f32, metal: f32, emit: vec3f, trans: f32 };
fn light(p: vec3f, n: vec3f, s: Surf) -> vec3f {
  let v = normalize(G.cam.xyz - p);
  let f0 = mix(vec3f(0.04), s.alb, s.metal);
  let dif = s.alb * (1.0 - s.metal);
  let sh = shade_shadow(p, n);
  let l = G.sun.xyz;
  let nl = max(dot(n, l), 0.0);
  let wrap = max((dot(n, l) + 0.45) / 1.45, 0.0) * s.trans;
  let hv = normalize(l + v);
  let a = max(s.rough * s.rough, 0.02);
  let nh = max(dot(n, hv), 0.0);
  let d = a * a / (3.14159 * pow(nh * nh * (a * a - 1.0) + 1.0, 2.0));
  let fr = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, hv), 0.0), 5.0);
  var c = G.sunc.xyz * G.sun.w * sh * (dif * max(nl, wrap) + fr * min(d, 40.0) * 0.25 * nl * (1.0 - smoothstep(0.7, 0.95, s.rough)));
  let hemi = mix(vec3f(0.30, 0.26, 0.20), vec3f(1.0), n.y * 0.5 + 0.5);
  c += dif * G.amb.xyz * hemi;
  let r = reflect(-v, n);
  let fe = f0 + (max(vec3f(1.0 - s.rough), f0) - f0) * pow(1.0 - max(dot(n, v), 0.0), 5.0);
  let env = mix(skyd(vec3f(r.x, abs(r.y) + 0.02, r.z), 0.0), G.amb.xyz, s.rough);
  c += fe * env * max(1.0 - s.rough * 1.15, 0.0);
  var pl = vec3f(0.0);
  for (var i = 0; i < i32(G.amb.w); i++) {
    let q = G.lp[i].xyz - p; let dd = length(q); let rr = G.lp[i].w;
    if (dd > rr) { continue; }
    let ld = q / max(dd, 0.01);
    let at = pow(1.0 - dd / rr, 2.0) / (1.1 + dd * dd);
    let hh = normalize(ld + v);
    let sp = pow(max(dot(n, hh), 0.0), mix(60.0, 6.0, s.rough)) * (1.0 - s.rough) * 0.6;
    pl += G.lc[i].xyz * at * (dif * max((dot(n, ld) + 0.15) / 1.15, 0.0) + f0 * sp * 4.0);
  }
  c += pl / (1.0 + max(pl.x, max(pl.y, pl.z)) * 0.8);
  return c + s.emit;
}
fn blackbody(t: f32) -> vec3f {
  let x = clamp((t - 480.0) / 1500.0, 0.0, 1.0);
  return vec3f(1.0, 0.02 + x * 0.85, x * x * 0.7) * pow(x, 1.4) * 9.0 * step(480.0, t);
}

// ───────── 部件 ─────────
struct Inst {
  @location(4) pt: vec4f,   // 位置, 收分
  @location(5) q: vec4f,
  @location(6) sl: vec4f,   // 半尺寸, 外观
  @location(7) ct: vec4f,   // 颜色, 温度
  @location(8) st: vec4f,   // 湿, 焦, 种子, 亮
};
struct VO {
  @builtin(position) clip: vec4f,
  @location(0) p: vec3f, @location(1) n: vec3f, @location(2) l: vec3f,
  @location(3) @interpolate(flat) look: u32,
  @location(4) @interpolate(flat) ct: vec4f,
  @location(5) @interpolate(flat) st: vec4f,
  @location(6) ln: vec3f,
};
fn place(v: vec3f, n: vec3f, ins: vec3f, i: Inst) -> VO {
  var o: VO;
  let look = u32(i.sl.w + 0.5);
  var s = i.sl.xyz;
  let bev = min(0.018, min(s.x, min(s.y, s.z)) * 0.35);
  var l = v * s - ins * bev;
  var nn = n;
  if (i.pt.w < 1.5) { // 圆柱收分；盒子和球传 2
    let k = mix(1.0, i.pt.w, v.y * 0.5 + 0.5);
    l = vec3f(l.x * k, l.y, l.z * k);
    if (abs(n.y) < 0.5) { nn = normalize(vec3f(n.x / s.x, (1.0 - i.pt.w) * 0.5 / s.y, n.z / s.z)); }
  } else if (i.pt.w > 2.5) { nn = normalize(n / s * min(s.x, min(s.y, s.z))); }
  if (look == 5u) {
    // 叶丛：轮廓起伏并随风摆动
    let w = noise(l * 3.1 + i.st.z * 40.0) - 0.5;
    // 按位置而不是法线推，棱边两侧才不会裂开
    let out = select(l, vec3f(l.x, 0.0, l.z), i.pt.w < 1.5);
    l += out / max(length(out), 0.02) * w * min(s.x, 0.8) * 0.45;
    let world = i.pt.xyz + qrot(i.q, l);
    l += vec3f(sin(G.cam.w * 1.3 + world.x * 0.7 + world.y), 0.0, cos(G.cam.w * 1.1 + world.z * 0.8)) * (0.012 + 0.012 * length(G.wind.xy)) * clamp(3.4 - i.pt.w, 0.0, 1.0);
    nn = normalize(nn + vec3f(noise(l * 5.0), noise(l * 5.0 + 9.0), noise(l * 5.0 + 17.0)) * 1.3 - 0.65);
  } else if (look == 8u) {
    l += nn * (noise(l * 14.0 + i.st.z * 30.0) - 0.5) * min(s.x, 0.4) * 0.16;
  } else if (look == 2u && i.pt.w > 2.5) {
    l += nn * (noise(l * 2.2 + i.st.z * 30.0) - 0.5) * s.x * 0.22;
    nn = normalize(nn + (vec3f(noise(l * 3.0), noise(l * 3.0 + 9.0), noise(l * 3.0 + 17.0)) - 0.5) * 0.7);
  }
  o.p = i.pt.xyz + qrot(i.q, l);
  o.n = qrot(i.q, nn);
  o.clip = G.vp * vec4f(o.p, 1.0);
  o.l = l + i.st.z * 17.0; o.ln = nn; o.look = look; o.ct = i.ct; o.st = i.st;
  return o;
}
@vertex fn vs_part(@location(0) v: vec3f, @location(1) n: vec3f, @location(2) ins: vec3f, i: Inst) -> VO { return place(v, n, ins, i); }
@vertex fn vs_shadow(@location(0) v: vec3f, @location(1) n: vec3f, @location(2) ins: vec3f, i: Inst) -> @builtin(position) vec4f {
  return G.svp * vec4f(place(v, n, ins, i).p, 1.0);
}
fn surface(o: VO) -> Surf {
  var s: Surf;
  let look = o.look; let wet = o.st.x; let ch = o.st.y;
  var c = pow(mix(vec3f(dot(o.ct.xyz, vec3f(0.3, 0.55, 0.15))), o.ct.xyz, 0.84), vec3f(1.75)) * (0.86 + 0.28 * o.st.z);
  let l = o.l; let ln = abs(o.ln);
  s.rough = 0.85; s.metal = 0.0; s.trans = 0.0;
  switch look {
    case 1u: { // 木纹沿最长方向近似取 x/y
      var q = l; if (ln.y > 0.7) { q = l.xzy; }
      let g = noise(vec3f(q.x * 7.0, q.y * 34.0, q.z * 34.0)) * 0.6 + noise(vec3f(q.x * 2.0, q.y * 90.0, q.z * 90.0)) * 0.4;
      c *= 0.68 + 0.6 * g; s.rough = 0.78;
      c *= 1.0 - 0.35 * smoothstep(0.72, 0.8, noise(l * 6.0));
    }
    case 2u: { let g = fbm(l * 3.0); c *= 0.42 + 1.05 * g; c *= 1.0 - 0.35 * smoothstep(0.06, 0.0, abs(noise(l * 2.6) - 0.5)); c = mix(c, c * vec3f(0.80, 0.92, 0.70), smoothstep(0.55, 0.75, noise(l * 1.7 + 4.0)) * max(o.n.y, 0.0)); s.rough = 0.92; }
    case 3u: { let g = noise(l * vec3f(9.0, 60.0, 9.0)); c *= 0.94 + 0.1 * g; s.metal = 0.85; s.rough = 0.38 + 0.25 * noise(l * 11.0); }
    case 4u: { s.rough = 0.06; }
    case 5u: { c *= 0.55 + 0.9 * noise(l * 7.0); c = mix(c, c * vec3f(1.35, 1.18, 0.6), noise(l * 1.3) * 0.5); s.trans = 0.5; s.rough = 0.8; }
    case 6u: { c *= 0.8 + 0.25 * step(0.5, fract(l.x * 60.0)) + 0.15 * noise(l * 80.0); s.rough = 0.95; }
    case 7u: { c *= 0.62 + 0.7 * fbm(l * 6.0); s.rough = 0.93; }
    case 8u: { c *= 0.7 + 0.5 * h31(floor(l * 130.0)) ; s.rough = 0.9; }
    case 9u: { let g = fbm(l * 2.5); c = mix(c * 0.75, vec3f(0.95, 0.98, 1.0), smoothstep(0.5, 0.75, g)); s.rough = 0.16; s.trans = 0.6; }
    case 10u: { s.rough = 0.08; }
    case 11u: { c = pow(o.ct.xyz, vec3f(1.7)) * 1.08; s.rough = 0.30; } // 光面塑料：颜色干净，没有纹理
    default: { c *= 0.85 + 0.25 * fbm(l * 8.0); }
  }
  let burnt = noise(l * 9.0);
  let k = smoothstep(burnt * 0.7, burnt * 0.7 + 0.3, ch);
  c = mix(c, vec3f(0.022, 0.019, 0.017) * (0.7 + burnt), k);
  c *= 1.0 - wet * 0.45; s.rough = mix(s.rough, 0.22, wet * 0.7);
  let t = o.ct.w;
  let frost = smoothstep(0.0, -25.0, t) * step(f32(look), 8.5);
  c = mix(c, vec3f(0.86, 0.93, 0.98), frost * (0.45 + 0.4 * noise(l * 16.0)));
  // 高温发光；木炭表面的余烬有明暗
  var e = blackbody(t);
  if (look != 3u && look != 10u) { e *= pow(noise(l * 13.0 + vec3f(0.0, -G.cam.w * 0.35, 0.0)), 2.0) * 1.3 * (0.12 + k); }
  s.emit = e + o.ct.xyz * o.st.w * 7.0;
  s.alb = c;
  return s;
}
@fragment fn fs_part(o: VO) -> @location(0) vec4f {
  return vec4f(fog(light(o.p, normalize(o.n), surface(o)), o.p), 1.0);
}
@fragment fn fs_glass(o: VO) -> @location(0) vec4f {
  let n = normalize(o.n); let v = normalize(G.cam.xyz - o.p);
  let f = 0.05 + 0.95 * pow(1.0 - abs(dot(n, v)), 4.0);
  var s: Surf; s.alb = o.ct.xyz * 0.15; s.rough = 0.08; s.emit = blackbody(o.ct.w) * 0.6 + o.ct.xyz * o.st.w * 7.0;
  let c = light(o.p, n, s) + sky(reflect(-v, n)) * f * 0.6;
  let a = clamp(0.20 + f * 0.6 + o.st.y * 0.6 + o.st.w, 0.0, 1.0);
  return vec4f(c * a, a);
}

// ───────── 地面 ─────────
struct TO { @builtin(position) clip: vec4f, @location(0) p: vec3f, @location(1) n: vec3f, @location(2) s: vec4f, @location(3) t: f32, @location(4) z: vec4f };
// 没有远景时，最外一圈的点拉到远处，地面一直铺到地平线
fn rim(i: i32) -> f32 { return f32(i) * CELL + (1.0 - G.wind.z) * (select(0.0, -1600.0, i == 0) + select(0.0, 1600.0, i == N - 1)); }
fn place_at(x: i32, z: i32) -> vec2f { return vec2f(rim(x), rim(z)) + G.org.xy; }
fn cellh(x: i32, z: i32) -> f32 { return field[at(clamp(x, 0, N - 1), clamp(z, 0, N - 1)) * 2].x; }
fn is_rim(x: i32, z: i32) -> bool { return x == 0 || z == 0 || x == N - 1 || z == N - 1; }
@vertex fn vs_ground(@builtin(vertex_index) i: u32) -> TO {
  var o: TO; let x = i32(i) % N; let z = i32(i) / N; let j = at(x, z);
  let a = field[j * 2]; let xz = place_at(x, z);
  // 边上垂下去一截，遮住和远景的接缝
  o.p = vec3f(xz.x, a.x - select(0.0, 5.0 * G.wind.z, is_rim(x, z)), xz.y);
  o.n = normalize(vec3f(cellh(x - 1, z) - cellh(x + 1, z), 2.0 * CELL, cellh(x, z - 1) - cellh(x, z + 1)));
  o.s = field[j * 2 + 1]; o.t = select(a.z, 18.0, a.y > 0.02); o.z = unpack4x8unorm(zones[j]);
  o.clip = G.vp * vec4f(o.p, 1.0);
  return o;
}
// 地面的样子，近处和远景共用。s：草 焦 湿 火；f：细节的疏密，远处细节放大免得闪
fn soil(p: vec3f, n0: vec3f, s0: vec4f, z: vec4f, t: f32, f: f32) -> array<vec3f, 3> {
  let q = p * f;
  let a = fbm(q * 1.3); let b = noise(q * 9.0); let g = noise(q * 38.0 * min(f + 0.2, 1.0));
  let e = 0.02;
  var n = normalize(n0 + vec3f(noise(q * 9.0 + vec3f(e * 9.0, 0, 0)) - b, 0.0, noise(q * 9.0 + vec3f(0, 0, e * 9.0)) - b) * 0.9);
  let dirt = mix(vec3f(0.235, 0.165, 0.105), vec3f(0.36, 0.275, 0.185), a) * (0.8 + 0.3 * g);
  var grass = mix(vec3f(0.115, 0.17, 0.045), vec3f(0.25, 0.27, 0.085), a) * (0.72 + 0.5 * b);
  grass = mix(grass, grass * vec3f(0.60, 0.58, 0.62), z.w);
  let rock = mix(vec3f(0.24, 0.215, 0.18), vec3f(0.36, 0.33, 0.28), a) * (0.8 + 0.4 * b);
  var c = mix(dirt, vec3f(0.115, 0.095, 0.06) * (0.7 + 0.6 * a), z.w);
  // 沙漠：风吹出的细纹
  let rip = 0.5 + 0.5 * sin((p.x * 0.8 + p.z * 0.5 + noise(p * 0.35) * 5.0) * 4.0);
  let dune = mix(vec3f(0.44, 0.27, 0.125), vec3f(0.56, 0.38, 0.19), a) * (0.86 + 0.10 * g + 0.10 * rip * f);
  c = mix(c, dune, z.y);
  // 火山灰地：黑里透一点红
  c = mix(c, mix(vec3f(0.045, 0.042, 0.042), vec3f(0.13, 0.105, 0.095), a) * (0.8 + 0.4 * g), z.z);
  c = mix(c, grass, smoothstep(0.12, 0.45, s0.x + (b - 0.5) * 0.3));
  let steep = smoothstep(0.80, 0.62, n0.y + (a - 0.5) * 0.15);
  c = mix(c, mix(mix(rock, vec3f(0.36, 0.155, 0.075) * (0.65 + 0.5 * a + 0.25 * sin(p.y * 2.3 + a * 3.0)), z.y), vec3f(0.085, 0.078, 0.078) * (0.7 + 0.7 * b), z.z), steep);
  // 碎石
  let pb = smoothstep(0.82, 0.88, noise(q * 10.5 + 40.0)) * (1.0 - smoothstep(0.1, 0.4, s0.x)) * (1.0 - z.y);
  c = mix(c, vec3f(0.30, 0.27, 0.23) * (0.7 + 0.5 * g) * (1.0 - 0.6 * z.z), pb * 0.7);
  // 海岛的沙滩，越靠近水线越湿
  if (G.wind.z > 0.5) {
    let sand = mix(vec3f(0.42, 0.34, 0.22), vec3f(0.56, 0.47, 0.32), a) * (0.82 + 0.28 * g);
    let k = smoothstep(1.35, 0.55, p.y + (a - 0.5) * 1.1) * (1.0 - smoothstep(0.15, 0.5, s0.x)) * smoothstep(0.62, 0.80, n0.y) * (1.0 - z.w * 0.8);
    c = mix(c, sand, k);
    c *= 1.0 - 0.40 * smoothstep(0.32, 0.05, p.y + (b - 0.5) * 0.12) * k;
  } else if (p.y < -0.25) { c = mix(c, vec3f(0.30, 0.27, 0.19) * (0.7 + 0.5 * b), smoothstep(-0.2, -0.6, p.y)); }
  // 积雪：陡坡挂不住，被烤热的地方会化开
  let snow = smoothstep(0.35, 0.65, z.x + (a - 0.5) * 0.3) * smoothstep(0.60, 0.78, n0.y + (b - 0.5) * 0.1) * smoothstep(6.0, 0.0, t);
  c = mix(c, vec3f(0.52, 0.57, 0.65) * (0.92 + 0.10 * g), snow);
  n = normalize(mix(n, n0, snow * 0.6));
  c = mix(c, vec3f(0.03, 0.027, 0.025), clamp(s0.y * (0.7 + 0.6 * b), 0.0, 0.93));
  let w = clamp(max(s0.z, G.env.z * (1.0 - snow)), 0.0, 1.0); c *= 1.0 - 0.42 * w;
  return array<vec3f, 3>(c, n, vec3f(mix(0.95 - 0.2 * snow, 0.35, w * 0.7), 0.0, 0.0));
}
@fragment fn fs_ground(o: TO) -> @location(0) vec4f {
  let k = soil(o.p, normalize(o.n), o.s, o.z, o.t, 1.0);
  var s: Surf; s.alb = k[0]; s.rough = k[2].x; s.emit = blackbody(o.t) * 0.6;
  return vec4f(fog(light(o.p, k[1], s), o.p), 1.0);
}

// ───────── 远景 ─────────
struct RO { @builtin(position) clip: vec4f, @location(0) p: vec3f, @location(1) n: vec3f, @location(2) s: vec4f, @location(3) z: vec4f, @location(4) d: f32 };
fn far_at(p: vec2f) -> vec4f {
  let i = vec2i(round(p / 4.0)) + 256;
  // 世界以外是深海
  if (any(i < vec2i(0)) || any(i >= vec2i(512))) { return vec4f(-3.4, 0.0, 0.0, 0.0); }
  return far[i.y * 512 + i.x];
}
@vertex fn vs_far(@builtin(vertex_index) i: u32, @location(0) node: vec4f) -> RO {
  var o: RO; let q = vec2i(i32(i % 19u), i32(i / 19u)) - 1; let c = clamp(q, vec2i(0), vec2i(16));
  let xz = node.xy + vec2f(c) * node.z;
  let f = far_at(xz); let y = max(f.x, f.y);
  let e = 4.0;
  o.n = normalize(vec3f(far_at(xz - vec2f(e, 0)).x - far_at(xz + vec2f(e, 0)).x, 2.0 * e, far_at(xz - vec2f(0, e)).x - far_at(xz + vec2f(0, e)).x));
  o.p = vec3f(xz.x, y - select(0.0, node.z * 1.5 + 1.0, any(q != c)), xz.y);
  let soot = floor(f.z / 16.0); let r = f.z - soot * 16.0;
  o.s = vec4f(fract(r), soot / 8.0, floor(r) / 8.0, 0.0);
  o.z = unpack4x8unorm(bitcast<u32>(f.w)); o.d = f.y - f.x;
  o.clip = G.vp * vec4f(o.p, 1.0);
  return o;
}
@fragment fn fs_far(o: RO) -> @location(0) vec4f {
  let l = o.p.xz - G.org.xy;
  if (all(l > vec2f(1.0)) && all(l < vec2f(SIZE - 1.0))) { discard; }
  let dist = distance(o.p, G.cam.xyz);
  if (o.d > 0.0) {
    // 水面：看不见底，主要是天的倒影
    let v = normalize(G.cam.xyz - o.p);
    let w = p2(o.p.xz, G.cam.w) / (1.0 + dist * 0.06);
    let n = normalize(vec3f(w.x, 1.0, w.y));
    let shore = smoothstep(2.2, 0.0, o.d);
    var s: Surf; s.alb = mix(vec3f(0.0085, 0.044, 0.051), vec3f(0.05, 0.085, 0.075), shore); s.rough = 0.06;
    let cold = smoothstep(0.3, 0.6, o.z.x);
    s.alb = mix(s.alb, vec3f(0.66, 0.78, 0.86), cold); s.rough = mix(s.rough, 0.3, cold);
    return vec4f(fog(light(o.p, n, s), o.p), 1.0);
  }
  let k = soil(o.p, normalize(o.n), vec4f(o.s.xy, 0.0, 0.0), o.z, 18.0 - 30.0 * o.z.x, mix(0.45, 0.07, smoothstep(90.0, 400.0, dist)));
  // 太远而不画出来的树林，用颜色表示
  let wood = o.s.z * smoothstep(380.0, 520.0, dist) * (1.0 - max(o.z.y, o.z.z)) * smoothstep(1.0, 2.5, o.p.y) * smoothstep(0.7, 0.85, o.n.y);
  var s: Surf; s.alb = mix(k[0], vec3f(0.045, 0.075, 0.03) * (0.7 + 0.6 * noise(o.p * 0.11)) + vec3f(0.25, 0.27, 0.30) * o.z.x, wood * 0.8);
  s.rough = 0.95;
  return vec4f(fog(light(o.p, k[1], s), o.p), 1.0);
}

// ───────── 草 ─────────
struct GO { @location(9) sw: f32, @builtin(position) clip: vec4f, @location(0) p: vec3f, @location(1) k: f32, @location(2) r: vec2f };
@vertex fn vs_grass(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> GO {
  var o: GO; let W = 150; let sp = 0.23;
  let g = vec2f(f32(i32(ii) % W - W / 2), f32(i32(ii) / W - W / 2));
  let b = (floor(G.cam.xz / sp) + g) * sp;
  let r = h31(vec3f(b.x * 7.1, b.y * 5.3, 1.0)); let r2 = h31(vec3f(b.y * 9.7, b.x * 3.1, 7.0));
  let xz = b + (vec2f(r, r2) - 0.5) * sp * 1.6;
  let u = (xz - G.org.xy) / CELL; let c = vec2i(floor(u)); let f = fract(u);
  if (any(c < vec2i(0)) || any(c >= vec2i(N - 1))) { o.clip = vec4f(0, 0, -9, 1); return o; }
  let i0 = at(c.x, c.y); let i1 = at(c.x + 1, c.y); let i2 = at(c.x, c.y + 1); let i3 = at(c.x + 1, c.y + 1);
  let h = mix(mix(field[i0 * 2].x, field[i1 * 2].x, f.x), mix(field[i2 * 2].x, field[i3 * 2].x, f.x), f.y);
  let gr = mix(mix(field[i0 * 2 + 1].x, field[i1 * 2 + 1].x, f.x), mix(field[i2 * 2 + 1].x, field[i3 * 2 + 1].x, f.x), f.y);
  let d = distance(xz, G.cam.xz);
  let hgt = (0.13 + 0.24 * r) * smoothstep(0.25, 0.8, gr) * (1.0 - smoothstep(13.0, 17.0, d));
  if (hgt < 0.02) { o.clip = vec4f(0, 0, -9, 1); return o; }
  let blade = i32(vi) / 3; let v = i32(vi) % 3;
  let ang = r2 * 6.28 + f32(blade) * 2.1;
  let dir = vec2f(cos(ang), sin(ang)); let side = vec2f(-dir.y, dir.x);
  let wind = sin(G.cam.w * 1.7 + xz.x * 0.6 + xz.y * 0.4) * 0.3 + sin(G.cam.w * 3.1 + r * 9.0) * 0.12 + G.wind.x * 0.05 + sin(G.cam.w * 4.0 + xz.x * 0.35) * length(G.wind.xy) * 0.04;
  var p = vec3f(xz.x, h, xz.y) + vec3f(dir.x, 0.0, dir.y) * 0.03;
  if (v == 2) { p += vec3f(dir.x * 0.35 + wind, 1.0, dir.y * 0.35 + wind * 0.4) * hgt; o.k = 1.0; }
  else { let w = (f32(v) - 0.5) * 0.032; p += vec3f(side.x * w, -0.01, side.y * w); o.k = 0.0; }
  o.sw = unpack4x8unorm(zones[i0]).w;
  o.p = p; o.r = vec2f(r, field[i0 * 2 + 1].y); o.clip = G.vp * vec4f(p, 1.0);
  return o;
}
@fragment fn fs_grass(o: GO) -> @location(0) vec4f {
  var s: Surf;
  let c = mix(vec3f(0.12, 0.17, 0.045), mix(vec3f(0.30, 0.36, 0.10), vec3f(0.46, 0.41, 0.16), o.r.x), o.k);
  s.alb = mix(c * mix(vec3f(1.0), vec3f(0.62, 0.62, 0.66), o.sw), vec3f(0.03), clamp(o.r.y, 0.0, 0.9)); s.rough = 0.8; s.trans = 0.6;
  return vec4f(fog(light(o.p, vec3f(0.0, 1.0, 0.0), s), o.p), 1.0);
}

// ───────── 天空 ─────────
struct FO { @builtin(position) clip: vec4f, @location(0) uv: vec2f };
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> FO {
  var o: FO; let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  o.clip = vec4f(p * 2.0 - 1.0, 1.0, 1.0); o.uv = vec2f(p.x, 1.0 - p.y); return o;
}
fn unproject(uv: vec2f, z: f32) -> vec3f { let q = G.ivp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0); return q.xyz / q.w; }
@fragment fn fs_sky(o: FO) -> @location(0) vec4f { return vec4f(sky(normalize(unproject(o.uv, 1.0) - G.cam.xyz)), 1.0); }

// ───────── 液面 ─────────
struct WO { @builtin(position) clip: vec4f, @location(0) p: vec3f, @location(1) d: f32, @location(2) c: vec4f, @location(3) ice: f32, @location(4) near: f32 };
@vertex fn vs_water(@builtin(vertex_index) i: u32) -> WO {
  var o: WO; let x = i32(i) % N; let z = i32(i) / N; let i0 = at(x, z);
  let a = field[i0 * 2]; o.d = a.y; o.c = liquid[i0]; o.ice = a.w;
  var y = a.x + a.y; o.near = 1.0;
  if (a.y < 0.002) {
    // 岸边取相邻液面高度，让水面切进地形
    var sum = 0.0; var n = 0.0; var c = vec4f(0.0);
    for (var k = 0; k < 9; k++) {
      let j = at(clamp(x + k % 3 - 1, 0, N - 1), clamp(z + k / 3 - 1, 0, N - 1));
      if (field[j * 2].y >= 0.002) { sum += field[j * 2].x + field[j * 2].y; n += 1.0; c += liquid[j]; }
    }
    if (n > 0.0) { y = min(sum / n, a.x + 0.02) ; o.c = c / n; } else { y = a.x - 0.05; o.near = 0.0; }
    if (n > 0.0 && sum / n < a.x) { y = sum / n; }
  }
  let xz = place_at(x, z); o.p = vec3f(xz.x, y, xz.y);
  o.clip = G.vp * vec4f(o.p, 1.0); return o;
}
fn eye(z: f32) -> f32 { return 0.05 * 2600.0 / (2600.0 - z * 2599.95); }
@fragment fn fs_water(o: WO) -> @location(0) vec4f {
  let v = normalize(G.cam.xyz - o.p); let t = G.cam.w;
  let zs = eye(textureLoad(depth_tex, vec2i(o.clip.xy), 0)); let zw = eye(o.clip.z);
  let thick = max(zs - zw, 0.0) * 0.8;
  if (o.near < 0.5 || (o.d < 0.0015 && thick < 0.002)) { discard; }
  let glow = o.c.w;
  let ice = smoothstep(0.01, 0.045, o.ice);
  let film = smoothstep(0.0, 0.06, o.d);
  let w = p2(o.p.xz, t) / (1.0 + distance(G.cam.xyz, o.p) * 0.06) * (1.0 - ice) * film;
  var n = normalize(vec3f(w.x, 1.0, w.y));
  if (ice > 0.0) { n = normalize(n + (vec3f(noise(o.p * 7.0), 0.5, noise(o.p * 7.0 + 9.0)) - 0.5) * 0.25 * ice); }
  let f = 0.03 + 0.97 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
  var s: Surf; s.alb = o.c.xyz * 0.6; s.rough = mix(0.06, 0.2, ice);
  var a = clamp(1.0 - exp(-thick * mix(2.6, 8.0, step(o.c.z, 0.1))), 0.0, 0.95);
  a = max(a, 0.32 * film);
  var c = light(o.p, n, s);
  // 岸边泡沫
  let foam = (1.0 - smoothstep(0.0, 0.12, thick)) * smoothstep(0.35, 0.7, noise(vec3f(o.p.xz * 7.0, t * 0.6))) * film;
  c = mix(c, vec3f(0.8) * (G.amb.xyz + G.sunc.xyz * G.sun.w * 0.35), foam * 0.5 * (1.0 - glow)); a = max(a, foam * 0.5);
  let crack = smoothstep(0.03, 0.0, abs(noise(o.p * 2.3) - 0.5)) + smoothstep(0.02, 0.0, abs(noise(o.p * 5.1 + 7.0) - 0.5)) * 0.5;
  s.alb = mix(vec3f(0.62, 0.78, 0.87), vec3f(0.92, 0.96, 0.99), clamp(crack + fbm(o.p * 3.0) * 0.5, 0.0, 1.0)); s.trans = 0.4;
  c = mix(c, light(o.p, n, s), ice); a = mix(a, 0.93, ice);
  if (glow > 0.0) { c = blackbody(1500.0) * (0.35 + 0.9 * pow(fbm(vec3f(o.p.xz * 3.0, t * 0.15)), 2.0) * 3.0) * glow; a = mix(a, 1.0, glow); }
  a = max(a, f * film);
  return vec4f(fog(c, o.p) * a, a);
}
fn p2(p: vec2f, t: f32) -> vec2f {
  let a = vec3f(p * 1.6, t * 0.45); let b = vec3f(p * 4.3 + 7.0, t * 0.8);
  return vec2f(noise(a) - noise(a + vec3f(0.12, 0, 0)), noise(a) - noise(a + vec3f(0, 0.12, 0))) * 0.8
       + vec2f(noise(b) - noise(b + vec3f(0.12, 0, 0)), noise(b) - noise(b + vec3f(0, 0.12, 0))) * 0.28;
}

// ───────── 粒子 ─────────
struct PO { @builtin(position) clip: vec4f, @location(0) uv: vec2f, @location(1) c: vec4f, @location(2) @interpolate(flat) k: vec4f, @location(3) p: vec3f };
@vertex fn vs_fx(@builtin(vertex_index) i: u32, @location(0) ps: vec4f, @location(1) c: vec4f, @location(2) k: vec4f, @location(3) vel: vec4f) -> PO {
  var o: PO; let q = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
  var r = G.right.xyz; var u = G.up.xyz;
  let cs = cos(k.y); let sn = sin(k.y);
  var a = r * cs + u * sn; var b = u * cs - r * sn;
  let sp = length(vel.xyz);
  var sz = vec2f(ps.w);
  if (abs(k.x) < 0.5) {
    // 直立的火舌，底部固定
    let toe = normalize(ps.xyz - G.cam.xyz);
    // 俯视时火舌转向镜头，免得拉成长条
    u = normalize(mix(vec3f(0.0, 1.0, 0.0), G.up.xyz, pow(abs(toe.y), 1.5) * 0.92)); r = normalize(cross(u, toe)); a = r; b = normalize(u + vel.xyz * 0.12);
    sz = vec2f(ps.w, ps.w * 2.1);
  }
  if (k.x > 2.5 && sp > 0.01) { b = vel.xyz / sp; a = normalize(cross(b, ps.xyz - G.cam.xyz)); sz = vec2f(ps.w, max(ps.w, sp * vel.w)); }
  o.p = ps.xyz + a * q.x * sz.x + b * q.y * sz.y;
  o.clip = G.vp * vec4f(o.p, 1.0); o.uv = q; o.c = c; o.k = k; return o;
}
// k.x：0 火焰 1 烟 2 光晕 3 拉长的火星/水滴
@fragment fn fs_fx(o: PO) -> @location(0) vec4f {
  let r = length(o.uv); if (r > 1.0) { discard; }
  let zs = eye(textureLoad(depth_tex, vec2i(o.clip.xy), 0)); let zw = eye(o.clip.z);
  let soft = clamp((zs - zw) / 0.25, 0.0, 1.0) * clamp((zw - 0.15) / 0.4, 0.0, 1.0);
  if (o.k.x < 0.5 && o.k.x > -0.5) {
    let y = o.uv.y * 0.5 + 0.5; let sd = o.k.z * 37.0;
    let wob = (noise(vec3f(sd, y * 2.6 - o.k.w * 3.4, o.k.w)) - 0.5) * 1.1 * y;
    let n = fbm(vec3f(o.uv.x * 1.6 + sd, y * 2.2 - o.k.w * 3.0, sd));
    let wid = mix(0.72, 0.10, y) * smoothstep(0.0, 0.16, y) * (0.72 + n * 0.6);
    let x = abs(o.uv.x + wob) / max(wid, 0.01);
    let body = smoothstep(1.0, 0.25, x) * smoothstep(1.0, 0.62, y + (n - 0.45) * 0.5) * o.c.a * soft;
    let core = smoothstep(0.75, 0.0, x) * (1.0 - y);
    let col = mix(o.c.rgb * vec3f(1.0, 0.62, 0.4), o.c.rgb * vec3f(1.25, 1.65, 1.9), core);
    return vec4f(col * body * 0.62, body * 0.22);
  }
  if (o.k.x < 0.5) {
    let n = fbm(vec3f(o.uv * 1.7 + vec2f(o.k.z * 31.0, 0.0), o.k.w * 2.0 + o.k.z * 9.0));
    let m = smoothstep(0.28, 0.75, (1.0 - r) * 0.9 + (n - 0.42) * 1.1) * o.c.a * soft;
    return vec4f(o.c.rgb * m * (0.5 + 1.6 * m), m * 0.12);
  }
  if (o.k.x < 1.5) {
    let n = fbm(vec3f(o.uv * 1.3 + o.k.z * 31.0, o.k.w * 0.35 + o.k.z * 7.0));
    let m = smoothstep(0.15, 0.8, (1.0 - r) + (n - 0.5) * 0.9) * o.c.a * soft;
    var li = G.amb.xyz * 1.1 + G.sunc.xyz * G.sun.w * (0.30 + 0.25 * o.uv.y);
    for (var i = 0; i < i32(G.amb.w); i++) { let q = G.lp[i].xyz - o.p; let d = length(q); if (d < G.lp[i].w) { li += G.lc[i].xyz * pow(1.0 - d / G.lp[i].w, 2.0) / (1.0 + d * d) * 0.5; } }
    return vec4f(fog(o.c.rgb * li, o.p) * m, m);
  }
  if (o.k.x < 2.5) { let m = pow(1.0 - r, 2.2) * o.c.a * soft; return vec4f(o.c.rgb * m, 0.0); }
  let m = smoothstep(1.0, 0.3, r) * o.c.a;
  return vec4f(o.c.rgb * m, m * o.k.z);
}
