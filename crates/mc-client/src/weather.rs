//! Rain and thunder: `World.updateWeather`, `calculateInitialWeather` and
//! the strengths the client draws with (`getRainStrength`,
//! `getWeightedThunderStrength`).
//!
//! Vanilla runs the clock on the integrated server and sends the strengths
//! to the client in `S2BPacketChangeGameState` 7 and 8 whenever they change.
//! The client's `setRainStrength` / `setThunderStrength` set the previous
//! and current values together, so the client draws the server's latest
//! value without interpolating between ticks. [`WeatherState::rain`] and
//! [`WeatherState::thunder`] give those values.

use crate::level::WeatherClock;
use mc_core::JavaRandom;

/// The weather of a world.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WeatherState {
    /// `WorldInfo`'s `raining`, `rainTime`, `thundering` and `thunderTime`.
    pub clock: WeatherClock,
    /// `World.rainingStrength`
    pub rain_strength: f32,
    /// `World.prevRainingStrength`
    pub prev_rain_strength: f32,
    /// `World.thunderingStrength`
    pub thunder_strength: f32,
    /// `World.prevThunderingStrength`
    pub prev_thunder_strength: f32,
    /// The Environment Changer's weather (rain, thunder), drawn whatever
    /// the world's is.
    pub forced: Option<(f32, f32)>,
    /// The Environment Changer's "Snow": everything falls as snow.
    pub snow: bool,
}

/// The options rain depends on: OptiFine's `Config.isRainFancy`,
/// `isRainSplash` and `isRainOff`, and `GameSettings.particleSetting`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RainSettings {
    /// `isRainFancy`: `ofRain` Fancy, or Default with fancy graphics.
    pub fancy: bool,
    /// `isRainSplash`: `ofRainSplash`.
    pub splash: bool,
    /// `isRainOff`: `ofRain` Off.
    pub off: bool,
    /// `particleSetting`: 0 all, 1 decreased, 2 minimal.
    pub particles: u32,
}

impl Default for RainSettings {
    fn default() -> Self {
        RainSettings {
            fancy: true,
            splash: true,
            off: false,
            particles: 0,
        }
    }
}

impl RainSettings {
    /// From the options: `ofRain` is 0 Default, 1 Fast, 2 Fancy, 3 Off.
    pub fn new(of_rain: i32, fancy_graphics: bool, splash: bool, particles: u32) -> Self {
        RainSettings {
            fancy: if of_rain == 0 {
                fancy_graphics
            } else {
                of_rain == 2
            },
            splash,
            off: of_rain == 3,
            particles,
        }
    }
}

/// One tick of a strength: `±0.01` in double precision, clamped to 0–1.
fn step(strength: f32, rising: bool) -> f32 {
    let d = if rising { 0.01 } else { -0.01 };
    ((strength as f64 + d) as f32).clamp(0.0, 1.0)
}

impl WeatherState {
    /// `World.calculateInitialWeather`: a world saved while raining starts
    /// at full strength, and at full thunder when it was also thundering.
    pub fn new(clock: WeatherClock) -> Self {
        let mut s = WeatherState {
            clock,
            ..Default::default()
        };
        if clock.raining {
            s.rain_strength = 1.0;
            if clock.thundering {
                s.thunder_strength = 1.0;
            }
        }
        s
    }

    /// `World.updateWeather` (the server half, run once per tick from
    /// `WorldServer.tick`). `rand` is `World.rand`.
    pub fn update(&mut self, rand: &mut JavaRandom) {
        let c = &mut self.clock;
        if c.thunder_time <= 0 {
            c.thunder_time = if c.thundering {
                rand.next_int_bounded(12000) + 3600
            } else {
                rand.next_int_bounded(168000) + 12000
            };
        } else {
            c.thunder_time -= 1;
            if c.thunder_time <= 0 {
                c.thundering = !c.thundering;
            }
        }
        self.prev_thunder_strength = self.thunder_strength;
        self.thunder_strength = step(self.thunder_strength, c.thundering);

        if c.rain_time <= 0 {
            c.rain_time = if c.raining {
                rand.next_int_bounded(12000) + 12000
            } else {
                rand.next_int_bounded(168000) + 12000
            };
        } else {
            c.rain_time -= 1;
            if c.rain_time <= 0 {
                c.raining = !c.raining;
            }
        }
        self.prev_rain_strength = self.rain_strength;
        self.rain_strength = step(self.rain_strength, c.raining);
    }

    /// `World.updateWeather` on a client's world: no clock runs there, the
    /// strengths only step 0.01 a tick towards the flags the server's game
    /// state packets set. (No packet ever sets the client's thundering
    /// flag, so thunder fades between the server's strength packets, as
    /// in vanilla.)
    pub fn update_client(&mut self) {
        self.prev_thunder_strength = self.thunder_strength;
        self.thunder_strength = step(self.thunder_strength, self.clock.thundering);
        self.prev_rain_strength = self.rain_strength;
        self.rain_strength = step(self.rain_strength, self.clock.raining);
    }

    /// The client's `getRainStrength(partial)`.
    pub fn rain(&self) -> f32 {
        self.forced.map_or(self.rain_strength, |(r, _)| r)
    }

    /// The client's `getWeightedThunderStrength(partial)`: thunder scaled by
    /// the rain.
    pub fn thunder(&self) -> f32 {
        self.forced.map_or(self.thunder_strength, |(_, t)| t) * self.rain()
    }

    /// `World.isRaining`: rain strength above 0.2.
    pub fn is_raining(&self) -> bool {
        self.rain() as f64 > 0.2
    }

    /// `World.isThundering`: weighted thunder above 0.9.
    pub fn is_thundering(&self) -> bool {
        self.thunder() as f64 > 0.9
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(raining: bool, rain_time: i32, thundering: bool, thunder_time: i32) -> WeatherClock {
        WeatherClock {
            raining,
            rain_time,
            thundering,
            thunder_time,
        }
    }

    #[test]
    fn a_world_saved_in_a_storm_starts_at_full_strength() {
        let w = WeatherState::new(clock(true, 500, true, 500));
        assert_eq!((w.rain(), w.thunder()), (1.0, 1.0));
        assert!(w.is_raining() && w.is_thundering());
        // Thunder without rain is not restored (calculateInitialWeather).
        let w = WeatherState::new(clock(false, 500, true, 500));
        assert_eq!((w.rain_strength, w.thunder_strength), (0.0, 0.0));
    }

    #[test]
    fn rain_fades_in_over_a_hundred_ticks_once_its_timer_runs_out() {
        let mut rand = JavaRandom::new(1);
        let mut w = WeatherState::new(clock(false, 2, false, 50_000));
        w.update(&mut rand);
        assert!(!w.clock.raining && w.clock.rain_time == 1);
        w.update(&mut rand);
        assert!(w.clock.raining, "the timer reaching 0 flips the flag");
        assert!((w.rain_strength - 0.01).abs() < 1e-6);
        for _ in 0..200 {
            w.update(&mut rand);
        }
        assert_eq!(w.rain(), 1.0, "clamped at 1");
        assert!(w.is_raining() && !w.is_thundering());
        // The next rain period was drawn: 12000–23999 ticks.
        assert!(
            (12000 - 200..24000).contains(&w.clock.rain_time),
            "{}",
            w.clock.rain_time
        );
    }

    #[test]
    fn an_expired_timer_is_redrawn_without_flipping() {
        let mut rand = JavaRandom::new(7);
        let mut w = WeatherState::new(clock(false, 0, true, 0));
        w.update(&mut rand);
        assert!(!w.clock.raining && w.clock.thundering);
        assert!((12000..180000).contains(&w.clock.rain_time));
        assert!((3600..15600).contains(&w.clock.thunder_time));
    }

    #[test]
    fn thunder_is_weighted_by_rain() {
        let w = WeatherState {
            rain_strength: 0.5,
            thunder_strength: 1.0,
            ..Default::default()
        };
        assert_eq!(w.thunder(), 0.5);
        assert!(!w.is_thundering());
    }
}
