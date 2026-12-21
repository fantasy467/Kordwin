// Kordwin P4-A glass panel: rounded SDF mask + blurred backdrop + tint/opacity tokens.
struct PanelU {
    screen: vec2<f32>,
    _p0: vec2<f32>,
    rect: vec4<f32>,
    tint_op: vec4<f32>,
    params: vec4<f32>, // corner_radius_px, noise_amp, unused, unused
};

@group(0) @binding(0) var blur_tex: texture_2d<f32>;
@group(0) @binding(1) var blur_samp: sampler;
@group(0) @binding(2) var<uniform> u: PanelU;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    return vec4<f32>(pos[i], 0.0, 1.0);
}

fn rounded_alpha(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    return 1.0 - smoothstep(-1.0, 0.5, d);
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

@fragment
fn fs_panel(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let half = u.rect.zw * 0.5;
    let center = u.rect.xy + half;
    let r = min(u.params.x, min(half.x, half.y));
    let a = rounded_alpha(pos.xy - center, half, r);
    if (a <= 0.001) {
        discard;
    }
    let uv = pos.xy / max(u.screen, vec2<f32>(1.0));
    let blur = textureSampleLevel(blur_tex, blur_samp, uv, 0.0).rgb;
    let op = clamp(u.tint_op.w, 0.0, 1.0);
    var col = mix(blur, u.tint_op.rgb, op);
    let n = (hash(pos.xy) - 0.5) * u.params.y;
    col = clamp(col + vec3<f32>(n), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(col, a * 0.94);
}