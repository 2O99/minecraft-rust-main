//! The options screens: `GuiOptions`, `GuiVideoSettings` (the reference
//! client's OptiFine page), `GuiScreenOptionsSounds`, `ScreenChatOptions`
//! and `GuiLanguage`, built on `GuiOptionButton` / `GuiOptionSlider`.

use super::widgets::{Button, Slider, SlotList, SlotSource, View, default_background};
use super::{Action, Ctx, Screen, Ui};
use crate::i18n::Language;
use crate::options::{Opt, SOUND_CATEGORIES};
use mc_render::DrawList;

/// What a slider edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderTarget {
    Opt(Opt),
    /// `GuiScreenOptionsSounds.Button` for a sound category.
    Sound(&'static str),
}

/// A button or slider on an options page.
#[derive(Debug, Clone)]
pub enum Control {
    /// `GuiButton`, or `GuiOptionButton` when it has an option.
    Button(Button, Option<Opt>),
    Slider(Slider, SliderTarget),
}

/// `GuiScreenOptionsSounds.func_146504_a`.
fn sound_text(ctx: &Ctx, cat: &str) -> String {
    let v = ctx.settings.sound_level(cat);
    let value = if v == 0.0 {
        ctx.tr("options.off")
    } else {
        format!("{}%", (v * 100.0) as i32)
    };
    format!("{}: {value}", ctx.tr(&format!("soundCategory.{cat}")))
}

impl Control {
    /// `GuiOptionButton(id, x, y, option, label)`: 150 × 20.
    pub fn option(ctx: &Ctx, o: Opt, x: i32, y: i32) -> Control {
        if o.is_float() {
            let v = o.normalize(ctx.settings.float_value(o));
            Control::Slider(
                Slider::new(o.id(), x, y, v, ctx.settings.label(o, ctx.i18n)),
                SliderTarget::Opt(o),
            )
        } else {
            Control::Button(
                Button::new(o.id(), x, y, 150, 20, ctx.settings.label(o, ctx.i18n)),
                Some(o),
            )
        }
    }

    /// A plain `GuiButton`.
    pub fn button(id: i32, x: i32, y: i32, w: i32, h: i32, text: String) -> Control {
        Control::Button(Button::new(id, x, y, w, h, text), None)
    }

    /// A sound-category slider (`wide` = the 310-unit master slider).
    pub fn sound(ctx: &Ctx, id: i32, cat: &'static str, x: i32, y: i32, wide: bool) -> Control {
        let mut s = Slider::new(
            id,
            x,
            y,
            ctx.settings.sound_level(cat),
            sound_text(ctx, cat),
        );
        if wide {
            s.button.w = 310;
        }
        Control::Slider(s, SliderTarget::Sound(cat))
    }

    pub fn id(&self) -> i32 {
        match self {
            Control::Button(b, _) => b.id,
            Control::Slider(s, _) => s.button.id,
        }
    }

    pub fn button_mut(&mut self) -> &mut Button {
        match self {
            Control::Button(b, _) => b,
            Control::Slider(s, _) => &mut s.button,
        }
    }

    /// Push a slider's position into the settings and relabel it, as
    /// `GuiOptionSlider.mouseDragged` does.
    fn apply_slider(s: &mut Slider, target: SliderTarget, ctx: &mut Ctx) {
        match target {
            SliderTarget::Opt(o) => {
                let v = o.denormalize(s.value);
                ctx.settings.set_float(o, v);
                // `setOptionFloatValue`: a chat option wraps the chat's
                // lines again (`func_146245_b`).
                if matches!(
                    o,
                    Opt::ChatOpacity
                        | Opt::ChatHeightFocused
                        | Opt::ChatHeightUnfocused
                        | Opt::ChatWidth
                        | Opt::ChatScale
                ) {
                    super::chat::refresh_chat(ctx);
                }
                s.value = o.normalize(v);
                s.button.text = ctx.settings.label(o, ctx.i18n);
            }
            SliderTarget::Sound(cat) => {
                ctx.settings.set_sound_level(cat, s.value);
                s.button.text = sound_text(ctx, cat);
            }
        }
    }
}

/// What a click on the controls did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clicked {
    /// A plain button: the screen's `actionPerformed`.
    Button(i32),
    /// An option button was cycled.
    Option(Opt),
    /// A slider took the click.
    Slider,
}

/// The `buttonList` of an options page.
#[derive(Debug, Clone, Default)]
pub struct Controls(pub Vec<Control>);

impl Controls {
    pub fn draw(&mut self, l: &mut DrawList, ctx: &mut Ctx, mx: i32, my: i32) {
        for c in &mut self.0 {
            match c {
                Control::Button(b, _) => b.draw(l, ctx, mx, my),
                Control::Slider(s, t) => {
                    if s.draw(l, ctx, mx, my) {
                        Control::apply_slider(s, *t, ctx);
                    }
                }
            }
        }
    }

    /// `GuiScreen.mouseClicked`; `dir` is the step for option buttons
    /// (−1 for the GUI scale's right click).
    pub fn click(&mut self, ctx: &mut Ctx, mx: i32, my: i32, dir: i32) -> Option<Clicked> {
        for c in &mut self.0 {
            match c {
                Control::Button(b, opt) => {
                    if !b.pressed(mx, my) {
                        continue;
                    }
                    ctx.play("gui.button.press");
                    return Some(match opt {
                        Some(o) if b.id < 200 => {
                            ctx.settings.cycle(*o, dir);
                            b.text = ctx.settings.label(*o, ctx.i18n);
                            Clicked::Option(*o)
                        }
                        _ => Clicked::Button(b.id),
                    });
                }
                Control::Slider(s, t) => {
                    if s.press(mx, my) {
                        // Sound sliders play their click on release.
                        if matches!(t, SliderTarget::Opt(_)) {
                            ctx.play("gui.button.press");
                        }
                        Control::apply_slider(s, *t, ctx);
                        return Some(Clicked::Slider);
                    }
                }
            }
        }
        None
    }

    /// `mouseMovedOrUp`: releases the dragged slider; sound sliders play
    /// the click and save.
    pub fn release(&mut self, ctx: &mut Ctx) {
        for c in &mut self.0 {
            if let Control::Slider(s, t) = c
                && s.dragging
            {
                if matches!(t, SliderTarget::Sound(_)) {
                    ctx.play("gui.button.press");
                    save(ctx);
                }
                s.release();
            }
        }
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut Button> {
        self.0
            .iter_mut()
            .find(|c| c.id() == id)
            .map(Control::button_mut)
    }
}

/// `gameSettings.saveOptions()`.
pub fn save(ctx: &Ctx) {
    if let Err(e) = ctx.settings.save(ctx.game_dir) {
        tracing::error!("failed to save options: {e}");
    }
}

/// `GuiOptions`.
pub struct OptionsScreen {
    view: View,
    controls: Controls,
}

/// `GuiOptions.field_146440_f`.
const OPTIONS_PAGE: [Opt; 2] = [Opt::Fov, Opt::Difficulty];

impl OptionsScreen {
    pub fn new() -> Self {
        OptionsScreen {
            view: View::default(),
            controls: Controls::default(),
        }
    }
}

impl Default for OptionsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for OptionsScreen {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let mut c = Vec::new();
        for (i, o) in OPTIONS_PAGE.iter().enumerate() {
            let i = i as i32;
            c.push(Control::option(
                ctx,
                *o,
                w / 2 - 155 + i % 2 * 160,
                h / 6 + 12 + 24 * (i >> 1),
            ));
        }
        // The world's hardcore flag is not tracked yet, so the difficulty
        // button is always enabled (vanilla disables it in hardcore).
        let b = |id, x, y, key: &str| Control::button(id, x, y, 150, 20, ctx.tr(key));
        c.push(b(106, w / 2 - 155, h / 6 + 72 - 6, "options.sounds"));
        c.push(b(101, w / 2 - 155, h / 6 + 96 - 6, "options.video"));
        c.push(b(100, w / 2 + 5, h / 6 + 96 - 6, "options.controls"));
        c.push(b(102, w / 2 + 5, h / 6 + 72 - 6, "options.language"));
        c.push(b(
            103,
            w / 2 + 5,
            h / 6 + 120 - 6,
            "options.multiplayer.title",
        ));
        c.push(b(105, w / 2 - 155, h / 6 + 120 - 6, "options.resourcepack"));
        c.push(Control::button(
            200,
            w / 2 - 100,
            h / 6 + 168,
            200,
            20,
            ctx.tr("gui.done"),
        ));
        self.controls = Controls(c);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &ctx.tr("options.title"), w / 2, 15, 0xFFFFFF);
        self.controls.draw(&mut l, ctx, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        let Some(Clicked::Button(id)) = self.controls.click(ctx, mx, my, 1) else {
            return Action::None;
        };
        if id >= 100 {
            save(ctx);
        }
        match id {
            101 => Action::Open(Box::new(VideoSettings::new())),
            100 => super::screens::controls(),
            102 => Action::Open(Box::new(LanguageScreen::new())),
            103 => Action::Open(Box::new(ChatOptions::new())),
            105 => super::screens::resource_packs(ctx),
            106 => Action::Open(Box::new(SoundOptions::new())),
            200 => Action::Back,
            _ => Action::None,
        }
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        self.controls.release(ctx);
        Action::None
    }
}

/// `GuiVideoSettings.field_146502_i`.
const VIDEO_PAGE: [Opt; 12] = [
    Opt::Graphics,
    Opt::RenderDistance,
    Opt::AmbientOcclusion,
    Opt::FramerateLimit,
    Opt::AoLevel,
    Opt::ViewBobbing,
    Opt::GuiScale,
    Opt::AdvancedOpengl,
    Opt::Gamma,
    Opt::ChunkLoading,
    Opt::DynamicLights,
    Opt::DynamicFov,
];

/// `GuiVideoSettings` of the reference client (OptiFine HD E7 Ultra layout).
pub struct VideoSettings {
    view: View,
    controls: Controls,
    tooltips: super::optifine::Tooltips,
}

impl VideoSettings {
    pub fn new() -> Self {
        VideoSettings {
            view: View::default(),
            controls: Controls::default(),
            tooltips: Default::default(),
        }
    }

    fn clicked(&mut self, ctx: &mut Ctx, c: Clicked) -> Action {
        match c {
            Clicked::Option(Opt::GuiScale) => {
                // `setWorldAndResolution` with the new scale.
                self.init(ctx);
                Action::None
            }
            Clicked::Button(200) => {
                save(ctx);
                Action::Back
            }
            Clicked::Button(id @ (201 | 202 | 211 | 212 | 222 | 231)) => {
                save(ctx);
                super::screens::optifine_page(ctx, id)
            }
            _ => Action::None,
        }
    }
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for VideoSettings {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let mut c = Vec::new();
        for (i, o) in VIDEO_PAGE.iter().enumerate() {
            let i = i as i32;
            c.push(Control::option(
                ctx,
                *o,
                w / 2 - 155 + i % 2 * 160,
                h / 6 + 21 * (i / 2) - 12,
            ));
        }
        let mut y = h / 6 + 21 * (VIDEO_PAGE.len() as i32 / 2) - 12;
        let pages = [
            (231, "of.options.shaders"),
            (202, "of.options.quality"),
            (201, "of.options.details"),
            (212, "of.options.performance"),
            (211, "of.options.animations"),
            (222, "of.options.other"),
        ];
        for (i, (id, key)) in pages.iter().enumerate() {
            let x = w / 2 - 155 + (i as i32 % 2) * 160;
            c.push(Control::button(*id, x, y, 150, 20, ctx.tr(key)));
            if i % 2 == 1 {
                y += 21;
            }
        }
        c.push(Control::button(
            200,
            w / 2 - 100,
            h / 6 + 168 + 11,
            200,
            20,
            ctx.tr("gui.done"),
        ));
        self.controls = Controls(c);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(&mut l, &ctx.tr("options.videoTitle"), w / 2, 15, 0xFFFFFF);
        f.draw_with_shadow(
            &mut l,
            "OptiFine HD E7 Ultra",
            2.0,
            (h - 10) as f32,
            8_421_504,
        );
        let mc = "Minecraft 1.7.10";
        f.draw_with_shadow(
            &mut l,
            mc,
            (w - f.string_width(mc) - 2) as f32,
            (h - 10) as f32,
            8_421_504,
        );
        self.controls.draw(&mut l, ctx, mx, my);
        self.tooltips
            .draw(&mut l, ctx, &self.controls, mx, my, w, h);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match button {
            0 => match self.controls.click(ctx, mx, my, 1) {
                Some(c) => self.clicked(ctx, c),
                None => Action::None,
            },
            // `GuiScreenOF.actionPerformedRightClick`: only the GUI scale
            // reacts, stepping backwards.
            1 => {
                let on_scale = self
                    .controls
                    .get_mut(Opt::GuiScale.id())
                    .is_some_and(|b| b.pressed(mx, my));
                if on_scale && let Some(c) = self.controls.click(ctx, mx, my, -1) {
                    return self.clicked(ctx, c);
                }
                Action::None
            }
            _ => Action::None,
        }
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        self.controls.release(ctx);
        Action::None
    }
}

/// `GuiScreenOptionsSounds`.
pub struct SoundOptions {
    view: View,
    controls: Controls,
}

impl SoundOptions {
    pub fn new() -> Self {
        SoundOptions {
            view: View::default(),
            controls: Controls::default(),
        }
    }
}

impl Default for SoundOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for SoundOptions {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let mut c = vec![Control::sound(
            ctx,
            0,
            "master",
            w / 2 - 155,
            h / 6 - 12,
            true,
        )];
        for (i, (id, cat)) in (2..).zip(SOUND_CATEGORIES.iter().enumerate().skip(1)) {
            c.push(Control::sound(
                ctx,
                id as i32,
                cat,
                w / 2 - 155 + i % 2 * 160,
                h / 6 - 12 + 24 * (i >> 1),
                false,
            ));
        }
        c.push(Control::button(
            200,
            w / 2 - 100,
            h / 6 + 168,
            200,
            20,
            ctx.tr("gui.done"),
        ));
        self.controls = Controls(c);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        ctx.fonts.vanilla.draw_centered(
            &mut l,
            &ctx.tr("options.sounds.title"),
            w / 2,
            15,
            0xFFFFFF,
        );
        self.controls.draw(&mut l, ctx, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        match self.controls.click(ctx, mx, my, 1) {
            Some(Clicked::Button(200)) => {
                save(ctx);
                Action::Back
            }
            _ => Action::None,
        }
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        self.controls.release(ctx);
        Action::None
    }
}

/// `ScreenChatOptions`.
pub struct ChatOptions {
    view: View,
    controls: Controls,
    multiplayer_y: i32,
}

const CHAT_PAGE: [Opt; 9] = [
    Opt::ChatVisibility,
    Opt::ChatColor,
    Opt::ChatLinks,
    Opt::ChatOpacity,
    Opt::ChatLinksPrompt,
    Opt::ChatScale,
    Opt::ChatHeightFocused,
    Opt::ChatHeightUnfocused,
    Opt::ChatWidth,
];

impl ChatOptions {
    pub fn new() -> Self {
        ChatOptions {
            view: View::default(),
            controls: Controls::default(),
            multiplayer_y: 0,
        }
    }
}

impl Default for ChatOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for ChatOptions {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let mut c = Vec::new();
        let mut i = 0i32;
        let pos = |i: i32| (w / 2 - 155 + i % 2 * 160, h / 6 + 24 * (i >> 1));
        for o in CHAT_PAGE {
            let (x, y) = pos(i);
            c.push(Control::option(ctx, o, x, y));
            i += 1;
        }
        if i % 2 == 1 {
            i += 1;
        }
        self.multiplayer_y = h / 6 + 24 * (i >> 1);
        i += 2;
        let (x, y) = pos(i);
        c.push(Control::option(ctx, Opt::ShowCape, x, y));
        c.push(Control::button(
            200,
            w / 2 - 100,
            h / 6 + 168,
            200,
            20,
            ctx.tr("gui.done"),
        ));
        self.controls = Controls(c);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(&mut l, &ctx.tr("options.chat.title"), w / 2, 20, 0xFFFFFF);
        f.draw_centered(
            &mut l,
            &ctx.tr("options.multiplayer.title"),
            w / 2,
            self.multiplayer_y + 7,
            0xFFFFFF,
        );
        self.controls.draw(&mut l, ctx, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        match self.controls.click(ctx, mx, my, 1) {
            Some(Clicked::Button(200)) => {
                save(ctx);
                Action::Back
            }
            _ => Action::None,
        }
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        self.controls.release(ctx);
        Action::None
    }
}

struct LanguageList<'a> {
    languages: &'a [Language],
    current: &'a str,
    width: i32,
}

impl SlotSource for LanguageList<'_> {
    fn size(&self) -> usize {
        self.languages.len()
    }

    fn is_selected(&self, i: usize) -> bool {
        self.languages[i].code == self.current
    }

    fn draw_slot(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        i: usize,
        _x: i32,
        y: i32,
        _h: i32,
        _mx: i32,
        _my: i32,
    ) {
        ctx.fonts.vanilla.draw_centered(
            l,
            &self.languages[i].display(),
            self.width / 2,
            y + 1,
            0xFFFFFF,
        );
    }
}

/// `GuiLanguage`.
pub struct LanguageScreen {
    view: View,
    languages: Vec<Language>,
    list: SlotList,
    controls: Controls,
    pending: Option<usize>,
}

impl LanguageScreen {
    pub fn new() -> Self {
        LanguageScreen {
            view: View::default(),
            languages: Vec::new(),
            list: SlotList::new(0, 0, 0, 0, 18),
            controls: Controls::default(),
            pending: None,
        }
    }
}

impl Default for LanguageScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for LanguageScreen {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        if self.languages.is_empty() {
            self.languages = crate::i18n::languages(ctx.assets);
        }
        let scroll = self.list.amount_scrolled;
        self.list = SlotList::new(w, h, 32, h - 65 + 4, 18);
        self.list.amount_scrolled = scroll;
        self.controls = Controls(vec![
            Control::option(ctx, Opt::ForceUnicodeFont, w / 2 - 155, h - 38),
            Control::button(6, w / 2 - 155 + 160, h - 38, 150, 20, ctx.tr("gui.done")),
        ]);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let current = ctx.settings.language.clone();
        let mut src = LanguageList {
            languages: &self.languages,
            current: &current,
            width: w,
        };
        if let Some(c) = self.list.draw(&mut l, ctx, &mut src, mx, my) {
            self.pending = Some(c.index);
        }
        let f = &ctx.fonts.vanilla;
        f.draw_centered(&mut l, &ctx.tr("options.language"), w / 2, 16, 0xFFFFFF);
        f.draw_centered(
            &mut l,
            &format!("({})", ctx.tr("options.languageWarning")),
            w / 2,
            h - 56,
            8_421_504,
        );
        self.controls.draw(&mut l, ctx, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if button == 0 {
            match self.controls.click(ctx, mx, my, 1) {
                Some(Clicked::Button(6)) => return Action::Back,
                Some(Clicked::Option(Opt::ForceUnicodeFont)) => return Action::RefreshResources,
                Some(_) => return Action::None,
                None => self.list.click(mx, my),
            }
        }
        Action::None
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        self.list.scroll(delta);
    }

    /// `List.elementClicked`: switch language and refresh resources.
    fn take_action(&mut self) -> Action {
        let Some(i) = self.pending.take() else {
            return Action::None;
        };
        match self.languages.get(i) {
            Some(lang) => Action::SetLanguage(lang.code.clone()),
            None => Action::None,
        }
    }
}
