//! `ModuleNotifications` ("Notifications"): CheatBreaker's messages
//! (`queueNotification`) in boxes that slide in at the top right.

use crate::cb::Notification;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting};

pub const BACKGROUND_COLOR: &str = "Background Color";

/// How long a box takes to slide in or out.
const SLIDE_MS: i64 = 250;
/// At most this many boxes at once; the rest wait.
const MAX_SHOWN: usize = 5;

/// One box on screen.
struct Shown {
    n: Notification,
    since: i64,
}

/// The Notifications mod's state: the boxes showing.
#[derive(Default)]
pub struct Notifications {
    shown: Vec<Shown>,
}

/// How far in a box is, 0 (hidden) to 1, `age` ms after it came.
pub fn slide(age: i64, duration: i64) -> f32 {
    let t = if age < SLIDE_MS {
        age as f32 / SLIDE_MS as f32
    } else if age > duration - SLIDE_MS {
        (duration - age) as f32 / SLIDE_MS as f32
    } else {
        1.0
    };
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// The colour of the bar at a box's left for its kind.
pub fn kind_color(kind: &str) -> u32 {
    match kind {
        "error" => 0xFFE5_3935,
        "success" => 0xFF43_A047,
        "warning" => 0xFFFB_8C00,
        _ => 0xFF1E_88E5,
    }
}

impl ModImpl for Notifications {
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        let now = hud.ctx.now;
        let queue = &mut hud.ctx.cb.notifications;
        while self.shown.len() < MAX_SHOWN && !queue.is_empty() {
            let n = queue.remove(0);
            self.shown.push(Shown { n, since: now });
        }
        self.shown
            .retain(|s| now - s.since < s.n.duration_ms.max(SLIDE_MS * 2));
        if self.shown.is_empty() {
            return;
        }
        let background = m.settings.color(BACKGROUND_COLOR) as u32;
        let font = &hud.ctx.fonts.vanilla;
        let mut y = 4.0;
        for s in &self.shown {
            let lines = font.wrap(&s.n.text, 160);
            let width = lines
                .iter()
                .map(|l| font.string_width(l))
                .max()
                .unwrap_or(0) as f32;
            let (w, h) = (width + 10.0, lines.len() as f32 * 10.0 + 6.0);
            let t = slide(now - s.since, s.n.duration_ms.max(SLIDE_MS * 2));
            let x = hud.sw as f32 - 4.0 - (w + 4.0) * t + 4.0 * (1.0 - t);
            hud.list.rect(x, y, x + w, y + h, background);
            hud.list.rect(x, y, x + 2.0, y + h, kind_color(s.n.kind));
            for (i, line) in lines.iter().enumerate() {
                font.draw_with_shadow(
                    hud.list,
                    line,
                    x + 6.0,
                    y + 4.0 + i as f32 * 10.0,
                    0xFF_FFFF,
                );
            }
            hud.list.set_color(1.0, 1.0, 1.0, 1.0);
            y += (h + 3.0) * t;
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `new ModuleNotifications()`: on, not a HUD element of its own.
pub fn module() -> Module {
    let mut m = Module::new(super::NOTIFICATIONS);
    m.description = "Shows CheatBreaker's notifications at the top right of the screen.";
    m.set_default_state(true);
    m.push(Setting::color(BACKGROUND_COLOR, 0xC010_1010u32 as i32).level(Level::Medium));
    m.imp = Some(Box::new(Notifications::default()));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_slide_in_and_out() {
        assert_eq!(slide(0, 5000), 0.0);
        assert_eq!(slide(SLIDE_MS, 5000), 1.0);
        assert_eq!(slide(2500, 5000), 1.0);
        assert_eq!(slide(5000, 5000), 0.0);
        assert!(slide(SLIDE_MS / 2, 5000) > 0.5);
    }
}
