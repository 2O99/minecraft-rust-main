// World immediate-mode shader: vertices arrive in clip space with their
// lighting already applied (see tess.rs). The fragment is texture × colour
// (GL_MODULATE), then linear GL_FOG with the factor in `fog.a`.

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VsIn {
    @location(0) position: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) fog: vec4<f32>,
}

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) fog: vec4<f32>,
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = in.position;
    out.uv = in.uv;
    out.color = in.color;
    out.fog = in.fog;
    return out;
}

fn shade(in: VsOut) -> vec4<f32> {
    let c = textureSample(tex, samp, in.uv) * in.color;
    return vec4<f32>(mix(in.fog.rgb, c.rgb, in.fog.a), c.a);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return shade(in);
}

// glAlphaFunc(GL_GREATER, 0.1)
@fragment
fn fs_alpha_test(in: VsOut) -> @location(0) vec4<f32> {
    let c = shade(in);
    if (c.a <= 0.1) {
        discard;
    }
    return c;
}

// glAlphaFunc(GL_GREATER, 0.003921569)
@fragment
fn fs_alpha_min(in: VsOut) -> @location(0) vec4<f32> {
    let c = shade(in);
    if (c.a <= 0.003921569) {
        discard;
    }
    return c;
}
