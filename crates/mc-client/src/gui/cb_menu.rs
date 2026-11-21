//! CheatBreaker's title screens: `MainMenuBase` (panorama, top bar,
//! account, build string) and `MainMenu` (the default style).

use super::elements::{AccountRow, Bounds, TextWithShadowButton};
use super::fade::Fade;
use super::panorama::{Panorama, START_ANGLE};
use super::render_util::{render_icon, render_icon_rect};
use super::{Action, Ctx, Key, Screen, Ui};
use mc_render::{DrawList, TextureId};
use std::sync::atomic::{AtomicI32, Ordering};

/// `MainMenuBase.rotationAngle` (static: the panorama keeps turning across
/// menu changes).
static ROTATION: AtomicI32 = AtomicI32::new(START_ANGLE);
/// `MainMenu.menuCounter`: how many times a `MainMenu` was initialised.
static MENU_COUNTER: AtomicI32 = AtomicI32::new(0);

/// `CheatBreaker.getGitBuildVersion` etc.
pub fn build_info() -> String {
    let commit = env!("CB_GIT_COMMIT");
    let branch = env!("CB_GIT_BRANCH");
    let version = env!("CARGO_PKG_VERSION");
    if version.is_empty() || version == "Production" || version.to_lowercase() == branch {
        format!("CheatBreaker ({commit}/{branch})")
    } else {
        format!("CheatBreaker {version} ({commit}/{branch})")
    }
}

pub const COPYRIGHT: &str = "Copyright Mojang AB. Do not distribute!";

/// `java.awt.Color(r, g, b, a)` with float components.
fn color_f(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let c = |v: f32| ((v * 255.0 + 0.5) as u32) & 255;
    c(a) << 24 | c(r) << 16 | c(g) << 8 | c(b)
}

/// `java.awt.Color(r, g, b, a)` with int components.
#[cfg(test)]
fn color_i(r: u32, g: u32, b: u32, a: i32) -> u32 {
    (a.clamp(0, 255) as u32) << 24 | r << 16 | g << 8 | b
}

/// The menu styles of `MainMenuBase.MenuTypes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuType {
    Old,
    Main,
    Vanilla,
}

/// The height of the top bar, in CheatBreaker units.
const BAR_H: f32 = 24.0;
/// The height of a row of the account list.
const ROW_H: f32 = 22.0;
/// The top bar's ground, the account's and the list's.
const BAR: u32 = 0xE62D_2D2D;
const ACCOUNT: u32 = 0xF226_2626;
const ACCOUNT_OPEN: u32 = 0xFF1E_1E1E;
const ROW: u32 = 0xF22D_2D2D;
const LINK: u32 = 0xFFB9_B9B9;

/// The parts every CheatBreaker title screen shares, as the 2017 menu
/// draws them: the dark bar with the logo, "OPTIONS", "LANGUAGE", the
/// account (which opens the list of accounts to switch to) and "EXIT".
pub struct MainMenuBase {
    /// Which menu style draws the shared parts: the 2017 bar (`Old`),
    /// the 2018 one (`Main`) or none (`Vanilla`, only the strings at the
    /// bottom).
    pub style: MenuType,
    panorama: Option<Panorama>,
    /// The 2018 bar's logo.
    small_logo: TextureId,
    /// The 2018 bar's close button.
    close: Bounds,
    wordmark: TextureId,
    exit_icon: TextureId,
    /// The face of an account whose skin is not found (yet).
    steve: TextureId,
    head: TextureId,
    username: String,
    rows: Vec<AccountRow>,
    /// The account list stays open while the pointer is on it.
    open: bool,
    options: Bounds,
    language: Bounds,
    /// "COSMETICS": the port's cosmetics screen (`gui::cosmetics`).
    cosmetics: Bounds,
    account: Bounds,
    exit: Bounds,
    commit: TextWithShadowButton,
    credits: TextWithShadowButton,
    /// CheatBreaker units.
    pub width: f32,
    pub height: f32,
    /// The vanilla scaled size and the CheatBreaker scale factor.
    scaled: (f32, f32),
    scale: f32,
}

/// What a click on the shared parts asks for.
pub enum BaseClick {
    Quit,
    Options,
    Language,
    Cosmetics,
    Build,
    Credits,
    Changelog,
    SwitchMenu,
    MainMenu,
    /// `writeStringToBuffer(displayName)` for an account that is signed in:
    /// `Minecraft.setSession`.
    SwitchAccount(crate::session::Session),
    /// An account to sign in with Microsoft first (by its name, or a new
    /// one).
    SignIn(Option<String>),
    Nothing,
}

/// The rows of the account list: the launcher's accounts
/// (`MainMenuBase.loadAccounts`), the ones the port signed in with, then
/// the row that signs in another.
fn account_rows(ctx: &mut Ctx, head: TextureId) -> Vec<AccountRow> {
    let mut rows: Vec<AccountRow> = crate::accounts::launcher_accounts(ctx.game_dir)
        .into_iter()
        .map(|a| AccountRow {
            display_name: a.display_name,
            uuid: Some(a.uuid),
            head,
        })
        .collect();
    let store = ctx.accounts.lock().unwrap_or_else(|e| e.into_inner());
    for a in &store.accounts {
        if !rows
            .iter()
            .any(|r| r.uuid.as_deref() == Some(a.uuid.as_str()))
        {
            rows.push(AccountRow {
                display_name: a.name.clone(),
                uuid: Some(a.uuid.clone()),
                head,
            });
        }
    }
    rows.push(AccountRow {
        display_name: ADD_ACCOUNT.into(),
        uuid: None,
        head,
    });
    rows
}

/// The last row of the account list.
const ADD_ACCOUNT: &str = "+ Microsoft account";

/// Where row `i` of the account list goes, under the account's box.
fn row_bounds(account: Bounds, i: usize) -> Bounds {
    Bounds::new(
        account.x,
        account.y + account.h + i as f32 * ROW_H,
        account.w,
        ROW_H,
    )
}

/// The 2018 bar's height, and the height of its account and close boxes.
const BAR2_H: f32 = 36.0;
const BOX_H: f32 = 22.0;
/// The 2018 menu's pink.
pub const PINK: u32 = 0xFFE1_3A55;

/// A box with a thin light border and a dark see-through inside.
fn outlined(l: &mut DrawList, b: Bounds, fill: u32) {
    l.rect(b.x, b.y, b.x + b.w, b.y + b.h, 0x50FF_FFFF);
    l.rect(b.x + 1.0, b.y + 1.0, b.x + b.w - 1.0, b.y + b.h - 1.0, fill);
}

/// `texture` drawn `d` wide around (`cx`, `cy`), turned `deg` degrees.
fn spun(l: &mut DrawList, texture: TextureId, cx: f32, cy: f32, d: f32, deg: f32) {
    l.push();
    l.translate(cx, cy, 0.0);
    l.rotate(deg, 0.0, 0.0, 1.0);
    render_icon_rect(l, texture, -d / 2.0, -d / 2.0, d, d);
    l.pop();
}

/// How far the logo's ring has turned at `now` (ms): once every 12 s.
pub fn ring_angle(now: i64) -> f32 {
    (now.rem_euclid(12_000) as f32) * 360.0 / 12_000.0
}

impl MainMenuBase {
    pub fn new() -> Self {
        MainMenuBase {
            style: MenuType::Old,
            panorama: None,
            small_logo: TextureId::WHITE,
            close: Bounds::default(),
            wordmark: TextureId::WHITE,
            exit_icon: TextureId::WHITE,
            steve: TextureId::WHITE,
            head: TextureId::WHITE,
            username: String::new(),
            rows: Vec::new(),
            open: false,
            options: Bounds::default(),
            language: Bounds::default(),
            cosmetics: Bounds::default(),
            account: Bounds::default(),
            exit: Bounds::default(),
            commit: TextWithShadowButton::new(&build_info()),
            credits: TextWithShadowButton::new(COPYRIGHT),
            width: 0.0,
            height: 0.0,
            scaled: (0.0, 0.0),
            scale: 1.0,
        }
    }

    /// Convert display pixels to CheatBreaker units.
    pub fn to_units(&self, ctx: &Ctx, mouse: (f32, f32)) -> (f32, f32) {
        let res = ctx.resolution();
        let (mx, my) = res.mouse(ctx.display.0, ctx.display.1, mouse.0, mouse.1);
        (mx as f32 / self.scale, my as f32 / self.scale)
    }

    /// `setWorldAndResolution` + `initGui`.
    pub fn init(&mut self, ctx: &mut Ctx) {
        let res = ctx.resolution();
        self.scale = res.cb_scale();
        self.scaled = (res.width as f32, res.height as f32);
        self.width = res.width as f32 / self.scale;
        self.height = res.height as f32 / self.scale;
        if self.panorama.is_none() {
            // The 2018 menu turns CheatBreaker's own panorama; the 2017 and
            // vanilla ones the game's.
            self.panorama = Some(match self.style {
                MenuType::Main => Panorama::cheatbreaker(ctx),
                MenuType::Old | MenuType::Vanilla => Panorama::vanilla(ctx),
            });
        }
        self.small_logo = ctx.texture("minecraft/client/logo_42.png");
        self.wordmark = ctx.texture("minecraft/client/logo_white.png");
        self.exit_icon = ctx.texture("minecraft/client/icons/exit-64.png");
        self.steve = ctx.texture("minecraft/client/defaults/steve.png");
        self.head = self.steve;
        self.username = ctx.session.username.clone();
        self.rows = account_rows(ctx, self.steve);
        // Each account's own face, as its skin is found.
        let playing = ctx.session.profile_id();
        for uuid in self
            .rows
            .iter()
            .filter_map(|r| r.uuid.as_deref())
            .chain(playing.as_deref())
        {
            crate::heads::request(ctx.game_dir, uuid);
        }
        self.update_heads(ctx);

        let (w, h) = (self.width, self.height);
        let link = &ctx.fonts.ubuntu_medium_14;
        let ow = link.string_width("OPTIONS") as f32;
        let lw = link.string_width("LANGUAGE") as f32;
        self.options = Bounds::new(46.0, 0.0, ow + 12.0, BAR_H);
        self.language = Bounds::new(46.0 + ow + 12.0 + 6.0, 0.0, lw + 12.0, BAR_H);
        let cw = link.string_width("COSMETICS") as f32;
        self.cosmetics = Bounds::new(self.language.x + lw + 12.0 + 6.0, 0.0, cw + 12.0, BAR_H);
        let ew = link.string_width("EXIT") as f32;
        self.exit = Bounds::new(w - ew - 30.0, 0.0, ew + 26.0, BAR_H);
        // As wide as a fifth of the screen, or the widest name.
        let font = &ctx.fonts.roboto_regular_13;
        let widest = self
            .rows
            .iter()
            .map(|r| font.string_width(&r.display_name))
            .fold(font.string_width(&self.username), i32::max) as f32;
        let aw = (w * 0.2).max(widest + 50.0);
        self.account = Bounds::new(self.exit.x - 16.0 - aw, 0.0, aw, BAR_H);
        if self.style == MenuType::Main {
            // The 2018 bar: the logo and the name, the links, then the
            // account and a close button in outlined boxes on the right.
            let title = ctx.fonts.play_regular_22.string_width("CheatBreaker") as f32;
            let mut x = 40.0 + title + 22.0;
            for (b, text) in [
                (&mut self.options, "OPTIONS"),
                (&mut self.language, "LANGUAGE"),
                (&mut self.cosmetics, "COSMETICS"),
            ] {
                let tw = link.string_width(text) as f32;
                *b = Bounds::new(x, 0.0, tw + 12.0, BAR2_H);
                x += tw + 12.0 + 10.0;
            }
            let y = (BAR2_H - BOX_H) / 2.0;
            self.close = Bounds::new(w - 10.0 - BOX_H, y, BOX_H, BOX_H);
            let name = ctx.fonts.roboto_regular_13.string_width(&self.username) as f32;
            let aw = (name + 36.0).max(70.0);
            self.account = Bounds::new(self.close.x - 8.0 - aw, y, aw, BOX_H);
        }

        let play = &ctx.fonts.play_regular_18;
        self.commit.bounds = Bounds::new(
            5.0,
            h - 14.0,
            play.string_width(&self.commit.text) as f32,
            18.0,
        );
        let cw = play.string_width(COPYRIGHT) as f32;
        self.credits.bounds = Bounds::new(w - cw - 5.0, h - 14.0, cw, 18.0);
    }

    pub fn tick(&mut self, ctx: &mut Ctx) {
        ROTATION.fetch_add(1, Ordering::Relaxed);
        self.update_heads(ctx);
    }

    /// Upload the faces found since the last time, and give each row and
    /// the account playing its own (Steve's until it is found).
    fn update_heads(&mut self, ctx: &mut Ctx) {
        for (uuid, face) in crate::heads::take_ready() {
            let (w, h) = face.dimensions();
            ctx.textures.set_dynamic(
                &mut ctx.gpu,
                &crate::heads::location(&uuid),
                w,
                h,
                face.as_raw(),
            );
        }
        let steve = self.steve;
        let textures = &*ctx.textures;
        let face = |uuid: Option<&str>| {
            uuid.and_then(|u| textures.dynamic(&crate::heads::location(u)))
                .unwrap_or(steve)
        };
        for row in &mut self.rows {
            row.head = face(row.uuid.as_deref());
        }
        self.head = face(ctx.session.profile_id().as_deref());
    }

    /// `drawScreen` up to `drawMenu`: the panorama, then a list scaled to
    /// CheatBreaker units.
    pub fn begin(&mut self, ui: &mut Ui) -> DrawList {
        let (sw, sh) = self.scaled;
        let mut list = DrawList::new(ui.ctx.display.0, ui.ctx.display.1, sw, sh);
        if let Some(p) = self.panorama.as_mut() {
            p.rotation = ROTATION.load(Ordering::Relaxed);
            // MainMenuBase passes a partial tick of 1.0.
            p.render(&mut ui.passes, &mut list, sw, sh, 1.0);
        }
        list.push();
        list.scale(self.scale, self.scale, self.scale);
        list
    }

    /// Whether the pointer is on the account or on its open list.
    fn over_accounts(&self, mx: f32, my: f32) -> bool {
        if self.style == MenuType::Vanilla {
            return false;
        }
        let a = self.account;
        let list = Bounds::new(a.x, a.y, a.w, a.h + self.rows.len() as f32 * ROW_H);
        self.account.contains(mx, my) || (self.open && list.contains(mx, my))
    }

    /// The bar, the account list and the strings at the bottom.
    pub fn draw_menu(&mut self, l: &mut DrawList, ctx: &Ctx, mx: f32, my: f32) {
        let (now, fonts) = (ctx.now, ctx.fonts);
        self.open = self.over_accounts(mx, my);
        match self.style {
            MenuType::Old => self.draw_bar_2017(l, ctx, mx, my),
            MenuType::Main => self.draw_bar_2018(l, ctx, mx, my),
            MenuType::Vanilla => {}
        }
        if self.open {
            self.draw_accounts(l, ctx, mx, my);
        }
        self.commit.draw(l, fonts, now, mx, my, true);
        self.credits.draw(l, fonts, now, mx, my, true);
    }

    /// The 2018 bar: darker at the top, the logo and "CheatBreaker", grey
    /// links, and the account and close boxes.
    fn draw_bar_2018(&mut self, l: &mut DrawList, ctx: &Ctx, mx: f32, my: f32) {
        let (w, fonts) = (self.width, ctx.fonts);
        l.gradient_rect(0.0, 0.0, w, BAR2_H + 8.0, 0xB010_1010, 0x0010_1010);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        render_icon_rect(l, self.small_logo, 10.0, (BAR2_H - 22.0) / 2.0, 22.0, 22.0);
        let title = &fonts.play_regular_22;
        title.draw(
            l,
            "CheatBreaker",
            40.0,
            (BAR2_H - title.height() as f32) / 2.0 - 1.0,
            0xFFFF_FFFF,
        );
        let link = &fonts.ubuntu_medium_14;
        let ty = (BAR2_H - link.height() as f32) / 2.0 - 1.0;
        for (b, text) in [
            (self.options, "OPTIONS"),
            (self.language, "LANGUAGE"),
            (self.cosmetics, "COSMETICS"),
        ] {
            let c = if b.contains(mx, my) {
                0xFFFF_FFFF
            } else {
                LINK
            };
            link.draw(l, text, b.x + 6.0, ty, c);
        }
        let a = self.account;
        outlined(l, a, if self.open { 0xC01E_1E1E } else { 0x6014_1414 });
        l.set_color(1.0, 1.0, 1.0, 1.0);
        render_icon(l, self.head, 6.0, a.x + 6.0, a.y + a.h / 2.0 - 6.0);
        let name_font = &fonts.roboto_regular_13;
        name_font.draw_centered(
            l,
            &self.username,
            a.x + 18.0 + (a.w - 18.0) / 2.0,
            a.y + (a.h - name_font.height() as f32) / 2.0 - 1.0,
            0xFFFF_FFFF,
        );
        let c = self.close;
        let over = c.contains(mx, my);
        outlined(l, c, if over { 0xC0B0_2030 } else { 0x6014_1414 });
        // The cross: two turned bars.
        for deg in [45.0, -45.0] {
            l.push();
            l.translate(c.x + c.w / 2.0, c.y + c.h / 2.0, 0.0);
            l.rotate(deg, 0.0, 0.0, 1.0);
            l.rect(-6.0, -1.0, 6.0, 1.0, 0xFFFF_FFFF);
            l.pop();
        }
    }

    /// The 2017 bar: the wordmark, the links, the account and "EXIT".
    fn draw_bar_2017(&mut self, l: &mut DrawList, ctx: &Ctx, mx: f32, my: f32) {
        let (w, fonts) = (self.width, ctx.fonts);

        l.rect(0.0, 0.0, w, BAR_H, BAR);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        let lh = 13.0;
        render_icon_rect(
            l,
            self.wordmark,
            9.0,
            (BAR_H - lh) / 2.0,
            lh * 600.0 / 356.0,
            lh,
        );

        let link = &fonts.ubuntu_medium_14;
        let ty = (BAR_H - link.height() as f32) / 2.0 - 1.0;
        for (b, text) in [
            (self.options, "OPTIONS"),
            (self.language, "LANGUAGE"),
            (self.cosmetics, "COSMETICS"),
        ] {
            let c = if b.contains(mx, my) {
                0xFFFF_FFFF
            } else {
                LINK
            };
            link.draw(l, text, b.x + 6.0, ty, c);
        }
        let over_exit = self.exit.contains(mx, my);
        let c = if over_exit { 0xFFFF_FFFF } else { LINK };
        link.draw(l, "EXIT", self.exit.x, ty, c);
        l.set_color(1.0, 1.0, 1.0, if over_exit { 1.0 } else { 0.72 });
        render_icon(
            l,
            self.exit_icon,
            6.0,
            self.exit.x + self.exit.w - 13.0,
            BAR_H / 2.0 - 6.0,
        );
        l.set_color(1.0, 1.0, 1.0, 1.0);

        // The account playing, and the others under it while open.
        let a = self.account;
        l.rect(
            a.x,
            0.0,
            a.x + a.w,
            BAR_H,
            if self.open { ACCOUNT_OPEN } else { ACCOUNT },
        );
        let name_font = &fonts.roboto_regular_13;
        let ny = (BAR_H - name_font.height() as f32) / 2.0 - 1.0;
        render_icon(l, self.head, 6.0, a.x + 12.0, BAR_H / 2.0 - 6.0);
        name_font.draw_centered(
            l,
            &self.username,
            a.x + 12.0 + (a.w - 12.0) / 2.0,
            ny,
            0xFFFF_FFFF,
        );
    }

    /// The accounts to switch to, under the account.
    fn draw_accounts(&self, l: &mut DrawList, ctx: &Ctx, mx: f32, my: f32) {
        let (a, fonts) = (self.account, ctx.fonts);
        let name_font = &fonts.roboto_regular_13;
        {
            let playing = ctx.session.profile_id();
            for (i, row) in self.rows.iter().enumerate() {
                let r = row_bounds(a, i);
                let hovered = r.contains(mx, my);
                l.rect(
                    r.x,
                    r.y,
                    r.x + r.w,
                    r.y + r.h,
                    if hovered { ACCOUNT_OPEN } else { ROW },
                );
                let current = row.uuid.is_some() && row.uuid == playing;
                if current {
                    l.rect(r.x, r.y, r.x + 1.5, r.y + r.h, ACCENT_RED);
                }
                l.set_color(1.0, 1.0, 1.0, 1.0);
                if row.uuid.is_some() {
                    render_icon(l, row.head, 6.0, r.x + 12.0, r.y + r.h / 2.0 - 6.0);
                }
                let ink = if hovered || current {
                    0xFFFF_FFFF
                } else {
                    0xFFC8_C8C8
                };
                name_font.draw_centered(
                    l,
                    &row.display_name,
                    r.x + 12.0 + (r.w - 12.0) / 2.0,
                    r.y + (r.h - name_font.height() as f32) / 2.0 - 1.0,
                    ink,
                );
            }
        }
    }

    /// `MainMenuBase.mouseClicked`.
    pub fn click(&mut self, ctx: &mut Ctx, mx: f32, my: f32, _is_main_menu: bool) -> BaseClick {
        if self.open {
            let account = self.account;
            if let Some(i) = (0..self.rows.len()).find(|&i| row_bounds(account, i).contains(mx, my))
            {
                ctx.play("gui.button.press");
                let row = &self.rows[i];
                let Some(uuid) = row.uuid.as_deref() else {
                    return BaseClick::SignIn(None);
                };
                // writeStringToBuffer: the account already playing stays.
                if ctx.session.profile_id().as_deref() == Some(uuid) {
                    return BaseClick::Nothing;
                }
                let store = ctx.accounts.lock().unwrap_or_else(|e| e.into_inner());
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64);
                return match store.get(uuid) {
                    // A run-out token is renewed when a server asks for it.
                    Some(a) if !a.needs_renewal(now) || a.can_renew() => {
                        BaseClick::SwitchAccount(a.session())
                    }
                    _ => BaseClick::SignIn(Some(row.display_name.clone())),
                };
            }
        }
        let bar = self.style != MenuType::Vanilla;
        let exit = match self.style {
            MenuType::Main => self.close,
            _ => self.exit,
        };
        let hit = if !bar
            && !self.commit.bounds.contains(mx, my)
            && !self.credits.bounds.contains(mx, my)
        {
            return BaseClick::Nothing;
        } else if bar && exit.contains(mx, my) {
            BaseClick::Quit
        } else if self.options.contains(mx, my) {
            BaseClick::Options
        } else if self.language.contains(mx, my) {
            BaseClick::Language
        } else if self.cosmetics.contains(mx, my) {
            BaseClick::Cosmetics
        } else if self.commit.bounds.contains(mx, my) {
            BaseClick::Build
        } else if self.credits.bounds.contains(mx, my) {
            BaseClick::Credits
        } else {
            return BaseClick::Nothing;
        };
        ctx.play("gui.button.press");
        hit
    }

    /// Release GPU targets (`onGuiClosed`).
    pub fn close(&mut self, ctx: &mut Ctx) {
        if let Some(p) = self.panorama.take() {
            p.free(ctx);
        }
    }
}

/// CheatBreaker's red, for the account playing.
const ACCENT_RED: u32 = 0xFFE3_241F;

impl Default for MainMenuBase {
    fn default() -> Self {
        Self::new()
    }
}

/// Map a shared-part click to navigation. Screens not yet ported are
/// reported and ignored.
pub fn base_action(click: BaseClick) -> Action {
    match click {
        BaseClick::Quit => Action::Quit,
        BaseClick::Options => super::screens::options(),
        BaseClick::Language => super::screens::language(),
        BaseClick::SwitchMenu => match switch_menu(MenuType::Main) {
            Some(s) => Action::Replace(s),
            None => super::screens::not_ported("the next menu style"),
        },
        BaseClick::MainMenu => Action::Replace(Box::new(MainMenu::new())),
        BaseClick::Cosmetics => Action::Open(Box::new(super::cosmetics::CosmeticsScreen::new())),
        BaseClick::Build => super::screens::not_ported("BuildMenu"),
        BaseClick::Credits => super::screens::not_ported("GuiCreditsMenu"),
        BaseClick::Changelog => super::screens::not_ported("ChangelogMenu"),
        BaseClick::SwitchAccount(session) => Action::SetSession(session),
        BaseClick::SignIn(name) => Action::Open(Box::new(super::login::MicrosoftLogin::new(name))),
        BaseClick::Nothing => Action::None,
    }
}

/// `MainMenuBase.switchMenu`: OLD → MAIN → VANILLA → OLD.
pub fn switch_menu(current: MenuType) -> Option<Box<dyn Screen>> {
    let next = match current {
        MenuType::Old => MenuType::Main,
        MenuType::Main => MenuType::Vanilla,
        MenuType::Vanilla => MenuType::Old,
    };
    menu(next)
}

/// `MenuTypes.getMenu`.
pub fn menu(t: MenuType) -> Option<Box<dyn Screen>> {
    Some(Box::new(MainMenu::styled(t)))
}

/// A dark button of the panel in the middle.
struct PanelButton {
    text: &'static str,
    bounds: Bounds,
}

impl PanelButton {
    fn draw(&self, l: &mut DrawList, fonts: &super::Fonts, mx: f32, my: f32) {
        let b = self.bounds;
        let over = b.contains(mx, my);
        l.rect(
            b.x,
            b.y,
            b.x + b.w,
            b.y + b.h,
            if over { 0xFF3A_3A3A } else { 0xFF2B_2B2B },
        );
        let f = &fonts.ubuntu_medium_14;
        let ink = if over { 0xFFFF_FFFF } else { 0xFFD2_D2D2 };
        f.draw_centered(
            l,
            self.text,
            b.x + b.w / 2.0,
            b.y + (b.h - f.height() as f32) / 2.0 - 1.0,
            ink,
        );
    }
}

/// The menu style kept in the global "Current Menu" setting (0: 2017,
/// 1: 2018, 2: the vanilla one).
pub fn style_of(index: i32) -> MenuType {
    match index {
        0 => MenuType::Old,
        2 => MenuType::Vanilla,
        _ => MenuType::Main,
    }
}

/// The setting's value for a style.
pub fn style_index(t: MenuType) -> i32 {
    match t {
        MenuType::Old => 0,
        MenuType::Main => 1,
        MenuType::Vanilla => 2,
    }
}

/// The style after `t`, as the globe button switches: 2017 → 2018 →
/// vanilla → 2017.
pub fn next_style(t: MenuType) -> MenuType {
    match t {
        MenuType::Old => MenuType::Main,
        MenuType::Main => MenuType::Vanilla,
        MenuType::Vanilla => MenuType::Old,
    }
}

/// The vanilla style's button ids (`GuiMainMenu`'s).
const SINGLEPLAYER: i32 = 1;
const MULTIPLAYER: i32 = 2;
const OPTIONS: i32 = 0;
const QUIT: i32 = 4;

/// The CheatBreaker title screen in one of its styles: 2017 (a light panel
/// with the logo in its turning ring), 2018 (a dark panel and a pink
/// logo) or vanilla (the game's buttons under the logo). The globe at the
/// bottom switches between them.
pub struct MainMenu {
    /// `None` until `init` reads the "Current Menu" setting.
    style: Option<MenuType>,
    base: MainMenuBase,
    ring: TextureId,
    inner: TextureId,
    logo: TextureId,
    globe: TextureId,
    panel: Bounds,
    singleplayer: PanelButton,
    multiplayer: PanelButton,
    /// The globe that switches the style.
    switch: Bounds,
    /// The vanilla style's buttons, in vanilla units.
    buttons: Vec<super::widgets::Button>,
    /// The vanilla style's language button, in vanilla units.
    language: Bounds,
    /// The white the loading screen ends on, fading out.
    background_fade: Fade,
}

impl MainMenu {
    /// The style the settings say.
    pub fn new() -> Self {
        MainMenu {
            style: None,
            base: MainMenuBase::new(),
            ring: TextureId::WHITE,
            inner: TextureId::WHITE,
            logo: TextureId::WHITE,
            globe: TextureId::WHITE,
            panel: Bounds::default(),
            singleplayer: PanelButton {
                text: "Singleplayer",
                bounds: Bounds::default(),
            },
            multiplayer: PanelButton {
                text: "Multiplayer",
                bounds: Bounds::default(),
            },
            switch: Bounds::default(),
            buttons: Vec::new(),
            language: Bounds::default(),
            background_fade: Fade::min_max(400),
        }
    }

    /// A given style.
    pub fn styled(t: MenuType) -> Self {
        let mut m = Self::new();
        m.style = Some(t);
        m
    }

    fn style(&self) -> MenuType {
        self.style.unwrap_or(MenuType::Main)
    }

    /// The first main menu after start-up fades in from white.
    fn is_from_loading_screen(&self) -> bool {
        MENU_COUNTER.load(Ordering::Relaxed) == 1
    }

    /// Lay out the vanilla style (`GuiMainMenu.initGui`), in vanilla units.
    fn init_vanilla(&mut self, ctx: &Ctx) {
        use super::widgets::Button;
        let s = self.base.scale;
        let (w, h) = ((self.base.width * s) as i32, (self.base.height * s) as i32);
        let j = h / 4 + 48;
        self.buttons = vec![
            Button::wide(
                SINGLEPLAYER,
                w / 2 - 100,
                j,
                ctx.i18n.tr("menu.singleplayer"),
            ),
            Button::wide(
                MULTIPLAYER,
                w / 2 - 100,
                j + 24,
                ctx.i18n.tr("menu.multiplayer"),
            ),
            Button::new(
                OPTIONS,
                w / 2 - 100,
                j + 72 + 12,
                98,
                20,
                ctx.i18n.tr("menu.options"),
            ),
            Button::new(
                QUIT,
                w / 2 + 2,
                j + 72 + 12,
                98,
                20,
                ctx.i18n.tr("menu.quit"),
            ),
        ];
        self.language = Bounds::new((w / 2 - 124) as f32, (j + 72 + 12) as f32, 20.0, 20.0);
    }
}

impl Default for MainMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for MainMenu {
    fn init(&mut self, ctx: &mut Ctx) {
        let style = *self
            .style
            .get_or_insert_with(|| style_of(ctx.cb.global.int(crate::cb::global::CURRENT_MENU)));
        self.base.style = style;
        self.base.init(ctx);
        let (ring, inner) = match style {
            MenuType::Main => ("logo_255_outer", "logo_108_inner"),
            _ => ("logo_outer", "logo_inner"),
        };
        self.ring = ctx.texture(&format!("minecraft/client/{ring}.png"));
        self.inner = ctx.texture(&format!("minecraft/client/{inner}.png"));
        self.logo = ctx.texture("minecraft/client/logo_redblack_circle.png");
        self.globe = ctx.texture("minecraft/client/icons/globe-24.png");
        let (w, h) = (self.base.width, self.base.height);
        match style {
            MenuType::Old => {
                let pw = (w * 0.227).max(130.0);
                self.panel = Bounds::new(w / 2.0 - pw / 2.0, h * 0.193, pw, h * 0.42);
                let bw = pw - 14.0;
                let bh = h * 0.066;
                let x = w / 2.0 - bw / 2.0;
                self.singleplayer.bounds = Bounds::new(x, h * 0.4475, bw, bh);
                self.multiplayer.bounds = Bounds::new(x, h * 0.4475 + bh + h * 0.011, bw, bh);
            }
            MenuType::Main => {
                let pw = (w * 0.3).max(150.0);
                self.panel = Bounds::new(w / 2.0 - pw / 2.0, h * 0.21, pw, h * 0.47);
                let bw = pw * 0.72;
                let bh = (h * 0.045).max(11.0);
                let x = w / 2.0 - bw / 2.0;
                self.singleplayer.bounds = Bounds::new(x, h * 0.49, bw, bh);
                self.multiplayer.bounds = Bounds::new(x, h * 0.49 + bh + h * 0.03, bw, bh);
            }
            MenuType::Vanilla => self.init_vanilla(ctx),
        }
        self.singleplayer.text = if style == MenuType::Main {
            "SINGLEPLAYER"
        } else {
            "Singleplayer"
        };
        self.multiplayer.text = if style == MenuType::Main {
            "MULTIPLAYER"
        } else {
            "Multiplayer"
        };
        self.switch = Bounds::new(w / 2.0 - 13.0, h - 44.0, 26.0, 26.0);
        MENU_COUNTER.fetch_add(1, Ordering::Relaxed);
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        self.base.tick(ctx);
        if !self.background_fade.started() {
            self.background_fade.start(ctx.now);
        }
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let (mx, my) = self.base.to_units(ui.ctx, mouse);
        let mut l = self.base.begin(ui);
        let now = ui.ctx.now;
        let (w, h) = (self.base.width, self.base.height);
        let style = self.style();
        let angle = ring_angle(now);

        match style {
            MenuType::Old => {
                // The panel: a light frame and a lighter, see-through inside.
                let p = self.panel;
                l.rect(
                    p.x - 1.5,
                    p.y - 1.5,
                    p.x + p.w + 1.5,
                    p.y + p.h + 1.5,
                    0xB4D0_D0D0,
                );
                l.rect(p.x, p.y, p.x + p.w, p.y + p.h, 0xC8E8_E8E8);
                let d = h * 0.146;
                let (cx, cy) = (w / 2.0, p.y + h * 0.045 + d / 2.0);
                l.set_color(1.0, 1.0, 1.0, 1.0);
                spun(&mut l, self.ring, cx, cy, d, angle);
                spun(&mut l, self.inner, cx, cy, d * 0.8, 0.0);
                self.singleplayer.draw(&mut l, ui.ctx.fonts, mx, my);
                self.multiplayer.draw(&mut l, ui.ctx.fonts, mx, my);
            }
            MenuType::Main => {
                let p = self.panel;
                l.rect(p.x, p.y, p.x + p.w, p.y + p.h, 0x7014_1414);
                let d = h * 0.2;
                let (cx, cy) = (w / 2.0, p.y + h * 0.04 + d / 2.0);
                l.set_color(1.0, 1.0, 1.0, 1.0);
                spun(&mut l, self.ring, cx, cy, d, angle);
                spun(&mut l, self.inner, cx, cy, d, 0.0);
                for b in [&self.singleplayer, &self.multiplayer] {
                    let r = b.bounds;
                    let over = r.contains(mx, my);
                    outlined(&mut l, r, if over { 0xE03A_3A3A } else { 0xE022_2222 });
                    let f = &ui.ctx.fonts.roboto_regular_13;
                    f.draw_centered(
                        &mut l,
                        b.text,
                        r.x + r.w / 2.0,
                        r.y + (r.h - f.height() as f32) / 2.0 - 1.0,
                        if over { 0xFFFF_FFFF } else { 0xFFE6_E6E6 },
                    );
                }
            }
            MenuType::Vanilla => {
                // The logo where the game's title goes, and the game's
                // buttons, in vanilla units.
                let s = self.base.scale;
                l.pop();
                let (vmx, vmy) = ((mx * s) as i32, (my * s) as i32);
                let j = self.buttons.first().map_or(100, |b| b.y) as f32;
                let d = (j - 14.0).clamp(40.0, 110.0);
                l.set_color(1.0, 1.0, 1.0, 1.0);
                render_icon_rect(
                    &mut l,
                    self.logo,
                    w * s / 2.0 - d / 2.0,
                    (j - d) / 2.0 - 2.0,
                    d,
                    d,
                );
                for b in &self.buttons {
                    b.draw(&mut l, ui.ctx, vmx, vmy);
                }
                let lb = self.language;
                let over = lb.contains(vmx as f32, vmy as f32);
                let tex = ui.ctx.texture(super::widgets::WIDGETS);
                l.set_color(1.0, 1.0, 1.0, 1.0);
                l.bind(tex);
                l.textured_modal(
                    lb.x,
                    lb.y,
                    0.0,
                    if over { 126.0 } else { 106.0 },
                    20.0,
                    20.0,
                );
                l.bind(TextureId::WHITE);
                l.push();
                l.scale(s, s, s);
            }
        }

        // The globe that switches the style.
        let sw = self.switch;
        let over = sw.contains(mx, my);
        outlined(&mut l, sw, if over { 0xA02A_2A2A } else { 0x6014_1414 });
        l.set_color(1.0, 1.0, 1.0, if over { 1.0 } else { 0.8 });
        render_icon_rect(&mut l, self.globe, sw.x + 6.0, sw.y + 6.0, 14.0, 14.0);
        l.set_color(1.0, 1.0, 1.0, 1.0);

        // Drawn last, so the account list opens over the panel.
        let ctx = &*ui.ctx;
        self.base.draw_menu(&mut l, ctx, mx, my);
        if self.is_from_loading_screen() {
            let a = 1.0 - self.background_fade.amount(now);
            if a > 0.0 {
                l.rect(0.0, 0.0, w, h, color_f(1.0, 1.0, 1.0, a));
            }
        }
        l.pop();
        merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.base.to_units(ctx, mouse);
        let click = self.base.click(ctx, mx, my, true);
        if !matches!(click, BaseClick::Nothing) {
            return base_action(click);
        }
        // The open account list covers the panel.
        if self.base.open {
            return Action::None;
        }
        if self.switch.contains(mx, my) {
            ctx.play("gui.button.press");
            let next = next_style(self.style());
            ctx.cb.global.get_mut(crate::cb::global::CURRENT_MENU).value = style_index(next).into();
            ctx.cb.write_global();
            return Action::Replace(Box::new(MainMenu::styled(next)));
        }
        if self.style() == MenuType::Vanilla {
            let s = self.base.scale;
            let (vmx, vmy) = ((mx * s) as i32, (my * s) as i32);
            if self.language.contains(vmx as f32, vmy as f32) {
                ctx.play("gui.button.press");
                return super::screens::language();
            }
            return match super::select_world::pressed_button(ctx, &self.buttons, vmx, vmy, button) {
                Some(SINGLEPLAYER) => super::screens::select_world(),
                Some(MULTIPLAYER) => super::screens::multiplayer(),
                Some(OPTIONS) => super::screens::options(),
                Some(QUIT) => Action::Quit,
                _ => Action::None,
            };
        }
        if self.singleplayer.bounds.contains(mx, my) {
            ctx.play("gui.button.press");
            super::screens::select_world()
        } else if self.multiplayer.bounds.contains(mx, my) {
            ctx.play("gui.button.press");
            super::screens::multiplayer()
        } else {
            Action::None
        }
    }

    /// Escape does nothing on the main menu.
    fn key_typed(&mut self, _ctx: &mut Ctx, _key: Key, _ch: Option<char>) -> Action {
        Action::None
    }

    fn pauses_game(&self) -> bool {
        false
    }

    fn is_main_menu(&self) -> bool {
        true
    }

    fn removed(&mut self, ctx: &mut Ctx) {
        self.base.close(ctx);
    }
}

/// Append a finished list to the frame's list.
pub fn merge(into: &mut DrawList, from: DrawList) {
    let base = into.vertices.len() as u32;
    into.vertices.extend_from_slice(&from.vertices);
    into.commands
        .extend(from.commands.iter().cloned().map(|mut c| {
            c.first += base;
            c
        }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_string_names_commit_and_branch() {
        let s = build_info();
        assert!(s.starts_with("CheatBreaker "));
        assert!(s.contains(env!("CB_GIT_COMMIT")));
        assert!(s.ends_with(&format!("/{})", env!("CB_GIT_BRANCH"))));
    }

    #[test]
    fn java_colours() {
        assert_eq!(color_f(1.0, 1.0, 1.0, 1.0), 0xFFFF_FFFF);
        assert_eq!(color_f(1.0, 1.0, 1.0, 0.0), 0x00FF_FFFF);
        assert_eq!(color_i(208, 208, 208, 4), 0x04D0_D0D0);
    }

    #[test]
    fn merge_rebases_commands() {
        let mut a = DrawList::new(10, 10, 10.0, 10.0);
        a.rect(0.0, 0.0, 1.0, 1.0, 0xFFFFFFFF);
        let mut b = DrawList::new(10, 10, 10.0, 10.0);
        b.bind(TextureId(4));
        b.textured(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0);
        merge(&mut a, b);
        assert_eq!(a.commands.len(), 2);
        assert_eq!(a.commands[1].first, 6);
        assert_eq!(a.vertices.len(), 12);
    }

    #[test]
    fn menu_cycle_order() {
        // OLD → MAIN → VANILLA → OLD, as switchMenu wraps index 3 to OLD.
        let order = [MenuType::Old, MenuType::Main, MenuType::Vanilla];
        for (i, t) in order.iter().enumerate() {
            let next = match t {
                MenuType::Old => MenuType::Main,
                MenuType::Main => MenuType::Vanilla,
                MenuType::Vanilla => MenuType::Old,
            };
            assert_eq!(next, order[(i + 1) % 3]);
        }
    }
}
