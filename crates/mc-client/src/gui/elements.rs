//! CheatBreaker main-menu elements (`ui/mainmenu`): `AbstractElement` and
//! the buttons built on it. Coordinates are CheatBreaker units.

use super::Fonts;
use super::fade::{ColorFade, Fade, jc};
use super::render_util::{box_with_outline, gradient_rect_with_outline, render_icon};
use mc_render::{DrawList, TextureId};

/// `AbstractElement`'s bounds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Bounds {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Bounds { x, y, w, h }
    }

    /// `isMouseInside` (exclusive edges).
    pub fn contains(&self, mx: f32, my: f32) -> bool {
        mx > self.x && mx < self.x + self.w && my > self.y && my < self.y + self.h
    }
}

/// `GradientTextButton`: SINGLEPLAYER / MULTIPLAYER.
pub struct GradientTextButton {
    pub text: String,
    pub bounds: Bounds,
    outline: ColorFade,
    top: ColorFade,
    bottom: ColorFade,
}

impl GradientTextButton {
    pub fn new(text: &str) -> Self {
        GradientTextButton {
            text: text.to_string(),
            bounds: Bounds::default(),
            outline: ColorFade::new(jc(-14277082), jc(-11493284)),
            top: ColorFade::new(jc(-13487566), jc(-10176146)),
            bottom: ColorFade::new(jc(-14013910), jc(-11164318)),
        }
    }

    pub fn draw(
        &mut self,
        l: &mut DrawList,
        fonts: &Fonts,
        now: i64,
        mx: f32,
        my: f32,
        enabled: bool,
    ) -> bool {
        let hover = enabled && self.bounds.contains(mx, my);
        let b = self.bounds;
        let (o, t, bt) = (
            self.outline.color(now, hover),
            self.top.color(now, hover),
            self.bottom.color(now, hover),
        );
        gradient_rect_with_outline(l, b.x, b.y, b.x + b.w, b.y + b.h, o, t, bt);
        fonts
            .roboto_regular_13
            .draw_centered(l, &self.text, b.x + b.w / 2.0, b.y + 2.0, jc(-1));
        self.bounds.contains(mx, my)
    }
}

/// `TextButtonElement`: OPTIONS / CHANGELOG / COSMETICS.
pub struct TextButtonElement {
    pub text: String,
    pub bounds: Bounds,
    color: ColorFade,
}

impl TextButtonElement {
    pub fn new(text: &str) -> Self {
        TextButtonElement {
            text: text.to_string(),
            bounds: Bounds::default(),
            color: ColorFade::new(jc(-1879048193), jc(-1)),
        }
    }

    pub fn draw(
        &mut self,
        l: &mut DrawList,
        fonts: &Fonts,
        now: i64,
        mx: f32,
        my: f32,
        enabled: bool,
    ) -> bool {
        let hover = self.bounds.contains(mx, my) && enabled;
        let c = self.color.color(now, hover);
        fonts
            .roboto_bold_14
            .draw(l, &self.text, self.bounds.x + 6.0, self.bounds.y + 6.0, c);
        self.bounds.contains(mx, my)
    }
}

/// `IconButtonElement`: the exit and language buttons.
pub struct IconButtonElement {
    pub icon: TextureId,
    pub icon_size: f32,
    pub bounds: Bounds,
    outline: ColorFade,
    top: ColorFade,
    bottom: ColorFade,
}

impl IconButtonElement {
    pub fn new(icon_size: f32, icon: TextureId) -> Self {
        IconButtonElement {
            icon,
            icon_size,
            bounds: Bounds::default(),
            outline: ColorFade::new(0x4FFF_FFFF, jc(-1353670564)),
            top: ColorFade::new(444_958_085, 1_063_565_678),
            bottom: ColorFade::new(444_958_085, 1_062_577_506),
        }
    }

    pub fn draw(&mut self, l: &mut DrawList, now: i64, mx: f32, my: f32, enabled: bool) -> bool {
        let hover = enabled && self.bounds.contains(mx, my);
        let b = self.bounds;
        let (o, t, bt) = (
            self.outline.color(now, hover),
            self.top.color(now, hover),
            self.bottom.color(now, hover),
        );
        gradient_rect_with_outline(l, b.x, b.y, b.x + b.w, b.y + b.h, o, t, bt);
        let saved = l.color();
        l.set_color(1.0, 1.0, 1.0, 1.444_444_4 * 0.553_846_2);
        let s = self.icon_size;
        render_icon(l, self.icon, s, b.x + b.w / 2.0 - s, b.y + b.h / 2.0 - s);
        l.set_color(saved[0], saved[1], saved[2], saved[3]);
        self.bounds.contains(mx, my)
    }
}

/// `TextWithShadowButton`: the build string and the copyright line.
pub struct TextWithShadowButton {
    pub text: String,
    pub bounds: Bounds,
    color: ColorFade,
}

impl TextWithShadowButton {
    pub fn new(text: &str) -> Self {
        TextWithShadowButton {
            text: text.to_string(),
            bounds: Bounds::default(),
            color: ColorFade::new(jc(-1879048193), 0xCFEE_EEEE),
        }
    }

    pub fn draw(
        &mut self,
        l: &mut DrawList,
        fonts: &Fonts,
        now: i64,
        mx: f32,
        my: f32,
        enabled: bool,
    ) -> bool {
        let c = self
            .color
            .color(now, self.bounds.contains(mx, my) && enabled);
        fonts
            .play_regular_18
            .draw_with_shadow(l, &self.text, self.bounds.x, self.bounds.y, c);
        self.bounds.contains(mx, my)
    }
}

/// One account in the list (`CBAccount`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    /// `getDisplayName`.
    pub display_name: String,
    /// The profile UUID without dashes; none for the row that signs in a
    /// new account.
    pub uuid: Option<String>,
    /// `getHeadIcon`.
    pub head: TextureId,
}

/// `AccountList`: the current account's head and name, top right, opening
/// on hover into the list of accounts to switch to.
pub struct AccountList {
    pub username: String,
    pub head: TextureId,
    pub bounds: Bounds,
    /// The collapsed height (`height2`).
    base_height: f32,
    outline: ColorFade,
    top: ColorFade,
    bottom: ColorFade,
    fade: Fade,
    interacting: bool,
    /// Height of the expanded selection box (`accountSelectionBoxHeight`).
    pub selection_height: f32,
    /// `mainMenuBase.getAccounts()`.
    pub rows: Vec<AccountRow>,
}

impl AccountList {
    pub fn new(username: &str, head: TextureId) -> Self {
        AccountList {
            username: username.to_string(),
            head,
            bounds: Bounds::default(),
            base_height: 0.0,
            outline: ColorFade::new(0x4FFF_FFFF, jc(-1353670564)),
            top: ColorFade::new(444_958_085, 1_063_565_678),
            bottom: ColorFade::new(444_958_085, 1_062_577_506),
            fade: Fade::min_max(300),
            interacting: false,
            selection_height: 12.0,
            rows: Vec::new(),
        }
    }

    /// `setWidthFromAccountString`.
    pub fn width_for(name_width: f32) -> f32 {
        22.0 + name_width + 10.0
    }

    /// `setElementSize`: the first size given is the collapsed one.
    pub fn set_bounds(&mut self, b: Bounds) {
        self.bounds = b;
        self.base_height = b.h;
        self.selection_height = (self.rows.len() as f32 * 16.0 + 12.0).min(120.0);
    }

    /// The top of row `i` (`yPosition + height2 + n * 16 - 8`, n from 1).
    fn row_top(&self, i: usize) -> f32 {
        self.bounds.y + self.base_height + (i as f32 + 1.0) * 16.0 - 8.0
    }

    /// Whether the pointer is over row `i`.
    fn over_row(&self, i: usize, mx: f32, my: f32) -> bool {
        let top = self.row_top(i);
        mx > self.bounds.x && mx < self.bounds.x + self.bounds.w && my > top && my < top + 16.0
    }

    /// `handleElementMouseClicked`: the row clicked, while the list is
    /// open.
    pub fn clicked(&self, mx: f32, my: f32) -> Option<usize> {
        if !self.fade.is_hovered() {
            return None;
        }
        (0..self.rows.len()).find(|&i| self.over_row(i, mx, my))
    }

    /// `pixels` is display pixels per unit, and `units_high` the screen's
    /// height in units, for the scissor box (`RenderUtil.startScissorBox`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        l: &mut DrawList,
        fonts: &Fonts,
        now: i64,
        mx: f32,
        my: f32,
        enabled: bool,
        pixels: f32,
        units_high: f32,
        display_height: u32,
    ) -> bool {
        let hover = enabled && self.bounds.contains(mx, my);
        let b = self.bounds;
        let (o, t, bt) = (
            self.outline.color(now, hover),
            self.top.color(now, hover),
            self.bottom.color(now, hover),
        );
        gradient_rect_with_outline(l, b.x, b.y, b.x + b.w, b.y + self.base_height, o, t, bt);
        let s = 6.0;
        render_icon(l, self.head, s, b.x + 4.0, b.y + self.base_height / 2.0 - s);
        fonts
            .roboto_regular_13
            .draw(l, &self.username, b.x + 22.0, b.y + 4.5, jc(-1342177281));
        let f = self
            .fade
            .in_out(now, self.bounds.contains(mx, my) && enabled);
        if self.fade.in_progress(now) {
            self.bounds.h = self.base_height + self.selection_height * f;
            self.interacting = true;
        } else if !self.bounds.contains(mx, my) {
            self.interacting = false;
        }
        if self.interacting {
            let t = 0.5;
            let bottom = self.bounds.y + self.bounds.h + t;
            let top = self.bounds.y + 5.0 + self.base_height;
            if bottom > top {
                box_with_outline(
                    l,
                    b.x + 1.0,
                    top,
                    b.x + b.w - 1.0,
                    bottom,
                    t,
                    0x4FFF_FFFF,
                    444_958_085,
                );
            }
            // startScissorBox(x, y + height2, x + width, y + height2 + 7 +
            // (height - height2 - 6) * fade): GL's box counts up from the
            // bottom of a screen `units_high` tall.
            let (x1, y1) = (b.x as i32, (b.y + self.base_height) as i32);
            let x2 = (b.x + b.w) as i32;
            let y2 = (b.y + self.base_height + 7.0 + (self.bounds.h - self.base_height - 6.0) * f)
                as i32;
            let gl_y = ((units_high as i32 - y2) as f32 * pixels) as i32;
            let h = ((y2 - y1) as f32 * pixels) as i32;
            let top_px = display_height as i32 - gl_y - h;
            l.set_scissor(Some([
                ((x1 as f32 * pixels) as i32).max(0) as u32,
                top_px.max(0) as u32,
                ((x2 - x1) as f32 * pixels).max(0.0) as u32,
                h.max(0) as u32,
            ]));
            let s = 6.0;
            for (i, row) in self.rows.iter().enumerate() {
                let hovered = enabled && self.over_row(i, mx, my);
                let top = self.row_top(i);
                l.set_color(
                    1.0,
                    1.0,
                    1.0,
                    if hovered {
                        1.0
                    } else {
                        0.814_814_8 * 0.859_090_9
                    },
                );
                render_icon(l, row.head, s, b.x + 4.0, top + 8.0 - s);
                fonts.roboto_regular_13.draw(
                    l,
                    &row.display_name,
                    b.x + 22.0,
                    top + 4.0,
                    if hovered { jc(-1) } else { jc(-1342177281) },
                );
            }
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.set_scissor(None);
        }
        self.bounds.contains(mx, my)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_edges_are_exclusive() {
        let b = Bounds::new(10.0, 10.0, 100.0, 12.0);
        assert!(b.contains(11.0, 11.0));
        assert!(!b.contains(10.0, 11.0));
        assert!(!b.contains(110.0, 11.0));
        assert!(!b.contains(50.0, 22.0));
    }

    #[test]
    fn account_width_matches_java() {
        assert_eq!(AccountList::width_for(40.0), 72.0);
    }

    #[test]
    fn the_account_box_grows_with_the_rows_up_to_its_limit() {
        let mut list = AccountList::new("Player", TextureId::WHITE);
        let row = |n: &str| AccountRow {
            display_name: n.into(),
            uuid: None,
            head: TextureId::WHITE,
        };
        list.rows = vec![row("a"), row("b")];
        list.set_bounds(Bounds::new(100.0, 7.0, 60.0, 17.0));
        assert_eq!(list.selection_height, 44.0);
        // Rows sit 16 units apart from 8 below the header.
        assert_eq!(list.row_top(0), 7.0 + 17.0 + 8.0);
        assert!(list.over_row(1, 120.0, 7.0 + 17.0 + 25.0));
        assert!(!list.over_row(0, 120.0, 7.0 + 17.0 + 25.0));
        // A closed list takes no clicks.
        assert_eq!(list.clicked(120.0, 7.0 + 17.0 + 25.0), None);
        list.rows = (0..10).map(|i| row(&i.to_string())).collect();
        list.set_bounds(Bounds::new(100.0, 7.0, 60.0, 17.0));
        assert_eq!(list.selection_height, 120.0);
    }
}
