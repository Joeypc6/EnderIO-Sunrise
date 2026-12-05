//! TileInventoryPanel and InventoryPanelContainer on the server: the panel's tick (scanNetwork every 20 ticks, its
//! database's tick, the fuel), its menu buttons (fetching from the database, the crafting grid, the return area, the
//! stored recipes, the screen's settings) and the item list sent to each player who has its screen open.
//!
//! The client only ever asks: a fetch names an entry and an action (left, shift, right, ctrl-right, the shift-wheel);
//! the server works out how many from its own database, takes them from the inventories first and then puts them in the
//! cursor or the slot, never more than the stack limit. A refill (CraftingHelper.refill, which Java runs on the client
//! with fetch and move packets) runs here from the server's own slots.

use super::db::{self, Fuel};
use super::{CHANNEL, PANEL};
use crate::conduits::Sv;
use crate::machine::*;
use crate::machines2;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub(crate) const SLOT_RESULT: usize = 9;
pub(crate) const SLOT_FILTER: usize = 10;
pub(crate) const GRID: std::ops::Range<usize> = 0..9;
pub(crate) const RETURN: std::ops::Range<usize> = 11..26;
/// TileInventoryPanel.MAX_STORED_CRAFTING_RECIPES.
pub(crate) const MAX_RECIPES: usize = 10;

// ---- Menu data (the framework's 0..18 and the tank's 50.. stay)

pub(crate) const P_ACTIVE: usize = 19;
pub(crate) const P_CONN: usize = 20;
pub(crate) const P_EXDIS: usize = 21;
pub(crate) const P_SORT: usize = 22;
pub(crate) const P_SYNC: usize = 23;
pub(crate) const P_RECIPES: usize = 24;
/// Bit 0: the grid makes something (hasCraftingRecipe); bit 1: and it is not stored yet (hasNewCraftingRecipe).
pub(crate) const P_CRAFT: usize = 25;
pub(crate) const P_GEN: usize = 26; // 2: the database's generation
pub(crate) const P_SET: usize = 28;

// ---- Buttons (checked on the server)

pub(crate) const B_SORT: i32 = 400; // + sort mode 0..5 (SortOrder << 1 | inverted)
pub(crate) const B_SYNC: i32 = 410; // + 0 / 1
pub(crate) const B_EXTRACTION: i32 = 412;
pub(crate) const B_CLEAR: i32 = 413;
pub(crate) const B_REFILL: i32 = 414; // + 0 one craft, 1 (shift) as many as possible
pub(crate) const B_STORE: i32 = 416;
pub(crate) const B_LOAD: i32 = 420; // + index
pub(crate) const B_LOAD_STACKS: i32 = 430; // + index
pub(crate) const B_DELETE: i32 = 440; // + index
pub(crate) const B_CRAFT: i32 = 450; // + 0 to the cursor, 1 (shift) into the inventory
/// | the generation the client's list is of; sent before each fetch.
pub(crate) const B_GEN: i32 = 1 << 27;
/// | entry << 4 | action.
pub(crate) const B_FETCH: i32 = 1 << 28;
pub(crate) const A_LEFT: i32 = 0;
pub(crate) const A_SHIFT_LEFT: i32 = 1;
pub(crate) const A_RIGHT: i32 = 2;
pub(crate) const A_CTRL_RIGHT: i32 = 3;
pub(crate) const A_WHEEL: i32 = 4;
pub(crate) const MAX_ENTRY: u32 = 1 << 23;

pub(crate) fn fetch_button(entry: u32, action: i32) -> Option<i32> {
    (entry < MAX_ENTRY).then(|| B_FETCH | ((entry as i32) << 4) | action)
}

/// A viewer of a panel (InventoryPanelContainer's change log): what it was sent.
pub(crate) struct Viewer {
    pub dim: String,
    pub pos: Pos,
    seen_gen: u32,
    stamp: u64,
    known: HashSet<u32>,
    set_seen: i32,
    fresh: bool,
}

#[derive(Default)]
struct State {
    viewers: HashMap<u128, Viewer>,
    /// Each player's stated generation (B_GEN, just before a fetch).
    gens: HashMap<u128, u32>,
    /// The grid each panel's result was last worked out for, and that result.
    grids: HashMap<(String, Pos), (Vec<Option<ItemStack>>, Option<ItemStack>)>,
    /// Panels that scanned their network or gave out items: their viewers' lists go out (sendChangeLog).
    due: HashSet<(String, Pos)>,
    ticks: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// A player opened the panel at `pos` (by its block or a remote): the full list goes on the next server tick.
pub(crate) fn opened(player: u128, dim: &str, pos: Pos) {
    st(|s| {
        s.viewers.insert(player, Viewer { dim: dim.to_owned(), pos, seen_gen: u32::MAX, stamp: 0, known: HashSet::new(), set_seen: -1, fresh: true });
    });
}

pub(crate) fn viewing(player: u128) -> Option<(String, Pos)> {
    st(|s| s.viewers.get(&player).map(|v| (v.dim.clone(), v.pos)))
}

// ---- The panel's fields

pub(crate) fn extraction_disabled(n: &Compound) -> bool {
    gi(n, "extractionDisabled", 0) != 0
}

/// TileInventoryPanel.isActive: always when `inventoryPanelFree`.
pub(crate) fn is_active(e: &Fields) -> bool {
    db::free() || gi(&e.nbt, "active", 0) != 0
}

fn net_of(e: &Fields) -> Option<u32> {
    let n = gi(&e.nbt, "hz_net", -1);
    (n >= 0).then_some(n as u32)
}

fn fuel_of(e: &Fields, m: &Mach) -> Fuel {
    let fluid = machines2::tanks(e, m).first().map_or(0, |t| t.amount);
    Fuel { power: gf(&e.nbt, "power", 0.0), fluid }
}

fn set_fuel(e: &mut Fields, m: &Mach, f: Fuel) {
    if gf(&e.nbt, "power", 0.0) != f.power {
        sf(&mut e.nbt, "power", f.power);
    }
    if let Some(mut t) = machines2::tanks(e, m).into_iter().next() {
        if t.amount != f.fluid {
            let used = t.amount - f.fluid;
            t.remove(used);
            machines2::set_tank(e, m, 0, &t);
        }
    }
}

fn bump_settings(e: &mut Fields) {
    let k = gi(&e.nbt, "hz_set", 0).wrapping_add(1) & 0x7FFF;
    si(&mut e.nbt, "hz_set", k);
}

/// FilterRegistry.isItemFilter && isFilterSet: an item filter (not the fluid filter) with something set.
pub(crate) fn filter_ok(stack: &ItemStack) -> bool {
    use crate::conduits::filters;
    filters::kind(sid(stack)).is_some_and(|k| k != filters::Kind::Fluid) && filter_set(stack)
}

fn filter_set(stack: &ItemStack) -> bool {
    // isFilterSet reads the filter's own data: a filter fresh from the crafting table has none.
    custom_data(stack).is_some_and(|d| !d.is_empty())
}

/// The menu's slot rules (both sides): the grid and the return area take anything, the filter slot one configured item
/// filter (its Slot's getSlotStackLimit of 1), the result is drawn by the screen and taken by a button.
pub(crate) fn slot_rule(slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    match slot {
        SLOT_RESULT => (false, None),
        SLOT_FILTER => (filter_ok(stack), Some(1)),
        _ => (true, None),
    }
}

fn facing_at(host: &dyn Host, level: LevelRef, pos: Pos) -> usize {
    let text = level.block_state(host, pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
    let f = crate::redstone::prop(&text, "facing").unwrap_or("north");
    FACE_NAMES.iter().position(|n| *n == f).unwrap_or(2)
}

// ---- The tick (TileInventoryPanel.doUpdate)

pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let dim = host.dimension().to_owned();
    let facing = facing_at(&*host, level, pos);
    let back = opposite(facing);
    // The colour (set by a dye click, or read from the placed item) as the `dye` state the block tint reads.
    let dye = dye_name(gi(&e.nbt, "color", -1));
    let text = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)).unwrap_or_default();
    if crate::redstone::prop(&text, "dye").is_some_and(|d| d != dye) {
        set_prop_in(host, level, pos, "dye", dye);
    }
    // getIoMode: the IO direction (the back) NONE, every other face DISABLED; setIoMode does nothing.
    let mut modes = [IO_DISABLED; 6];
    modes[back] = IO_NONE;
    if face_modes(&e.nbt) != modes {
        set_face_modes(&mut e.nbt, modes);
    }
    // The ITEMS handler (the return area through the back) is denied while extraction is disabled.
    let closed = i32::from(extraction_disabled(&e.nbt));
    if gi(&e.nbt, "hz_items_closed", 0) != closed {
        si(&mut e.nbt, "hz_items_closed", closed);
    }
    let mut fuel = fuel_of(e, m);
    if work(e, 20) {
        scan_network(host, &dim, pos, facing, back, e, &mut fuel);
    }
    if let Some(net) = net_of(e) {
        match crate::conduits::data::state(net) {
            Some((cc, sources)) => {
                let generation = db::ensure(&dim, net, cc, &sources);
                if gi(&e.nbt, "hz_gen", -1) != generation as i32 {
                    si(&mut e.nbt, "hz_gen", generation as i32);
                }
                db::tick(host, &dim, net, &mut fuel);
            }
            None => lost(e),
        }
    }
    set_fuel(e, m, fuel);
    update_result(&*host, level, &dim, pos, e);
    note_stored(&*host, e);
}

fn lost(e: &mut Fields) {
    rm(&mut e.nbt, "hz_net");
    rm(&mut e.nbt, "hz_gen");
    si(&mut e.nbt, "hasConnection", 0);
    si(&mut e.nbt, "active", 0);
}

/// scanNetwork: the data conduit behind the panel (its external connection towards the panel's face) gives the
/// database; the change logs go out, the panel refuels and is active when the database is operational.
fn scan_network(host: &mut dyn ServerHost, dim: &str, pos: Pos, facing: usize, back: usize, e: &mut Fields, fuel: &mut Fuel) {
    let p = step(pos, back);
    let found = Sv::here(host).and_then(|sv| crate::conduits::data::handler_at(&sv, p, facing));
    let Some((net, cc, sources)) = found else {
        lost(e);
        return;
    };
    let generation = db::ensure(dim, net, cc, &sources);
    si(&mut e.nbt, "hz_net", net as i32);
    si(&mut e.nbt, "hz_gen", generation as i32);
    st(|s| s.due.insert((dim.to_owned(), pos)));
    fuel.refuel();
    si(&mut e.nbt, "hasConnection", 1);
    let active = db::with_db(dim, net, |d| d.operational(fuel)).unwrap_or(false);
    si(&mut e.nbt, "active", i32::from(active));
}

// ---- Crafting

fn crafting_id() -> Option<Identifier> {
    Identifier::parse("minecraft:crafting").ok()
}

fn recipe(host: &dyn Host, level: LevelRef, grid: &[Option<ItemStack>]) -> Option<RecipeMatch> {
    if grid.iter().all(Option::is_none) {
        return None;
    }
    let input = RecipeInput::Crafting { width: 3, height: 3, slots: grid.to_vec() };
    level.recipe_for(host, &crafting_id()?, &input).ok().flatten()
}

/// onCraftMatrixChanged: the result slot follows the grid.
fn update_result(host: &dyn Host, level: LevelRef, dim: &str, pos: Pos, e: &mut Fields) {
    let grid: Vec<Option<ItemStack>> = e.items[GRID].to_vec();
    let k = (dim.to_owned(), pos);
    let cached = st(|s| s.grids.get(&k).filter(|(g, _)| *g == grid).map(|(_, r)| r.clone()));
    let result = match cached {
        Some(r) => r,
        None => {
            let r = recipe(host, level, &grid).map(|r| r.output);
            st(|s| s.grids.insert(k, (grid, r.clone())));
            r
        }
    };
    if e.items[SLOT_RESULT] != result {
        e.items[SLOT_RESULT] = result;
    }
}

fn grid_one_each(e: &Fields) -> Vec<Option<ItemStack>> {
    e.items[GRID].iter().map(|s| s.as_ref().and_then(|s| with_count(s, 1))).collect()
}

fn recipes_of(n: &Compound) -> Vec<Compound> {
    glist(n, "storedCraftingRecipes").iter().filter_map(|t| if let Tag::Compound(c) = t { Some(c.clone()) } else { None }).collect()
}

fn set_recipes(n: &mut Compound, list: Vec<Compound>) {
    n.insert(js("storedCraftingRecipes"), Tag::List(list.into_iter().map(Tag::Compound).collect::<Vec<_>>().into()));
}

/// StoredCraftingRecipe: slots "0".."8" (one item each).
pub(crate) fn recipe_slots(host: &dyn Host, c: &Compound) -> Vec<Option<ItemStack>> {
    (0..9).map(|i| gc(c, &i.to_string()).and_then(|s| stack_from_nbt(host, s))).collect()
}

fn recipe_nbt(host: &dyn Host, slots: &[Option<ItemStack>]) -> Compound {
    let mut c = Compound::new();
    for (i, s) in slots.iter().enumerate() {
        if let Some(s) = s {
            sc(&mut c, &i.to_string(), stack_to_nbt(host, s));
        }
    }
    c
}

/// StoredCraftingRecipe.isEqual: every slot the same item (counts aside).
fn recipe_equal(a: &[Option<ItemStack>], grid: &[Option<ItemStack>]) -> bool {
    (0..9).all(|i| match (a.get(i).cloned().flatten(), grid.get(i).cloned().flatten()) {
        (None, None) => true,
        (Some(x), Some(y)) => x.is_stackable_with(&y),
        _ => false,
    })
}

/// checkCraftingRecipes: whether the grid is one of the stored recipes.
fn stored_exists(host: &dyn Host, e: &Fields) -> bool {
    let grid = e.items[GRID].to_vec();
    recipes_of(&e.nbt).iter().any(|r| recipe_equal(&recipe_slots(host, r), &grid))
}

// ---- The menu data

pub(crate) fn fill_data(e: &Fields, d: &mut [i32]) {
    d[P_ACTIVE] = i32::from(is_active(e));
    d[P_CONN] = gi(&e.nbt, "hasConnection", 0);
    d[P_EXDIS] = i32::from(extraction_disabled(&e.nbt));
    d[P_SORT] = gi(&e.nbt, "guiSortMode", 0).clamp(0, 5);
    d[P_SYNC] = gi(&e.nbt, "guiSync", 0);
    d[P_RECIPES] = recipes_of(&e.nbt).len() as i32;
    let has = e.items.get(SLOT_RESULT).is_some_and(Option::is_some);
    // The flag of a new recipe needs the stored ones read (no host here): kept by the buttons and the tick.
    d[P_CRAFT] = i32::from(has) | if has && gi(&e.nbt, "hz_stored_eq", 0) == 0 { 2 } else { 0 };
    put2(d, P_GEN, gi(&e.nbt, "hz_gen", 0));
    d[P_SET] = gi(&e.nbt, "hz_set", 0);
}

/// The flag `fill_data` reads: the grid is a stored recipe.
fn note_stored(host: &dyn Host, e: &mut Fields) {
    let v = i32::from(stored_exists(host, e));
    if gi(&e.nbt, "hz_stored_eq", 0) != v {
        si(&mut e.nbt, "hz_stored_eq", v);
    }
}

// ---- The player's inventory (vanilla Inventory indices through ENTITY_ITEMS)

fn inv_cap(host: &mut dyn ServerHost, player: u128) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
    let p = host.player(player)?;
    p.entity().capability(&mut *host, &ENTITY_ITEMS, ())
}

fn inv_stack(host: &mut dyn ServerHost, cap: &Capability<dyn ResourceHandler<ItemResource>>, i: usize) -> Option<ItemStack> {
    let a = cap.amount(host, i);
    if a == 0 {
        return None;
    }
    cap.resource(host, i)?.to_stack(a)
}

/// mergeItemStack into the player's inventory: the stacks of the same item first, then the empty slots, in `order`.
/// What went in.
fn insert_player(host: &mut dyn ServerHost, tx: &TransactionContext, cap: &Capability<dyn ResourceHandler<ItemResource>>, stack: &ItemStack, order: &[usize]) -> u32 {
    let r = ItemResource::of(stack);
    let mut left = stack.count();
    for pass in 0..2 {
        for &i in order {
            if left == 0 {
                return stack.count();
            }
            let held = inv_stack(host, cap, i);
            let fits = match (&held, pass) {
                (Some(h), 0) => h.is_stackable_with(stack),
                (None, 1) => true,
                _ => false,
            };
            if fits {
                left -= cap.insert_at(host, tx, i, &r, left).unwrap_or(0).min(left);
            }
        }
    }
    stack.count() - left
}

/// The player's inventory in menu order (the 27 main slots, then the hotbar), and reversed (mergeItemStack's reverse).
fn menu_order() -> Vec<usize> {
    (9..36).chain(0..9).collect()
}

fn reverse_order() -> Vec<usize> {
    let mut v = menu_order();
    v.reverse();
    v
}

/// Gives `stack` to the player: into the inventory, the rest dropped at their feet.
fn give(host: &mut dyn ServerHost, player: u128, stack: ItemStack) {
    let went = match inv_cap(host, player) {
        Some(cap) => host.transaction(|host, tx| Ok::<u32, ()>(insert_player(host, tx, &cap, &stack, &menu_order()))).unwrap_or(0),
        None => 0,
    };
    if let (Some(rest), Some(p)) = (with_count(&stack, stack.count() - went), host.player(player)) {
        let _ = p.drop_stack(host, rest, false);
    }
}

// ---- Moving between the panel's slots

/// mergeItemStack into `range` of the panel's slots: the stacks of the item first, then the empty ones. What is left.
fn merge_into(host: &dyn Host, items: &mut [Option<ItemStack>], range: std::ops::Range<usize>, moving: &ItemStack) -> u32 {
    let most = max_stack(host, moving).min(64);
    let mut left = moving.count();
    for pass in 0..2 {
        for i in range.clone() {
            if left == 0 {
                return 0;
            }
            match items[i].as_mut() {
                Some(h) if pass == 0 && h.is_stackable_with(moving) => {
                    let n = most.saturating_sub(h.count()).min(left);
                    if n > 0 {
                        let _ = h.grow(n);
                        left -= n;
                    }
                }
                None if pass == 1 => {
                    let n = most.min(left);
                    items[i] = with_count(moving, n);
                    left -= n;
                }
                _ => {}
            }
        }
    }
    left
}

/// executeMoveItems from a panel slot into a range of its slots, up to `amount`.
fn move_items(host: &dyn Host, e: &mut Fields, from: usize, to: std::ops::Range<usize>, amount: u32) -> bool {
    if to.contains(&from) || amount == 0 {
        return false;
    }
    let Some(src) = e.items[from].clone() else { return false };
    let n = src.count().min(amount);
    let Some(moving) = with_count(&src, n) else { return false };
    let left = merge_into(host, &mut e.items, to, &moving);
    if left == n {
        return false;
    }
    e.items[from] = with_count(&src, src.count() - (n - left));
    true
}

/// clearCraftingGrid: every grid slot into the return area; true when the grid is empty after.
fn clear_grid(host: &dyn Host, e: &mut Fields) -> bool {
    let mut cleared = true;
    for i in GRID {
        if e.items[i].is_some() {
            move_items(host, e, i, RETURN, 32767);
            if e.items[i].is_some() {
                cleared = false;
            }
        }
    }
    cleared
}

/// transferStackInSlot: from the player into the return area; from the grid into the return area (then the player's
/// inventory, by the game's routing, when the return area can't take it all); the result and the return area into the
/// player's inventory (the game's routing).
pub(crate) fn quick_move(host: &dyn Host, e: &mut Fields, container_slots: usize, slot: usize, moving: &mut ItemStack) -> bool {
    if e.items.len() < 26 {
        e.items.resize(26, None);
    }
    if slot >= container_slots {
        let left = merge_into(host, &mut e.items, RETURN, moving);
        if left == 0 {
            // The whole stack went: the source empties.
            quick_empty();
        } else if left < moving.count() {
            let _ = moving.set_count(left);
        }
        return true;
    }
    if GRID.contains(&slot) {
        let mut trial = e.items.clone();
        if merge_into(host, &mut trial, RETURN, moving) == 0 {
            e.items = trial;
            quick_empty();
            return true;
        }
    }
    false
}

// ---- Fetching from the database (executeFetchItems)

fn first_empty(host: &mut dyn ServerHost, cap: &Capability<dyn ResourceHandler<ItemResource>>) -> Option<usize> {
    // InventoryPlayer.getFirstEmptyStack: the main inventory array in order, hotbar first.
    (0..36).find(|i| cap.amount(host, *i) == 0)
}

#[allow(clippy::too_many_arguments)]
fn fetch(host: &mut dyn ServerHost, player: u128, m: &Mach, e: &mut Fields, dim: &str, pos: Pos, entry: u32, action: i32, carried: &mut Option<ItemStack>) {
    let Some(net) = net_of(e) else { return };
    let stated = st(|s| s.gens.get(&player).copied());
    let Some((generation, stack, have)) = db::with_db(dim, net, |d| d.entries.get(entry as usize).map(|x| (d.generation, x.stack.clone(), x.count))).flatten() else { return };
    if stated != Some(generation) || have <= 0 {
        return;
    }
    let max = max_stack(&*host, &stack);
    let shown = have.min(i64::from(max)) as u32;
    let mut count = match action {
        A_LEFT | A_SHIFT_LEFT => shown,
        A_RIGHT => shown.div_ceil(2),
        A_CTRL_RIGHT | A_WHEEL => 1,
        _ => return,
    };
    let mut fuel = fuel_of(e, m);
    if action == A_SHIFT_LEFT {
        // A player inventory slot: the first empty one (none: nothing).
        let Some(cap) = inv_cap(host, player) else { return };
        let Some(slot) = first_empty(host, &cap) else { return };
        count = count.min(max);
        if let Some(got) = db::extract(host, dim, net, entry, count, &mut fuel) {
            let r = ItemResource::of(&got);
            let went = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert_at(host, tx, slot, &r, got.count()).unwrap_or(0))).unwrap_or(0);
            if let Some(rest) = with_count(&got, got.count() - went.min(got.count())) {
                give(host, player, rest);
            }
        }
    } else {
        // The cursor (the player inventory's stack limit, 64, and the item's own).
        let held = carried.clone();
        match &held {
            Some(h) if !h.is_stackable_with(&stack) => return,
            Some(h) => count = count.min(max.min(64).saturating_sub(h.count())),
            None => count = count.min(max.min(64)),
        }
        if count == 0 {
            return;
        }
        if let Some(got) = db::extract(host, dim, net, entry, count, &mut fuel) {
            *carried = match held {
                Some(h) => with_count(&h, h.count() + got.count()),
                None => Some(got),
            };
        }
    }
    set_fuel(e, m, fuel);
    st(|s| s.due.insert((dim.to_owned(), pos)));
}

/// A fetch into a grid slot (the refill's): up to `count`, merged into what the slot holds. What went in.
fn fetch_into(host: &mut dyn ServerHost, m: &Mach, e: &mut Fields, dim: &str, entry: u32, slot: usize, count: u32) -> u32 {
    let Some(net) = net_of(e) else { return 0 };
    let Some(stack) = db::with_db(dim, net, |d| d.entries.get(entry as usize).map(|x| x.stack.clone())).flatten() else { return 0 };
    let max = max_stack(&*host, &stack).min(64);
    let room = match &e.items[slot] {
        Some(h) if !h.is_stackable_with(&stack) => return 0,
        Some(h) => max.saturating_sub(h.count()),
        None => max,
    };
    let count = count.min(room);
    if count == 0 {
        return 0;
    }
    let mut fuel = fuel_of(e, m);
    let got = db::extract(host, dim, net, entry, count, &mut fuel);
    set_fuel(e, m, fuel);
    let Some(got) = got else { return 0 };
    let n = got.count();
    e.items[slot] = match e.items[slot].take() {
        Some(h) => with_count(&h, h.count() + n),
        None => Some(got),
    };
    n
}

// ---- The refill (CraftingHelper)

/// One ingredient's sources: the panel slots (the return area) and player slots holding it, and the database entry.
struct Cand {
    stack: ItemStack,
    panel_slots: Vec<usize>,
    player_slots: Vec<usize>,
    entry: Option<(u32, i64)>,
    available: i64,
    used: i64,
}

impl Cand {
    fn get_available(&self) -> i64 {
        let mut avail = self.available + self.entry.map_or(0, |e| e.1);
        if avail > 0 && self.used > 1 {
            avail = (avail / self.used).max(1);
        }
        avail
    }
}

#[allow(clippy::too_many_arguments)]
fn find_candidates(host: &mut dyn ServerHost, e: &Fields, dim: &str, inv: &Option<Capability<dyn ResourceHandler<ItemResource>>>, stack: &ItemStack, cands: &mut Vec<Cand>, current: &[Option<usize>]) -> usize {
    if let Some(i) = current.iter().flatten().copied().find(|i| cands[*i].stack.is_stackable_with(stack)) {
        return i;
    }
    let mut c = Cand { stack: stack.clone(), panel_slots: Vec::new(), player_slots: Vec::new(), entry: None, available: 0, used: 0 };
    if extraction_disabled(&e.nbt) {
        for i in RETURN {
            if let Some(s) = e.items[i].as_ref().filter(|s| s.is_stackable_with(stack)) {
                c.panel_slots.push(i);
                c.available += i64::from(s.count());
            }
        }
    }
    if let Some(cap) = inv {
        for i in menu_order() {
            if let Some(s) = inv_stack(host, cap, i).filter(|s| s.is_stackable_with(stack)) {
                c.player_slots.push(i);
                c.available += i64::from(s.count());
            }
        }
    }
    if c.available == 0 {
        if let Some(net) = net_of(e) {
            c.entry = db::with_db(dim, net, |d| d.lookup(stack).map(|id| (id, d.count(id)))).flatten().filter(|(_, n)| *n > 0);
        }
    }
    cands.push(c);
    cands.len() - 1
}

/// CraftingHelper.refill: up to `amount` more of each ingredient into the grid, from the return area (in storage
/// mode), the player's inventory, then the database; as Java, every slot is brought to the same height.
#[allow(clippy::too_many_arguments)]
fn refill(host: &mut dyn ServerHost, player: u128, m: &Mach, e: &mut Fields, dim: &str, pattern: &[Option<ItemStack>], amount: i64) {
    if net_of(e).is_none() {
        // getDatabaseClient: no connection, no refill.
        return;
    }
    let inv = inv_cap(host, player);
    let mut to_process: u16 = 0x1FF;
    let mut max_amount: i64 = 64;
    for _round in 0..64 {
        let mut cands: Vec<Cand> = Vec::new();
        let mut of: [Option<usize>; 9] = [None; 9];
        for idx in 0..9 {
            if to_process & (1 << idx) == 0 {
                continue;
            }
            let p = pattern.get(idx).cloned().flatten();
            let cur = e.items[idx].clone();
            let Some(p) = p else {
                if cur.is_some() {
                    return;
                }
                continue;
            };
            let c = match &cur {
                Some(s) => {
                    if !s.is_stackable_with(&p) {
                        return;
                    }
                    find_candidates(host, e, dim, &inv, s, &mut cands, &of)
                }
                None => {
                    let c = find_candidates(host, e, dim, &inv, &p, &mut cands, &of);
                    // findAllCandidates of one stack: the inventories' if any, else the network's, else none.
                    if cands[c].available <= 0 && cands[c].entry.is_none() {
                        return;
                    }
                    c
                }
            };
            cands[c].used += 1;
            of[idx] = Some(c);
        }
        let mut target = max_amount;
        let mut current = 0i64;
        for idx in 0..9 {
            let Some(c) = of[idx] else { continue };
            let cur = e.items[idx].as_ref().map_or(0, |s| i64::from(s.count()));
            let max = i64::from(max_stack(&*host, &cands[c].stack));
            current = current.max(cur);
            if max > 1 {
                target = target.min(cur + max.min(cands[c].get_available()));
            }
        }
        target = target.min(current + amount);
        let mut progress = false;
        for idx in 0..9 {
            let Some(c) = of[idx] else { continue };
            let mask = 1u16 << idx;
            for s in cands[c].panel_slots.clone() {
                let cur = e.items[idx].as_ref().map_or(0, |s| i64::from(s.count()));
                if cur >= target {
                    break;
                }
                if move_items(&*host, e, s, idx..idx + 1, (target - cur) as u32) {
                    to_process &= !mask;
                    progress = true;
                }
            }
            if let Some(cap) = &inv {
                for s in cands[c].player_slots.clone() {
                    let cur = e.items[idx].as_ref().map_or(0, |s| i64::from(s.count()));
                    if cur >= target {
                        break;
                    }
                    if move_from_player(host, cap, e, s, idx, (target - cur) as u32) {
                        to_process &= !mask;
                        progress = true;
                    }
                }
            }
            let cur = e.items[idx].as_ref().map_or(0, |s| i64::from(s.count()));
            if let Some((id, n)) = cands[c].entry
                && cur < target
            {
                let to_move = n.min(target - cur) as u32;
                fetch_into(host, m, e, dim, id, idx, to_move);
                to_process &= !mask;
            }
            let cur = e.items[idx].as_ref().map_or(0, |s| i64::from(s.count()));
            if cur > 0 {
                max_amount = max_amount.min(cur);
            }
        }
        if !(progress && to_process != 0) {
            break;
        }
    }
}

// ---- JEI's "+" (InventoryPanelRecipeTransferHandler)

/// `menu_transfer` of the panel's menu: the crafting recipe `recipe` into the crafting grid from what the player holds
/// and the panel's database. As Java: the grid is cleared into the return area first (no room: "could not clear");
/// a panel with no network has no database (internal error); an ingredient neither the player's inventory nor the
/// database has is a missing cell; then CraftingHelper.refill brings one craft (shift: as many as fit). Of an
/// ingredient's items the first one held (inventory, then the database) is used. The server checks everything
/// itself: the recipe is looked up by id, the items come from the player's own inventory and the network.
#[allow(clippy::too_many_arguments)]
pub(crate) fn transfer(host: &mut dyn ServerHost, m: &Mach, player: u128, pos: Pos, recipe: &str, max: bool, dry_run: bool, missing: &mut Vec<u32>) -> Option<RecipeTransferResult> {
    let recipes = host.recipes_of_type("minecraft:crafting");
    let Some(r) = recipes.iter().find(|r| r.id == recipe) else { return Some(RecipeTransferResult::NotIntoMenu) };
    let Some(cells) = crate::crafter::cells(r) else { return Some(RecipeTransferResult::NotIntoMenu) };
    let dim = host.dimension().to_owned();
    let level = host.level(&dim)?;
    let entity = host.block_entity(level, pos)?;
    let items: Vec<Option<ItemStack>> = (0..26u32).map(|i| entity.item_slot(&*host, i).ok().flatten()).collect();
    let nbt = entity.data(&*host).unwrap_or_default();
    let original = items.clone();
    let before = nbt.clone();
    let mut e = Fields { nbt, items, ..Fields::default() };
    if net_of(&e).is_none() {
        return Some(RecipeTransferResult::NotIntoMenu);
    }
    if !dry_run && !clear_grid(&*host, &mut e) {
        return Some(RecipeTransferResult::NoRoom);
    }
    let inv = inv_cap(host, player);
    let mut pattern: Vec<Option<ItemStack>> = vec![None; 9];
    let mut lacking: Vec<u32> = Vec::new();
    for (grid, cell, ing) in &cells {
        let keys: Vec<ItemKey> = match ing.item_keys(&*host) {
            Ok(k) => k.to_vec(),
            Err(_) => ing.order.iter().filter_map(|id| item_key(id)).collect(),
        };
        let mut pick = None;
        for k in keys {
            let Some(stack) = new_stack(key_id(k), 1) else { continue };
            let mut cands = Vec::new();
            let c = find_candidates(host, &e, &dim, &inv, &stack, &mut cands, &[]);
            if cands[c].available > 0 || cands[c].entry.is_some() {
                pick = Some(stack);
                break;
            }
        }
        match pick {
            Some(stack) => pattern[*grid] = Some(stack),
            None => lacking.push(*cell as u32),
        }
    }
    if !lacking.is_empty() {
        if dry_run {
            lacking.sort_unstable();
            lacking.dedup();
            missing.extend(lacking);
        }
        return Some(RecipeTransferResult::Missing);
    }
    if dry_run {
        return Some(RecipeTransferResult::Moves);
    }
    refill(host, player, m, &mut e, &dim, &pattern, if max { 64 } else { 1 });
    update_result(&*host, level, &dim, pos, &mut e);
    note_stored(&*host, &mut e);
    // Written back as the other transfers do: the changed slots in one transaction, the changed data kept.
    let done = host.transaction(|host, tx| {
        for (i, after) in e.items.iter().enumerate() {
            if original.get(i) != Some(after) {
                entity.set_item_slot(host, tx, i as u32, after.clone()).map_err(|_| ())?;
            }
        }
        Ok::<(), ()>(())
    });
    let mut changed = Compound::new();
    for (k, v) in e.nbt.iter() {
        if before.get(k) != Some(v) {
            changed.insert(k.clone(), v.clone());
        }
    }
    if !changed.is_empty() {
        let _ = entity.merge_keep(host, changed);
    }
    st(|s| s.due.insert((dim, pos)));
    Some(if done.is_ok() { RecipeTransferResult::Moves } else { RecipeTransferResult::NoRoom })
}

/// executeMoveItems from a player inventory slot into grid slot `to`, up to `amount`.
fn move_from_player(host: &mut dyn ServerHost, cap: &Capability<dyn ResourceHandler<ItemResource>>, e: &mut Fields, from: usize, to: usize, amount: u32) -> bool {
    let Some(src) = inv_stack(host, cap, from) else { return false };
    let max = max_stack(&*host, &src).min(64);
    let room = match &e.items[to] {
        Some(h) if !h.is_stackable_with(&src) => return false,
        Some(h) => max.saturating_sub(h.count()),
        None => max,
    };
    let n = room.min(amount).min(src.count());
    if n == 0 {
        return false;
    }
    let r = ItemResource::of(&src);
    let got = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract_at(host, tx, from, &r, n).unwrap_or(0).min(n))).unwrap_or(0);
    if got == 0 {
        return false;
    }
    e.items[to] = match e.items[to].take() {
        Some(h) => with_count(&h, h.count() + got),
        None => with_count(&src, got),
    };
    true
}

// ---- Taking the result (SlotCraftingWrapper)

/// The result taken: one craft onto the cursor, or (shift) as many as the inventory takes, each consuming one of
/// every ingredient and leaving its remainder (into the emptied slot, else to the player).
fn craft(host: &mut dyn ServerHost, player: u128, level: LevelRef, e: &mut Fields, carried: &mut Option<ItemStack>, all: bool) {
    let inv = if all { inv_cap(host, player) } else { None };
    let mut made: Option<ItemStack> = None;
    for _ in 0..if all { 9 * 64 } else { 1 } {
        let grid: Vec<Option<ItemStack>> = e.items[GRID].to_vec();
        let Some(hit) = recipe(&*host, level, &grid) else { break };
        let out = hit.output.clone();
        if made.as_ref().is_some_and(|m| !m.is_stackable_with(&out)) {
            break;
        }
        if all {
            let Some(cap) = &inv else { break };
            let ok = host
                .transaction(|host, tx| if insert_player(host, tx, cap, &out, &reverse_order()) == out.count() { Ok(()) } else { Err(()) })
                .is_ok();
            if !ok {
                break;
            }
        } else {
            let max = max_stack(&*host, &out);
            match carried.as_ref() {
                Some(c) if !c.is_stackable_with(&out) || c.count() + out.count() > max => break,
                Some(c) => *carried = with_count(c, c.count() + out.count()),
                None => *carried = Some(out.clone()),
            }
        }
        made = Some(out);
        for i in GRID {
            let Some(s) = e.items[i].clone() else { continue };
            e.items[i] = with_count(&s, s.count() - 1);
            if let Some(Some(rem)) = hit.remainders.get(i) {
                if e.items[i].is_none() {
                    e.items[i] = Some(rem.clone());
                } else {
                    give(host, player, rem.clone());
                }
            }
        }
    }
}

// ---- The buttons

#[allow(clippy::too_many_arguments)]
pub(crate) fn button(host: &mut dyn ServerHost, player: u128, pos: Pos, e: &mut Fields, m: &Mach, id: i32, carried: &mut Option<ItemStack>) {
    let dim = host.dimension().to_owned();
    let Some(level) = host.level(&dim) else { return };
    if e.items.len() < 26 {
        e.items.resize(26, None);
    }
    match id {
        x if x >= B_FETCH => fetch(host, player, m, e, &dim, pos, ((x - B_FETCH) >> 4) as u32, (x - B_FETCH) & 0xF, carried),
        x if x >= B_GEN => {
            st(|s| s.gens.insert(player, (x - B_GEN) as u32));
        }
        x if (B_SORT..B_SORT + 6).contains(&x) => {
            si(&mut e.nbt, "guiSortMode", x - B_SORT);
            bump_settings(e);
        }
        B_SYNC | 411 => {
            si(&mut e.nbt, "guiSync", id - B_SYNC);
            bump_settings(e);
        }
        B_EXTRACTION => {
            let v = !extraction_disabled(&e.nbt);
            si(&mut e.nbt, "extractionDisabled", i32::from(v));
        }
        B_CLEAR => {
            clear_grid(&*host, e);
        }
        B_REFILL | 415 => {
            // The refill button acts while the grid makes something (createFromSlots of the grid).
            if e.items[SLOT_RESULT].is_some() {
                let pattern = grid_one_each(e);
                refill(host, player, m, e, &dim, &pattern, if id == B_REFILL { 1 } else { 64 });
            }
        }
        B_STORE => {
            let mut list = recipes_of(&e.nbt);
            if list.len() < MAX_RECIPES && e.items[SLOT_RESULT].is_some() && !stored_exists(&*host, e) {
                let slots = grid_one_each(e);
                if slots.iter().any(Option::is_some) {
                    list.push(recipe_nbt(&*host, &slots));
                    set_recipes(&mut e.nbt, list);
                    bump_settings(e);
                }
            }
        }
        x if (B_LOAD..B_LOAD + MAX_RECIPES as i32).contains(&x) || (B_LOAD_STACKS..B_LOAD_STACKS + MAX_RECIPES as i32).contains(&x) => {
            let stacks = x >= B_LOAD_STACKS;
            let i = (x - if stacks { B_LOAD_STACKS } else { B_LOAD }) as usize;
            let Some(r) = recipes_of(&e.nbt).get(i).cloned() else { return };
            // fillFromStoredRecipe: the grid cleared into the return area first, then refilled.
            if clear_grid(&*host, e) {
                let pattern = recipe_slots(&*host, &r);
                refill(host, player, m, e, &dim, &pattern, if stacks { 64 } else { 1 });
            }
        }
        x if (B_DELETE..B_DELETE + MAX_RECIPES as i32).contains(&x) => {
            let mut list = recipes_of(&e.nbt);
            let i = (x - B_DELETE) as usize;
            if i < list.len() {
                list.remove(i);
                set_recipes(&mut e.nbt, list);
                bump_settings(e);
            }
        }
        B_CRAFT | 451 => craft(host, player, level, e, carried, id == 451),
        _ => return,
    }
    update_result(&*host, level, &dim, pos, e);
    note_stored(&*host, e);
    let c = crate::recipes::caches(&*host);
    fill_machine_data(&*host, &c, e, m);
    st(|s| s.due.insert((dim, pos)));
}

/// The filter text typed into the screen (PacketGuiSettings' filter), from the player viewing the panel; at most 32
/// characters (GuiTextField's default limit).
fn set_filter(host: &mut dyn ServerHost, player: u128, text: &str) {
    let Some((dim, pos)) = viewing(player) else { return };
    let open = host.player(player).and_then(|p| p.container_menu(&*host)).and_then(|m| m.kind(&*host)).flatten();
    if open.as_deref() != Some(PANEL) {
        return;
    }
    let text: String = text.chars().filter(|c| !c.is_control()).take(32).collect();
    let Some(level) = host.level(&dim) else { return };
    let Some(be) = host.block_entity(level, pos) else { return };
    let Some(nbt) = be.data(&*host) else { return };
    if gs(&nbt, "guiFilterString").unwrap_or_default() == text {
        return;
    }
    let mut c = Compound::new();
    ss(&mut c, "guiFilterString", &text);
    si(&mut c, "hz_set", gi(&nbt, "hz_set", 0).wrapping_add(1) & 0x7FFF);
    let _ = be.merge_keep(host, c);
}

/// The client's messages: 1 + the filter text (UTF-8).
pub(crate) struct FromClient;

impl IPayloadHandler for FromClient {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(player) = cx.player() else { return Ok(()) };
        let player = player.uuid();
        let Ok(host) = cx.server_host() else { return Ok(()) };
        let data = &payload.0;
        if data.first() == Some(&1) && data.len() <= 1 + 4 * 32 {
            if let Ok(text) = std::str::from_utf8(&data[1..]) {
                set_filter(host, player, text);
            }
        }
        Ok(())
    }
}

/// The `dye` block state values: `none`, then the sixteen dyes in DyeColor order (the `color` field's index + 1).
pub(crate) const DYE_NAMES: [&str; 17] = [
    "none", "black", "red", "green", "brown", "blue", "purple", "cyan", "silver", "gray", "pink", "lime", "yellow", "light_blue",
    "magenta", "orange", "white",
];

/// The `dye` state for a stored `color` (-1 or missing: none).
pub(crate) fn dye_name(color: i32) -> &'static str {
    usize::try_from(color).ok().and_then(|c| DYE_NAMES.get(c + 1)).copied().unwrap_or("none")
}

/// BlockInventoryPanel.getBlockTint / getItemTint: `MapColor.getMapColor(color).colorValue`, or with
/// `personal.candyColors` the dye's own `EnumDyeColor.getColorValue`; opaque ARGB. `None` (no dye): white.
pub(crate) fn dye_tint(name: &str, candy: bool) -> u32 {
    const MAP: [u32; 16] = [
        0x191919, 0x993333, 0x667F33, 0x664C33, 0x334CB2, 0x7F3FB2, 0x4C7F99, 0x999999, 0x4C4C4C, 0xF27FA5, 0x7FCC19,
        0xE5E533, 0x6699D8, 0xB24CD8, 0xD87F33, 0xFFFFFF,
    ];
    const CANDY: [u32; 16] = [
        0x1D1D21, 0xB02E26, 0x5E7C16, 0x835432, 0x3C44AA, 0x8932B8, 0x169C9C, 0x9D9D97, 0x474F52, 0xF38BAA, 0x80C71F,
        0xFED83D, 0x3AB3DA, 0xC74EBD, 0xF9801D, 0xF9FFFE,
    ];
    let rgb = DYE_NAMES.iter().position(|n| *n == name).filter(|i| *i > 0).map_or(0xFFFFFF, |i| if candy { CANDY[i - 1] } else { MAP[i - 1] });
    0xFF00_0000 | rgb
}

/// The block's tint (layer 1: the faces with `tintindex` 1), from its `dye` state: a tint source gets no block
/// entity, so the colour is a block state kept in step with the `color` field (see `tick`).
struct DyeTint;

impl BlockTintSource for DyeTint {
    fn color(&self, state: &BlockState, metadata: &dyn BlockMetadata) -> u32 {
        let name = (*state).property(metadata, "dye").ok().flatten().unwrap_or("none");
        dye_tint(name, crate::config::bool(crate::config::k::PERSONAL_CANDY_COLORS))
    }
}

/// `register_block_tint_sources` and `register_item_tint_sources`: the panel's tint index 1.
pub(crate) fn register_block_tints(event: &mut RegisterBlockTintSourcesEvent<'_>) {
    let layers = vec![TintLayer::Vanilla(VanillaTint::Constant(0xFFFF_FFFF)), TintLayer::from(std::sync::Arc::new(DyeTint))];
    event.sources.register(layers, vec![PANEL.to_owned()]);
}

pub(crate) fn register_item_tints(event: &mut RegisterItemTintSourcesEvent<'_>) {
    if let Ok(id) = Identifier::parse("enderio:panel_dye") {
        event.register(id, |_config| {
            Ok(|_host: &dyn ClientHost, input: &ItemTintInput<'_>| {
                let color = custom_data(input.stack).map_or(-1, |d| gi(&d, "color", -1));
                dye_tint(dye_name(color), crate::config::bool(crate::config::k::PERSONAL_CANDY_COLORS))
            })
        });
    }
}

/// BlockInventoryPanel.onBlockClicked: a sneaking player's dye colours the panel (setColor; the `color` field, which
/// `tick` shows as the `dye` block state the tint reads).
pub(crate) fn left_click(host: &mut dyn ServerHost, event: &LeftClickBlockEvent) {
    let Some(level) = here(&*host) else { return };
    if level.block(&*host, event.pos).is_none_or(|b| b.id(&*host) != Some(PANEL)) {
        return;
    }
    let Some(p) = host.players().acting_player() else { return };
    if !sneaking(&*host, p) {
        return;
    }
    let held = LivingRef::new(p.entity()).with_hand_item(&*host, Hand::Main, |s| s.project()).flatten();
    let Some(col) = held.as_ref().and_then(crate::conduits::model::dye_of) else { return };
    let Some(be) = host.block_entity(level, event.pos) else { return };
    let mut c = Compound::new();
    si(&mut c, "color", col);
    let _ = be.merge_keep(host, c);
    sync_in(host, level, event.pos);
}

// ---- The item lists (PacketItemList, PacketDatabaseReset) and the settings (PacketGuiSettingsUpdated)

const MESSAGE_BYTES: usize = 512 * 1024;

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// One list message: 1, generation, reset, count, then (entry, count, has a definition, its length and NBT bytes).
fn encode_lists(generation: u32, reset: bool, records: &[(u32, u32, Option<Vec<u8>>)]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    let mut n = 0u32;
    let mut first = true;
    let flush = |body: &mut Vec<u8>, n: &mut u32, first: &mut bool, out: &mut Vec<Vec<u8>>| {
        let mut m = vec![1u8];
        put_u32(&mut m, generation);
        m.push(u8::from(reset && *first));
        put_u32(&mut m, *n);
        m.append(body);
        out.push(m);
        *n = 0;
        *first = false;
    };
    for (id, count, def) in records {
        let mut rec = Vec::new();
        put_u32(&mut rec, *id);
        put_u32(&mut rec, *count);
        match def {
            Some(b) => {
                rec.push(1);
                put_u32(&mut rec, b.len() as u32);
                rec.extend_from_slice(b);
            }
            None => rec.push(0),
        }
        if !body.is_empty() && body.len() + rec.len() > MESSAGE_BYTES {
            flush(&mut body, &mut n, &mut first, &mut out);
        }
        body.extend_from_slice(&rec);
        n += 1;
    }
    if n > 0 || first {
        flush(&mut body, &mut n, &mut first, &mut out);
    }
    out
}

fn stack_bytes(host: &dyn Host, s: &ItemStack) -> Option<Vec<u8>> {
    Tag::Compound(s.to_nbt(host)?).to_network_bytes().ok()
}

fn send(host: &mut dyn ServerHost, player: u128, bytes: Vec<u8>) -> bool {
    let Some(p) = host.player(player) else { return false };
    p.send_payload(host, &PayloadId(CHANNEL.to_owned()), PayloadBytes(bytes)).is_ok()
}

/// The viewer's list: everything again after a reset (a new generation), else the entries changed since it was last
/// sent, with the definition of any it has not had.
fn send_list(host: &mut dyn ServerHost, player: u128, v: &mut Viewer, net: Option<u32>) {
    let Some(net) = net else {
        if v.seen_gen != 0 {
            for m in encode_lists(0, true, &[]) {
                send(host, player, m);
            }
            v.seen_gen = 0;
            v.known.clear();
        }
        return;
    };
    let snap = db::with_db(&v.dim, net, |d| {
        let reset = d.generation != v.seen_gen;
        let ids: Vec<u32> = if reset { (0..d.entries.len() as u32).filter(|i| d.count(*i) > 0).collect() } else { d.changed_since(v.stamp) };
        let recs: Vec<(u32, u32, Option<ItemStack>)> = ids
            .into_iter()
            .map(|id| {
                let def = (reset || !v.known.contains(&id)).then(|| d.entries[id as usize].stack.clone());
                (id, d.count(id).min(i64::from(u32::MAX)) as u32, def)
            })
            .collect();
        (d.generation, d.stamp, reset, recs)
    });
    let Some((generation, stamp, reset, recs)) = snap else { return };
    if reset {
        v.known.clear();
    }
    if !reset && recs.is_empty() {
        v.stamp = stamp;
        return;
    }
    let records: Vec<(u32, u32, Option<Vec<u8>>)> = recs
        .into_iter()
        .map(|(id, n, def)| {
            let bytes = def.and_then(|s| stack_bytes(&*host, &s));
            (id, n, bytes)
        })
        .collect();
    for (id, _, def) in &records {
        if def.is_some() {
            v.known.insert(*id);
        }
    }
    for m in encode_lists(generation, reset, &records) {
        send(host, player, m);
    }
    v.seen_gen = generation;
    v.stamp = stamp;
}

/// The settings for the screen: the filter text and the stored recipes with their results (worked out here: the
/// client has no recipes to match).
fn send_settings(host: &mut dyn ServerHost, player: u128, level: LevelRef, nbt: &Compound) {
    let mut c = Compound::new();
    ss(&mut c, "filter", &gs(nbt, "guiFilterString").unwrap_or_default());
    si(&mut c, "sort", gi(nbt, "guiSortMode", 0));
    si(&mut c, "sync", gi(nbt, "guiSync", 0));
    let mut list = Vec::new();
    for r in recipes_of(nbt) {
        let slots = recipe_slots(&*host, &r);
        let mut out = recipe_nbt(&*host, &slots);
        if let Some(res) = recipe(&*host, level, &slots).map(|m| m.output) {
            sc(&mut out, "result", stack_to_nbt(&*host, &res));
        }
        list.push(Tag::Compound(out));
    }
    c.insert(js("recipes"), Tag::List(list.into()));
    let Ok(bytes) = Tag::Compound(c).to_network_bytes() else { return };
    let mut m = vec![2u8];
    m.extend_from_slice(&bytes);
    send(host, player, m);
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let list: Vec<u128> = st(|s| {
        s.ticks += 1;
        s.viewers.keys().copied().collect()
    });
    let due = st(|s| std::mem::take(&mut s.due));
    for player in list {
        let open = host.player(player).and_then(|p| p.container_menu(&*host)).and_then(|m| m.kind(&*host)).flatten();
        if open.as_deref() != Some(PANEL) {
            st(|s| {
                s.viewers.remove(&player);
                s.gens.remove(&player);
            });
            continue;
        }
        let Some(mut v) = st(|s| s.viewers.remove(&player)) else { continue };
        let nbt = host.level(&v.dim).and_then(|l| host.block_entity(l, v.pos)).and_then(|b| b.data(&*host));
        if let (Some(nbt), Some(level)) = (nbt, host.level(&v.dim)) {
            let net = { let n = gi(&nbt, "hz_net", -1); (n >= 0).then_some(n as u32) };
            if v.fresh || due.contains(&(v.dim.clone(), v.pos)) {
                send_list(host, player, &mut v, net);
            }
            let set = gi(&nbt, "hz_set", 0);
            if v.fresh || v.set_seen != set {
                send_settings(host, player, level, &nbt);
                v.set_seen = set;
            }
            v.fresh = false;
        }
        st(|s| {
            s.viewers.insert(player, v);
        });
    }
    if st(|s| s.ticks % 100 == 0) {
        db::prune(|_, n| crate::conduits::data::alive(n));
        st(|s| s.grids.clear());
    }
}

// ---- The panel's menu part

/// The panel's menu: its slot rules, its buttons, and kept open for a remote's holder far away.
pub(crate) struct PanelMenu;

#[mod_api::sunrise_part]
impl MenuPart for PanelMenu {
    fn menu_slot_rules(&self, _host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        let (ok, most) = slot_rule(event.slot, event.stack);
        event.may_place = ok;
        if event.slot == SLOT_RESULT {
            event.may_pickup = false;
        }
        if let Some(n) = most {
            event.max_stack = n;
        }
    }

    fn menu_button_valid(&self, _host: &dyn Host, event: &mut MenuButtonValidEvent<'_>) -> Flow {
        if event.block.is_some() { Flow::Cancel } else { Flow::Continue }
    }

    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        if event.context.pos.is_none() {
            return;
        }
        let (player, id) = (event.context.player, event.context.id);
        let carried = &mut *event.carried;
        scope_copy(&mut event.subject, |host, pos, entity| {
            let Some(m) = mach(PANEL) else { return };
            button(host, player, pos, entity, m, id, carried);
        });
    }

    /// InventoryPanelContainer.canInteractWith: in reach of the block, or a remote in hand with energy.
    fn menu_still_valid(&self, _context: &dyn LoopContext, event: &mut MenuStillValidEvent<'_>) {
        if !event.valid && super::remote::keeps_open(event.player) {
            event.valid = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_buttons_round_trip() {
        let id = fetch_button(12345, A_RIGHT).unwrap();
        assert!(id >= B_FETCH);
        assert_eq!(((id - B_FETCH) >> 4) as u32, 12345);
        assert_eq!((id - B_FETCH) & 0xF, A_RIGHT);
        assert!(fetch_button(MAX_ENTRY, A_LEFT).is_none());
        let max = fetch_button(MAX_ENTRY - 1, A_WHEEL).unwrap();
        assert!(max > 0);
        // A generation button stays below the fetches.
        assert!(B_GEN | 0x03FF_FFFF < B_FETCH);
    }

    #[test]
    fn list_messages_split() {
        let recs: Vec<(u32, u32, Option<Vec<u8>>)> = (0..10).map(|i| (i, i * 2, Some(vec![7u8; 200 * 1024]))).collect();
        let msgs = encode_lists(42, true, &recs);
        assert!(msgs.len() > 1);
        // Only the first carries the reset flag.
        assert_eq!(msgs[0][5], 1);
        assert!(msgs[1..].iter().all(|m| m[5] == 0));
        let total: u32 = msgs.iter().map(|m| u32::from_be_bytes([m[6], m[7], m[8], m[9]])).sum();
        assert_eq!(total, 10);
        // An empty reset still goes.
        assert_eq!(encode_lists(0, true, &[]).len(), 1);
    }
}

#[cfg(test)]
mod dye_tests {
    use super::*;

    #[test]
    fn dye_states_follow_the_stored_colour() {
        assert_eq!(dye_name(-1), "none");
        assert_eq!(dye_name(0), "black");
        assert_eq!(dye_name(12), "light_blue");
        assert_eq!(dye_name(15), "white");
        assert_eq!(dye_name(16), "none");
    }

    #[test]
    fn tints_are_map_colours_or_candy_colours() {
        assert_eq!(dye_tint("none", false), 0xFFFF_FFFF);
        assert_eq!(dye_tint("red", false), 0xFF99_3333);
        assert_eq!(dye_tint("red", true), 0xFFB0_2E26);
        assert_eq!(dye_tint("white", false), 0xFFFF_FFFF);
    }
}
