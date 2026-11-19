//! `LanguageManager` / `I18n`: `lang/<code>.lang` translation tables and the
//! language list from `pack.mcmeta`.

use crate::assets::Assets;
use std::collections::HashMap;

/// A language from `pack.mcmeta` (`Language`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    pub code: String,
    pub name: String,
    pub region: String,
    pub bidirectional: bool,
}

impl Language {
    /// `Language.toString`: "English (US)".
    pub fn display(&self) -> String {
        format!("{} ({})", self.name, self.region)
    }
}

/// The languages known to the resources, sorted by code (`TreeMap`), with
/// `en_US` always present.
pub fn languages(assets: &Assets) -> Vec<Language> {
    let mut out: Vec<Language> = Vec::new();
    if let Ok(bytes) = assets.read("pack.mcmeta")
        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(map) = json.get("language").and_then(|l| l.as_object())
    {
        for (code, v) in map {
            out.push(Language {
                code: code.clone(),
                name: v
                    .get("name")
                    .and_then(|x| x.as_str())
                    .unwrap_or(code)
                    .to_string(),
                region: v
                    .get("region")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                bidirectional: v
                    .get("bidirectional")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false),
            });
        }
    }
    if !out.iter().any(|l| l.code == "en_US") {
        out.push(Language {
            code: "en_US".into(),
            name: "English".into(),
            region: "US".into(),
            bidirectional: false,
        });
    }
    out.sort_by(|a, b| a.code.cmp(&b.code));
    out
}

/// `Locale`: the merged translation table.
#[derive(Debug, Clone, Default)]
pub struct I18n {
    map: HashMap<String, String>,
    pub code: String,
    /// `Locale.isUnicode`: more than 10% of the text is outside Latin-1.
    pub unicode: bool,
}

/// Parse a `.lang` file (`key=value`, `#` comments), as
/// `Locale.loadLocaleData` does: numeric conversions become `%s`.
pub fn parse_lang(text: &str, into: &mut HashMap<String, String>) {
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            into.insert(k.to_string(), numeric_specs_to_strings(v));
        }
    }
}

/// `Locale`'s `%(\d+\$)?[\d\.]*[df]` → `%$1s`: `%d`, `%.2f` and `%2$d`
/// take their arguments as text, which is how chat components carry
/// numbers ("Teleported %s to %.2f,%.2f,%.2f").
fn numeric_specs_to_strings(v: &str) -> String {
    let b = v.as_bytes();
    // `[\d\.]*[df]` from `from`: the end of the match.
    let tail = |from: usize| -> Option<usize> {
        let mut k = from;
        while k < b.len() && (b[k].is_ascii_digit() || b[k] == b'.') {
            k += 1;
        }
        (k < b.len() && (b[k] == b'd' || b[k] == b'f')).then_some(k + 1)
    };
    let mut out = String::with_capacity(v.len());
    let (mut last, mut i) = (0, 0);
    while i < b.len() {
        if b[i] != b'%' {
            i += 1;
            continue;
        }
        let mut d = i + 1;
        while d < b.len() && b[d].is_ascii_digit() {
            d += 1;
        }
        // The `(\d+\$)` group first, then the match without it.
        let with_group = (d > i + 1 && d < b.len() && b[d] == b'$')
            .then(|| tail(d + 1))
            .flatten()
            .map(|end| (end, &v[i + 1..=d]));
        match with_group.or_else(|| tail(i + 1).map(|end| (end, ""))) {
            Some((end, group)) => {
                out.push_str(&v[last..i]);
                out.push('%');
                out.push_str(group);
                out.push('s');
                last = end;
                i = end;
            }
            None => i += 1,
        }
    }
    out.push_str(&v[last..]);
    out
}

impl I18n {
    /// `Locale.loadLocaleDataFiles`: `en_US` first, then `code` on top.
    pub fn load(assets: &Assets, code: &str) -> Self {
        let mut map = HashMap::new();
        // OptiFine's `Lang` table (`of.*` keys) lives beside the vanilla one.
        for c in ["en_US", code] {
            if let Ok(bytes) = assets.read(&format!("minecraft/optifine/lang/{c}.lang")) {
                parse_lang(&String::from_utf8_lossy(&bytes), &mut map);
            }
            if c == code {
                break;
            }
        }
        for c in ["en_US", code] {
            let res = format!("minecraft/lang/{c}.lang");
            match assets.read(&res) {
                Ok(bytes) => parse_lang(&String::from_utf8_lossy(&bytes), &mut map),
                Err(e) => {
                    if c == code {
                        tracing::warn!("language {c}: {e}");
                    }
                }
            }
            if c == code {
                break;
            }
        }
        let unicode = check_unicode(&map);
        I18n {
            map,
            code: code.to_string(),
            unicode,
        }
    }

    pub fn from_map(map: HashMap<String, String>) -> Self {
        let unicode = check_unicode(&map);
        I18n {
            map,
            code: "en_US".into(),
            unicode,
        }
    }

    /// `I18n.format(key)`: the translation run through `String.format`
    /// (so `%%` becomes `%`), or the key itself.
    pub fn tr(&self, key: &str) -> String {
        self.format(key, &[])
    }

    /// `I18n.format(key, args...)` with `String.format` semantics for
    /// `%s`, `%d`, `%n$s` and `%%`.
    pub fn format(&self, key: &str, args: &[&dyn std::fmt::Display]) -> String {
        match self.map.get(key) {
            Some(fmt) => java_format(fmt, args).unwrap_or_else(|| format!("Format error: {fmt}")),
            None => key.to_string(),
        }
    }

    /// The raw translation template (`%s` unexpanded), for chat
    /// components that substitute their own arguments.
    pub fn template(&self, key: &str) -> Option<String> {
        self.map.get(key).cloned()
    }

    pub fn has(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }
}

/// `StatCollector`, which item names and descriptions go through.
impl mc_item::Translate for I18n {
    fn tr(&self, key: &str) -> String {
        I18n::tr(self, key)
    }

    fn tr_format(&self, key: &str, args: &[&str]) -> String {
        let args: Vec<&dyn std::fmt::Display> =
            args.iter().map(|a| a as &dyn std::fmt::Display).collect();
        self.format(key, &args)
    }
}

/// `Locale.checkUnicode`, counting UTF-16 units as Java does.
fn check_unicode(map: &HashMap<String, String>) -> bool {
    let (mut wide, mut total) = (0usize, 0usize);
    for v in map.values() {
        for u in v.encode_utf16() {
            total += 1;
            if u >= 256 {
                wide += 1;
            }
        }
    }
    total > 0 && wide as f32 / total as f32 > 0.1
}

/// A subset of `java.lang.String.format`: `%s`, `%d`, `%f`-free strings,
/// positional `%1$s`, and `%%`.
pub fn java_format(fmt: &str, args: &[&dyn std::fmt::Display]) -> Option<String> {
    let mut out = String::new();
    let mut chars = fmt.chars().peekable();
    let mut next = 0usize;
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(&d) = chars.peek() {
            spec.push(d);
            chars.next();
            if d.is_ascii_alphabetic() || d == '%' {
                break;
            }
        }
        let conv = spec.chars().last()?;
        match conv {
            '%' => out.push('%'),
            'n' => out.push('\n'),
            's' | 'S' | 'd' => {
                let body = &spec[..spec.len() - 1];
                let idx = match body.split_once('$') {
                    Some((n, _)) => n.parse::<usize>().ok()?.checked_sub(1)?,
                    None => {
                        next += 1;
                        next - 1
                    }
                };
                let v = args.get(idx)?.to_string();
                out.push_str(&if conv == 'S' { v.to_uppercase() } else { v });
            }
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_format_subset() {
        assert_eq!(java_format("%s (%s)", &[&"a", &1]).unwrap(), "a (1)");
        assert_eq!(java_format("%2$s %1$s", &[&"a", &"b"]).unwrap(), "b a");
        assert_eq!(java_format("100%%", &[]).unwrap(), "100%");
        assert_eq!(java_format("%d chunks", &[&5]).unwrap(), "5 chunks");
        assert!(java_format("%s", &[]).is_none());
    }

    #[test]
    fn lang_parsing_and_fallback() {
        let mut m = HashMap::new();
        parse_lang(
            "# comment\nmenu.quit=Quit Game\r\nselectWorld.world=World\nbad\n",
            &mut m,
        );
        let i = I18n::from_map(m);
        assert_eq!(i.tr("menu.quit"), "Quit Game");
        assert_eq!(i.tr("missing.key"), "missing.key");
        assert!(!i.unicode);
        let mut m = HashMap::new();
        parse_lang("w=not 100%% accurate\nbad=%s\n", &mut m);
        let i = I18n::from_map(m);
        assert_eq!(i.tr("w"), "not 100% accurate");
        assert_eq!(i.tr("bad"), "Format error: %s");
        let mut m = HashMap::new();
        parse_lang("a=\u{65e5}\u{672c}\u{8a9e}\nb=ok\n", &mut m);
        assert!(I18n::from_map(m).unicode);
    }

    #[test]
    fn numeric_conversions_load_as_strings() {
        let f = numeric_specs_to_strings;
        assert_eq!(
            f("Teleported %s to %.2f,%.2f,%.2f"),
            "Teleported %s to %s,%s,%s"
        );
        assert_eq!(f("%d of %2$d and %5d"), "%s of %2$s and %s");
        assert_eq!(f("%1$s, 100%% and %"), "%1$s, 100%% and %");
        assert_eq!(f("%1$x %1.5f"), "%1$x %s");
        let mut m = HashMap::new();
        parse_lang("k=%s at %.1f\n", &mut m);
        assert_eq!(m["k"], "%s at %s");
    }

    #[test]
    fn loads_english_from_the_assets() {
        let Some(a) = Assets::discover() else { return };
        let i = I18n::load(&a, "en_US");
        assert_eq!(i.tr("menu.singleplayer"), "Singleplayer");
        assert_eq!(i.tr("options.title"), "Options");
        let langs = languages(&a);
        assert!(langs.iter().any(|l| l.code == "en_US"));
    }
}
