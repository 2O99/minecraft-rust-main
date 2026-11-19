//! `GuiCreateWorld`.

use super::select_world::{draw_buttons, pressed_button};
use super::widgets::{Button, TextField, View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::level::{LevelInfo, NewWorld, parse_seed};
use crate::saves;
use mc_render::DrawList;

/// `WorldType.worldTypes`: (id, `getWorldTypeName`, `getCanBeCreated`,
/// `func_151357_h` — has an info line).
const WORLD_TYPES: [(usize, &str, bool, bool); 5] = [
    (0, "default", true, false),
    (1, "flat", true, false),
    (2, "largeBiomes", true, false),
    (3, "amplified", true, true),
    (8, "default_1_1", false, false),
];
const WORLD_TYPE_SLOTS: usize = 16;

fn world_type(id: usize) -> Option<(usize, &'static str, bool, bool)> {
    WORLD_TYPES.iter().copied().find(|t| t.0 == id)
}

/// The type id of a save's generator (`WorldInfo.getTerrainType`).
fn world_type_id(name: &str, version: i32) -> usize {
    match WORLD_TYPES
        .iter()
        .find(|t| t.1.eq_ignore_ascii_case(name))
        .map(|t| t.0)
    {
        Some(0) if version == 0 => 8,
        Some(id) => id,
        None => 0,
    }
}

/// `new Random().nextLong()`.
fn random_seed() -> i64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    // Random()'s seed: a uniquifier xor nanoTime.
    let mut r = mc_core::JavaRandom::new(
        8_682_522_807_148_012_i64.wrapping_mul(181_783_497_276_652_981) ^ nanos,
    );
    r.next_long()
}

/// `GuiCreateWorld`.
pub struct CreateWorld {
    view: View,
    /// A save to copy the settings of ("Re-Create"), applied on first init.
    recreate_from: Option<String>,
    initialised: bool,
    name_field: TextField,
    seed_field: TextField,
    /// `field_146336_i`: the save folder the name maps to.
    folder: String,
    /// `field_146342_r`: `survival`, `hardcore` or `creative`.
    mode: &'static str,
    map_features: bool,
    allow_commands: bool,
    /// `field_146339_u`: commands were toggled by hand.
    commands_toggled: bool,
    bonus_chest: bool,
    hardcore: bool,
    /// `field_146345_x`: Create was pressed.
    created: bool,
    /// `field_146344_y`: showing "More World Options".
    more: bool,
    world_type: usize,
    pub generator_options: String,
    name_text: String,
    seed_text: String,
    mode_line1: String,
    mode_line2: String,
    buttons: Vec<Button>,
}

impl CreateWorld {
    pub fn new(recreate_from: Option<String>) -> Self {
        CreateWorld {
            view: View::default(),
            recreate_from,
            initialised: false,
            name_field: TextField::new(0, 0, 200, 20),
            seed_field: TextField::new(0, 0, 200, 20),
            folder: String::new(),
            mode: "survival",
            map_features: true,
            allow_commands: false,
            commands_toggled: false,
            bonus_chest: false,
            hardcore: false,
            created: false,
            more: false,
            world_type: 0,
            generator_options: String::new(),
            name_text: String::new(),
            seed_text: String::new(),
            mode_line1: String::new(),
            mode_line2: String::new(),
            buttons: Vec::new(),
        }
    }

    fn button(&mut self, id: i32) -> &mut Button {
        self.buttons
            .iter_mut()
            .find(|b| b.id == id)
            .expect("GuiCreateWorld button")
    }

    /// `func_146318_a`: copy a save's settings.
    fn recreate(&mut self, ctx: &Ctx, info: &LevelInfo) {
        self.name_text = ctx
            .i18n
            .format("selectWorld.newWorld.copyOf", &[&info.name]);
        self.seed_text = info.seed.to_string();
        self.world_type = world_type_id(&info.generator, info.generator_version);
        self.generator_options = info.generator_options.clone();
        self.map_features = info.map_features;
        self.allow_commands = info.allow_commands;
        if info.hardcore {
            self.mode = "hardcore";
        } else if info.game_type == 0 || info.game_type == 2 {
            self.mode = "survival";
        } else if info.game_type == 1 {
            self.mode = "creative";
        }
    }

    /// `func_146314_g`.
    fn update_folder(&mut self, ctx: &Ctx) {
        self.folder =
            saves::folder_for_name(&saves::saves_dir(ctx.game_dir), &self.name_field.text);
    }

    fn on_off(ctx: &Ctx, on: bool) -> String {
        ctx.tr(if on { "options.on" } else { "options.off" })
    }

    /// `func_146319_h`: refresh the button labels.
    fn update_labels(&mut self, ctx: &Ctx) {
        let mode = self.mode;
        self.button(2).text = format!(
            "{} {}",
            ctx.tr("selectWorld.gameMode"),
            ctx.tr(&format!("selectWorld.gameMode.{mode}"))
        );
        self.mode_line1 = ctx.tr(&format!("selectWorld.gameMode.{mode}.line1"));
        self.mode_line2 = ctx.tr(&format!("selectWorld.gameMode.{mode}.line2"));
        let features = Self::on_off(ctx, self.map_features);
        self.button(4).text = format!("{} {features}", ctx.tr("selectWorld.mapFeatures"));
        let bonus = Self::on_off(ctx, self.bonus_chest && !self.hardcore);
        self.button(7).text = format!("{} {bonus}", ctx.tr("selectWorld.bonusItems"));
        let ty = world_type(self.world_type).map_or("default", |t| t.1);
        self.button(5).text = format!(
            "{} {}",
            ctx.tr("selectWorld.mapType"),
            ctx.tr(&format!("generator.{ty}"))
        );
        let commands = Self::on_off(ctx, self.allow_commands && !self.hardcore);
        self.button(6).text = format!("{} {commands}", ctx.tr("selectWorld.allowCommands"));
    }

    /// `func_146316_a`.
    fn show_more(&mut self, ctx: &Ctx, more: bool) {
        self.more = more;
        let flat = self.world_type == 1;
        self.button(2).visible = !more;
        for id in [4, 7, 5, 6] {
            self.button(id).visible = more;
        }
        self.button(8).visible = more && flat;
        self.button(3).text = ctx.tr(if more {
            "gui.done"
        } else {
            "selectWorld.moreWorldOptions"
        });
    }

    /// `actionPerformed`.
    fn action(&mut self, ctx: &mut Ctx, id: i32) -> Action {
        if !self.buttons.iter().any(|b| b.id == id && b.enabled) {
            return Action::None;
        }
        match id {
            1 => Action::Back,
            0 => {
                if self.created {
                    return Action::None;
                }
                self.created = true;
                let seed = parse_seed(&self.seed_field.text, random_seed());
                let generator = world_type(self.world_type).map_or("default", |t| t.1);
                Action::CreateWorld(Box::new(NewWorld {
                    folder: self.folder.clone(),
                    name: self.name_field.text.trim().to_string(),
                    seed,
                    // GameType.getByName("hardcore") is SURVIVAL.
                    game_type: if self.mode == "creative" { 1 } else { 0 },
                    hardcore: self.hardcore,
                    map_features: self.map_features,
                    allow_commands: self.allow_commands && !self.hardcore,
                    bonus_chest: self.bonus_chest && !self.hardcore,
                    generator: generator.to_string(),
                    generator_options: self.generator_options.clone(),
                }))
            }
            3 => {
                self.show_more(ctx, !self.more);
                Action::None
            }
            2 => {
                match self.mode {
                    "survival" => {
                        if !self.commands_toggled {
                            self.allow_commands = false;
                        }
                        self.mode = "hardcore";
                        self.hardcore = true;
                        self.button(6).enabled = false;
                        self.button(7).enabled = false;
                    }
                    "hardcore" => {
                        if !self.commands_toggled {
                            self.allow_commands = true;
                        }
                        self.mode = "creative";
                        self.hardcore = false;
                        self.button(6).enabled = true;
                        self.button(7).enabled = true;
                    }
                    _ => {
                        if !self.commands_toggled {
                            self.allow_commands = false;
                        }
                        self.mode = "survival";
                        self.hardcore = false;
                        self.button(6).enabled = true;
                        self.button(7).enabled = true;
                    }
                }
                self.update_labels(ctx);
                Action::None
            }
            4 => {
                self.map_features = !self.map_features;
                self.update_labels(ctx);
                Action::None
            }
            7 => {
                self.bonus_chest = !self.bonus_chest;
                self.update_labels(ctx);
                Action::None
            }
            5 => {
                loop {
                    self.world_type = (self.world_type + 1) % WORLD_TYPE_SLOTS;
                    if world_type(self.world_type).is_some_and(|t| t.2) {
                        break;
                    }
                }
                self.generator_options.clear();
                self.update_labels(ctx);
                self.show_more(ctx, self.more);
                Action::None
            }
            6 => {
                self.commands_toggled = true;
                self.allow_commands = !self.allow_commands;
                self.update_labels(ctx);
                Action::None
            }
            8 => super::screens::not_ported("GuiCreateFlatWorld"),
            _ => Action::None,
        }
    }
}

impl Screen for CreateWorld {
    fn init(&mut self, ctx: &mut Ctx) {
        if !self.initialised {
            self.initialised = true;
            self.name_text = ctx.tr("selectWorld.newWorld");
            if let Some(file) = self.recreate_from.take() {
                match LevelInfo::read(&saves::saves_dir(ctx.game_dir).join(&file)) {
                    Ok(info) => self.recreate(ctx, &info),
                    Err(e) => tracing::error!("couldn't read {file} to re-create it: {e}"),
                }
            }
        }
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.buttons = vec![
            Button::new(
                0,
                w / 2 - 155,
                h - 28,
                150,
                20,
                ctx.tr("selectWorld.create"),
            ),
            Button::new(1, w / 2 + 5, h - 28, 150, 20, ctx.tr("gui.cancel")),
            Button::new(2, w / 2 - 75, 115, 150, 20, ctx.tr("selectWorld.gameMode")),
            Button::new(
                3,
                w / 2 - 75,
                187,
                150,
                20,
                ctx.tr("selectWorld.moreWorldOptions"),
            ),
            Button::new(
                4,
                w / 2 - 155,
                100,
                150,
                20,
                ctx.tr("selectWorld.mapFeatures"),
            ),
            Button::new(7, w / 2 + 5, 151, 150, 20, ctx.tr("selectWorld.bonusItems")),
            Button::new(5, w / 2 + 5, 100, 150, 20, ctx.tr("selectWorld.mapType")),
            Button::new(
                6,
                w / 2 - 155,
                151,
                150,
                20,
                ctx.tr("selectWorld.allowCommands"),
            ),
            Button::new(
                8,
                w / 2 + 5,
                120,
                150,
                20,
                ctx.tr("selectWorld.customizeType"),
            ),
        ];
        for id in [4, 7, 5, 6, 8] {
            self.button(id).visible = false;
        }
        self.name_field = TextField::new(w / 2 - 100, 60, 200, 20);
        self.name_field.focused = true;
        self.name_field.set_text(&self.name_text.clone());
        self.seed_field = TextField::new(w / 2 - 100, 60, 200, 20);
        self.seed_field.set_text(&self.seed_text.clone());
        self.show_more(ctx, self.more);
        self.update_folder(ctx);
        self.update_labels(ctx);
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.name_field.tick();
        self.seed_field.tick();
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l: DrawList = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        let f = &ctx.fonts.vanilla;
        const GREY: u32 = 0xA0A0A0; // -6250336
        f.draw_centered(&mut l, &ctx.tr("selectWorld.create"), w / 2, 20, 0xFFFFFF);
        let left = (w / 2 - 100) as f32;
        if self.more {
            f.draw_with_shadow(&mut l, &ctx.tr("selectWorld.enterSeed"), left, 47.0, GREY);
            f.draw_with_shadow(&mut l, &ctx.tr("selectWorld.seedInfo"), left, 85.0, GREY);
            let info_x = (w / 2 - 150) as f32;
            f.draw_with_shadow(
                &mut l,
                &ctx.tr("selectWorld.mapFeatures.info"),
                info_x,
                122.0,
                GREY,
            );
            f.draw_with_shadow(
                &mut l,
                &ctx.tr("selectWorld.allowCommands.info"),
                info_x,
                172.0,
                GREY,
            );
            self.seed_field.draw(&mut l, f);
            if let Some((_, name, _, true)) = world_type(self.world_type) {
                // drawSplitString under the map type button.
                let b = self.buttons.iter().find(|b| b.id == 5).expect("map type");
                let text = ctx.tr(&format!("generator.{name}.info"));
                let mut y = b.y + 22;
                for line in f.wrap(&text, b.w) {
                    f.draw(&mut l, &line, (b.x + 2) as f32, y as f32, 0xA0A0A0);
                    y += 9;
                }
            }
        } else {
            f.draw_with_shadow(&mut l, &ctx.tr("selectWorld.enterName"), left, 47.0, GREY);
            f.draw_with_shadow(
                &mut l,
                &format!("{} {}", ctx.tr("selectWorld.resultFolder"), self.folder),
                left,
                85.0,
                GREY,
            );
            self.name_field.draw(&mut l, f);
            f.draw_with_shadow(&mut l, &self.mode_line1, left, 137.0, GREY);
            f.draw_with_shadow(&mut l, &self.mode_line2, left, 149.0, GREY);
        }
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        let action = match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(id) => self.action(ctx, id),
            None => Action::None,
        };
        let f = &ctx.fonts.vanilla;
        if self.more {
            self.seed_field.mouse_clicked(f, mx, my);
        } else {
            self.name_field.mouse_clicked(f, mx, my);
        }
        action
    }

    /// Escape does nothing here: the screen overrides `keyTyped` without
    /// calling the default.
    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        if self.name_field.focused && !self.more {
            self.name_field.key(ctx, key, ch);
            self.name_text = self.name_field.text.clone();
        } else if self.seed_field.focused && self.more {
            self.seed_field.key(ctx, key, ch);
            self.seed_text = self.seed_field.text.clone();
        }
        let mut action = Action::None;
        if key == Key::Enter {
            action = self.action(ctx, 0);
        }
        let has_name = !self.name_field.text.is_empty();
        self.button(0).enabled = has_name;
        self.update_folder(ctx);
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_types_cycle_over_creatable_types() {
        let mut t = 0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            loop {
                t = (t + 1) % WORLD_TYPE_SLOTS;
                if world_type(t).is_some_and(|w| w.2) {
                    break;
                }
            }
            seen.push(t);
        }
        assert_eq!(seen, [1, 2, 3, 0, 1]);
        assert_eq!(world_type_id("DEFAULT", 1), 0);
        assert_eq!(world_type_id("default", 0), 8);
        assert_eq!(world_type_id("largebiomes", 0), 2);
        assert_eq!(world_type_id("nonsense", 1), 0);
    }
}
