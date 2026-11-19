//! The day cycle: `WorldProvider.calculateCelestialAngle`,
//! `World.getSunBrightness`, `getSkyColor`, `getFogColor`,
//! `calculateSkylightSubtracted` and `calcSunriseSunsetColors`, plus the
//! fog-colour blend from `EntityRenderer.updateFogColor`.

use mc_core::MathHelper;

/// `WorldProvider.calculateCelestialAngle(worldTime, partialTicks)`.
pub fn celestial_angle(world_time: i64, partial: f32) -> f32 {
    let t = (world_time % 24000) as i32;
    let mut f = (t as f32 + partial) / 24000.0 - 0.25;
    if f < 0.0 {
        f += 1.0;
    }
    if f > 1.0 {
        f -= 1.0;
    }
    let f2 = f;
    f = 1.0 - (((f as f64 * std::f64::consts::PI).cos() + 1.0) / 2.0) as f32;
    f2 + (f - f2) / 3.0
}

/// `WorldProvider.getMoonPhase`.
pub fn moon_phase(world_time: i64) -> i32 {
    ((world_time / 24000 % 8 + 8) % 8) as i32
}

fn day_factor(angle: f32, bias: f32) -> f32 {
    (MathHelper::cos(angle * std::f32::consts::PI * 2.0) * 2.0 + bias).clamp(0.0, 1.0)
}

/// Weather state, `World.getRainStrength` / `getWeightedThunderStrength`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Weather {
    pub rain: f32,
    pub thunder: f32,
    /// `World.lastLightningBolt − partial` while a bolt lights the sky,
    /// else 0.
    pub lightning: f32,
}

/// `World.getSunBrightness`.
pub fn sun_brightness(angle: f32, w: Weather) -> f32 {
    let mut f = 1.0 - (1.0 - day_factor(angle, 0.2));
    f = (f as f64 * (1.0 - (w.rain * 5.0) as f64 / 16.0)) as f32;
    f = (f as f64 * (1.0 - (w.thunder * 5.0) as f64 / 16.0)) as f32;
    f * 0.8 + 0.2
}

/// `World.calculateSkylightSubtracted`: 0 at noon, 11 at midnight.
pub fn skylight_subtracted(angle: f32, w: Weather) -> i32 {
    let mut f = day_factor(angle, 0.5);
    f = (f as f64 * (1.0 - (w.rain * 5.0) as f64 / 16.0)) as f32;
    f = (f as f64 * (1.0 - (w.thunder * 5.0) as f64 / 16.0)) as f32;
    ((1.0 - f) * 11.0) as i32
}

fn rgb(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
    ]
}

/// `World.getSkyColor` given the biome's `getSkyColorByTemp` colour.
pub fn sky_color(angle: f32, biome_sky: u32, w: Weather) -> [f32; 3] {
    let f = day_factor(angle, 0.5);
    let [mut r, mut g, mut b] = rgb(biome_sky).map(|c| c * f);
    if w.rain > 0.0 {
        let grey = (r * 0.3 + g * 0.59 + b * 0.11) * 0.6;
        let k = 1.0 - w.rain * 0.75;
        r = r * k + grey * (1.0 - k);
        g = g * k + grey * (1.0 - k);
        b = b * k + grey * (1.0 - k);
    }
    if w.thunder > 0.0 {
        let grey = (r * 0.3 + g * 0.59 + b * 0.11) * 0.2;
        let k = 1.0 - w.thunder * 0.75;
        r = r * k + grey * (1.0 - k);
        g = g * k + grey * (1.0 - k);
        b = b * k + grey * (1.0 - k);
    }
    if w.lightning > 0.0 {
        let f = w.lightning.min(1.0) * 0.45;
        r = r * (1.0 - f) + 0.8 * f;
        g = g * (1.0 - f) + 0.8 * f;
        b = b * (1.0 - f) + f;
    }
    [r, g, b]
}

/// `World.getStarBrightness`: 0 by day, up to 0.5 at midnight.
pub fn star_brightness(angle: f32) -> f32 {
    let f =
        (1.0 - (MathHelper::cos(angle * std::f32::consts::PI * 2.0) * 2.0 + 0.25)).clamp(0.0, 1.0);
    f * f * 0.5
}

/// `World.getCloudColour` with the default `cloudColour` (white).
pub fn cloud_colour(angle: f32, w: Weather) -> [f32; 3] {
    let f = day_factor(angle, 0.5);
    let [mut r, mut g, mut b] = [1.0f32, 1.0, 1.0];
    if w.rain > 0.0 {
        let grey = (r * 0.3 + g * 0.59 + b * 0.11) * 0.6;
        let k = 1.0 - w.rain * 0.95;
        r = r * k + grey * (1.0 - k);
        g = g * k + grey * (1.0 - k);
        b = b * k + grey * (1.0 - k);
    }
    r *= f * 0.9 + 0.1;
    g *= f * 0.9 + 0.1;
    b *= f * 0.85 + 0.15;
    if w.thunder > 0.0 {
        let grey = (r * 0.3 + g * 0.59 + b * 0.11) * 0.2;
        let k = 1.0 - w.thunder * 0.95;
        r = r * k + grey * (1.0 - k);
        g = g * k + grey * (1.0 - k);
        b = b * k + grey * (1.0 - k);
    }
    [r, g, b]
}

/// `WorldProvider.getFogColor` (overworld).
pub fn provider_fog_color(angle: f32) -> [f32; 3] {
    let f = day_factor(angle, 0.5);
    [
        0.752_941_2 * (f * 0.94 + 0.06),
        0.847_058_83 * (f * 0.94 + 0.06),
        f * 0.91 + 0.09,
    ]
}

/// `WorldProvider.calcSunriseSunsetColors`: RGBA, or `None` outside dawn
/// and dusk.
pub fn sunrise_colors(angle: f32) -> Option<[f32; 4]> {
    let c = MathHelper::cos(angle * std::f32::consts::PI * 2.0);
    if (-0.4..=0.4).contains(&c) {
        let f = c / 0.4 * 0.5 + 0.5;
        let mut a = 1.0 - (1.0 - MathHelper::sin(f * std::f32::consts::PI)) * 0.99;
        a *= a;
        Some([f * 0.3 + 0.7, f * f * 0.7 + 0.2, 0.2, a])
    } else {
        None
    }
}

/// `EntityRenderer.updateFogColor` (overworld, camera not in a liquid).
///
/// `look_x` is the x component of the view direction (vanilla blends in the
/// sunrise colour when facing the sun), `render_distance` is in chunks.
pub fn fog_color(
    angle: f32,
    biome_sky: u32,
    w: Weather,
    look_x: f32,
    render_distance: i32,
) -> [f32; 3] {
    let mut fog = provider_fog_color(angle);
    if render_distance >= 4 {
        let sun_x = if MathHelper::sin(angle * std::f32::consts::PI * 2.0) > 0.0 {
            -1.0
        } else {
            1.0
        };
        let mut d = (look_x * sun_x).max(0.0);
        if d > 0.0
            && let Some(s) = sunrise_colors(angle)
        {
            d *= s[3];
            for i in 0..3 {
                fog[i] = fog[i] * (1.0 - d) + s[i] * d;
            }
        }
    }
    let sky = sky_color(angle, biome_sky, w);
    let mut k = 0.25 + 0.75 * render_distance as f32 / 16.0;
    k = 1.0 - (k as f64).powf(0.25) as f32;
    for i in 0..3 {
        fog[i] += (sky[i] - fog[i]) * k;
    }
    if w.rain > 0.0 {
        let (a, b) = (1.0 - w.rain * 0.5, 1.0 - w.rain * 0.4);
        fog[0] *= a;
        fog[1] *= a;
        fog[2] *= b;
    }
    if w.thunder > 0.0 {
        let a = 1.0 - w.thunder * 0.5;
        fog.iter_mut().for_each(|c| *c *= a);
    }
    fog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celestial_angle_at_key_times() {
        // Noon (6000) is angle 0; midnight (18000) is 0.5.
        assert!(celestial_angle(6000, 0.0).abs() < 1e-6);
        assert!((celestial_angle(18000, 0.0) - 0.5).abs() < 1e-6);
        // Time wraps every day.
        assert_eq!(celestial_angle(6000, 0.0), celestial_angle(30000, 0.0));
    }

    #[test]
    fn sun_brightness_and_skylight() {
        let clear = Weather::default();
        assert!((sun_brightness(celestial_angle(6000, 0.0), clear) - 1.0).abs() < 1e-6);
        assert!((sun_brightness(celestial_angle(18000, 0.0), clear) - 0.2).abs() < 1e-6);
        assert_eq!(skylight_subtracted(celestial_angle(6000, 0.0), clear), 0);
        assert_eq!(skylight_subtracted(celestial_angle(18000, 0.0), clear), 11);
        let rain = Weather {
            rain: 1.0,
            thunder: 0.0,
            lightning: 0.0,
        };
        assert_eq!(skylight_subtracted(celestial_angle(6000, 0.0), rain), 3);
    }

    #[test]
    fn lightning_flashes_the_sky_pale_blue() {
        let night = celestial_angle(18000, 0.0);
        let dark = sky_color(night, 0x7BA4FF, Weather::default());
        let flash = Weather {
            lightning: 2.0,
            ..Weather::default()
        };
        let lit = sky_color(night, 0x7BA4FF, flash);
        // 45% of the way to (0.8, 0.8, 1.0).
        for (i, target) in [0.8, 0.8, 1.0].into_iter().enumerate() {
            assert!((lit[i] - (dark[i] * 0.55 + target * 0.45)).abs() < 1e-5);
        }
    }

    #[test]
    fn sunrise_only_at_dawn_and_dusk() {
        assert!(sunrise_colors(celestial_angle(6000, 0.0)).is_none());
        assert!(sunrise_colors(celestial_angle(0, 0.0)).is_some(), "sunrise");
        assert!(
            sunrise_colors(celestial_angle(12000, 0.0)).is_some(),
            "sunset"
        );
    }

    #[test]
    fn stars_come_out_at_night_and_clouds_darken() {
        let clear = Weather::default();
        assert_eq!(star_brightness(celestial_angle(6000, 0.0)), 0.0);
        assert!((star_brightness(celestial_angle(18000, 0.0)) - 0.5).abs() < 1e-6);
        assert_eq!(cloud_colour(celestial_angle(6000, 0.0), clear), [1.0; 3]);
        let night = cloud_colour(celestial_angle(18000, 0.0), clear);
        assert!((night[0] - 0.1).abs() < 1e-6 && (night[2] - 0.15).abs() < 1e-6);
        let rain = Weather { rain: 1.0, ..clear };
        // Greyed towards 60% of the luminance, 95% of the way.
        let grey = cloud_colour(celestial_angle(6000, 0.0), rain);
        assert!((grey[0] - (0.05 + 0.6 * 0.95)).abs() < 1e-5);
    }

    #[test]
    fn moon_phase_cycles() {
        assert_eq!(moon_phase(0), 0);
        assert_eq!(moon_phase(24000 * 9), 1);
    }

    #[test]
    fn noon_fog_is_light_blue() {
        let f = fog_color(
            celestial_angle(6000, 0.0),
            0x78A7FF,
            Weather::default(),
            0.0,
            12,
        );
        assert!(f[2] > f[1] && f[1] > f[0]);
        assert!(f[2] > 0.9);
    }
}
