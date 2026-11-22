//! `ModuleNickHider` ("Nick Hider"): your name, wherever text draws it,
//! replaced with another.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const NICK: &str = "Nick";

/// `(real name, shown name)` while the mod is on and both are set.
pub fn replacement(m: Option<&Module>, username: &str) -> Option<(String, String)> {
    let m = m.filter(|m| m.enabled)?;
    let nick = m.settings.str(NICK).trim();
    (!username.is_empty() && !nick.is_empty() && nick != username)
        .then(|| (username.to_string(), nick.replace('&', "§")))
}

/// `new ModuleNickHider()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::NICK_HIDER);
    m.description = "Hides your name in chat, the tab list, nametags and the HUD.";
    m.set_default_state(false);
    m.push(
        Setting::new(NICK, "You")
            .desc("The name shown in place of yours (& colour codes allowed).")
            .level(Level::Simple),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_while_on() {
        let mut m = module();
        assert_eq!(replacement(Some(&m), "Steve"), None);
        m.enabled = true;
        assert_eq!(
            replacement(Some(&m), "Steve"),
            Some(("Steve".into(), "You".into()))
        );
        assert_eq!(replacement(Some(&m), ""), None);
        m.settings.get_mut(NICK).value = "&cHidden".into();
        assert_eq!(
            replacement(Some(&m), "Steve").unwrap().1,
            "§cHidden".to_string()
        );
    }
}
