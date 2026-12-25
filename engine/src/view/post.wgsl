struct Globals {
  vp: mat4x4f, ivp: mat4x4f, svp: mat4x4f, cam: vec4f, sun: vec4f, sunc: vec4f, amb: vec4f, screen: vec4f,
  right: vec4f, up: vec4f, env: vec4f, wind: vec4f, org: vec4f, lp: array<vec4f, 16>, lc: array<vec4f, 16>,
  svp2: mat4x4f, mood: vec4f, zen: vec4f, hor: vec4f, grade: vec4f,
  loft: vec4f, fall: vec4f,
  was: mat4x4f,    // 这一帧画布上的点（带抖动）→ 上一帧画布上的点，只算镜头的移动
  old: mat4x4f,    // 上一帧的投影，不带抖动
  still: vec4f,    // 这一帧抖了多少（画布的几成），w 是有没有上一帧可用
};
@group(0) @binding(0) var<uniform> G: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;
@group(1) @binding(2) var tex2: texture_2d<f32>;
@group(2) @binding(0) var depth_tex: texture_depth_2d;
@group(2) @binding(1) var move_tex: texture_2d<f32>;
struct FO { @builtin(position) clip: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> FO {
  var o: FO; let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
  o.clip = vec4f(p * 2.0 - 1.0, 0.0, 1.0); o.uv = vec2f(p.x, 1.0 - p.y); return o;
}
fn wpos(uv: vec2f) -> vec3f {
  let sz = vec2f(textureDimensions(depth_tex));
  let z = textureLoad(depth_tex, vec2i(clamp(uv, vec2f(0.0), vec2f(0.9999)) * sz), 0);
  let q = G.ivp * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0); return q.xyz / q.w;
}
@fragment fn ao(o: FO) -> @location(0) vec4f {
  let p = wpos(o.uv); let d = distance(p, G.cam.xyz);
  if (d > 70.0) { return vec4f(1.0); }
  let e = 1.5 * G.screen.zw;
  let px = wpos(o.uv + vec2f(e.x, 0.0)) - p; let mx = p - wpos(o.uv - vec2f(e.x, 0.0));
  let py = wpos(o.uv + vec2f(0.0, e.y)) - p; let my = p - wpos(o.uv - vec2f(0.0, e.y));
  let dx = select(mx, px, dot(px, px) < dot(mx, mx)); let dy = select(my, py, dot(py, py) < dot(my, my));
  let n = normalize(cross(dy, dx));
  let r0 = fract(52.9829 * fract(dot(floor(o.clip.xy), vec2f(0.06711, 0.00584)))) * 6.283;
  let asp = G.screen.x * G.screen.w;
  // 小半径压住接缝和落地处，大半径让墙角、树下整片暗下来
  var fine = 0.0; var wide = 0.0;
  let cnt = select(12, 16, G.mood.w > 1.5);
  for (var i = 0; i < cnt; i++) {
    let big = (i & 1) == 1; let R = select(0.38, 1.7, big);
    let sr = clamp(R / d * 0.9, 0.004, 0.22);
    let a = r0 + f32(i) * 2.39996; let r = sr * sqrt((f32(i) + 0.6) / f32(cnt));
    let v = wpos(o.uv + vec2f(cos(a), sin(a) * asp) * r) - p;
    let l = length(v);
    let k = max(dot(n, v / max(l, 1e-4)) - 0.16, 0.0) * smoothstep(R * 1.6, R * 0.2, l);
    if (big) { wide += k; } else { fine += k; }
  }
  let half = f32(cnt) * 0.5;
  let ao = clamp(1.0 - fine / half * 1.9, 0.0, 1.0) * clamp(1.0 - wide / half * 1.5, 0.0, 1.0);
  // 接触阴影：朝太阳走一小段，看有没有被眼前的东西挡住
  var hit = 0.0;
  if (G.mood.w > 1.5 && d < 30.0 && dot(n, G.sun.xyz) > 0.05) {
    let reach = 0.22 + d * 0.012; let jit = fract(r0 * 3.7);
    for (var i = 0; i < 7; i++) {
      let t = (f32(i) + 0.35 + jit * 0.65) / 7.0;
      let w = p + n * (0.006 + d * 0.0012) + G.sun.xyz * reach * t;
      let q = G.vp * vec4f(w, 1.0); let uv = q.xy / q.w * vec2f(0.5, -0.5) + 0.5;
      if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { break; }
      let front = distance(w, G.cam.xyz) - distance(wpos(uv), G.cam.xyz);
      if (front > 0.012 + d * 0.0015 && front < 0.30) { hit = max(hit, 1.0 - t * 0.7); }
    }
  }
  return vec4f(ao, 1.0 - hit * smoothstep(30.0, 18.0, d), 0.0, 1.0);
}
@fragment fn ao_apply(o: FO) -> @location(0) vec4f {
  let e = 1.0 / vec2f(textureDimensions(tex)); var s = vec2f(0.0);
  for (var i = 0; i < 16; i++) { s += textureSampleLevel(tex, smp, o.uv + (vec2f(f32(i % 4), f32(i / 4)) - 1.5) * e, 0.0).rg; }
  s /= 16.0;
  // 遮蔽处偏冷，不是死黑
  let a = mix(vec3f(0.20, 0.22, 0.27), vec3f(1.0), s.r);
  return vec4f(a * mix(1.0 - 0.5 * (1.0 - G.env.x), 1.0, s.g), 1.0);
}
// ───────── 光柱 ─────────
fn sun_uv() -> vec2f { let q = G.vp * vec4f(G.cam.xyz + G.sun.xyz * 100.0, 1.0); return q.xy / max(q.w, 0.01) * vec2f(0.5, -0.5) + 0.5; }
@fragment fn shaft(o: FO) -> @location(0) vec4f {
  let to = sun_uv(); let asp = G.screen.x * G.screen.w; let sz = vec2f(textureDimensions(depth_tex));
  let jit = fract(52.9829 * fract(dot(floor(o.clip.xy), vec2f(0.06711, 0.00584))));
  var s = 0.0; let cnt = 24;
  for (var i = 0; i < cnt; i++) {
    let k = (f32(i) + jit) / f32(cnt); let uv = mix(o.uv, to, k * 0.92);
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(0.9999))) { continue; }
    let z = textureLoad(depth_tex, vec2i(uv * sz), 0);
    let glare = exp(-length((uv - to) * vec2f(asp, 1.0)) * 3.2);
    s += step(1.0, z) * glare * (1.0 - k * 0.5);
  }
  return vec4f(G.sunc.xyz * s / f32(cnt) * G.zen.w, 1.0);
}
@fragment fn shaft_add(o: FO) -> @location(0) vec4f {
  let e = 1.0 / vec2f(textureDimensions(tex)); var s = vec3f(0.0);
  for (var i = 0; i < 9; i++) { s += textureSampleLevel(tex, smp, o.uv + (vec2f(f32(i % 3), f32(i / 3)) - 1.0) * e * 1.4, 0.0).rgb; }
  return vec4f(s / 9.0, 0.0);
}
fn shrink(uv: vec2f) -> vec3f {
  let e = 1.0 / vec2f(textureDimensions(tex)); var c = vec3f(0.0); var w = 0.0;
  for (var i = 0; i < 9; i++) {
    let q = vec2f(f32(i % 3), f32(i / 3)) - 1.0;
    let s = min(textureSampleLevel(tex, smp, uv + q * e * 1.3, 0.0).rgb, vec3f(30.0));
    let k = 1.0 / (1.0 + max(s.r, max(s.g, s.b)) * 0.25); c += s * k; w += k;
  }
  return c / w;
}
@fragment fn down(o: FO) -> @location(0) vec4f { return vec4f(shrink(o.uv), 1.0); }
@fragment fn first(o: FO) -> @location(0) vec4f { let c = shrink(o.uv); let l = max(c.r, max(c.g, c.b)); return vec4f(c * smoothstep(0.9, 2.2, l), 1.0); }
@fragment fn up(o: FO) -> @location(0) vec4f {
  let e = 1.0 / vec2f(textureDimensions(tex)); var c = vec3f(0.0);
  for (var i = 0; i < 9; i++) { let q = vec2f(f32(i % 3), f32(i / 3)) - 1.0; c += textureSampleLevel(tex, smp, o.uv + q * e, 0.0).rgb * (2.0 - abs(q.x)) * (2.0 - abs(q.y)) / 16.0; }
  return vec4f(c * 0.85, 1.0);
}
fn aces(x: vec3f) -> vec3f { return clamp(x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0)); }
@fragment fn tone(o: FO) -> @location(0) vec4f {
  var c = textureSampleLevel(tex, smp, o.uv, 0.0).rgb + textureSampleLevel(tex2, smp, o.uv, 0.0).rgb * 0.16;
  c = aces(c * 0.50 * G.grade.w * G.grade.xyz);
  c = mix(c, c * c * (3.0 - 2.0 * c), 0.18);
  let g = dot(c, vec3f(0.2126, 0.7152, 0.0722)); c = max(mix(vec3f(g), c, G.hor.w), vec3f(0.0));
  let q = o.uv - 0.5; c *= 1.0 - dot(q, q) * 0.38;
  let v = G.up.w;
  if (v > 0.0) {
    // 眼前发黑：从四角往中间漫，暗处先褪掉颜色
    let lo = mix(0.75, -0.85, v); let k = smoothstep(lo, lo + 0.80, length(q) * 1.414);
    c = mix(mix(c, vec3f(dot(c, vec3f(0.2126, 0.7152, 0.0722))), min(k + v * 0.35, 1.0)), vec3f(0.0), k);
  }
  c = pow(c, vec3f(1.0 / 2.2));
  return vec4f(c, dot(c, vec3f(0.299, 0.587, 0.114)));
}
@fragment fn fxaa(o: FO) -> @location(0) vec4f {
  let e = 1.0 / vec2f(textureDimensions(tex));
  let m = textureSampleLevel(tex, smp, o.uv, 0.0);
  let a = textureSampleLevel(tex, smp, o.uv + vec2f(-1, -1) * e, 0.0).a; let b = textureSampleLevel(tex, smp, o.uv + vec2f(1, -1) * e, 0.0).a;
  let c = textureSampleLevel(tex, smp, o.uv + vec2f(-1, 1) * e, 0.0).a; let d = textureSampleLevel(tex, smp, o.uv + vec2f(1, 1) * e, 0.0).a;
  let lo = min(m.a, min(min(a, b), min(c, d))); let hi = max(m.a, max(max(a, b), max(c, d)));
  if (hi - lo < max(0.04, hi * 0.11)) { return vec4f(m.rgb, 1.0); }
  var dir = vec2f((c + d) - (a + b), (a + c) - (b + d));
  dir = clamp(dir / (min(abs(dir.x), abs(dir.y)) + max((a + b + c + d) * 0.031, 0.008)), vec2f(-8.0), vec2f(8.0)) * e;
  let s1 = 0.5 * (textureSampleLevel(tex, smp, o.uv - dir / 6.0, 0.0) + textureSampleLevel(tex, smp, o.uv + dir / 6.0, 0.0));
  let s2 = s1 * 0.5 + 0.25 * (textureSampleLevel(tex, smp, o.uv - dir * 0.5, 0.0) + textureSampleLevel(tex, smp, o.uv + dir * 0.5, 0.0));
  return vec4f(select(s2.rgb, s1.rgb, s2.a < lo || s2.a > hi), 1.0);
}

// ───────── 多帧合成 ─────────
// 每帧把镜头挪开不到一个像素，和前面十来帧叠在一起，一个像素就等于取了好多点。
// 前面的画面按镜头和物体的移动找回原位；找回来的颜色要是在这一帧周围一圈里没有，就拉回来，所以不留影子
fn press(c: vec3f) -> vec3f { return c / (1.0 + max(c.r, max(c.g, c.b))); }
fn lift(c: vec3f) -> vec3f { return c / max(1.0 - max(c.r, max(c.g, c.b)), 1e-3); }
fn split(c: vec3f) -> vec3f { return vec3f(dot(c, vec3f(0.25, 0.5, 0.25)), (c.r - c.b) * 0.5, dot(c, vec3f(-0.25, 0.5, -0.25))); }
fn join(c: vec3f) -> vec3f { return vec3f(c.x - c.z + c.y, c.x + c.z, c.x - c.z - c.y); }
// 双三次取样，五次合成：一遍遍挪也不会越挪越糊
fn recall(uv: vec2f, sz: vec2f) -> vec3f {
  let p = uv * sz; let c = floor(p - 0.5) + 0.5; let f = p - c;
  let w0 = f * (-0.5 + f * (1.0 - 0.5 * f)); let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
  let w2 = f * (0.5 + f * (2.0 - 1.5 * f)); let w3 = f * f * (-0.5 + 0.5 * f);
  let w = w1 + w2; let a = (c - 1.0) / sz; let b = (c + w2 / w) / sz; let d = (c + 2.0) / sz;
  let s = textureSampleLevel(tex2, smp, b, 0.0).rgb * w.x * w.y
    + textureSampleLevel(tex2, smp, vec2f(b.x, a.y), 0.0).rgb * w.x * w0.y + textureSampleLevel(tex2, smp, vec2f(b.x, d.y), 0.0).rgb * w.x * w3.y
    + textureSampleLevel(tex2, smp, vec2f(a.x, b.y), 0.0).rgb * w0.x * w.y + textureSampleLevel(tex2, smp, vec2f(d.x, b.y), 0.0).rgb * w3.x * w.y;
  return max(s / (w.x * w.y + w.x * (w0.y + w3.y) + w.y * (w0.x + w3.x)), vec3f(0.0));
}
struct SO { @location(0) keep: vec4f, @location(1) show: vec4f };
@fragment fn blend(o: FO) -> SO {
  let sz = vec2f(textureDimensions(tex)); let px = vec2i(o.clip.xy); let top = vec2i(sz) - 1;
  let off = G.still.xy * sz;
  var sum = vec3f(0.0); var wide = 0.0; var m1 = vec3f(0.0); var m2 = vec3f(0.0);
  var lo = vec3f(9.0); var hi = vec3f(-9.0); var z = 2.0; var at = vec2i(0); var veil = 0.0;
  for (var i = 0; i < 9; i++) {
    let q = vec2i(i % 3, i / 3) - 1; let p = clamp(px + q, vec2i(0), top);
    let t = textureLoad(tex, p, 0); let c = split(press(max(t.rgb, vec3f(0.0))));
    // 这一帧的点偏开了一点，离像素中心越近越算数
    let d = vec2f(q) - off; let w = exp(-2.3 * dot(d, d));
    sum += c * w; wide += w; m1 += c; m2 += c * c; lo = min(lo, c); hi = max(hi, c); veil += 1.0 - t.a;
    // 物体边上的像素跟着靠前的东西走
    let e = textureLoad(depth_tex, p, 0); if (e < z) { z = e; at = q; }
  }
  let now = sum / wide;
  let uv = (vec2f(px + at) + 0.5) / sz;
  let slide = textureLoad(move_tex, clamp(px + at, vec2i(0), top), 0).xy;
  // 这里现在是不是自己在动的东西
  let own = smoothstep(0.1, 0.4, length(slide * sz));
  let c = G.was * vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, z, 1.0);
  let go = c.xy / c.w * vec2f(0.5, -0.5) + 0.5 - (uv - G.still.xy) + slide;
  let src = o.uv + go;
  var out = now;
  if (G.still.w > 0.5 && c.w > 0.0 && all(src > vec2f(0.0)) && all(src < vec2f(1.0))) {
    let mid = m1 / 9.0; let dev = sqrt(max(m2 / 9.0 - mid * mid, vec3f(0.0)));
    let past = split(recall(src, sz));
    // 拉回这一圈的范围里：朝中间收，颜色不会偏
    let half = max(min(dev * 1.25, max(hi - mid, mid - lo)), vec3f(1e-4));
    let r = abs(past - mid) / half; let k = max(r.x, max(r.y, r.z));
    let fit = select(past, mid + (past - mid) / k, k > 1.0);
    // 上一帧这里是个动着的东西，现在它走开了：露出来的地方从头叠起
    let gone = smoothstep(0.0, 0.3, textureSampleLevel(tex2, smp, src, 0.0).a) * (1.0 - own);
    // 水面和玻璃自己在变，少留一点旧的
    out = mix(fit, now, max(mix(0.08, 0.22, veil / 9.0), gone));
  }
  let c1 = max(join(out), vec3f(0.0));
  return SO(vec4f(c1, own), vec4f(lift(c1), 1.0));
}
// 叠过的画面略软，把边上的明暗拉开一点；已经很分明的地方不动
@fragment fn crisp(o: FO) -> @location(0) vec4f {
  let e = 1.0 / vec2f(textureDimensions(tex));
  let m = textureSampleLevel(tex, smp, o.uv, 0.0).rgb;
  let a = textureSampleLevel(tex, smp, o.uv - vec2f(e.x, 0.0), 0.0).rgb; let b = textureSampleLevel(tex, smp, o.uv + vec2f(e.x, 0.0), 0.0).rgb;
  let c = textureSampleLevel(tex, smp, o.uv - vec2f(0.0, e.y), 0.0).rgb; let d = textureSampleLevel(tex, smp, o.uv + vec2f(0.0, e.y), 0.0).rgb;
  let lo = min(m, min(min(a, b), min(c, d))); let hi = max(m, max(max(a, b), max(c, d)));
  let w = sqrt(clamp(min(lo, 1.0 - hi) / max(hi, vec3f(1e-3)), vec3f(0.0), vec3f(1.0))) * -0.15;
  return vec4f(clamp((m + (a + b + c + d) * w) / (1.0 + 4.0 * w), vec3f(0.0), vec3f(1.0)), 1.0);
}

// ───────── 界面 ─────────
struct UO { @builtin(position) clip: vec4f, @location(0) uv: vec2f, @location(1) c: vec4f, @location(2) q: vec2f, @location(3) @interpolate(flat) hr: vec4f };
@vertex fn vs_ui(@builtin(vertex_index) i: u32, @location(0) r: vec4f, @location(1) uv: vec4f, @location(2) c: vec4f, @location(3) k: vec4f) -> UO {
  var o: UO; let t = vec2f(f32(i & 1u), f32(i >> 1u));
  let p = r.xy + r.zw * t;
  o.clip = vec4f(p.x * G.screen.z * 2.0 - 1.0, 1.0 - p.y * G.screen.w * 2.0, 0.0, 1.0);
  o.uv = mix(uv.xy, uv.zw, t); o.c = c; o.q = (t - 0.5) * r.zw; o.hr = vec4f(r.zw * 0.5, k.x, k.y); return o;
}
@fragment fn fs_ui(o: UO) -> @location(0) vec4f {
  var a = o.c.a;
  if (o.hr.w > 1.5) { return textureSampleLevel(tex2, smp, o.uv, 0.0) * a; }
  if (o.hr.w > 0.5) { a *= textureSampleLevel(tex, smp, o.uv, 0.0).r; }
  else {
    let q = abs(o.q) - o.hr.xy + o.hr.z; let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - o.hr.z;
    a *= clamp(0.5 - d, 0.0, 1.0);
  }
  return vec4f(o.c.rgb * a, a);
}

// 把一半大的烟和火贴回来：周围四个点里，深度和这里差不多的说了算，物体的边才不会糊
@fragment fn haze_up(o: FO) -> @location(0) vec4f {
  let big = vec2f(textureDimensions(depth_tex)); let low = vec2f(textureDimensions(tex));
  let deep = 1.0 / (1.0 - textureLoad(depth_tex, vec2i(o.clip.xy), 0) + 1e-5);
  let p = o.clip.xy / big * low - 0.5; let b = floor(p); let f = p - b;
  var c = vec4f(0.0); var sum = 0.0;
  for (var k = 0; k < 4; k++) {
    let d = vec2f(f32(k & 1), f32(k >> 1u)); let q = clamp(b + d, vec2f(0.0), low - 1.0);
    let z = 1.0 / (1.0 - textureLoad(depth_tex, vec2i((q + 0.5) * big / low), 0) + 1e-5);
    let m = mix(1.0 - f, f, d); let w = m.x * m.y / (0.02 + abs(z - deep) / deep) + 1e-5;
    c += textureLoad(tex, vec2i(q), 0) * w; sum += w;
  }
  return c / sum;
}
