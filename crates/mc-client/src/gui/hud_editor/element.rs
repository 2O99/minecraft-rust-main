//! What every part of the mod menu is built on:
//! `ui.element.AbstractModulesGuiElement`, `AbstractScrollableElement`,
//! `ui.element.module.ModulesGuiButtonElement`, `ui.theme.CBTheme` and
//! `HudLayoutEditorGui.getFPSTransitionSpeed`.
//!
//! Elements work in CheatBreaker units: the editor scales its draw list by
//! `scale` (`1 / CheatBreaker.getScaleFactor()`), and the mouse arrives in
//! GUI pixels, compared against `unit * scale` as Java does.

use super::{Panel, Request};
use crate::cb::global;
use crate::cb::setting::{Level, Setting};
use crate::cb::{Cb, Owner};
use crate::gui::fade::jc;
use crate::gui::render_util::{render_icon, rounded_rect};
use crate::gui::{Ctx, Fonts};
use mc_render::{CbFont, DrawList};

/// `CBTheme`.
pub mod theme {
    use crate::gui::fade::jc;

    pub const LIGHT_BACKGROUND: u32 = jc(-723724);
    pub const LIGHT_BACKGROUND_2: u32 = 0x9FF4_F4F4;
    pub const LIGHT_BACKGROUND_3: u32 = 0xFFF2_F7F7;
    pub const LIGHT_BACKGROUND_4: u32 = 0xFFF5_F5F5;
    pub const LIGHT_ENABLED_BACKGROUND: u32 = 0xFF2B_A836;
    pub const LIGHT_DISABLED_BACKGROUND: u32 = 0xFFA8_2B2B;
    pub const LIGHT_INACTIVE_BACKGROUND: u32 = 0xAFB0_B0B0;
    pub const LIGHT_TEXT: u32 = 0x6F00_0000;
    pub const LIGHT_TEXT_2: u32 = 0x8F00_0000;
    pub const LIGHT_TEXT_3: u32 = 0xBF00_0000;
    pub const LIGHT_TEXT_4: u32 = 0xAF00_0000;
    pub const LIGHT_TEXT_5: u32 = 0xCF00_0000;
    pub const LIGHT_TEXT_6: u32 = 0x7F00_0000;
    pub const LIGHT_DULL_TEXT: u32 = 0x2F2F_2F2F;
    pub const LIGHT_DULL_TEXT_2: u32 = 0xCF2F_2F2F;
    pub const LIGHT_DULL_TEXT_3: u32 = 0x1F2F_2F2F;
    pub const LIGHT_DULL_TEXT_4: u32 = 0x6F2F_2F2F;

    pub const DARK_BACKGROUND: u32 = 0xFF14_1414;
    pub const DARK_BACKGROUND_2: u32 = 0x9414_1414;
    pub const DARK_BACKGROUND_3: u32 = 0xFF12_1717;
    pub const DARK_BACKGROUND_4: u32 = 0xFF15_1515;
    pub const DARK_ENABLED_BACKGROUND: u32 = 0xFF24_8C2D;
    pub const DARK_DISABLED_BACKGROUND: u32 = 0xFF8C_2424;
    pub const DARK_INACTIVE_BACKGROUND: u32 = 0xAF4D_4D4D;
    pub const DARK_TEXT: u32 = 0x8FFF_FFFF;
    pub const DARK_TEXT_2: u32 = 0xAFFF_FFFF;
    pub const DARK_TEXT_3: u32 = 0xDFFF_FFFF;
    pub const DARK_TEXT_4: u32 = 0xCFFF_FFFF;
    pub const DARK_TEXT_5: u32 = 0xEFFF_FFFF;
    pub const DARK_TEXT_6: u32 = 0x9FFF_FFFF;
    pub const DARK_DULL_TEXT: u32 = 0x4FDF_DFDF;
    pub const DARK_DULL_TEXT_2: u32 = 0xEFDF_DFDF;
    pub const DARK_DULL_TEXT_3: u32 = 0x3FDF_DFDF;
    pub const DARK_DULL_TEXT_4: u32 = 0x8FDF_DFDF;

    /// `GlobalSettings.darkMode.getBooleanValue() ? dark : light`.
    pub fn pick(dark_mode: bool, dark: u32, light: u32) -> u32 {
        if dark_mode { dark } else { light }
    }
}

/// `HudLayoutEditorGui.getFPSTransitionSpeed`: an animation step that
/// shrinks as the frame rate (`Minecraft.debugFPS`) grows, never below 1.
pub fn fps_transition_speed(f: f32, debug_fps: u32) -> f32 {
    (f / (debug_fps as f32 + 1.0)).max(1.0)
}

/// `Math.round(double)`: halves round up, toward positive infinity.
pub fn java_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The `CBFontRenderer`s of `CheatBreaker` (resolved through
/// [`Fonts`], which owns them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontId {
    PlayBold22,
    PlayRegular22,
    PlayRegular18,
    PlayRegular14,
    PlayRegular12,
    PlayRegular16,
    PlayBold18,
    UbuntuMedium16,
    UbuntuMedium14,
    RobotoRegular13,
    RobotoBold14,
    RobotoRegular24,
}

impl FontId {
    pub fn get(self, f: &Fonts) -> &CbFont {
        match self {
            FontId::PlayBold22 => &f.play_bold_22,
            FontId::PlayRegular22 => &f.play_regular_22,
            FontId::PlayRegular18 => &f.play_regular_18,
            FontId::PlayRegular14 => &f.play_regular_14,
            FontId::PlayRegular12 => &f.play_regular_12,
            FontId::PlayRegular16 => &f.play_regular_16,
            FontId::PlayBold18 => &f.play_bold_18,
            FontId::UbuntuMedium16 => &f.ubuntu_medium_16,
            FontId::UbuntuMedium14 => &f.ubuntu_medium_14,
            FontId::RobotoRegular13 => &f.roboto_regular_13,
            FontId::RobotoBold14 => &f.roboto_bold_14,
            FontId::RobotoRegular24 => &f.roboto_regular_24,
        }
    }
}

/// What an element's handlers get.
pub struct ElemCtx<'c, 'a> {
    pub ctx: &'c mut Ctx<'a>,
    /// `mc.currentScreen instanceof HudLayoutEditorGui`: false while a
    /// screen the editor opened is drawn over it.
    pub in_editor: bool,
    /// What the element asked of the editor, in order.
    pub requests: Vec<Request>,
}

impl<'c, 'a> ElemCtx<'c, 'a> {
    pub fn new(ctx: &'c mut Ctx<'a>, in_editor: bool) -> Self {
        ElemCtx {
            ctx,
            in_editor,
            requests: Vec::new(),
        }
    }

    pub fn request(&mut self, r: Request) {
        self.requests.push(r);
    }

    /// `GlobalSettings.darkMode`.
    pub fn dark(&self) -> bool {
        self.ctx.cb.global.bool(global::DARK_MODE)
    }

    /// [`fps_transition_speed`] at the current frame rate.
    pub fn fps_transition_speed(&self, f: f32) -> f32 {
        fps_transition_speed(f, self.ctx.fps)
    }
}

/// `AbstractModulesGuiElement`'s fields: a box in CheatBreaker units,
/// moved down by `y_offset` inside a scrolled list, and the `scale` from
/// units to GUI pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bounds {
    pub scale: f32,
    pub y_offset: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Bounds {
    pub fn new(scale: f32) -> Self {
        Bounds {
            scale,
            ..Default::default()
        }
    }

    /// `setDimensions`.
    pub fn set_dimensions(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.x = x;
        self.y = y;
        self.width = width;
        self.height = height;
    }

    /// `isMouseInside` without its `currentScreen` check: the edges are
    /// outside.
    pub fn contains(&self, mouse_x: i32, mouse_y: i32) -> bool {
        let (mx, my, s) = (mouse_x as f32, mouse_y as f32, self.scale);
        mx > self.x as f32 * s
            && mx < (self.x + self.width) as f32 * s
            && my > (self.y + self.y_offset) as f32 * s
            && my < (self.y + self.height + self.y_offset) as f32 * s
    }
}

/// `AbstractModulesGuiElement`.
pub trait Element {
    fn bounds(&self) -> &Bounds;
    fn bounds_mut(&mut self) -> &mut Bounds;

    /// `setDimensions`.
    fn set_dimensions(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.bounds_mut().set_dimensions(x, y, width, height);
    }

    /// `handleDrawElement(mouseX, mouseY, partialTicks)`; the mouse is in
    /// GUI pixels.
    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        partial: f32,
    );

    /// `handleMouseClick(mouseX, mouseY, button)`.
    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32);

    /// `handleElementMouseClicked(x, y, button, flag)`.
    fn element_mouse_clicked(
        &mut self,
        _cx: &mut ElemCtx,
        _x: f32,
        _y: f32,
        _button: i32,
        _flag: bool,
    ) -> bool {
        false
    }

    /// `handleElementUpdate`.
    fn update(&mut self, _cx: &mut ElemCtx) {}

    /// `handleElementClose`.
    fn close(&mut self, _cx: &mut ElemCtx) {}

    /// `keyTyped(c, keyCode)`: the typed character (`'\0'` for none) and
    /// the LWJGL key code.
    fn key_typed(&mut self, _cx: &mut ElemCtx, _c: char, _key: i32) {}

    /// `isMouseInside`.
    fn is_mouse_inside(&self, cx: &ElemCtx, mouse_x: i32, mouse_y: i32) -> bool {
        cx.in_editor && self.bounds().contains(mouse_x, mouse_y)
    }

    /// `onScroll(int)`: the mouse wheel.
    fn on_scroll(&mut self, _n: i32) {}

    /// `getHeight`.
    fn height(&self) -> i32 {
        self.bounds().height
    }
}

/// `AbstractModulesGuiElement.shouldHide`: a setting above the
/// "Customization Level", or whose condition fails, is not shown.
pub fn should_hide(cb: &Cb, owner: Owner, setting: &Setting) -> bool {
    if let Some(level) = setting.level {
        let current = cb.global.str(global::CUSTOMIZATION_LEVEL);
        if current == "Simple" && level != Level::Simple {
            return true;
        }
        if current == "Medium" && level != Level::Simple && level != Level::Medium {
            return true;
        }
    }
    !cb.condition_met(owner, setting)
}

/// `AbstractScrollableElement`'s scrolling: the eased wheel, the
/// translation of the list and the scrollbar along the right edge.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scroll {
    /// `startPosition`: wheel movement not applied yet.
    pub start_position: f64,
    pub scroll_amount: i32,
    /// `scrollHeight`: the height of everything in the list.
    pub scroll_height: i32,
    pub x2: i32,
    pub y2: i32,
    /// `bottom`: set by the first `onGuiDraw`; the clamp in `onScroll`
    /// waits for it.
    pub bottom: bool,
    /// `hovering`: the thumb is held.
    pub hovering: bool,
    scroll_position: f32,
}

impl Scroll {
    /// The constructor's `x2 = x; y2 = y`.
    pub fn new(x: i32, y: i32) -> Self {
        Scroll {
            x2: x,
            y2: y,
            ..Default::default()
        }
    }

    /// The track's length, `scrollHeight`, the thumb's share in percent,
    /// its length and its offset.
    fn metrics(&self, b: &Bounds) -> (f64, f64, f64, f64, f64) {
        let d = (b.height - 10) as f64;
        let d2 = self.scroll_height as f64;
        let d3 = d / d2 * 100.0;
        let d4 = d / 100.0 * d3;
        let d5 = self.scroll_amount as f64 / 100.0 * d3;
        (d, d2, d3, d4, d5)
    }

    /// The mouse over the thumb (`bl4`) and over the track (`bl3`).
    fn over(&self, b: &Bounds, mouse_x: i32, mouse_y: i32) -> (bool, bool) {
        let (d, _, _, d4, d5) = self.metrics(b);
        let (s, sd) = (b.scale, b.scale as f64);
        let (mx, my) = (mouse_x as f32, mouse_y as f64);
        let in_x = mx > (b.x + b.width - 9) as f32 * s && mx < (b.x + b.width - 3) as f32 * s;
        let thumb =
            in_x && my > ((b.y + 11) as f64 - d5) * sd && my < ((b.y + 8) as f64 + d4 - d5) * sd;
        let track = in_x
            && (mouse_y as f32) > (b.y + 11) as f32 * s
            && my < ((b.y + 6) as f64 + d - 3.0) * sd;
        (thumb, track)
    }

    /// `AbstractScrollableElement.handleMouseClick`: grab the thumb.
    pub fn mouse_click(&mut self, b: &Bounds, mouse_x: i32, mouse_y: i32, button: i32) {
        let (thumb, track) = self.over(b, mouse_x, mouse_y);
        if button == 0 && track || thumb {
            self.hovering = true;
        }
    }

    /// `onScroll(mouseX, mouseY)`, the first thing a panel draws: apply a
    /// 25th of the pending wheel movement while the mouse is over the
    /// panel, clamp, then `glPushMatrix(); glTranslatef(0, scrollAmount, 0)`.
    pub fn begin(&mut self, l: &mut DrawList, b: &Bounds, mouse_inside: bool) {
        if mouse_inside {
            let d = java_round(self.start_position / 25.0);
            self.start_position -= d;
            if self.start_position != 0.0 {
                self.scroll_amount = (self.scroll_amount as f64 + d) as i32;
            }
        } else {
            self.start_position = 0.0;
        }
        if self.bottom {
            if self.scroll_amount < -self.scroll_height + b.height {
                self.scroll_amount = -self.scroll_height + b.height;
                self.start_position = 0.0;
            }
            if self.scroll_amount > 0 {
                self.scroll_amount = 0;
                self.start_position = 0.0;
            }
        }
        l.push();
        l.translate(0.0, self.scroll_amount as f32, 0.0);
    }

    /// `onGuiDraw(mouseX, mouseY)`, the last thing a panel draws: pop the
    /// translation, follow a held thumb, clamp and draw the scrollbar.
    /// `mouse_down` is `Mouse.isButtonDown(0)`.
    pub fn end(
        &mut self,
        l: &mut DrawList,
        b: &Bounds,
        mouse_x: i32,
        mouse_y: i32,
        mouse_down: bool,
    ) {
        self.bottom = true;
        l.pop();
        let tall = self.scroll_height > b.height;
        if self.hovering && !mouse_down {
            self.hovering = false;
        }
        let (d, d2, _, d4, d5) = self.metrics(b);
        if tall {
            let n3 = b.height;
            let (thumb, track) = self.over(b, mouse_x, mouse_y);
            let s = b.scale as f64;
            let my = mouse_y as f64;
            let below = ((b.y + 11) as f64 + d4 - d4 / 4.0 - d5) * s;
            let above = ((b.y + 11) as f64 + d4 / 4.0 - d5) * s;
            if self.hovering {
                if self.scroll_amount as f32 != self.scroll_position
                    && self.scroll_position as f64 != d4 / 2.0
                    && self.scroll_position as f64
                        != d4 / 2.0 + (-self.scroll_height) as f64 + n3 as f64
                {
                    if my > below {
                        self.scroll_amount = (self.scroll_amount as f64 - d2 / 70.0) as i32;
                    } else if my < above {
                        self.scroll_amount = (self.scroll_amount as f64 + d2 / 70.0) as i32;
                    }
                    self.scroll_position = self.scroll_amount as f32;
                } else if my > below || my < above {
                    self.scroll_position = 1.0;
                }
            }
            if self.scroll_amount < -self.scroll_height + n3 {
                self.scroll_amount = -self.scroll_height + n3;
                self.start_position = 0.0;
            }
            if self.scroll_amount > 0 {
                self.scroll_amount = 0;
                self.start_position = 0.0;
            }
            let right = (b.x + b.width) as f64;
            rounded_rect(
                l,
                right - 6.0,
                (b.y + 11) as f64,
                right - 4.0,
                (b.y + 6) as f64 + d - 3.0,
                2.0,
                if track && !thumb {
                    0x6F00_0000
                } else {
                    0x3F00_0000
                },
            );
            rounded_rect(
                l,
                right - 7.0,
                (b.y + 11) as f64 - d5,
                right - 3.0,
                (b.y + 8) as f64 + d4 - d5,
                4.0,
                if thumb || self.hovering {
                    0xFF02_40FF
                } else {
                    jc(-12418828)
                },
            );
        }
        if !tall && self.scroll_amount != 0 {
            self.scroll_amount = 0;
        }
    }

    /// `onScroll(int)`: the wheel, once the list is at least as tall as
    /// the panel.
    pub fn wheel(&mut self, b: &Bounds, n: i32) {
        if n != 0 && self.scroll_height >= b.height {
            self.start_position += (n / 2) as f64;
        }
    }
}

/// `AbstractScrollableElement`: one of the editor's panels.
pub trait ScrollPanel: Element {
    fn scroll(&self) -> &Scroll;
    fn scroll_mut(&mut self) -> &mut Scroll;
    /// `hasSettings(module)`; `module` indexes `Cb::modules`.
    fn has_settings(&self, cb: &Cb, module: usize) -> bool;
    /// `handleModuleMouseClick(module)`.
    fn module_mouse_click(&mut self, cx: &mut ElemCtx, module: usize);
}

/// `ModulesGuiButtonElement`: the editor's buttons ("Mods", the cog, the
/// profiles icon, the bottom-left row) and the panels' buttons. A label
/// naming a `.png` is an icon under `client/icons/`.
#[derive(Debug, Clone)]
pub struct ButtonElement {
    pub b: Bounds,
    pub color: u32,
    pub conflict: bool,
    pub small_icon: bool,
    pub medium_icon: bool,
    /// `optionString`.
    pub option: String,
    /// `scrollableElement`: the panel the button opens.
    pub panel: Option<Panel>,
    pub font: FontId,
    /// `moduleAllowedToAddToHud`.
    pub allowed: bool,
    timing: i32,
    background: bool,
}

impl ButtonElement {
    /// `new ModulesGuiButtonElement(font, scroll, string, x, y, width,
    /// height, color, scale)`.
    #[allow(clippy::too_many_arguments)] // mirrors the Java constructor
    pub fn with_font(
        font: FontId,
        panel: Option<Panel>,
        option: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        color: u32,
        scale: f32,
    ) -> Self {
        let mut b = Bounds::new(scale);
        b.set_dimensions(x, y, width, height);
        ButtonElement {
            b,
            color,
            conflict: false,
            small_icon: false,
            medium_icon: false,
            option: option.to_string(),
            panel,
            font,
            allowed: true,
            timing: 0,
            background: true,
        }
    }

    /// `new ModulesGuiButtonElement(scroll, string, x, y, width, height,
    /// color, scale)`: in `playBold22px`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        panel: Option<Panel>,
        option: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        color: u32,
        scale: f32,
    ) -> Self {
        Self::with_font(
            FontId::PlayBold22,
            panel,
            option,
            x,
            y,
            width,
            height,
            color,
            scale,
        )
    }

    /// The constructor's trailing `background` flag.
    pub fn with_background(mut self, background: bool) -> Self {
        self.background = background;
        self
    }

    /// `getWidth`.
    pub fn width(&self) -> i32 {
        self.b.width
    }

    /// `allowAddToHud`.
    pub fn allow_add_to_hud(&mut self, allowed: bool) {
        self.allowed = allowed;
    }
}

impl Element for ButtonElement {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        _partial: f32,
    ) {
        use theme::*;
        let over = self.is_mouse_inside(cx, mouse_x, mouse_y);
        let n3 = 120;
        let dark = cx.dark();
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        if over && self.allowed {
            if self.background {
                l.rect(
                    (x - 2) as f32,
                    (y - 2) as f32,
                    (x + w + 2) as f32,
                    (y + h + 2) as f32,
                    pick(dark, DARK_BACKGROUND_3, LIGHT_BACKGROUND_3),
                );
            }
            let f2 = cx.fps_transition_speed(790.0);
            self.timing = if (self.timing as f32 + f2) < n3 as f32 {
                (self.timing as f32 + f2) as i32
            } else {
                n3
            };
        } else if self.timing > 0 {
            let f2 = cx.fps_transition_speed(790.0);
            self.timing = if self.timing as f32 - f2 < 0.0 {
                0
            } else {
                (self.timing as f32 - f2) as i32
            };
        }
        if self.background {
            let c = if self.allowed {
                pick(dark, DARK_BACKGROUND, LIGHT_BACKGROUND)
            } else {
                pick(dark, DARK_BACKGROUND_2, LIGHT_BACKGROUND_2)
            };
            l.rect(x as f32, y as f32, (x + w) as f32, (y + h) as f32, c);
        }
        if self.timing > 0 {
            let f2 = self.timing as f32 / n3 as f32 * 100.0;
            let top = (y as f32 + (h as f32 - h as f32 * f2 / 100.0)) as i32;
            l.rect(
                x as f32,
                top as f32,
                (x + w) as f32,
                (y + h) as f32,
                self.color,
            );
        }
        if self.option.contains(".png") {
            let icon_scale = if self.small_icon { 3.5 } else { 8.0 };
            let icon_x = if self.medium_icon {
                x as f32 + 2.0
            } else if self.small_icon {
                (x as f64 + 1.6) as f32
            } else {
                (x + 6) as f32
            };
            let icon_y = if self.medium_icon {
                y as f32 + 2.0
            } else if self.small_icon {
                (y as f64 + 1.7) as f32
            } else {
                (y + 6) as f32
            };
            let tex = cx
                .ctx
                .texture(&format!("minecraft/client/icons/{}", self.option));
            let shade = if dark { 1.0 } else { 0.0 };
            let saved = l.color();
            l.set_color(shade, shade, shade, 0.473_684_22 * 0.949_999_9);
            render_icon(l, tex, icon_scale, icon_x, icon_y);
            l.set_color(saved[0], saved[1], saved[2], saved[3]);
        } else {
            let font = self.font.get(cx.ctx.fonts);
            let f2 = if self.font == FontId::PlayBold22 {
                2.0
            } else {
                0.545_454_56 * 0.916_666_7
            };
            let color = if self.conflict {
                11141120
            } else {
                pick(dark, DARK_TEXT, LIGHT_TEXT)
            };
            font.draw_centered(
                l,
                &self.option.to_uppercase(),
                (x + w / 2) as f32,
                (y + h / 2 - font.height()) as f32 + f2,
                color,
            );
        }
    }

    fn mouse_click(&mut self, _cx: &mut ElemCtx, _mouse_x: i32, _mouse_y: i32, _button: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_speed_follows_the_frame_rate() {
        assert_eq!(fps_transition_speed(790.0, 0), 790.0);
        assert!((fps_transition_speed(790.0, 59) - 790.0 / 60.0).abs() < 1e-4);
        assert_eq!(fps_transition_speed(790.0, 5000), 1.0);
    }

    #[test]
    fn math_round_takes_halves_up() {
        assert_eq!(java_round(2.5), 3.0);
        assert_eq!(java_round(-2.5), -2.0);
        assert_eq!(java_round(-2.4), -2.0);
        assert_eq!(java_round(-2.6), -3.0);
    }

    #[test]
    fn theme_colours_are_java_ints() {
        assert_eq!(theme::LIGHT_BACKGROUND, 0xFFF4_F4F4);
        assert_eq!(theme::pick(true, 1, 2), 1);
        assert_eq!(theme::pick(false, 1, 2), 2);
    }

    #[test]
    fn mouse_inside_scales_and_excludes_the_edges() {
        let mut b = Bounds::new(0.5);
        b.set_dimensions(100, 40, 60, 20);
        // 50..80 by 20..30 in GUI pixels.
        assert!(b.contains(51, 21));
        assert!(!b.contains(50, 21));
        assert!(!b.contains(80, 21));
        assert!(!b.contains(51, 30));
        b.y_offset = 20;
        assert!(!b.contains(51, 21));
        assert!(b.contains(51, 31));
    }

    #[test]
    fn the_wheel_eases_and_the_list_stays_in_range() {
        let mut b = Bounds::new(1.0);
        b.set_dimensions(0, 0, 370, 200);
        let mut s = Scroll::new(0, 0);
        s.scroll_height = 500;
        // A notch down: -120 / 2.
        s.wheel(&b, -120);
        assert_eq!(s.start_position, -60.0);
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        s.begin(&mut l, &b, true);
        // Math.round(-2.4) = -2.
        assert_eq!(s.scroll_amount, -2);
        assert_eq!(s.start_position, -58.0);
        s.end(&mut l, &b, 0, 0, false);
        assert!(s.bottom);
        s.scroll_amount = -400;
        s.begin(&mut l, &b, false);
        assert_eq!(s.scroll_amount, -300);
        assert_eq!(s.start_position, 0.0);
        s.end(&mut l, &b, 0, 0, false);
        // A short list snaps back to the top.
        s.scroll_height = 100;
        s.scroll_amount = -5;
        s.begin(&mut l, &b, false);
        s.end(&mut l, &b, 0, 0, false);
        assert_eq!(s.scroll_amount, 0);
    }

    #[test]
    fn the_wheel_does_nothing_for_a_short_list() {
        let mut b = Bounds::new(1.0);
        b.set_dimensions(0, 0, 370, 200);
        let mut s = Scroll::new(0, 0);
        s.scroll_height = 150;
        s.wheel(&b, -120);
        assert_eq!(s.start_position, 0.0);
    }

    #[test]
    fn clicking_the_track_grabs_the_thumb() {
        let mut b = Bounds::new(1.0);
        b.set_dimensions(0, 0, 370, 200);
        let mut s = Scroll::new(0, 0);
        s.scroll_height = 400;
        // x between 361 and 367, y on the track below the thumb.
        s.mouse_click(&b, 364, 150, 0);
        assert!(s.hovering);
        let mut s = Scroll::new(0, 0);
        s.scroll_height = 400;
        s.mouse_click(&b, 300, 150, 0);
        assert!(!s.hovering);
    }

    #[test]
    fn buttons_keep_the_java_constructor_defaults() {
        let b = ButtonElement::new(
            Some(Panel::Modules),
            "Mods",
            10,
            20,
            100,
            28,
            jc(-13916106),
            0.5,
        );
        assert_eq!(b.font, FontId::PlayBold22);
        assert!(b.allowed);
        assert_eq!(b.width(), 100);
        assert_eq!(b.b.scale, 0.5);
        let b = b.with_background(false);
        assert!(!b.background);
    }
}
