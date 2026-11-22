// CheatBreaker's motion blur post shaders, in one: `lunar_motionblur.fsh`
// (the default) and `phosphor.fsh` ("Old Blur"), reading the frame just
// drawn and the last blurred one, and writing the result both to the
// screen and to the next frame's "previous" target (the `blit` passes of
// `shaders/post/*motionblur.json`).

struct Params {
    // The `Phosphor` uniform; `w` is 0 without the motion blur, 1 for the
    // new shader, 2 for the old one.
    phosphor: vec4<f32>,
    // Hue (radians), saturation, brightness, contrast.
    color: vec4<f32>,
    // `x`: the blur radius in pixels.
    extra: vec4<f32>,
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

// The Container Blur: a 7x7 Gaussian over `radius` pixels.
fn blurred(at: vec2<i32>, radius: f32) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(scene)) - vec2<i32>(1, 1);
    let step = radius / 3.0;
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var j = -3; j <= 3; j++) {
        for (var i = -3; i <= 3; i++) {
            let w = exp(-f32(i * i + j * j) / 4.5);
            let off = vec2<i32>(round(vec2<f32>(f32(i), f32(j)) * step));
            let p = clamp(at + off, vec2<i32>(0, 0), size);
            sum += textureLoad(scene, p, 0) * w;
            total += w;
        }
    }
    return sum / total;
}

// The Color Saturation mod: hue rotation, saturation, brightness and
// contrast.
fn adjust(c: vec3<f32>) -> vec3<f32> {
    let a = params.color.x;
    var rgb = c;
    if a != 0.0 {
        let cs = cos(a);
        let sn = sin(a);
        let k = (1.0 - cs) / 3.0;
        let q = sqrt(1.0 / 3.0) * sn;
        let m0 = cs + k;
        let m1 = k - q;
        let m2 = k + q;
        rgb = vec3<f32>(
            dot(c, vec3<f32>(m0, m1, m2)),
            dot(c, vec3<f32>(m2, m0, m1)),
            dot(c, vec3<f32>(m1, m2, m0)),
        );
    }
    let l = dot(rgb, vec3<f32>(0.299, 0.587, 0.114));
    rgb = mix(vec3<f32>(l), rgb, params.color.y);
    rgb = rgb * params.color.z;
    rgb = (rgb - vec3<f32>(0.5)) * params.color.w + vec3<f32>(0.5);
    return clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> Out {
    let at = vec2<i32>(pos.xy);
    var curr = textureLoad(scene, at, 0);
    if params.extra.x > 0.0 {
        curr = blurred(at, params.extra.x);
    }
    let prev = textureLoad(previous, at, 0);
    let p = params.phosphor;
    var c: vec4<f32>;
    if p.w < 0.5 {
        c = vec4<f32>(curr.rgb, 1.0);
    } else if p.w > 1.5 {
        // phosphor.fsh
        c = vec4<f32>(max(prev.rgb * p.rgb, curr.rgb), curr.a);
    } else if p.g == 1.0 {
        // lunar_motionblur.fsh with Phosphor.g == 1
        c = vec4<f32>(max(prev.rgb * vec3<f32>(p.r), curr.rgb), 1.0);
    } else {
        c = vec4<f32>(mix(prev.rgb, curr.rgb, p.r), 1.0);
    }
    var o: Out;
    // The history keeps the blur's own colours, so the colour change is
    // not applied again to the frames it remembers.
    o.history = c;
    o.screen = vec4<f32>(adjust(c.rgb), c.a);
    return o;
}
