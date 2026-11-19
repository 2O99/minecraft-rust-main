//! `GuiShaders` and `GuiSlotShaders`: pick a shader pack from
//! `<gameDir>/shaderpacks` and set the ShadersMod options, saved to
//! `optionsshaders.txt`.

use super::optifine::{Tooltips, draw_tooltip, tooltip_lines};
use super::options_screens::{Clicked, Control, Controls};
use super::widgets::{SlotList, SlotSource, View, default_background};
use super::{Action, Ctx, Screen, Ui};
use crate::shaders::{
    self, HAND_DEPTH_NAMES, HAND_DEPTH_VALUES, PACK_DEFAULT, PACK_NONE, QUALITY_MULTIPLIER_NAMES,
    QUALITY_MULTIPLIERS, ShaderConfig, ShaderOpt, step_value, value_index,
};
use mc_render::DrawList;

/// The option buttons down the right-hand side, top to bottom.
pub const BUTTONS: [ShaderOpt; 8] = [
    ShaderOpt::Antialiasing,
    ShaderOpt::NormalMap,
    ShaderOpt::SpecularMap,
    ShaderOpt::RenderResMul,
    ShaderOpt::ShadowResMul,
    ShaderOpt::HandDepthMul,
    ShaderOpt::OldHandLight,
    ShaderOpt::OldLighting,
];

const FOLDER: i32 = 201;
const DONE: i32 = 202;
const SHADER_OPTIONS: i32 = 203;

fn on_off(ctx: &Ctx, v: bool) -> String {
    ctx.tr(if v { "options.on" } else { "options.off" })
}

fn default_true_false(ctx: &Ctx, v: shaders::DefaultTrueFalse) -> String {
    use shaders::DefaultTrueFalse::*;
    match v {
        Default => ctx.tr("generator.default"),
        True => ctx.tr("options.on"),
        False => ctx.tr("options.off"),
    }
}

/// `GuiButtonEnumShaderOption.getButtonText`.
pub fn button_text(ctx: &Ctx, c: &ShaderConfig, o: ShaderOpt) -> String {
    use ShaderOpt::*;
    let value = match o {
        Antialiasing => match c.antialiasing_level {
            2 => "FXAA 2x".to_string(),
            4 => "FXAA 4x".to_string(),
            _ => ctx.tr("options.off"),
        },
        NormalMap => on_off(ctx, c.normal_map),
        SpecularMap => on_off(ctx, c.specular_map),
        RenderResMul => {
            QUALITY_MULTIPLIER_NAMES[value_index(c.render_res_mul, &QUALITY_MULTIPLIERS)].into()
        }
        ShadowResMul => {
            QUALITY_MULTIPLIER_NAMES[value_index(c.shadow_res_mul, &QUALITY_MULTIPLIERS)].into()
        }
        HandDepthMul => HAND_DEPTH_NAMES[value_index(c.hand_depth_mul, &HAND_DEPTH_VALUES)].into(),
        CloudShadow => on_off(ctx, c.cloud_shadow),
        OldHandLight => default_true_false(ctx, c.old_hand_light),
        OldLighting => default_true_false(ctx, c.old_lighting),
        ShadowClipFrustrum => on_off(ctx, c.shadow_clip_frustrum),
        TweakBlockDamage => on_off(ctx, c.tweak_block_damage),
        _ => c.get(o),
    };
    format!("{}: {value}", ctx.tr(&o.resource_key()))
}

/// `GuiShaders.actionPerformed` for an option button (`back` = Shift).
pub fn cycle(c: &mut ShaderConfig, o: ShaderOpt, back: bool) {
    use ShaderOpt::*;
    match o {
        Antialiasing => c.next_antialiasing_level(),
        NormalMap => c.normal_map = !c.normal_map,
        SpecularMap => c.specular_map = !c.specular_map,
        RenderResMul => c.render_res_mul = step_value(c.render_res_mul, &QUALITY_MULTIPLIERS, back),
        ShadowResMul => c.shadow_res_mul = step_value(c.shadow_res_mul, &QUALITY_MULTIPLIERS, back),
        HandDepthMul => c.hand_depth_mul = step_value(c.hand_depth_mul, &HAND_DEPTH_VALUES, back),
        OldHandLight => c.old_hand_light = c.old_hand_light.next(),
        OldLighting => c.old_lighting = c.old_lighting.next(),
        TweakBlockDamage => c.tweak_block_damage = !c.tweak_block_damage,
        CloudShadow => c.cloud_shadow = !c.cloud_shadow,
        TexMinFilB => {
            c.tex_min_fil_b = (c.tex_min_fil_b + 1) % 3;
            c.tex_min_fil_n = c.tex_min_fil_b;
            c.tex_min_fil_s = c.tex_min_fil_b;
        }
        ShadowClipFrustrum => c.shadow_clip_frustrum = !c.shadow_clip_frustrum,
        _ => {}
    }
}

/// `Shaders.listOfShaders` as the list shows it: the two built-in names
/// are translated.
struct PackList<'a> {
    packs: &'a [String],
    selected: usize,
    width: i32,
}

impl SlotSource for PackList<'_> {
    fn size(&self) -> usize {
        self.packs.len()
    }

    fn is_selected(&self, i: usize) -> bool {
        i == self.selected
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
        let name = &self.packs[i];
        let label = match name.as_str() {
            PACK_NONE => ctx.tr("of.options.shaders.packNone"),
            PACK_DEFAULT => ctx.tr("of.options.shaders.packDefault"),
            _ => name.clone(),
        };
        ctx.fonts
            .vanilla
            .draw_centered(l, &label, self.width / 2, y + 1, 0xE0E0E0);
    }
}

/// `GuiShaders`.
pub struct ShadersScreen {
    view: View,
    config: Option<ShaderConfig>,
    packs: Vec<String>,
    selected: usize,
    list: SlotList,
    controls: Controls,
    tooltips: Tooltips,
    update_timer: i32,
    saved: bool,
}

impl Default for ShadersScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl ShadersScreen {
    pub fn new() -> Self {
        ShadersScreen {
            view: View::default(),
            config: None,
            packs: Vec::new(),
            selected: 0,
            list: SlotList::new(0, 0, 0, 0, 16),
            controls: Controls::default(),
            tooltips: Tooltips::default(),
            update_timer: -1,
            saved: false,
        }
    }

    fn config(&mut self, ctx: &Ctx) -> &mut ShaderConfig {
        self.config
            .get_or_insert_with(|| ShaderConfig::load(ctx.game_dir))
    }

    /// `GuiSlotShaders.updateList`.
    fn update_list(&mut self, ctx: &Ctx) {
        self.packs = shaders::list_of_shaders(ctx.game_dir);
        let current = self.config(ctx).current_shader_name.clone();
        self.selected = self.packs.iter().position(|p| *p == current).unwrap_or(0);
    }

    /// `Config.isShaders`.
    fn shaders_active(&mut self, ctx: &Ctx) -> bool {
        let aa = ctx.settings.of_int("ofAaLevel");
        let aniso = ctx.settings.anisotropic_filtering;
        self.config(ctx).pack_loaded(ctx.game_dir, aa, aniso)
    }

    /// `updateButtons`: everything but the folder, done and antialiasing
    /// buttons needs a loaded pack.
    fn update_buttons(&mut self, ctx: &Ctx) {
        let active = self.shaders_active(ctx);
        for c in &mut self.controls.0 {
            let id = c.id();
            if id != FOLDER && id != DONE && id != ShaderOpt::Antialiasing.id() {
                c.button_mut().enabled = active;
            }
        }
    }

    fn store(&mut self, ctx: &Ctx) {
        if let Some(c) = &mut self.config {
            c.store(ctx.game_dir);
        }
    }

    fn action(&mut self, ctx: &mut Ctx, id: i32) -> Action {
        if let Some(o) = ShaderOpt::from_id(id) {
            let back = ctx.shift;
            let c = self.config(ctx);
            cycle(c, o, back);
            let text = button_text(ctx, self.config.as_ref().expect("loaded"), o);
            if let Some(b) = self.controls.0.iter_mut().find(|b| b.id() == id) {
                b.button_mut().text = text;
            }
            return Action::None;
        }
        match id {
            FOLDER => {
                open_folder(&shaders::packs_dir(ctx.game_dir));
                Action::None
            }
            DONE => {
                self.store(ctx);
                self.saved = true;
                Action::Back
            }
            SHADER_OPTIONS => super::screens::not_ported("GuiShaderOptions"),
            _ => Action::None,
        }
    }
}

/// Open a folder in the desktop's file browser (the "Shaders Folder" and
/// "Open resource pack folder" buttons): Explorer on Windows, `open` on
/// macOS, `xdg-open` elsewhere.
pub(crate) fn open_folder(dir: &std::path::Path) {
    let result = if cfg!(windows) {
        std::process::Command::new("explorer").arg(dir).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/bin/open").arg(dir).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(dir).spawn()
    };
    if let Err(e) = result {
        tracing::error!("could not open {}: {e}", dir.display());
    }
}

impl Screen for ShadersScreen {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.config(ctx);
        let (btn_w, btn_h) = (120, 20);
        let btn_x = w - btn_w - 10;
        let (base_y, step_y) = (30, 20);
        let list_w = w - btn_w - 20;

        self.update_list(ctx);
        let mut list = SlotList::new(list_w, h, base_y, h - 50, 16);
        list.list_w = list_w - 20;
        list.bar_offset = list_w - 6 - list_w / 2;
        list.content_per_slot = 18;
        // The constructor scrolls the selected pack to the middle.
        let pos = self.selected as i32 * 16;
        let mid = (h - 50 - base_y) / 2;
        if pos > mid {
            list.amount_scrolled = (pos - mid) as f32;
        }
        self.list = list;

        let config = self.config.as_ref().expect("loaded");
        let mut c: Vec<Control> = BUTTONS
            .iter()
            .enumerate()
            .map(|(i, o)| {
                Control::button(
                    o.id(),
                    btn_x,
                    i as i32 * step_y + base_y,
                    btn_w,
                    btn_h,
                    button_text(ctx, config, *o),
                )
            })
            .collect();
        let folder_w = (list_w / 2 - 10).min(150);
        c.push(Control::button(
            FOLDER,
            list_w / 4 - folder_w / 2,
            h - 25,
            folder_w,
            btn_h,
            ctx.tr("of.options.shaders.shadersFolder"),
        ));
        c.push(Control::button(
            DONE,
            list_w / 4 * 3 - folder_w / 2,
            h - 25,
            folder_w,
            btn_h,
            ctx.tr("gui.done"),
        ));
        c.push(Control::button(
            SHADER_OPTIONS,
            btn_x,
            h - 25,
            btn_w,
            btn_h,
            ctx.tr("of.options.shaders.shaderOptions"),
        ));
        self.controls = Controls(c);
        self.update_buttons(ctx);
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.update_timer -= 1;
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let mut src = PackList {
            packs: &self.packs,
            selected: self.selected,
            width: self.list.width,
        };
        if let Some(click) = self.list.draw(&mut l, ctx, &mut src, mx, my) {
            // GuiSlotShaders.elementClicked.
            self.selected = click.index;
            let name = self.packs[click.index].clone();
            self.config(ctx).set_shader_pack(&name);
            self.update_buttons(ctx);
        }
        if self.update_timer <= 0 {
            self.update_list(ctx);
            self.update_timer += 20;
        }
        let f = &ctx.fonts.vanilla;
        let title = format!("{} ", ctx.tr("of.options.shadersTitle"));
        f.draw_centered(&mut l, &title, w / 2, 15, 0xFFFFFF);
        let info = shaders::gpu_info();
        if f.string_width(info) < w - 5 {
            f.draw_centered(&mut l, info, w / 2, h - 40, 8_421_504);
        } else {
            f.draw(&mut l, info, 5.0, (h - 40) as f32, 8_421_504);
        }
        self.controls.draw(&mut l, ctx, mx, my);
        // TooltipProviderEnumShaderOptions: a bordered box at the right,
        // moved down when the mouse is over its top part.
        if self.tooltips.ready(ctx, mx, my) {
            let hovered = self
                .controls
                .0
                .iter()
                .find(|c| match c {
                    Control::Button(b, _) => b.visible && b.hovered(mx, my),
                    Control::Slider(s, _) => s.button.visible && s.button.hovered(mx, my),
                })
                .and_then(|c| ShaderOpt::from_id(c.id()).filter(|_| c.id() < FOLDER));
            if let Some(o) = hovered {
                let x1 = (w - 450).max(10);
                let mut y1 = 35;
                if my <= y1 + 94 {
                    y1 += 100;
                }
                let lines = tooltip_lines(ctx.i18n, &o.resource_key());
                draw_tooltip(&mut l, ctx, &lines, (x1, y1, 300, 94), true);
            }
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        match self.controls.click(ctx, mx, my, 1) {
            Some(Clicked::Button(id)) => self.action(ctx, id),
            _ => {
                self.list.click(mx, my);
                Action::None
            }
        }
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        self.list.scroll(delta);
    }

    /// `onGuiClosed`: save unless Done already did.
    fn removed(&mut self, ctx: &mut Ctx) {
        if !self.saved {
            self.store(ctx);
        }
    }
}

/// `GuiMessage` (`Config.showGuiMessage`): two lines of text and a Done
/// button that goes back.
pub struct Message {
    view: View,
    line1: String,
    line2: String,
    lines2: Vec<String>,
    controls: Controls,
}

impl Message {
    pub fn new(line1: String, line2: String) -> Self {
        Message {
            view: View::default(),
            line1,
            line2,
            lines2: Vec::new(),
            controls: Controls::default(),
        }
    }
}

impl Screen for Message {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.controls = Controls(vec![Control::button(
            0,
            w / 2 - 74,
            h / 6 + 96,
            150,
            20,
            ctx.tr("gui.done"),
        )]);
        self.lines2 = ctx.fonts.vanilla.wrap(&self.line2, w - 50);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(&mut l, &self.line1, w / 2, 70, 0xFFFFFF);
        for (i, line) in self.lines2.iter().enumerate() {
            f.draw_centered(&mut l, line, w / 2, 90 + i as i32 * 9, 0xFFFFFF);
        }
        self.controls.draw(&mut l, ctx, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        match self.controls.click(ctx, mx, my, 1) {
            Some(Clicked::Button(_)) => Action::Back,
            _ => Action::None,
        }
    }
}

/// `GuiVideoSettings` button 231: shaders cannot run with antialiasing or
/// anisotropic filtering, so those show a message instead of the screen.
pub fn open(ctx: &Ctx) -> Action {
    let msg = |a: &str, b: &str| {
        Action::Open(Box::new(Message::new(
            ctx.tr(&format!("of.message.shaders.{a}")),
            ctx.tr(&format!("of.message.shaders.{b}")),
        )))
    };
    if ctx.settings.of_int("ofAaLevel") > 0 {
        return msg("aa1", "aa2");
    }
    if ctx.settings.anisotropic_filtering > 1 {
        return msg("af1", "af2");
    }
    Action::Open(Box::new(ShadersScreen::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn option_buttons_are_the_enum_ordinals() {
        let ids: Vec<i32> = BUTTONS.iter().map(|o| o.id()).collect();
        assert_eq!(ids, [0, 1, 2, 3, 4, 5, 7, 8]);
        assert!(ids.iter().all(|i| *i < FOLDER));
    }

    #[test]
    fn cycling_follows_gui_shaders() {
        let mut c = ShaderConfig::default();
        cycle(&mut c, ShaderOpt::RenderResMul, false);
        assert_eq!(c.render_res_mul, std::f32::consts::SQRT_2);
        cycle(&mut c, ShaderOpt::RenderResMul, true);
        cycle(&mut c, ShaderOpt::RenderResMul, true);
        assert_eq!(c.render_res_mul, std::f32::consts::FRAC_1_SQRT_2);
        cycle(&mut c, ShaderOpt::HandDepthMul, false);
        assert_eq!(c.hand_depth_mul, 0.25);
        cycle(&mut c, ShaderOpt::OldLighting, false);
        assert_eq!(c.old_lighting, shaders::DefaultTrueFalse::True);
        cycle(&mut c, ShaderOpt::NormalMap, false);
        assert!(!c.normal_map);
    }
}
