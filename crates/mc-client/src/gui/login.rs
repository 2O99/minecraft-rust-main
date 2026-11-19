//! Signing an account in with Microsoft (see [`crate::auth`]): what the
//! launcher does before it starts the reference client, done here for
//! the accounts CheatBreaker's account list switches to. The screen shows
//! the code to enter on Microsoft's page, waits for the sign-in in the
//! browser, saves the account and plays as it (`Minecraft.setSession`).

use super::select_world::{draw_buttons, pressed_button};
use super::widgets::{Button, View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::accounts::{Account, AccountStore};
use crate::auth::{self, AuthError, DeviceCode, Poll, Step};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const OPEN_PAGE: i32 = 0;
const CANCEL: i32 = 1;
const RETRY: i32 = 2;

/// Where the sign-in is.
#[derive(Debug, Clone, PartialEq)]
enum State {
    /// Asking Microsoft for a code.
    Requesting,
    /// Waiting for the player to enter the code.
    Waiting(DeviceCode),
    /// Signed in to Microsoft; getting the Minecraft session.
    SigningIn(Step),
    /// Saved and ready to play as.
    Done(Account),
    Failed(String),
}

/// The sign-in screen.
pub struct MicrosoftLogin {
    view: View,
    /// The account picked in the list, if one was.
    expected: Option<String>,
    state: Arc<Mutex<State>>,
    cancelled: Arc<AtomicBool>,
    started: bool,
    /// The session has been handed over; the screen closes next.
    switched: bool,
    buttons: Vec<Button>,
    /// The failure text, wrapped to the screen.
    lines: Vec<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Open a web page in the desktop's browser (`Sys.openURL`).
fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let result = if cfg!(windows) {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/bin/open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = result {
        tracing::error!("could not open {url}: {e}");
    }
}

impl MicrosoftLogin {
    pub fn new(expected: Option<String>) -> Self {
        MicrosoftLogin {
            view: View::default(),
            expected,
            state: Arc::new(Mutex::new(State::Requesting)),
            cancelled: Arc::new(AtomicBool::new(false)),
            started: false,
            switched: false,
            buttons: Vec::new(),
            lines: Vec::new(),
        }
    }

    fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn start(&mut self, accounts: Arc<Mutex<AccountStore>>) {
        self.cancelled = Arc::new(AtomicBool::new(false));
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = State::Requesting;
        let state = self.state.clone();
        let cancelled = self.cancelled.clone();
        std::thread::Builder::new()
            .name("Microsoft Sign-in".into())
            .spawn(move || {
                let end = sign_in(&state, &cancelled, &accounts);
                if !cancelled.load(Ordering::Relaxed) {
                    *state.lock().unwrap_or_else(|e| e.into_inner()) = end;
                }
            })
            .ok();
    }
}

/// The sign-in thread: a device code, the wait for the player, the Xbox
/// and Minecraft steps, then the saved account.
fn sign_in(state: &Mutex<State>, cancelled: &AtomicBool, accounts: &Mutex<AccountStore>) -> State {
    let set = |s: State| *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    let failed = |e: AuthError| State::Failed(e.to_string());
    let http = match crate::http::Client::new() {
        Ok(h) => h,
        Err(e) => return State::Failed(e.to_string()),
    };
    let code = match auth::request_device_code(&http, now_ms()) {
        Ok(c) => c,
        Err(e) => return failed(e),
    };
    set(State::Waiting(code.clone()));
    let mut interval = code.interval;
    let mut network_errors = 0;
    let msa = loop {
        for _ in 0..interval * 10 {
            if cancelled.load(Ordering::Relaxed) {
                return State::Requesting;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if now_ms() > code.expires_at {
            return State::Failed("The code expired before the sign-in finished.".into());
        }
        match auth::poll_device_code(&http, &code) {
            Ok(Poll::Pending) => network_errors = 0,
            Ok(Poll::SlowDown) => interval += 5,
            Ok(Poll::Done(msa)) => break msa,
            // A dropped request is asked again a few times.
            Err(AuthError::Network { .. }) if network_errors < 5 => network_errors += 1,
            Err(e) => return failed(e),
        }
    };
    let signed = match auth::sign_in(&http, msa, now_ms(), |step| set(State::SigningIn(step))) {
        Ok(s) => s,
        Err(e) => return failed(e),
    };
    let account = Account::from_sign_in(&signed);
    let mut store = accounts.lock().unwrap_or_else(|e| e.into_inner());
    store.put(account.clone());
    store.active = Some(account.uuid.clone());
    if let Err(e) = store.save() {
        tracing::warn!("Could not save the accounts: {e}");
    }
    State::Done(account)
}

impl Screen for MicrosoftLogin {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let state = self.state();
        let (first, first_text) = match state {
            State::Failed(_) => (RETRY, "Try again".to_string()),
            _ => (OPEN_PAGE, "Open the sign-in page".to_string()),
        };
        let mut first_button = Button::wide(first, w / 2 - 100, h / 2 + 36, first_text);
        first_button.visible = matches!(state, State::Waiting(_) | State::Failed(_));
        self.buttons = vec![
            first_button,
            Button::wide(CANCEL, w / 2 - 100, h / 2 + 60, ctx.tr("gui.cancel")),
        ];
        self.lines = match &state {
            State::Failed(message) => ctx.fonts.vanilla.wrap(message, w - 50),
            _ => Vec::new(),
        };
        if !self.started {
            self.started = true;
            self.start(ctx.accounts.clone());
        }
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        // The buttons follow the state the thread has reached.
        let state = self.state();
        let shown = self.buttons.first().map(|b| (b.id, b.visible));
        let want = match state {
            State::Waiting(_) => (OPEN_PAGE, true),
            State::Failed(_) => (RETRY, true),
            _ => (OPEN_PAGE, false),
        };
        if shown != Some(want) || matches!(state, State::Failed(_)) && self.lines.is_empty() {
            self.init(ctx);
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let f = &ctx.fonts.vanilla;
        let gray = 0xA0A0A0;
        let title = match &self.expected {
            Some(name) => format!("Sign in to Microsoft as {name}"),
            None => "Sign in with a Microsoft account".to_string(),
        };
        f.draw_centered(&mut l, &title, w / 2, h / 2 - 70, 0xFFFFFF);
        match &state {
            State::Requesting => {
                f.draw_centered(&mut l, "Contacting Microsoft...", w / 2, h / 2 - 30, gray);
            }
            State::Waiting(code) => {
                let page = format!("Go to {}", code.verification_uri);
                f.draw_centered(&mut l, &page, w / 2, h / 2 - 45, 0xFFFFFF);
                f.draw_centered(&mut l, "and enter this code:", w / 2, h / 2 - 33, 0xFFFFFF);
                l.push();
                l.translate((w / 2) as f32, (h / 2 - 18) as f32, 0.0);
                l.scale(2.0, 2.0, 1.0);
                f.draw_centered(&mut l, &code.user_code, 0, 0, 0xFFFF55);
                l.pop();
                f.draw_centered(
                    &mut l,
                    "Waiting for the sign-in in the browser...",
                    w / 2,
                    h / 2 + 12,
                    gray,
                );
            }
            State::SigningIn(step) => {
                let text = match step {
                    Step::XboxLive => "Signing in to Xbox Live...",
                    Step::Minecraft => "Signing in to Minecraft...",
                    Step::Profile => "Reading the Minecraft profile...",
                };
                f.draw_centered(&mut l, text, w / 2, h / 2 - 30, gray);
            }
            State::Done(account) => {
                let text = format!("Signed in as {}", account.name);
                f.draw_centered(&mut l, &text, w / 2, h / 2 - 30, 0x55FF55);
            }
            State::Failed(_) => {
                f.draw_centered(&mut l, "The sign-in failed:", w / 2, h / 2 - 45, 0xFF5555);
                let mut y = h / 2 - 30;
                for line in &self.lines {
                    f.draw_centered(&mut l, line, w / 2, y, 0xFFFFFF);
                    y += f.font_height;
                }
            }
        }
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(OPEN_PAGE) => {
                if let State::Waiting(code) = self.state() {
                    open_url(&code.verification_uri);
                }
                Action::None
            }
            Some(RETRY) => {
                self.start(ctx.accounts.clone());
                self.init(ctx);
                Action::None
            }
            Some(CANCEL) => {
                self.cancelled.store(true, Ordering::Relaxed);
                Action::Back
            }
            _ => Action::None,
        }
    }

    fn key_typed(&mut self, _ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        if key == Key::Escape {
            self.cancelled.store(true, Ordering::Relaxed);
            return Action::Back;
        }
        Action::None
    }

    fn take_action(&mut self) -> Action {
        if self.switched {
            return Action::Back;
        }
        match self.state() {
            State::Done(account) => {
                self.switched = true;
                Action::SetSession(account.session())
            }
            _ => Action::None,
        }
    }
}
