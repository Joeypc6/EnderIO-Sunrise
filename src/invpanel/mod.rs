//! Ender IO 5.3.72's inventory panel system (`crazypants.enderio.invpanel`, CC0): the inventory panel (a terminal over
//! every inventory its data conduit network reaches, with a crafting grid, a return area and stored recipes, fuelled by
//! Nutrient Distillation), the inventory sensor (a redstone signal by an item's count in that network), the three
//! inventory panel remotes, and the powered inventory chests.
//!
//! - `db`: the database of a data conduit network (InventoryDatabaseServer), scanned and extracted on the server.
//! - `panel`: the panel's block entity on the machine framework (`Kind::InvPanel`), its menu buttons and the item list
//!   sent to the players viewing it (the client only shows what the server sent; every fetch, move and craft is decided
//!   on the server from its own state).
//! - `client`: the panel's screen (GuiInventoryPanel) and the client's copy of the database (InventoryDatabaseClient,
//!   DatabaseView).
//! - `sensor`: TileInventoryPanelSensor and GuiSensor on the machine framework (`Kind::InvSensor`).
//! - `chest`: TileInventoryChest, its own block entity type (no screen, as in Java).
//! - `remote`: ItemRemoteInvAccess.
//!
//! The data conduit is a conduit type of the bundle (`conduits/data.rs`).

pub(crate) mod chest;
pub(crate) mod client;
pub(crate) mod db;
pub(crate) mod panel;
pub(crate) mod remote;
pub(crate) mod sensor;

use crate::machine::{Fields, Kind, Mach};
use crate::util::*;
use mod_api::*;
use std::sync::Arc;

pub(crate) const PANEL: &str = "enderio:inventory_panel";
pub(crate) const SENSOR: &str = "enderio:inventory_panel_sensor";
/// The panel's channel: the item list and its settings to the client, the filter text to the server.
pub(crate) const CHANNEL: &str = "enderio:inventory_panel";

/// TileInventoryPanel: SlotDefinition(0, 8, 11, 25, 21, 20): the crafting grid 0-8, the result 9, the filter 10, the
/// return area 11-25.
pub(crate) const PANEL_IN: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8];
pub(crate) const PANEL_OUT: &[usize] = &[11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25];

pub(crate) fn is_panel(block: &str) -> bool {
    block == PANEL
}

/// The framework kinds this module answers for.
pub(crate) fn ours(m: &Mach) -> bool {
    matches!(m.kind, Kind::InvPanel | Kind::InvSensor)
}

/// The menus this module lays out and handles itself (the panel's): the framework's screen and menu part skip them.
pub(crate) fn own_menu(id: &str) -> bool {
    id == PANEL
}

// ---- The framework's calls

pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    match m.kind {
        Kind::InvPanel => panel::tick(host, level, pos, e, m),
        Kind::InvSensor => sensor::tick(host, level, pos, e, m),
        _ => {}
    }
}

pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    match m.kind {
        Kind::InvPanel => panel::is_active(e),
        Kind::InvSensor => sensor::is_active(e),
        _ => false,
    }
}

pub(crate) fn valid_for_slot(m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    match m.kind {
        // isMachineItemValidForSlot: only a configured item filter in the filter slot (automation never fills the grid).
        Kind::InvPanel => slot == panel::SLOT_FILTER && panel::filter_ok(stack),
        _ => false,
    }
}

pub(crate) fn slot_rule(m: &Mach, slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    match m.kind {
        Kind::InvPanel => panel::slot_rule(slot, stack),
        _ => (false, None),
    }
}

/// supportsMode: the panel's faces are fixed (its back NONE, the rest DISABLED); the sensor's NONE or DISABLED.
pub(crate) fn next_mode(m: &Mach, cur: i32) -> Option<i32> {
    match m.kind {
        Kind::InvPanel => Some(cur),
        Kind::InvSensor => Some(if cur == IO_DISABLED { IO_NONE } else { IO_DISABLED }),
        _ => None,
    }
}

/// What the dropped item keeps beyond the framework's KEPT (the @Store fields).
pub(crate) fn kept(m: &Mach) -> &'static [&'static str] {
    match m.kind {
        Kind::InvPanel => &["extractionDisabled", "guiSortMode", "guiFilterString", "guiSync", "power", "storedCraftingRecipes", "color"],
        Kind::InvSensor => &["startCount", "stopCount", "itemToCheck"],
        _ => &[],
    }
}

pub(crate) fn fill_data(host: &dyn Host, e: &Fields, m: &Mach, d: &mut [i32]) {
    match m.kind {
        Kind::InvPanel => panel::fill_data(e, d),
        Kind::InvSensor => sensor::fill_data(host, e, d),
        _ => {}
    }
}

pub(crate) fn menu_button(host: &mut dyn ServerHost, player: u128, pos: Pos, e: &mut Fields, m: &Mach, id: i32, carried: &mut Option<ItemStack>) -> bool {
    let _ = player;
    match m.kind {
        Kind::InvSensor => sensor::button(host, pos, e, id, carried),
        _ => false,
    }
}

pub(crate) fn quick_move(host: &dyn Host, m: &Mach, e: &mut Fields, container_slots: usize, slot: usize, moving: &mut ItemStack) -> bool {
    match m.kind {
        Kind::InvPanel => panel::quick_move(host, e, container_slots, slot, moving),
        _ => false,
    }
}

/// The client tooltips, draws, clicks and keys of the sensor's screen (the panel's are its own screen's).
pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    let _ = m;
    vec![None]
}

pub(crate) fn side_buttons(m: &Mach) -> (Option<[f32; 4]>, Option<[f32; 4]>) {
    match m.kind {
        // GuiSensor: the redstone button hidden, the IO config button at y 5.
        Kind::InvSensor => (None, Some([155.0, 5.0, 16.0, 16.0])),
        _ => (None, None),
    }
}

// ---- Registration

pub(crate) fn register(r: &mut dyn Registrar) {
    r.menu_part(PANEL, panel::PanelMenu);
    let _ = r.register_menu_screen(PANEL, Arc::new(client::menu_screen));
    chest::register(r);
    remote::register(r);
    let mut payloads = r.payload_handlers();
    let mut reg = payloads.registrar("1");
    reg.play_bidirectional(PayloadId(CHANNEL.into()), Arc::new(panel::FromClient), Some(Arc::new(client::FromServer)));
}

/// `server_tick`: the viewers' item lists, the remotes' upkeep, the databases of networks that are gone.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    panel::server_tick(host);
    sensor::server_tick(host);
    remote::server_tick(host);
    chest::server_tick(host);
}

/// The update tag's extra fields (the sensor's item to check).
pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    sensor::update_tag(e, out);
}

/// BlockItemInventoryPanel.placeBlockAt: the panel faces out of the face it was placed against (its back on that
/// block).
pub(crate) fn panel_placement(level: &dyn LevelHost, event: &StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
    let f = face_index(event.context.face);
    level.state_with_property(event.state, "facing", FACE_NAMES[f]).map(Some)
}

/// `left_click_block`: BlockInventoryPanel.onBlockClicked, a sneaking player's dye colours the panel.
pub(crate) fn left_click(host: &mut dyn ServerHost, event: &LeftClickBlockEvent) {
    panel::left_click(host, event);
}
