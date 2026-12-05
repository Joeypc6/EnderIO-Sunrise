//! The Crafter and the Simple Crafter (machines/machine/crafter: TileCrafter, DummyCraftingGrid, ContainerCrafter,
//! GuiCrafter, PacketCrafter; machines/integration/jei/CrafterRecipeTransferHandler) on the machine framework: a 3x3
//! ghost recipe, nine buffer slots each taking only its cell's item, a craft (with the game's own crafting recipes,
//! `LevelRef::recipe_for`) every few ticks for its energy, the result and the recipe's leftovers out through the
//! output slot and the output queue.

use crate::machine::*;
use crate::recipes::*;
use crate::ui::{button, icon, inside, power_bar, rft, spr};
use crate::util::*;
use mod_api::*;
use std::sync::Mutex;

pub(crate) const CRAFTER: &str = "enderio:crafter";
pub(crate) const SIMPLE: &str = "enderio:simple_crafter";
pub(crate) const INPUTS: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8];
const OUTPUT: usize = 9;
/// CRAFTER_POWER_CRAFT: both crafters craft with the normal one's key (TileCrafter.processTasks).
const USE_CRAFT: &str = "enderio:block_crafter/use_craft";
/// CRAFTER_SPEED.
const SPEED: &str = "enderio:block_crafter/speed";

/// TileCrafter.getTicksPerCraft: 10 / speed (the Simple Crafter: 20).
pub(crate) fn ticks_per_craft(simple: bool, speed: i32) -> i32 {
    if simple {
        20
    } else if speed > 0 {
        10 / speed
    } else {
        10
    }
}

// ---- The ghost grid (DummyCraftingGrid: nine cells and the result), kept as `craftingGrid`

pub(crate) fn grid(host: &dyn Host, n: &Compound) -> Vec<Option<ItemStack>> {
    let mut out = vec![None; 10];
    for t in glist(n, "craftingGrid") {
        let Tag::Compound(c) = t else { continue };
        let slot = gi(c, "Slot", -1);
        if (0..10).contains(&slot) {
            out[slot as usize] = stack_from_nbt(host, c);
        }
    }
    out
}

fn grid_tag(host: &dyn Host, g: &[Option<ItemStack>]) -> Tag {
    let list: Vec<Tag> = g
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let mut c = stack_to_nbt(host, s.as_ref()?);
            si(&mut c, "Slot", i as i32);
            Some(Tag::Compound(c))
        })
        .collect();
    Tag::List(list.into())
}

fn set_grid(host: &dyn Host, n: &mut Compound, g: &[Option<ItemStack>]) {
    n.insert(js("craftingGrid"), grid_tag(host, g));
}

/// bufferStacks (true until switched off).
pub(crate) fn buffer_stacks(n: &Compound) -> bool {
    gi(n, "bufferStacks", 1) != 0
}

/// AbstractMachineEntity's output queue (`outputQueue`, kept on the item).
fn queue(host: &dyn Host, n: &Compound) -> Vec<ItemStack> {
    glist(n, "outputQueue").iter().filter_map(|t| if let Tag::Compound(c) = t { stack_from_nbt(host, c) } else { None }).collect()
}

fn set_queue(host: &dyn Host, n: &mut Compound, q: &[ItemStack]) {
    n.insert(js("outputQueue"), Tag::List(q.iter().map(|s| Tag::Compound(stack_to_nbt(host, s))).collect::<Vec<_>>().into()));
}

// ---- Slots

/// PredicateItemStackMatch: an input takes only the item of the cell above it (isItemEqualIgnoreDurability).
pub(crate) fn valid_for_slot(host: &dyn Host, e: &Fields, slot: usize, stack: &ItemStack) -> bool {
    slot < 9 && grid(host, &e.nbt)[slot].as_ref().is_some_and(|g| g.same_item(stack))
}

/// The inputs' getMaxStackSize: 64 while buffering stacks, else 1.
pub(crate) fn stack_limit(e: &Fields, slot: usize) -> Option<u32> {
    (slot < 9).then(|| if buffer_stacks(&e.nbt) { 64 } else { 1 })
}

fn entity_data(host: &dyn Host, context: &MenuSlotContext) -> Option<Compound> {
    let pos = context.pos?;
    host.block_entity(host.level(host.dimension())?, pos)?.data(host)
}

pub(crate) fn menu_valid(host: &dyn Host, slot: usize, stack: &ItemStack, context: &MenuSlotContext) -> bool {
    let Some(n) = entity_data(host, context) else { return slot < 9 };
    let e = Fields { nbt: n, ..Fields::default() };
    valid_for_slot(host, &e, slot, stack)
}

pub(crate) fn menu_limit(host: &dyn Host, slot: usize, context: &MenuSlotContext) -> Option<u32> {
    let n = entity_data(host, context).unwrap_or_default();
    stack_limit(&Fields { nbt: n, ..Fields::default() }, slot)
}

// ---- Crafting

/// The game's crafting match of a 3x3 grid.
fn crafting(host: &dyn Host, level: LevelRef, cells: Vec<Option<ItemStack>>) -> Option<RecipeMatch> {
    let kind = Identifier::parse("minecraft:crafting").ok()?;
    level.recipe_for(host, &kind, &RecipeInput::Crafting { width: 3, height: 3, slots: cells }).ok().flatten()
}

/// updateCraftingOutput: the result of the ghost recipe.
fn update_output(host: &dyn Host, level: LevelRef, g: &mut [Option<ItemStack>]) {
    let cells: Vec<Option<ItemStack>> = g[..9].iter().map(|s| s.as_ref().and_then(|s| with_count(s, 1))).collect();
    g[9] = crafting(host, level, cells).map(|m| m.output);
}

/// canCraft: every cell of the recipe finds its item among the inputs, one each.
pub(crate) fn can_craft(g: &[Option<ItemStack>], items: &[Option<ItemStack>]) -> bool {
    let mut used = [0u32; 9];
    let (mut found, mut required) = (0, 0);
    for req in g[..9].iter().flatten() {
        required += 1;
        for i in 0..9 {
            if let Some(s) = items.get(i).and_then(Option::as_ref)
                && s.count() > used[i]
                && s.same_item(req)
            {
                found += 1;
                used[i] += 1;
                break;
            }
        }
    }
    found == required
}

/// canMergeOutput: the output slot is empty, or takes the recipe's result on top.
fn can_merge_output(host: &dyn Host, g: &[Option<ItemStack>], items: &[Option<ItemStack>]) -> bool {
    let Some(old) = items.get(OUTPUT).cloned().flatten() else { return true };
    let Some(out) = g[9].as_ref() else { return false };
    old.is_stackable_with(out) && max_stack(host, out) >= old.count() + out.count()
}

/// mergeOutput: onto the output's stack (what fits), or into it when empty. Whether all of it went.
fn merge_output(host: &dyn Host, items: &mut [Option<ItemStack>], stack: &mut Option<ItemStack>) -> bool {
    let Some(s) = stack.clone() else { return true };
    match items[OUTPUT].clone() {
        None => {
            items[OUTPUT] = Some(s);
            *stack = None;
            true
        }
        Some(old) if old.is_stackable_with(&s) && old.count() < max_stack(host, &old) => {
            let n = (max_stack(host, &old) - old.count()).min(s.count());
            items[OUTPUT] = with_count(&old, old.count() + n);
            *stack = with_count(&s, s.count() - n);
            stack.is_none()
        }
        _ => false,
    }
}

/// craftRecipe: one of each cell's item taken from the inputs, matched by the game, the result out, the leftovers
/// (a bucket's) into the queue. With no match the taken items go into the queue.
fn craft(host: &dyn Host, level: LevelRef, g: &[Option<ItemStack>], e: &mut Fields, q: &mut Vec<ItemStack>) -> bool {
    let mut cells: Vec<Option<ItemStack>> = vec![None; 9];
    for (j, req) in g[..9].iter().enumerate() {
        let Some(req) = req else { continue };
        for i in 0..9 {
            if e.items[i].as_ref().is_some_and(|s| s.same_item(req)) {
                cells[j] = e.items[i].as_ref().and_then(|s| with_count(s, 1));
                shrink(&mut e.items[i], 1);
                break;
            }
        }
    }
    let Some(m) = crafting(host, level, cells.clone()) else {
        q.extend(cells.into_iter().flatten());
        return false;
    };
    q.extend(m.remainders.into_iter().flatten());
    let mut out = Some(m.output);
    if !merge_output(host, &mut e.items, &mut out) {
        q.extend(out);
    }
    true
}

/// useEnergy(key): the whole amount, or nothing.
fn use_whole(e: &mut Fields, n: i32) -> bool {
    let stored = energy(e);
    if n <= stored {
        set_energy(e, stored - n, i32::MAX);
        true
    } else {
        false
    }
}

/// TileCrafter.processTasks (with AbstractMachineEntity's output queue every 7 ticks first).
pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, e: &mut Fields, m: &Mach, passed: bool) {
    let mut q = queue(&*host, &e.nbt);
    let had = q.len();
    if !q.is_empty() && work(e, 7) {
        let mut rest = Vec::new();
        for s in q {
            let mut s = Some(s);
            if !merge_output(&*host, &mut e.items, &mut s) {
                rest.extend(s);
            }
        }
        q = rest;
    }
    let cap = raw_cap(e, m);
    let mut since = gi(&e.nbt, "hz_since", 0).saturating_add(1);
    if !q.is_empty() {
        since = 0;
    } else if since > ticks_per_craft(m.level == 0, c.int(SPEED, &cap)) {
        let g = grid(&*host, &e.nbt);
        if g[9].is_none() {
            // No recipe: whatever is in the inputs goes out.
            for i in 0..9 {
                if let Some(s) = e.items[i].take() {
                    q.push(s);
                }
            }
        } else {
            let per_craft = c.int(USE_CRAFT, &cap);
            if passed
                && per_craft <= energy(e)
                && can_merge_output(&*host, &g, &e.items)
                && can_craft(&g, &e.items)
                && craft(&*host, level, &g, e, &mut q)
            {
                since = 0;
                use_whole(e, per_craft);
            }
        }
    }
    if passed {
        let per_tick = c.int(&m.key("use"), &cap);
        use_whole(e, per_tick);
    }
    si(&mut e.nbt, "hz_since", since);
    if !q.is_empty() || had > 0 {
        set_queue(&*host, &mut e.nbt, &q);
    }
}

// ---- Buttons (checked on the server)

pub(crate) const B_GHOST: i32 = 1000; // + cell x 2 + (0 the cursor's item, 1 empty)
pub(crate) const B_BUFFER: i32 = 1100; // + 0 / 1

/// PacketCrafter (a cell set from the server's own cursor, one item) and setBufferStacks.
pub(crate) fn menu_button(host: &mut dyn ServerHost, e: &mut Fields, id: i32, carried: &Option<ItemStack>) -> bool {
    match id {
        1000..=1017 => {
            let n = id - B_GHOST;
            let (cell, clear) = ((n / 2) as usize, n % 2 == 1);
            let mut g = grid(&*host, &e.nbt);
            g[cell] = if clear { None } else { carried.as_ref().and_then(|s| with_count(s, 1)) };
            if let Some(level) = level_of(&*host) {
                update_output(&*host, level, &mut g);
            }
            set_grid(&*host, &mut e.nbt, &g);
            true
        }
        1100 | 1101 => {
            let on = id == B_BUFFER + 1;
            if !on && buffer_stacks(&e.nbt) {
                let mut q = queue(&*host, &e.nbt);
                for i in 0..9 {
                    if let Some(s) = e.items[i].clone()
                        && s.count() > 1
                    {
                        q.extend(with_count(&s, s.count() - 1));
                        e.items[i] = with_count(&s, 1);
                    }
                }
                set_queue(&*host, &mut e.nbt, &q);
            }
            si(&mut e.nbt, "bufferStacks", i32::from(on));
            true
        }
        _ => false,
    }
}

// ---- JEI's "+" (CrafterRecipeTransferHandler): the recipe into the ghost grid

/// JEI's CraftingGridHelper.getCraftingIndex: where the n-th input of a `width` x `height` recipe sits in the 3x3 grid.
pub(crate) fn crafting_index(i: usize, width: usize, height: usize) -> usize {
    if width == 1 {
        if height >= 2 { i * 3 + 1 } else { 4 }
    } else if height == 1 {
        i + 3
    } else if width == 2 {
        let mut index = i;
        if i > 1 {
            index += 1;
            if i > 3 {
                index += 1;
            }
        }
        index
    } else if height == 2 {
        i + 3
    } else {
        i
    }
}

/// A shapeless recipe's square (getShapelessSize).
pub(crate) fn shapeless_size(n: usize) -> usize {
    if n > 4 {
        3
    } else if n > 1 {
        2
    } else {
        1
    }
}

/// The recipe's cells in JEI's 3x3 layout.
fn layout(r: &Recipe) -> Option<Vec<Option<Ingredient>>> {
    let mut out: Vec<Option<Ingredient>> = vec![None; 9];
    for (grid, _, ing) in cells(r)? {
        out[grid] = Some(ing);
    }
    Some(out)
}

/// The recipe's ingredients as (index in JEI's 3x3 layout, index in `RecipeTransferCheck`'s cell order, ingredient):
/// that order is width by height for a shaped recipe, else the ingredients in order.
pub(crate) fn cells(r: &Recipe) -> Option<Vec<(usize, usize, Ingredient)>> {
    let mut out = Vec::new();
    match r.kind.as_str() {
        "minecraft:crafting_shaped" => {
            let rows: Vec<String> = r.json.get("pattern")?.as_array()?.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
            let height = rows.len();
            let width = rows.iter().map(|s| s.chars().count()).max()?;
            if width == 0 || width > 3 || height == 0 || height > 3 {
                return None;
            }
            let mut ings = r.ingredients.iter();
            for (y, row) in rows.iter().enumerate() {
                let chars: Vec<char> = row.chars().collect();
                for x in 0..width {
                    let c = chars.get(x).copied().unwrap_or(' ');
                    if c == ' ' {
                        continue;
                    }
                    out.push((crafting_index(y * width + x, width, height), y * width + x, ings.next()?.clone()));
                }
            }
        }
        "minecraft:crafting_shapeless" => {
            let n = r.ingredients.len();
            if n == 0 || n > 9 {
                return None;
            }
            let s = shapeless_size(n);
            for (i, ing) in r.ingredients.iter().enumerate() {
                out.push((crafting_index(i, s, s), i, ing.clone()));
            }
        }
        _ => return None,
    }
    Some(out)
}

/// `menu_transfer` of a crafter's menu: the "+" on a crafting recipe sets the ghost grid (findBestMatchInInventory:
/// of several items, the first one the player has), nothing is moved.
pub(crate) fn transfer(host: &mut dyn ServerHost, player: u128, pos: Pos, recipe: &str, dry_run: bool) -> Option<RecipeTransferResult> {
    let recipes = host.recipes_of_type("minecraft:crafting");
    let Some(r) = recipes.iter().find(|r| r.id == recipe) else { return Some(RecipeTransferResult::NotIntoMenu) };
    let Some(cells) = layout(r) else { return Some(RecipeTransferResult::NotIntoMenu) };
    if dry_run {
        return Some(RecipeTransferResult::Moves);
    }
    let level = host.level(host.dimension())?;
    let entity = host.block_entity(level, pos)?;
    let p = host.player(player)?;
    let mut held: Vec<(usize, ItemKey)> = Vec::new();
    p.with_inventory(&*host, |view| {
        for (slot, stack) in view.iter() {
            if let Some(s) = stack.project() {
                held.push((slot as usize, s.item()));
            }
        }
    });
    let mut g: Vec<Option<ItemStack>> = vec![None; 10];
    for (i, ing) in cells.iter().enumerate() {
        let Some(ing) = ing else { continue };
        let keys: Vec<ItemKey> = match ing.item_keys(&*host) {
            Ok(k) => k.to_vec(),
            Err(_) => ing.order.iter().filter_map(|id| item_key(id)).collect(),
        };
        let pick = if keys.len() > 1 {
            crate::transfer::INVENTORY_ORDER.iter().find_map(|slot| held.iter().find(|(s, k)| s == slot && keys.contains(k)).map(|(_, k)| *k))
        } else {
            None
        };
        g[i] = pick.or_else(|| keys.first().copied()).and_then(|k| new_stack(key_id(k), 1));
    }
    update_output(&*host, level, &mut g);
    let mut c = Compound::new();
    c.insert(js("craftingGrid"), grid_tag(&*host, &g));
    let _ = entity.merge_keep(host, c);
    crate::power::queue_sync(&host.dimension().to_owned(), pos);
    Some(RecipeTransferResult::Moves)
}

pub(crate) const KEPT: [&str; 3] = ["craftingGrid", "bufferStacks", "outputQueue"];
pub(crate) const UPDATE: [&str; 2] = ["craftingGrid", "bufferStacks"];

// ---- The screen (GuiCrafter)

pub(crate) const WIDTH: f32 = 220.0;
const POWER_RECT: [f32; 4] = [10.0, 14.0, 9.0, 42.0];
const BUFFER_BUTTON: [f32; 4] = [199.0, 62.0, 16.0, 16.0];
const ICON_ITEM_STACK: [f32; 2] = [144.0, 208.0];
const ICON_ITEM_SINGLE: [f32; 2] = [160.0, 208.0];
const CAP_AT: [f32; 2] = [6.0, 60.0];
/// Data slots: buffering, the energy a craft.
const D_BUFFER: usize = 19;
const D_PER_CRAFT: usize = 20; // 2

pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    let mut v: Vec<Option<[f32; 2]>> = (0..9).map(|i| Some([113.0 + (i % 3) as f32 * 18.0, 16.0 + (i / 3) as f32 * 18.0])).collect();
    v.push(Some([172.0, 34.0]));
    if m.cap.is_some() {
        v.push(Some(CAP_AT));
    }
    v
}

fn ghost_at(cell: usize) -> [f32; 2] {
    if cell == 9 { [90.0, 34.0] } else { [31.0 + (cell % 3) as f32 * 18.0, 16.0 + (cell / 3) as f32 * 18.0] }
}

fn ghost_under(at: [f32; 2]) -> Option<usize> {
    (0..9).find(|&i| {
        let g = ghost_at(i);
        inside([g[0], g[1], 16.0, 16.0], at)
    })
}

pub(crate) fn fill_data(c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    d[D_BUFFER] = i32::from(buffer_stacks(&e.nbt));
    put2(d, D_PER_CRAFT, c.int(USE_CRAFT, &raw_cap(e, m)));
}

fn screen_grid(host: &dyn ClientHost) -> Vec<Option<ItemStack>> {
    let n = host
        .screen_pos()
        .and_then(|p| host.block_entity(host.level(host.dimension())?, p)?.data(host))
        .unwrap_or_default();
    grid(host, &n)
}

pub(crate) fn draw(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let tex = if m.level == 0 { "enderio:gui/40/simple_crafter" } else { "enderio:gui/40/crafter" };
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, WIDTH, 166.0]);
    for (i, s) in screen_grid(host).iter().enumerate() {
        if let Some(s) = s {
            let at = ghost_at(i);
            let n = s.count().to_string();
            d.gui_draw_item_with(s, [o[0] + at[0], o[1] + at[1]], if s.count() > 1 { Some(n.as_str()) } else { None });
        }
    }
    if m.cap.is_some() && data[D_CAP] == 0 {
        icon(d, o, CAP_AT, crate::ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
    }
    power_bar(d, o, POWER_RECT, f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
    if m.level > 0 {
        let on = data[D_BUFFER] != 0;
        button(d, o, BUFFER_BUTTON, on, mouse);
        icon(d, o, [BUFFER_BUTTON[0], BUFFER_BUTTON[1]], if on { ICON_ITEM_STACK } else { ICON_ITEM_SINGLE }, [16.0, 16.0], [16.0, 16.0]);
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if inside(POWER_RECT, at) {
        if data[D_CAP] == 0 {
            lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
        } else {
            lines.push(lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1));
            let per = format!("{} µI", commas(i64::from(get2(data, D_PER_CRAFT))));
            lines.push(lang(host, "enderio.gui.crafter.use_per_craft", "Per Craft: %s").replacen("%s", &per, 1));
            lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
        }
    } else if m.level > 0 && inside(BUFFER_BUTTON, at) {
        lines.push(if data[D_BUFFER] != 0 {
            lang(host, "enderio.gui.crafter.buffering_stack", "Buffering Item Stacks")
        } else {
            lang(host, "enderio.gui.crafter.buffering_single", "Buffering Single Items")
        });
    }
}

/// A click: a ghost cell takes the cursor's item (or empties with an empty cursor; the server reads its own cursor),
/// the buffering toggle.
pub(crate) fn click(m: &Mach, data: &[i32], at: [f32; 2]) -> Option<i32> {
    if let Some(cell) = ghost_under(at) {
        return Some(B_GHOST + cell as i32 * 2);
    }
    if m.level > 0 && inside(BUFFER_BUTTON, at) {
        return Some(B_BUFFER + i32::from(data[D_BUFFER] == 0));
    }
    None
}

/// The wheel down over a cell empties it (GhostSlotHandler's decrease of a one-item cell); up changes nothing.
pub(crate) fn scrolled(at: [f32; 2], scroll: f64) -> Option<i32> {
    let cell = ghost_under(at)?;
    (scroll < 0.0).then_some(B_GHOST + cell as i32 * 2 + 1)
}

/// The last cell a drag set (a drag sends each cell once).
static DRAGGED: Mutex<Option<usize>> = Mutex::new(None);

/// GuiCrafter.mouseClickMove: a drag over a cell sets it when the cursor or the cell is empty.
pub(crate) fn dragged(host: &dyn ClientHost, at: [f32; 2]) -> Option<i32> {
    let cell = ghost_under(at)?;
    let mut last = DRAGGED.lock().unwrap_or_else(|e| e.into_inner());
    if *last == Some(cell) {
        return None;
    }
    *last = Some(cell);
    let carried = host.local_player().and_then(|p| p.container_menu(host)).and_then(|menu| menu.carried(host)).flatten();
    let empty_cell = screen_grid(host)[cell].is_none();
    (carried.is_none() || empty_cell).then_some(B_GHOST + cell as i32 * 2)
}

pub(crate) fn released() {
    *DRAGGED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub(crate) fn tint_rects(m: &Mach) -> Vec<([f32; 4], bool)> {
    let s = slots(m);
    let sq = |i: usize| s[i].map(|p| [p[0], p[1], 16.0, 16.0]);
    let mut out: Vec<([f32; 4], bool)> = (0..9).filter_map(|i| sq(i).map(|r| (r, true))).collect();
    out.extend(sq(OUTPUT).map(|r| (r, false)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jei_crafting_grid_indices() {
        // 3x3 as is.
        assert_eq!((0..9).map(|i| crafting_index(i, 3, 3)).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4, 5, 6, 7, 8]);
        // 2x2 (a crafting table): the top left square.
        assert_eq!((0..4).map(|i| crafting_index(i, 2, 2)).collect::<Vec<_>>(), vec![0, 1, 3, 4]);
        // 2x3 (a door): the left two columns.
        assert_eq!((0..6).map(|i| crafting_index(i, 2, 3)).collect::<Vec<_>>(), vec![0, 1, 3, 4, 6, 7]);
        // 1x3 (a stick... a column): the middle column.
        assert_eq!((0..3).map(|i| crafting_index(i, 1, 3)).collect::<Vec<_>>(), vec![1, 4, 7]);
        // 1x2: the middle column's top two.
        assert_eq!((0..2).map(|i| crafting_index(i, 1, 2)).collect::<Vec<_>>(), vec![1, 4]);
        // 1x1: the centre.
        assert_eq!(crafting_index(0, 1, 1), 4);
        // 3x1 (a slab): the middle row.
        assert_eq!((0..3).map(|i| crafting_index(i, 3, 1)).collect::<Vec<_>>(), vec![3, 4, 5]);
        // 3x2 (a trapdoor): the lower two rows.
        assert_eq!((0..6).map(|i| crafting_index(i, 3, 2)).collect::<Vec<_>>(), vec![3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn shapeless_sizes() {
        assert_eq!(shapeless_size(1), 1);
        assert_eq!(shapeless_size(2), 2);
        assert_eq!(shapeless_size(4), 2);
        assert_eq!(shapeless_size(5), 3);
        assert_eq!(shapeless_size(9), 3);
    }

    #[test]
    fn ticks_per_craft_by_speed() {
        // CRAFTER_SPEED is 2 x QUADRATIC: 2 at a basic capacitor (5 ticks), 8 and more at the higher ones (1 tick).
        assert_eq!(ticks_per_craft(false, 2), 5);
        assert_eq!(ticks_per_craft(false, 8), 1);
        assert_eq!(ticks_per_craft(false, 0), 10);
        assert_eq!(ticks_per_craft(true, 2), 20);
    }
}
