//! OptiFine's video sub-pages (`GuiDetailSettingsOF`,
//! `GuiQualitySettingsOF`, `GuiAnimationSettingsOF`,
//! `GuiPerformanceSettingsOF`, `GuiOtherSettingsOF`) and the hover tooltips
//! they share (`TooltipManager` + `TooltipProviderOptions`).

use super::options_screens::{Clicked, Control, Controls, save};
use super::select_world::YesNo;
use super::widgets::{View, default_background};
use super::{Action, Ctx, Screen, Ui};
use crate::options::Opt;
use mc_render::DrawList;

/// The pages, by the button id that opens each from `GuiVideoSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Details,
    Quality,
    Animations,
    Performance,
    Other,
}

impl Page {
    pub fn from_button(id: i32) -> Option<Page> {
        Some(match id {
            201 => Page::Details,
            202 => Page::Quality,
            211 => Page::Animations,
            212 => Page::Performance,
            222 => Page::Other,
            _ => return None,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Page::Details => "of.options.detailsTitle",
            Page::Quality => "of.options.qualityTitle",
            Page::Animations => "of.options.animationsTitle",
            Page::Performance => "of.options.performanceTitle",
            Page::Other => "of.options.otherTitle",
        }
    }

    /// The page's `enumOptions`.
    pub fn options(self) -> &'static [Opt] {
        use Opt::*;
        match self {
            Page::Details => &[
                Clouds,
                CloudHeight,
                Trees,
                Grass,
                Water,
                Rain,
                Sky,
                Stars,
                SunMoon,
                ShowCapes,
                FogFancy,
                FogStart,
                DepthFog,
                HeldItemTooltips,
                TranslucentBlocks,
                DroppedItems,
                Vignette,
            ],
            Page::Quality => &[
                MipmapLevels,
                MipmapType,
                AnisotropicFiltering,
                AaLevel,
                ClearWater,
                RandomMobs,
                BetterGrass,
                BetterSnow,
                CustomFonts,
                CustomColors,
                SwampColors,
                SmoothBiomes,
                ConnectedTextures,
                NaturalTextures,
                CustomSky,
            ],
            Page::Animations => &[
                AnimatedWater,
                AnimatedLava,
                AnimatedFire,
                AnimatedPortal,
                AnimatedRedstone,
                AnimatedExplosion,
                AnimatedFlame,
                AnimatedSmoke,
                VoidParticles,
                WaterParticles,
                RainSplash,
                PortalParticles,
                PotionParticles,
                DrippingWaterLava,
                AnimatedTerrain,
                AnimatedItems,
                AnimatedTextures,
                Particles,
            ],
            Page::Performance => &[
                SmoothFps,
                SmoothWorld,
                LoadFar,
                PreloadedChunks,
                ChunkUpdates,
                ChunkUpdatesDynamic,
                FastMath,
                LazyChunkLoading,
                FastRender,
            ],
            Page::Other => &[
                Lagometer,
                Profiler,
                ShowFps,
                AutosaveTicks,
                Weather,
                Time,
                UseFullscreen,
                FullscreenMode,
                Anaglyph,
            ],
        }
    }
}

/// `TooltipManager` with `TooltipProviderOptions`: after the mouse rests
/// within 5 units for 700 ms over an option control, the option's
/// `<key>.tooltip.N` lines are drawn in a box above or below the buttons.
#[derive(Debug, Clone, Default)]
pub struct Tooltips {
    last: (i32, i32),
    still_since: i64,
}

/// `TooltipProviderOptions.getTooltipLines`: up to ten lines.
pub fn tooltip_lines(i18n: &crate::i18n::I18n, key: &str) -> Vec<String> {
    (1..=10)
        .map_while(|n| i18n.template(&format!("{key}.tooltip.{n}")))
        .collect()
}

impl Tooltips {
    /// The timing half of `drawTooltips`: true once the mouse has rested
    /// within 5 units for 700 ms.
    pub fn ready(&mut self, ctx: &Ctx, mx: i32, my: i32) -> bool {
        if (mx - self.last.0).abs() > 5 || (my - self.last.1).abs() > 5 {
            self.last = (mx, my);
            self.still_since = ctx.now;
            return false;
        }
        ctx.now >= self.still_since + 700
    }

    /// `TooltipManager` with `TooltipProviderOptions`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        l: &mut DrawList,
        ctx: &Ctx,
        controls: &Controls,
        mx: i32,
        my: i32,
        w: i32,
        h: i32,
    ) {
        if !self.ready(ctx, mx, my) {
            return;
        }
        // GuiScreenOF.getSelectedButton: the first visible button under the
        // mouse; only option controls have tooltips.
        let Some(opt) = controls.0.iter().find_map(|c| {
            let (b, o) = match c {
                Control::Button(b, o) => (b, *o),
                Control::Slider(s, super::options_screens::SliderTarget::Opt(o)) => {
                    (&s.button, Some(*o))
                }
                Control::Slider(s, _) => (&s.button, None),
            };
            (b.visible && b.hovered(mx, my)).then_some(o)
        }) else {
            return;
        };
        let Some(opt) = opt else {
            return;
        };
        let x1 = w / 2 - 150;
        let mut y1 = h / 6 - 7;
        if my <= y1 + 98 {
            y1 += 105;
        }
        draw_tooltip(
            l,
            ctx,
            &tooltip_lines(ctx.i18n, opt.key()),
            (x1, y1, 300, 94),
            false,
        );
    }
}

/// The drawing half of `TooltipManager.drawTooltips`: an optional border
/// (`isRenderBorder`), the translucent box and the lines (red when a line
/// ends with "!").
pub fn draw_tooltip(
    l: &mut DrawList,
    ctx: &Ctx,
    lines: &[String],
    (x, y, w, h): (i32, i32, i32, i32),
    border: bool,
) {
    if lines.is_empty() {
        return;
    }
    let (x1, y1, x2, y2) = (x as f32, y as f32, (x + w) as f32, (y + h) as f32);
    if border {
        let c = 0xE080_8080;
        l.rect(x1, y1 - 1.0, x2, y1, c);
        l.rect(x1, y2, x2, y2 + 1.0, c);
        l.rect(x1 - 1.0, y1, x1, y2, c);
        l.rect(x2, y1, x2 + 1.0, y2, c);
    }
    l.rect(x1, y1, x2, y2, 0xE000_0000);
    for (i, line) in lines.iter().enumerate() {
        let col = if line.ends_with('!') {
            0xFF_2020
        } else {
            0xDD_DDDD
        };
        ctx.fonts.vanilla.draw_with_shadow(
            l,
            line,
            (x + 5) as f32,
            (y + 5 + i as i32 * 11) as f32,
            col,
        );
    }
}

/// One OptiFine settings page.
pub struct OfPage {
    page: Page,
    view: View,
    controls: Controls,
    tooltips: Tooltips,
}

impl OfPage {
    pub fn new(page: Page) -> Self {
        OfPage {
            page,
            view: View::default(),
            controls: Controls::default(),
            tooltips: Tooltips::default(),
        }
    }

    fn action(&mut self, ctx: &mut Ctx, c: Clicked) -> Action {
        let a = match c {
            Clicked::Button(200) => {
                save(ctx);
                return Action::Back;
            }
            Clicked::Button(210) if self.page == Page::Animations => {
                set_all_animations(ctx.settings, true);
                Action::None
            }
            Clicked::Button(211) if self.page == Page::Animations => {
                set_all_animations(ctx.settings, false);
                Action::None
            }
            Clicked::Button(210) if self.page == Page::Other => {
                save(ctx);
                return Action::Open(Box::new(YesNo::new(
                    ctx.tr("of.message.other.reset"),
                    String::new(),
                    ctx.tr("gui.yes"),
                    ctx.tr("gui.no"),
                    9999,
                )));
            }
            _ => Action::None,
        };
        // `setWorldAndResolution`: rebuild every label (the quality page
        // skips this for the AA slider, which re-labels itself).
        if !(self.page == Page::Quality && c == Clicked::Option(Opt::AaLevel)) {
            self.init(ctx);
        }
        a
    }
}

/// `GameSettings.setAllAnimations`.
pub fn set_all_animations(s: &mut crate::settings::GameSettings, on: bool) {
    use crate::of_options::OfVal;
    let anim = OfVal::Int(if on { 0 } else { 2 });
    s.set_of("ofAnimatedWater", anim);
    s.set_of("ofAnimatedLava", anim);
    for k in [
        "ofAnimatedFire",
        "ofAnimatedPortal",
        "ofAnimatedRedstone",
        "ofAnimatedExplosion",
        "ofAnimatedFlame",
        "ofAnimatedSmoke",
        "ofVoidParticles",
        "ofWaterParticles",
        "ofRainSplash",
        "ofPortalParticles",
        "ofPotionParticles",
        "ofDrippingWaterLava",
        "ofAnimatedTerrain",
        "ofAnimatedItems",
        "ofAnimatedTextures",
    ] {
        s.set_of(k, OfVal::Bool(on));
    }
    s.particles = if on { 0 } else { 2 };
}

impl Screen for OfPage {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let mut c: Vec<Control> = self
            .page
            .options()
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let i = i as i32;
                Control::option(
                    ctx,
                    *o,
                    w / 2 - 155 + i % 2 * 160,
                    h / 6 + 21 * (i / 2) - 12,
                )
            })
            .collect();
        let y = h / 6 + 168 + 11;
        match self.page {
            Page::Animations => {
                c.push(Control::button(
                    210,
                    w / 2 - 155,
                    y,
                    70,
                    20,
                    ctx.tr("of.options.animation.allOn"),
                ));
                c.push(Control::button(
                    211,
                    w / 2 - 155 + 80,
                    y,
                    70,
                    20,
                    ctx.tr("of.options.animation.allOff"),
                ));
                c.push(Control::button(
                    200,
                    w / 2 + 5,
                    y,
                    150,
                    20,
                    ctx.tr("gui.done"),
                ));
            }
            Page::Other => {
                c.push(Control::button(
                    210,
                    w / 2 - 100,
                    y - 44,
                    200,
                    20,
                    ctx.tr("of.options.other.reset"),
                ));
                c.push(Control::button(
                    200,
                    w / 2 - 100,
                    y,
                    200,
                    20,
                    ctx.tr("gui.done"),
                ));
            }
            _ => c.push(Control::button(
                200,
                w / 2 - 100,
                y,
                200,
                20,
                ctx.tr("gui.done"),
            )),
        }
        self.controls = Controls(c);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &ctx.tr(self.page.title()), w / 2, 15, 0xFFFFFF);
        self.controls.draw(&mut l, ctx, mx, my);
        self.tooltips
            .draw(&mut l, ctx, &self.controls, mx, my, w, h);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        match self.controls.click(ctx, mx, my, 1) {
            Some(c) => self.action(ctx, c),
            None => Action::None,
        }
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        self.controls.release(ctx);
        Action::None
    }

    /// `GuiOtherSettingsOF.confirmClicked`: reset on "Yes".
    fn confirm(&mut self, ctx: &mut Ctx, result: bool, id: i32) -> Action {
        if result && id == 9999 {
            ctx.settings.reset_settings();
            save(ctx);
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{I18n, parse_lang};
    use std::collections::HashMap;

    #[test]
    fn pages_list_the_reference_options() {
        assert_eq!(Page::Details.options().len(), 17);
        assert_eq!(Page::Quality.options().len(), 15);
        assert_eq!(Page::Animations.options().len(), 18);
        assert_eq!(Page::Performance.options().len(), 9);
        assert_eq!(Page::Other.options().len(), 9);
        assert_eq!(Page::from_button(201), Some(Page::Details));
        assert_eq!(Page::from_button(231), None, "shaders is its own screen");
    }

    #[test]
    fn tooltip_lines_stop_at_the_first_gap() {
        let mut m = HashMap::new();
        parse_lang(
            "of.options.CLOUDS.tooltip.1=Clouds\nof.options.CLOUDS.tooltip.2=  Fast\nof.options.CLOUDS.tooltip.4=x\n",
            &mut m,
        );
        let i = I18n::from_map(m);
        assert_eq!(tooltip_lines(&i, "of.options.CLOUDS"), ["Clouds", "  Fast"]);
        assert!(tooltip_lines(&i, "Grass").is_empty());
    }

    #[test]
    fn all_animations_off_and_on() {
        let mut s = crate::settings::GameSettings::default();
        set_all_animations(&mut s, false);
        assert_eq!(s.of_int("ofAnimatedWater"), 2);
        assert!(!s.of_bool("ofRainSplash"));
        assert_eq!(s.particles, 2);
        set_all_animations(&mut s, true);
        assert_eq!(s.of_int("ofAnimatedLava"), 0);
        assert!(s.of_bool("ofAnimatedTextures"));
        assert_eq!(s.particles, 0);
    }
}
