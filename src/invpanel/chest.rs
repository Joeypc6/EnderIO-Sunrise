//! TileInventoryChest and BlockInventoryChest: the nine "Inventory System Storage" chests (81 to 540 slots), powered
//! (a basic capacitor fixed in: intake 10 µI/t, a 100,000 µI buffer, 1 to 5 µI/t in use), whose item handler is
//! there only while they hold energy. They have no screen (Java's openGui answers false): they are reached by
//! hoppers, conduits and the inventory panel. The comparator reads the share of slots that hold something.
//!
//! The slots are an attachment of the block entity (`AttachedItems`, NeoForge's ItemStacksResourceHandler): a block's
//! container holds 256 slots at most and the bigger chests have up to 540. The faces' IO modes (the Yeta wrench) push
//! and pull as a machine's do. The contents and energy ride on the item a player's break drops.

use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// EnumChestSize: (block, slots, use per tick) — the `size` and `use` capacitor keys (FIXED); every size takes 10 µI/t
/// and buffers 100,000.
pub(crate) const SIZES: [(&str, usize, i32); 9] = [
    ("enderio:inventory_chest_tiny", 81, 1),
    ("enderio:inventory_chest_small", 108, 1),
    ("enderio:inventory_chest_medium", 135, 1),
    ("enderio:inventory_chest_big", 162, 2),
    ("enderio:inventory_chest_large", 216, 2),
    ("enderio:inventory_chest_huge", 270, 2),
    ("enderio:inventory_chest_enormous", 351, 3),
    ("enderio:inventory_chest_warehouse", 432, 4),
    ("enderio:inventory_chest_warehouse13", 540, 5),
];
const INTAKE: i32 = 10;
const BUFFER: i32 = 100_000;

fn size_of(block: &str) -> Option<(usize, i32)> {
    SIZES.iter().find(|(id, _, _)| *id == block).map(|(_, n, u)| (*n, *u))
}

static ITEMS_KEY: OnceLock<AttachmentKey<StackList<ItemResource>>> = OnceLock::new();

/// The chest's slots at `pos` (in the host's current level).
fn slots(pos: Pos, n: usize) -> Option<AttachedItems> {
    Some(AttachedItems::new(ITEMS_KEY.get()?, Holder::BlockEntity(pos), n, 64, |_| true))
}

fn block_at(host: &dyn Host, level: LevelRef, pos: Pos) -> String {
    level.block(host, pos).map(|b| b.id(host).unwrap_or_default().to_owned()).unwrap_or_default()
}

fn nbt_at(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Compound> {
    host.block_entity(level, pos)?.data(host)
}

// ---- The handlers

/// The item handler: the slots, through a face that is not DISABLED, while the chest has power (ICap: hasPower ?
/// NEXT : DENY).
struct ChestItems(BlockSide);

impl ChestItems {
    fn inner(&self, host: &mut dyn ServerHost) -> Option<AttachedItems> {
        let (n, _) = size_of(&block_at(&*host, self.0.level, self.0.pos))?;
        let nbt = nbt_at(&*host, self.0.level, self.0.pos)?;
        if gi(&nbt, "energy", 0) <= 0 {
            return None;
        }
        if let Some(d) = self.0.side
            && face_modes(&nbt)[face_index(d)] == IO_DISABLED
        {
            return None;
        }
        slots(self.0.pos, n)
    }
}

impl ResourceHandler<ItemResource> for ChestItems {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.inner(host).map_or(0, |i| i.size(host))
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.inner(host)?.resource(host, index)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.inner(host).map_or(0, |i| i.amount(host, index))
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: Option<&ItemResource>) -> u32 {
        self.inner(host).map_or(0, |i| i.capacity(host, index, resource))
    }

    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        match self.inner(host) {
            Some(i) => i.insert_at(host, tx, index, resource, amount),
            None => Ok(0),
        }
    }

    fn extract_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        match self.inner(host) {
            Some(i) => i.extract_at(host, tx, index, resource, amount),
            None => Ok(0),
        }
    }
}

/// The chest's energy: up to the intake a call, into the buffer; nothing comes out.
struct ChestEnergy(BlockSide);

impl EnergyHandler for ChestEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        nbt_at(&*host, self.0.level, self.0.pos).map_or(0, |n| gi(&n, "energy", 0).max(0) as u32)
    }

    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        BUFFER as u32
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(entity) = host.block_entity(self.0.level, self.0.pos) else { return Ok(0) };
        let Some(nbt) = entity.data(&*host) else { return Ok(0) };
        if self.0.side.is_some_and(|d| face_modes(&nbt)[face_index(d)] == IO_DISABLED) {
            return Ok(0);
        }
        let stored = gi(&nbt, "energy", 0).max(0);
        let n = (amount.min(i32::MAX as u32) as i32).min(INTAKE).min(BUFFER - stored).max(0);
        if n == 0 {
            return Ok(0);
        }
        let mut c = Compound::new();
        si(&mut c, "energy", stored + n);
        Ok(if matches!(entity.merge_keep(host, c), Ok(true)) { n as u32 } else { 0 })
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

// ---- Registration and the Parts

pub(crate) struct Chest;
pub(crate) struct ChestItem;

pub(crate) fn register(r: &mut dyn Registrar) {
    match r.register_attachment_type(AttachmentDescriptor::new("enderio:inventory_chest_items", StackList::<ItemResource>::new).serialize(ITEM_STACKS)) {
        Ok(k) => {
            let _ = ITEMS_KEY.set(k);
        }
        Err(e) => eprintln!("[enderio] inventory chest slots: {e}"),
    }
    let ids: Vec<&str> = SIZES.iter().map(|(id, _, _)| *id).collect();
    let ty = r.block_entity_type("inventory_chest").blocks(&ids).build();
    r.block_entity_part(&ty, Chest).expect("enderio:inventory_chest is a native block entity type");
    r.block_entity_capability_before_game(&ITEMS, &ty, |_, at, _, _, offer| offer.offer(|| Box::new(ChestItems(at))));
    r.block_entity_capability_before_game(&ENERGY, &ty, |_, at, _, _, offer| offer.offer(|| Box::new(ChestEnergy(at))));
    for id in ids {
        let k = r.item_key(id);
        r.item_part(k, ChestItem);
    }
}

#[derive(Default)]
struct State {
    placing_item: HashMap<u128, ItemStack>,
    placing: HashMap<(String, Pos), ItemStack>,
    /// What a player's break made of the chest (its item with the contents), for `block_drops`.
    made: HashMap<(String, Pos), ItemStack>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

/// processTasks: the use per tick when it is there (useEnergy), the active state following hasPower; every 20 ticks
/// the faces push and pull; a placed item's contents go in.
fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut crate::machine::Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let block = block_at(&*host, level, pos);
    let Some((n, use_per_tick)) = size_of(&block) else { return };
    if let Some(stack) = st(|s| s.placing.remove(&(dim.clone(), pos))) {
        placed(host, pos, n, &stack, e);
    }
    let stored = gi(&e.nbt, "energy", 0).max(0);
    if use_per_tick <= stored {
        si(&mut e.nbt, "energy", stored - use_per_tick);
    }
    let powered = gi(&e.nbt, "energy", 0) > 0;
    if gi(&e.nbt, "hz_active", -1) != i32::from(powered) {
        si(&mut e.nbt, "hz_active", i32::from(powered));
        set_prop_in(host, level, pos, "active", if powered { "true" } else { "false" });
    }
    let t = gi(&e.nbt, "hz_t", 0).wrapping_add(1);
    si(&mut e.nbt, "hz_t", t);
    if powered && t % 20 == 0 {
        side_io(host, level, pos, n, face_modes(&e.nbt));
    }
}

/// doPush / doPull of the INOUT slots through the faces set to push or pull: one move a turn.
fn side_io(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, n: usize, modes: [i32; 6]) {
    let Some(own) = slots(pos, n) else { return };
    for f in 0..6 {
        let there = step(pos, f);
        let Some(cap) = level.capability(host, &ITEMS, there, Some(FACES[opposite(f)])) else { continue };
        if pulls(modes[f]) {
            for i in 0..cap.size(host) {
                let have = cap.amount(host, i);
                let Some(r) = cap.resource(host, i).filter(|_| have > 0) else { continue };
                let want = have.min(64);
                let moved = host
                    .transaction(|host, tx| {
                        let got = cap.extract_at(host, tx, i, &r, want).unwrap_or(0).min(want);
                        let put = own.insert(host, tx, &r, got).unwrap_or(0);
                        if got > 0 && put == got { Ok(got) } else { Err(()) }
                    })
                    .unwrap_or(0);
                if moved > 0 {
                    return;
                }
            }
        }
        if pushes(modes[f]) {
            for i in 0..n {
                let have = own.amount(host, i);
                let Some(r) = own.resource(host, i).filter(|_| have > 0) else { continue };
                let want = have.min(64);
                let moved = host
                    .transaction(|host, tx| {
                        let put = cap.insert(host, tx, &r, want).unwrap_or(0).min(want);
                        let got = own.extract_at(host, tx, i, &r, put).unwrap_or(0);
                        if put > 0 && put == got { Ok(put) } else { Err(()) }
                    })
                    .unwrap_or(0);
                if moved > 0 {
                    return;
                }
            }
        }
    }
}

/// getComparatorInputOverride: 0 when empty, else 1 + 14 x the share of occupied slots.
pub(crate) fn comparator(occupied: usize, size: usize) -> i32 {
    if occupied == 0 || size == 0 { 0 } else { (14 * occupied / size) as i32 + 1 }
}

#[mod_api::sunrise_part]
impl BlockPart for Chest {
    fn has_analog_output(&self, _level: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, _level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        event.output = COMPARATOR.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(event.dimension.key().id().to_owned(), pa(event.pos))).copied()).unwrap_or(0);
    }

    /// getFacingForHeading: the front towards the placer.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let y = match event.context.source {
            PlacementSource::Player { yaw, .. } => yaw.rem_euclid(360.0),
            _ => 0.0,
        };
        let facing = if !(45.0..315.0).contains(&y) {
            "north"
        } else if y < 135.0 {
            "east"
        } else if y < 225.0 {
            "south"
        } else {
            "west"
        };
        level.state_with_property(event.state, "facing", facing).map(Some)
    }

    /// AbstractMachineBlock with a wrench: a face's IO mode cycles; sneaking dismantles (the drop keeps the contents).
    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        let click = event.click;
        if click.stack.is_none_or(|s| sid(s) != "enderio:yeta_wrench") {
            return None;
        }
        let level = here(&*host)?;
        let p = host.player(click.player)?;
        if sneaking(&*host, p) {
            let pos = click.pos;
            let made = take_drop(host, level, pos)?;
            if let Some(air) = host.block_state_id("minecraft:air") {
                let _ = level.set_block(host, pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
            let c = centre(pos);
            let _ = level.spawn_item(host, c[0], c[1], c[2], made, 10);
            return Some(InteractionResult::Success);
        }
        let f = face_of_normal(click.hit.face)?;
        let entity = host.block_entity(level, click.pos)?;
        let nbt = entity.data(&*host)?;
        let mut modes = face_modes(&nbt);
        modes[f] = (modes[f] + 1) % 5;
        let mut c = Compound::new();
        sia(&mut c, "faceModes", modes.to_vec());
        let _ = entity.merge_keep(host, c);
        Some(InteractionResult::Success)
    }
}

/// The comparator outputs, by level and position (worked out by the tick).
static COMPARATOR: Mutex<Option<HashMap<(String, Pos), i32>>> = Mutex::new(None);

#[mod_api::sunrise_part]
impl BlockEntityPart for Chest {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, |host, pos, e| {
            tick(host, pos, e);
            // The comparator, every 10 ticks.
            if gi(&e.nbt, "hz_t", 0) % 10 == 0
                && let Some(level) = here(&*host)
                && let Some((n, _)) = size_of(&block_at(&*host, level, pos))
                && let Some(own) = slots(pos, n)
            {
                let occupied = (0..n).filter(|i| own.amount(host, *i) > 0).count();
                let v = comparator(occupied, n);
                let dim = host.dimension().to_owned();
                let old = COMPARATOR.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert((dim, pos), v);
                if old != Some(v)
                    && let Some(state) = level.block_state(&*host, pos)
                {
                    let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
                }
            }
        });
    }

    fn pre_remove_side_effects(&self, _level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        event.effects.set_keep_contents(true);
    }
}

#[mod_api::sunrise_part]
impl ItemPart for ChestItem {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        server_use_on(host, |_host| {
            let stack = event.stack.clone();
            let player = event.player;
            st(|s| s.placing_item.insert(player, stack));
            Flow::Continue
        })
    }
}

// ---- The item keeps the contents (the machine item's NBT)

/// The chest's item with its slots and energy; the slots emptied (nothing is left behind to spill).
fn take_drop(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<ItemStack> {
    let block = block_at(&*host, level, pos);
    let (n, _) = size_of(&block)?;
    let own = slots(pos, n)?;
    let nbt = nbt_at(&*host, level, pos).unwrap_or_default();
    let mut inv = Vec::new();
    for i in 0..n {
        let a = own.amount(host, i);
        let Some(r) = own.resource(host, i).filter(|_| a > 0) else { continue };
        let Some(s) = r.to_stack(a) else { continue };
        let got = host.transaction(|host, tx| Ok::<u32, ()>(own.extract_at(host, tx, i, &r, a).unwrap_or(0))).unwrap_or(0);
        if got == 0 {
            continue;
        }
        let mut c = stack_to_nbt(&*host, &with_count(&s, got)?);
        si(&mut c, "Slot", i as i32);
        inv.push(Tag::Compound(c));
    }
    let mut data = Compound::new();
    if !inv.is_empty() {
        data.insert(js("inventory"), Tag::List(inv.into()));
    }
    if let Some(v) = nbt.get(&js("faceModes")) {
        data.insert(js("faceModes"), v.clone());
    }
    let mut root = Compound::new();
    sc(&mut root, "data", data);
    si(&mut root, "Energy", gi(&nbt, "energy", 0));
    si(&mut root, "MaxEnergy", BUFFER);
    let mut st = new_stack(&block, 1)?;
    set_custom_data(&mut st, root);
    Some(st)
}

/// readCustomNBT of a placed chest item.
fn placed(host: &mut dyn ServerHost, pos: Pos, n: usize, stack: &ItemStack, e: &mut crate::machine::Fields) {
    let Some(root) = custom_data(stack) else { return };
    si(&mut e.nbt, "energy", gi(&root, "Energy", 0).clamp(0, BUFFER));
    let Some(data) = gc(&root, "data") else { return };
    if let Some(v) = data.get(&js("faceModes")) {
        e.nbt.insert(js("faceModes"), v.clone());
    }
    let Some(own) = slots(pos, n) else { return };
    for t in glist(data, "inventory") {
        let Tag::Compound(c) = t else { continue };
        let slot = gi(c, "Slot", -1);
        if slot < 0 || slot as usize >= n {
            continue;
        }
        let Some(s) = stack_from_nbt(&*host, c) else { continue };
        let r = ItemResource::of(&s);
        let _ = host.transaction(|host, tx| Ok::<u32, ()>(own.insert_at(host, tx, slot as usize, &r, s.count()).unwrap_or(0)));
    }
}

/// `break_block`: a player's break makes the item with the contents now.
pub(crate) fn breaking(host: &mut dyn ServerHost, pos: Pos) {
    let Some(level) = here(&*host) else { return };
    if size_of(&block_at(&*host, level, pos)).is_none() {
        return;
    }
    let dim = host.dimension().to_owned();
    if let Some(made) = take_drop(host, level, pos) {
        st(|s| s.made.insert((dim, pos), made));
    }
}

/// `block_drops`: the chest's item is the one made at the break (with its contents); without a player's break the
/// contents are lost with the block entity, as a 1.12 machine's are.
pub(crate) fn block_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(block) = level.state_block(event.state).map(str::to_owned) else { return };
    if size_of(&block).is_none() {
        return;
    }
    let dim = event.dimension.key().id().to_owned();
    let Some(made) = st(|s| s.made.remove(&(dim, pa(event.pos)))) else { return };
    let Some(key) = item_key(&block) else { return };
    let index = (0..event.drops.len()).find(|i| event.drops.get(*i).and_then(|d| d.stack()).is_some_and(|s| s.item() == key));
    let drop = ItemDrop::new(made, centre(pa(event.pos)), [0.0; 3], 10);
    match index {
        Some(i) => {
            let _ = event.drops.replace(i, drop);
        }
        None => {
            let _ = event.drops.push(drop);
        }
    }
}

pub(crate) fn entity_place(host: &mut dyn ServerHost, event: &EntityPlaceEvent) {
    let Some(state) = host.block_state_string(event.state) else { return };
    let block = state.split('[').next().unwrap_or("").to_owned();
    if size_of(&block).is_none() {
        return;
    }
    let Some(p) = event.placer.and_then(|e| e.uuid(host)) else { return };
    let dim = host.dimension().to_owned();
    st(|s| {
        if let Some(stack) = s.placing_item.remove(&p) {
            s.placing.insert((dim, pa(event.pos)), stack);
        }
    });
}

pub(crate) fn server_tick(_host: &mut dyn ServerHost) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparator_levels() {
        assert_eq!(comparator(0, 81), 0);
        assert_eq!(comparator(1, 81), 1);
        assert_eq!(comparator(81, 81), 15);
        assert_eq!(comparator(270, 540), 8);
    }

    #[test]
    fn sizes_as_java() {
        let slots: Vec<usize> = SIZES.iter().map(|s| s.1).collect();
        assert_eq!(slots, [81, 108, 135, 162, 216, 270, 351, 432, 540]);
        assert!(SIZES.iter().all(|s| s.0.starts_with("enderio:inventory_chest_")));
    }
}
