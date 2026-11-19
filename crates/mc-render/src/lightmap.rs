//! The lightmap (`EntityRenderer.updateLightmap`) evaluated on the CPU.
//!
//! Chunk geometry looks its light up in the shader (`block.wgsl`); geometry
//! drawn through [`crate::tess::Tess`] is lit per vertex on the CPU and uses
//! this copy of the same curve.

/// `WorldProvider.generateLightBrightnessTable` (overworld: no ambient term).
fn brightness_table(level: f32) -> f32 {
    let f = 1.0 - level / 15.0;
    (1.0 - f) / (f * 3.0 + 1.0)
}

/// `WorldProvider.lightBrightnessTable[level]`, which `World.getLightBrightness`
/// reads: `ambient` is 0, or 0.1 in the Nether (`WorldProviderHell`).
pub fn light_brightness(level: i32, ambient: f32) -> f32 {
    let f = 1.0 - level.clamp(0, 15) as f32 / 15.0;
    (1.0 - f) / (f * 3.0 + 1.0) * (1.0 - ambient) + ambient
}

/// The lightmap colour for a `(block, sky)` light pair, given
/// `World.getSunBrightness` and the gamma setting. Mirrors `lightmap` in
/// `block.wgsl` (no torch flicker).
pub fn lightmap_rgb(block: u8, sky: u8, sun_brightness: f32, gamma: f32) -> [f32; 3] {
    lightmap_rgb_flash(block, sky, sun_brightness, gamma, false, 0.0)
}

/// [`lightmap_rgb`], with `World.lastLightningBolt` set during a lightning
/// flash (the sky light is then not dimmed by the sun) and the client
/// player's night vision: `EntityRenderer.getNightVisionBrightness` while
/// the effect lasts, 0 without it.
pub fn lightmap_rgb_flash(
    block: u8,
    sky: u8,
    sun_brightness: f32,
    gamma: f32,
    flash: bool,
    night_vision: f32,
) -> [f32; 3] {
    let sun = sun_brightness;
    let sky_scale = if flash { 1.0 } else { sun * 0.95 + 0.05 };
    let sky_l = brightness_table(sky.min(15) as f32) * sky_scale;
    // Night skies keep their blue: red and green fade with the sun.
    let sky_rg = sky_l * (sun * 0.65 + 0.35);
    let blk = brightness_table(block.min(15) as f32) * 1.5;
    let blk_g = blk * ((blk * 0.6 + 0.4) * 0.6 + 0.4);
    let blk_b = blk * (blk * blk * 0.6 + 0.4);
    let mut c = [sky_rg + blk, sky_rg + blk_g, sky_l + blk_b];
    for v in &mut c {
        *v = *v * 0.96 + 0.03;
    }
    if night_vision > 0.0 {
        // Towards the colour scaled until its largest channel is 1.
        let mut m = 1.0 / c[0];
        if m > 1.0 / c[1] {
            m = 1.0 / c[1];
        }
        if m > 1.0 / c[2] {
            m = 1.0 / c[2];
        }
        for v in &mut c {
            *v = *v * (1.0 - night_vision) + *v * m * night_vision;
        }
    }
    for v in &mut c {
        *v = v.min(1.0);
        let inv = 1.0 - *v;
        let bright = 1.0 - inv * inv * inv * inv;
        *v = *v * (1.0 - gamma) + bright * gamma;
        *v = (*v * 0.96 + 0.03).clamp(0.0, 1.0);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_daylight_is_nearly_white() {
        let c = lightmap_rgb(0, 15, 1.0, 0.0);
        assert!(c.iter().all(|&v| v > 0.95), "{c:?}");
    }

    #[test]
    fn darkness_keeps_the_minimum_brightness() {
        let c = lightmap_rgb(0, 0, 1.0, 0.0);
        // 0 × 0.96 + 0.03, twice.
        assert!(c.iter().all(|&v| (v - 0.0588).abs() < 1e-3), "{c:?}");
    }

    #[test]
    fn torch_light_is_warm_and_night_sky_is_blue() {
        let torch = lightmap_rgb(8, 0, 0.2, 0.0);
        assert!(torch[0] > torch[1] && torch[1] > torch[2], "{torch:?}");
        let night = lightmap_rgb(0, 15, 0.2, 0.0);
        assert!(night[2] > night[0], "{night:?}");
    }

    #[test]
    fn gamma_brightens_the_dark() {
        let dark = lightmap_rgb(4, 0, 1.0, 0.0);
        let bright = lightmap_rgb(4, 0, 1.0, 1.0);
        assert!(bright[0] > dark[0]);
    }

    #[test]
    fn night_vision_lights_the_dark_to_its_brightest_channel() {
        // Darkness is grey (0.03 in each channel), so full night vision
        // scales it to white before the gamma curve.
        let c = lightmap_rgb_flash(0, 0, 1.0, 0.0, false, 1.0);
        assert!(c.iter().all(|&v| (v - 0.99).abs() < 1e-4), "{c:?}");
        // A night sky keeps its blue as the brightest channel.
        let night = lightmap_rgb_flash(0, 15, 0.2, 0.0, false, 1.0);
        assert!(
            (night[2] - 0.99).abs() < 1e-4 && night[0] < night[2],
            "{night:?}"
        );
        // Halfway there while the effect flickers out.
        let half = lightmap_rgb_flash(0, 0, 1.0, 0.0, false, 0.5);
        let none = lightmap_rgb(0, 0, 1.0, 0.0);
        assert!(half[0] > none[0] && half[0] < c[0], "{half:?}");
    }
}
