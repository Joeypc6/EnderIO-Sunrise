//! The automation group's machines on the machine framework: the farming station (`farm.rs`) and the crafters
//! (`crafter.rs`). The framework (`machine.rs`, `machines2.rs`, `ui.rs`) calls in here for `Kind::Farm` and
//! `Kind::Crafter`; capacitors, energy, side IO, redstone modes and the kept item data are the framework's.

use crate::crafter;
use crate::farm;
use crate::machine::*;
use crate::recipes::*;
use crate::util::*;
use mod_api::*;

pub(crate) fn ours(m: &Mach) -> bool {
    matches!(m.kind, Kind::Farm | Kind::Crafter)
}

pub(crate) fn register(r: &mut dyn Registrar) {
    farm::register(r);
}

pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &'static Mach, passed: bool) {
    match m.kind {
        Kind::Farm => farm::tick(host, c, level, pos, e, m, passed),
        Kind::Crafter => crafter::tick(host, c, level, e, m, passed),
        _ => {}
    }
}

pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    // TileCrafter.isActive is always false.
    m.kind == Kind::Farm && farm::is_active(e)
}

pub(crate) fn valid_for_slot(host: &dyn Host, _c: &Caches, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    match m.kind {
        Kind::Farm => farm::valid_for_slot(host, e, slot, stack),
        Kind::Crafter => crafter::valid_for_slot(host, e, slot, stack),
        _ => false,
    }
}

/// The menu's rule without a host: the inputs are checked by `menu_valid`, the outputs take nothing.
pub(crate) fn slot_rule(m: &Mach, slot: usize) -> (bool, Option<u32>) {
    let tool = m.kind == Kind::Farm && slot < 3;
    (m.inputs.contains(&slot), tool.then_some(1))
}

/// A slot's own limit that reads the machine's fields (the farm's seed slots, the crafter's inputs).
pub(crate) fn slot_limit(e: &Fields, m: &Mach, slot: usize) -> Option<u32> {
    match m.kind {
        Kind::Farm => farm::stack_limit(&*crate::recipes::cached()?, e, slot),
        Kind::Crafter => crafter::stack_limit(e, slot),
        _ => None,
    }
}

pub(crate) fn menu_valid(host: &dyn Host, m: &Mach, slot: usize, stack: &ItemStack, context: &MenuSlotContext) -> bool {
    match m.kind {
        Kind::Farm => farm::menu_valid(host, slot, stack, context),
        Kind::Crafter => crafter::menu_valid(host, slot, stack, context),
        _ => true,
    }
}

/// The menu's stack limit of a slot (`menu_slot_rules`' max_stack).
pub(crate) fn menu_limit(host: &dyn Host, m: &Mach, slot: usize, context: &MenuSlotContext) -> Option<u32> {
    match m.kind {
        Kind::Farm => farm::menu_limit(slot, context),
        Kind::Crafter => crafter::menu_limit(host, slot, context),
        _ => None,
    }
}

pub(crate) fn kept(m: &Mach) -> &'static [&'static str] {
    match m.kind {
        Kind::Farm => &farm::KEPT,
        Kind::Crafter => &crafter::KEPT,
        _ => &[],
    }
}

pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    for k in farm::UPDATE.iter().chain(crafter::UPDATE.iter()) {
        if let Some(v) = e.nbt.get(&js(k)) {
            out.insert(js(k), v.clone());
        }
    }
}

pub(crate) fn fill_data(_host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    match m.kind {
        Kind::Farm => farm::fill_data(e, d),
        Kind::Crafter => crafter::fill_data(c, e, m, d),
        _ => {}
    }
}

pub(crate) fn menu_button(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, m: &Mach, id: i32, carried: &Option<ItemStack>) -> bool {
    let done = match m.kind {
        Kind::Farm => farm::menu_button(e, id),
        Kind::Crafter => crafter::menu_button(host, e, id, carried),
        _ => false,
    };
    if done {
        // The update tag carries the locks and the ghost grid.
        let dim = host.dimension().to_owned();
        crate::power::queue_sync(&dim, pos);
    }
    done
}

/// `menu_transfer` of a crafter's menu (JEI's "+" on a crafting recipe).
pub(crate) fn transfer(host: &mut dyn ServerHost, m: &Mach, player: u128, pos: Pos, recipe: &str, dry_run: bool) -> Option<RecipeTransferResult> {
    if m.kind != Kind::Crafter {
        return None;
    }
    crafter::transfer(host, player, pos, recipe, dry_run)
}

// ---- Screens

/// GuiMachineBase's side buttons at xSize - 21: the farm's 184 wide, the crafters' 220.
pub(crate) fn side_x(m: &Mach) -> Option<f32> {
    match m.kind {
        Kind::Farm => Some(farm::WIDTH - 21.0),
        Kind::Crafter => Some(crafter::WIDTH - 21.0),
        _ => None,
    }
}

/// GuiOverlayIoConfig (5, ySize - 85, xSize - 10, 80); the farm's 8 narrower (GuiFarmStation.initGui).
pub(crate) fn overlay_rect(m: &Mach) -> Option<[f32; 4]> {
    match m.kind {
        Kind::Farm => Some([5.0, farm::HEIGHT - 85.0, farm::WIDTH - 10.0 - 8.0, 80.0]),
        Kind::Crafter => Some([5.0, 81.0, crafter::WIDTH - 10.0, 80.0]),
        _ => None,
    }
}

/// The screen's width, height and the player inventory's place.
pub(crate) fn screen_size(m: &Mach) -> Option<[f32; 4]> {
    match m.kind {
        // GuiFarmStation: 184 x 169, the inventory at (8, 87).
        Kind::Farm => Some([farm::WIDTH, farm::HEIGHT, 8.0, 87.0]),
        // GuiCrafter: 220 x 166, the inventory at (30, 84).
        Kind::Crafter => Some([crafter::WIDTH, 166.0, 30.0, 84.0]),
        _ => None,
    }
}

pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    match m.kind {
        Kind::Farm => farm::SLOTS.iter().map(|p| Some(*p)).collect(),
        Kind::Crafter => crafter::slots(m),
        _ => Vec::new(),
    }
}

pub(crate) fn texture(m: &Mach) -> &'static str {
    match m.kind {
        Kind::Farm => "enderio:gui/40/farm_station",
        _ if m.level == 0 => "enderio:gui/40/simple_crafter",
        _ => "enderio:gui/40/crafter",
    }
}

pub(crate) fn draw(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    match m.kind {
        Kind::Farm => farm::draw(host, data, d, o, mouse),
        Kind::Crafter => crafter::draw(host, m, data, d, o, mouse),
        _ => {}
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    match m.kind {
        Kind::Farm => farm::tooltip_lines(host, data, at, lines),
        Kind::Crafter => crafter::tooltip_lines(host, m, data, at, lines),
        _ => {}
    }
}

pub(crate) fn click(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    match m.kind {
        Kind::Farm => farm::click(host, data, at, right),
        Kind::Crafter => crafter::click(m, data, at),
        _ => None,
    }
}

pub(crate) fn tint_rects(m: &Mach) -> Vec<([f32; 4], bool)> {
    match m.kind {
        Kind::Farm => farm::tint_rects(),
        Kind::Crafter => crafter::tint_rects(m),
        _ => Vec::new(),
    }
}

pub(crate) fn scrolled(block: &str, at: [f32; 2], scroll: f64) -> Option<i32> {
    let m = mach(block)?;
    if m.kind != Kind::Crafter || scroll == 0.0 {
        return None;
    }
    crafter::scrolled(at, scroll)
}

pub(crate) fn dragged(host: &dyn ClientHost, block: &str, at: [f32; 2]) -> Option<i32> {
    let m = mach(block)?;
    if m.kind != Kind::Crafter {
        return None;
    }
    crafter::dragged(host, at)
}

pub(crate) fn released() {
    crafter::released();
}

pub(crate) fn closed() {
    farm::closed();
    crafter::released();
}
