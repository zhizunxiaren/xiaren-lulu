struct Globals {
  vp: mat4x4f, ivp: mat4x4f, svp: mat4x4f, cam: vec4f, sun: vec4f, sunc: vec4f, amb: vec4f, screen: vec4f,
};
@group(0) @binding(0) var<uniform> G: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;
@group(1) @binding(2) var tex2: texture_2d<f32>;
@group(2) @binding(0) var depth_tex: texture_depth_2d;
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
  var occ = 0.0; let R = 0.55; let sr = clamp(R / d * 0.9, 0.004, 0.18);
  for (var i = 0; i < 12; i++) {
    let a = r0 + f32(i) * 2.39996; let r = sr * sqrt((f32(i) + 0.6) / 12.0);
    let v = wpos(o.uv + vec2f(cos(a), sin(a) * G.screen.x * G.screen.w) * r) - p;
    let l = length(v);
    occ += max(dot(n, v / max(l, 1e-4)) - 0.2, 0.0) * smoothstep(R * 1.6, R * 0.2, l);
  }
  return vec4f(clamp(1.0 - occ / 12.0 * 2.3, 0.0, 1.0));
}
@fragment fn ao_apply(o: FO) -> @location(0) vec4f {
  let e = 1.0 / vec2f(textureDimensions(tex)); var s = 0.0;
  for (var i = 0; i < 16; i++) { s += textureSampleLevel(tex, smp, o.uv + (vec2f(f32(i % 4), f32(i / 4)) - 1.5) * e, 0.0).r; }
  return vec4f(vec3f(mix(0.28, 1.0, s / 16.0)), 1.0);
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
  c = aces(c * 0.50);
  let g = dot(c, vec3f(0.2126, 0.7152, 0.0722)); c = max(mix(vec3f(g), c, 1.14), vec3f(0.0));
  let q = o.uv - 0.5; c *= 1.0 - dot(q, q) * 0.45;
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
  if (o.hr.w > 0.5) { a *= textureSampleLevel(tex, smp, o.uv, 0.0).r; }
  else {
    let q = abs(o.q) - o.hr.xy + o.hr.z; let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - o.hr.z;
    a *= clamp(0.5 - d, 0.0, 1.0);
  }
  return vec4f(o.c.rgb * a, a);
}
