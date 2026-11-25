//! The HUD half of CheatBreaker's events: `GuiIngame.renderGameOverlay`
//! fires `PreviewDrawEvent` (while the HUD editor is open),
//! `GuiDrawBypassDebugEvent` and `GuiDrawEvent` after the vanilla overlay
//! and before the chat.

use crate::gui::Ctx;
use crate::gui::chat::GuiNewChat;
use crate::player::PlayerState;
use crate::scoreboard::Scoreboard;
use mc_render::DrawList;

/// What the HUD mods read from the game besides the player's state.
#[derive(Debug, Clone, Default)]
pub struct HudInfo {
    /// `Minecraft.debugFPS`.
    pub fps: u32,
    /// A `GuiChat` is open.
    pub chat_open: bool,
    /// `HudLayoutEditorGui`, `ModulePlaceGui` or `ProfileCreatorGui` is
    /// the current screen.
    pub editor_open: bool,
    /// `currentScreen instanceof HudLayoutEditorGui` alone: a mod hidden by
    /// "Temp Toggle HUD Keybind" still draws there.
    pub layout_editor_open: bool,
    /// `currentScreen instanceof ModulePlaceGui` (not ported yet, so
    /// never set).
    pub module_place_open: bool,
    /// `mc.currentScreen != null`.
    pub screen_open: bool,
    /// `currentScreen instanceof GuiContainer`.
    pub container_open: bool,
    /// `Keyboard.isKeyDown`: the LWJGL codes of the keys held, whatever
    /// the screen.
    pub keys_held: std::collections::HashSet<i32>,
    /// `Mouse.isButtonDown` for buttons 0–2, whatever the screen.
    pub mouse_held: [bool; 3],
    /// `MouseHelper.deltaX` / `deltaY`: how far the grabbed mouse moved
    /// this frame, right and down (nothing while the game is not focused).
    pub mouse_delta: [f32; 2],
    /// `keyBindForward.getIsKeyPressed()`.
    pub forward_pressed: bool,
    /// `mc.currentServerData.serverIP`, on a server.
    pub server: Option<String>,
    /// The joined server's stored icon (base64 PNG), which the server
    /// list made the `servers/<ip>/icon` texture of.
    pub server_icon: Option<String>,
    /// `mc.thePlayer` position (feet) and rotation, at the frame's partial
    /// tick.
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub sprinting: bool,
    pub sneaking: bool,
    /// `mc.thePlayer.capabilities.isFlying`.
    pub flying: bool,
    /// `mc.thePlayer.isRiding()`.
    pub riding: bool,
    /// `gameSettings.keyBindPlayerList.getIsKeyPressed()`.
    pub player_list_key: bool,
    /// `mc.isIntegratedServerRunning()`.
    pub integrated_server: bool,
    /// `thePlayer.sendQueue.playerInfoList`: each name and its
    /// `responseTime`.
    pub player_info: Vec<(String, i16)>,
    /// `thePlayer.sendQueue.currentServerMaxPlayers`.
    pub max_players: i32,
    /// The chat draws nothing: the HUD editor's "?" button is under the
    /// mouse (`helpButton.isMouseInside`).
    pub hides_chat: bool,
    /// `gameSettings.showDebugInfo`: the debug screen (F3) shows.
    pub show_debug: bool,
    /// The biome at the player's feet, in a loaded chunk.
    pub biome: Option<&'static str>,
    /// `mc.getSession().getUsername()`.
    pub username: String,
    /// The resource packs in use, top first (`ResourcePackRepository
    /// .getRepositoryEntries`), by file name.
    pub resource_packs: Vec<String>,
    /// `BossStatus.bossName` and `healthScale` while a boss shows.
    pub boss: Option<(String, f32)>,
    /// How many ender pearls the player threw (the Cooldowns mod's timer).
    pub pearls_thrown: u32,
    /// `thePlayer.experienceLevel`.
    pub xp_level: i32,
    /// The Zans Minimap's image while the mod is on.
    pub minimap: Option<super::mods::minimap::SharedMap>,
    /// The other players' names and positions (the minimap's radar).
    pub others: Vec<(String, [f64; 3])>,
}

impl HudInfo {
    /// The condition `GuiIngame` and the Player List mod show the list
    /// under: the key held, and a server, another player or a list
    /// objective (`list_objective`).
    pub fn shows_player_list(&self, list_objective: bool) -> bool {
        self.player_list_key
            && (!self.integrated_server || self.player_info.len() > 1 || list_objective)
    }
}

/// What a mod's draw handler gets: the HUD list in scaled units, the
/// screen context and the game's state.
pub struct Hud<'l, 'c, 'g> {
    pub list: &'l mut DrawList,
    pub ctx: &'c mut Ctx<'g>,
    pub player: Option<&'c PlayerState>,
    pub info: &'c HudInfo,
    /// `mc.theWorld.getScoreboard()`.
    pub scoreboard: &'c mut Scoreboard,
    /// `ScaledResolution.getScaledWidth/Height`.
    pub sw: i32,
    pub sh: i32,
    /// `CheatBreaker.getScaleFactor`.
    pub scale_factor: f32,
    /// `ingameGUI.getChatGUI()`, which the Chat mod draws on the HUD.
    pub chat: Option<&'c mut GuiNewChat>,
    /// `ingameGUI.getUpdateCounter()`.
    pub update_counter: i32,
}

impl Hud<'_, '_, '_> {
    /// `masterScale` of a mod.
    pub fn master_scale(&self, m: &super::module::Module) -> f32 {
        m.master_scale(&self.ctx.cb.global, self.scale_factor)
    }
}

/// The mods' part of `renderGameOverlay`: `PreviewDrawEvent` while the
/// editor is open, then `GuiDrawBypassDebugEvent`, and `GuiDrawEvent`
/// unless the debug screen shows (with "Show HUD while in debug view" off
/// and no editor open).
pub fn draw(
    list: &mut DrawList,
    ctx: &mut Ctx,
    player: Option<&PlayerState>,
    info: &HudInfo,
    scoreboard: &mut Scoreboard,
    chat: Option<&mut GuiNewChat>,
    update_counter: i32,
) {
    let res = ctx.resolution();
    let scale_factor = ctx
        .cb
        .scale_factor(ctx.settings.gui_scale, res.scale_factor);
    let mut modules = std::mem::take(&mut ctx.cb.modules);
    let order = ctx.cb.event_order.clone();
    {
        let mut hud = Hud {
            list,
            ctx,
            player,
            info,
            scoreboard,
            sw: res.width as i32,
            sh: res.height as i32,
            scale_factor,
            chat,
            update_counter,
        };
        if info.editor_open {
            for &i in &order {
                if let Some(m) = modules.get_mut(i) {
                    m.with_imp(|imp, m| imp.preview(m, &mut hud));
                }
            }
        }
        for &i in &order {
            if let Some(m) = modules.get_mut(i) {
                m.with_imp(|imp, m| imp.draw_bypass_debug(m, &mut hud));
            }
        }
        let shows = !info.show_debug
            || hud.ctx.cb.global.bool(super::global::SHOW_HUD_IN_DEBUG)
            || info.editor_open;
        if shows {
            for &i in &order {
                if let Some(m) = modules.get_mut(i) {
                    m.with_imp(|imp, m| imp.draw(m, &mut hud));
                }
            }
        }
    }
    ctx.cb.modules = modules;
}
