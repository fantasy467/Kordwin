// Kordwin P4-A immersive backdrop: full-screen GPU-blurred cover + theme dim tint.
struct BackdropU {
    screen: vec2<f32>,
    mixv: vec2<f32>, // dim factor, tint mix
    tint: vec4<f32>,
};

@group(0) @binding(0) var blur_tex: texture_2d<f32>;
@group(0) @binding(1) var blur_samp: sampler;
@group(0) @binding(2) var<uniform> u: BackdropU;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    return vec4<f32>(pos[i], 0.0, 1.0);
}

@fragment
fn fs_backdrop(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy / max(u.screen, vec2<f32>(1.0));
    let b = textureSampleLevel(blur_tex, blur_samp, uv, 0.0).rgb;
    let col = mix(b * u.mixv.x, u.tint.rgb, u.mixv.y);
    return vec4<f32>(col, 1.0);
}