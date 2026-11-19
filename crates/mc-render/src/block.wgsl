// Block shader for Minecraft 1.7.10 geometry.
//
// Reproduces vanilla's fixed-function GL pipeline for the world:
//   - GL_NEAREST_MIPMAP_LINEAR texture sampling (the sampler does this)
//   - the lightmap built by EntityRenderer.updateLightmap, looked up per
//     pixel at the vertex brightness interpolated across the face and
//     blended between levels, as the GL_LINEAR lightmap texture is
//   - vertex colour (biome tint × RenderBlocks face shade) multiplied in
//   - alpha test at 0.1 for pass 0, alpha blending for pass 1
//   - GL_FOG as EntityRenderer.setupFog leaves it: linear or exponential,
//     over the distance from the eye (OptiFine's Fancy fog,
//     GL_EYE_RADIAL_NV) or the depth along the view (Fast fog), or off

struct Uniforms {
    view_proj: mat4x4<f32>,
    // (cols, rows, tile_size_px, atlas_size_px)
    atlas_grid: vec4<f32>,
    // rgb, and w = 1 for radial fog, 0 for planar
    fog_color: vec4<f32>,
    // (night vision brightness or 0, 0, sun_brightness, gamma)
    params: vec4<f32>,
    inv_view_proj: mat4x4<f32>,
    sky_color: vec4<f32>,
    // (eye height above the horizon, 0, lightning flash, 0)
    sky_params: vec4<f32>,
    // Modelview alone: camera-relative world space to eye space.
    view: mat4x4<f32>,
    // (mode, start, end, density): mode 0 = GL_FOG off, 1 = GL_LINEAR,
    // 2 = GL_EXP
    terrain_fog: vec4<f32>,
    sky_fog: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) tile: u32,
    @location(3) light: u32,
    // Chunk origin relative to the camera (per instance).
    @location(4) chunk_offset: vec3<f32>,
    @location(5) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Brightness (block, sky), each a light level × 16: the lightmap
    // texture coordinates Tessellator.setBrightness gives.
    @location(1) light: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) eye_distance: f32,
}

// WorldProvider.generateLightBrightnessTable (overworld: no ambient term).
fn brightness_table(level: f32) -> f32 {
    let f = 1.0 - level / 15.0;
    return (1.0 - f) / (f * 3.0 + 1.0);
}

// EntityRenderer.updateLightmap for one (block, sky) pair of levels,
// without torch flicker (its average contributes the 1.5 factor).
fn lightmap_level(block_level: f32, sky_level: f32) -> vec3<f32> {
    let sun = uniforms.params.z;
    // A lightning flash (`lastLightningBolt > 0`, sky_params.z) lights the
    // sky to full whatever the time of day.
    let sky_scale = select(sun * 0.95 + 0.05, 1.0, uniforms.sky_params.z > 0.5);
    let sky = brightness_table(sky_level) * sky_scale;
    // Night skies keep their blue: red and green fade with the sun.
    let sky_rg = sky * (sun * 0.65 + 0.35);
    let blk = brightness_table(block_level) * 1.5;
    let blk_g = blk * ((blk * 0.6 + 0.4) * 0.6 + 0.4);
    let blk_b = blk * (blk * blk * 0.6 + 0.4);
    var c = vec3<f32>(sky_rg + blk, sky_rg + blk_g, sky + blk_b);
    c = c * 0.96 + vec3<f32>(0.03);
    // Night vision (params.x, getNightVisionBrightness): towards the colour
    // scaled until its largest channel is 1.
    let night_vision = uniforms.params.x;
    if (night_vision > 0.0) {
        let m = min(1.0 / c.r, min(1.0 / c.g, 1.0 / c.b));
        c = c * (1.0 - night_vision) + c * m * night_vision;
    }
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let gamma = uniforms.params.w;
    let inv = vec3<f32>(1.0) - c;
    let bright = vec3<f32>(1.0) - inv * inv * inv * inv;
    c = c * (1.0 - gamma) + bright * gamma;
    c = c * 0.96 + vec3<f32>(0.03);
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

// The 16×16 lightmap texture as vanilla samples it: GL_LINEAR at
// ((brightness + 8) / 256) per light, which lands on a level's texel for
// a whole level and blends the two levels around a smooth-lighting average.
fn lightmap(light: vec2<f32>) -> vec3<f32> {
    let p = clamp(light / 16.0, vec2<f32>(0.0), vec2<f32>(15.0));
    let lo = floor(p);
    let f = p - lo;
    let hi = min(lo + vec2<f32>(1.0), vec2<f32>(15.0));
    let c00 = lightmap_level(lo.x, lo.y);
    if (f.x == 0.0 && f.y == 0.0) {
        return c00;
    }
    let c10 = lightmap_level(hi.x, lo.y);
    let c01 = lightmap_level(lo.x, hi.y);
    let c11 = lightmap_level(hi.x, hi.y);
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let cols = uniforms.atlas_grid.x;
    let rows = uniforms.atlas_grid.y;
    let tile_f = f32(in.tile);
    let tile_x = tile_f % cols;
    let tile_y = floor(tile_f / cols);
    // Keep samples half a texel inside the tile so neighbours never bleed in.
    let half_texel = 0.5 / uniforms.atlas_grid.z;
    let uv = clamp(in.uv, vec2<f32>(half_texel), vec2<f32>(1.0 - half_texel));
    out.uv = (vec2<f32>(tile_x, tile_y) + uv) / vec2<f32>(cols, rows);

    // Camera-relative position; `view_proj` has no translation.
    let world = in.position + in.chunk_offset;
    out.clip_position = uniforms.view_proj * vec4<f32>(world, 1.0);
    out.light = vec2<f32>(f32(in.light & 0xFFFFu), f32(in.light >> 16u));
    out.color = in.color;
    // The fog coordinate is measured from the eye, which in third person is
    // not the origin the geometry is relative to.
    out.eye_distance = fog_coordinate((uniforms.view * vec4<f32>(world, 1.0)).xyz);
    return out;
}

// GL_FOG_DISTANCE_MODE_NV: EYE_RADIAL_NV (Fancy) or EYE_PLANE_ABSOLUTE_NV.
fn fog_coordinate(eye: vec3<f32>) -> f32 {
    if (uniforms.fog_color.w > 0.5) {
        return length(eye);
    }
    return abs(eye.z);
}

// The fraction of the colour a fog leaves at fog coordinate d.
fn fog_factor(fog: vec4<f32>, d: f32) -> f32 {
    if (fog.x < 0.5) {
        return 1.0;
    }
    if (fog.x < 1.5) {
        return clamp((fog.z - d) / max(fog.z - fog.y, 0.0001), 0.0, 1.0);
    }
    return clamp(exp(-fog.w * d), 0.0, 1.0);
}

fn apply_fog(rgb: vec3<f32>, d: f32) -> vec3<f32> {
    let f = fog_factor(uniforms.terrain_fog, d);
    return mix(uniforms.fog_color.rgb, rgb, f);
}

@fragment
fn fs_solid(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(atlas, atlas_sampler, in.uv);
    // glAlphaFunc(GL_GREATER, 0.1)
    if (tex.a <= 0.1) {
        discard;
    }
    let rgb = tex.rgb * in.color.rgb * lightmap(in.light);
    return vec4<f32>(apply_fog(rgb, in.eye_distance), 1.0);
}

@fragment
fn fs_translucent(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(atlas, atlas_sampler, in.uv);
    if (tex.a <= 0.0) {
        discard;
    }
    let rgb = tex.rgb * in.color.rgb * lightmap(in.light);
    return vec4<f32>(apply_fog(rgb, in.eye_distance), tex.a * in.color.a);
}

// --- Sky (RenderGlobal.renderSky) -----------------------------------------
//
// Vanilla draws a plane 16 blocks above the eye in the sky colour
// (glSkyList), then the sunrise glow, the sun, the moon and the stars (the
// world's immediate-mode pass), then — when the eye is under the horizon —
// a black "void" plane 4 below the eye with a small box under it, and last
// a plane at the horizon in a darkened sky colour (glSkyList2), which faces
// up and so only shows from above. The planes are under the sky fog
// (setupFog(-1): with OptiFine linear from 0 to farPlane, which renderSky
// turns on whatever the Fog option says). Full-screen triangles evaluate the
// same planes per pixel, the upper one before the sun and moon and the
// lower ones after, as vanilla orders them.
//
// sky_params.w: bit 0 the upper plane, bit 1 the lower plane, bit 2 the
// void (renderSky's overworld branch runs). sky_params.y: 1 when the lower
// plane takes the fog colour (renderDistanceChunks <= 4).

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
}

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4<f32>(p, 1.0, 1.0);
    out.ndc = p;
    return out;
}

// The direction from the eye through a pixel, in camera-relative world
// space.
fn sky_dir(ndc: vec2<f32>) -> vec3<f32> {
    let far_h = uniforms.inv_view_proj * vec4<f32>(ndc, 1.0, 1.0);
    let near_h = uniforms.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
    return normalize(far_h.xyz / far_h.w - near_h.xyz / near_h.w);
}

// A sky plane's colour at `dist` along `dir`, under the sky fog.
fn sky_plane(color: vec3<f32>, dir: vec3<f32>, dist: f32) -> vec4<f32> {
    // The plane's point in eye space, for planar fog.
    let eye = (uniforms.view * vec4<f32>(dir * dist, 0.0)).xyz;
    let f = fog_factor(uniforms.sky_fog, fog_coordinate(eye));
    return vec4<f32>(mix(uniforms.fog_color.rgb, color, f), 1.0);
}

// glSkyList: the plane 16 above the eye, seen from below.
@fragment
fn fs_sky_top(in: SkyOut) -> @location(0) vec4<f32> {
    let planes = u32(uniforms.sky_params.w);
    let dir = sky_dir(in.ndc);
    if ((planes & 1u) == 0u || dir.y <= 0.0) {
        discard;
    }
    return sky_plane(uniforms.sky_color.rgb, dir, 16.0 / dir.y);
}

// Under the horizon: the black void (glSkyList2 moved 12 up, 4 below the
// eye, and the top of the box under the eye, 1 below it within a block),
// then glSkyList2 at the horizon, which faces up and only shows from above.
@fragment
fn fs_sky_bottom(in: SkyOut) -> @location(0) vec4<f32> {
    let planes = u32(uniforms.sky_params.w);
    let dir = sky_dir(in.ndc);
    let above = uniforms.sky_params.x;
    let horizon = (planes & 2u) != 0u && above > 0.0;
    let in_void = (planes & 4u) != 0u && above < 0.0;
    if (dir.y >= 0.0 || !(horizon || in_void)) {
        discard;
    }
    if (horizon) {
        let sky = uniforms.sky_color.rgb;
        var color = vec3<f32>(sky.r * 0.2 + 0.04, sky.g * 0.2 + 0.04, sky.b * 0.6 + 0.1);
        if (uniforms.sky_params.y > 0.5) {
            color = uniforms.fog_color.rgb;
        }
        return sky_plane(color, dir, above / -dir.y);
    }
    var dist = 4.0 / -dir.y;
    let box_top = 1.0 / -dir.y;
    if (abs(dir.x * box_top) <= 1.0 && abs(dir.z * box_top) <= 1.0) {
        dist = box_top;
    }
    return sky_plane(vec3<f32>(0.0), dir, dist);
}
