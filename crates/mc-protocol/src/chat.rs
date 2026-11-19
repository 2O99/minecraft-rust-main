//! `IChatComponent`: the JSON chat format of 1.7.10 (`ChatComponentText`,
//! `ChatComponentTranslation`, `ChatStyle`) and `getFormattedText`, which
//! flattens a component into a `§`-coded string for the font renderer.
//!
//! Click and hover events are read as `ChatStyle.Serializer` reads them
//! (only the actions allowed in chat); what they do lives with the chat
//! GUI.

use serde_json::Value;

/// `EnumChatFormatting`, by `getFriendlyName` → format code character.
pub const FORMATTING: [(&str, char); 22] = [
    ("black", '0'),
    ("dark_blue", '1'),
    ("dark_green", '2'),
    ("dark_aqua", '3'),
    ("dark_red", '4'),
    ("dark_purple", '5'),
    ("gold", '6'),
    ("gray", '7'),
    ("dark_gray", '8'),
    ("blue", '9'),
    ("green", 'a'),
    ("aqua", 'b'),
    ("red", 'c'),
    ("light_purple", 'd'),
    ("yellow", 'e'),
    ("white", 'f'),
    ("obfuscated", 'k'),
    ("bold", 'l'),
    ("strikethrough", 'm'),
    ("underline", 'n'),
    ("italic", 'o'),
    ("reset", 'r'),
];

/// `EnumChatFormatting.getValueByName`.
pub fn formatting_code(name: &str) -> Option<char> {
    let n = name.to_ascii_lowercase();
    FORMATTING.iter().find(|(k, _)| *k == n).map(|(_, c)| *c)
}

/// `ClickEvent.Action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickAction {
    OpenUrl,
    OpenFile,
    RunCommand,
    TwitchUserInfo,
    SuggestCommand,
    /// CheatBreaker's: the screenshot message's "[Upload]".
    UploadScreenshot,
    /// CheatBreaker's: the screenshot message's "[Copy]".
    CopyScreenshot,
}

impl ClickAction {
    /// Each action's canonical name and `allowedInChat`.
    const ALL: [(ClickAction, &'static str, bool); 7] = [
        (ClickAction::OpenUrl, "open_url", true),
        (ClickAction::OpenFile, "open_file", false),
        (ClickAction::RunCommand, "run_command", true),
        (ClickAction::TwitchUserInfo, "twitch_user_info", false),
        (ClickAction::SuggestCommand, "suggest_command", true),
        (ClickAction::UploadScreenshot, "upload_screenshot", false),
        (ClickAction::CopyScreenshot, "copy_screenshot", false),
    ];

    /// `getValueByCanonicalName`.
    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, n, _)| *n == name)
            .map(|(a, _, _)| *a)
    }

    /// `getCanonicalName`.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(a, _, _)| *a == self)
            .map_or("", |(_, n, _)| n)
    }

    /// `shouldAllowInChat`: whether a message's JSON may carry it; the
    /// others only come from the client's own messages.
    pub fn allowed_in_chat(self) -> bool {
        Self::ALL.iter().any(|(a, _, ok)| *a == self && *ok)
    }
}

/// `ClickEvent`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClickEvent {
    pub action: ClickAction,
    pub value: String,
}

/// `HoverEvent.Action`; every one is allowed in chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverAction {
    ShowText,
    ShowAchievement,
    ShowItem,
}

impl HoverAction {
    /// `getValueByCanonicalName`.
    pub fn by_name(name: &str) -> Option<Self> {
        match name {
            "show_text" => Some(HoverAction::ShowText),
            "show_achievement" => Some(HoverAction::ShowAchievement),
            "show_item" => Some(HoverAction::ShowItem),
            _ => None,
        }
    }
}

/// `HoverEvent`: its value is a component (the text, the item's NBT, the
/// statistic's id).
#[derive(Debug, Clone, PartialEq)]
pub struct HoverEvent {
    pub action: HoverAction,
    pub value: Box<Component>,
}

/// `ChatStyle`; `None` inherits from the parent style.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Style {
    pub color: Option<char>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underlined: Option<bool>,
    pub strikethrough: Option<bool>,
    pub obfuscated: Option<bool>,
    pub click: Option<ClickEvent>,
    pub hover: Option<HoverEvent>,
}

impl Style {
    /// `isEmpty`.
    pub fn is_empty(&self) -> bool {
        *self == Style::default()
    }

    /// The style with every unset field taken from `parent`.
    pub fn resolve(&self, parent: &Style) -> Style {
        Style {
            color: self.color.or(parent.color),
            bold: self.bold.or(parent.bold),
            italic: self.italic.or(parent.italic),
            underlined: self.underlined.or(parent.underlined),
            strikethrough: self.strikethrough.or(parent.strikethrough),
            obfuscated: self.obfuscated.or(parent.obfuscated),
            click: self.click.clone().or_else(|| parent.click.clone()),
            hover: self.hover.clone().or_else(|| parent.hover.clone()),
        }
    }

    /// `getFormattingCode` of a resolved style.
    pub fn formatting_code(&self) -> String {
        let mut s = String::new();
        if let Some(c) = self.color {
            s.push('\u{a7}');
            s.push(c);
        }
        for (on, c) in [
            (self.bold, 'l'),
            (self.italic, 'o'),
            (self.underlined, 'n'),
            (self.obfuscated, 'k'),
            (self.strikethrough, 'm'),
        ] {
            if on == Some(true) {
                s.push('\u{a7}');
                s.push(c);
            }
        }
        s
    }

    /// `ChatStyle.Serializer.deserialize`. A click event needs an action
    /// allowed in chat and a value; a hover event's value is read as a
    /// component, and one that is not makes the whole message fail.
    fn from_json(o: &serde_json::Map<String, Value>) -> Result<Style, ChatParseError> {
        let flag = |k: &str| o.get(k).and_then(Value::as_bool);
        let action =
            |e: &serde_json::Map<String, Value>| e.get("action").and_then(primitive_string);
        let click = o
            .get("clickEvent")
            .and_then(Value::as_object)
            .and_then(|e| {
                let action = ClickAction::by_name(&action(e)?)?;
                let value = e.get("value").and_then(primitive_string)?;
                action
                    .allowed_in_chat()
                    .then_some(ClickEvent { action, value })
            });
        let hover = match o.get("hoverEvent").and_then(Value::as_object) {
            Some(e) => {
                let value = match e.get("value") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(Component::from_json(v)?),
                };
                let action = action(e).and_then(|a| HoverAction::by_name(&a));
                action.zip(value).map(|(action, value)| HoverEvent {
                    action,
                    value: Box::new(value),
                })
            }
            None => None,
        };
        Ok(Style {
            color: o
                .get("color")
                .and_then(Value::as_str)
                .and_then(formatting_code),
            bold: flag("bold"),
            italic: flag("italic"),
            underlined: flag("underlined"),
            strikethrough: flag("strikethrough"),
            obfuscated: flag("obfuscated"),
            click,
            hover,
        })
    }
}

/// `JsonPrimitive.getAsString`: `None` for anything but a string, a number
/// or a boolean.
fn primitive_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The content of a component.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// `ChatComponentText`.
    Text(String),
    /// `ChatComponentTranslation`.
    Translate { key: String, with: Vec<Component> },
}

/// `IChatComponent`.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub content: Content,
    pub style: Style,
    /// `getSiblings`, which inherit this component's style.
    pub extra: Vec<Component>,
}

/// Why JSON could not be read as a component (`JsonParseException`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("don't know how to turn {0} into a component")]
pub struct ChatParseError(pub String);

impl Component {
    pub fn text(s: impl Into<String>) -> Self {
        Component {
            content: Content::Text(s.into()),
            style: Style::default(),
            extra: Vec::new(),
        }
    }

    /// `new ChatComponentTranslation(key, args)`.
    pub fn translate(key: impl Into<String>, with: Vec<Component>) -> Self {
        Component {
            content: Content::Translate {
                key: key.into(),
                with,
            },
            style: Style::default(),
            extra: Vec::new(),
        }
    }

    /// `IChatComponent.Serializer.func_150699_a`.
    pub fn from_json_str(s: &str) -> Result<Component, ChatParseError> {
        let v: Value = serde_json::from_str(s).map_err(|e| ChatParseError(e.to_string()))?;
        Self::from_json(&v)
    }

    /// `IChatComponent.Serializer.deserialize`.
    pub fn from_json(v: &Value) -> Result<Component, ChatParseError> {
        match v {
            Value::String(s) => Ok(Component::text(s.clone())),
            Value::Number(n) => Ok(Component::text(n.to_string())),
            Value::Bool(b) => Ok(Component::text(b.to_string())),
            Value::Array(items) => {
                let mut it = items.iter();
                let mut first =
                    Component::from_json(it.next().ok_or_else(|| ChatParseError(v.to_string()))?)?;
                for e in it {
                    first.extra.push(Component::from_json(e)?);
                }
                Ok(first)
            }
            Value::Object(o) => {
                let content = if let Some(t) = o.get("text") {
                    Content::Text(json_string(t))
                } else if let Some(k) = o.get("translate") {
                    let with = match o.get("with").and_then(Value::as_array) {
                        Some(a) => a
                            .iter()
                            .map(Component::from_json)
                            .collect::<Result<_, _>>()?,
                        None => Vec::new(),
                    };
                    Content::Translate {
                        key: json_string(k),
                        with,
                    }
                } else {
                    return Err(ChatParseError(v.to_string()));
                };
                let mut extra = Vec::new();
                if let Some(e) = o.get("extra") {
                    let a = e.as_array().filter(|a| !a.is_empty()).ok_or_else(|| {
                        ChatParseError("Unexpected empty array of components".into())
                    })?;
                    for x in a {
                        extra.push(Component::from_json(x)?);
                    }
                }
                Ok(Component {
                    content,
                    style: Style::from_json(o)?,
                    extra,
                })
            }
            Value::Null => Err(ChatParseError(v.to_string())),
        }
    }

    /// `getFormattedText`. `translate` looks a key up in the current
    /// language (`StatCollector.translateToLocal`); `None` keeps the key.
    pub fn formatted_text(&self, translate: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::new();
        self.walk(&Style::default(), translate, &mut |style, text| {
            out.push_str(&style.formatting_code());
            out.push_str(text);
            out.push_str("\u{a7}r");
        });
        out
    }

    /// `getUnformattedText`: the plain text of every part.
    pub fn unformatted_text(&self, translate: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::new();
        self.walk(&Style::default(), translate, &mut |_, text| {
            out.push_str(text)
        });
        out
    }

    /// The parts `Lists.newArrayList(component)` iterates over, each as
    /// `getChatStyle().getFormattingCode()` and
    /// `getUnformattedTextForChat()` (what `GuiNewChat` wraps piece by
    /// piece).
    pub fn parts(&self, translate: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String)> {
        let mut out = Vec::new();
        self.walk(&Style::default(), translate, &mut |style, text| {
            out.push((style.formatting_code(), text.to_string()))
        });
        out
    }

    /// The same parts, each with its whole resolved style
    /// (`ChatStyle.createDeepCopy`), its click and hover events included.
    pub fn styled_parts(&self, translate: &dyn Fn(&str) -> Option<String>) -> Vec<(Style, String)> {
        let mut out = Vec::new();
        self.walk(&Style::default(), translate, &mut |style, text| {
            out.push((style.clone(), text.to_string()))
        });
        out
    }

    /// Visit the parts in iterator order (`ChatComponentStyle.iterator`),
    /// each with its resolved style.
    fn walk(
        &self,
        parent: &Style,
        translate: &dyn Fn(&str) -> Option<String>,
        f: &mut dyn FnMut(&Style, &str),
    ) {
        let style = self.style.resolve(parent);
        match &self.content {
            Content::Text(t) => f(&style, t),
            // A translation iterates over its children (the pieces of the
            // formatted string) instead of itself.
            Content::Translate { key, with } => {
                let fmt = translate(key).unwrap_or_else(|| key.clone());
                let pieces =
                    split_format(&fmt, with.len()).or_else(|| split_format(key, with.len()));
                match pieces {
                    Some(pieces) => {
                        for p in pieces {
                            match p {
                                Piece::Literal(s) => f(&style, &s),
                                Piece::Arg(i) => with[i].walk(&style, translate, f),
                            }
                        }
                    }
                    None => f(&style, key),
                }
            }
        }
        for e in &self.extra {
            e.walk(&style, translate, f);
        }
    }
}

fn json_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

enum Piece {
    Literal(String),
    Arg(usize),
}

/// `ChatComponentTranslation.initializeFromFormat`: split on
/// `%(?:(\d+)\$)?([A-Za-z%]|$)`; only `%s` and `%%` are supported.
fn split_format(fmt: &str, args: usize) -> Option<Vec<Piece>> {
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut next = 0usize;
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            lit.push(chars[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let mut digits = String::new();
        while j < chars.len() && chars[j].is_ascii_digit() {
            digits.push(chars[j]);
            j += 1;
        }
        let explicit = if !digits.is_empty() && j < chars.len() && chars[j] == '$' {
            j += 1;
            Some(digits.parse::<usize>().ok()?)
        } else {
            j = i + 1;
            None
        };
        let conv = chars
            .get(j)
            .copied()
            .filter(|c| c.is_ascii_alphabetic() || *c == '%');
        match conv {
            Some('%') => lit.push('%'),
            Some('s') => {
                if !lit.is_empty() {
                    out.push(Piece::Literal(std::mem::take(&mut lit)));
                }
                let idx = match explicit {
                    Some(n) => n.checked_sub(1)?,
                    None => {
                        next += 1;
                        next - 1
                    }
                };
                if idx >= args {
                    return None;
                }
                out.push(Piece::Arg(idx));
            }
            // `%` at the end, or an unsupported conversion.
            _ => return None,
        }
        i = j + 1;
    }
    if !lit.is_empty() {
        out.push(Piece::Literal(lit));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn plain_and_array_components() {
        assert_eq!(
            Component::from_json_str("\"A Minecraft Server\"")
                .unwrap()
                .formatted_text(&none),
            "A Minecraft Server\u{a7}r"
        );
        let c = Component::from_json_str(r#"["a", {"text":"b","color":"red"}]"#).unwrap();
        assert_eq!(c.formatted_text(&none), "a\u{a7}r\u{a7}cb\u{a7}r");
        assert_eq!(c.unformatted_text(&none), "ab");
    }

    #[test]
    fn styles_inherit_into_siblings() {
        let c = Component::from_json_str(
            r#"{"text":"Hi ","color":"gold","bold":true,"extra":[{"text":"there","italic":true},{"text":"!"}]}"#,
        )
        .unwrap();
        assert_eq!(
            c.formatted_text(&none),
            "\u{a7}6\u{a7}lHi \u{a7}r\u{a7}6\u{a7}l\u{a7}othere\u{a7}r\u{a7}6\u{a7}l!\u{a7}r"
        );
    }

    #[test]
    fn translations_substitute_arguments() {
        let tr = |k: &str| (k == "chat.type.text").then(|| "<%s> %s".to_string());
        let c = Component::from_json_str(
            r#"{"translate":"chat.type.text","with":["Steve",{"text":"hello","color":"green"}]}"#,
        )
        .unwrap();
        assert_eq!(c.unformatted_text(&tr), "<Steve> hello");
        assert_eq!(
            c.formatted_text(&tr),
            "<\u{a7}rSteve\u{a7}r> \u{a7}r\u{a7}ahello\u{a7}r"
        );
        let missing = Component::from_json_str(r#"{"translate":"x.y","with":["a"]}"#).unwrap();
        assert_eq!(missing.unformatted_text(&none), "x.y");
        let positional = Component::from_json_str(r#"{"translate":"k","with":["a","b"]}"#).unwrap();
        let tr2 = |_: &str| Some("%2$s-%1$s 100%%".to_string());
        assert_eq!(positional.unformatted_text(&tr2), "b-a 100%");
    }

    #[test]
    fn only_events_allowed_in_chat_are_read() {
        let c = Component::from_json_str(
            r#"{"text":"a","clickEvent":{"action":"run_command","value":"/spawn"},
                "hoverEvent":{"action":"show_text","value":{"text":"Go","color":"green"}},
                "extra":[{"text":"b","clickEvent":{"action":"open_file","value":"C:/x"}},
                         {"text":"c","clickEvent":{"action":"suggest_command","value":7}},
                         {"text":"d","clickEvent":{"action":"run_command"}},
                         {"text":"e","hoverEvent":{"action":"show_nothing","value":"x"}}]}"#,
        )
        .unwrap();
        assert_eq!(
            c.style.click,
            Some(ClickEvent {
                action: ClickAction::RunCommand,
                value: "/spawn".into()
            })
        );
        let hover = c.style.hover.clone().unwrap();
        assert_eq!(hover.action, HoverAction::ShowText);
        assert_eq!(hover.value.formatted_text(&none), "\u{a7}aGo\u{a7}r");
        // open_file is the client's own and is dropped; it inherits the
        // parent's instead.
        let parts = c.styled_parts(&none);
        assert_eq!(c.extra[0].style.click, None);
        assert_eq!(
            parts[1].0.click, parts[0].0.click,
            "inherited from the parent"
        );
        // A value may be any primitive; an event without a value, or an
        // unknown action, is dropped.
        assert_eq!(
            c.extra[1].style.click,
            Some(ClickEvent {
                action: ClickAction::SuggestCommand,
                value: "7".into()
            })
        );
        assert_eq!(c.extra[2].style.click, None);
        assert_eq!(c.extra[3].style.hover, None);
        assert_eq!(
            ClickAction::by_name("copy_screenshot"),
            Some(ClickAction::CopyScreenshot)
        );
        assert!(!ClickAction::CopyScreenshot.allowed_in_chat());
        assert_eq!(ClickAction::OpenUrl.name(), "open_url");
        // A hover value that is no component fails the message.
        assert!(
            Component::from_json_str(
                r#"{"text":"a","hoverEvent":{"action":"show_text","value":{}}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_bad_json() {
        assert!(Component::from_json_str("{}").is_err());
        assert!(Component::from_json_str(r#"{"text":"a","extra":[]}"#).is_err());
        assert!(Component::from_json_str("null").is_err());
    }
}
