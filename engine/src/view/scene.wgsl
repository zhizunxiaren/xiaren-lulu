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
  svp2: mat4x4f,   // 大范围的粗阴影
  mood: vec4f,     // 清晨, 太阳多低, 低处薄雾, 画质档
  zen: vec4f,      // 天顶颜色, 光柱
  hor: vec4f,      // 地平线颜色, 饱和度
  grade: vec4f,    // 调色, 曝光
  loft: vec4f,     // 天上：云朵, 高空细云, 压得低的一层, 天边的红光
  fall: vec4f,     // 草木发黄的地方：中心, 黄到多远, 多远以外不黄
  was: mat4x4f,    // 这一帧画布上的点（带抖动）→ 上一帧画布上的点，只算镜头的移动
  old: mat4x4f,    // 上一帧的投影，不带抖动
  still: vec4f,    // 这一帧抖了多少（画布的几成），w 是有没有上一帧可用
  gale: vec4f,     // 风表的左上角（第几格）, 格宽, 最大的风有几成硬
  roll: vec4f,     // 阵风的波纹漂到哪
  gust: array<vec4f, 64>, // 镜头周围每 14 米一格的风：xz, 往上
};
@group(0) @binding(0) var<uniform> G: Globals;
@group(0) @binding(1) var<storage, read> field: array<vec4f>; // 每格两项：高度 深度 温度 冰 | 草 焦 湿 火
@group(0) @binding(2) var shadow_tex: texture_depth_2d;
@group(0) @binding(3) var shadow_smp: sampler_comparison;
@group(0) @binding(4) var<storage, read> liquid: array<vec4f>; // 每格液体颜色与自发光
@group(0) @binding(5) var<storage, read> zones: array<u32>;    // 每格地貌：雪 沙漠 灰 沼泽
@group(0) @binding(6) var<storage, read> far: array<vec4f>;    // 远景每 4 米一点：地面 水面 草与树 地貌
@group(0) @binding(7) var wide_tex: texture_depth_2d;
@group(0) @binding(8) var<storage, read> tread: array<vec2f>;  // 草被踩倒：什么时候 | 多重和往哪边（见 tread.rs）
@group(1) @binding(0) var depth_tex: texture_depth_2d;

const N = 416;
const CELL = 0.5;
const SIZE = 207.5;
// 窗口里第 x 列第 z 行的数据放在哪
// 按 16×16 的区块存放，一个区块的数据连在一起
fn at(x: i32, z: i32) -> i32 {
  let u = (x + i32(G.org.z)) % N; let v = (z + i32(G.org.w)) % N;
  return ((v / 16) * (N / 16) + u / 16) * 256 + (v % 16) * 16 + u % 16;
}

// 这一点的风：xz 和往上的，见 breeze.rs
fn windy(p: vec2f) -> vec3f {
  let q = clamp(p / G.gale.z, G.gale.xy, G.gale.xy + 6.999); let i = vec2i(floor(q)); let f = fract(q);
  let a = i & vec2i(7); let b = (i + 1) & vec2i(7);
  return mix(mix(G.gust[a.y * 8 + a.x].xyz, G.gust[a.y * 8 + b.x].xyz, f.x), mix(G.gust[b.y * 8 + a.x].xyz, G.gust[b.y * 8 + b.x].xyz, f.x), f.y);
}
// 风有多硬：平常的微风是 0
fn stiff(v: f32) -> f32 { return smoothstep(3.5, 13.0, v); }
// 一阵一阵的：0 是间歇，1 是最猛的时候，顺着风一道道扫过去
fn gusty(p: vec2f) -> f32 { return smoothstep(0.28, 0.72, noise(vec3f((p - G.roll.xy) * vec2f(0.085, 0.085), 2.0))); }
fn h31(p: vec3f) -> f32 { var q = fract(p * 0.1031); q += dot(q, q.zyx + 31.32); return fract((q.x + q.y) * q.z); }
fn noise(p: vec3f) -> f32 {
  let i = floor(p); let f = fract(p); let u = f * f * (3.0 - 2.0 * f);
  // 八个角的 h31 一起算：每个轴只有两种取值，乘积和小数部分共用
  // 加一用整数来加：写成 i + 1.0，显卡会把乘法拆开，同一个角从两边的格子算出来差一丁点，碰巧就跳出一道直角的接缝
  let a = fract(i * 0.1031); let b = fract(vec3f(vec3i(i) + 1) * 0.1031);
  let x = vec4f(a.x, b.x, a.x, b.x); let y = vec4f(a.y, a.y, b.y, b.y);
  let xy = x * 31.32 + y * (y + 31.32);
  let d0 = xy + a.z * (2.0 * x + 31.32); let d1 = xy + b.z * (2.0 * x + 31.32);
  let h0 = fract((x + y + 2.0 * d0) * (a.z + d0)); let h1 = fract((x + y + 2.0 * d1) * (b.z + d1));
  let h = mix(h0, h1, u.z); let g = mix(h.xy, h.zw, u.y); return mix(g.x, g.y, u.x);
}
fn fbm(p: vec3f) -> f32 { return noise(p) * 0.5 + noise(p * 2.03 + 11.0) * 0.27 + noise(p * 4.1 + 5.0) * 0.15 + noise(p * 8.3) * 0.08; }
// 少算最细的一层，差别看不出来
fn fbm3(p: vec3f) -> f32 { return noise(p) * 0.5 + noise(p * 2.03 + 11.0) * 0.27 + noise(p * 4.1 + 5.0) * 0.15 + 0.04; }
// 没混匀的两样：这一点是不是第二样（0 到 1）。k 是第二样占几成，soft 是一个像素盖多宽。
// 揉面一样折过几回：粗粗几团，边上拖着一层层细丝
fn marble(p: vec3f, k: f32, soft: f32) -> f32 {
  let q = p * 2.6;
  let w = vec3f(noise(q), noise(q + 19.0), noise(q + 37.0)) - 0.5;
  let r = q + w * 3.4; let u = vec3f(noise(r * 2.1 + 7.0), noise(r * 2.1 + 23.0), noise(r * 2.1 + 41.0)) - 0.5;
  // 顺着一个方向拉得很长，再被上面两层推弯
  let g = r + u * 0.9;
  let x = noise(g * vec3f(0.9, 4.0, 5.2)) * 0.66 + noise(g * vec3f(2.0, 11.0, 14.0) + 5.0) * 0.34;
  let e = 0.05 + soft * 6.0;
  return smoothstep(-e, e, x - mix(0.70, 0.30, k));
}
// 高低来回折，一个来回 4 米：接头处不会有缝
fn tall(p: vec3f) -> vec3f { return vec3f(p.x, abs(p.y - 4.0 * floor(p.y / 4.0) - 2.0), p.z); }
// 12 位的颜色，每色 4 位，存的是开过方的
fn dab(n: u32) -> vec3f { let c = vec3f(f32((n >> 8u) & 15u), f32((n >> 4u) & 15u), f32(n & 15u)) / 15.0; return c * c; }
fn qrot(q: vec4f, v: vec3f) -> vec3f { return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v); }

fn sky(d: vec3f) -> vec3f { return skyd(d, 1.0); }
// disc 为 0 时用在倒影和雾里：不画太阳本体、星星和云的细节
fn skyd(d: vec3f, disc: f32) -> vec3f {
  let night = G.sunc.w; let low = G.mood.y;
  let up = clamp(d.y, 0.0, 1.0);
  let s = max(dot(d, G.sun.xyz), 0.0);
  // 低太阳时暖色只在太阳那一侧，背对太阳的天边偏冷
  let side = 0.5 + 0.5 * dot(normalize(d.xz + vec2f(1e-4)), normalize(G.sun.xz));
  let hor = mix(G.hor.xyz, mix(mix(G.zen.xyz, G.hor.xyz, mix(0.42, 0.75, G.mood.x)), G.hor.xyz, smoothstep(0.1, 0.95, side)), low * (1.0 - night));
  var c = mix(hor, G.zen.xyz, 1.0 - pow(1.0 - up, mix(3.2, mix(4.2, 2.6, G.mood.x), low)));
  c += G.sunc.xyz * (pow(s, 1600.0) * 22.0 * disc + pow(s, 90.0) * 0.30 + pow(s, 12.0) * 0.16 + pow(s, 4.0) * 0.20 * low);
  if (disc > 0.5 && d.y > 0.01) {
    let st = h31(floor(d * 210.0));
    c += vec3f(step(0.9972, st)) * (0.3 + 0.7 * fract(st * 7919.0)) * night * (1.0 - G.loft.z) * smoothstep(0.02, 0.3, d.y) * (0.75 + 0.25 * sin(G.cam.w * 2.0 + st * 90000.0));
    // 蓬松的云：朝太阳那边再取一次厚度，薄的一侧亮，厚的一侧暗
    let p = d.xz / (d.y + 0.16) * 1.15 + G.wind.xy * G.cam.w * 0.0015;
    let k = fbm(vec3f(p, 3.0 + G.cam.w * 0.003)) + (noise(vec3f(p * 15.0, 1.0)) - 0.5) * 0.05 * smoothstep(0.05, 0.3, d.y);
    let thin = (1.0 - G.loft.x) * 0.16;
    let cl = smoothstep(0.51 + thin, 0.63 + thin, k) * smoothstep(0.0, 0.2, G.loft.x) * smoothstep(0.01, 0.16, d.y);
    if (cl > 0.0) {
      var shade = 0.75;
      if (G.mood.w > 0.5) { shade = clamp(0.5 + (k - fbm(vec3f(p + normalize(G.sun.xz) * 0.16, 3.0 + G.cam.w * 0.003))) * 3.2, 0.0, 1.0); }
      let lit = G.sunc.xyz * (0.95 + 1.2 * pow(s, 8.0)) + G.amb.xyz * 0.35;
      let dark = mix(G.zen.xyz, G.hor.xyz, 0.55) * 0.72 + G.amb.xyz * 0.12;
      let day = mix(dark, lit, shade * (1.0 - 0.35 * smoothstep(0.62, 0.85, k)));
      c = mix(c, mix(day, G.amb.xyz * (0.30 + 0.45 * shade), night), cl * 0.92);
    }
  }
  // 高空的细云：被风拉成一缕一缕
  if (disc > 0.5 && G.loft.y > 0.02 && d.y > 0.02) {
    let q = d.xz / (d.y + 0.22); let along = vec2f(q.x * 0.82 + q.y * 0.57, q.y * 0.82 - q.x * 0.57);
    let bend = noise(vec3f(along * 0.9, 11.0));
    let w = fbm(vec3f(along.x * 0.55 + bend * 0.5, along.y * 4.2 + bend * 1.6, 5.0 + G.cam.w * 0.002));
    let k = smoothstep(0.46, 0.74, w) * smoothstep(0.02, 0.22, d.y) * G.loft.y;
    c = mix(c, mix(G.sunc.xyz * 0.80 + G.amb.xyz * 0.45, G.amb.xyz * 0.6, night), k * 0.62);
  }
  // 压得低的一层：沼泽的雾顶、火山的烟，厚的地方暗；火山底下透着红
  if (G.loft.z > 0.02) {
    var k = 0.5;
    if (disc > 0.5) { let q = d.xz / (up + 0.24); k = fbm(vec3f(q * 0.95 + G.wind.xy * G.cam.w * 0.002, 13.0 + G.cam.w * 0.004)); }
    let deep = smoothstep(0.30, 0.68, k); let high = smoothstep(0.02, 0.30, up);
    var roof = mix(G.hor.xyz, G.zen.xyz, 0.35 + 0.65 * high) * mix(1.22, 0.70, deep * high);
    roof += G.hor.xyz * G.loft.w * (1.0 - night * 0.55) * (0.30 * exp(-up * 7.0) + 0.42 * (1.0 - deep) * exp(-up * 2.6) * high);
    c = mix(c, roof, G.loft.z * 0.94);
  }
  // 阴天：一整层云，厚薄不匀
  let ov = G.env.x;
  if (ov > 0.01) {
    var k = 0.5;
    if (disc > 0.5) { let p = d.xz / (up + 0.18); k = fbm(vec3f(p * 1.1 + G.wind.xy * G.cam.w * 0.003, 7.0)); }
    let grey = G.amb.xyz * mix(1.30, 0.52 + 0.95 * k, smoothstep(0.0, 0.25, up)) * (1.0 - 0.18 * G.env.y);
    c = mix(c, grey, min(ov * 1.1, 0.98));
  }
  return c;
}
fn fog(c: vec3f, p: vec3f) -> vec3f {
  let v = p - G.cam.xyz; let d = length(v);
  let dir = normalize(vec3f(v.x, max(v.y, 0.0) + d * 0.05, v.z));
  // wind.w：沼泽里的雾气，贴着地面更浓
  let low = G.wind.w * exp(-max(p.y, 0.0) * 0.05);
  // 贴地的薄雾：密度随高度衰减，沿视线积分
  let h = 0.16; let dy = v.y * h;
  let col = exp(-max(G.cam.y, 0.0) * h) * select((1.0 - exp(-dy)) / dy, 1.0, abs(dy) < 1e-3);
  let mist = G.mood.z * 0.024 * d * min(col, 8.0) * smoothstep(4.0, 40.0, d);
  let f = 1.0 - exp(-d * (0.0016 + 0.0062 * G.env.y + 0.0085 * low) - mist);
  let far = skyd(dir, 0.0);
  let grey = vec3f(dot(far, vec3f(0.3, 0.5, 0.2))) * vec3f(0.92, 1.02, 0.94);
  return mix(c, mix(far, grey, low * 0.7), f * mix(0.90, 0.95, low));
}
fn tap(q: vec2f, z: f32) -> f32 { return textureSampleCompareLevel(shadow_tex, shadow_smp, q, z); }
fn shade_wide(p: vec3f, n: vec3f) -> f32 {
  if (G.mood.w < 0.5) { return 1.0; }
  let q = G.svp2 * vec4f(p + n * 0.22, 1.0);
  let uv = q.xy * vec2f(0.5, -0.5) + 0.5; let e = max(abs(q.x), abs(q.y));
  if (e > 0.99 || q.z > 1.0) { return 1.0; }
  var s = 0.0; let t = 0.9 / 2048.0;
  s += textureSampleCompareLevel(wide_tex, shadow_smp, uv + vec2f(-t, -t * 0.4), q.z - 0.0009);
  s += textureSampleCompareLevel(wide_tex, shadow_smp, uv + vec2f(t, t * 0.4), q.z - 0.0009);
  s += textureSampleCompareLevel(wide_tex, shadow_smp, uv + vec2f(-t * 0.4, t), q.z - 0.0009);
  s += textureSampleCompareLevel(wide_tex, shadow_smp, uv + vec2f(t * 0.4, -t), q.z - 0.0009);
  return mix(s * 0.25, 1.0, smoothstep(0.80, 0.99, e));
}
fn shade_shadow(p: vec3f, n: vec3f) -> f32 {
  let q0 = G.svp * vec4f(p, 1.0);
  let e = max(abs(q0.x), abs(q0.y));
  // 粗阴影只在近处阴影的边缘和外面才用得上
  var wide = 1.0;
  if (e > 0.85 || q0.z > 1.0) { wide = shade_wide(p, n); }
  if (e > 0.99 || q0.z > 1.0) { return wide; }
  let a = h31(vec3f(floor(p * 90.0))) * 6.28;
  var rad = 0.035;  // 半影半径（米）
  if (G.mood.w > 1.5) {
    // 先看看挡光的东西离这里多远：越远，影子边缘越软
    let uv = q0.xy * vec2f(0.5, -0.5) + 0.5; var sum = 0.0; var cnt = 0.0;
    for (var i = 0; i < 6; i++) {
      let r = sqrt((f32(i) + 0.5) / 6.0) * 0.32 / 54.0; let t = a + f32(i) * 2.4;
      let z = textureLoad(shadow_tex, vec2i(clamp(uv + vec2f(cos(t), sin(t)) * r, vec2f(0.0), vec2f(0.9995)) * 2048.0), 0);
      if (z < q0.z - 0.0006) { sum += z; cnt += 1.0; }
    }
    if (cnt > 0.0) { rad = clamp((q0.z - sum / cnt) * 129.0 * 0.045, 0.022, 0.30); }
  }
  let q = G.svp * vec4f(p + n * (0.018 + rad * 0.55), 1.0);
  let uv = q.xy * vec2f(0.5, -0.5) + 0.5;
  var s = 0.0;
  let cnt = select(6, 12, G.mood.w > 1.5);
  for (var i = 0; i < cnt; i++) {
    let r = sqrt((f32(i) + 0.5) / f32(cnt)) * rad / 54.0;
    let t = a + f32(i) * 2.4;
    s += tap(uv + vec2f(cos(t), sin(t)) * r, q.z - 0.00016);
  }
  let near = s / f32(cnt);
  return mix(near, wide, smoothstep(0.85, 0.99, e));
}
struct Surf { alb: vec3f, rough: f32, metal: f32, emit: vec3f, trans: f32 };
fn light(p: vec3f, n: vec3f, s: Surf) -> vec3f {
  let v = normalize(G.cam.xyz - p);
  let f0 = mix(vec3f(0.04), s.alb, s.metal);
  let dif = s.alb * (1.0 - s.metal);
  let l = G.sun.xyz;
  let nl = max(dot(n, l), 0.0);
  let wrap = max((dot(n, l) + 0.45) / 1.45, 0.0) * s.trans;
  // 背光面本来就照不到，不用查影子
  var sh = 0.0;
  if (max(nl, wrap) > 0.0) { sh = shade_shadow(p, n); }
  let hv = normalize(l + v);
  let a = max(s.rough * s.rough, 0.02);
  let nh = max(dot(n, hv), 0.0);
  let d = a * a / (3.14159 * pow(nh * nh * (a * a - 1.0) + 1.0, 2.0));
  let fr = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, hv), 0.0), 5.0);
  var c = G.sunc.xyz * G.sun.w * sh * (dif * max(nl, wrap) + fr * min(d, 40.0) * 0.25 * nl * (1.0 - smoothstep(0.7, 0.95, s.rough)));
  // 天光从上面来，地面把一点暖光反回去；太阳低时，朝着霞光的一面更暖
  let up = n.y * 0.5 + 0.5;
  let bounce = (G.amb.xyz * 0.30 + G.sunc.xyz * G.sun.w * G.sun.y * 0.10) * vec3f(0.95, 0.92, 0.62);
  c += dif * mix(bounce, G.amb.xyz * 1.05, up);
  c += dif * G.hor.xyz * G.mood.y * 0.22 * (1.0 - G.env.x) * max(dot(n.xz, normalize(l.xz)), 0.0);
  // 天太暗的时候，跟前十来米托起一点冷光，人和手边的东西认得出；远处照旧是黑的
  let gloom = max(smoothstep(0.48, 0.22, dot(G.amb.xyz, vec3f(0.3, 0.5, 0.2)) + dot(G.sunc.xyz, vec3f(0.3, 0.5, 0.2)) * G.sun.w * 0.35), G.sunc.w * 0.75);
  if (gloom > 0.0) {
    let nv = max(dot(n, v), 0.0); let away = distance(p, G.cam.xyz);
    let k = gloom * smoothstep(15.0, 3.0, away) * (1.0 - 0.80 * max(n.y, 0.0));
    // 正对镜头的面亮一点，轮廓上再勾一道天边的光
    // 深色的东西多托一点，白墙少托，不然像被手电照着
    let lift = (dif + f0 * s.metal * 0.6) / (0.55 + 2.4 * dot(dif, vec3f(0.3, 0.5, 0.2)));
    c += lift * vec3f(0.42, 0.46, 0.56) * k * (0.45 + 0.55 * nv);
    c += (dif * 0.8 + 0.02) * vec3f(0.50, 0.62, 0.85) * k * pow(1.0 - nv, 3.0) * smoothstep(-0.3, 0.5, n.y);
  }
  let r = reflect(-v, n);
  let fe = f0 + (max(vec3f(1.0 - s.rough), f0) - f0) * pow(1.0 - max(dot(n, v), 0.0), 5.0);
  // 倒影：上半是天，下半是地
  let ground = G.amb.xyz * vec3f(0.36, 0.38, 0.26) + G.sunc.xyz * G.sun.w * G.sun.y * vec3f(0.07, 0.08, 0.035);
  let gloss = max(1.0 - s.rough * 1.15, 0.0);
  if (gloss > 0.0) {
    let env = mix(mix(ground, skyd(vec3f(r.x, abs(r.y) + 0.02, r.z), 0.0), smoothstep(-0.12 - s.rough * 0.5, 0.12 + s.rough * 0.5, r.y)), G.amb.xyz, s.rough * 0.7);
    c += fe * env * gloss;
  }
  var pl = vec3f(0.0);
  for (var i = 0; i < i32(G.amb.w); i++) {
    let q = G.lp[i].xyz - p; let dd = length(q); let rr = G.lp[i].w;
    if (dd > rr) { continue; }
    let ld = q / max(dd, 0.01);
    let at = pow(1.0 - dd / rr, 2.0) / (1.0 + dd * dd * 0.32);
    let hh = normalize(ld + v);
    let sp = pow(max(dot(n, hh), 0.0), mix(60.0, 6.0, s.rough)) * (1.0 - s.rough) * 0.6;
    pl += G.lc[i].xyz * at * (dif * max((dot(n, ld) + 0.35) / 1.35, 0.0) + f0 * sp * 4.0);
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
  @location(8) @interpolate(flat) pin: vec4f,  // 没混匀的花纹钉在哪
  @location(7) @interpolate(flat) sz: vec4f,  // 半尺寸, 形状（圆柱小于 1.5，盒子 2，碎块 2.2，球 3）
};
// 外观编号后面还捎着两样：被酸蚀了几成（0..7）、有没有通电。见 render.rs 的 mark
fn plain(look: u32) -> u32 { return look & 31u; }
fn etched(look: u32) -> f32 { return f32((look >> 5u) & 7u) / 7.0; }
// 没指定外观的材料（14 号）：油光、丝纹、颗粒、透光、金属各几成。见 guise.rs
fn guise(look: u32, k: u32) -> f32 { return f32((look >> (10u + 3u * k)) & 7u) / 7.0; }
fn live(look: u32) -> bool { return (look & 256u) != 0u; }
fn flows(look: u32) -> bool { return (look & 512u) != 0u; }
fn place(v: vec3f, n: vec3f, ins: vec3f, i: Inst) -> VO {
  var o: VO;
  let whole = u32(i.sl.w + 0.5); let look = plain(whole);
  if (look == 13u) {
    // 软布：顶点已经在世界里。ins 是布上的位置（米）和烧焦（超过 1 的部分是烧红），法线的长度带着湿度
    o.p = v; o.n = n; o.clip = G.vp * vec4f(v, 1.0); o.l = vec3f(ins.xy, 0.0); o.ln = vec3f(ins.z, 0.0, 0.0);
    o.sz = vec4f(1.0, 1.0, 1.0, 2.2); o.look = whole; o.ct = i.ct; o.st = i.st;
    return o;
  }
  // 种子的整数部分是花纹，见 guise.rs 的 veins；绳子的是绕到第几圈，不动它
  let turn = select(fract(i.st.z), i.st.z, look == 12u);
  var s = i.sl.xyz;
  let bev = min(0.018, min(s.x, min(s.y, s.z)) * 0.35);
  var l = v * s - ins * bev;
  var nn = n;
  if (i.pt.w < 1.5) { // 圆柱收分；盒子和球传 2
    let k = mix(1.0, i.pt.w, v.y * 0.5 + 0.5);
    l = vec3f(l.x * k, l.y, l.z * k);
    if (abs(n.y) < 0.5) { nn = normalize(vec3f(n.x / s.x, (1.0 - i.pt.w) * 0.5 / s.y, n.z / s.z)); }
  } else if (i.pt.w > 2.5) { nn = normalize(n / s * min(s.x, min(s.y, s.z))); }
  var bent = vec3f(0.0);
  if (look == 5u) {
    // 叶丛：轮廓起伏并随风摆动
    let w = noise(l * 3.1 + turn * 40.0) - 0.5;
    // 圆的树冠再鼓出一团团的小枝，轮廓才不像球
    let tuft = select(0.0, 1.0 - abs(noise(l * 5.2 + i.st.z * 23.0) * 2.0 - 1.0) - 0.6, i.pt.w > 2.5);
    // 按位置而不是法线推，棱边两侧才不会裂开
    let out = select(l, vec3f(l.x, 0.0, l.z), i.pt.w < 1.5);
    l += out / max(length(out), 0.02) * (w * 0.45 + tuft * 0.36) * min(s.x, 0.8);
    if (i.pt.w < 0.5) {
      // 针叶树的一层：裙边一尖一尖地垂下来，尖和尖之间收进去；底下是空的，往里凹
      let low = 0.5 - 0.5 * v.y; let r0 = length(v.xz);
      if (r0 > 0.5) {
        let side = i32(round((atan2(v.z, v.x) / 6.2832 + 1.0) * 18.0));
        let tip = select(-1.0, 1.0, (side & 1) == 0) * (0.35 + 0.9 * h31(vec3f(f32(side % 18), i.st.z * 31.0, 2.0)));
        let k = low * low; l = vec3f(l.x * (1.0 + 0.10 * tip * k), l.y - (0.075 * tip + 0.03) * k * s.y * 2.0, l.z * (1.0 + 0.10 * tip * k));
      } else { l.y += low * s.y * 0.6; }
    }
    let world = i.pt.xyz + qrot(i.q, l);
    if (G.gale.w > 0.0) {
      let w = windy(i.pt.xz); let hard = stiff(length(w.xy));
      if (hard > 0.0) {
        // 一层层枝叶的根不离树干，梢头往下风弯；阵风来时压一下，过了弹回来
        let k = clamp((world.y - i.pt.y) / max(s.y, 0.05) * 0.5 + 0.5, 0.0, 1.0); let wide = min(s.x, 1.8);
        let push = hard * wide * (0.08 + 0.46 * k * sqrt(k)) * (0.45 + 0.60 * gusty(world.xz) + 0.10 * sin(G.cam.w * 3.7 + i.st.z * 40.0));
        let shiver = hard * 0.07 * min(wide, 1.0) * sin(G.cam.w * 13.0 + world.x * 3.1 + world.y * 4.7 + world.z * 2.3);
        let dir = normalize(w.xy);
        bent = vec3f(dir.x, 0.0, dir.y) * (push + shiver) - vec3f(0.0, push * push * 0.2, 0.0);
      }
    }
    l += vec3f(sin(G.cam.w * 1.3 + world.x * 0.7 + world.y), 0.0, cos(G.cam.w * 1.1 + world.z * 0.8)) * (0.012 + 0.012 * length(G.wind.xy)) * clamp(3.4 - i.pt.w, 0.0, 1.0);
    nn = normalize(nn + vec3f(noise(l * 5.0), noise(l * 5.0 + 9.0), noise(l * 5.0 + 17.0)) * 1.3 - 0.65);
  } else if (look == 8u) {
    l += nn * (noise(l * 14.0 + turn * 30.0) - 0.5) * min(s.x, 0.4) * 0.16;
  } else if (look == 2u && i.pt.w > 2.5) {
    l += nn * (noise(l * 2.2 + turn * 30.0) - 0.5) * s.x * 0.22;
    nn = normalize(nn + (vec3f(noise(l * 3.0), noise(l * 3.0 + 9.0), noise(l * 3.0 + 17.0)) - 0.5) * 0.7);
  }
  let melty = select(-i.st.w, -i.st.w - 2.0 * floor(-i.st.w * 0.5), look != 12u && i.st.z >= 1.0);
  if (look == 14u && melty > 0.0) {
    // 热得发软：往下塌，底下摊开，上头收圆
    let g = melty; let up = qrot(vec4f(-i.q.xyz, i.q.w), vec3f(0.0, 1.0, 0.0)); let tall = dot(abs(up), s);
    let y = dot(l, up); let f = clamp(y / max(tall, 0.001) * 0.5 + 0.5, 0.0, 1.0); let side = l - up * y;
    let run = noise(normalize(side + vec3f(1e-4)) * 2.6 + turn * 40.0);
    l = side * (1.0 + g * (0.34 * (1.0 - f) * (0.6 + 0.8 * run) - 0.24 * f * f)) + up * (f * 2.0 * tall * (1.0 - 0.42 * g) - tall);
    nn = normalize(nn + up * g * 0.5 * f);
  }
  o.p = i.pt.xyz + qrot(i.q, l) + bent;
  o.n = qrot(i.q, nn);
  o.clip = G.vp * vec4f(o.p, 1.0);
  o.l = l + turn * 17.0; o.ln = nn; o.sz = vec4f(s, i.pt.w); o.look = whole; let u = unpin(i.ct, look != 12u && i.st.z >= 1.0); o.ct = vec4f(u.c, i.ct.w); o.pin = u.pin; o.st = i.st;
  if (look != 12u && i.st.z >= 1.0) { let n = floor(-i.st.w * 0.5); o.pin.w = n; o.st.w = i.st.w + n * 2.0; }
  return o;
}
// 带花纹的把花纹钉在哪藏在颜色里：两倍的整数，1/128 米一格；w 是各处有多清楚，从 st.w 来。见 parts.rs
struct Pin { c: vec3f, pin: vec4f };
// 花纹在各处有多清楚，见 vein.rs 的 clear。code 是五个三位数：当中，和一格远的四个角
fn clear_at(code: f32, d: vec2f) -> f32 {
  let n = u32(code); let c = vec3f(f32((n >> 12u) & 7u), f32((n >> 9u) & 7u), f32((n >> 6u) & 7u)) / 7.0; let e = vec2f(f32((n >> 3u) & 7u), f32(n & 7u)) / 7.0;
  let q = clamp(d / CELL, vec2f(-1.0), vec2f(1.0)); let t = q * 0.5 + 0.5;
  return mix(mix(c.y, c.z, t.x), mix(e.x, e.y, t.x), t.y) + (c.x - (c.y + c.z + e.x + e.y) * 0.25) * (1.0 - abs(q.x)) * (1.0 - abs(q.y));
}
fn unpin(ct: vec4f, yes: bool) -> Pin {
  var o: Pin; o.c = ct.xyz; o.pin = vec4f(0.0);
  if (yes) { let n = floor(ct.xyz * 0.5); o.c = ct.xyz - n * 2.0; o.pin = vec4f(n / 128.0, 0.0); }
  return o;
}
@vertex fn vs_part(@location(0) v: vec3f, @location(1) n: vec3f, @location(2) ins: vec3f, i: Inst) -> VO { return place(v, n, ins, i); }
// 自己在动的部件：除了镜头的移动，它在画面上另外挪了多少。静止的不画，画布上是 0
struct MO { @builtin(position) clip: vec4f, @location(0) now: vec4f, @location(1) old: vec4f };
@vertex fn vs_move(@location(0) v: vec3f, @location(1) n: vec3f, @location(2) ins: vec3f, i: Inst, @location(9) pt: vec4f, @location(10) q: vec4f) -> MO {
  var o: MO; let a = place(v, n, ins, i); var p = a.p;
  // 布的顶点已经在世界里，只知道整块挪了多少
  if (plain(a.look) == 13u) { p += pt.xyz - i.pt.xyz; } else {
    var j = i; j.pt = vec4f(pt.xyz, i.pt.w); j.q = q; p = place(v, n, ins, j).p;
  }
  o.clip = a.clip; o.now = G.old * vec4f(a.p, 1.0); o.old = G.old * vec4f(p, 1.0); return o;
}
@fragment fn fs_move(o: MO) -> @location(0) vec4f {
  return vec4f((o.old.xy / max(o.old.w, 0.01) - o.now.xy / max(o.now.w, 0.01)) * vec2f(0.5, -0.5), 0.0, 1.0);
}
@vertex fn vs_shadow(@location(0) v: vec3f, @location(1) n: vec3f, @location(2) ins: vec3f, i: Inst) -> @builtin(position) vec4f {
  return G.svp * vec4f(place(v, n, ins, i).p, 1.0);
}
@vertex fn vs_wide(@location(0) v: vec3f, @location(1) n: vec3f, @location(2) ins: vec3f, i: Inst) -> @builtin(position) vec4f {
  let k = select(1.0, mix(1.0, i.pt.w, v.y * 0.5 + 0.5), i.pt.w < 1.5);
  return G.svp2 * vec4f(i.pt.xyz + qrot(i.q, v * i.sl.xyz * vec3f(k, 1.0, k)), 1.0);
}
@vertex fn vs_near_land(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let x = i32(i) % N; let z = i32(i) / N; let xz = place_at(x, z);
  return G.svp * vec4f(xz.x, field[at(x, z) * 2].x - 0.04, xz.y, 1.0);
}
@vertex fn vs_wide_land(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  let x = i32(i) % N; let z = i32(i) / N; let xz = place_at(x, z);
  return G.svp2 * vec4f(xz.x, field[at(x, z) * 2].x - 0.12, xz.y, 1.0);
}
// 按屏幕上的起伏 h（米）扰动法线
fn dent(p: vec3f, n: vec3f, dx: vec3f, dy: vec3f, hx: f32, hy: f32) -> vec3f {
  let a = cross(dy, n); let b = cross(n, dx); let det = dot(dx, a);
  return normalize(abs(det) * n - sign(det) * (hx * a + hy * b));
}
struct Skin { s: Surf, h: f32 };
// foot：一个像素盖住多宽的表面（米）。比它还细的纹理画出来只会闪，要收掉
fn surface(o: VO, foot: f32) -> Skin {
  var s: Surf; var h = 0.0;
  let look = plain(o.look); var ch = o.st.y; var seed = o.st.z; var veins = 0u;
  if (look != 12u && look != 13u) { veins = u32(seed); seed = fract(seed); }
  // 湿、绷、锈挤在一个数里，见 guise.rs 的 stamp
  let pack = floor(o.st.x * 0.5 + 0.005); var wet = min(o.st.x - pack * 2.0, 1.0); let rust = floor(pack / 8.0) / 7.0; let tense = (pack - floor(pack / 8.0) * 8.0) / 7.0;
  // 由特性推出来的：焦了几成后面还带着石灰质、糖各占多少，见 guise.rs 的 scorch
  var chalk = 0.0; var candy = 0.0;
  if (look == 14u && ch > 1.5) { let q = floor(ch * 0.5 + 0.01); ch = clamp(ch - q * 2.0, 0.0, 1.0); candy = floor(q / 8.0) / 7.0; chalk = (q - floor(q / 8.0) * 8.0) / 7.0; }
  if (look == 13u) { ch = min(o.ln.x, 1.0); wet = clamp((length(o.n) - 1.0) * 2.2, 0.0, 1.0); }
  // 绳子的种子是绕到第几圈，不能拿来变颜色
  let turn = seed; if (look == 12u) { seed = 0.5; }
  let q0 = o.l - turn * 17.0;            // 以物体中心为原点
  let near = smoothstep(0.022, 0.005, foot);
  let mid = smoothstep(0.060, 0.012, foot);
  // 每件东西取噪声里不同的一块，朝向也不同，纹路就不重复
  let l = q0 + fract(seed * vec3f(7.13, 13.71, 29.17)) * 41.0;
  var dye = o.ct.xyz;
  if (veins > 0u) {
    // 颜色是两样平均的，去掉第二样剩下的就是第一样
    let two = dab(veins >> 3u); let k = f32(veins & 7u) / 8.0; let one = clamp((dye - two * k) / (1.0 - k), vec3f(0.0), vec3f(1.0));
    dye = mix(dye, mix(one, two, marble(tall(q0 + o.pin.xyz), k, foot)), clear_at(o.pin.w, q0.xz));
  }
  var c = pow(mix(vec3f(dot(dye, vec3f(0.3, 0.55, 0.15))), dye, 1.02), vec3f(1.75)) * (0.88 + 0.24 * seed);
  let ln = abs(o.ln);
  let box = o.sz.w > 1.9 && o.sz.w < 2.1; let cyl = o.sz.w < 1.5;
  // 离最近的棱有多远：两个较小的面距之中较大的那个
  var edge = 1.0;
  if (box) { let e = max(o.sz.xyz - abs(q0), vec3f(0.0)); edge = max(min(e.x, e.y), min(max(e.x, e.y), e.z)); }
  else if (cyl && ln.y < 0.5) { edge = max(o.sz.y - abs(q0.y), 0.0); }
  s.rough = 0.85; s.metal = 0.0; s.trans = 0.0;
  switch look {
    case 1u: {
      // 木纹沿最长的方向走，端头露出年轮，宽面拼成一条条木板
      var k = 0; if (!cyl) { if (o.sz.y > o.sz.x && o.sz.y >= o.sz.z) { k = 1; } else if (o.sz.z > o.sz.x) { k = 2; } } else { k = 1; }
      var q = q0; var sz = o.sz.xyz; var nl = ln;
      if (k == 1) { q = q0.yxz; sz = o.sz.yxz; nl = ln.yxz; } else if (k == 2) { q = q0.zxy; sz = o.sz.zxy; nl = ln.zxy; }
      // 面上横着木纹的坐标
      let across = select(q.y, q.z, nl.y > nl.z); let half = select(sz.y, sz.z, nl.y > nl.z);
      var id = 0.0; var seam = 1.0;
      if (box && half > 0.24 && nl.x < 0.7) {
        let w = 2.0 * half / max(round(half / 0.13), 1.0); let t = (across + half) / w;
        id = floor(t); seam = min(fract(t), 1.0 - fract(t)) * w;
      }
      let g = vec3f(q.x + id * 3.7, q.yz) + l - q0 + id * 5.1;
      let ring = sin(length(q.yz + (noise(l * 3.0) - 0.5) * 0.04) * 150.0);
      let warp = noise(g * vec3f(0.9, 5.0, 5.0));
      let grain = noise(vec3f(g.x * 1.6, g.y * 34.0 + warp * 5.0, g.z * 34.0 + warp * 5.0));
      let line = smoothstep(0.62, 0.82, noise(vec3f(g.x * 0.8, g.y * 17.0 + warp * 4.0, g.z * 17.0 + warp * 4.0)));
      let side = (0.86 + 0.26 * grain) * (1.0 - 0.30 * line) * (0.86 + 0.28 * h31(vec3f(id, seed * 91.0, 3.0)));
      c *= mix(side, 0.92 + 0.10 * ring, smoothstep(0.6, 0.8, nl.x)) * vec3f(1.0, 0.98, 0.98); c = mix(vec3f(dot(c, vec3f(0.35, 0.5, 0.15))), c, 0.86);
      let gap = mix(0.90, smoothstep(0.004, 0.014, seam), near); c *= mix(0.30, 1.0, gap);
      h = (grain * 0.0016 - line * 0.0022 - (1.0 - gap) * 0.006) * near;
      if (cyl && o.sz.y > o.sz.x * 4.5 && o.sz.x > 0.07 && nl.x < 0.7) {
        // 细长的圆木是树干：一道道竖着裂开的树皮
        let an = atan2(q0.z, q0.x) * o.sz.x;
        let v = noise(vec3f(an * 13.0 + (noise(l * 2.2) - 0.5) * 2.2, q0.y * 2.1 + seed * 31.0, seed * 17.0)) * 0.7 + 0.3 * noise(l * vec3f(21.0, 6.0, 21.0));
        let rib = smoothstep(0.32, 0.58, v);
        c = c * mix(0.40, 0.66, rib) * vec3f(0.86, 0.92, 0.98); h = rib * 0.014 * mid;
      }
      c *= 1.0 + 0.30 * smoothstep(0.035, 0.0, edge) * (0.4 + noise(l * 9.0));
      s.rough = 0.70;
    }
    case 2u: {
      // 石头：大块深浅、凿过的小面、少量裂纹、朝天的地方长苔
      let a = fbm(l * 1.7); let b = noise(l * 7.0); let f = noise(l * 31.0);
      // 颜色鲜的小块是矿石：夹着灰石头，碎面上有亮晶晶的小点，不长苔
      let top = max(c.x, max(c.y, c.z)); let hull = o.sz.w > 2.1 && o.sz.w < 2.5;
      let half = select(max(o.sz.x, max(o.sz.y, o.sz.z)), (o.sz.w - 2.15) / 0.3, hull);
      let ore = smoothstep(0.45, 0.60, 1.0 - min(c.x, min(c.y, c.z)) / max(top, 0.01)) * smoothstep(0.55, 0.40, half);
      let dull = smoothstep(0.50, 0.66, noise(l * 8.0 + 17.0) + 0.25 * (f - 0.5));
      c = mix(c, mix(c * 0.72, vec3f(0.24, 0.23, 0.21), dull * 0.75), ore);
      let gem = ore * step(0.86, h31(floor(l * 55.0) + 3.0)) * (1.0 - dull) * near;
      c *= (0.62 + 0.62 * a) * (0.90 + 0.20 * b);
      c = mix(c, c * vec3f(1.10, 1.0, 0.86), smoothstep(0.42, 0.62, noise(l * 0.9 + 30.0)));
      c *= 1.0 + (f - 0.5) * 0.22 * near;
      let wr = abs(noise(l * 1.5 + (b - 0.5) * 0.7) - 0.5);
      let crack = smoothstep(0.018, 0.004, wr) * smoothstep(0.50, 0.62, noise(l * 0.8 + 9.0));
      c *= 1.0 - 0.55 * crack;
      // 大块的石墙和石塔砌成错缝的砖石
      var course = 1.0; let big = min(max(o.sz.x, o.sz.z), o.sz.y);
      if ((box || cyl) && big > 0.45 && (box || o.sz.x > 0.8) && ln.y < 0.6) {
        let rows = max(round(o.sz.y / 0.19), 1.0); let hh = 2.0 * o.sz.y / rows; let y = (q0.y + o.sz.y) / hh; let row = floor(y);
        var u = select(q0.x, q0.z, ln.x > ln.z); var span = 0.72;
        if (cyl) { let cnt = max(round(o.sz.x * 6.283 / 0.72), 3.0); u = atan2(q0.z, q0.x) / 6.283 * cnt; span = 1.0; }
        let t = u / span + fract(row * 0.5) + 0.2 * h31(vec3f(row, 5.0, seed * 31.0)); let col = floor(t);
        let d = min(min(fract(y), 1.0 - fract(y)) * hh, min(fract(t), 1.0 - fract(t)) * 0.72);
        course = mix(0.88, smoothstep(0.006, 0.030, d + (b - 0.5) * 0.012), mid);
        c *= 0.80 + 0.40 * h31(vec3f(row, col, seed * 57.0));
        c *= mix(0.48, 1.0, course);
      }
      h = (a * 0.030 + b * 0.007 + f * 0.0016 * near - crack * 0.008 - (1.0 - course) * 0.012) * mid;
      c *= 1.0 + 0.38 * smoothstep(0.045, 0.0, edge) * (0.3 + b);
      // 烫的、冻透的、火山的黑石头、沙漠的红石头都不长苔
      let live = smoothstep(70.0, 40.0, o.ct.w) * smoothstep(-8.0, -2.0, o.ct.w) * smoothstep(0.24, 0.34, dot(o.ct.xyz, vec3f(0.3, 0.59, 0.11))) * smoothstep(0.20, 0.12, o.ct.x - o.ct.z);
      let moss = smoothstep(0.52, 0.66, noise(l * 1.3 + 4.0) + 0.16 * b) * smoothstep(0.35, 0.85, o.n.y) * live;
      c = mix(c, vec3f(0.085, 0.135, 0.035) * (0.7 + 0.6 * f), moss * 0.85 * (1.0 - ore) * smoothstep(0.16, 0.34, select(max(o.sz.x, o.sz.z), half, hull)));
      c *= 1.0 + 0.5 * gem; s.rough = mix(0.90, 0.22, gem);
    }
    case 3u: {
      // 金属：拉丝、暗斑，棱上磨得发亮。锈了的，颜色一格里放的是锈色
      let ore = c;
      if (rust > 0.0) { c = pow(vec3f(f32((o.look >> 10u) & 15u), f32((o.look >> 14u) & 15u), f32((o.look >> 18u) & 15u)) / 15.0, vec3f(1.75)) * (0.88 + 0.24 * seed); }
      let t = noise(l * vec3f(6.0, 90.0, 6.0)); let b = fbm(l * 4.0);
      c = c * (0.78 + 0.34 * b) * (0.94 + 0.12 * t) + vec3f(0.03);
      let wear = smoothstep(0.030, 0.0, edge) * smoothstep(0.25, 0.7, noise(l * 7.0) + 0.2);
      c = mix(c, c * 1.9 + 0.06, wear);
      s.metal = 0.92; s.rough = mix(0.26 + 0.34 * b, 0.20, wear); h = (b * 0.004 + t * 0.0004) * near;
      if (rust > 0.0) {
        // 先从棱角和凹处起锈斑，一片片连起来，再整个蒙住：没了光，摸着糙，一层层起皮
        let a0 = noise(l * 5.5 + 3.0); let a1 = noise(l * 21.0); let grit = noise(l * 64.0);
        let lead = a0 * 0.62 + a1 * 0.38 - 0.16 * smoothstep(0.06, 0.0, edge);
        let m = smoothstep(lead - 0.05, lead + 0.10, rust * 0.95);
        let flake = smoothstep(0.55, 0.62, noise(l * 11.0 + 40.0)) * smoothstep(0.55, 0.9, rust);
        let skin = matte(ore) * (0.55 + 0.75 * a1 + 0.35 * (grit - 0.5) * near) * mix(vec3f(1.18, 1.0, 0.82), vec3f(0.72, 0.60, 0.58), smoothstep(0.40, 0.70, noise(l * 3.0 + 60.0)));
        c = mix(mix(c, dot(c, vec3f(0.35, 0.5, 0.15)) * vec3f(0.80, 0.66, 0.52), rust * 0.5), mix(skin, skin * 0.55, flake), m);
        s.metal *= 1.0 - m; s.rough = mix(mix(s.rough, 0.62, min(rust * 2.0, 1.0)), 0.97, m); h += (m * 0.0016 + m * grit * 0.0016 - flake * 0.003) * mid;
      }
    }
    case 4u: { s.rough = 0.06; }
    case 5u: { let b = noise(l * 7.0);
      if (o.sz.w < 0.5) {
        // 松枝：一排压着一排的枝梢，梢头亮、枝底下暗，近看是一束束斜着的针
        let y = (q0.y / o.sz.y * 0.5 + 0.5); let turn = atan2(q0.z, q0.x) / 6.2832;
        let rows = 5.0; let bow = noise(l * 2.6) * 0.5; let yy = (1.0 - y) * rows + bow; let row = floor(yy); let v = fract(yy);
        let u = fract(turn * 17.0 + row * 0.38 + 0.3 * h31(vec3f(row, 4.0, seed * 31.0))) - 0.5;
        let spray = smoothstep(0.55, 0.05, abs(u) * (0.65 + 0.7 * v) + (1.0 - v) * 0.12);
        let needle = 0.5 + 0.5 * sin(abs(u) * 46.0 + v * 15.0);
        c *= mix(0.42, 1.18, mix(0.55, spray * smoothstep(0.0, 0.35, v), mid)) * mix(1.0, 0.72 + 0.5 * needle, near * 0.8);
        c = mix(c, c * vec3f(1.35, 1.22, 0.80), smoothstep(0.62, 1.0, v) * spray * 0.6 * mid);
        if (ln.y > 0.9 && q0.y < 0.0) { c *= 0.55; }
        h = spray * 0.03 * mid;
      } else {
        h = b * 0.03 * mid;
        // 树冠：一片片朝向不同的叶子，叶子之间暗下去；一团团地鼓着，团和团之间深一截
        let clump = noise(l * 5.2 + 3.0); c *= 0.62 + 0.70 * smoothstep(0.25, 0.75, clump);
        let show = smoothstep(0.075, 0.018, foot);
        if (show > 0.0) {
          let leaf = chunks(l * 13.0 + (b - 0.5) * 1.2);
          c *= mix(1.0, mix(0.80, 1.0, smoothstep(0.0, 0.20, leaf.w)) * (0.66 + 0.68 * leaf.x), show);
          c = mix(c, c * vec3f(1.45, 1.20, 0.62), step(0.72, leaf.y) * 0.55 * show);
          h += (smoothstep(0.0, 0.45, leaf.w) * 0.010) * show;
        }
      }
      c *= (0.50 + 0.75 * b) * (0.72 + 0.38 * o.n.y); c = mix(c, c * vec3f(1.35, 1.18, 0.6), noise(l * 1.3) * 0.45); s.trans = 0.55; s.rough = 0.75; }
    case 6u: { let w = mix(0.5, step(0.5, fract(l.x * 60.0)), mid); c *= 0.8 + 0.25 * w + 0.15 * noise(l * 80.0); s.rough = 0.95; h = w * 0.0006 * near;
      if (!cyl && min(o.sz.x, min(o.sz.y, o.sz.z)) > 0.10 && o.ct.z < o.ct.x * 0.56) {
        // 成捆的干草：一根根长短深浅不同的草秆压在一起，中间两道捆绳
        var k = q0; var e = o.sz.xyz; if (o.sz.z > o.sz.x) { k = k.zyx; e = e.zyx; }
        let bow = noise(k * 5.0 + seed * 9.0) * 0.10;
        let s1 = noise(vec3f(k.x * 7.0, (k.y + bow) * 85.0, (k.z + bow) * 85.0)); let s2 = noise(vec3f(k.x * 12.0 + 40.0, (k.y - k.x * 0.22 + bow) * 60.0, (k.z + k.x * 0.18) * 60.0));
        let stalk = mix(0.5, max(s1, s2 * 0.92), mid); let tuft = noise(k * vec3f(4.0, 9.0, 9.0) + 11.0);
        c = mix(o.ct.xyz * o.ct.xyz, vec3f(0.44, 0.33, 0.15), 0.6) * (0.38 + 1.25 * stalk) * (0.72 + 0.5 * tuft); c = mix(c, c * vec3f(0.86, 1.02, 0.62), smoothstep(0.55, 0.8, noise(k * 3.0 + 60.0)) * 0.5);
        let tie = smoothstep(0.016, 0.010, abs(abs(k.x) - e.x * 0.5)); c = mix(c * (1.0 - 0.45 * smoothstep(0.06, 0.012, abs(abs(k.x) - e.x * 0.5))), vec3f(0.30, 0.19, 0.09) * (0.6 + 0.6 * s2), tie);
        h = (stalk * 0.010 + tie * 0.006) * mid; s.trans = 0.12;
      }
      if (cyl && o.sz.y < o.sz.x * 0.6 && o.sz.y > 0.012) {
        // 盘起来的一卷绳子：上面一圈套一圈，侧面一层压一层，中间空着
        let rr = length(q0.xz); let gauge = 0.020; let on_top = step(0.6, abs(ln.y));
        let u = mix(q0.y, rr, on_top) / gauge; let bump = sqrt(max(1.0 - pow(fract(u) * 2.0 - 1.0, 2.0), 0.0));
        let lay = fract(atan2(q0.z, q0.x) * max(rr, 0.03) / 0.022 + u * 0.5 + bump * 0.4);
        c *= (0.35 + 0.75 * bump) * (0.80 + 0.35 * smoothstep(0.1, 0.5, lay) * smoothstep(1.0, 0.7, lay));
        c *= mix(1.0, smoothstep(0.30, 0.42, rr / o.sz.x) * 0.9 + 0.1, on_top); h = bump * 0.006 * mid;
      } if (o.sz.y < 0.012) { s.trans = 0.55 * (1.0 - ch); } } // 远处的旗子、帐篷是薄板，和近处的布一样透光
    case 7u: { // 砖
      let rows = max(round(o.sz.y / 0.045), 1.0); let y = (q0.y + o.sz.y) / (2.0 * o.sz.y) * rows; let row = floor(y);
      let t = select(q0.x, q0.z, ln.x > ln.z) / 0.24 + fract(row * 0.5); let col = floor(t); var j = 1.0;
      if (o.sz.y > 0.07 && ln.y < 0.6) { j = smoothstep(0.003, 0.010, min(min(fract(y), 1.0 - fract(y)) * 0.09, min(fract(t), 1.0 - fract(t)) * 0.24)); }
      let f = fbm(l * 6.0);
      c = mix(vec3f(0.26, 0.24, 0.21), c * (0.62 + 0.45 * f) * (0.8 + 0.4 * h31(vec3f(row, col, seed * 19.0))), j); h = (f * 0.004 + j * 0.006) * near; s.rough = 0.93;
    }
    case 8u: { let g = h31(floor(l * 130.0)); c *= 0.7 + 0.5 * g; h = g * 0.002 * near; s.rough = 0.9;
      // 浅色的粉末快化时，粒和粒粘在一起，变深，有了油光
      c *= 1.0 - 0.55 * smoothstep(480.0, 760.0, o.ct.w) * smoothstep(0.12, 0.35, dot(o.ct.xyz, vec3f(0.3, 0.5, 0.2)));
      let fuse = smoothstep(760.0, 990.0, o.ct.w) * smoothstep(0.12, 0.35, dot(o.ct.xyz, vec3f(0.3, 0.5, 0.2))); c = mix(c, vec3f(0.42, 0.24, 0.10) * (0.8 + 0.4 * noise(l * 9.0)), fuse * 0.8); s.rough = mix(s.rough, 0.25, fuse); h *= 1.0 - fuse; }
    case 9u: { let g = fbm(l * 2.5); c = mix(c * 0.75, vec3f(0.95, 0.98, 1.0), smoothstep(0.5, 0.75, g)); s.rough = 0.16; s.trans = 0.6; h = g * 0.02; }
    case 10u: { s.rough = 0.08; }
    default: { c *= 0.88 + 0.2 * fbm(l * 8.0); }
    case 11u: { c = pow(o.ct.xyz, vec3f(1.7)) * 1.08; s.rough = 0.30; } // 光面塑料：颜色干净，没有纹理
    case 12u: {
      // 绳子：三股拧在一起，股与股之间是深沟
      let a = atan2(q0.z, q0.x) / 6.283 + turn + q0.y / (o.sz.x * 7.0);
      let f = abs(fract(a * 3.0) - 0.5) * 2.0; let groove = smoothstep(1.0, 0.55, f);
      c *= mix(0.80, (0.42 + 0.62 * groove) * (0.86 + 0.26 * noise(vec3f(a * 60.0, q0.y * 90.0, turn * 9.0))), mid);
      s.rough = 0.92; h = groove * o.sz.x * 0.22 * near;
    }
    case 14u: {
      let gloss = guise(o.look, 0u); let fib = guise(o.look, 1u); let grit = guise(o.look, 2u); let lucid = guise(o.look, 3u); let met = f32((o.look >> 22u) & 3u) / 3.0; let slump = max(-o.st.w, 0.0);
      // 大块的深浅，谁都有
      let a = fbm(l * 3.1); let b = noise(l * 14.0);
      c = matte(c) * (0.82 + 0.40 * a);
      // 丝纹顺着最长的方向走
      let long = select(select(vec3f(70.0, 70.0, 5.0), vec3f(70.0, 5.0, 70.0), o.sz.y > max(o.sz.x, o.sz.z)), vec3f(5.0, 70.0, 70.0), o.sz.x > max(o.sz.y, o.sz.z));
      // 正对着丝的断头只看得到一点点，太花了像石头
      let butt = dot(abs(o.ln), step(long, vec3f(10.0))); let thread = noise(l * long + b * 1.5); c *= mix(1.0, 0.66 + 0.62 * thread, fib * mid * (1.0 - 0.75 * butt));
      // 颗粒和小坑
      let q = h31(floor(l * 95.0)); let pit = smoothstep(0.66, 0.80, noise(l * 24.0));
      c *= mix(1.0, (0.76 + 0.42 * q) * (1.0 - 0.38 * pit), grit * near) * mix(1.0, 0.84 + 0.3 * b, grit * mid);
      // 金属：深浅不一的旧色，棱上磨亮
      if (met > 0.0) { let worn = smoothstep(0.030, 0.0, edge) * smoothstep(0.25, 0.7, b + 0.2); c = mix(c, (c * 1.7 + 0.03) * (0.75 + 0.4 * a) * (1.0 + 0.8 * worn), met); }
      // 里头透亮的：云雾一样的浅斑，棱边亮一点
      c = mix(c, c * 1.22 + 0.015, lucid * smoothstep(0.42, 0.62, noise(l * 6.0 + 7.0)) * 0.7); c *= 1.0 + 0.30 * lucid * smoothstep(0.035, 0.0, edge);
      s.trans = lucid * 0.55; s.metal = met * 0.92;
      s.rough = mix(mix(0.92, 0.34, gloss), 0.30 + 0.2 * a, met); s.rough = mix(s.rough, 0.14, slump);
      c = mix(c, c * vec3f(1.05, 0.94, 0.76), slump * 0.6);
      h = (a * 0.006 + thread * 0.0012 * fib * near + (q * 0.0010 - pit * 0.0026) * grit * near) * mid * (1.0 - 0.7 * slump);
    }
    case 13u: {
      // 布：经纬线，每隔一段有一道深一点的织纹；迎光的一面透一点亮
      let u = o.l.xy; let w = sin(u.x * 520.0) * sin(u.y * 520.0) * smoothstep(0.0034, 0.0012, foot);
      let band = smoothstep(0.42, 0.47, abs(fract(u.y / 0.62) - 0.5)) ;
      c *= (0.92 + 0.14 * noise(vec3f(u * 9.0, 2.0)) + 0.16 * w) * (1.0 - 0.22 * band);
      s.rough = 0.95; s.trans = 0.55 * (1.0 - ch); h = w * 0.0006;
    }
  }
  var k = 0.0;
  if (ch > 0.0) {
    let burnt = noise(l * 9.0);
    k = smoothstep(burnt * 0.7, burnt * 0.7 + 0.3, ch);
    // 糖熬成焦糖，越久越深；骨头里的胶先烧黑，再烧就只剩白灰一样的石灰质
    let amber = mix(vec3f(0.42, 0.135, 0.018), vec3f(0.060, 0.016, 0.005), smoothstep(0.30, 1.0, ch + (burnt - 0.5) * 0.3));
    let pale = smoothstep(0.58, 0.95, ch + (burnt - 0.5) * 0.4) * chalk;
    c = mix(c, mix(mix(vec3f(0.022, 0.019, 0.017) * (0.7 + burnt), amber, candy), vec3f(0.62, 0.60, 0.56) * (0.75 + 0.4 * burnt), pale), k); s.metal *= 1.0 - k * 0.7;
    s.rough = mix(s.rough, 0.22, candy * k);
  }
  var t = o.ct.w; if (look == 13u && o.ln.x > 1.0) { t = 480.0 + (o.ln.x - 1.0) * 900.0; }
  let acid = etched(o.look);
  if (acid > 0.0) {
    // 酸蚀：先失去光泽，再烂出一个个坑，坑里积着黄绿的盐渣
    let a = noise(l * 19.0); let pit = smoothstep(0.78 - 0.42 * acid, 0.86 - 0.36 * acid, a * 0.75 + 0.25 * noise(l * 47.0));
    c = mix(c, c * vec3f(0.80, 0.92, 0.62) + vec3f(0.05, 0.06, 0.02), min(acid * 1.6, 1.0));
    c = mix(c, vec3f(0.17, 0.19, 0.055) * (0.5 + 0.9 * noise(l * 60.0)), pit * 0.85);
    s.metal *= 1.0 - min(acid * 1.5, 0.9); s.rough = mix(s.rough, 0.92, min(acid * 2.0, 1.0)); h -= pit * 0.010 * mid;
  }
  if (wet > 0.0) {
    c *= 1.0 - wet * select(select(0.45, 0.58, look >= 12u), 0.36, look == 11u); s.rough = mix(s.rough, select(0.22, 0.12, look == 11u), wet * 0.7);
    if (look == 11u) {
      // 塑料不吸水：挂着一粒粒水珠
      let q = l * 26.0; let id = floor(q); let o3 = vec3f(h31(id), h31(id + 7.0), h31(id + 19.0)) * 0.5 + 0.25;
      let d = length(fract(q) - o3); let bead = smoothstep(0.26, 0.10, d) * step(1.0 - wet * 0.7, h31(id + 31.0)) * mid;
      h += bead * 0.006; c = mix(c, c * 1.5 + 0.10, bead); s.rough = mix(s.rough, 0.05, bead);
    }
  }
  // 里外冷热差得多，面上绷出裂纹：先几道长的，再裂出细的。烧着的时候缝里比面上烫
  var gape = 0.0;
  if (tense > 0.05) {
    let q = select(select(o.l.xy, o.l.zy, ln.x > ln.z), o.l.xz, ln.y > 0.6) + (noise(l * 6.0) - 0.5) * 0.05; let bit = noise(l * 4.0 + 11.0);
    let one = smoothstep(0.030, 0.006, cracks(q * 3.6 + 3.0).x) * smoothstep(bit * 0.6, bit * 0.6 + 0.15, tense);
    let two = smoothstep(0.036, 0.008, cracks(q * 9.0 + 17.0).x) * smoothstep(0.40 + bit * 0.5, 0.60 + bit * 0.5, tense);
    gape = min(one + 0.75 * two, 1.0) * mid; c *= 1.0 - 0.82 * gape; h -= gape * 0.006;
  }
  if (look == 3u && t > 170.0) {
    // 铁烧热了先变色：草黄、紫、蓝，再暗下去开始发红
    let x = (t - 170.0) / 330.0 + (noise(l * 3.0) - 0.5) * 0.30;
    let tint = mix(mix(vec3f(0.74, 0.50, 0.16), vec3f(0.36, 0.10, 0.30), smoothstep(0.22, 0.45, x)), mix(vec3f(0.07, 0.14, 0.42), vec3f(0.10, 0.09, 0.09), smoothstep(0.80, 1.10, x)), smoothstep(0.48, 0.68, x));
    c = mix(c, tint, smoothstep(0.0, 0.18, x) * 0.80);
  }
  if ((look == 2u || look == 7u) && t > 140.0) {
    // 石头和砖烤热了先发红发暗，边角熏黑
    let x = smoothstep(140.0, 420.0, t); let n0 = noise(l * 4.0);
    c = mix(c, c * vec3f(1.02, 0.56, 0.38), x * (0.55 + 0.45 * n0)); c *= 1.0 - 0.55 * x * smoothstep(0.50, 0.75, noise(l * 6.0 + 21.0));
  }
  let still = select(1.0, 0.0, look == 9u || look == 10u);
  // 刚到零下：棱边和朝天的面先蒙一层半透明的细霜，底下的颜色还看得见
  let rime = smoothstep(0.0, -8.0, t) * still * select(1.0, 0.0, look == 11u);
  if (rime > 0.0) {
    let fern = noise(l * vec3f(38.0, 9.0, 38.0) + noise(l * 5.0) * 6.0); let dust = noise(l * 60.0);
    let r = rime * clamp(0.18 + 0.55 * smoothstep(0.10, 0.0, edge) + 0.32 * max(o.n.y, 0.0) + 0.35 * (fern - 0.5), 0.0, 1.0) * (0.75 + 0.5 * dust);
    c = mix(c, vec3f(0.62, 0.72, 0.80), clamp(r, 0.0, 0.85)); s.metal *= 1.0 - 0.8 * min(r * 1.4, 1.0); s.rough = mix(s.rough, 0.62, min(r * 1.4, 1.0));
  }
  let chill = smoothstep(-6.0, -45.0, t) * still;
  if (chill > 0.0) {
    // 霜从朝天的面和棱角长起，越冷盖得越满，近看是一根根针
    var grow = chill * 0.82 + 0.22 * o.n.y * chill + 0.25 * smoothstep(0.05, 0.0, edge) * chill;
    // 人身上只在头顶、肩膀和棱边结一层
    if (look == 11u) { grow = chill * (0.42 + 2.4 * smoothstep(0.1, 0.8, o.n.y) + 1.2 * smoothstep(0.022, 0.004, edge)); }
    let n0 = noise(l * 11.0) * 0.65 + 0.35 * noise(l * vec3f(70.0, 24.0, 70.0)); let f = smoothstep(n0 - 0.12, n0 + 0.34, grow);
    c = mix(c, vec3f(0.80, 0.90, 0.98) * (0.82 + 0.3 * n0), f * 0.74); s.metal *= 1.0 - f; s.rough = mix(s.rough, 0.55, f); h += f * 0.003 * near;
  }
  // 高温发光；木炭表面的余烬有明暗
  var e = blackbody(t);
  if (look == 3u && t > 470.0) {
    // 铁：棱边薄，凉得快，暗一截；面上结着一片片黑皮，皮和皮之间露出更烫的里子。快化时黑皮没了，一片通亮
    let rim = smoothstep(0.045, 0.0, edge) * 150.0; let cloud = (noise(l * 3.1 + 5.0) - 0.5) * 130.0;
    let flake = noise(l * 11.0) * 0.45 + noise(l * 29.0 + 9.0) * 0.35 + noise(l * 70.0 + 5.0) * 0.20; let old = smoothstep(1250.0, 650.0, t);
    let skin = smoothstep(0.50, 0.68, flake) * old;
    let seam = smoothstep(0.035, 0.0, abs(flake - 0.52)) * old * near;
    e = blackbody(t + cloud - rim) * mix(1.0, 0.42, skin) * (1.0 + 0.35 * seam);
    c = mix(c, vec3f(0.035, 0.030, 0.030), max(skin, 0.5)); s.metal *= 0.25; s.rough = mix(s.rough, 0.85, 0.8); h += skin * 0.0022 * near;
  }
  if (t > 480.0 && look != 3u && look != 10u) {
    let g = noise(l * 13.0 + vec3f(0.0, -G.cam.w * 0.35, 0.0));
    // 石头和砖从裂缝里透出红光
    if (look == 2u || look == 7u) { e *= 0.22 + 1.3 * smoothstep(0.16, 0.02, abs(noise(l * 5.0) - 0.5)) * (0.5 + g); } else {
      // 炭只有余烬在明灭；浅色的粉末（沙子）整堆烧透，一粒粒发亮
      let pale = select(0.0, smoothstep(0.12, 0.35, dot(o.ct.xyz, vec3f(0.3, 0.5, 0.2))), look == 8u);
      e *= mix(g * g * 1.3 * (0.12 + k), 0.40 + 0.35 * g + 0.25 * h31(floor(l * 130.0)), pale);
      // 烧不着的（矿物、瓷、金属）没有炭壳，整块烧透，通体发亮
      if (look == 14u) { e = mix(e, blackbody(t) * (0.6 + 0.7 * fbm(l * 3.1) + 0.2 * g), 1.0 - k); c *= 1.0 - 0.82 * (1.0 - k) * smoothstep(480.0, 800.0, t); }
    }
  }
  if (flows(o.look)) {
    // 弱电：一道道微光顺着流过去
    let f = fract((l.x + l.y + l.z) * 1.1 - G.cam.w * 0.8); e += vec3f(0.10, 0.32, 0.85) * smoothstep(0.16, 0.0, abs(f - 0.5));
  }
  if (live(o.look)) {
    // 通电：细细的电弧在表面爬。最低档只泛一层蓝光
    if (G.mood.w < 0.5) { e += vec3f(0.10, 0.22, 0.60); } else {
      let q = l * 4.5 + vec3f(0.0, G.cam.w * 1.9, floor(G.cam.w * 9.0) * 0.37); let a = abs(noise(q) - 0.5); let b = abs(noise(q * 2.3 + 9.0) - 0.5);
      e += vec3f(0.9, 2.4, 7.0) * (smoothstep(0.030, 0.0, a) + 0.6 * smoothstep(0.030, 0.0, b) * smoothstep(0.16, 0.04, a)) + vec3f(0.015, 0.035, 0.10);
    }
  }
  if (k > 0.05 && t > 120.0 && look != 3u && look != 13u) {
    // 焦壳底下还没灭：缝里透着暗红，一明一暗
    let vein = smoothstep(0.055, 0.0, abs(noise(l * 7.0) - 0.5)) + 0.7 * smoothstep(0.045, 0.0, abs(noise(l * 17.0 + 3.0) - 0.5));
    let puff = 0.45 + 0.55 * noise(vec3f(l.xz * 2.2, G.cam.w * 0.7 + l.y));
    e += vec3f(1.5, 0.13, 0.010) * vein * puff * k * smoothstep(120.0, 290.0, t);
  }
  e += blackbody(t + 160.0) * gape * 0.6;
  // 炭才通红；石灰质和糖自己不成炭，只透一点
  e *= 1.0 - 0.88 * max(chalk, candy);
  s.emit = e + o.ct.xyz * max(o.st.w, 0.0) * 7.0;
  s.alb = c;
  return Skin(s, h);
}
@fragment fn fs_part(o: VO) -> @location(0) vec4f {
  let dx = dpdx(o.p); let dy = dpdy(o.p); let foot = max(length(dx), length(dy));
  let ax = dpdx(o.n); let ay = dpdy(o.n);
  var k = surface(o, foot);
  // 不到一个像素宽的倒角，法线在像素里转了大半圈，亮成一粒白点；转得越急就当得越粗糙
  k.s.rough = min(sqrt(k.s.rough * k.s.rough + min(0.6 * (dot(ax, ax) + dot(ay, ay)), 0.9)), 1.0);
  let hx = dpdx(k.h); let hy = dpdy(k.h);
  var n = normalize(o.n);
  if (G.mood.w > 1.5 && distance(o.p, G.cam.xyz) < 45.0) { n = dent(o.p, n, dx, dy, hx, hy); }
  var c = light(o.p, n, k.s);
  if (plain(o.look) == 13u) {
    // 布薄，太阳照着那一面时，背面整片透亮。影子从布的那一头去查，不然它自己就把自己遮了
    let back = max(-dot(n, G.sun.xyz), 0.0);
    if (back > 0.02) { c += k.s.alb * G.sunc.xyz * G.sun.w * back * k.s.trans * 0.85 * shade_shadow(o.p + G.sun.xyz * 0.35, -n); }
  }
  return vec4f(fog(c, o.p), 1.0);
}
@fragment fn fs_glass(o: VO) -> @location(0) vec4f {
  let n = normalize(o.n); let v = normalize(G.cam.xyz - o.p);
  let f = 0.05 + 0.95 * pow(1.0 - abs(dot(n, v)), 4.0);
  let t = o.ct.w;
  // 刚凝住的玻璃红热、不透明；往下凉先是琥珀色，里面发混，再一点点清透
  let red = smoothstep(430.0, 900.0, t); let warm = smoothstep(90.0, 480.0, t);
  let swirl = noise(o.l * 5.0 + vec3f(0.0, 0.0, 3.0));
  // 有自己颜色的（松香、糖块）：颜色越深越不透；清的（金刚石、有机玻璃）和玻璃一样
  let own = f32((o.look >> 10u) & 1u); let low = min(o.ct.x, min(o.ct.y, o.ct.z)); let dye = own * smoothstep(0.90, 0.35, low);
  var s: Surf; s.alb = mix(mix(o.ct.xyz * 0.15, pow(o.ct.xyz, vec3f(1.9)) * (0.75 + 0.5 * swirl), dye), vec3f(0.42, 0.22, 0.09), warm * 0.8 * (1.0 - dye)); s.rough = mix(0.08, 0.22, red);
  s.emit = blackbody(t) * (0.55 + 0.35 * swirl) + o.ct.xyz * o.st.w * 7.0 + vec3f(0.30, 0.045, 0.008) * smoothstep(330.0, 520.0, t) * (1.0 - red);
  // 里外冷热差得多，绷出一道道细纹，越绷越密，最后才碎
  var web = 0.0; let tense = o.st.y;
  if (tense > 0.02) {
    let an = abs(o.ln); let q = select(select(o.l.xy, o.l.zy, an.x > an.z), o.l.xz, an.y > 0.6);
    let near = smoothstep(14.0, 3.0, distance(o.p, G.cam.xyz));
    // 先是几道长纹，再在当中裂出细的；哪一片先裂各不相同
    let one = smoothstep(0.022, 0.004, cracks(q * 3.4 + 3.0).x); let two = smoothstep(0.030, 0.006, cracks(q * 9.0 + 17.0).x);
    let bit = noise(o.l * 4.0 + 11.0);
    web = (one * smoothstep(bit * 0.7, bit * 0.7 + 0.15, tense) + 0.7 * two * smoothstep(0.45 + bit * 0.5, 0.65 + bit * 0.5, tense)) * near;
    web = min(web, 1.0); s.alb = mix(s.alb, vec3f(0.86, 0.92, 0.94), web); s.rough = mix(s.rough, 0.5, web);
  }
  let chill = smoothstep(2.0, -28.0, o.ct.w); var ice = 0.0;
  if (chill > 0.0) { ice = smoothstep(0.75, 0.35, noise(o.l * 9.0) + 0.75 - chill) * 0.85; s.alb = mix(s.alb, vec3f(0.80, 0.90, 0.98), ice); s.rough = mix(s.rough, 0.6, ice); }
  if (live(o.look)) { s.emit += vec3f(0.10, 0.25, 0.7); }
  let c = light(o.p, n, s) + sky(reflect(-v, n)) * f * 0.6 * (1.0 - ice);
  let a = clamp(0.20 + 0.52 * dye + 0.10 * own + f * 0.6 + web * 0.8 + o.st.w + ice + warm * 0.30 + red * 0.55, 0.0, 1.0);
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
  // 火山地上离熔岩多近，烤焦的一圈用
  o.s.w = 0.0;
  if (o.z.z > 0.05) {
    for (var k = 0; k < 24; k++) {
      let r = f32(k / 8 + 1) * 2.4; let e = f32(k) * 0.7854 + f32(k / 8) * 0.39;
      let m = at(clamp(x + i32(round(cos(e) * r)), 0, N - 1), clamp(z + i32(round(sin(e) * r)), 0, N - 1));
      if (field[m * 2].y > 0.02 && liquid[m].w > 1.4) { o.s.w = max(o.s.w, 1.15 - 0.30 * f32(k / 8)); }
    }
  }
  o.clip = G.vp * vec4f(o.p, 1.0);
  return o;
}
// 泥块之间的裂缝：x 离最近的缝多远，yz 朝缝的方向
fn cracks(p: vec2f) -> vec3f {
  let i = floor(p); let f = p - i;
  var best = 9.0; var r0 = vec2f(0.0); var i0 = vec2f(0.0);
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
    let o = vec2f(f32(x), f32(y)); let c = i + o;
    let r = o + 0.15 + 0.7 * vec2f(h31(vec3f(c, 1.0)), h31(vec3f(c, 2.0))) - f; let d = dot(r, r);
    if (d < best) { best = d; r0 = r; i0 = o; }
  } }
  var e = 9.0; var dir = vec2f(0.0);
  for (var y = -2; y <= 2; y++) { for (var x = -2; x <= 2; x++) {
    let o = i0 + vec2f(f32(x), f32(y)); let c = i + o;
    let r = o + 0.15 + 0.7 * vec2f(h31(vec3f(c, 1.0)), h31(vec3f(c, 2.0))) - f; let v = r - r0;
    if (dot(v, v) > 1e-4) { let t = normalize(v); let d = dot(0.5 * (r + r0), t); if (d < e) { e = d; dir = t; } }
  } }
  return vec3f(e, dir);
}
// 这一点的草木黄了几成
fn golden(p: vec2f) -> f32 { return 1.0 - smoothstep(G.fall.z, max(G.fall.w, G.fall.z + 0.01), distance(p, G.fall.xy) + step(G.fall.w, 0.0) * 1e6); }
// 秋草的颜色：偏黄，但压着，不和火混
fn straw(c: vec3f, k: f32) -> vec3f {
  let q = c * mix(vec3f(1.20, 0.98, 0.90), vec3f(1.52, 1.08, 1.05), k);
  return mix(q, vec3f(dot(q, vec3f(0.30, 0.59, 0.11))) * vec3f(1.10, 1.0, 0.72), 0.36);
}
// 大小不一的石块：xyz 是这一块朝哪边歪（0 到 1），w 是离块和块的缝多远
fn chunks(p: vec3f) -> vec4f {
  let i = floor(p); let f = p - i; var a = 9.0; var b = 9.0; var id = vec3f(0.0);
  for (var k = 0; k < 27; k++) {
    let o = vec3f(f32(k % 3), f32(k / 3 % 3), f32(k / 9)) - 1.0; let c = i + o;
    let h = vec3f(h31(c), h31(c + 71.0), h31(c + 137.0)); let r = o + 0.1 + 0.8 * h - f; let d = dot(r, r);
    if (d < a) { b = a; a = d; id = h; } else if (d < b) { b = d; }
  }
  return vec4f(id, sqrt(b) - sqrt(a));
}
// 一格格的数揉平滑用的权重：离中间那格多远（-0.5 到 0.5），左中右三格各占多少
fn soft3(f: f32) -> vec3f { return vec3f(0.5 * (0.5 - f) * (0.5 - f), 0.75 - f * f, 0.5 * (0.5 + f) * (0.5 + f)); }
// 泼湿的地方：湿到哪里按格子记，直接连线是带折角的硬边，揉圆了再弄得参差一点。整片一样湿的地方不变
fn soggy(p: vec3f) -> f32 {
  let g = (p.xz - G.org.xy) / CELL; let i = vec2i(floor(g + 0.5)); let f = g - vec2f(i);
  let wx = soft3(f.x); let wz = soft3(f.y); var w = 0.0; var top = 0.0;
  for (var k = 0; k < 9; k++) {
    let x = k % 3; let z = k / 3;
    let d = max(field[at(clamp(i.x + x - 1, 0, N - 1), clamp(i.y + z - 1, 0, N - 1)) * 2 + 1].z, 0.0);
    w += d * wx[x] * wz[z]; top = max(top, d);
  }
  let part = w / max(top, 0.001);
  return w * smoothstep(0.14, 0.62, part + (noise(vec3f(p.x * 2.3, 5.0, p.z * 2.3)) - 0.5) * 0.36 * smoothstep(1.0, 0.8, part));
}
// 地面的样子，近处和远景共用。第三个返回值：粗糙、缝里透出的火光。s：草 焦 湿 火；f：细节的疏密，远处细节放大免得闪
fn soil(p: vec3f, n0: vec3f, s0: vec4f, z: vec4f, t: f32, f: f32) -> array<vec3f, 3> {
  let q = p * f;
  let a = fbm(q * 1.3); let b = noise(q * 9.0); let g = noise(q * 38.0 * min(f + 0.2, 1.0));
  let e = 0.02;
  // 细小的起伏走远会糊成布纹，收掉，看不见就不算
  var n = n0;
  let bump = 0.9 * smoothstep(48.0, 10.0, distance(p, G.cam.xyz));
  if (bump > 0.0) { n = normalize(n0 + vec3f(noise(q * 9.0 + vec3f(e * 9.0, 0, 0)) - b, 0.0, noise(q * 9.0 + vec3f(0, 0, e * 9.0)) - b) * bump); }
  let dirt = mix(vec3f(0.235, 0.165, 0.105), vec3f(0.36, 0.275, 0.185), a) * (0.8 + 0.3 * g);
  var grass = mix(vec3f(0.066, 0.118, 0.030), vec3f(0.165, 0.198, 0.058), a) * (0.70 + 0.5 * b);
  // 草叶画不到的远处，地面自己带上草丛的样子：一簇簇亮的叶尖，中间是暗的草根
  let lawn = smoothstep(14.0, 55.0, distance(p, G.cam.xyz));
  let tuft = smoothstep(0.34, 0.70, mix(b, g, 0.45 * smoothstep(0.3, 0.6, f)));
  grass = mix(grass, mix(vec3f(0.058, 0.100, 0.026), mix(vec3f(0.160, 0.215, 0.060), vec3f(0.235, 0.235, 0.085), a), tuft), lawn * 0.75);
  let gold = golden(p.xz);
  if (gold > 0.0) { grass = mix(grass, straw(grass, smoothstep(0.30, 0.70, a)), gold); }
  grass = mix(grass, grass * vec3f(0.60, 0.58, 0.62), z.w);
  let steep = smoothstep(0.80, 0.62, n0.y + (a - 0.5) * 0.15);
  var rock = vec3f(0.30, 0.27, 0.23);
  if (steep > 0.0) {
    // 岩壁：远看是斜着的岩层，一层深一层浅；走近了层理淡下去，断成一截一截，看到的是大块的石面、裂缝和麻点
    let far = smoothstep(18.0, 110.0, distance(p, G.cam.xyz));
    let w = noise(p * 0.06) * 3.0 + noise(p * 0.45) * 0.55;
    let y = p.y * 0.62 + p.x * 0.10 + p.z * 0.04 + w; let row = floor(y);
    let band = h31(vec3f(row, 3.0, 8.0));
    let broken = smoothstep(0.42, 0.62, noise(vec3f(p.x * 0.33, row * 2.7, p.z * 0.33)));
    let lip = mix(1.0, smoothstep(0.0, 0.22, fract(y)), broken * mix(0.45, 1.0, far));
    // 竖着的裂缝只在一部分石块上有，宽窄不一
    let split = smoothstep(0.004, 0.030, abs(noise(vec3f(p.x * 0.50, p.y * 0.16 + row * 3.7, p.z * 0.50)) - 0.5) + 0.05 * (1.0 - broken));
    // 石面一片片深浅不同，过渡是渐变的，边上被细纹打碎
    let slab = clamp(noise(p * 0.62 + 7.0) * 0.6 + noise(p * 1.9 + 17.0) * 0.4 + (b - 0.5) * 0.35, 0.0, 1.0);
    let tone = mix(0.20 * slab + 0.22 * band + 0.58 * a, 0.62 * band + 0.38 * a, far);
    let pit = mix((0.90 + 0.20 * b) * (0.94 + 0.12 * g), 0.86 + 0.28 * b, far);
    rock = mix(vec3f(0.215, 0.195, 0.175), vec3f(0.385, 0.35, 0.295), tone) * pit * mix(0.80, 1.0, lip) * mix(0.84, 1.0, split);
    let tilt = (vec3f(noise(p * 1.1 + 5.0), 0.5, noise(p * 1.1 + 29.0)) - 0.5) * 0.60 * (1.0 - far);
    n = normalize(n + tilt * steep - vec3f(0.0, (1.0 - lip) * 0.35 * steep, 0.0));
    // 凿出来似的石面：一大块一大块各朝各的方向，大块上再崩出小块。层理是横的，所以石块扁
    if (far < 1.0) {
      // 转个角度再切，块的边才不会和坐标轴平行
      let v = vec3f(p.x * 0.80 + p.z * 0.60, p.y + p.x * 0.16 + p.z * 0.07, p.z * 0.80 - p.x * 0.60);
      let big = chunks(v * vec3f(0.42, 1.05, 0.42));
      let close = smoothstep(26.0, 7.0, distance(p, G.cam.xyz)); var bit = vec4f(0.5, 0.5, 0.5, 1.0);
      if (close > 0.0) { bit = chunks(v * vec3f(1.15, 2.6, 1.15) + 5.0); }
      let k = steep * (1.0 - far); let worn = smoothstep(0.30, 0.58, noise(p * 0.55 + 3.0));
      n = normalize(n + (big.xyz - 0.5) * vec3f(0.36, 0.52, 0.36) * k + (bit.xyz - 0.5) * 0.24 * k * close * worn);
      // 只有一部分石块之间裂开看得见，其余的靠明暗分出来
      let open = smoothstep(0.45, 0.65, noise(p * 0.7 + 47.0));
      let gap = mix(1.0, smoothstep(-0.02, 0.075, big.w + (b - 0.5) * 0.08), 0.50 * open) * mix(1.0, smoothstep(0.0, 0.10, bit.w), 0.22 * close * worn);
      rock *= mix(1.0, gap * (0.86 + 0.28 * big.x) * (0.96 + 0.08 * bit.y), 1.0 - far);
      // 朝天的石面落了土，长一点苔
      rock = mix(rock, rock * vec3f(0.80, 0.92, 0.62), smoothstep(0.45, 0.75, n.y + (a - 0.5) * 0.5) * 0.35 * (1.0 - far) * (1.0 - z.x));
    }
  }
  var c = mix(dirt, vec3f(0.115, 0.095, 0.06) * (0.7 + 0.6 * a), z.w);
  // 沙漠：风吹出的细纹
  let rip = 0.5 + 0.5 * sin((p.x * 0.8 + p.z * 0.5 + noise(p * 0.35) * 5.0) * 4.0);
  let dune = mix(vec3f(0.490, 0.315, 0.170), vec3f(0.575, 0.395, 0.225), a) * (0.84 + 0.12 * g + 0.14 * rip * f);
  c = mix(c, dune, z.y);
  // 火山灰地：黑色的火山渣，一片片凝住的熔岩壳露在外面，裂成大块；靠近熔岩的地方烤得焦黑，缝里透红
  let ash = smoothstep(0.08, 0.50, z.z + (a - 0.5) * 0.25); var ember = 0.0;
  if (ash > 0.0) {
    let away = distance(p, G.cam.xyz); let scorch = clamp(s0.w, 0.0, 1.0);
    let sheet = smoothstep(0.49, 0.57, noise(p * 0.115 + 40.0) * 0.75 + noise(p * 0.5 + 9.0) * 0.25 + 0.30 * scorch);
    let speck = smoothstep(0.55, 0.85, noise(q * 21.0));
    var cinder = mix(vec3f(0.019, 0.017, 0.018), vec3f(0.050, 0.043, 0.041), a) * (0.65 + 0.7 * g);
    cinder = mix(cinder, vec3f(0.105, 0.058, 0.042), speck * 0.45 * smoothstep(0.45, 0.65, noise(p * 0.21)));
    // 风把细灰堆在低处，颜色浅一点
    cinder = mix(cinder, vec3f(0.062, 0.057, 0.056) * (0.80 + 0.4 * g), smoothstep(0.52, 0.72, noise(p * vec3f(0.16, 0.2, 0.34) + 77.0)) * 0.7 * (1.0 - scorch));
    if (sheet > 0.0 && away < 150.0) {
      let k = smoothstep(150.0, 70.0, away) * sheet;
      let w = (vec2f(noise(p * 0.7 + 3.0), noise(p * 0.7 + 21.0)) - 0.5) * 1.3;
      let plate = cracks(p.xz * 0.52 + w); let wide = 0.03 + 0.05 * a;
      let seam = smoothstep(wide, wide * 0.3, plate.x + (b - 0.5) * 0.03);
      let rope = 0.5 + 0.5 * sin((p.x * 0.7 + p.z + noise(p * 0.8) * 5.0) * 6.5);
      let slab = mix(vec3f(0.030, 0.028, 0.030), vec3f(0.066, 0.062, 0.064), rope * 0.5 + 0.5 * b) * (0.75 + 0.5 * a);
      cinder = mix(cinder, mix(slab, vec3f(0.008), seam), k);
      n = normalize(n - vec3f(plate.y, 0.0, plate.z) * 0.55 * smoothstep(0.20, 0.03, plate.x) * k + (vec3f(b, 0.5, noise(p * 6.0 + 5.0)) - 0.5) * 0.35 * k);
      // 岸上的缝只在紧挨着熔岩的地方透一点暗红，不能亮得像熔岩，不然分不清哪里能站
      ember = smoothstep(wide * 0.7, 0.0, plate.x + (b - 0.5) * 0.02) * k * smoothstep(0.80, 1.10, scorch + (noise(p * 0.9 + vec3f(0.0, G.cam.w * 0.08, 0.0)) - 0.5) * 0.5);
    }
    cinder *= 1.0 - 0.55 * scorch;
    // 靠着熔岩的一圈结了灰褐的硬皮，宽窄不一，往外渐渐没掉
    cinder = mix(cinder, vec3f(0.046, 0.039, 0.036) * (0.55 + 0.9 * a), smoothstep(0.55, 1.15, s0.w + (noise(p * 0.55 + 13.0) - 0.5) * 0.7 + (a - 0.5) * 0.3) * 0.85);
    c = mix(c, cinder, ash);
  }
  // 草和泥地的交界：大的弯、小的缺口、零星的草根混在一起，边上先是一圈踩实的深色土和干草
  let ragged = s0.x + (b - 0.5) * 0.34 + (noise(p * 2.1 + 61.0) - 0.5) * 0.34 + (g - 0.5) * 0.24;
  let fringe = smoothstep(0.02, 0.22, ragged) * smoothstep(0.62, 0.30, ragged) * (1.0 - z.y) * (1.0 - ash);
  c = mix(c, mix(vec3f(0.150, 0.112, 0.066), vec3f(0.230, 0.205, 0.090), g) * (0.75 + 0.5 * a), fringe * 0.70);
  c = mix(c, grass, smoothstep(0.16, 0.48, ragged) * (1.0 - 0.85 * ash));
  if (G.gale.w > 0.0) {
    // 风从草坡上扫过：一道道明暗跟着跑，从高处也看得见风往哪边吹
    let hard = stiff(length(windy(p.xz).xy));
    if (hard > 0.0) { c *= 1.0 + 0.42 * hard * (gusty(p.xz) - 0.45) * smoothstep(0.16, 0.48, ragged) * smoothstep(0.80, 0.95, n0.y); }
  }
  c = mix(c, mix(mix(rock, vec3f(0.400, 0.255, 0.155) * (0.72 + 0.36 * a + 0.20 * sin(p.y * 2.3 + a * 1.5)), z.y), vec3f(0.054, 0.049, 0.051) * (0.7 + 0.7 * b) * (0.6 + rock.x * 1.6), ash), steep);
  // 崖脚：崩下来的碎石
  let slope = smoothstep(0.93, 0.80, n0.y) * (1.0 - steep) * (1.0 - z.y) * smoothstep(40.0, 20.0, distance(p, G.cam.xyz)) * (1.0 - smoothstep(0.35, 0.8, s0.x)) * smoothstep(1.2, 1.6, p.y);
  if (slope > 0.0) {
    let st = chunks(p * 4.3); let k = slope * step(0.50 + 0.3 * a, st.x);
    c = mix(c, mix(vec3f(0.17, 0.155, 0.135), vec3f(0.28, 0.255, 0.22), st.y) * mix(1.0, 0.22, ash) * smoothstep(0.02, 0.14, st.w), k); n = normalize(n + (st.xyz - 0.5) * 0.9 * k);
  }
  // 久旱的地：发白，裂成一块块，块边翘起来
  let thirst = clamp(-s0.z, 0.0, 1.0) * (1.0 - clamp(G.env.z * 3.0, 0.0, 1.0));
  if (thirst > 0.01) {
    let gap = cracks(p.xz * 1.5 + (vec2f(noise(p * 0.9 + 3.0), noise(p * 0.9 + 21.0)) - 0.5) * 1.1 + (vec2f(b, noise(q * 9.0 + 21.0)) - 0.5) * 0.12);
    let fine = cracks(p.xz * 5.2 + 13.0);
    let near = smoothstep(60.0, 12.0, distance(p, G.cam.xyz));
    let k = smoothstep(0.25, 0.75, thirst + (a - 0.5) * 0.5);
    var crust = mix(vec3f(0.235, 0.165, 0.100), vec3f(0.345, 0.262, 0.170), a) * (0.80 + 0.22 * g);
    crust *= 1.0 + 0.14 * smoothstep(0.05, 0.12, gap.x) * smoothstep(0.30, 0.12, gap.x);
    crust *= mix(1.0, smoothstep(0.0, 0.05, fine.x) * 0.25 + 0.75, near);
    crust = mix(crust * vec3f(0.26, 0.22, 0.19), crust, smoothstep(0.006, 0.020 + 0.035 * a, gap.x));
    c = mix(c, crust, k);
    n = normalize(n + vec3f(gap.y, 0.0, gap.z) * 0.35 * smoothstep(0.14, 0.02, gap.x) * k * near);
  }
  // 碎石
  let pb = smoothstep(0.82, 0.88, noise(q * 10.5 + 40.0)) * (1.0 - smoothstep(0.1, 0.4, s0.x)) * (1.0 - z.y);
  c = mix(c, vec3f(0.30, 0.27, 0.23) * (0.7 + 0.5 * g) * (1.0 - 0.80 * ash), pb * 0.7);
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
  var damp = s0.z; let by = distance(p, G.cam.xyz);
  if (damp > max(G.env.z, 0.0) && by < 45.0) { damp = mix(soggy(p), damp, smoothstep(30.0, 45.0, by)); }
  let w = clamp(max(damp, G.env.z * (1.0 - snow)), 0.0, 1.0); c *= 1.0 - (0.42 + 0.20 * (1.0 - smoothstep(0.1, 0.5, s0.x)) * (1.0 - snow)) * w;
  var rough = mix(0.95 - 0.2 * snow, 0.35, w * 0.7);
  // 湿透了，平地的低处积起浅浅一层水：映着天，边上一圈泥色更深
  let soaked = smoothstep(0.45, 0.95, w) * smoothstep(0.955, 0.99, n0.y) * (1.0 - snow) * (1.0 - z.y * 0.7) * smoothstep(70.0, 40.0, distance(p, G.cam.xyz));
  if (soaked > 0.0) {
    let dip = noise(vec3f(p.xz * 0.55, 2.0)) * 0.7 + noise(vec3f(p.xz * 1.9, 8.0)) * 0.3 + (0.5 - a) * 0.12 + 0.10 * smoothstep(0.5, 0.1, s0.x);
    let lv = dip - mix(0.88, 0.635, soaked);
    let pud = smoothstep(0.0, 0.022, lv);
    c *= 1.0 - 0.35 * smoothstep(-0.09, 0.0, lv) * (1.0 - pud);
    c = mix(c, c * 0.42, pud); rough = mix(rough, 0.03, pud);
    var ring = vec2f(0.0);
    if (G.env.y > 0.03 && pud > 0.0) { ring = rings(p.xz, G.cam.w) * 0.10 * min(G.env.y * 1.5, 1.0) * smoothstep(24.0, 6.0, distance(p, G.cam.xyz)); }
    n = normalize(mix(n, vec3f(ring.x, 1.0, ring.y), pud));
  }
  return array<vec3f, 3>(c, n, vec3f(rough, ember * (1.0 - snow) * (1.0 - w), 0.0));
}
// 这一点的草被踩倒了几成
fn trod(p: vec2f) -> f32 {
  if (any(abs(p - G.cam.xz) > vec2f(31.0))) { return 0.0; }
  let u = p / 0.25 - 0.5; let i = vec2i(floor(u)); let f = fract(u); var k: array<f32, 4>;
  for (var n = 0; n < 4; n++) {
    let q = (i + vec2i(n & 1, n >> 1)) & vec2i(255); let m = tread[q.y * 256 + q.x];
    k[n] = floor(m.y) / 255.0 * (1.0 - smoothstep(5.0, 29.0, G.cam.w - m.x));
  }
  return mix(mix(k[0], k[1], f.x), mix(k[2], k[3], f.x), f.y);
}
@fragment fn fs_ground(o: TO) -> @location(0) vec4f {
  let k = soil(o.p, normalize(o.n), o.s, o.z, o.t, 1.0);
  var s: Surf; s.alb = k[0]; s.rough = k[2].x; s.emit = blackbody(o.t) * 0.6 + vec3f(0.30, 0.022, 0.003) * k[2].y;
  // 倒下的草铺在地上，叶子的背面发白
  if (o.s.x > 0.2) { s.alb = mix(s.alb, vec3f(0.190, 0.215, 0.085) * (1.0 - 0.9 * clamp(o.s.y, 0.0, 1.0)), 0.55 * trod(o.p.xz) * smoothstep(0.2, 0.6, o.s.x) * (1.0 - o.z.x)); }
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
// 远处的水面：看不见底，主要是天的倒影。d 是水深
fn open_sea(p: vec3f, d: f32) -> vec3f {
  let far = distance(p, G.cam.xyz);
  let w = p2(p.xz, G.cam.w) / (1.0 + far * 0.06);
  // 细浪远了看不清，换成大片的涌浪和风吹过的暗纹，水面才不会糊成一片天色
  let big = noise(vec3f(p.x * 0.050, p.z * 0.12, G.cam.w * 0.10)) - 0.5; let gust = noise(vec3f(p.xz * 0.011, 5.0)) - 0.5;
  let k = smoothstep(40.0, 260.0, far);
  let n = normalize(vec3f(w.x + big * 0.10 * k, 1.0, w.y + big * 0.16 * k));
  var s: Surf; s.alb = mix(vec3f(0.0085, 0.044, 0.051), vec3f(0.05, 0.085, 0.075), smoothstep(2.2, 0.0, d)); s.rough = 0.06;
  s.alb = mix(s.alb, vec3f(0.018, 0.023, 0.011), clamp(G.wind.w, 0.0, 1.0));
  return fog(light(p, n, s) * (1.0 + (big * 0.35 + gust * 0.40) * k * (1.0 + 1.6 * G.sunc.w)), p);
}
@fragment fn fs_far(o: RO) -> @location(0) vec4f {
  let l = o.p.xz - G.org.xy;
  if (all(l > vec2f(1.0)) && all(l < vec2f(SIZE - 1.0))) { discard; }
  let dist = distance(o.p, G.cam.xyz);
  if (o.d > 0.0) {
    let cold = smoothstep(0.3, 0.6, o.z.x);
    if (cold <= 0.0) { return vec4f(open_sea(o.p, o.d), 1.0); }
    let n = vec3f(0.0, 1.0, 0.0);
    var s: Surf; s.alb = mix(vec3f(0.0085, 0.044, 0.051), vec3f(0.66, 0.78, 0.86), cold); s.rough = mix(0.06, 0.3, cold);
    return vec4f(fog(light(o.p, n, s), o.p), 1.0);
  }
  let k = soil(o.p, normalize(o.n), vec4f(o.s.xy, 0.0, 0.0), o.z, 18.0 - 30.0 * o.z.x, mix(0.45, 0.07, smoothstep(90.0, 400.0, dist)));
  // 太远而不画出来的树林，用颜色表示
  let wood = o.s.z * smoothstep(380.0, 520.0, dist) * (1.0 - max(o.z.y, o.z.z)) * smoothstep(1.0, 2.5, o.p.y) * smoothstep(0.7, 0.85, o.n.y);
  var s: Surf; s.alb = mix(k[0], vec3f(0.045, 0.075, 0.03) * (0.7 + 0.6 * noise(o.p * 0.11)) + vec3f(0.25, 0.27, 0.30) * o.z.x, wood * 0.8);
  s.rough = 0.95;
  // 焦痕比烧透还多一档的是熔岩：黑壳中间透着红
  let pool = smoothstep(0.90, 1.07, o.s.y);
  if (pool > 0.0) {
    let v = noise(vec3f(o.p.xz * 0.16, G.cam.w * 0.02)); let web = smoothstep(0.10, 0.02, abs(noise(vec3f(o.p.xz * 0.34, 3.0)) - 0.5));
    s.emit = (vec3f(0.42, 0.040, 0.005) + vec3f(1.5, 0.36, 0.04) * max(web * 0.7, smoothstep(0.55, 0.80, v))) * pool;
  }
  return vec4f(fog(light(o.p, k[1], s), o.p), 1.0);
}

// ───────── 草 ─────────
// 两层：近处一根根，25 米以外一丛丛，叶子宽一些。两层都偏在镜头前面，背后看不见的地方不浪费。
// 交界处每根草按自己的号码一根根地少下去、矮下去，看不出一条线
struct GO { @location(9) sw: f32, @location(3) lay: f32, @builtin(position) clip: vec4f, @location(0) p: vec3f, @location(1) k: f32, @location(2) r: vec2f };
@vertex fn vs_grass(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> GO {
  var o: GO; o.clip = vec4f(0, 0, -9, 1);
  let tuft = ii >= 8100u;
  let W = select(90, 78, tuft); let sp = select(0.23, 0.72, tuft); let n = i32(ii) - select(0, 8100, tuft);
  let g = vec2f(f32(n % W - W / 2), f32(n / W - W / 2));
  let ahead = cross(G.up.xyz, G.right.xyz).xz;
  let half = f32(W) * sp * 0.5; let mid = G.cam.xz + ahead * half * 0.78;
  let b = (floor(mid / sp) + g) * sp;
  let r = h31(vec3f(b.x * 7.1, b.y * 5.3, 1.0)); let r2 = h31(vec3f(b.y * 9.7, b.x * 3.1, 7.0));
  let xz = b + (vec2f(r, r2) - 0.5) * sp * 1.6;
  let to = xz - G.cam.xz; let d = length(to);
  // 离这一层的边还有多远，离镜头多远，合起来决定这根草长不长
  let off = abs(xz - mid); let edge = half - max(off.x, off.y);
  var grow = clamp(edge / (half * 0.35) * 1.5 - r2 * 0.5, 0.0, 1.0);
  if (tuft) { grow *= smoothstep(0.0, 0.25, smoothstep(7.0, 17.0, d) - r * 0.75) * smoothstep(0.0, 0.3, 1.0 - smoothstep(24.0, 50.0, d) - r2 * 0.7); }
  else { grow *= smoothstep(0.0, 0.3, 1.0 - smoothstep(8.0, 18.0, d) - r2 * 0.7); }
  // 背后的不用查地形
  if (grow <= 0.0 || (d > 3.0 && dot(to, ahead) < 0.0 && dot(ahead, ahead) > 0.5)) { return o; }
  let u = (xz - G.org.xy) / CELL; let c = vec2i(floor(u)); let f = fract(u);
  if (any(c < vec2i(0)) || any(c >= vec2i(N - 1))) { return o; }
  let i0 = at(c.x, c.y); let i1 = at(c.x + 1, c.y); let i2 = at(c.x, c.y + 1); let i3 = at(c.x + 1, c.y + 1);
  let a0 = field[i0 * 2]; let a1 = field[i1 * 2]; let a2 = field[i2 * 2]; let a3 = field[i3 * 2]; let s0 = field[i0 * 2 + 1];
  let h = mix(mix(a0.x, a1.x, f.x), mix(a2.x, a3.x, f.x), f.y);
  let gr = mix(mix(s0.x, field[i1 * 2 + 1].x, f.x), mix(field[i2 * 2 + 1].x, field[i3 * 2 + 1].x, f.x), f.y);
  // 从高处往下看，一丛丛的立不起来，不画
  if (tuft) { grow *= 1.0 - smoothstep(6.0, 14.0, G.cam.y - h); }
  // 烫到两百多度的地方，草早就没了
  let sear = 1.0 - smoothstep(160.0, 280.0, max(max(a0.z, a1.z), max(a2.z, a3.z)));
  // 陡坡上露着石头，不长草
  let slope = length(vec2f(a1.x + a3.x - a0.x - a2.x, a2.x + a3.x - a0.x - a1.x)) * 0.5 / CELL;
  let hgt = (1.0 - smoothstep(0.70, 1.05, slope + (r - 0.5) * 0.2)) * sear * (0.13 + 0.24 * r) * smoothstep(0.25, 0.8, gr) * grow;
  if (hgt < 0.02) { return o; }
  // 被踩过：先躺着，再慢慢起来，各根快慢不一
  var lie = 0.0; var fall = vec2f(0.0);
  if (all(abs(to) < vec2f(31.0))) {
    let q = vec2i(floor(xz / 0.25)) & vec2i(255); let m = tread[q.y * 256 + q.x];
    if (m.y > 0.0) {
      lie = floor(m.y) / 255.0 * (1.0 - smoothstep(5.0, 29.0, (G.cam.w - m.x) * (1.0 + 0.5 * r2)));
      let w = fract(m.y) * 6.2832 + (r - 0.5) * 1.1; fall = vec2f(cos(w), sin(w)) * lie;
    }
  }
  let blade = i32(vi) / 3; let v = i32(vi) % 3;
  let ang = r2 * 6.28 + f32(blade) * 2.1;
  let dir = vec2f(cos(ang), sin(ang)); let side = vec2f(-dir.y, dir.x);
  var p = vec3f(xz.x, h, xz.y) + vec3f(dir.x, 0.0, dir.y) * select(0.03, 0.12, tuft);
  if (v == 2) {
    let wind = (1.0 - lie) * (sin(G.cam.w * 1.7 + xz.x * 0.6 + xz.y * 0.4) * 0.3 + sin(G.cam.w * 3.1 + r * 9.0) * 0.12 + G.wind.x * 0.05 + sin(G.cam.w * 4.0 + xz.x * 0.35) * length(G.wind.xy) * 0.04);
    var tip = vec3f(dir.x * 0.35 + wind + fall.x * 1.0, 1.0 - 0.92 * lie, dir.y * 0.35 + wind * 0.4 + fall.y * 1.0);
    if (G.gale.w > 0.0) {
      // 大风里整片往下风倒，阵风扫到哪，哪里伏得更低；草的长短不变
      let w = windy(xz); let hard = stiff(length(w.xy)) * (1.0 - lie);
      if (hard > 0.0) {
        let g = gusty(xz); let a = min(hard * (0.55 + 0.75 * g + 0.25 * (r2 - 0.5)) + 0.10 * hard * sin(G.cam.w * 12.0 + r * 30.0 + xz.x), 1.38);
        let d = normalize(w.xy) * sin(a); let low = vec3f(d.x + dir.x * 0.12, cos(a), d.y + dir.y * 0.12);
        tip = mix(tip, low, min(hard * 1.6, 1.0)); o.lay = hard * g;
      }
    }
    p += tip * hgt; o.k = 1.0;
  } else { let w = (f32(v) - 0.5) * select(0.032, 0.07 + 0.0026 * d, tuft); p += vec3f(side.x * w, -0.01, side.y * w); o.k = 0.0; }
  o.sw = unpack4x8unorm(zones[i0]).w;
  o.p = p; o.r = vec2f(r, s0.y); o.clip = G.vp * vec4f(p, 1.0);
  return o;
}
@fragment fn fs_grass(o: GO) -> @location(0) vec4f {
  var s: Surf;
  let c = mix(vec3f(0.050, 0.092, 0.022), mix(vec3f(0.165, 0.245, 0.062), vec3f(0.36, 0.34, 0.13), o.r.x * o.r.x), o.k);
  s.alb = mix(mix(c, straw(c, o.r.x), golden(o.p.xz)) * mix(vec3f(1.0), vec3f(0.66, 0.62, 0.66), o.sw), vec3f(0.03), clamp(o.r.y, 0.0, 0.9));
  // 被风压弯的草叶背面朝上，颜色发白
  s.alb *= 1.0 + 0.55 * o.lay * o.k; s.rough = 0.8; s.trans = 0.6;
  return vec4f(fog(light(o.p, vec3f(0.0, 1.0, 0.0), s), o.p), 1.0);
}

// ───────── 天空 ─────────
struct FO { @builtin(position) clip: vec4f, @location(0) uv: vec2f };
@vertex fn vs_full(@builtin(vertex_index) i: u32) -> FO {
  var o: FO; let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  o.clip = vec4f(p * 2.0 - 1.0, 1.0, 1.0); o.uv = vec2f(p.x, 1.0 - p.y); return o;
}
fn unproject(uv: vec2f, z: f32) -> vec3f { let q = G.ivp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0); return q.xyz / q.w; }
@fragment fn fs_sky(o: FO) -> @location(0) vec4f {
  let d = normalize(unproject(o.uv, 1.0) - G.cam.xyz);
  // 海岛外面，地图画完了海还没完：接着画到天边，海和天之间有一条线
  if (G.wind.z > 0.5 && d.y < -0.002 && G.cam.y > 0.5) { return vec4f(open_sea(G.cam.xyz - d * G.cam.y / d.y, 3.4), 1.0); }
  return vec4f(sky(d), 1.0);
}

// ───────── 液面 ─────────
struct WO { @builtin(position) clip: vec4f, @location(0) p: vec3f, @location(1) d: f32, @location(2) c: vec4f, @location(3) ice: f32, @location(4) near: f32, @location(5) t: f32, @location(6) haze: vec2f, @location(7) one: vec4f, @location(8) two: vec4f, @location(9) at: vec3f };
// 颜色里藏着多浑，见 guise.rs 的 haze。返回颜色，和多浑
fn tint(c: vec4f) -> vec4f {
  if (c.y >= 2.0) { let d = duo(c); return vec4f(mix(d.one.xyz, d.two.xyz, d.one.w), c.w); }
  return vec4f(c.x - 2.0 * floor(c.x * 0.5), c.yzw);
}
// 多浑，和是不是亮得照人的金属液。两样分开传：混着平均，金属边上会冒出一圈乳白
fn hazy(c: vec4f) -> vec2f {
  if (c.y >= 2.0) { let shiny = step(8192.0, c.y); return vec2f(shiny, shiny); }
  let h = floor(c.x * 0.5); return select(vec2f(h, 0.0), vec2f(1.0), h > 500.0);
}
// 几种浆在一格里还没混匀：两边各是什么颜色，第二边占几成，花纹有多清楚；at 是花纹坐标，和是不是分层的（油浮在水上那样）。
// 见 vein.rs 的 code。只有一样的两边都是它
struct Duo { one: vec4f, two: vec4f, at: vec3f };
fn duo(c: vec4f) -> Duo {
  var d: Duo;
  if (c.y < 2.0) { let own = vec3f(c.x - 2.0 * floor(c.x * 0.5), c.yz); d.one = vec4f(own, 0.5); d.two = vec4f(own, 0.0); return d; }
  let x = u32(c.x * 0.5); let y = u32(c.y * 0.5); let z = u32(c.z * 0.5);
  d.one = vec4f(dab((x << 2u) | ((y >> 10u) & 3u)), f32((y >> 4u) & 15u) / 15.0); d.two = vec4f(dab((z << 2u) | ((y >> 8u) & 3u)), f32((y >> 1u) & 7u) / 7.0);
  d.at = vec3f(fract(c.x * 0.5) * 64.0, fract(c.z * 0.5) * 64.0, f32(y & 1u)); return d;
}
// 混不开的：薄的地方破成一片片圆圆的，浮在另一层上。k 是盖住几成
fn oil(p: vec3f, k: f32, soft: f32) -> f32 {
  let x = noise(p * 5.0) * 0.72 + noise(p * 11.0 + 7.0) * 0.28; let e = 0.03 + soft * 5.0;
  return smoothstep(-e, e, x - mix(1.05, -0.05, k));
}
@vertex fn vs_water(@builtin(vertex_index) i: u32) -> WO {
  var o: WO; let x = i32(i) % N; let z = i32(i) / N; let i0 = at(x, z);
  let a = field[i0 * 2]; o.d = a.y; o.c = tint(liquid[i0]); o.haze = hazy(liquid[i0]); o.ice = a.w; o.t = a.z;
  let own = duo(liquid[i0]); o.one = own.one; o.two = own.two; o.at = own.at;
  // 花纹坐标：自己这一格没有的，照旁边有的接着数
  if (liquid[i0].y < 2.0 && (a.y < 0.002 || o.c.w < -0.05)) {
    var got = vec4f(0.0);
    for (var k = 0; k < 9; k++) {
      let r = vec2i(k % 3 - 1, k / 3 - 1); let c = liquid[at(clamp(x + r.x, 0, N - 1), clamp(z + r.y, 0, N - 1))];
      if (c.y >= 2.0 && got.w < 0.5) { let d = duo(c).at; got = vec4f(d.xy - vec2f(r) * CELL, d.z, 1.0); }
    }
    o.at = got.xyz;
  }
  var y = a.x + a.y; o.near = 1.0;
  if (a.y < 0.002) {
    // 岸边取相邻液面高度，让水面切进地形
    var sum = 0.0; var n = 0.0; var c = vec4f(0.0); o.one = vec4f(0.0); o.two = vec4f(0.0);
    for (var k = 0; k < 9; k++) {
      let j = at(clamp(x + k % 3 - 1, 0, N - 1), clamp(z + k / 3 - 1, 0, N - 1));
      if (field[j * 2].y >= 0.002) { sum += field[j * 2].x + field[j * 2].y; n += 1.0; c += tint(liquid[j]); o.haze += hazy(liquid[j]); let w = duo(liquid[j]); o.one += w.one; o.two += w.two; }
    }
    if (n > 0.0) { o.one /= n; o.two /= n; y = min(sum / n, a.x + 0.02) ; o.c = c / n; o.haze /= n; } else { y = a.x - 0.05; o.near = 0.0; }
    if (n > 0.0 && sum / n < a.x) { y = sum / n; }
    // 稠的摊在地上，边由着色器收，不能被旁边高一点点的地面切掉；旁边是坎就还是切
    if (o.c.w < -0.05 && y < a.x + 0.006 && y > a.x - 0.08) { y = a.x + 0.006; }
  }
  let xz = place_at(x, z); o.p = vec3f(xz.x, y, xz.y);
  o.clip = G.vp * vec4f(o.p, 1.0); return o;
}
fn eye(z: f32) -> f32 { return 0.05 * 2600.0 / (2600.0 - z * 2599.95); }
// 雨点打在水面上的圈
fn rings(p: vec2f, t: f32) -> vec2f {
  var o = vec2f(0.0);
  for (var k = 0; k < 2; k++) {
    let q = p * 2.6 + f32(k) * 13.7; let i = floor(q);
    let r = h31(vec3f(i, f32(k))); let age = fract(t * 1.3 + r); let c = i + 0.5 + (vec2f(h31(vec3f(i, 7.0)), h31(vec3f(i, 9.0))) - 0.5) * 0.4;
    let d = q - c; let l = length(d); let w = l - age * 0.5;
    o += d / max(l, 0.01) * sin(w * 42.0) * smoothstep(0.10, 0.0, abs(w)) * (1.0 - age) * step(r, 0.9);
  }
  return o;
}
// 熔岩：黑壳裂成一块块漂着，缝里透出红光。t 是表面温度，shell 是壳厚（米）：越热缝越宽，壳厚到能站人时只剩几条细红缝
fn lava(p: vec3f, v: vec3f, t: f32, shell: f32, far: f32) -> vec4f {
  let slow = G.cam.w * mix(0.030, 0.0, smoothstep(0.0, 0.05, shell));
  let bend = vec2f(noise(p * 0.55 + vec3f(slow, 0.0, 0.0)), noise(p * 0.55 + vec3f(19.0, slow, 0.0))) * 2.2;
  let q = p.xz * 0.62 + bend + vec2f(slow * 0.7, slow * 0.3);
  let grit = noise(p * 9.0); let rough = fbm(p * 2.6 + vec3f(0.0, slow, 0.0));
  let big = cracks(q); var small = vec3f(1.0);
  // 远了看不清细缝，不算
  if (far < 45.0) { small = cracks(q * 2.7 + 31.0); }
  // 壳到八厘米就站得住人。没到之前缝里一直透着红，一到就合上、蒙一层灰白，一眼看得出能不能踩
  let firm = smoothstep(0.077, 0.087, shell - noise(p * 3.1 + 41.0) * 0.006);
  let hot = smoothstep(780.0, 1250.0, t) * (1.0 - smoothstep(0.0, 0.08, shell));
  // 底下翻上来的地方没有壳，一片亮
  let well = smoothstep(0.36, 0.22, noise(vec3f(p.xz * 0.33 + 5.0, slow * 1.5)) + 0.30 * (1.0 - hot));
  let wide = mix(0.012, 0.085, hot) * (0.4 + 1.2 * rough) + 0.30 * well * hot;
  let e = big.x + (grit - 0.5) * 0.05;
  let seam = smoothstep(wide * 1.5, wide * 0.35, e) * (1.0 - firm);
  let vein = smoothstep(0.05, 0.005, small.x + (grit - 0.5) * 0.03) * mix(0.10, 0.65, hot) * smoothstep(0.42, 0.62, rough + 0.25 * hot) * (1.0 - firm);
  // 靠近缝的壳还烫，发暗红
  let warm = smoothstep(wide * 1.5 + 0.22, wide, e) * mix(0.35, 1.0, hot) * (1.0 - firm);
  let n = normalize(vec3f((noise(p * 5.0) - 0.5) * 0.9 - big.y * 0.5 * smoothstep(0.16, 0.05, e), 1.0, (noise(p * 5.0 + 9.0) - 0.5) * 0.9 - big.z * 0.5 * smoothstep(0.16, 0.05, e)));
  var s: Surf; s.alb = mix(vec3f(0.005, 0.005, 0.005), vec3f(0.026, 0.023, 0.022), rough) * (0.4 + 1.2 * grit); s.rough = 0.97;
  s.alb = mix(s.alb, mix(vec3f(0.050, 0.048, 0.047), vec3f(0.105, 0.100, 0.097), rough) * (0.65 + 0.6 * grit) * mix(0.35, 1.0, smoothstep(0.0, 0.05, e)), firm);
  // 缝中间橙黄，往边上转深红；翻上来的地方最亮，但不发白，看得出流动的纹路
  let heart = clamp(smoothstep(wide * 1.1, 0.0, e) * 0.75 + well * 0.35 + (rough - 0.5) * 0.9, 0.0, 1.0) * mix(0.25, 1.0, hot);
  let core = mix(vec3f(0.95, 0.075, 0.008), vec3f(2.3, 0.80, 0.10), heart);
  s.emit = core * max(seam, vein) + vec3f(0.30, 0.022, 0.003) * warm * (0.4 + 0.9 * grit);
  return vec4f(fog(light(p, n, s), p), 1.0);
}
// 材料表里的颜色是看上去的颜色。浅色的直接拿来受光，大太阳底下会顶到头，像自己在发光，先压一压
fn matte(c: vec3f) -> vec3f { let y = dot(c, vec3f(0.35, 0.5, 0.15)); return mix(vec3f(y), c, 0.80) * vec3f(1.0, 0.95, 1.0) * (1.0 - 0.42 * smoothstep(0.12, 0.75, y)); }
// 两样还没混匀：一缕缕地绞着，搅着搅着就淡了；混不开的一片片浮着
fn streaked(o: WO, far: f32) -> vec3f {
  let w = tall(vec3f(o.at.x, o.p.y, o.at.y)); let soft = far * 0.0012;
  let k = select(marble(w, o.one.w, soft), oil(w, o.one.w, soft), o.at.z > 0.5);
  return mix(o.c.xyz, mix(o.one.xyz, o.two.xyz, k), o.two.w);
}
// 化开的奶酪、巧克力、蜡：自己的颜色，稠稠一层。c.w 是负的，见 guise.rs 的 curd：到 1 是多不透，再往上是凝得多哑
fn curd(o: WO, v: vec3f, thick: f32, far: f32, lip: vec4f) -> vec4f {
  let k = -o.c.w; let body = min(k, 1.0); let dull = clamp(k - 1.0, 0.0, 1.0);
  // 稠，不起波纹，只有大块的鼓包；凝住时结出细细的皱皮
  let q = o.p * 5.0; let e = 0.06; let fine = o.p * 34.0;
  var n = vec3f(noise(q) - noise(q + vec3f(e, 0.0, 0.0)), 0.0, noise(q) - noise(q + vec3f(0.0, 0.0, e))) * 2.2;
  if (far < 25.0) { n += vec3f(noise(fine) - 0.5, 0.0, noise(fine + 9.0) - 0.5) * 0.16 * dull; }
  var s: Surf; s.metal = 0.0; s.emit = vec3f(0.0); s.trans = 0.35 * (1.0 - body);
  let a = fbm(o.p * 3.1);
  // 半透的凝住就发白，和它冷着的时候一样
  s.alb = matte(o.c.xyz) * (0.80 + 0.40 * a) * mix(mix(0.80, 0.92, body), 1.02, dull);
  s.rough = mix(0.16, 0.80, dull);
  let rim = smoothstep(0.0, 0.004, thick);
  let cover = mix(1.0 - exp(-thick * 13.0), 1.0 - exp(-thick * 420.0), smoothstep(0.5, 1.0, body));
  // 稠的边上圆鼓鼓地翻下来：越靠边越往外倾，最外面一线暗一点
  let edge = 1.0 - smoothstep(0.0, 0.30, lip.x); let swell = edge * edge * mix(0.6, 1.9, body) * (1.0 - 0.6 * dull);
  n += vec3f(lip.y, 0.0, lip.z) * swell; s.alb *= 1.0 - 0.28 * body * (1.0 - 0.7 * dull) * smoothstep(0.10, 0.0, lip.x);
  let nn = normalize(vec3f(n.x, 1.0, n.z)); let f = 0.03 + 0.97 * pow(1.0 - max(dot(nn, v), 0.0), 5.0);
  let c = light(o.p, nn, s); let al = clamp(max(cover, mix(0.02, 0.9, body) * rim), f * rim, 0.985);
  let keep = al * lip.w; return vec4f(fog(c, o.p) * keep, keep);
}
// 洒在地上的一摊到这里还有没有，边往哪边。格子半米一个，照格子画出来是带折角的方块：
// 拿周围九格湿不湿揉成一片起伏平滑的场，再加一点钉在地上的起伏，取一条等高线当边。
// 返回：离边多远（0 是边上），往外的方向，盖住几成
// set 是凝了几成：越凝越往固体片的轮廓靠（和 cast.rs 里 sheet 的 edge 同一个式子，改的话两边一起改），换成固体那一下才看不出跳
fn cake(p: vec2f) -> f32 {
  let g = (p - G.org.xy) / CELL; let i = vec2i(floor(g)); let f = g - vec2f(i); var w = 0.0; var all = 0.0;
  for (var k = 0; k < 16; k++) {
    let a = vec2i(k % 4 - 1, k / 4 - 1); let d = f - vec2f(a); let e = exp(-1.7 * dot(d, d)); all += e;
    let c = clamp(i + a, vec2i(0), vec2i(N - 1)); w += e * smoothstep(0.0002, 0.0012, field[at(c.x, c.y) * 2].y);
  }
  return w / all - 0.43 + 0.03 * (sin(p.x * 17.3 + p.y * 5.1) + sin(p.y * 14.9 - p.x * 7.7) + sin(p.x * 31.0 + p.y * 27.0));
}
fn brim(p: vec3f, soft: f32, away: f32, k: f32) -> vec4f {
  // 先把格子本身扭一扭，方方的四格才不会还是个圆角方块
  let bend = (vec2f(noise(vec3f(p.x * 1.1, 13.0, p.z * 1.1)), noise(vec3f(p.x * 1.1, 29.0, p.z * 1.1))) - 0.5) * 1.1;
  let g = (p.xz - G.org.xy) / CELL + bend; let i = vec2i(floor(g + 0.5)); let f = g - vec2f(i);
  let wx = soft3(f.x); let wz = soft3(f.y);
  let dx = vec3f(f.x - 0.5, -2.0 * f.x, f.x + 0.5); let dz = vec3f(f.y - 0.5, -2.0 * f.y, f.y + 0.5);
  // 稠的薄薄一层也看得见，稀的薄了就没了
  let full = select(0.007, 0.002, k < -0.05); let firm = clamp(-k - 1.0, 0.0, 1.0);
  var w = 0.0; var d = vec2f(0.0);
  for (var k = 0; k < 9; k++) {
    let x = k % 3; let z = k / 3;
    let j = at(clamp(i.x + x - 1, 0, N - 1), clamp(i.y + z - 1, 0, N - 1));
    // 浅下去的格子一点点退出，边是慢慢缩的，不会一格一格地跳
    let q = smoothstep(0.0005, full, field[j * 2].y);
    w += q * wx[x] * wz[z]; d += q * vec2f(dx[x] * wz[z], wx[x] * dz[z]);
  }
  let r = (noise(vec3f(p.x * 1.7, 3.0, p.z * 1.7)) - 0.5) * 0.34 + (noise(vec3f(p.x * 5.3, 8.0, p.z * 5.3)) - 0.5) * 0.12;
  var e = w - 0.42 + r;
  if (firm > 0.0) { e = mix(e, cake(p.xz), firm); }
  return vec4f(e, -d.x, -d.y, smoothstep(0.0, max(soft, length(d) * away * 0.003), e));
}
// 揉圆了的地面有多高。照格子连线的地面和水平的液面相交，是一段段折线；和这个比才是圆滑的岸
fn soft_land(p: vec3f) -> f32 {
  let g = (p.xz - G.org.xy) / CELL; let i = vec2i(floor(g + 0.5)); let f = g - vec2f(i);
  let wx = soft3(f.x); let wz = soft3(f.y); var h = 0.0;
  for (var k = 0; k < 9; k++) { h += cellh(i.x + k % 3 - 1, i.y + k / 3 - 1) * wx[k % 3] * wz[k / 3]; }
  // 全用揉过的，小坑会被填浅，留一半原样
  let u = (p.xz - G.org.xy) / CELL; let c = vec2i(floor(u)); let t = fract(u);
  return mix(h, mix(mix(cellh(c.x, c.y), cellh(c.x + 1, c.y), t.x), mix(cellh(c.x, c.y + 1), cellh(c.x + 1, c.y + 1), t.x), t.y), 0.45);
}
@fragment fn fs_water(io: WO) -> @location(0) vec4f {
  var o = io;
  let side = cross(dpdx(o.p), dpdy(o.p)); let slope = side / max(length(side), 1e-9);
  let v = normalize(G.cam.xyz - o.p); let t = G.cam.w; let far = distance(G.cam.xyz, o.p);
  let zs = eye(textureLoad(depth_tex, vec2i(o.clip.xy), 0)); let zw = eye(o.clip.z);
  let thick = max(zs - zw, 0.0) * 0.8;
  if (o.near < 0.5 || (o.d < 0.0015 && thick < 0.002 && o.c.w > -0.05)) { discard; }
  let glow = clamp(o.c.w, 0.0, 1.0);
  if (o.two.w > 0.01) { o.c = vec4f(streaked(o, far), o.c.w); }
  // 海和池子的岸线由地形收，洒出来的一摊自己收边
  // 最外一圈的数是往没有那边渐变的，除回来才是液体自己的
  let kind = o.c.w / max(o.near, 0.5);
  let loose = select(smoothstep(0.0, 0.015, -kind), smoothstep(0.3, 0.8, kind) * smoothstep(1.5, 1.2, kind), kind > 0.0); var lip = vec4f(1.0, 0.0, 0.0, 1.0);
  if (loose > 0.0) {
    let thin = select(0.16, 0.03, o.c.w < -0.05); lip = brim(o.p, thin, far, kind); lip.w = mix(1.0, lip.w, loose);
    if (lip.w <= 0.0) { discard; }
  }
  if (o.c.w < -0.05) { return curd(o, v, thick, far, lip); }
  if (o.c.w > 1.4) { return lava(o.p, v, o.t, o.ice, far); }
  // 冰薄到几厘米就不是整片了：先从薄处化穿，再裂成一块块，最后散掉。冻的时候反过来，一片片连上
  var ice = smoothstep(0.001, 0.008, o.ice); var edge = 0.0;
  let thin = smoothstep(0.13, 0.03, o.ice);
  // 正在化：冰面上汪着水，又亮又滑
  let melt = smoothstep(-1.5, -0.05, o.t) * ice;
  if (ice > 0.0 && o.ice < 0.07) {
    let floe = noise(o.p * 2.3 + 3.0) * 0.72 + noise(o.p * 8.0) * 0.28;
    let left = o.ice / 0.06 * 1.15 - (floe - 0.2) * 1.1;
    ice *= smoothstep(-0.02, 0.03, left);
    edge = smoothstep(0.16, 0.03, left) * ice;
  }
  let pool = melt * smoothstep(0.42, 0.56, noise(vec3f(o.p.xz * 1.3, 4.0)) + 0.25 * thin);
  let film = smoothstep(0.0, 0.06, o.d);
  var w = p2(o.p.xz, t) / (1.0 + far * 0.06) * (1.0 - ice) * film;
  if (G.env.y > 0.03 && far < 28.0) { w += rings(o.p.xz, t) * 0.16 * min(G.env.y * 1.5, 1.0) * (1.0 - ice) * film * smoothstep(28.0, 8.0, far); }
  var n = normalize(vec3f(w.x, 1.0, w.y));
  if (ice > 0.0) { n = normalize(n + (vec3f(noise(o.p * 7.0), 0.5, noise(o.p * 7.0 + 9.0)) - 0.5) * 0.25 * ice * (1.0 - 0.9 * pool)); }
  let f = 0.03 + 0.97 * pow(1.0 - max(dot(n, v), 0.0), 5.0);
  // 水的蓝远多于红；油、酸、铁水都不是
  var clear = smoothstep(1.2, 2.5, o.c.z / (o.c.x + 0.002)) * (1.0 - glow);
  // 别的液体照特性来：made 是归不归这里管，murk 是有多浑
  let haze = o.haze.x / max(o.near, 0.5); let made = clamp(haze, 0.0, 1.0); let steel = smoothstep(0.55, 0.95, o.haze.y / max(o.near, 0.5)); let murk = min(max(haze - 1.0, 0.0) / 254.0, 1.0);
  clear *= 1.0 - smoothstep(0.0, 0.05, murk);
  // 浅处透着青绿，深处沉成墨蓝
  let deep = 1.0 - exp(-thick * 0.55);
  // 沼泽的水：浑，黄绿发黑，看不见底
  let bog = clamp(G.wind.w, 0.0, 1.0) * clear;
  let shoal = mix(o.c.xyz * vec3f(1.0, 2.3, 1.9) + vec3f(0.0, 0.03, 0.03), vec3f(0.036, 0.056, 0.026), bog);
  var s: Surf; s.alb = mix(o.c.xyz * 0.6, mix(shoal, mix(o.c.xyz * vec3f(0.65, 0.62, 0.64), vec3f(0.016, 0.021, 0.010), bog), deep), clear * step(o.c.x, 0.05)); s.rough = mix(0.05, 0.2, ice);
  var a = clamp(1.0 - exp(-thick * mix(8.0, 0.95 + 5.5 * bog, clear)), 0.0, 0.96);
  a = max(a, 0.30 * film);
  if (made * (1.0 - clear) > 0.0) {
    // 清的：颜色越深吃光越快，越深越暗；浑的：光进去就散回来，几厘米就只剩它自己的颜色
    let k = -log(max(o.c.xyz, vec3f(0.001))); let eat = 2.0 * pow((k.x + k.y + k.z) / 3.0, 1.6);
    let cloud = 1.0 - exp(-thick * murk * 600.0); let own = made * (1.0 - clear);
    let pure = o.c.xyz * mix(0.85, 0.22, 1.0 - exp(-thick * eat * 0.5));
    s.alb = mix(s.alb, mix(pure, matte(o.c.xyz) * 0.80, smoothstep(0.0, 0.05, murk)), own);
    s.rough = mix(s.rough, 0.14, own * cloud);
    a = mix(a, clamp(1.0 - exp(-thick * (eat + murk * 600.0)), 0.0, 0.985), own);
    // 液态的金属：一面晃动的镜子，亮得照人，边上鼓着
    s.metal = steel * own; s.rough = mix(s.rough, 0.05, s.metal); s.alb = mix(s.alb, max(o.c.xyz, vec3f(0.62)), s.metal);
    a = mix(a, smoothstep(0.0, 0.004, thick), s.metal);
  }
  // 看不见底的液体，边上就是一条线：顺着揉圆的地形收，最外一圈薄薄的，往外鼓着翻下去
  let solid = made * (1.0 - clear) * max(smoothstep(0.5, 0.9, max(murk, steel)), smoothstep(6.0, 12.0, -dot(log(max(o.c.xyz, vec3f(0.001))), vec3f(1.0)))); var shore = 1.0;
  if (solid > 0.0) {
    let skirt = brim(o.p, 0.10, far, 0.0); let up = o.p.y - soft_land(o.p) + (noise(o.p * 4.0) - 0.5) * 0.008;
    shore = mix(1.0, smoothstep(-0.32, -0.16, skirt.x) * smoothstep(0.0, min(0.020, 0.002 + 0.6 * o.d), up), solid);
    if (shore < 0.004) { discard; }
    let bead = (1.0 - smoothstep(0.02, 0.09, up)) * solid * steel; n = normalize(n + vec3f(skirt.y, 0.0, skirt.z) * bead * 0.8);
  }
  var c = light(o.p, n, s);
  // 金属液本身偏灰，不会把天照得一样蓝
  if (s.metal > 0.0) { c = mix(c, dot(c, vec3f(0.3, 0.5, 0.2)) * vec3f(1.12, 1.13, 1.15), 0.72 * s.metal); }
  // 靠近细算范围的边，慢慢换成远处海面的画法，接缝才看不出来
  let l = o.p.xz - G.org.xy; let brink = min(min(l.x, l.y), min(SIZE - l.x, SIZE - l.y));
  let out = smoothstep(34.0, 5.0, brink) * G.wind.z * clear * (1.0 - ice) * smoothstep(0.1, 0.6, o.d);
  // 岸边的泡沫：一圈圈往岸上推的细线，加上水边的碎沫
  let wave = noise(vec3f(o.p.xz * 1.1, t * 0.10));
  let line = smoothstep(0.62, 0.95, sin(thick * 9.0 + t * 1.1 + wave * 7.0)) * (1.0 - smoothstep(0.08, 0.80, thick));
  let rim = 1.0 - smoothstep(0.02, 0.22 + 0.10 * wave, thick);
  var foam = clamp(max(line * 0.75, rim), 0.0, 1.0) * film * clear * (1.0 - 0.92 * bog) * (1.0 - out);
  // 陡得往下掉的水：白沫拉成一道道，顺着落的方向往下跑
  let fall = smoothstep(0.45, 0.80, 1.0 - abs(slope.y)) * clear * (1.0 - ice) * (1.0 - out);
  if (foam > 0.004) { foam *= smoothstep(0.38, 0.62, lace(o.p.xz * 6.0, t * 0.5)); }
  if (fall > 0.004) {
    let along = normalize(vec2f(-slope.z, slope.x) + vec2f(1e-5, 0.0));
    let q = vec2f(dot(o.p.xz, along), o.p.y);
    let bend = (noise(vec3f(q.x * 1.3, q.y * 0.7 + t * 1.6, 3.0)) - 0.5) * 0.5;
    let fine = noise(vec3f((q.x + bend) * 13.0, q.y * 0.9 + t * 4.2, t * 0.3)); let wide = noise(vec3f((q.x + bend) * 3.1 + 7.0, q.y * 0.6 + t * 3.0, 1.0));
    foam = mix(foam, 0.18 + 0.82 * smoothstep(0.30, 0.74, fine * 0.68 + wide * 0.32), fall);
  }
  c = mix(c, vec3f(0.85) * (G.amb.xyz + G.sunc.xyz * G.sun.w * 0.35), foam * 0.65 * (1.0 - glow)); a = max(a, foam * 0.6);
  let crack = smoothstep(0.03, 0.0, abs(noise(o.p * 2.3) - 0.5)) + smoothstep(0.02, 0.0, abs(noise(o.p * 5.1 + 7.0) - 0.5)) * 0.5;
  if (ice > 0.0) {
    s.alb = mix(vec3f(0.34, 0.50, 0.60), vec3f(0.70, 0.80, 0.86), clamp(crack + fbm(o.p * 3.0) * 0.5, 0.0, 1.0)); s.trans = 0.25;
    // 薄冰透亮，看得见底下的水；化开的地方颜色沉、反光强；断口一圈发白
    s.alb = mix(s.alb, vec3f(0.08, 0.24, 0.30), max(thin * 0.70, pool * 0.60)); s.alb = mix(s.alb, vec3f(0.72, 0.82, 0.88), edge * 0.7);
    // 牛奶、酒结的冰是它自己的颜色，蒙一层霜
    let own = mix(mix(o.c.xyz, vec3f(0.85), 0.25), vec3f(0.85), 0.55 * clamp(crack + edge * 0.5, 0.0, 1.0)); s.alb = mix(own * (1.0 - 0.25 * pool), s.alb, clear);
    s.rough = mix(s.rough, 0.04, max(pool, melt * 0.5));
    c = mix(c, light(o.p, n, s), ice); a = mix(a, mix(0.93, 0.60, thin * (1.0 - edge)), ice);
  }
  if (glow > 0.0) { c = blackbody(1500.0) * (0.35 + 0.9 * pow(fbm(vec3f(o.p.xz * 3.0, t * 0.15)), 2.0) * 3.0) * glow; a = mix(a, 1.0, glow); }
  a = max(a, f * film) * shore;
  var net = vec3f(0.0);
  // 浅水底下晃动的光网：太阳照进来才有，越深越淡
  if (clear > 0.0 && ice < 0.5 && thick < 2.5 && far < 40.0 && G.sunc.w < 0.5) {
    let g = o.p.xz - v.xz * thick * 0.6;
    let w0 = abs(weave(g * 1.6, t * 0.35) - 0.5); let w1 = abs(weave(g.yx * 2.5 + 13.0, 5.0 - t * 0.25) - 0.5);
    let line = pow(1.0 - clamp(min(w0, w1 + 0.03) * 9.0, 0.0, 1.0), 3.0);
    net = G.sunc.xyz * G.sun.w * vec3f(0.10, 0.13, 0.10) * line * exp(-thick * 1.3) * smoothstep(0.02, 0.25, thick) * smoothstep(40.0, 18.0, far) * (1.0 - bog) * (1.0 - ice) * shade_shadow(o.p, vec3f(0.0, 1.0, 0.0)) * (1.0 - f);
  }
  var col = fog(c, o.p) * a + net * (1.0 - a * 0.6);
  if (out > 0.0) { col = mix(col, open_sea(o.p, o.d), out); a = mix(a, 1.0, out); }
  return vec4f(col, a) * lip.w;
}
// 碎沫的花纹：先把坐标揉弯、转个角度，再叠两层，看不出噪声底下的方格
fn lace(p: vec2f, t: f32) -> f32 {
  let w = vec2f(noise(vec3f(p * 0.9 + 3.0, t * 0.6)), noise(vec3f(p.yx * 0.9 + 17.0, t * 0.6))) - 0.5;
  let q = vec2f(p.x * 0.80 - p.y * 0.60, p.x * 0.60 + p.y * 0.80) + w * 1.9;
  let r = vec2f(q.x * 0.28 + q.y * 0.96, q.y * 0.28 - q.x * 0.96) * 2.3;
  return noise(vec3f(q, t)) * 0.62 + noise(vec3f(r + 9.0, t * 1.4)) * 0.38;
}
// 一层弯弯的亮线
fn weave(p: vec2f, t: f32) -> f32 {
  let w = vec2f(noise(vec3f(p * 0.8 + 5.0, t * 0.5)), noise(vec3f(p.yx * 0.8 + 21.0, t * 0.5))) - 0.5;
  let q = vec2f(p.x * 0.74 - p.y * 0.67, p.x * 0.67 + p.y * 0.74) + w * 1.6;
  return noise(vec3f(q, t));
}
fn p2(p: vec2f, t: f32) -> vec2f {
  let a = vec3f(p * 1.6, t * 0.45); let b = vec3f(p * 4.3 + 7.0, t * 0.8);
  return vec2f(noise(a) - noise(a + vec3f(0.12, 0, 0)), noise(a) - noise(a + vec3f(0, 0.12, 0))) * 0.8
       + vec2f(noise(b) - noise(b + vec3f(0.12, 0, 0)), noise(b) - noise(b + vec3f(0, 0.12, 0))) * 0.28;
}

// ───────── 粒子 ─────────
fn steady(c: vec4f) -> vec4f { return vec4f(c.xy - G.still.xy * vec2f(2.0, -2.0) * c.w, c.zw); }
struct PO { @builtin(position) clip: vec4f, @location(0) uv: vec2f, @location(1) c: vec4f, @location(2) @interpolate(flat) k: vec4f, @location(3) p: vec3f, @location(4) side: vec3f, @location(5) lit: vec3f, @location(6) toward: vec3f };
@vertex fn vs_fx(@builtin(vertex_index) i: u32, @location(0) ps: vec4f, @location(1) c: vec4f, @location(2) k: vec4f, @location(3) vel: vec4f) -> PO {
  var o: PO; let q = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
  var r = G.right.xyz; var u = G.up.xyz;
  let cs = cos(k.y); let sn = sin(k.y);
  var a = r * cs + u * sn; var b = u * cs - r * sn;
  let sp = length(vel.xyz);
  var sz = vec2f(ps.w); o.k = k;
  if (abs(k.x) < 0.5) {
    // 直立的火舌，底部固定
    let toe = normalize(ps.xyz - G.cam.xyz);
    // 俯视时火舌转向镜头，免得拉成长条
    u = normalize(mix(vec3f(0.0, 1.0, 0.0), G.up.xyz, pow(abs(toe.y), 1.5) * 0.92)); r = normalize(cross(u, toe)); a = r; b = normalize(u + vel.xyz * 0.12);
    sz = vec2f(ps.w * 1.25, ps.w * 2.1);
  } else if (k.x > 4.5) { a = vec3f(1.0, 0.0, 0.0); b = vec3f(0.0, 0.0, 1.0); o.k.y = vel.w; }
  else if (k.x > 3.5 || (k.x > 0.5 && k.x < 1.5)) {
    o.k.y = vel.w;
    // 老到 2 以上的是液里的絮：平摊在液面上，不像烟那样立着
    if (vel.w > 1.5) { a = vec3f(cs, 0.0, sn); b = vec3f(-sn, 0.0, cs); }
  }
  else if (k.x > 2.5 && sp > 0.01) { b = vel.xyz / sp; a = normalize(cross(b, ps.xyz - G.cam.xyz)); sz = vec2f(ps.w, max(ps.w, sp * vel.w)); }
  o.side = a * q.x + b * q.y;
  o.p = ps.xyz + a * q.x * sz.x + b * q.y * sz.y;
  // 粒子画在合成好的画面上，不跟着抖
  o.clip = steady(G.vp * vec4f(o.p, 1.0)); o.uv = q; o.c = c;
  if ((k.x > 0.5 && k.x < 1.5) || (k.x > 3.5 && k.x < 4.5)) {
    // 照在烟团上的灯在四个角上算好，铺满画面的烟就不用每个像素把灯都走一遍
    let at = mix(ps.xyz, o.p, 0.5); var sum = 0.0;
    for (var i = 0; i < i32(G.amb.w); i++) {
      let q = G.lp[i].xyz - at; let d = length(q); let rr = G.lp[i].w * 1.4;
      if (d < rr) {
        let w = pow(1.0 - d / rr, 2.0) / (1.0 + d * d * 0.35) * 0.8;
        o.lit += G.lc[i].xyz * w; o.toward += q / max(d, 0.01) * w * dot(G.lc[i].xyz, vec3f(1.0)); sum += w * dot(G.lc[i].xyz, vec3f(1.0));
      }
    }
    o.toward /= max(sum, 1e-4);
  }
  return o;
}
// 烟团受的光：当成一个鼓起来的球，朝太阳的一面亮，背光和厚的地方暗，近处的火从下面照红
fn puff(o: PO, n: f32, thick: f32) -> vec3f {
  let r2 = min(dot(o.uv, o.uv), 1.0);
  let v = normalize(G.cam.xyz - o.p);
  let nn = normalize(o.side * (0.85 + (n - 0.5) * 1.8) + v * sqrt(1.0 - r2 * 0.9) * 0.8);
  let sun = max(dot(nn, G.sun.xyz) * 0.62 + 0.38, 0.0);
  let rim = pow(max(dot(-v, G.sun.xyz), 0.0), 4.0) * (1.0 - thick);
  var li = G.amb.xyz * (0.75 + 0.35 * nn.y) + G.sunc.xyz * G.sun.w * (sun * sun * 0.62 * (0.65 + 0.7 * n) + rim * 0.6);
  return li + o.lit * (0.45 + 0.55 * max(dot(nn, o.toward), 0.0));
}
// k.x：-1 喷出的火团 0 火焰 1 烟 2 光晕 3 拉长的火星/水滴 4 爆炸火球（从炽热冷成黑烟） 5 水面波纹
@fragment fn fs_fx(o: PO) -> @location(0) vec4f { return mist(o, vec2i(o.clip.xy)); }
// 画在一半大的画布上时，深度去大画布的同一处取
@fragment fn fs_haze(o: PO) -> @location(0) vec4f {
  let big = vec2f(textureDimensions(depth_tex)); return mist(o, vec2i(o.clip.xy * big / ceil(big * 0.5)));
}
fn mist(o: PO, px: vec2i) -> vec4f {
  let r = length(o.uv); if (r > 1.0) { discard; }
  let zs = eye(textureLoad(depth_tex, px, 0)); let zw = eye(o.clip.z);
  let silt = o.k.x > 0.5 && o.k.x < 1.5 && o.k.y > 1.5;
  let gap = select(select(0.25, 0.7, o.k.x > 0.5), 0.04, silt);
  let soft = clamp((zs - zw) / gap, 0.0, 1.0) * clamp((zw - 0.15) / 0.4, 0.0, 1.0);
  if (o.c.a * soft < 0.002) { discard; }
  if (o.k.x < 0.5 && o.k.x > -0.5) {
    let y = o.uv.y * 0.5 + 0.5; let sd = o.k.z * 37.0;
    // 火舌最胖也到不了这里，不用算噪声
    if (abs(o.uv.x) - 0.65 * y > 1.42 * mix(0.86, 0.10, pow(y, 0.8)) * smoothstep(0.0, 0.14, y)) { discard; }
    let wob = (noise(vec3f(sd, y * 2.6 - o.k.w * 3.4, o.k.w)) - 0.5) * 1.3 * y;
    let n = fbm3(vec3f(o.uv.x * 2.0 + sd, y * 2.6 - o.k.w * 3.4, sd));
    let wid = mix(0.86, 0.10, pow(y, 0.8)) * smoothstep(0.0, 0.14, y) * (0.62 + n * 0.8);
    let x = abs(o.uv.x + wob) / max(wid, 0.01);
    let body = smoothstep(1.0, 0.15, x) * smoothstep(1.0, 0.5, y + (n - 0.45) * 0.9) * o.c.a * soft;
    // 根部黄白，往上转橙，梢头暗红
    let heat = clamp((1.0 - x) * 0.9 + (0.55 - y) * 0.9 + (n - 0.5) * 0.7, 0.0, 1.0);
    let col = mix(vec3f(1.5, 0.14, 0.012), mix(vec3f(3.0, 0.72, 0.06), vec3f(4.0, 2.0, 0.50), smoothstep(0.45, 1.0, heat)), smoothstep(0.0, 0.5, heat)) * (o.c.r / 4.2);
    return vec4f(col * body * 0.58, body * 0.55);
  }
  if (o.k.x < 0.5) {
    let n = fbm(vec3f(o.uv * 1.7 + vec2f(o.k.z * 31.0, 0.0), o.k.w * 2.0 + o.k.z * 9.0));
    let m = smoothstep(0.28, 0.75, (1.0 - r) * 0.9 + (n - 0.42) * 1.1) * o.c.a * soft;
    return vec4f(o.c.rgb * m * (0.5 + 1.6 * m), m * 0.25);
  }
  if (o.k.x < 1.5) {
    let n = fbm3(vec3f(o.uv * 1.5 + o.k.z * 31.0, o.k.w * 0.35 + o.k.z * 7.0));
    // 越老越散：边缘先化开
    let old = select(o.k.y, o.k.y - 2.0, silt);
    let body = smoothstep(0.12 + 0.22 * old, 0.62 + 0.25 * old, (1.0 - r) + (n - 0.5) * 1.15);
    let m = body * o.c.a * soft;
    if (m < 0.002) { discard; }
    return vec4f(fog(o.c.rgb * puff(o, n, body), o.p) * m, m);
  }
  if (o.k.x < 2.5) { let m = pow(1.0 - r, 2.2) * o.c.a * soft; return vec4f(o.c.rgb * m, 0.0); }
  if (o.k.x > 4.5) {
    // 一圈圈荡开的波纹，贴着水面，只加一点亮边
    let ph = o.k.y; let w = (r - 0.25 - ph * 0.6);
    let m = (smoothstep(0.10, 0.0, abs(w)) + 0.6 * smoothstep(0.07, 0.0, abs(w + 0.2)) + 0.8 * (1.0 - ph) * smoothstep(0.35, 0.0, r) * step(0.45, noise(vec3f(o.p.xz * 7.0, o.k.w * 2.0)))) * o.c.a;
    return vec4f(o.c.rgb * (G.amb.xyz + G.sunc.xyz * G.sun.w * 0.3) * m, m);
  }
  if (o.k.x > 3.5) {
    let n = fbm3(vec3f(o.uv * 1.6 + o.k.z * 31.0, o.k.w * 0.9 + o.k.z * 7.0));
    let body = smoothstep(0.10 + 0.2 * o.k.y, 0.50 + 0.3 * o.k.y, (1.0 - r) + (n - 0.5) * 1.2);
    let m = body * o.c.a * soft;
    if (m < 0.002) { discard; }
    // 缝里最后凉下来
    let t = mix(1650.0, 250.0, clamp(o.k.y * 2.4 + (n - 0.5) * 1.3 + r * 0.25, 0.0, 1.0));
    return vec4f((fog(o.c.rgb * puff(o, n, body), o.p) + blackbody(t) * 0.75) * m, m);
  }
  let m = smoothstep(1.0, 0.3, r) * o.c.a;
  // 水滴、雨丝和土块自己不发光
  let li = select(vec3f(1.0), G.amb.xyz * 1.15 + G.sunc.xyz * G.sun.w * 0.20, o.k.z > 0.25);
  return vec4f(o.c.rgb * li * m, m * o.k.z);
}
