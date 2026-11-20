//! `AbstractSimpleHudModule`: the mods that show one value with a label,
//! and optionally a background, a border and an icon (FPS, CPS, Clock, ...).
//!
//! Each of those mods is a [`Kind`]: its own settings, value, label and
//! icon. [`module`] builds the settings every simple mod shares around the
//! kind's (`getExtraSettings`, `getExtraFormatSettings`,
//! `getExtraColorSettings`) in the Java order, and [`SimpleHud`] draws them
//! (`onPreviewDraw`, `onGuiDraw`, `render`).
//!
//! Java code that throws inside an event handler (a pack name the "Remove
//! prefixes" code cannot cut, a `$` in a value given to `replaceAll`, ...)
//! is a [`Threw`]: the mod draws nothing that frame.

use super::draw_outline;
use crate::cb::TickCtx;
use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::{Hud, HudInfo};
use crate::cb::module::{EXCLUDE_OPTIONS, ModImpl, Module};
use crate::cb::setting::{CondCtx, Level, Setting, Settings};
use crate::player::PlayerState;
use mc_render::{DrawList, TextureId, VanillaFont};
use std::any::Any;

pub const SHOW_BACKGROUND: &str = "Show Background";
pub const STATIC_BACKGROUND_WIDTH: &str = "Static Background Width";
pub const TEXT_OVERFLOW: &str = "Text Overflow";
pub const SHOW_BORDER: &str = "Show Border";
pub const PADDING: &str = "Background Width Padding";
pub const BACKGROUND_WIDTH: &str = "Background Width";
pub const BACKGROUND_HEIGHT: &str = "Background Height";
pub const BORDER_THICKNESS: &str = "Border Thickness";
pub const SHOW_WHILE_TYPING: &str = "Show While Typing";
pub const ALWAYS_CENTER: &str = "Always Center";
pub const SHOW_ICON: &str = "Show icon";
pub const HIDE_VALUE: &str = "Hide when value is";
pub const HIDDEN_VALUE: &str = "Hidden value(s)";
pub const TEXT_SHADOW_BACKGROUND: &str = "Text Shadow (Background)";
pub const TEXT_SHADOW_NO_BACKGROUND: &str = "Text Shadow (No background)";
pub const FORMAT_BACKGROUND: &str = "Format (Background)";
pub const FORMAT_NO_BACKGROUND: &str = "Format (No Background)";
pub const TEXT_COLOR: &str = "Text Color";
pub const BACKGROUND_COLOR: &str = "Background Color";
pub const BORDER_COLOR: &str = "Border Color";

/// `SimpleHudModSize`: the "Background Height" and "Background Width"
/// sliders.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub min_height: f32,
    pub def_height: f32,
    pub max_height: f32,
    pub min_width: f32,
    pub def_width: f32,
    pub max_width: f32,
}

impl Size {
    pub const fn new(
        min_height: f32,
        def_height: f32,
        max_height: f32,
        min_width: f32,
        def_width: f32,
        max_width: f32,
    ) -> Size {
        Size {
            min_height,
            def_height,
            max_height,
            min_width,
            def_width,
            max_width,
        }
    }
}

/// `backgroundDimensionValues()`'s default.
pub const DEFAULT_SIZE: Size = Size::new(10.0, 13.0, 24.0, 40.0, 56.0, 80.0);

/// `SimpleHudModExclusionRange`: the "Hidden value(s)" slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exclusion {
    pub min: i32,
    pub def: i32,
    pub max: i32,
}

/// `exclusionRange()`'s default.
pub const DEFAULT_EXCLUSION: Exclusion = Exclusion {
    min: 0,
    def: 0,
    max: 30,
};

/// A Java exception leaving the event handler: the mod draws nothing that
/// frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Threw;

/// What a Java method gives back, or [`Threw`].
pub type Java<T> = Result<T, Threw>;

/// `getIconTexture`: what a mod binds for its icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Icon {
    /// A resource (`minecraft/textures/misc/unknown_server.png`).
    Resource(String),
    /// A texture the game made from an image (`DynamicTexture`), by its
    /// location (`servers/<ip>/icon`). One that was never made is loaded
    /// as a resource, which fails to the missing texture.
    Dynamic(String),
}

/// What the simple mods read from the game while drawing.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub info: &'a HudInfo,
    /// `mc.thePlayer`.
    pub player: Option<&'a PlayerState>,
    /// `System.currentTimeMillis`.
    pub now: i64,
    /// `keyBindForward.getKeyCode()` / `keyBindBack.getKeyCode()`.
    pub forward_code: i32,
    pub back_code: i32,
}

impl<'a> View<'a> {
    pub fn of(hud: &Hud<'_, 'a, '_>) -> View<'a> {
        let code = |desc: &str| {
            crate::keys::KEY_BINDINGS
                .iter()
                .find(|k| k.description == desc)
                .map_or(0, |k| k.code(hud.ctx.settings))
        };
        View {
            info: hud.info,
            player: hud.player,
            now: hud.ctx.now,
            forward_code: code("key.forward"),
            back_code: code("key.back"),
        }
    }
}

/// What a kind's [`Kind::after_render`] draws with.
pub struct Rendered<'a, 'v> {
    pub settings: &'a Settings,
    pub view: &'a View<'v>,
    pub list: &'a mut DrawList,
    pub font: &'a VanillaFont,
    /// `this.width` once `render` set the dimensions.
    pub width: f32,
    /// The value `render` was given.
    pub value: &'a str,
}

/// One simple mod: the methods `AbstractSimpleHudModule`'s subclasses
/// override.
pub trait Kind: 'static {
    /// `getExtraSettings`: after "Hidden value(s)".
    fn extra_settings(&self, _m: &mut Module) {}
    /// `getExtraFormatSettings`: after the text shadows.
    fn extra_format_settings(&self, _m: &mut Module) {}
    /// `getExtraColorSettings`: after "Text Color".
    fn extra_color_settings(&self, _m: &mut Module) {}
    /// `backgroundDimensionValues`.
    fn size(&self) -> Size {
        DEFAULT_SIZE
    }
    /// `exclusionRange`.
    fn exclusion(&self) -> Exclusion {
        DEFAULT_EXCLUSION
    }
    /// `getDefaultFormatString`.
    fn default_format(&self) -> &'static str {
        "%VALUE% %LABEL%"
    }
    /// `isBracketsEnabledByDefault`.
    fn brackets(&self) -> bool {
        true
    }
    /// Work that needs the screen (textures) before the value is read.
    fn prepare(&mut self, _s: &Settings, _hud: &mut Hud<'_, '_, '_>) {}
    /// `getValueString`: `None` hides the mod (and shows the preview in
    /// the editor).
    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>>;
    /// `getLabelString`.
    fn label(&mut self, s: &Settings, v: &View<'_>) -> Java<String>;
    /// `getPreviewString`.
    fn preview_string(&mut self, _s: &Settings, _v: &View<'_>) -> String {
        String::new()
    }
    /// `getWaitingMessage`.
    fn waiting_message(&mut self, _s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
        Ok(None)
    }
    /// `getIconTexture`.
    fn icon(&mut self, _s: &Settings, _v: &View<'_>) -> Option<Icon> {
        None
    }
    /// `getColor`.
    fn color(&mut self, s: &Settings, _v: &View<'_>) -> i32 {
        s.color(TEXT_COLOR)
    }
    /// What an override of `render` draws after `super.render`.
    fn after_render(&mut self, _r: &mut Rendered<'_, '_>) {}
    /// The mod's own `TickEvent` handler.
    fn tick(&mut self, _s: &Settings, _cx: &mut TickCtx<'_>) {}
    /// The mod's own `ClickEvent` handler.
    fn click(&mut self, _s: &Settings, _button: i32, _now: i64) {}
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

/// `AbstractSimpleHudModule`'s state and its event handlers.
pub struct SimpleHud {
    pub kind: Box<dyn Kind>,
    /// `iconTexture`: the icon the last `render` asked for (none before
    /// the first).
    pub icon_texture: Option<Icon>,
}

impl SimpleHud {
    /// The kind, downcast.
    pub fn kind<T: 'static>(&self) -> Option<&T> {
        self.kind.as_any().downcast_ref::<T>()
    }

    pub fn kind_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.kind.as_any_mut().downcast_mut::<T>()
    }
}

/// The kind of a simple mod, downcast (for conditions and tests).
pub fn kind_of<T: 'static>(m: &Module) -> Option<&T> {
    m.imp_ref::<SimpleHud>()?.kind::<T>()
}

fn bg(c: &CondCtx<'_>) -> bool {
    c.own.bool(SHOW_BACKGROUND)
}

fn bg_or_center(c: &CondCtx<'_>) -> bool {
    c.own.bool(SHOW_BACKGROUND) || c.own.bool(ALWAYS_CENTER)
}

/// `iconTexture != null`.
fn has_icon(c: &CondCtx<'_>) -> bool {
    c.module
        .and_then(|m| m.imp_ref::<SimpleHud>())
        .is_some_and(|h| h.icon_texture.is_some())
}

fn named(c: &CondCtx<'_>, name: &str) -> bool {
    c.module.is_some_and(|m| m.name == name)
}

/// "Text Color" hides while Ping's "Dynamic Color Range" or Saturation's
/// "Color Based on Amount" colours the text.
fn text_color_shown(c: &CondCtx<'_>) -> bool {
    let on = |setting: &str| c.own.find(setting).is_some_and(|s| s.bool());
    !(named(c, "Ping") && on("Dynamic Color Range"))
        && !(named(c, "Saturation") && on("Color Based on Amount"))
}

/// `AbstractSimpleHudModule(name, previewString, previewScale,
/// showBackground, alwaysCenter)`.
pub fn module(
    name: &'static str,
    preview: &str,
    preview_scale: f32,
    show_background: bool,
    always_center: bool,
    kind: impl Kind,
) -> Module {
    let mut m = Module::new(name);
    m.set_default_anchor(GuiAnchor::RightTop);
    m.set_default_translations(0.0, 0.0);
    m.set_default_state(false);
    let size = kind.size();
    let ex = kind.exclusion();

    m.push(Setting::label("Background Options").level(Level::Simple));
    m.push(
        Setting::new(SHOW_BACKGROUND, show_background)
            .desc("Draw a background.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(STATIC_BACKGROUND_WIDTH, true)
            .desc(
                "§2Enabled:§r Background width is set by a slider.\n\
                 §4Disabled:§r Background width is set by the text size.",
            )
            .level(Level::Medium)
            .cond(bg_or_center),
    );
    m.push(
        Setting::choice(
            TEXT_OVERFLOW,
            "Extend Width",
            &["Extend Width", "Scale Text", "Do Nothing"],
        )
        .desc(
            "What the mod will do if the text overflows from the background\
             \n§bExtend Width:§r Increases the background width.\
             \n§bScale Text:§r Scales the text down.\
             \n§bDo Nothing:§r Does no action.",
        )
        .cond(|c| bg_or_center(c) && c.own.bool(STATIC_BACKGROUND_WIDTH))
        .level(Level::Advanced),
    );
    m.push(
        Setting::new(SHOW_BORDER, false)
            .desc("Draw a border around the background.")
            .cond(bg)
            .level(Level::Simple),
    );
    // "Extend Background" is no choice of "Text Overflow": the padding only
    // shows without a static width.
    m.push(
        Setting::new(PADDING, 6.0f32)
            .desc("Change how spaced the background width is from the text.")
            .range(0.0f32, 10.0f32)
            .unit("px")
            .cond(|c| {
                bg_or_center(c)
                    && (!c.own.bool(STATIC_BACKGROUND_WIDTH)
                        || c.own.str(TEXT_OVERFLOW) == "Extend Background")
            })
            .level(Level::Medium),
    );
    m.push(
        Setting::new(BACKGROUND_WIDTH, size.def_width)
            .desc("Change the width of the background.")
            .range(size.min_width, size.max_width)
            .unit("px")
            .level(Level::Medium)
            .cond(|c| bg_or_center(c) && c.own.bool(STATIC_BACKGROUND_WIDTH)),
    );
    m.push(
        Setting::new(BACKGROUND_HEIGHT, size.def_height)
            .desc("Change the height of the background.")
            .range(size.min_height, size.max_height)
            .unit("px")
            .level(Level::Medium)
            .cond(bg_or_center),
    );
    m.push(
        Setting::new(BORDER_THICKNESS, 1.0f32)
            .desc("Change the thickness of the border.")
            .range(0.25f32, 3.0f32)
            .unit("px")
            .level(Level::Medium)
            .cond(|c| bg(c) && c.own.bool(SHOW_BORDER)),
    );

    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::new(SHOW_WHILE_TYPING, true)
            .desc("Show the mod when opening chat.")
            .level(Level::Advanced),
    );
    m.push(
        Setting::new(ALWAYS_CENTER, always_center)
            .desc("Force the text to be centered in the mod's placement.")
            .cond(|c| !bg(c))
            .level(Level::Medium),
    );
    m.push(
        Setting::new(SHOW_ICON, true)
            .desc("Show an icon corresponding to the mod.")
            .level(Level::Simple)
            .cond(has_icon),
    );
    m.push(
        Setting::choice(HIDE_VALUE, "OFF", &EXCLUDE_OPTIONS)
            .level(Level::Medium)
            .cond(|c| !has_icon(c) && !named(c, "Clock")),
    );
    m.push(
        Setting::new(HIDDEN_VALUE, ex.def)
            .range(ex.min, ex.max)
            .level(Level::Medium)
            .cond(|c| c.own.str(HIDE_VALUE) != "OFF" && !has_icon(c) && !named(c, "Clock")),
    );
    kind.extra_settings(&mut m);

    m.push(Setting::label("Format Options").level(Level::Medium));
    m.push(
        Setting::new(TEXT_SHADOW_BACKGROUND, false)
            .desc("Add a text shadow when the background is enabled.")
            .cond(bg)
            .level(Level::Simple),
    );
    m.push(
        Setting::new(TEXT_SHADOW_NO_BACKGROUND, true)
            .desc("Add a text shadow when the background is disabled.")
            .cond(|c| !bg(c))
            .level(Level::Simple),
    );
    kind.extra_format_settings(&mut m);
    let format = kind.default_format();
    m.push(
        Setting::new(FORMAT_BACKGROUND, format)
            .cond(bg)
            .level(Level::Advanced),
    );
    let no_background = if kind.brackets() {
        format!("[{format}]")
    } else {
        format.to_string()
    };
    m.push(
        Setting::new(FORMAT_NO_BACKGROUND, no_background)
            .cond(|c| !bg(c))
            .level(Level::Advanced),
    );

    m.push(Setting::label("Color Options").level(Level::Simple));
    m.push(
        Setting::color(TEXT_COLOR, -1)
            .desc("Sets the color for the text.")
            .level(Level::Simple)
            .cond(text_color_shown),
    );
    kind.extra_color_settings(&mut m);
    m.push(
        Setting::color(BACKGROUND_COLOR, 1862270976)
            .desc("Sets the color for the background.")
            .level(Level::Simple)
            .cond(bg),
    );
    m.push(
        Setting::color(BORDER_COLOR, -1627389952)
            .desc("Sets the color for the border.")
            .level(Level::Simple)
            .cond(|c| bg(c) && c.own.bool(SHOW_BORDER)),
    );
    m.set_preview_label(preview, preview_scale);
    m.imp = Some(Box::new(SimpleHud {
        kind: Box::new(kind),
        icon_texture: None,
    }));
    m
}

/// `AbstractSimpleHudModule(name)`: no background, always centred, the
/// name as the preview.
pub fn module_named(name: &'static str, kind: impl Kind) -> Module {
    module(name, name, 1.5, false, true, kind)
}

/// `AbstractSimpleHudModule(name, previewString)`: with a background.
pub fn module_with_preview(name: &'static str, preview: &str, kind: impl Kind) -> Module {
    module(name, preview, 1.5, true, false, kind)
}

/// `excludeArrayOptions(hideValue, real, hiddenValue.getIntegerValue())`.
pub fn excluded(s: &Settings, real: i32) -> bool {
    Module::exclude_array_options(s.str(HIDE_VALUE), real, s.int(HIDDEN_VALUE) as f32)
}

/// How far apart the lines of a text with line breaks are drawn.
const LINE_HEIGHT: f32 = 10.0;

/// The settings `render` reads, copied out so the module can change.
#[derive(Debug, Clone)]
struct Look {
    background: bool,
    border: bool,
    border_thickness: f32,
    static_width: bool,
    overflow: String,
    padding: f32,
    width: f32,
    height: f32,
    always_center: bool,
    show_icon: bool,
    shadow_background: bool,
    shadow_no_background: bool,
    background_color: i32,
    border_color: i32,
}

impl Look {
    fn of(s: &Settings) -> Look {
        Look {
            background: s.bool(SHOW_BACKGROUND),
            border: s.bool(SHOW_BORDER),
            border_thickness: s.float(BORDER_THICKNESS),
            static_width: s.bool(STATIC_BACKGROUND_WIDTH),
            overflow: s.str(TEXT_OVERFLOW).to_string(),
            padding: s.float(PADDING),
            width: s.float(BACKGROUND_WIDTH),
            height: s.float(BACKGROUND_HEIGHT),
            always_center: s.bool(ALWAYS_CENTER),
            show_icon: s.bool(SHOW_ICON),
            shadow_background: s.bool(TEXT_SHADOW_BACKGROUND),
            shadow_no_background: s.bool(TEXT_SHADOW_NO_BACKGROUND),
            background_color: s.color(BACKGROUND_COLOR),
            border_color: s.color(BORDER_COLOR),
        }
    }
}

/// Where `render` puts the background and the text.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    /// The background (`setDimensions`).
    width: f32,
    height: f32,
    /// `glScalef` before the text, when "Scale Text" shrinks it.
    shrink: Option<f32>,
    /// The text, in the units after `shrink`.
    x: f32,
    y: f32,
    /// `glScalef` after the text: only when the text is wider than the
    /// whole background (so a shrink is not always undone).
    after: Option<f32>,
}

/// `render`'s sizes for a text `text_width` wide, or `None` when there is
/// no background, icon or centring and the text is drawn bare.
fn layout(look: &Look, text_width: i32, show_icon: bool) -> Option<Layout> {
    let width = text_width as f32;
    let height = look.height;
    let extra_x = if show_icon { height } else { 0.0 };
    let mut bg_width = if !look.static_width {
        width + look.padding + extra_x
    } else {
        look.width
    };
    if look.overflow == "Extend Width" && look.static_width {
        bg_width = look.width.max(width + look.padding + extra_x);
    }
    if !(look.background || show_icon || look.always_center) {
        return None;
    }
    let room = bg_width - look.padding - extra_x;
    let mut scale = 1.0f32;
    let mut shrink = None;
    if width > room && look.overflow == "Scale Text" {
        shrink = Some(room / width);
        scale = width / room;
    }
    Some(Layout {
        width: bg_width,
        height,
        shrink,
        x: bg_width / 2.0 * scale - (text_width / 2) as f32 + extra_x * scale / 2.0 + 0.6,
        y: height / 2.0 * scale - 3.49,
        after: (width > bg_width).then_some(scale),
    })
}

impl SimpleHud {
    /// `render(value)`'s text: the waiting message, the value in its
    /// format, or the bare value without a label.
    pub fn counter(
        &mut self,
        s: &Settings,
        v: &View<'_>,
        value: &str,
        show_icon: bool,
    ) -> Java<String> {
        let label = self.kind.label(s, v)?;
        if let Some(w) = self.kind.waiting_message(s, v)?
            && self.kind.value(s, v)?.is_some()
        {
            return Ok(w);
        }
        if label.is_empty() {
            return Ok(value.to_string());
        }
        let format = if !show_icon && !s.bool(SHOW_BACKGROUND) {
            s.str(FORMAT_NO_BACKGROUND)
        } else {
            s.str(FORMAT_BACKGROUND)
        };
        replace_all(&replace_all(format, "%LABEL%", &label)?, "%VALUE%", value)
    }

    /// `render(value)`: the background, border and icon, then the text,
    /// centred in the background (or bare without one).
    fn render(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>, v: &View<'_>, value: &str) {
        let look = Look::of(&m.settings);
        let show_icon = look.show_icon && self.icon_texture.is_some();
        let Ok(counter) = self.counter(&m.settings, v, value, show_icon) else {
            return;
        };
        self.icon_texture = self.kind.icon(&m.settings, v);
        let icon = match (&self.icon_texture, show_icon) {
            (Some(icon), true) => Some(bind_icon(hud, icon)),
            _ => None,
        };
        let color = self.kind.color(&m.settings, v) as u32;
        let fonts = hud.ctx.fonts;
        let font = &fonts.vanilla;
        let l = &mut *hud.list;
        // A text with line breaks (Coordinates in its vertical list) draws
        // a line under another, as wide as the widest, the background
        // growing a line's height for each.
        let lines: Vec<&str> = counter.split('\n').collect();
        let extra_h = (lines.len() - 1) as f32 * LINE_HEIGHT;
        let text_width = lines
            .iter()
            .map(|line| font.string_width(line))
            .max()
            .unwrap_or(0);
        if let Some(mut lay) = layout(&look, text_width, show_icon) {
            lay.height += extra_h;
            m.set_dimensions(lay.width, lay.height);
            if look.background {
                l.rect(
                    0.0,
                    0.0,
                    lay.width,
                    lay.height,
                    look.background_color as u32,
                );
                if look.border {
                    let t = look.border_thickness;
                    draw_outline(
                        l,
                        -t,
                        -t,
                        lay.width + t,
                        lay.height + t,
                        t,
                        look.border_color as u32,
                    );
                }
            }
            if let Some(texture) = icon {
                // glColor3f(1, 1, 1); renderEIcon(icon, bHeight / 2, 0, 0)
                l.set_color(1.0, 1.0, 1.0, 1.0);
                l.bind(texture);
                l.textured(0.0, 0.0, lay.height, lay.height, 0.0, 0.0, 1.0, 1.0);
                l.bind(TextureId::WHITE);
            }
            if let Some(s) = lay.shrink {
                l.scale(s, s, 1.0);
            }
            let shadow = if look.background {
                look.shadow_background
            } else {
                look.shadow_no_background
            };
            for (i, line) in lines.iter().enumerate() {
                let y = lay.y + i as f32 * LINE_HEIGHT;
                font.draw_to(l, line, lay.x, y, color, shadow);
            }
            if let Some(s) = lay.after {
                l.scale(s, s, 1.0);
            }
        } else {
            let mut w = 0;
            for (i, line) in lines.iter().enumerate() {
                let y = i as f32 * LINE_HEIGHT;
                w = w.max(font.draw_to(l, line, 0.0, y, color, look.shadow_no_background));
            }
            m.set_dimensions(w as f32, 9.0 + extra_h);
        }
        let width = m.width;
        self.kind.after_render(&mut Rendered {
            settings: &m.settings,
            view: v,
            list: l,
            font,
            width,
            value,
        });
    }

    /// The scaled and translated `render` of one value.
    fn draw_value(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>, v: &View<'_>, value: &str) {
        hud.list.push();
        let color = hud.list.color();
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
        self.render(m, hud, v, value);
        let [r, g, b, a] = color;
        hud.list.set_color(r, g, b, a);
        hud.list.pop();
    }
}

/// `bindTexture` of an icon.
fn bind_icon(hud: &mut Hud<'_, '_, '_>, icon: &Icon) -> TextureId {
    match icon {
        Icon::Resource(path) => hud.ctx.texture(path),
        Icon::Dynamic(location) => match hud.ctx.textures.dynamic(location) {
            Some(t) => t,
            // TextureManager.bindTexture of a location nothing was loaded
            // at: a SimpleTexture that fails to load.
            None => hud.ctx.texture(&format!("minecraft/{location}")),
        },
    }
}

impl ModImpl for SimpleHud {
    fn tick(&mut self, m: &mut Module, cx: &mut TickCtx<'_>) {
        self.kind.tick(&m.settings, cx);
    }

    fn click(&mut self, m: &mut Module, button: i32, now_ms: i64) {
        self.kind.click(&m.settings, button, now_ms);
    }

    /// `onPreviewDraw`: the preview string, while the mod has no value.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud {
            return;
        }
        self.kind.prepare(&m.settings, hud);
        let v = View::of(hud);
        if !matches!(self.kind.value(&m.settings, &v), Ok(None)) {
            return;
        }
        let preview = self.kind.preview_string(&m.settings, &v);
        self.draw_value(m, hud, &v, &preview);
    }

    /// `onGuiDraw`: the value, unless the chat hides it or the mod is
    /// hidden from the HUD.
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        self.kind.prepare(&m.settings, hud);
        let v = View::of(hud);
        let Ok(Some(value)) = self.kind.value(&m.settings, &v) else {
            return;
        };
        if hud.info.chat_open && !m.settings.bool(SHOW_WHILE_TYPING) {
            return;
        }
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        self.draw_value(m, hud, &v, &value);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

// --- Java's string and number formatting ------------------------------------

/// `hay.replaceAll(pat, rep)` for a `pat` without regex metacharacters. In
/// `rep`, `\x` stands for `x` and `$0` for the match; another `$` group
/// reference, or a `\` at the end, throws (only once something matched).
pub fn replace_all(hay: &str, pat: &str, rep: &str) -> Java<String> {
    if pat.is_empty() || !hay.contains(pat) {
        return Ok(hay.to_string());
    }
    let mut expanded = String::with_capacity(rep.len());
    let mut chars = rep.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => expanded.push(chars.next().ok_or(Threw)?),
            '$' => match chars.next() {
                // The only group is the match itself; "$00" is still it.
                Some('0') => {
                    while chars.peek() == Some(&'0') {
                        chars.next();
                    }
                    expanded.push_str(pat);
                }
                _ => return Err(Threw),
            },
            c => expanded.push(c),
        }
    }
    Ok(hay.replace(pat, &expanded))
}

/// `String.split(",")`: trailing empty strings are dropped (so `","`
/// gives none), and a string without a comma is itself.
pub fn split_comma(s: &str) -> Vec<String> {
    let mut parts: Vec<String> = s.split(',').map(str::to_string).collect();
    if parts.len() > 1 {
        while parts.last().is_some_and(|p| p.is_empty()) {
            parts.pop();
        }
    }
    parts
}

/// `String.trim`: no characters up to U+0020 at either end.
pub fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// A non-negative decimal: its integer digits (no leading zeros, none for
/// zero) and fraction digits (no trailing zeros).
#[derive(Debug, Clone, PartialEq)]
struct Decimal {
    int: Vec<u8>,
    frac: Vec<u8>,
}

impl Decimal {
    /// The digits of `Double.toString`: the shortest decimal that reads
    /// back as `v`.
    fn shortest(v: f64) -> Decimal {
        Decimal::parse(&format!("{}", v.abs()))
    }

    /// The exact value of `v`.
    fn exact(v: f64) -> Decimal {
        Decimal::parse(&format!("{:.1100}", v.abs()))
    }

    fn parse(s: &str) -> Decimal {
        let (i, f) = s.split_once('.').unwrap_or((s, ""));
        let int = i
            .bytes()
            .map(|b| b - b'0')
            .skip_while(|&d| d == 0)
            .collect();
        let mut frac: Vec<u8> = f.bytes().map(|b| b - b'0').collect();
        while frac.last() == Some(&0) {
            frac.pop();
        }
        Decimal { int, frac }
    }

    /// Keep `n` fraction digits, one more in the last of them when `up`.
    fn round(&mut self, n: usize, up: bool) {
        self.frac.resize(n, 0);
        if up {
            let mut carry = true;
            for d in self.frac.iter_mut().rev() {
                if *d == 9 {
                    *d = 0;
                } else {
                    *d += 1;
                    carry = false;
                    break;
                }
            }
            if carry {
                let mut i = self.int.len();
                loop {
                    if i == 0 {
                        self.int.insert(0, 1);
                        break;
                    }
                    i -= 1;
                    if self.int[i] == 9 {
                        self.int[i] = 0;
                    } else {
                        self.int[i] += 1;
                        break;
                    }
                }
            }
        }
        while self.frac.last() == Some(&0) {
            self.frac.pop();
        }
    }

    fn digits(d: &[u8]) -> String {
        d.iter().map(|&d| (b'0' + d) as char).collect()
    }
}

/// `String.format("%." + n + "f", v)`: `Double.toString`'s digits rounded
/// half up to `n` places, or padded with zeros.
pub fn format_fixed(v: f64, n: usize) -> String {
    let mut d = Decimal::shortest(v);
    if d.frac.len() > n {
        let up = d.frac[n] >= 5;
        d.round(n, up);
    }
    let mut out = String::new();
    if v.is_sign_negative() {
        out.push('-');
    }
    if d.int.is_empty() {
        out.push('0');
    } else {
        out.push_str(&Decimal::digits(&d.int));
    }
    if n > 0 {
        out.push('.');
        let mut frac = d.frac.clone();
        frac.resize(n, 0);
        out.push_str(&Decimal::digits(&frac));
    }
    out
}

/// What `DecimalFormat.applyPattern` makes of a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pattern {
    pub min_int: usize,
    pub min_frac: usize,
    pub max_frac: usize,
    /// `decimalSeparatorAlwaysShown`.
    pub always_point: bool,
}

impl Pattern {
    /// `"#." + "#" × n`, read as `"0." + "#" × n` (a pattern without a `0`
    /// gets one before the point), the point always shown when `n` is 0.
    pub const fn hashes(n: usize) -> Pattern {
        Pattern {
            min_int: 1,
            min_frac: 0,
            max_frac: n,
            always_point: n == 0,
        }
    }

    /// `"#.00"`: no integer digit needed (`.50`).
    pub const HASH_POINT_00: Pattern = Pattern {
        min_int: 0,
        min_frac: 2,
        max_frac: 2,
        always_point: false,
    };
}

/// `new DecimalFormat(pattern).format(v)` with `.` for the point. The
/// rounding is half even on the exact value, past the digits
/// `Double.toString` keeps.
pub fn decimal_format(v: f64, p: Pattern) -> String {
    let max = p.max_frac;
    let shortest = Decimal::shortest(v);
    let d = if shortest.frac.len() <= max {
        shortest
    } else {
        let mut e = Decimal::exact(v);
        let next = e.frac[max];
        let rest = e.frac[max + 1..].iter().any(|&x| x != 0);
        let odd = if max > 0 {
            e.frac[max - 1] % 2 == 1
        } else {
            e.int.last().is_some_and(|&x| x % 2 == 1)
        };
        let up = next > 5 || (next == 5 && (rest || odd));
        e.round(max, up);
        e
    };
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    for _ in d.int.len()..p.min_int {
        out.push('0');
    }
    out.push_str(&Decimal::digits(&d.int));
    let fraction = p.min_frac > 0 || !d.frac.is_empty();
    if !fraction && d.int.is_empty() && p.min_int == 0 {
        out.push('0');
    }
    if fraction || p.always_point {
        out.push('.');
    }
    let mut frac = d.frac.clone();
    if frac.len() < p.min_frac {
        frac.resize(p.min_frac, 0);
    }
    out.push_str(&Decimal::digits(&frac));
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};

    /// A kind with a fixed value, for the framework's tests.
    pub struct Fixed(pub Option<&'static str>, pub &'static str);

    impl Kind for Fixed {
        fn value(&mut self, _s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
            Ok(self.0.map(str::to_string))
        }
        fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
            Ok(self.1.to_string())
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    pub fn view(info: &HudInfo) -> View<'_> {
        View {
            info,
            player: None,
            now: 0,
            forward_code: 17,
            back_code: 31,
        }
    }

    /// The names after the five every mod has.
    pub fn names(m: &Module) -> Vec<&str> {
        m.settings.iter().skip(5).map(|s| s.name.as_str()).collect()
    }

    /// The base settings in order, with `extra`, `format` and `color`
    /// where the kind's go.
    pub fn base_names<'a>(
        extra: &[&'a str],
        format: &[&'a str],
        color: &[&'a str],
    ) -> Vec<&'a str> {
        let mut v = vec![
            "label",
            SHOW_BACKGROUND,
            STATIC_BACKGROUND_WIDTH,
            TEXT_OVERFLOW,
            SHOW_BORDER,
            PADDING,
            BACKGROUND_WIDTH,
            BACKGROUND_HEIGHT,
            BORDER_THICKNESS,
            "label",
            SHOW_WHILE_TYPING,
            ALWAYS_CENTER,
            SHOW_ICON,
            HIDE_VALUE,
            HIDDEN_VALUE,
        ];
        v.extend_from_slice(extra);
        v.extend_from_slice(&["label", TEXT_SHADOW_BACKGROUND, TEXT_SHADOW_NO_BACKGROUND]);
        v.extend_from_slice(format);
        v.extend_from_slice(&[FORMAT_BACKGROUND, FORMAT_NO_BACKGROUND, "label", TEXT_COLOR]);
        v.extend_from_slice(color);
        v.extend_from_slice(&[BACKGROUND_COLOR, BORDER_COLOR]);
        v
    }

    #[test]
    fn base_settings_match_the_java_constructor() {
        let m = module_with_preview("Test", "[1 X]", Fixed(Some("1"), "X"));
        assert_eq!(names(&m), base_names(&[], &[], &[]));
        let s = &m.settings;
        assert_eq!(m.anchor, Some(GuiAnchor::RightTop));
        assert_eq!((m.x_translation, m.y_translation), (0.0, 0.0));
        assert!(!m.enabled);
        assert!(m.not_render_hud);
        assert_eq!(
            m.preview,
            crate::cb::module::Preview::Label {
                text: "[1 X]".into(),
                size: 1.5
            }
        );
        assert!(s.bool(SHOW_BACKGROUND));
        assert!(!s.bool(ALWAYS_CENTER));
        assert!(s.bool(STATIC_BACKGROUND_WIDTH));
        assert_eq!(s.str(TEXT_OVERFLOW), "Extend Width");
        assert_eq!(
            s.get(TEXT_OVERFLOW).accepted,
            ["Extend Width", "Scale Text", "Do Nothing"]
        );
        assert_eq!(s.get(PADDING).value, Value::Float(6.0));
        assert_eq!(
            (s.get(PADDING).min_f(), s.get(PADDING).max_f()),
            (Some(0.0), Some(10.0))
        );
        assert_eq!(s.get(PADDING).unit, "px");
        assert_eq!(s.get(BACKGROUND_WIDTH).value, Value::Float(56.0));
        assert_eq!(
            (
                s.get(BACKGROUND_WIDTH).min_f(),
                s.get(BACKGROUND_WIDTH).max_f()
            ),
            (Some(40.0), Some(80.0))
        );
        assert_eq!(s.get(BACKGROUND_HEIGHT).value, Value::Float(13.0));
        assert_eq!(
            (
                s.get(BACKGROUND_HEIGHT).min_f(),
                s.get(BACKGROUND_HEIGHT).max_f()
            ),
            (Some(10.0), Some(24.0))
        );
        assert_eq!(s.get(BORDER_THICKNESS).value, Value::Float(1.0));
        assert_eq!(
            (
                s.get(BORDER_THICKNESS).min_f(),
                s.get(BORDER_THICKNESS).max_f()
            ),
            (Some(0.25), Some(3.0))
        );
        assert_eq!(s.get(HIDE_VALUE).accepted, EXCLUDE_OPTIONS);
        assert_eq!(s.get(HIDDEN_VALUE).value, Value::Int(0));
        assert_eq!(s.get(HIDDEN_VALUE).max, Some(Value::Int(30)));
        assert_eq!(s.str(FORMAT_BACKGROUND), "%VALUE% %LABEL%");
        assert_eq!(s.str(FORMAT_NO_BACKGROUND), "[%VALUE% %LABEL%]");
        assert_eq!(s.get(TEXT_COLOR).value, Value::Int(-1));
        assert_eq!(s.get(BACKGROUND_COLOR).value, Value::Int(1862270976));
        assert_eq!(s.get(BORDER_COLOR).value, Value::Int(-1627389952));
        let levels: Vec<Option<Level>> = s.iter().skip(5).map(|s| s.level).collect();
        use Level::*;
        assert_eq!(
            levels,
            [
                Some(Simple),
                Some(Simple),
                Some(Medium),
                Some(Advanced),
                Some(Simple),
                Some(Medium),
                Some(Medium),
                Some(Medium),
                Some(Medium),
                Some(Simple),
                Some(Advanced),
                Some(Medium),
                Some(Simple),
                Some(Medium),
                Some(Medium),
                Some(Medium),
                Some(Simple),
                Some(Simple),
                Some(Advanced),
                Some(Advanced),
                Some(Simple),
                Some(Simple),
                Some(Simple),
                Some(Simple),
            ]
        );
        // AbstractSimpleHudModule(name): no background, centred.
        let m = module_named("Saturation", Fixed(None, ""));
        assert!(!m.settings.bool(SHOW_BACKGROUND));
        assert!(m.settings.bool(ALWAYS_CENTER));
        assert_eq!(
            m.preview,
            crate::cb::module::Preview::Label {
                text: "Saturation".into(),
                size: 1.5
            }
        );
    }

    #[test]
    fn base_conditions_follow_the_java_lambdas() {
        let dir = std::env::temp_dir().join("cb-simple-conditions");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module_with_preview("Test", "", Fixed(Some("1"), "X"))];
        let shown = |cb: &Cb, name: &str| {
            let s = cb.modules[0].settings.get(name).clone();
            cb.condition_met(Owner::Module(0), &s)
        };
        let set = |cb: &mut Cb, name: &str, v: Value| {
            cb.modules[0].settings.get_mut(name).value = v;
        };
        // Background on, static width on.
        assert!(shown(&cb, TEXT_OVERFLOW));
        assert!(!shown(&cb, PADDING));
        assert!(shown(&cb, BACKGROUND_WIDTH));
        assert!(!shown(&cb, BORDER_THICKNESS));
        assert!(!shown(&cb, ALWAYS_CENTER));
        assert!(shown(&cb, TEXT_SHADOW_BACKGROUND));
        assert!(!shown(&cb, TEXT_SHADOW_NO_BACKGROUND));
        assert!(shown(&cb, FORMAT_BACKGROUND));
        assert!(!shown(&cb, FORMAT_NO_BACKGROUND));
        // No icon has been drawn: the exclusion shows, the icon toggle not.
        assert!(!shown(&cb, SHOW_ICON));
        assert!(shown(&cb, HIDE_VALUE));
        assert!(!shown(&cb, HIDDEN_VALUE));
        set(&mut cb, HIDE_VALUE, "Above".into());
        assert!(shown(&cb, HIDDEN_VALUE));
        set(&mut cb, STATIC_BACKGROUND_WIDTH, false.into());
        assert!(shown(&cb, PADDING));
        assert!(!shown(&cb, TEXT_OVERFLOW));
        set(&mut cb, SHOW_BORDER, true.into());
        assert!(shown(&cb, BORDER_THICKNESS));
        assert!(shown(&cb, BORDER_COLOR));
        set(&mut cb, SHOW_BACKGROUND, false.into());
        assert!(!shown(&cb, BORDER_THICKNESS));
        assert!(!shown(&cb, BACKGROUND_HEIGHT));
        assert!(shown(&cb, ALWAYS_CENTER));
        set(&mut cb, ALWAYS_CENTER, true.into());
        assert!(shown(&cb, BACKGROUND_HEIGHT));
        // An icon drawn once.
        cb.modules[0].imp_mut::<SimpleHud>().unwrap().icon_texture =
            Some(Icon::Resource("x".into()));
        assert!(shown(&cb, SHOW_ICON));
        assert!(!shown(&cb, HIDE_VALUE));
        assert!(!shown(&cb, HIDDEN_VALUE));
        // Clock never offers the exclusion.
        cb.modules = vec![module_with_preview("Clock", "", Fixed(Some("1"), "X"))];
        assert!(!shown(&cb, HIDE_VALUE));
        assert!(shown(&cb, TEXT_COLOR));
    }

    #[test]
    fn counter_formats_follow_render() {
        let info = HudInfo::default();
        let v = view(&info);
        let mut m = module_with_preview("Test", "", Fixed(Some("7"), "FPS"));
        let mut h = m.imp.take().unwrap();
        let hud = h.as_any_mut().downcast_mut::<SimpleHud>().unwrap();
        assert_eq!(hud.counter(&m.settings, &v, "7", false).unwrap(), "7 FPS");
        m.settings.get_mut(SHOW_BACKGROUND).value = false.into();
        assert_eq!(hud.counter(&m.settings, &v, "7", false).unwrap(), "[7 FPS]");
        // The icon takes the background's format.
        assert_eq!(hud.counter(&m.settings, &v, "7", true).unwrap(), "7 FPS");
        // replaceAll's replacement rules.
        assert_eq!(
            hud.counter(&m.settings, &v, "a\\$b", false).unwrap(),
            "[a$b FPS]"
        );
        assert_eq!(hud.counter(&m.settings, &v, "$1", false), Err(Threw));
        let mut bare = SimpleHud {
            kind: Box::new(Fixed(Some("7"), "")),
            icon_texture: None,
        };
        assert_eq!(bare.counter(&m.settings, &v, "7", false).unwrap(), "7");
    }

    #[test]
    fn java_strings() {
        assert_eq!(
            replace_all("%VALUE%", "%VALUE%", "x$0y").unwrap(),
            "x%VALUE%y"
        );
        assert_eq!(replace_all("abc", "%VALUE%", "$").unwrap(), "abc");
        assert_eq!(replace_all("%V%", "%V%", "a\\").unwrap_err(), Threw);
        assert_eq!(replace_all("%V%", "%V%", "${x}").unwrap_err(), Threw);
        assert_eq!(split_comma("a, b"), ["a", " b"]);
        assert_eq!(split_comma("a,,"), ["a"]);
        assert!(split_comma(",").is_empty());
        assert_eq!(split_comma(""), [""]);
        assert_eq!(java_trim(" \tx \n"), "x");
    }

    #[test]
    fn java_number_formats() {
        // String.format("%.Nf"): half up on Double.toString's digits.
        assert_eq!(format_fixed(2.5, 0), "3");
        assert_eq!(format_fixed(0.5, 0), "1");
        assert_eq!(format_fixed(0.15, 1), "0.2");
        assert_eq!(format_fixed(0.009, 1), "0.0");
        assert_eq!(format_fixed(9.96, 1), "10.0");
        // The Reach Display's preview range, Java's 2.78003410578201503.
        let reach = 2.780_034_105_782_015;
        assert_eq!(format_fixed(reach, 1), "2.8");
        assert_eq!(format_fixed(2.4f32 as f64, 17), "2.40000009536743160");
        assert_eq!(format_fixed(20.0, 3), "20.000");
        assert_eq!(format_fixed(0.125, 2), "0.13");
        assert_eq!(format_fixed(1.005, 2), "1.01");
        assert_eq!(format_fixed(2.675, 2), "2.68");
        assert_eq!(format_fixed(1.0e7, 1), "10000000.0");
        assert_eq!(format_fixed(0.0, 2), "0.00");
        // DecimalFormat: half even on the exact value. Every value below
        // is what Java 8 prints.
        let h = Pattern::hashes;
        for (v, p, s) in [
            (0.5, h(1), "0.5"),
            (0.0, h(1), "0"),
            (0.0, h(3), "0"),
            (5.0, h(2), "5"),
            (0.15, h(1), "0.1"),
            (0.25, h(1), "0.2"),
            (0.35, h(1), "0.3"),
            (0.05, h(1), "0.1"),
            (0.045, h(2), "0.04"),
            (0.005, h(2), "0.01"),
            (12.345, h(2), "12.35"),
            (0.0009, h(2), "0"),
            (0.0009, h(3), "0.001"),
            (9.999, h(2), "10"),
            (reach, h(2), "2.78"),
            (reach, h(16), "2.780034105782015"),
            (2.4f32 as f64, h(17), "2.4000000953674316"),
            (2.78, h(0), "3."),
            (0.2, h(0), "0."),
            (0.0, h(0), "0."),
            (2.5, h(0), "2."),
            (9.999, h(0), "10."),
            (1.0e7, h(0), "10000000."),
            (4.0, Pattern::HASH_POINT_00, "4.00"),
            (1.1f32 as f64, Pattern::HASH_POINT_00, "1.10"),
            (0.5, Pattern::HASH_POINT_00, ".50"),
            (0.0, Pattern::HASH_POINT_00, ".00"),
            (0.005, Pattern::HASH_POINT_00, ".01"),
            (0.0009, Pattern::HASH_POINT_00, ".00"),
            (9.999, Pattern::HASH_POINT_00, "10.00"),
            (1.0e7, Pattern::HASH_POINT_00, "10000000.00"),
        ] {
            assert_eq!(decimal_format(v, p), s, "{v} {p:?}");
        }
    }
}
