//! JEI's "+" into a machine (Sunrise's `menu_transfer`, server side): JEI 1.12's BasicRecipeTransferHandler (the
//! client's check) and BasicRecipeTransferHandlerServer (the move), as Ender IO registers them per machine
//! (MachinesPlugin and the categories' `addRecipeTransferHandler`): the recipe's n-th input slot goes into the
//! machine's n-th recipe slot, one item each, from the recipe slots themselves and then the player's main inventory.
//! A Shift-click moves as many sets as there are, up to the smallest recipe slot's limit. Nothing is taken from the
//! client: the recipe is looked up by its id, the items are the player's, and the slots' own rules decide.

use crate::machine::{Fields, Mach, valid_for_slot};
use crate::recipes::{Caches, Ing};
use crate::util::*;
use mod_api::*;

/// What the move works on: a stack with a count.
pub(crate) trait Stack: Clone {
    fn count(&self) -> u32;
    fn with(&self, n: u32) -> Self;
    /// Same item and components (`isItemEqual` and `areItemStackTagsEqual`).
    fn same(&self, other: &Self) -> bool;
}

impl Stack for ItemStack {
    fn count(&self) -> u32 {
        ItemStack::count(self)
    }
    fn with(&self, n: u32) -> Self {
        with_count(self, n.max(1)).unwrap_or_else(|| self.clone())
    }
    fn same(&self, other: &Self) -> bool {
        same(self, other)
    }
}

/// Why a transfer can't be made (JEI's errors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// More inputs than recipe slots, or none (JEI's internal error).
    NotIntoMenu,
    /// The recipe slots' items wouldn't fit back into the inventory ("inventory full").
    NoRoom,
    /// An input none of the items there fits ("missing items").
    Missing,
}

/// The player's main inventory slots (Inventory's numbers) in the order a 1.12 container lists them: the three rows
/// (9..36), then the hotbar (0..9).
pub(crate) const INVENTORY_ORDER: [usize; 36] = {
    let mut out = [0usize; 36];
    let mut i = 0;
    while i < 36 {
        out[i] = if i < 27 { i + 9 } else { i - 27 };
        i += 1;
    }
    out
};

/// A place an item is taken from: a recipe slot or an inventory slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    Craft(usize),
    Inv(usize),
}

/// The move worked out: the recipe slots and the inventory afterwards, and what is given to the player beyond them
/// (Inventory.addItemStackToInventory, then dropped).
#[derive(Debug, PartialEq)]
pub(crate) struct Plan<T> {
    pub craft: Vec<Option<T>>,
    pub inv: Vec<Option<T>>,
    pub overflow: Vec<T>,
}

/// BasicRecipeTransferHandler.transferRecipe's checks, then (unless `dry_run`) BasicRecipeTransferHandlerServer's
/// move. `craft` is the recipe slots' contents, `inv` the 36 main inventory slots by Inventory's numbers, `needs` the
/// recipe's input slots in order (None for a cell left empty), `slot_limit` a recipe slot's own stack limit
/// (getSlotStackLimit), `item_limit` an item's, and `valid` a recipe slot's isItemValid with the recipe slots as they
/// are then. Ok(None) for a dry run that would move.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan<T: Stack>(
    craft: &[Option<T>],
    inv: &[Option<T>],
    needs: &[Option<&dyn Fn(&T) -> bool>],
    max: bool,
    dry_run: bool,
    slot_limit: &dyn Fn(usize) -> u32,
    item_limit: &dyn Fn(&T) -> u32,
    valid: &dyn Fn(usize, &T, &[Option<T>]) -> bool,
) -> Result<Option<Plan<T>>, Refusal> {
    let inputs = needs.iter().filter(|n| n.is_some()).count();
    if inputs == 0 || needs.len() > craft.len() {
        return Err(Refusal::NotIntoMenu);
    }
    let filled = craft.iter().filter(|s| s.is_some()).count();
    let empty = inv.iter().filter(|s| s.is_none()).count();
    if filled.saturating_sub(inputs) > empty {
        return Err(Refusal::NoRoom);
    }
    // StackHelper.getMatchingItems: each input takes one of the first item there that fits, the recipe slots first.
    let mut available: Vec<(From, T)> = craft.iter().enumerate().filter_map(|(i, s)| Some((From::Craft(i), s.clone()?))).collect();
    available.extend(INVENTORY_ORDER.iter().filter_map(|&i| Some((From::Inv(i), inv.get(i)?.clone()?))));
    let mut left: Vec<u32> = available.iter().map(|(_, s)| s.count()).collect();
    let mut required: Vec<(usize, T)> = Vec::new();
    for (n, need) in needs.iter().enumerate() {
        let Some(need) = need else { continue };
        let Some(at) = (0..available.len()).find(|&a| left[a] > 0 && need(&available[a].1)) else { return Err(Refusal::Missing) };
        left[at] -= 1;
        required.push((n, available[at].1.with(1)));
    }
    if dry_run {
        return Ok(None);
    }
    // removeItemsFromInventory: a set at a time, one of each required item from the first place holding it (the
    // recipe slots, then the inventory); a set that can't be made whole is put back.
    let mut craft: Vec<Option<T>> = craft.to_vec();
    let mut inv: Vec<Option<T>> = inv.to_vec();
    let mut sets = 0u32;
    loop {
        let (craft0, inv0) = (craft.clone(), inv.clone());
        let mut whole = true;
        for (_, want) in &required {
            let at = (0..craft.len())
                .find(|&i| craft[i].as_ref().is_some_and(|s| s.same(want)))
                .map(From::Craft)
                .or_else(|| INVENTORY_ORDER.iter().copied().find(|&i| inv.get(i).and_then(|s| s.as_ref()).is_some_and(|s| s.same(want))).map(From::Inv));
            let slot = match at {
                Some(From::Craft(i)) => &mut craft[i],
                Some(From::Inv(i)) => &mut inv[i],
                None => {
                    whole = false;
                    break;
                }
            };
            *slot = slot.as_ref().and_then(|s| (s.count() > 1).then(|| s.with(s.count() - 1)));
        }
        if !whole {
            craft = craft0;
            inv = inv0;
            break;
        }
        sets += 1;
        if !max {
            break;
        }
    }
    if sets == 0 {
        return Err(Refusal::Missing);
    }
    // The recipe slots are emptied, then each gets its item: what is past the smallest slot limit, or what the slot
    // refuses, goes back with what was there.
    let min_limit = (0..craft.len()).map(slot_limit).min().unwrap_or(64).max(1);
    let mut back: Vec<T> = craft.iter_mut().filter_map(Option::take).collect();
    for (n, want) in &required {
        let stack = want.with(sets);
        if valid(*n, &stack, &craft) {
            let fits = min_limit.min(item_limit(&stack)).max(1);
            if sets > fits {
                back.push(want.with(sets - fits));
            }
            craft[*n] = Some(want.with(sets.min(fits)));
        } else {
            back.push(stack);
        }
    }
    // addStack: onto the inventory's stacks of the same item, then into its empty slots; the rest to the player.
    let mut overflow = Vec::new();
    for item in back {
        let mut n = item.count();
        for &i in &INVENTORY_ORDER {
            if let Some(Some(have)) = inv.get(i)
                && have.same(&item)
            {
                let room = item_limit(have).saturating_sub(have.count());
                let put = room.min(n);
                if put > 0 {
                    inv[i] = Some(have.with(have.count() + put));
                    n -= put;
                }
            }
        }
        for &i in &INVENTORY_ORDER {
            if n > 0 && inv.get(i).is_some_and(Option::is_none) {
                let put = n.min(item_limit(&item).max(1));
                inv[i] = Some(item.with(put));
                n -= put;
            }
        }
        if n > 0 {
            overflow.push(item.with(n));
        }
    }
    Ok(Some(Plan { craft, inv, overflow }))
}

// ---- The machines

/// The inputs of the recipe `id` for machine `m`, in its JEI layout's input order (one per recipe slot), and the
/// recipe slots (FIRST_RECIPE_SLOT 0, NUM_RECIPE_SLOT). None when the machine has no transfer for it.
fn needs_of<'c>(host: &dyn Host, c: &'c Caches, m: &Mach, id: &str) -> Option<(Vec<Option<Need<'c>>>, usize)> {
    use crate::machine::Kind;
    match m.kind {
        // AlloyRecipeCategory: the alloy recipe's inputs in order into slots 0..3; vanilla smelting's input into
        // slot 0 (both UIDs for the auto smelters, one each for the simple ones).
        Kind::Alloy => {
            let alloys = !matches!(m.profile(), crate::machine::Profile::SimpleFurnace | crate::machine::Profile::FurnaceOnly);
            let furnace = !matches!(m.profile(), crate::machine::Profile::SimpleAlloy | crate::machine::Profile::AlloyOnly);
            if alloys && let Some(r) = c.alloy.iter().find(|r| !r.synthetic && r.uid == id) {
                return Some((r.inputs.iter().map(|(i, _)| Some(Need::Ing(i))).collect(), 3));
            }
            let smelting = if furnace { host.recipes_of_type("minecraft:smelting") } else { return None };
            let r = smelting.iter().find(|r| r.id == id)?;
            Some((vec![Some(Need::Owned(r.ingredients.first()?.clone()))], 3))
        }
        // SagMillRecipeCategory (through SagMillRecipeLayout, which leaves the grinding ball out): the input only.
        Kind::Sag => c.sag.iter().find(|r| r.uid == id).map(|r| (vec![Some(Need::Ing(&r.input))], 1)),
        // SliceAndSpliceRecipeCategory: the six grid cells (the axe and shears are shown, not inputs).
        Kind::Slice => c.more.slice.iter().find(|r| r.uid == id).map(|r| (r.inputs.iter().map(|i| i.as_ref().map(Need::Ing)).collect(), 6)),
        // SoulBinderRecipeCategory: a soul vial holding a soul it takes, then the item.
        Kind::Soul => c.more.soul.iter().find(|r| r.uid == id).map(|r| (vec![Some(Need::Soul(r)), Some(Need::Ing(&r.input))], 2)),
        // VatRecipeCategory: the two item inputs (the fluid is the tank's).
        Kind::Vat => c.more.vat.iter().find(|r| r.uid == id).map(|r| (r.groups.iter().map(|g| Some(Need::Any(g))).collect(), 2)),
        // EnchanterRecipeCategory: the book, the item, the lapis.
        // The viewer's cards are one a level (`<recipe id>_<level>`); each moves the same three items.
        Kind::Enchanter => c.more.ench.iter().find(|r| enchanting_card(&r.id, id)).map(|r| {
            (vec![Some(Need::Book), Some(Need::Ing(&r.input)), c.more.lapis.as_ref().map(Need::Ing)], 3)
        }),
        // StirlingRecipeCategory (Normal and Simple): the card's fuels (one burn time) into the fuel slot; the slot's
        // own rule keeps the container fuels out of the simple generator.
        Kind::Stirling => {
            let burn: i32 = id.strip_prefix("enderio:stirling/")?.parse().ok()?;
            Some((vec![Some(Need::Burn(burn))], 1))
        }
        // PainterRecipeCategory: the target (slot 0) and the paint (slot 1; the card's guiItemStacks 0 and 1).
        Kind::Painter => {
            let name = id.strip_prefix("enderio:painter/")?;
            let (_, targets, solid) = crate::machines2::painter_templates().into_iter().find(|(r, _, _)| r.trim_start_matches("enderio:") == name)?;
            Some((vec![Some(Need::Ids(targets.iter().map(|t| (*t).to_owned()).collect())), Some(Need::Paint(solid))], 2))
        }
        // WiredChargerRecipeCategory: the chargeable item the card names.
        Kind::Charger => {
            let name = id.strip_prefix("enderio:wired_charger/")?;
            Some((vec![Some(Need::Item(format!("enderio:{name}")))], 1))
        }
        // WeatherObeliskRecipeCategory: the firework (the card's three weathers all take one).
        Kind::Weather => id.starts_with("enderio:weather_obelisk/").then(|| (vec![Some(Need::Item("minecraft:firework_rocket".to_owned()))], 1)),
        // TankRecipeCategory: a draining card's container goes into slot 0, a filling card's into slot 1 (the card's
        // guiItemStacks 0 and 1); the two recipe slots are cleared first.
        Kind::Tank => {
            if let Some(r) = c.more.tank.iter().find(|r| r.uid == id) {
                let need = Some(Need::Ing(&r.input));
                return Some((if r.fill { vec![None, need] } else { vec![need, None] }, 2));
            }
            // The bucket cards (enableTankFluidInOutJEIRecipes): a full bucket in, or an empty bucket to fill.
            let rest = id.strip_prefix("enderio:tank/")?;
            let (fill, name) = if let Some(n) = rest.strip_prefix("fill_") { (true, n) } else { (false, rest.strip_prefix("drain_")?) };
            let fluid = crate::machines2::FLUID_IDS.iter().find(|f| {
                let (ns, path) = f.split_once(':').unwrap_or(("minecraft", f));
                format!("{ns}_{path}") == name
            })?;
            if fill {
                Some((vec![None, Some(Need::Item("minecraft:bucket".to_owned()))], 2))
            } else {
                Some((vec![Some(Need::Item(crate::machines2::bucket_of(fluid)?)), None], 2))
            }
        }
        _ => None,
    }
}

/// Whether the viewer's enchanting card `card` (`<recipe id>_<level>`, or the bare id) is recipe `id`'s.
fn enchanting_card(id: &str, card: &str) -> bool {
    card == id || card.strip_prefix(id).and_then(|rest| rest.strip_prefix('_')).is_some_and(|level| !level.is_empty() && level.bytes().all(|b| b.is_ascii_digit()))
}

/// What one recipe slot takes.
enum Need<'c> {
    Ing(&'c Ing),
    Owned(Ingredient),
    /// Any of a vat input group's ingredients.
    Any(&'c [(Ing, f32)]),
    Soul(&'c crate::machines2::SoulRecipe),
    Book,
    /// The item with this id.
    Item(String),
    /// Any of these item ids.
    Ids(Vec<String>),
    /// A fuel with this burn time (the Stirling cards group fuels by it).
    Burn(i32),
    /// A painter paint (PaintUtil.isValid); true when the template takes only solid paints.
    Paint(bool),
}

impl Need<'_> {
    fn test(&self, host: &dyn Host, s: &ItemStack) -> bool {
        match self {
            Need::Ing(i) => i.test(host, s),
            Need::Owned(i) => i.test(host, s),
            Need::Any(g) => g.iter().any(|(i, _)| i.test(host, s)),
            Need::Soul(r) => crate::machines2::vial_fits(r, s),
            Need::Book => sid(s) == "minecraft:book",
            Need::Item(id) => sid(s) == id,
            Need::Ids(ids) => ids.iter().any(|i| i == sid(s)),
            Need::Burn(b) => crate::recipes::burn_time(host, s) == *b,
            Need::Paint(solid) => crate::machines2::paint_ok_for_card(host, s, *solid),
        }
    }
}

/// `menu_transfer` for a machine's menu: the player's open menu of machine `m` at `pos`.
pub(crate) fn machine(host: &mut dyn ServerHost, m: &'static Mach, player: u128, pos: [i32; 3], recipe: &str, max: bool, dry_run: bool) -> Option<RecipeTransferResult> {
    let c = crate::recipes::caches(&*host);
    let Some((needs, slots)) = needs_of(&*host, &c, m, recipe) else { return Some(RecipeTransferResult::NotIntoMenu) };
    let level = host.level(host.dimension())?;
    let entity = host.block_entity(level, pos)?;
    let p = host.player(player)?;
    let items: Vec<Option<ItemStack>> = (0..m.slots as u32).map(|i| entity.item_slot(&*host, i).ok().flatten()).collect();
    let nbt = entity.data(&*host).unwrap_or_default();
    let mut inv: Vec<Option<ItemStack>> = vec![None; 36];
    p.with_inventory(&*host, |view| {
        for (slot, stack) in view.iter() {
            if let Some(s) = inv.get_mut(slot as usize) {
                *s = stack.project();
            }
        }
    });
    let craft: Vec<Option<ItemStack>> = items[..slots.min(items.len())].to_vec();
    let h: &dyn Host = &*host;
    let tests: Vec<Option<Box<dyn Fn(&ItemStack) -> bool + '_>>> =
        needs.iter().map(|n| n.as_ref().map(|n| Box::new(move |s: &ItemStack| n.test(h, s)) as Box<dyn Fn(&ItemStack) -> bool + '_>)).collect();
    let refs: Vec<Option<&dyn Fn(&ItemStack) -> bool>> = tests.iter().map(|t| t.as_deref()).collect();
    // Slot.getSlotStackLimit: a soul binder's, slice'n'splice's and the enchanter's book slot hold one.
    let slot_limit = |slot: usize| crate::machines2::slot_limit(m, slot).unwrap_or(64);
    let item_limit = |s: &ItemStack| max_stack(h, s);
    let valid = |slot: usize, s: &ItemStack, now: &[Option<ItemStack>]| {
        let mut e = Fields { nbt: nbt.clone(), items: items.clone(), ..Fields::default() };
        e.items[..now.len()].clone_from_slice(now);
        valid_for_slot(h, &c, &e, m, slot, s)
    };
    let planned = plan(&craft, &inv, &refs, max, dry_run, &slot_limit, &item_limit, &valid);
    drop(refs);
    drop(tests);
    let plan = match planned {
        Err(Refusal::NotIntoMenu) => return Some(RecipeTransferResult::NotIntoMenu),
        Err(Refusal::NoRoom) => return Some(RecipeTransferResult::NoRoom),
        Err(Refusal::Missing) => return Some(RecipeTransferResult::Missing),
        Ok(None) => return Some(RecipeTransferResult::Moves),
        Ok(Some(plan)) => plan,
    };
    let done = host.transaction(|host, tx| {
        for (i, after) in plan.craft.iter().enumerate() {
            if craft[i] != *after {
                entity.set_item_slot(host, tx, i as u32, after.clone()).map_err(|_| ())?;
            }
        }
        for (i, after) in plan.inv.iter().enumerate() {
            if inv[i] != *after {
                p.set_inventory_slot(host, i as u32, after.clone()).map_err(|_| ())?;
            }
        }
        for s in &plan.overflow {
            p.give_stack(host, s.clone()).map_err(|_| ())?;
        }
        Ok::<(), ()>(())
    });
    Some(if done.is_ok() { RecipeTransferResult::Moves } else { RecipeTransferResult::NoRoom })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct S(char, u32);
    impl Stack for S {
        fn count(&self) -> u32 {
            self.1
        }
        fn with(&self, n: u32) -> Self {
            S(self.0, n)
        }
        fn same(&self, o: &Self) -> bool {
            self.0 == o.0
        }
    }

    fn inv(items: &[(usize, S)]) -> Vec<Option<S>> {
        let mut v = vec![None; 36];
        for (i, s) in items {
            v[*i] = Some(s.clone());
        }
        v
    }

    fn run(craft: &[Option<S>], inv: &[Option<S>], needs: &[char], max: bool) -> Result<Option<Plan<S>>, Refusal> {
        let tests: Vec<Box<dyn Fn(&S) -> bool>> = needs.iter().map(|&c| Box::new(move |s: &S| s.0 == c) as Box<dyn Fn(&S) -> bool>).collect();
        let needs: Vec<Option<&dyn Fn(&S) -> bool>> = tests.iter().map(|t| Some(t.as_ref())).collect();
        plan(craft, inv, &needs, max, false, &|_| 64, &|_| 64, &|_, _, _| true)
    }

    #[test]
    fn one_set_takes_one_of_each_from_the_rows_before_the_hotbar() {
        let p = run(&[None, None, None], &inv(&[(0, S('a', 5)), (9, S('a', 2)), (10, S('b', 1))]), &['a', 'b'], false).unwrap().unwrap();
        assert_eq!(p.craft, vec![Some(S('a', 1)), Some(S('b', 1)), None]);
        assert_eq!(p.inv[9], Some(S('a', 1)));
        assert_eq!(p.inv[0], Some(S('a', 5)));
        assert_eq!(p.inv[10], None);
        assert!(p.overflow.is_empty());
    }

    #[test]
    fn max_moves_whole_sets_only() {
        let p = run(&[None, None], &inv(&[(9, S('a', 5)), (10, S('b', 3))]), &['a', 'b'], true).unwrap().unwrap();
        assert_eq!(p.craft, vec![Some(S('a', 3)), Some(S('b', 3))]);
        assert_eq!(p.inv[9], Some(S('a', 2)));
        assert_eq!(p.inv[10], None);
    }

    #[test]
    fn items_already_in_the_slots_count_and_others_go_back() {
        // The machine holds an 'a' and a 'c': the 'a' is used, the 'c' goes into the inventory.
        let p = run(&[Some(S('a', 1)), Some(S('c', 4))], &inv(&[(10, S('b', 1))]), &['a', 'b'], false).unwrap().unwrap();
        assert_eq!(p.craft, vec![Some(S('a', 1)), Some(S('b', 1))]);
        assert_eq!(p.inv[9], Some(S('c', 4)));
    }

    #[test]
    fn refusals() {
        assert_eq!(run(&[None, None], &inv(&[(9, S('a', 1))]), &['a', 'b'], false), Err(Refusal::Missing));
        assert_eq!(run(&[None], &inv(&[]), &['a', 'b'], false), Err(Refusal::NotIntoMenu));
        // Two items in the slots, one input, a full inventory: one can't go back.
        let full: Vec<Option<S>> = (0..36).map(|_| Some(S('z', 64))).collect();
        assert_eq!(run(&[Some(S('a', 1)), Some(S('c', 1))], &full, &['a'], false), Err(Refusal::NoRoom));
        // A dry run moves nothing.
        let t = |s: &S| s.0 == 'a';
        let needs: [Option<&dyn Fn(&S) -> bool>; 1] = [Some(&t)];
        assert_eq!(plan(&[None], &inv(&[(9, S('a', 1))]), &needs, false, true, &|_| 64, &|_| 64, &|_, _, _| true), Ok(None));
    }

    #[test]
    fn the_smallest_slot_limit_caps_a_max_transfer() {
        let t = |s: &S| s.0 == 'a';
        let needs: [Option<&dyn Fn(&S) -> bool>; 1] = [Some(&t)];
        let p = plan(&[None, None], &inv(&[(9, S('a', 10))]), &needs, true, false, &|slot| if slot == 1 { 1 } else { 64 }, &|_| 64, &|_, _, _| true).unwrap().unwrap();
        assert_eq!(p.craft[0], Some(S('a', 1)));
        assert_eq!(p.inv[9], Some(S('a', 9)));
    }

    #[test]
    fn enchanting_cards_name_their_recipe() {
        assert!(enchanting_card("enderio:enchanting/sharpness", "enderio:enchanting/sharpness_3"));
        assert!(enchanting_card("enderio:enchanting/sharpness", "enderio:enchanting/sharpness"));
        assert!(!enchanting_card("enderio:enchanting/sharp", "enderio:enchanting/sharpness_3"));
        assert!(!enchanting_card("enderio:enchanting/sharpness", "enderio:enchanting/sharpness_"));
    }

    #[test]
    fn inventory_order_is_rows_then_hotbar() {
        assert_eq!(INVENTORY_ORDER[0], 9);
        assert_eq!(INVENTORY_ORDER[26], 35);
        assert_eq!(INVENTORY_ORDER[27], 0);
        assert_eq!(INVENTORY_ORDER[35], 8);
    }
}
