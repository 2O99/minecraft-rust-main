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
    panorama: Option<Panorama>,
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
    Bounds::new(account.x, BAR_H + i as f32 * ROW_H, account.w, ROW_H)
}

impl MainMenuBase {
    pub fn new() -> Self {
        MainMenuBase {
            panorama: None,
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
            self.panorama = Some(Panorama::cheatbreaker(ctx));
        }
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
        let list = Bounds::new(
            self.account.x,
            0.0,
            self.account.w,
            BAR_H + self.rows.len() as f32 * ROW_H,
        );
        self.account.contains(mx, my) || (self.open && list.contains(mx, my))
    }

    /// The bar, the account list and the strings at the bottom.
    pub fn draw_menu(&mut self, l: &mut DrawList, ctx: &Ctx, mx: f32, my: f32) {
        let (w, now, fonts) = (self.width, ctx.now, ctx.fonts);
        self.open = self.over_accounts(mx, my);

        l.rect(0.0, 0.0, w, BAR_H, BAR);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        let lh = 13.0;
        render_icon_rect(l, self.wordmark, 9.0, (BAR_H - lh) / 2.0, lh * 600.0 / 356.0, lh);

        let link = &fonts.ubuntu_medium_14;
        let ty = (BAR_H - link.height() as f32) / 2.0 - 1.0;
        for (b, text) in [
            (self.options, "OPTIONS"),
            (self.language, "LANGUAGE"),
            (self.cosmetics, "COSMETICS"),
        ] {
            let c = if b.contains(mx, my) { 0xFFFF_FFFF } else { LINK };
            link.draw(l, text, b.x + 6.0, ty, c);
        }
        let over_exit = self.exit.contains(mx, my);
        let c = if over_exit { 0xFFFF_FFFF } else { LINK };
        link.draw(l, "EXIT", self.exit.x, ty, c);
        l.set_color(1.0, 1.0, 1.0, if over_exit { 1.0 } else { 0.72 });
        render_icon(l, self.exit_icon, 6.0, self.exit.x + self.exit.w - 13.0, BAR_H / 2.0 - 6.0);
        l.set_color(1.0, 1.0, 1.0, 1.0);

        // The account playing, and the others under it while open.
        let a = self.account;
        l.rect(a.x, 0.0, a.x + a.w, BAR_H, if self.open { ACCOUNT_OPEN } else { ACCOUNT });
        let name_font = &fonts.roboto_regular_13;
        let ny = (BAR_H - name_font.height() as f32) / 2.0 - 1.0;
        render_icon(l, self.head, 6.0, a.x + 12.0, BAR_H / 2.0 - 6.0);
        name_font.draw_centered(l, &self.username, a.x + 12.0 + (a.w - 12.0) / 2.0, ny, 0xFFFF_FFFF);
        if self.open {
            let playing = ctx.session.profile_id();
            for (i, row) in self.rows.iter().enumerate() {
                let r = row_bounds(a, i);
                let hovered = r.contains(mx, my);
                l.rect(r.x, r.y, r.x + r.w, r.y + r.h, if hovered { ACCOUNT_OPEN } else { ROW });
                let current = row.uuid.is_some() && row.uuid == playing;
                if current {
                    l.rect(r.x, r.y, r.x + 1.5, r.y + r.h, ACCENT_RED);
                }
                l.set_color(1.0, 1.0, 1.0, 1.0);
                if row.uuid.is_some() {
                    render_icon(l, row.head, 6.0, r.x + 12.0, r.y + r.h / 2.0 - 6.0);
                }
                let ink = if hovered || current { 0xFFFF_FFFF } else { 0xFFC8_C8C8 };
                name_font.draw_centered(
                    l,
                    &row.display_name,
                    r.x + 12.0 + (r.w - 12.0) / 2.0,
                    r.y + (r.h - name_font.height() as f32) / 2.0 - 1.0,
                    ink,
                );
            }
        }
        self.commit.draw(l, fonts, now, mx, my, true);
        self.credits.draw(l, fonts, now, mx, my, true);
    }

    /// `MainMenuBase.mouseClicked`.
    pub fn click(&mut self, ctx: &mut Ctx, mx: f32, my: f32, _is_main_menu: bool) -> BaseClick {
        if self.open {
            let account = self.account;
            if let Some(i) = (0..self.rows.len()).find(|&i| row_bounds(account, i).contains(mx, my)) {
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
        let hit = if self.exit.contains(mx, my) {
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
    match t {
        MenuType::Main => Some(Box::new(MainMenu::new())),
        other => super::screens::title_screen(other),
    }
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
        l.rect(b.x, b.y, b.x + b.w, b.y + b.h, if over { 0xFF3A_3A3A } else { 0xFF2B_2B2B });
        let f = &fonts.ubuntu_medium_14;
        let ink = if over { 0xFFFF_FFFF } else { 0xFFD2_D2D2 };
        f.draw_centered(l, self.text, b.x + b.w / 2.0, b.y + (b.h - f.height() as f32) / 2.0 - 1.0, ink);
    }
}

/// The CheatBreaker title screen, as in 2017: a light panel in the middle
/// with the logo in its ring, "Singleplayer" and "Multiplayer".
pub struct MainMenu {
    base: MainMenuBase,
    logo: TextureId,
    panel: Bounds,
    singleplayer: PanelButton,
    multiplayer: PanelButton,
    /// The white the loading screen ends on, fading out.
    background_fade: Fade,
}

impl MainMenu {
    pub fn new() -> Self {
        MainMenu {
            base: MainMenuBase::new(),
            logo: TextureId::WHITE,
            panel: Bounds::default(),
            singleplayer: PanelButton {
                text: "Singleplayer",
                bounds: Bounds::default(),
            },
            multiplayer: PanelButton {
                text: "Multiplayer",
                bounds: Bounds::default(),
            },
            background_fade: Fade::min_max(400),
        }
    }

    /// The first main menu after start-up fades in from white.
    fn is_from_loading_screen(&self) -> bool {
        MENU_COUNTER.load(Ordering::Relaxed) == 1
    }
}

impl Default for MainMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for MainMenu {
    fn init(&mut self, ctx: &mut Ctx) {
        self.base.init(ctx);
        self.logo = ctx.texture("minecraft/client/logo_redblack_circle.png");
        let (w, h) = (self.base.width, self.base.height);
        let pw = (w * 0.227).max(130.0);
        self.panel = Bounds::new(w / 2.0 - pw / 2.0, h * 0.193, pw, h * 0.42);
        let bw = pw - 14.0;
        let bh = h * 0.066;
        let x = w / 2.0 - bw / 2.0;
        self.singleplayer.bounds = Bounds::new(x, h * 0.4475, bw, bh);
        self.multiplayer.bounds = Bounds::new(x, h * 0.4475 + bh + h * 0.011, bw, bh);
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
        let ctx = &*ui.ctx;
        let now = ctx.now;
        let (w, h) = (self.base.width, self.base.height);

        // The panel: a light frame and a lighter, see-through inside.
        let p = self.panel;
        l.rect(p.x - 1.5, p.y - 1.5, p.x + p.w + 1.5, p.y + p.h + 1.5, 0xB4D0_D0D0);
        l.rect(p.x, p.y, p.x + p.w, p.y + p.h, 0xC8E8_E8E8);
        let d = h * 0.146;
        l.set_color(1.0, 1.0, 1.0, 1.0);
        render_icon_rect(&mut l, self.logo, w / 2.0 - d / 2.0, p.y + h * 0.045, d, d);
        self.singleplayer.draw(&mut l, ctx.fonts, mx, my);
        self.multiplayer.draw(&mut l, ctx.fonts, mx, my);

        // Drawn last, so the account list opens over the panel.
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

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), _button: u32) -> Action {
        let (mx, my) = self.base.to_units(ctx, mouse);
        let click = self.base.click(ctx, mx, my, true);
        if !matches!(click, BaseClick::Nothing) {
            return base_action(click);
        }
        // The open account list covers the panel.
        if self.base.open {
            return Action::None;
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
