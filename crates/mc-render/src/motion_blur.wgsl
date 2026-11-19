// CheatBreaker's motion blur post shaders, in one: `lunar_motionblur.fsh`
// (the default) and `phosphor.fsh` ("Old Blur"), reading the frame just
// drawn and the last blurred one, and writing the result both to the
// screen and to the next frame's "previous" target (the `blit` passes of
// `shaders/post/*motionblur.json`).

struct Params {
    // The `Phosphor` uniform; `w` is 1 for the old shader.
    phosphor: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var previous: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole target.
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

struct Out {
    @location(0) screen: vec4<f32>,
    @location(1) history: vec4<f32>,
};

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> Out {
    let at = vec2<i32>(pos.xy);
    let curr = textureLoad(scene, at, 0);
    let prev = textureLoad(previous, at, 0);
    let p = params.phosphor;
    var c: vec4<f32>;
    if p.w > 0.5 {
        // phosphor.fsh
        c = vec4<f32>(max(prev.rgb * p.rgb, curr.rgb), curr.a);
    } else if p.g == 1.0 {
        // lunar_motionblur.fsh with Phosphor.g == 1
        c = vec4<f32>(max(prev.rgb * vec3<f32>(p.r), curr.rgb), 1.0);
    } else {
        c = vec4<f32>(mix(prev.rgb, curr.rgb, p.r), 1.0);
    }
    var o: Out;
    o.screen = c;
    o.history = c;
    return o;
}
