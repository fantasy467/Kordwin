// Kordwin P4-A separable 9-tap Gaussian blur pass (GPU, ping-pong 256×256).
struct BlurU {
    step: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;
@group(0) @binding(2) var<uniform> u: BlurU;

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
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    let uv = pos.xy / dims;
    let weights = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var acc = textureSampleLevel(src_tex, src_samp, uv, 0.0).rgb * weights[0];
    for (var i: i32 = 1; i < 5; i = i + 1) {
        let o = u.step * f32(i);
        acc += textureSampleLevel(src_tex, src_samp, uv + o, 0.0).rgb * weights[i];
        acc += textureSampleLevel(src_tex, src_samp, uv - o, 0.0).rgb * weights[i];
    }
    return vec4<f32>(acc, 1.0);
}