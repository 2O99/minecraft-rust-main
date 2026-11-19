//! CheatBreaker's title screens: `MainMenuBase` (panorama, top bar,
//! account, build string) and `MainMenu` (the default style).

use super::elements::{
    AccountList, AccountRow, Bounds, GradientTextButton, IconButtonElement, TextButtonElement,
    TextWithShadowButton,
};
use super::fade::{ColorFade, Fade, jc};
use super::panorama::{Panorama, START_ANGLE};
use super::render_util::{render_icon, rounded_rect};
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

/// The parts every CheatBreaker title screen shares.
pub struct MainMenuBase {
    panorama: Option<Panorama>,
    logo: TextureId,
    exit: IconButtonElement,
    language: IconButtonElement,
    accounts: AccountList,
    buttons: [TextButtonElement; 3],
    commit: TextWithShadowButton,
    credits: TextWithShadowButton,
    overlay: ColorFade,
    name_width: f32,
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

impl MainMenuBase {
    pub fn new() -> Self {
        MainMenuBase {
            panorama: None,
            logo: TextureId::WHITE,
            exit: IconButtonElement::new(4.0, TextureId::WHITE),
            language: IconButtonElement::new(6.0, TextureId::WHITE),
            accounts: AccountList::new("", TextureId::WHITE),
            buttons: [
                TextButtonElement::new("OPTIONS"),
                TextButtonElement::new("CHANGELOG"),
                TextButtonElement::new("COSMETICS"),
            ],
            commit: TextWithShadowButton::new(&build_info()),
            credits: TextWithShadowButton::new(COPYRIGHT),
            overlay: ColorFade::new(0x0F00_0000, jc(-16777216)),
            name_width: 0.0,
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
        self.logo = ctx.texture("minecraft/client/logo_42.png");
        self.exit.icon = ctx.texture("minecraft/client/icons/delete-64.png");
        self.language.icon = ctx.texture("minecraft/client/icons/globe-24.png");
        let head = ctx.texture("minecraft/client/defaults/steve.png");
        self.accounts.username = ctx.session.username.clone();
        self.accounts.head = head;
        self.accounts.rows = account_rows(ctx, head);
        // sessionNameWidth: the widest of the session's and the accounts'
        // names.
        let font = &ctx.fonts.roboto_regular_13;
        self.name_width =
            self.accounts
                .rows
                .iter()
                .map(|r| font.string_width(&r.display_name))
                .fold(font.string_width(&ctx.session.username), i32::max) as f32;

        let bold = &ctx.fonts.roboto_bold_14;
        let mut x = 0.0;
        for b in &mut self.buttons {
            let w = bold.string_width(&b.text) as f32;
            b.bounds = Bounds::new(124.0 + x, 6.0, w * 1.14, 20.0);
            x += w + 12.0;
        }
        let (w, h) = (self.width, self.height);
        self.exit.bounds = Bounds::new(w - 30.0, 7.0, 23.0, 17.0);
        self.language.bounds = Bounds::new(w / 2.0 - 13.0, h - 17.0, 26.0, 18.0);
        let play = &ctx.fonts.play_regular_18;
        self.commit.bounds = Bounds::new(
            5.0,
            h - 14.0,
            play.string_width(&self.commit.text) as f32,
            18.0,
        );
        let cw = play.string_width(COPYRIGHT) as f32;
        self.credits.bounds = Bounds::new(w - cw - 5.0, h - 14.0, cw, 18.0);
        let aw = AccountList::width_for(self.name_width);
        self.accounts
            .set_bounds(Bounds::new(w - 35.0 - aw, 7.0, aw, 17.0));
    }

    pub fn tick(&mut self) {
        ROTATION.fetch_add(1, Ordering::Relaxed);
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

    /// `MainMenuBase.drawMenu`.
    pub fn draw_menu(&mut self, l: &mut DrawList, ctx: &Ctx, mx: f32, my: f32) {
        let (w, h, now, fonts) = (self.width, self.height, ctx.now, ctx.fonts);
        l.gradient_rect(0.0, 0.0, w, h, 0x5FFF_FFFF, 0x2FFF_FFFF);
        l.gradient_rect(0.0, 0.0, w, 160.0, jc(-553648128), 0);
        let over_logo = mx < self.buttons[0].bounds.x && my < 30.0;
        let c = self.overlay.color(now, over_logo);
        fonts
            .roboto_regular_24
            .draw(l, "CheatBreaker", 37.0, 9.0, c);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        render_icon(l, self.logo, 10.0, 8.0, 6.0);
        fonts
            .roboto_regular_24
            .draw(l, "CheatBreaker", 36.0, 8.0, jc(-1));
        self.exit.draw(l, now, mx, my, true);
        self.language.draw(l, now, mx, my, true);
        // `(int)(scaleFactor * getScaleFactor())` pixels a unit.
        let pixels = (ctx.resolution().scale_factor as f32 * self.scale) as i32 as f32;
        self.accounts
            .draw(l, fonts, now, mx, my, true, pixels, h, ctx.display.1);
        for b in &mut self.buttons {
            b.draw(l, fonts, now, mx, my, true);
        }
        self.commit.draw(l, fonts, now, mx, my, true);
        self.credits.draw(l, fonts, now, mx, my, true);
    }

    /// `MainMenuBase.mouseClicked`.
    pub fn click(&mut self, ctx: &mut Ctx, mx: f32, my: f32, is_main_menu: bool) -> BaseClick {
        if let Some(i) = self.accounts.clicked(mx, my) {
            ctx.play("gui.button.press");
            let row = &self.accounts.rows[i];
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
        let hit = if self.exit.bounds.contains(mx, my) {
            BaseClick::Quit
        } else if self.buttons[0].bounds.contains(mx, my) {
            BaseClick::Options
        } else if self.language.bounds.contains(mx, my) {
            BaseClick::Language
        } else if self.buttons[2].bounds.contains(mx, my) {
            BaseClick::Cosmetics
        } else if self.commit.bounds.contains(mx, my) {
            BaseClick::Build
        } else if self.credits.bounds.contains(mx, my) {
            BaseClick::Credits
        } else if self.buttons[1].bounds.contains(mx, my) {
            BaseClick::Changelog
        } else if (8.0..=26.0).contains(&mx) && (6.0..=26.0).contains(&my) {
            BaseClick::SwitchMenu
        } else if mx < self.buttons[0].bounds.x && my < 30.0 && !is_main_menu {
            BaseClick::MainMenu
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
        BaseClick::Cosmetics => super::screens::not_ported("GuiCosmetics"),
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

/// `MainMenu`: the default CheatBreaker title screen.
pub struct MainMenu {
    base: MainMenuBase,
    outer_logo: TextureId,
    inner_logo: TextureId,
    singleplayer: GradientTextButton,
    multiplayer: GradientTextButton,
    logo_move_up: Fade,
    outer_rotation: Fade,
    background_fade: Fade,
}

impl MainMenu {
    pub fn new() -> Self {
        MainMenu {
            base: MainMenuBase::new(),
            outer_logo: TextureId::WHITE,
            inner_logo: TextureId::WHITE,
            singleplayer: GradientTextButton::new("SINGLEPLAYER"),
            multiplayer: GradientTextButton::new("MULTIPLAYER"),
            logo_move_up: Fade::min_max(750),
            outer_rotation: Fade::cosine(4000),
            background_fade: Fade::min_max(400),
        }
    }

    /// `isFromLoadingScreen`: the first main menu after start-up plays the
    /// logo transition.
    fn is_from_loading_screen(&self) -> bool {
        MENU_COUNTER.load(Ordering::Relaxed) == 1
    }

    fn draw_logo(&mut self, l: &mut DrawList, now: i64, x: f32, y: f32, mover: f32) {
        let size = 27.0;
        let x2 = x / 2.0 - size;
        let y2 = y / 2.0 - size - 35.0 * mover;
        l.push();
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.translate(x2, y2, 1.0);
        l.translate(size, size, size);
        l.rotate(180.0 * self.outer_rotation.amount(now), 0.0, 0.0, 1.0);
        l.translate(-size, -size, -size);
        render_icon(l, self.outer_logo, size, 0.0, 0.0);
        l.pop();
        render_icon(l, self.inner_logo, size, x2, y2);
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
        self.outer_logo = ctx.texture("minecraft/client/logo_255_outer.png");
        self.inner_logo = ctx.texture("minecraft/client/logo_108_inner.png");
        let (w, h) = (self.base.width, self.base.height);
        self.singleplayer.bounds = Bounds::new(w / 2.0 - 50.0, h / 2.0 + 5.0, 100.0, 12.0);
        self.multiplayer.bounds = Bounds::new(w / 2.0 - 50.0, h / 2.0 + 24.0, 100.0, 12.0);
        MENU_COUNTER.fetch_add(1, Ordering::Relaxed);
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        self.base.tick();
        let now = ctx.now;
        let from = self.is_from_loading_screen();
        if from && !self.logo_move_up.started() {
            self.logo_move_up.start(now);
        }
        if !((from && !self.logo_move_up.is_over(now)) || self.outer_rotation.started()) {
            self.background_fade.start(now);
            self.outer_rotation.start(now);
            self.outer_rotation.set_looping();
        }
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let (mx, my) = self.base.to_units(ui.ctx, mouse);
        let mut l = self.base.begin(ui);
        let ctx = &*ui.ctx;
        let now = ctx.now;
        self.base.draw_menu(&mut l, ctx, mx, my);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        self.singleplayer.draw(&mut l, ctx.fonts, now, mx, my, true);
        self.multiplayer.draw(&mut l, ctx.fonts, now, mx, my, true);
        let (w, h) = (self.base.width, self.base.height);
        let sp = self.singleplayer.bounds;
        let mp = self.multiplayer.bounds;
        l.rect(
            sp.x - 20.0,
            h / 2.0 - 80.0,
            sp.x + sp.w + 20.0,
            mp.y + mp.h + 14.0,
            0x2F00_0000,
        );
        let from = self.is_from_loading_screen();
        let f3 = if from {
            self.logo_move_up.amount(now)
        } else {
            1.0
        };
        if from {
            let a = 1.0 - self.background_fade.amount(now);
            l.rect(0.0, 0.0, w, h, color_f(1.0, 1.0, 1.0, a));
        }
        self.draw_logo(&mut l, now, w, h, f3);
        let f5 = w / 2.0 - 80.0;
        let f6 = h - 40.0;
        let a = (255.0 * (1.0 - f3.min(0.984))) as i32;
        ctx.fonts.ubuntu_medium_14.draw_centered(
            &mut l,
            "finished",
            w / 2.0,
            f6 - 11.0,
            color_i(208, 208, 208, a),
        );
        let a = (255.0 * (1.0 - f3)) as i32;
        rounded_rect(
            &mut l,
            f5 as f64,
            f6 as f64,
            (f5 + 160.0) as f64,
            (f6 + 10.0) as f64,
            8.0,
            color_i(218, 66, 83, a),
        );
        l.pop();
        merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), _button: u32) -> Action {
        let (mx, my) = self.base.to_units(ctx, mouse);
        let click = self.base.click(ctx, mx, my, true);
        if !matches!(click, BaseClick::Nothing) {
            return base_action(click);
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
