//! `ModuleAutoText` ("Auto Text"): chat lines or commands sent with a key.

use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting};

/// How many lines the mod has.
pub const SLOTS: usize = 6;

/// `"Message N"` and `"Message N Key"`.
pub fn names(i: usize) -> (String, String) {
    (
        format!("Message {}", i + 1),
        format!("Message {} Key", i + 1),
    )
}

/// The Auto Text mod's state: the lines its keys asked for, waiting for
/// the game to send them.
#[derive(Default)]
pub struct AutoText {
    pub pending: Vec<String>,
}

impl ModImpl for AutoText {
    fn key(&mut self, m: &mut Module, key: i32) {
        if key == 0 {
            return;
        }
        for i in 0..SLOTS {
            let (msg, bind) = names(i);
            let s = &m.settings;
            if s.get(&bind).int() == key && !s.get(&bind).has_mouse_bind {
                let line = s.str(&msg).trim().to_string();
                if !line.is_empty() {
                    self.pending.push(line);
                }
            }
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The lines the Auto Text keys asked for since the last call.
pub fn take(cb: &mut crate::cb::Cb) -> Vec<String> {
    cb.modules
        .iter_mut()
        .find(|m| m.name == super::AUTO_TEXT && m.enabled)
        .and_then(|m| m.imp_mut::<AutoText>())
        .map(|a| std::mem::take(&mut a.pending))
        .unwrap_or_default()
}

/// `new ModuleAutoText()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::AUTO_TEXT);
    m.description = "Send a chat message or command with a keybind.";
    m.set_default_state(false);
    let defaults = ["/gg", "", "", "", "", ""];
    for (i, d) in defaults.iter().enumerate() {
        let (msg, bind) = names(i);
        m.push(Setting::label(&format!("Message {}", i + 1)).level(Level::Simple));
        m.push(
            Setting::new(&msg, *d)
                .desc("The chat message or command to send.")
                .level(Level::Simple),
        );
        m.push(
            Setting::keybind(&bind)
                .desc("The key that sends it.")
                .level(Level::Simple),
        );
    }
    m.imp = Some(Box::new(AutoText::default()));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_queue_their_lines() {
        let mut m = module();
        m.enabled = true;
        let (msg, bind) = names(1);
        m.settings.get_mut(&msg).value = " /spawn ".into();
        m.settings.get_mut(&bind).value = 35.into();
        m.with_imp(|imp, m| {
            imp.key(m, 35);
            imp.key(m, 36);
            imp.key(m, 0);
        });
        let a = m.imp_mut::<AutoText>().unwrap();
        assert_eq!(a.pending, ["/spawn"]);
    }
}
