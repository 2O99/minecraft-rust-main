//! The local player's saved state: what `EntityPlayer`, `EntityLivingBase`,
//! `FoodStats` and `PlayerCapabilities` read from and write to the
//! `Player` compound of `level.dat`.
//!
//! Only the fields the client simulates are owned here; `write_nbt`
//! overlays them on the compound that was loaded so everything else
//! survives a save.

use crate::entity::attributes::{self, AttributeMap};
use crate::entity::effects::ActiveEffects;
use mc_item::InventoryPlayer;
use mc_item::crafting::{CraftingGrid, NoMaps, consume_grid, find_matching_recipe};
use mc_nbt::{NbtCompound, NbtList, NbtTag};

/// `InventoryEnderChest.getSizeInventory`
pub const ENDER_CHEST_SIZE: usize = 27;

/// `WorldSettings.GameType` (1.7.10 has no spectator mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameType {
    #[default]
    Survival,
    Creative,
    Adventure,
}

impl GameType {
    /// `GameType.getByID`: unknown ids fall back to survival.
    pub fn from_id(id: i32) -> Self {
        match id {
            1 => GameType::Creative,
            2 => GameType::Adventure,
            _ => GameType::Survival,
        }
    }

    pub fn id(self) -> i32 {
        match self {
            GameType::Survival => 0,
            GameType::Creative => 1,
            GameType::Adventure => 2,
        }
    }

    /// `isSurvivalOrAdventure`: the HUD shows hearts, food and XP.
    pub fn is_survival_like(self) -> bool {
        self != GameType::Creative
    }
}

/// `PlayerCapabilities`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capabilities {
    pub invulnerable: bool,
    pub flying: bool,
    pub may_fly: bool,
    pub instabuild: bool,
    pub may_build: bool,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

impl Default for Capabilities {
    fn default() -> Self {
        Capabilities {
            invulnerable: false,
            flying: false,
            may_fly: false,
            instabuild: false,
            may_build: true,
            fly_speed: 0.05,
            walk_speed: 0.1,
        }
    }
}

impl Capabilities {
    /// `GameType.configurePlayerCapabilities`
    pub fn configure(&mut self, g: GameType) {
        let creative = g == GameType::Creative;
        self.may_fly = creative;
        self.instabuild = creative;
        self.invulnerable = creative;
        if !creative {
            self.flying = false;
        }
        self.may_build = g != GameType::Adventure;
    }
}

/// `FoodStats`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoodStats {
    pub level: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub timer: i32,
}

impl Default for FoodStats {
    fn default() -> Self {
        FoodStats {
            level: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            timer: 0,
        }
    }
}

impl FoodStats {
    /// `addStats(food, saturationModifier)`
    pub fn add_stats(&mut self, food: i32, saturation: f32) {
        self.level = (food + self.level).min(20);
        self.saturation = (self.saturation + food as f32 * saturation * 2.0).min(self.level as f32);
    }
}

/// The local player.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerState {
    pub inventory: InventoryPlayer,
    pub health: f32,
    pub absorption: f32,
    pub food: FoodStats,
    /// `experience`: progress through the current level, 0–1.
    pub xp_progress: f32,
    pub xp_level: i32,
    pub xp_total: i32,
    pub score: i32,
    /// `getAir`: 300 ticks of breath.
    pub air: i16,
    pub game_type: GameType,
    pub abilities: Capabilities,
    /// Stacks a screen threw out (`dropPlayerItemWithRandomChoice`), for
    /// the game to spawn as item entities. Never saved.
    pub thrown: Vec<mc_item::ItemStack>,
    /// Lines `GuiChat` sent (`sendChatMessage`), for the game to pass on.
    pub sent_chat: Vec<String>,
    /// `GuiChat`'s Tab completion requests (`C14PacketTabComplete`), the
    /// server's answer (`S3APacketTabComplete`), and chat lines it prints
    /// with their id (`printChatMessageWithOptionalDeletion`).
    pub tab_requests: Vec<String>,
    pub tab_matches: Option<Vec<String>>,
    pub chat_notes: Vec<(mc_protocol::chat::Component, i32)>,
    /// What the inventory screens did to the player's container, for a
    /// server to hear of (`PlayerControllerMP.windowClick`,
    /// `sendSlotPacket`, `closeScreen`). Never saved.
    pub container_actions: Vec<ContainerAction>,
    /// `inventoryContainer.inventoryItemStacks`: the player's container
    /// slots as `detectAndSendChanges` last saw them, for the creative
    /// screen's reports. Never saved.
    pub sent_slots: Vec<Option<mc_item::ItemStack>>,
    /// `inventoryContainer.craftMatrix`: the 2×2 crafting grid (slots 1–4
    /// of the player's container). It stays with the player whichever
    /// screen shows it, so the server's `S2F` / `S30` reach it. Never
    /// saved; closing the inventory throws it out.
    pub craft: [Option<mc_item::ItemStack>; 4],
    /// `inventoryContainer.craftResult`: what the grid makes (slot 0,
    /// `SlotCrafting`).
    pub craft_result: Option<mc_item::ItemStack>,
    /// `openContainer` while it is a crafting table's
    /// (`ContainerWorkbench`), with its own grid. It stays with the player
    /// as the 2×2 grid does, so the server's `S2F` / `S30` for its window
    /// reach it. Never saved; closing the screen throws the grid out.
    pub workbench: Option<Workbench>,
    /// `openContainer` while it is a chest's (`ContainerChest`): the
    /// window and the stacks of its `lowerChestInventory`, for the screen
    /// and for a server's `S2F` / `S30`.
    pub chest: Option<ChestWindow>,
    /// `openContainer` while it is a furnace's (`ContainerFurnace`): the
    /// window, the furnace's slots and progress, for the screen and for a
    /// server's `S2F` / `S30` / `S31`.
    pub furnace: Option<FurnaceWindow>,
    /// `openContainer` while it is a dispenser's or a dropper's
    /// (`ContainerDispenser`): the window and its nine slots, for the screen
    /// and for a server's `S2F` / `S30`.
    pub dispenser: Option<DispenserWindow>,
    /// `theInventoryEnderChest`: the 27 slots every ender chest opens on,
    /// saved as `EnderItems`. A server keeps its players' own, so a
    /// client's stay empty.
    pub ender_items: [Option<mc_item::ItemStack>; ENDER_CHEST_SIZE],
    /// `SlotFurnace.onCrafting`: furnace output taken out of the window and
    /// how many items of it, for a single-player game to pay the
    /// experience of (a client's world pays none: its server does). Never
    /// saved.
    pub smelted: Vec<(mc_item::ItemStack, i32)>,
    /// `EntityLivingBase.attributeMap`: a single-player world's own, or
    /// what a server's `S20PacketEntityProperties` said.
    pub attributes: AttributeMap,
    /// `activePotionsMap`
    pub effects: ActiveEffects,
}

/// `ContainerFurnace` over a `TileEntityFurnace`: the furnace a
/// single-player game ticks, or the one a server's `S2D` describes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FurnaceWindow {
    /// `windowId`
    pub window_id: u8,
    /// `getInventoryName`: `container.furnace` or the furnace's own name.
    pub title: String,
    /// `isInventoryNameLocalized`: the title is shown as it is.
    pub custom_title: bool,
    /// The furnace's slots: what smelts (0), the fuel (1), the output (2).
    pub items: [Option<mc_item::ItemStack>; 3],
    /// `furnaceCookTime` (progress bar 0): ticks of the 200 an item takes.
    pub cook_time: i32,
    /// `furnaceBurnTime` (progress bar 1): ticks the fuel still burns.
    pub burn_time: i32,
    /// `currentItemBurnTime` (progress bar 2): how long that fuel burns in
    /// all.
    pub item_burn_time: i32,
    /// `SlotFurnace.field_75228_b`: output items taken since experience was
    /// last paid for them.
    pub taken: i32,
    /// The furnace (single player); a server's window has none.
    pub pos: Option<(i32, i32, i32)>,
}

impl FurnaceWindow {
    /// `TileEntityFurnace.func_145950_i` (`isBurning`)
    pub fn is_burning(&self) -> bool {
        self.burn_time > 0
    }

    /// `func_145953_d` (`getCookProgressScaled`)
    pub fn cook_progress_scaled(&self, n: i32) -> i32 {
        self.cook_time * n / 200
    }

    /// `func_145955_e` (`getBurnTimeRemainingScaled`): a fuel of unknown
    /// burn time counts as 200 ticks, which the furnace then keeps.
    pub fn burn_time_remaining_scaled(&mut self, n: i32) -> i32 {
        if self.item_burn_time == 0 {
            self.item_burn_time = 200;
        }
        self.burn_time * n / self.item_burn_time
    }
}

/// `ContainerChest` over a chest's inventory: a `TileEntityChest`, the
/// `InventoryLargeChest` of a pair, or the `InventoryBasic` a server's
/// `S2D` describes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChestWindow {
    /// `windowId`
    pub window_id: u8,
    /// `getInventoryName`: `container.chest`, `container.chestDouble`, or
    /// the chest's own name.
    pub title: String,
    /// `isInventoryNameLocalized`: the title is shown as it is rather than
    /// translated.
    pub custom_title: bool,
    /// The inventory's slots (27 a chest), the first chest's first.
    pub items: Vec<Option<mc_item::ItemStack>>,
    /// The chests whose tile entities hold the slots, 27 each, in
    /// `InventoryLargeChest` order (single player). A server's window has
    /// none: the server keeps the chest.
    pub chests: Vec<(i32, i32, i32)>,
    /// The ender chest the window opened at (`InventoryEnderChest`'s
    /// `associatedChest`, single player): the slots are then the player's
    /// own [`ender_items`](PlayerState::ender_items).
    pub ender_chest: Option<(i32, i32, i32)>,
}

impl ChestWindow {
    /// `ContainerChest.numRows`
    pub fn rows(&self) -> usize {
        self.items.len() / 9
    }
}

/// `ContainerDispenser` over a `TileEntityDispenser` or a
/// `TileEntityDropper`: the one a single-player game keeps, or the one a
/// server's `S2D` describes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DispenserWindow {
    /// `windowId`
    pub window_id: u8,
    /// `getInventoryName`: `container.dispenser`, `container.dropper` or the
    /// block's own name.
    pub title: String,
    /// `isInventoryNameLocalized`: the title is shown as it is.
    pub custom_title: bool,
    /// The nine slots, row by row.
    pub items: [Option<mc_item::ItemStack>; 9],
    /// The dispenser or dropper (single player); a server's window has
    /// none.
    pub pos: Option<(i32, i32, i32)>,
}

/// `ContainerWorkbench`: the window a crafting table opened.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Workbench {
    /// `windowId` (`EntityPlayerMP.currentWindowId`).
    pub window_id: u8,
    /// `posX`, `posY`, `posZ`: the table (a client is told only the window,
    /// and uses where the player stands).
    pub pos: (i32, i32, i32),
    /// `craftMatrix`, the 3×3 grid row by row (slots 1–9).
    pub grid: [Option<mc_item::ItemStack>; 9],
    /// `craftResult` (slot 0, `SlotCrafting`).
    pub result: Option<mc_item::ItemStack>,
}

/// One message an inventory screen has for the server.
#[derive(Debug, Clone, PartialEq)]
pub enum ContainerAction {
    /// `PlayerControllerMP.windowClick` on the open container (window 0 is
    /// the player's own): the click and the stack `Container.slotClick`
    /// returned.
    Click {
        window_id: u8,
        slot: i16,
        button: u8,
        mode: u8,
        item: Option<mc_item::ItemStack>,
    },
    /// `sendSlotPacket` from the creative screen: a slot of the player's
    /// container (−1 throws the stack) now holds this.
    Creative {
        slot: i16,
        item: Option<mc_item::ItemStack>,
    },
    /// `EntityClientPlayerMP.closeScreen`: `C0D` for the open window.
    Close { window_id: u8 },
}

/// The default `generic.maxHealth` (`getMaxHealth` without health boost).
pub const MAX_HEALTH: f32 = 20.0;
/// `Entity.air` at full breath.
pub const MAX_AIR: i16 = 300;

impl PlayerState {
    pub fn new(game_type: GameType) -> Self {
        let mut abilities = Capabilities::default();
        abilities.configure(game_type);
        PlayerState {
            inventory: InventoryPlayer::new(),
            health: MAX_HEALTH,
            absorption: 0.0,
            food: FoodStats::default(),
            xp_progress: 0.0,
            xp_level: 0,
            xp_total: 0,
            score: 0,
            air: MAX_AIR,
            game_type,
            abilities,
            thrown: Vec::new(),
            sent_chat: Vec::new(),
            tab_requests: Vec::new(),
            tab_matches: None,
            chat_notes: Vec::new(),
            container_actions: Vec::new(),
            sent_slots: Vec::new(),
            craft: Default::default(),
            craft_result: None,
            workbench: None,
            chest: None,
            furnace: None,
            dispenser: None,
            ender_items: Default::default(),
            smelted: Vec::new(),
            attributes: AttributeMap::player(),
            effects: ActiveEffects::new(),
        }
    }

    pub fn creative(&self) -> bool {
        self.abilities.instabuild
    }

    /// `getMaxHealth`: the `generic.maxHealth` attribute.
    pub fn max_health(&self) -> f32 {
        self.attributes.value(attributes::MAX_HEALTH) as f32
    }

    /// `setHealth`: clamped to `0..=getMaxHealth()`.
    pub fn set_health(&mut self, health: f32) {
        self.health = health.clamp(0.0, self.max_health());
    }

    /// `isPotionActive(id)`
    pub fn is_potion_active(&self, id: u8) -> bool {
        self.effects.is_active(id)
    }

    /// `openContainer.windowId`: the crafting table's, the chest's, the
    /// furnace's or the dispenser's window while one is open, else 0
    /// (`inventoryContainer`).
    pub fn open_window_id(&self) -> u8 {
        if let Some(w) = &self.workbench {
            w.window_id
        } else if let Some(c) = &self.chest {
            c.window_id
        } else if let Some(f) = &self.furnace {
            f.window_id
        } else if let Some(d) = &self.dispenser {
            d.window_id
        } else {
            0
        }
    }

    /// `SlotFurnace.decrStackSize`: output items leaving the furnace's
    /// window count toward the experience its next pickup pays.
    pub fn count_smelted(&mut self, n: i32) {
        if let Some(f) = self.furnace.as_mut() {
            f.taken += n;
        }
    }

    /// `SlotFurnace.onPickupFromSlot` → `onCrafting`: the output taken so
    /// far is paid for (statistics and achievements are not ported).
    pub fn take_smelted(&mut self, stack: &mc_item::ItemStack) {
        if let Some(f) = self.furnace.as_mut() {
            let n = std::mem::take(&mut f.taken);
            if n > 0 {
                self.smelted.push((stack.clone(), n));
            }
        }
    }

    /// `ContainerPlayer.onCraftMatrixChanged`: the result slot shows what
    /// the grid makes (`CraftingManager.findMatchingRecipe`).
    pub fn on_craft_matrix_changed(&mut self) {
        let grid = CraftingGrid::new(2, &self.craft);
        self.craft_result = find_matching_recipe(&grid, &NoMaps);
    }

    /// `SlotCrafting.onPickupFromSlot` once the result has been taken: the
    /// grid gives up one of each stack (empty buckets go to the inventory,
    /// else stay in the grid, else are thrown), and the result follows the
    /// grid again. Statistics and achievements are not ported.
    pub fn take_crafted(&mut self) {
        let creative = self.creative();
        let thrown = consume_grid(&mut self.craft, &mut self.inventory, creative);
        self.thrown.extend(thrown);
        self.on_craft_matrix_changed();
    }

    /// `ContainerWorkbench.onCraftMatrixChanged`
    pub fn on_workbench_changed(&mut self) {
        if let Some(w) = self.workbench.as_mut() {
            w.result = find_matching_recipe(&CraftingGrid::new(3, &w.grid), &NoMaps);
        }
    }

    /// `SlotCrafting.onPickupFromSlot` of the crafting table's result, as
    /// [`take_crafted`](Self::take_crafted) for the 2×2 grid.
    pub fn take_workbench_crafted(&mut self) {
        let creative = self.creative();
        if let Some(w) = self.workbench.as_mut() {
            let thrown = consume_grid(&mut w.grid, &mut self.inventory, creative);
            self.thrown.extend(thrown);
        }
        self.on_workbench_changed();
    }

    /// `xpBarCap`: experience needed for the next level.
    pub fn xp_bar_cap(&self) -> i32 {
        if self.xp_level >= 30 {
            62 + (self.xp_level - 30) * 7
        } else if self.xp_level >= 15 {
            17 + (self.xp_level - 15) * 3
        } else {
            17
        }
    }

    /// `readEntityFromNBT` (and `EntityPlayerMP`'s `playerGameType`);
    /// `world_game_type` applies when the compound has none.
    pub fn read_nbt(c: &NbtCompound, world_game_type: GameType) -> Self {
        let game_type = c
            .get("playerGameType")
            .and_then(NbtTag::as_int)
            .map(GameType::from_id)
            .unwrap_or(world_game_type);
        let mut p = PlayerState::new(game_type);
        if let Some(list) = c.get_list("Inventory") {
            p.inventory.read_nbt(list);
        }
        p.inventory.current =
            c.get_int("SelectedItemSlot")
                .unwrap_or(0)
                .clamp(0, mc_item::inventory::HOTBAR_SIZE as i32 - 1) as usize;
        // EntityLivingBase.readEntityFromNBT: the attributes (a server's
        // world reads them) and effects come before the health, which the
        // maximum they give clamps.
        if let Some(list) = c.get_list("Attributes") {
            p.attributes.read_nbt(list);
        }
        if let Some(list) = c.get_list("ActiveEffects") {
            p.effects = ActiveEffects::read_nbt(list);
        }
        let health = match (c.get_float("HealF"), c.get("Health")) {
            (Some(h), _) => h,
            (None, Some(NbtTag::Float(h))) => *h,
            (None, Some(NbtTag::Short(h))) => *h as f32,
            _ => p.max_health(),
        };
        p.set_health(health);
        p.absorption = c.get_float("AbsorptionAmount").unwrap_or(0.0).max(0.0);
        p.xp_progress = c.get_float("XpP").unwrap_or(0.0);
        p.xp_level = c.get_int("XpLevel").unwrap_or(0);
        p.xp_total = c.get_int("XpTotal").unwrap_or(0);
        p.score = c.get_int("Score").unwrap_or(0);
        p.air = c.get_short("Air").unwrap_or(MAX_AIR);
        if let Some(level) = c.get_int("foodLevel") {
            p.food = FoodStats {
                level,
                timer: c.get_int("foodTickTimer").unwrap_or(0),
                saturation: c.get_float("foodSaturationLevel").unwrap_or(0.0),
                exhaustion: c.get_float("foodExhaustionLevel").unwrap_or(0.0),
            };
        }
        if let Some(a) = c.get_compound("abilities") {
            let b = |k| a.get_bool(k).unwrap_or(false);
            p.abilities.invulnerable = b("invulnerable");
            p.abilities.flying = b("flying");
            p.abilities.may_fly = b("mayfly");
            p.abilities.instabuild = b("instabuild");
            if let Some(f) = a.get_float("flySpeed") {
                p.abilities.fly_speed = f;
                p.abilities.walk_speed = a.get_float("walkSpeed").unwrap_or(0.1);
            }
            if let Some(m) = a.get_bool("mayBuild") {
                p.abilities.may_build = m;
            }
        }
        // func_150297_b("EnderItems", 9): only a list is read.
        if let Some(list) = c.get_list("EnderItems") {
            p.ender_items = load_ender_items(list);
        }
        p
    }

    /// `writeEntityToNBT` for the fields the client owns.
    pub fn write_nbt(&self, c: &mut NbtCompound) {
        c.put_float("HealF", self.health);
        c.put_short("Health", self.health.ceil() as i16);
        c.put_float("AbsorptionAmount", self.absorption);
        c.put_list("Attributes", self.attributes.write_nbt());
        if self.effects.is_empty() {
            c.remove("ActiveEffects");
        } else {
            c.put_list("ActiveEffects", self.effects.write_nbt());
        }
        c.put_short("Air", self.air);
        c.put_list("Inventory", self.inventory.write_nbt());
        c.put_int("SelectedItemSlot", self.inventory.current as i32);
        c.put_float("XpP", self.xp_progress);
        c.put_int("XpLevel", self.xp_level);
        c.put_int("XpTotal", self.xp_total);
        c.put_int("Score", self.score);
        c.put_int("foodLevel", self.food.level);
        c.put_int("foodTickTimer", self.food.timer);
        c.put_float("foodSaturationLevel", self.food.saturation);
        c.put_float("foodExhaustionLevel", self.food.exhaustion);
        let mut a = NbtCompound::new();
        a.put_bool("invulnerable", self.abilities.invulnerable);
        a.put_bool("flying", self.abilities.flying);
        a.put_bool("mayfly", self.abilities.may_fly);
        a.put_bool("instabuild", self.abilities.instabuild);
        a.put_bool("mayBuild", self.abilities.may_build);
        a.put_float("flySpeed", self.abilities.fly_speed);
        a.put_float("walkSpeed", self.abilities.walk_speed);
        c.put_compound("abilities", a);
        c.put_list("EnderItems", ender_items_nbt(&self.ender_items));
        c.put_int("playerGameType", self.game_type.id());
    }
}

/// `InventoryEnderChest.loadInventoryFromNBT`: every slot empties, then
/// each compound's stack goes to its `Slot` (`& 255`). Slots past the 27
/// are dropped; a stack of an unknown item empties its slot.
fn load_ender_items(list: &NbtList) -> [Option<mc_item::ItemStack>; ENDER_CHEST_SIZE] {
    let mut items: [Option<mc_item::ItemStack>; ENDER_CHEST_SIZE] = Default::default();
    for t in list.iter() {
        let NbtTag::Compound(c) = t else { continue };
        let slot = c.get_byte("Slot").unwrap_or(0) as u8 as usize;
        if slot < ENDER_CHEST_SIZE {
            items[slot] = mc_item::ItemStack::from_nbt(c);
        }
    }
    items
}

/// `InventoryEnderChest.saveInventoryToNBT`: a compound for each stack,
/// its `Slot` first.
fn ender_items_nbt(items: &[Option<mc_item::ItemStack>]) -> NbtList {
    let mut list = NbtList::new();
    for (slot, s) in items.iter().enumerate() {
        if let Some(s) = s {
            let mut c = NbtCompound::new();
            c.put_byte("Slot", slot as u8 as i8);
            s.write_nbt(&mut c);
            let _ = list.push_compound(c);
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_item::{ItemStack, item_by_name};

    #[test]
    fn game_types_configure_capabilities() {
        let c = PlayerState::new(GameType::Creative);
        assert!(c.creative() && c.abilities.may_fly && c.abilities.invulnerable);
        let s = PlayerState::new(GameType::Survival);
        assert!(!s.creative() && !s.abilities.may_fly && s.abilities.may_build);
        assert!(!PlayerState::new(GameType::Adventure).abilities.may_build);
    }

    #[test]
    fn round_trip_keeps_foreign_fields() {
        let mut p = PlayerState::new(GameType::Survival);
        p.health = 13.5;
        p.food.level = 7;
        p.xp_level = 16;
        p.inventory.current = 4;
        p.inventory.main[4] = Some(ItemStack::new(item_by_name("bread").unwrap(), 5, 0));
        let mut c = NbtCompound::new();
        c.put_int("PortalCooldown", 9);
        p.write_nbt(&mut c);
        assert_eq!(c.get_short("Health"), Some(14));
        assert_eq!(c.get_int("PortalCooldown"), Some(9));
        let back = PlayerState::read_nbt(&c, GameType::Creative);
        assert_eq!(back, p);
        assert_eq!(back.xp_bar_cap(), 20);
    }

    #[test]
    fn the_ender_chest_inventory_loads_and_saves_as_ender_items() {
        let entry = |slot: i8, id: i16, count: i8| {
            let mut c = NbtCompound::new();
            c.put_byte("Slot", slot);
            c.put_short("id", id);
            c.put_byte("Count", count);
            c.put_short("Damage", 0);
            c
        };
        let mut list = NbtList::new();
        let mut named = entry(26, 276, 1);
        let mut tag = NbtCompound::new();
        tag.put_int("RepairCost", 1);
        named.put_compound("tag", tag);
        for c in [
            entry(0, 264, 5),
            named,
            // Slot 255 (-1) and 27 are past the inventory.
            entry(-1, 1, 1),
            entry(27, 1, 1),
            entry(3, 4, 64),
            // An unknown item empties the slot it names.
            entry(3, 4000, 1),
        ] {
            list.push_compound(c).unwrap();
        }
        let mut c = NbtCompound::new();
        c.put_list("EnderItems", list);
        let p = PlayerState::read_nbt(&c, GameType::Survival);
        let diamond = ItemStack::new(item_by_name("diamond").unwrap(), 5, 0);
        assert_eq!(p.ender_items[0], Some(diamond.clone()));
        assert_eq!(p.ender_items[3], None);
        let sword = p.ender_items[26].as_ref().unwrap();
        assert_eq!(sword.item.name, "diamond_sword");
        assert_eq!(sword.tag.as_ref().unwrap().get_int("RepairCost"), Some(1));
        assert_eq!(p.ender_items.iter().flatten().count(), 2);
        // Written back: the stacks in slot order, each with its Slot.
        let mut out = NbtCompound::new();
        p.write_nbt(&mut out);
        let saved = out.get_list("EnderItems").unwrap();
        let slots: Vec<i8> = saved
            .iter()
            .map(|t| t.as_compound().unwrap().get_byte("Slot").unwrap())
            .collect();
        assert_eq!(slots, [0, 26]);
        assert_eq!(PlayerState::read_nbt(&out, GameType::Survival), p);
        // A save without the tag (or with something else under its name)
        // leaves the inventory empty; a new player writes an empty list.
        let mut odd = NbtCompound::new();
        odd.put_int("EnderItems", 3);
        let fresh = PlayerState::read_nbt(&odd, GameType::Survival);
        assert!(fresh.ender_items.iter().all(Option::is_none));
        let mut out = NbtCompound::new();
        fresh.write_nbt(&mut out);
        assert!(out.get_list("EnderItems").is_some_and(NbtList::is_empty));
    }

    #[test]
    fn old_saves_use_short_health_and_the_world_game_type() {
        let mut c = NbtCompound::new();
        c.put_short("Health", 6);
        let p = PlayerState::read_nbt(&c, GameType::Creative);
        assert_eq!(p.health, 6.0);
        assert_eq!(p.game_type, GameType::Creative);
        assert_eq!(p.food, FoodStats::default());
        assert!(p.creative());
    }
}
