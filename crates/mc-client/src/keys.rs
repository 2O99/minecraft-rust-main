//! Key bindings (`KeyBinding`, `GameSettings.keyBindings`) with LWJGL 2
//! key codes, `Keyboard.getKeyName`, and the winit → LWJGL mapping.
//!
//! Codes are stored in `options.txt` as `key_<description>:<code>`, the
//! same lines vanilla writes; mouse buttons are `-100 + button`.

use crate::i18n::I18n;
use crate::settings::GameSettings;
use winit::keyboard::KeyCode;

/// `KeyBinding(description, defaultCode, category)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyBinding {
    pub description: &'static str,
    pub default: i32,
    pub category: &'static str,
}

const fn kb(description: &'static str, default: i32, category: &'static str) -> KeyBinding {
    KeyBinding {
        description,
        default,
        category,
    }
}

/// `GameSettings.keyBindings` of the reference client, in registration
/// order: vanilla, OptiFine's zoom, CheatBreaker's
/// (`GlobalSettings`, the voice chat ones are commented out there) and
/// VoxelMap's.
pub const KEY_BINDINGS: [KeyBinding; 39] = [
    kb("key.attack", -100, "key.categories.gameplay"),
    kb("key.use", -99, "key.categories.gameplay"),
    kb("key.forward", 17, "key.categories.movement"),
    kb("key.left", 30, "key.categories.movement"),
    kb("key.back", 31, "key.categories.movement"),
    kb("key.right", 32, "key.categories.movement"),
    kb("key.jump", 57, "key.categories.movement"),
    kb("key.sneak", 42, "key.categories.movement"),
    kb("key.drop", 16, "key.categories.gameplay"),
    kb("key.inventory", 18, "key.categories.inventory"),
    kb("key.chat", 20, "key.categories.multiplayer"),
    kb("key.playerlist", 15, "key.categories.multiplayer"),
    kb("key.pickItem", -98, "key.categories.gameplay"),
    kb("key.command", 53, "key.categories.multiplayer"),
    kb("key.screenshot", 60, "key.categories.misc"),
    kb("key.togglePerspective", 63, "key.categories.misc"),
    kb("key.smoothCamera", 0, "key.categories.misc"),
    kb("key.sprint", 29, "key.categories.gameplay"),
    kb("key.fullscreen", 87, "key.categories.misc"),
    kb("key.hotbar.1", 2, "key.categories.inventory"),
    kb("key.hotbar.2", 3, "key.categories.inventory"),
    kb("key.hotbar.3", 4, "key.categories.inventory"),
    kb("key.hotbar.4", 5, "key.categories.inventory"),
    kb("key.hotbar.5", 6, "key.categories.inventory"),
    kb("key.hotbar.6", 7, "key.categories.inventory"),
    kb("key.hotbar.7", 8, "key.categories.inventory"),
    kb("key.hotbar.8", 9, "key.categories.inventory"),
    kb("key.hotbar.9", 10, "key.categories.inventory"),
    kb("of.key.zoom", 46, "key.categories.misc"),
    kb("Open Menu", 54, "CheatBreaker Client"),
    kb("Drag to look", 56, "CheatBreaker Client"),
    kb("Back look", 0, "CheatBreaker Client"),
    kb("Front look", 0, "CheatBreaker Client"),
    kb("Emote", 48, "CheatBreaker Client"),
    // `MapSettingsManager.keyBindings`, appended by `Map`'s constructor.
    kb("key.minimap.voxelmapmenu", 50, "controls.minimap.title"),
    kb("key.minimap.waypointhotkey", 48, "controls.minimap.title"),
    kb("key.minimap.zoom", 44, "controls.minimap.title"),
    kb("key.minimap.togglefullscreen", 45, "controls.minimap.title"),
    kb("key.minimap.togglemobs", 0, "controls.minimap.title"),
];

impl KeyBinding {
    fn option_key(&self) -> String {
        format!("key_{}", self.description)
    }

    /// `getKeyCode`.
    pub fn code(&self, s: &GameSettings) -> i32 {
        // Read every frame by the HUD: the key built on the stack.
        let mut buf = [0u8; 64];
        let value = match self.option_key_in(&mut buf) {
            Some(key) => s.other.get(key),
            None => s.other.get(&self.option_key()),
        };
        value.and_then(|v| v.parse().ok()).unwrap_or(self.default)
    }

    /// [`option_key`](Self::option_key) written into `buf`, when it fits.
    fn option_key_in<'b>(&self, buf: &'b mut [u8; 64]) -> Option<&'b str> {
        let d = self.description.as_bytes();
        let len = 4 + d.len();
        if len > buf.len() {
            return None;
        }
        buf[..4].copy_from_slice(b"key_");
        buf[4..len].copy_from_slice(d);
        std::str::from_utf8(&buf[..len]).ok()
    }

    /// `setKeyCode` (the caller saves, as `setKeyCodeSave` does).
    /// CheatBreaker refuses anything but a mouse button for attack.
    pub fn set_code(&self, s: &mut GameSettings, code: i32) {
        if self.description == "key.attack" && code != -100 && code != -99 {
            return;
        }
        s.other.insert(self.option_key(), code.to_string());
    }
}

/// `saveOptions` writes every binding; make sure each has a line.
pub fn ensure_defaults(s: &mut GameSettings) {
    for k in &KEY_BINDINGS {
        s.other
            .entry(k.option_key())
            .or_insert_with(|| k.default.to_string());
    }
}

/// The bindings sorted as `GuiKeyBindingList` does (`KeyBinding.compareTo`:
/// translated category, then translated description).
pub fn sorted(i18n: &I18n) -> Vec<KeyBinding> {
    let mut v = KEY_BINDINGS.to_vec();
    v.sort_by(|a, b| {
        i18n.tr(a.category)
            .cmp(&i18n.tr(b.category))
            .then_with(|| i18n.tr(a.description).cmp(&i18n.tr(b.description)))
    });
    v
}

/// `GameSettings.getKeyDisplayString`.
pub fn display_string(code: i32, i18n: &I18n) -> String {
    if code < 0 {
        i18n.format("key.mouseButton", &[&(code + 101)])
    } else {
        key_name(code).unwrap_or("null").to_string()
    }
}

/// `Keyboard.getKeyName` (LWJGL 2): the `KEY_*` constant without prefix.
pub fn key_name(code: i32) -> Option<&'static str> {
    KEY_NAMES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}

const KEY_NAMES: &[(i32, &str)] = &[
    (0, "NONE"),
    (1, "ESCAPE"),
    (2, "1"),
    (3, "2"),
    (4, "3"),
    (5, "4"),
    (6, "5"),
    (7, "6"),
    (8, "7"),
    (9, "8"),
    (10, "9"),
    (11, "0"),
    (12, "MINUS"),
    (13, "EQUALS"),
    (14, "BACK"),
    (15, "TAB"),
    (16, "Q"),
    (17, "W"),
    (18, "E"),
    (19, "R"),
    (20, "T"),
    (21, "Y"),
    (22, "U"),
    (23, "I"),
    (24, "O"),
    (25, "P"),
    (26, "LBRACKET"),
    (27, "RBRACKET"),
    (28, "RETURN"),
    (29, "LCONTROL"),
    (30, "A"),
    (31, "S"),
    (32, "D"),
    (33, "F"),
    (34, "G"),
    (35, "H"),
    (36, "J"),
    (37, "K"),
    (38, "L"),
    (39, "SEMICOLON"),
    (40, "APOSTROPHE"),
    (41, "GRAVE"),
    (42, "LSHIFT"),
    (43, "BACKSLASH"),
    (44, "Z"),
    (45, "X"),
    (46, "C"),
    (47, "V"),
    (48, "B"),
    (49, "N"),
    (50, "M"),
    (51, "COMMA"),
    (52, "PERIOD"),
    (53, "SLASH"),
    (54, "RSHIFT"),
    (55, "MULTIPLY"),
    (56, "LMENU"),
    (57, "SPACE"),
    (58, "CAPITAL"),
    (59, "F1"),
    (60, "F2"),
    (61, "F3"),
    (62, "F4"),
    (63, "F5"),
    (64, "F6"),
    (65, "F7"),
    (66, "F8"),
    (67, "F9"),
    (68, "F10"),
    (69, "NUMLOCK"),
    (70, "SCROLL"),
    (71, "NUMPAD7"),
    (72, "NUMPAD8"),
    (73, "NUMPAD9"),
    (74, "SUBTRACT"),
    (75, "NUMPAD4"),
    (76, "NUMPAD5"),
    (77, "NUMPAD6"),
    (78, "ADD"),
    (79, "NUMPAD1"),
    (80, "NUMPAD2"),
    (81, "NUMPAD3"),
    (82, "NUMPAD0"),
    (83, "DECIMAL"),
    (87, "F11"),
    (88, "F12"),
    (100, "F13"),
    (101, "F14"),
    (102, "F15"),
    (103, "F16"),
    (104, "F17"),
    (105, "F18"),
    (112, "KANA"),
    (113, "F19"),
    (121, "CONVERT"),
    (123, "NOCONVERT"),
    (125, "YEN"),
    (141, "NUMPADEQUALS"),
    (144, "CIRCUMFLEX"),
    (145, "AT"),
    (146, "COLON"),
    (147, "UNDERLINE"),
    (148, "KANJI"),
    (149, "STOP"),
    (150, "AX"),
    (151, "UNLABELED"),
    (156, "NUMPADENTER"),
    (157, "RCONTROL"),
    (167, "SECTION"),
    (179, "NUMPADCOMMA"),
    (181, "DIVIDE"),
    (183, "SYSRQ"),
    (184, "RMENU"),
    (196, "FUNCTION"),
    (197, "PAUSE"),
    (199, "HOME"),
    (200, "UP"),
    (201, "PRIOR"),
    (203, "LEFT"),
    (205, "RIGHT"),
    (207, "END"),
    (208, "DOWN"),
    (209, "NEXT"),
    (210, "INSERT"),
    (211, "DELETE"),
    (218, "CLEAR"),
    (219, "LMETA"),
    (220, "RMETA"),
    (221, "APPS"),
    (222, "POWER"),
    (223, "SLEEP"),
];

/// The LWJGL 2 code of a physical key (`Keyboard.getEventKey`); 0 when
/// LWJGL has no constant for it.
pub fn lwjgl_code(k: KeyCode) -> i32 {
    use KeyCode::*;
    match k {
        Escape => 1,
        Digit1 => 2,
        Digit2 => 3,
        Digit3 => 4,
        Digit4 => 5,
        Digit5 => 6,
        Digit6 => 7,
        Digit7 => 8,
        Digit8 => 9,
        Digit9 => 10,
        Digit0 => 11,
        Minus => 12,
        Equal => 13,
        Backspace => 14,
        Tab => 15,
        KeyQ => 16,
        KeyW => 17,
        KeyE => 18,
        KeyR => 19,
        KeyT => 20,
        KeyY => 21,
        KeyU => 22,
        KeyI => 23,
        KeyO => 24,
        KeyP => 25,
        BracketLeft => 26,
        BracketRight => 27,
        Enter => 28,
        ControlLeft => 29,
        KeyA => 30,
        KeyS => 31,
        KeyD => 32,
        KeyF => 33,
        KeyG => 34,
        KeyH => 35,
        KeyJ => 36,
        KeyK => 37,
        KeyL => 38,
        Semicolon => 39,
        Quote => 40,
        Backquote => 41,
        ShiftLeft => 42,
        Backslash => 43,
        KeyZ => 44,
        KeyX => 45,
        KeyC => 46,
        KeyV => 47,
        KeyB => 48,
        KeyN => 49,
        KeyM => 50,
        Comma => 51,
        Period => 52,
        Slash => 53,
        ShiftRight => 54,
        NumpadMultiply => 55,
        AltLeft => 56,
        Space => 57,
        CapsLock => 58,
        F1 => 59,
        F2 => 60,
        F3 => 61,
        F4 => 62,
        F5 => 63,
        F6 => 64,
        F7 => 65,
        F8 => 66,
        F9 => 67,
        F10 => 68,
        NumLock => 69,
        ScrollLock => 70,
        Numpad7 => 71,
        Numpad8 => 72,
        Numpad9 => 73,
        NumpadSubtract => 74,
        Numpad4 => 75,
        Numpad5 => 76,
        Numpad6 => 77,
        NumpadAdd => 78,
        Numpad1 => 79,
        Numpad2 => 80,
        Numpad3 => 81,
        Numpad0 => 82,
        NumpadDecimal => 83,
        F11 => 87,
        F12 => 88,
        F13 => 100,
        F14 => 101,
        F15 => 102,
        F16 => 103,
        F17 => 104,
        F18 => 105,
        KanaMode => 112,
        F19 => 113,
        Convert => 121,
        NonConvert => 123,
        IntlYen => 125,
        NumpadEqual => 141,
        NumpadEnter => 156,
        ControlRight => 157,
        NumpadComma => 179,
        NumpadDivide => 181,
        PrintScreen => 183,
        AltRight => 184,
        Pause => 197,
        Home => 199,
        ArrowUp => 200,
        PageUp => 201,
        ArrowLeft => 203,
        ArrowRight => 205,
        End => 207,
        ArrowDown => 208,
        PageDown => 209,
        Insert => 210,
        Delete => 211,
        SuperLeft => 219,
        SuperRight => 220,
        ContextMenu => 221,
        Power => 222,
        Sleep => 223,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn codes_names_and_storage() {
        assert_eq!(lwjgl_code(KeyCode::KeyW), 17);
        assert_eq!(key_name(lwjgl_code(KeyCode::Space)), Some("SPACE"));
        assert_eq!(key_name(lwjgl_code(KeyCode::ShiftLeft)), Some("LSHIFT"));
        let mut m = HashMap::new();
        crate::i18n::parse_lang("key.mouseButton=Button %1$s\n", &mut m);
        let i = I18n::from_map(m);
        assert_eq!(display_string(-100, &i), "Button 1");
        assert_eq!(display_string(57, &i), "SPACE");
        let mut s = GameSettings::default();
        let jump = KEY_BINDINGS[6];
        assert_eq!(jump.code(&s), 57);
        jump.set_code(&mut s, 45);
        assert_eq!(
            GameSettings::parse(&s.to_text())
                .other
                .get("key_key.jump")
                .map(String::as_str),
            Some("45")
        );
        assert_eq!(jump.code(&s), 45);
        let attack = KEY_BINDINGS[0];
        attack.set_code(&mut s, 30);
        assert_eq!(attack.code(&s), -100, "CB keeps attack on a mouse button");
        attack.set_code(&mut s, -99);
        assert_eq!(attack.code(&s), -99);
    }

    #[test]
    fn sorted_by_category_then_description() {
        let s = sorted(&I18n::from_map(HashMap::new()));
        assert_eq!(
            s[0].category, "CheatBreaker Client",
            "untranslated keys sort by their text"
        );
        assert!(s.windows(2).all(|w| w[0].category <= w[1].category));
    }
}
