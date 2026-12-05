//! InventoryDatabaseServer, InventoryDatabase, AbstractInventory, NormalInventory and the server ItemEntry: one
//! database per data conduit network (DataConduitNetwork.getDatabase). Each source inventory is scanned slot by slot
//! (one inventory per scan, then a pause that grows with its size; an inventory again no sooner than 30 ticks), every
//! item kind is an entry with a stable id while the database lives, and its count is the sum of the slots holding it.
//! Extraction goes back to the slots through their `ITEMS` handler, in a transaction each, so the database never hands
//! out an item that is not taken from an inventory.
//!
//! The panel's power (the internal float refuelled from its Nutrient Distillation) is the caller's [`Fuel`].

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

// ---- InvpanelConfig (read when used)

/// inventoryPanelPowerPerMB.
pub(crate) fn power_per_mb() -> f32 {
    config::f32(k::INVPANEL_INVENTORY_PANEL_POWER_PER_MB)
}
/// inventoryPanelScanCostPerSlot.
pub(crate) fn scan_cost_per_slot() -> f32 {
    config::f32(k::INVPANEL_INVENTORY_PANEL_SCAN_COST_PER_SLOT)
}
/// inventoryPanelExtractCostPerOperation. (inventoryPanelExtractCostPerItem, 12, is never read in Java either:
/// extractItems charges the per-operation cost once more for each item, and so does this.)
pub(crate) fn extract_cost_per_operation() -> f32 {
    config::f32(k::INVPANEL_INVENTORY_PANEL_EXTRACT_COST_PER_OPERATION)
}
/// inventoryPanelFree: no fuel tank (capacity 0), always active, the fluid reserve a constant 100 mB.
pub(crate) fn free() -> bool {
    config::bool(k::INVPANEL_INVENTORY_PANEL_FREE)
}

/// The panel's power (TileInventoryPanel.power and its fuel tank's Nutrient Distillation, in mB).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fuel {
    pub power: f32,
    pub fluid: i32,
}

impl Fuel {
    /// getFluidReserve: the tank's mB (a constant 100 when `inventoryPanelFree`).
    fn reserve(&self) -> i32 {
        if free() { 100 } else { self.fluid }
    }
    /// getAvailablePower: the fluid's worth.
    pub(crate) fn available(&self) -> f32 {
        self.reserve() as f32 * power_per_mb()
    }
    /// usePower: nothing below 0, never below 0.
    pub(crate) fn use_power(&mut self, amount: f32) -> bool {
        if self.power > 0.0 {
            self.power = (self.power - amount).max(0.0);
            true
        } else {
            false
        }
    }
    /// refuelPower: back to half a mB's worth, whole mB at a time.
    pub(crate) fn refuel(&mut self) {
        let per_mb = power_per_mb();
        let missing = per_mb * 0.5 - self.power;
        if missing > 0.0 {
            let amount = ((missing / per_mb).ceil() as i32).min(self.reserve());
            if amount > 0 {
                // useNutrient drains the tank, which has no capacity when free.
                self.fluid = (self.fluid - amount).max(0);
                self.power += amount as f32 * per_mb;
            }
        }
    }
}

/// extractItems' limit on the count by the power there is: (allowed, or 0 when there is too little).
pub(crate) fn extract_allowance(fuel: &Fuel, count: u32) -> u32 {
    let cost = extract_cost_per_operation();
    let available = fuel.power + fuel.available() - cost;
    if available <= 0.0 {
        return 0;
    }
    // Java divides only when the cost is above 0.
    if cost <= 0.0 {
        return count;
    }
    let most = (available / cost).floor();
    if most < count as f32 { most.max(0.0) as u32 } else { count }
}

/// What an extraction of `extracted` items costs (32 + 32 per item, as Java's extractItems charges it).
pub(crate) fn extract_cost(extracted: u32) -> f32 {
    extract_cost_per_operation() * (1.0 + extracted as f32)
}

/// AbstractInventory.markScanned: the next scan 30 to 1,200 ticks on (one tick for every 9 slots).
pub(crate) fn rescan_delay(slots: usize) -> i64 {
    (1 + (slots as i64 + 8) / 9).clamp(30, 1200)
}

/// scanNextInventory: the pause after scanning an inventory of `slots` slots.
pub(crate) fn scan_pause(slots: usize) -> i32 {
    (1 + (slots as i32 + 8) / 9).min(20)
}

// ---- Entries

/// What makes two stacks the same entry: item, damage and component patch (1.12's item, meta and NBT).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Key {
    item: ItemKey,
    damage: Option<u32>,
    comps: Option<Tag>,
}

impl Key {
    pub(crate) fn of(s: &ItemStack) -> Key {
        Key { item: s.item(), damage: s.damage_component(), comps: s.components().map(|c| Tag::Compound(Compound::from(c))) }
    }
}

pub(crate) struct Entry {
    /// One of the item (count 1).
    pub stack: ItemStack,
    pub count: i64,
    /// The database's stamp when the count last changed (what a viewer was last sent is older).
    pub stamp: u64,
    /// The (inventory, slot) pairs holding it.
    holders: BTreeSet<(u32, u32)>,
}

struct Inv {
    pos: Pos,
    face: usize,
    /// Per slot: the entry and the count it holds.
    slots: Vec<Option<(u32, u32)>>,
    next_scan: i64,
    errored: bool,
}

pub(crate) struct Db {
    pub generation: u32,
    change_count: u32,
    sources: Vec<(Pos, usize)>,
    invs: Vec<Inv>,
    current: usize,
    tick_pause: i32,
    pub entries: Vec<Entry>,
    index: HashMap<Key, u32>,
    pub stamp: u64,
}

/// InventoryDatabaseServer.nextGeneration: random to start with, one more for each database made or reset.
static NEXT_GENERATION: AtomicU32 = AtomicU32::new(0);

fn next_generation() -> u32 {
    if NEXT_GENERATION.load(Ordering::Relaxed) == 0 {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() % 1000 + 1);
        let _ = NEXT_GENERATION.compare_exchange(0, seed, Ordering::Relaxed, Ordering::Relaxed);
    }
    // Kept below 2^26: a menu button names it (the fetch's generation check).
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed).wrapping_add(1) & 0x03FF_FFFF
}

impl Db {
    fn new() -> Db {
        Db {
            generation: next_generation(),
            change_count: u32::MAX,
            sources: Vec::new(),
            invs: Vec::new(),
            current: 0,
            tick_pause: 0,
            entries: Vec::new(),
            index: HashMap::new(),
            stamp: 1,
        }
    }

    /// updateNetworkSources: a new generation, empty, with the network's inventories.
    fn update_sources(&mut self, change_count: u32, sources: Vec<(Pos, usize)>) {
        self.entries.clear();
        self.index.clear();
        self.current = 0;
        self.generation = next_generation();
        self.stamp += 1;
        self.change_count = change_count;
        self.invs = sources.iter().map(|(p, f)| Inv { pos: *p, face: *f, slots: Vec::new(), next_scan: -1, errored: false }).collect();
        self.sources = sources;
    }

    /// isOperational: power, and at least one inventory.
    pub(crate) fn operational(&self, fuel: &Fuel) -> bool {
        fuel.power > 0.0 && !self.invs.is_empty()
    }

    pub(crate) fn lookup(&self, stack: &ItemStack) -> Option<u32> {
        self.index.get(&Key::of(stack)).copied()
    }

    fn entry_for(&mut self, stack: &ItemStack) -> u32 {
        let key = Key::of(stack);
        if let Some(&id) = self.index.get(&key) {
            return id;
        }
        let id = self.entries.len() as u32;
        let one = with_count(stack, 1).unwrap_or_else(|| stack.clone());
        self.entries.push(Entry { stack: one, count: 0, stamp: self.stamp, holders: BTreeSet::new() });
        self.index.insert(key, id);
        id
    }

    fn touch(&mut self, id: u32) {
        self.stamp += 1;
        if let Some(e) = self.entries.get_mut(id as usize) {
            e.stamp = self.stamp;
        }
    }

    fn clear_slot(&mut self, inv: usize, slot: usize) {
        let Some(Some((id, n))) = self.invs.get(inv).and_then(|i| i.slots.get(slot)).copied() else { return };
        self.invs[inv].slots[slot] = None;
        if let Some(e) = self.entries.get_mut(id as usize) {
            e.count -= i64::from(n);
            e.holders.remove(&(inv as u32, slot as u32));
        }
        self.touch(id);
    }

    /// AbstractInventory.updateSlot: the slot's entry and count as scanned.
    fn set_slot(&mut self, inv: usize, slot: usize, stack: Option<&ItemStack>) {
        let Some(stack) = stack else {
            self.clear_slot(inv, slot);
            return;
        };
        let cur = self.invs[inv].slots[slot];
        let id = self.entry_for(stack);
        let n = stack.count();
        match cur {
            Some((old, _)) if old != id => {
                self.clear_slot(inv, slot);
                self.add_slot(inv, slot, id, n);
            }
            Some((_, had)) if had != n => {
                self.invs[inv].slots[slot] = Some((id, n));
                self.entries[id as usize].count += i64::from(n) - i64::from(had);
                self.touch(id);
            }
            Some(_) => {}
            None => self.add_slot(inv, slot, id, n),
        }
    }

    fn add_slot(&mut self, inv: usize, slot: usize, id: u32, n: u32) {
        self.invs[inv].slots[slot] = Some((id, n));
        let e = &mut self.entries[id as usize];
        e.count += i64::from(n);
        e.holders.insert((inv as u32, slot as u32));
        self.touch(id);
    }

    /// AbstractInventory.reset: the slots forgotten and sized again.
    fn resize(&mut self, inv: usize, n: usize) {
        for s in 0..self.invs[inv].slots.len() {
            self.clear_slot(inv, s);
        }
        self.invs[inv].slots = vec![None; n];
    }

    /// One inventory's scan applied: its slots as read (None: no handler there, setEmpty).
    fn apply_scan(&mut self, inv: usize, read: Option<Vec<Option<ItemStack>>>) {
        let read = if self.invs[inv].errored { None } else { read };
        let read = read.unwrap_or_default();
        if read.len() != self.invs[inv].slots.len() {
            self.resize(inv, read.len());
        }
        for (s, st) in read.iter().enumerate() {
            self.set_slot(inv, s, st.as_ref());
        }
    }

    pub(crate) fn count(&self, id: u32) -> i64 {
        self.entries.get(id as usize).map_or(0, |e| e.count.max(0))
    }

    /// The entries changed after `stamp` (ids).
    pub(crate) fn changed_since(&self, stamp: u64) -> Vec<u32> {
        self.entries.iter().enumerate().filter(|(_, e)| e.stamp > stamp).map(|(i, _)| i as u32).collect()
    }
}

static DBS: Mutex<Option<HashMap<(String, u32), Db>>> = Mutex::new(None);

/// The databases, locked for `f` (never call into the game inside).
pub(crate) fn dbs<T>(f: impl FnOnce(&mut HashMap<(String, u32), Db>) -> T) -> T {
    let mut g = DBS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub(crate) fn with_db<T>(dim: &str, net: u32, f: impl FnOnce(&mut Db) -> T) -> Option<T> {
    dbs(|m| m.get_mut(&(dim.to_owned(), net)).map(f))
}

/// DataConduitNetwork.getDatabase: made on first use, its sources taken again when the network's change count moved.
pub(crate) fn ensure(dim: &str, net: u32, change_count: u32, sources: &[(Pos, usize)]) -> u32 {
    dbs(|m| {
        let db = m.entry((dim.to_owned(), net)).or_insert_with(Db::new);
        if db.change_count != change_count || db.sources != sources {
            db.update_sources(change_count, sources.to_vec());
        }
        db.generation
    })
}

/// destroyNetwork: the databases of networks that are gone.
pub(crate) fn prune(alive: impl Fn(&str, u32) -> bool) {
    dbs(|m| m.retain(|(d, n), _| alive(d, *n)));
}

// ---- Reading the inventories (NormalInventory)

fn items_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, face: usize) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
    level.capability(host, &ITEMS, pos, Some(FACES[face]))
}

/// NormalInventory.scanSlot: what the slot holds, if it gives it back as it is (a simulated extraction of the whole
/// stack takes the same item, and all of it unless the stack is over its item's own limit).
fn read_slot(host: &mut dyn ServerHost, cap: &Capability<dyn ResourceHandler<ItemResource>>, i: usize) -> Option<ItemStack> {
    let amount = cap.amount(host, i);
    if amount == 0 {
        return None;
    }
    let r = cap.resource(host, i)?;
    let stack = r.to_stack(amount)?;
    let got = match host.transaction(|host, tx| Err::<(), u32>(cap.extract_at(host, tx, i, &r, amount).unwrap_or(0))) {
        Err(TransactionError::Aborted(n)) => n,
        _ => 0,
    };
    if got == 0 {
        return None;
    }
    let max = max_stack(&*host, &stack);
    if amount > max {
        // An oversized slot (a storage drawer): what one extraction gives, when that is less than a stack.
        return if got < max { r.to_stack(got) } else { Some(stack) };
    }
    if got != amount { None } else { Some(stack) }
}

fn read_inv(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, face: usize) -> Option<Vec<Option<ItemStack>>> {
    let cap = items_at(host, level, pos, face)?;
    let n = cap.size(host);
    Some((0..n).map(|i| read_slot(host, &cap, i)).collect())
}

/// InventoryDatabaseServer.tick (one panel's tick of it): after the pause, the next inventory due is scanned and the
/// panel pays 0.1 per slot. Not operational: a pause of 20.
pub(crate) fn tick(host: &mut dyn ServerHost, dim: &str, net: u32, fuel: &mut Fuel) {
    let Some(level) = host.level(dim) else { return };
    let now = level.game_time(&*host).unwrap_or(0);
    let due = with_db(dim, net, |db| {
        db.tick_pause -= 1;
        if db.tick_pause > 0 {
            return None;
        }
        if !db.operational(fuel) {
            db.tick_pause = 20;
            return None;
        }
        let start = db.current;
        loop {
            let i = db.current;
            db.current = (db.current + 1) % db.invs.len();
            if db.invs[i].next_scan <= now {
                return Some((i, db.invs[i].pos, db.invs[i].face));
            }
            if db.current == start {
                db.tick_pause += 10;
                return None;
            }
        }
    })
    .flatten();
    let Some((i, pos, face)) = due else { return };
    let read = read_inv(host, level, pos, face);
    let slots = read.as_ref().map_or(0, Vec::len);
    with_db(dim, net, |db| {
        if db.invs.get(i).is_none_or(|v| v.pos != pos || v.face != face) {
            return;
        }
        db.apply_scan(i, read);
        db.invs[i].next_scan = now + rescan_delay(db.invs[i].slots.len());
        db.tick_pause += scan_pause(slots);
    });
    fuel.use_power(slots as f32 * scan_cost_per_slot());
}

/// InventoryDatabaseServer.extractItems / ItemEntry.extractItems: up to `count` of entry `id` out of the slots that
/// hold it (each through its handler, in its own transaction), the power paid and refuelled. What was taken, as a
/// stack.
pub(crate) fn extract(host: &mut dyn ServerHost, dim: &str, net: u32, id: u32, count: u32, fuel: &mut Fuel) -> Option<ItemStack> {
    let count = extract_allowance(fuel, count);
    if count == 0 {
        return None;
    }
    let Some(level) = host.level(dim) else { return None };
    let (stack, holders) = with_db(dim, net, |db| {
        let e = db.entries.get(id as usize)?;
        let holders: Vec<(usize, usize, Pos, usize)> =
            e.holders.iter().map(|(i, s)| (*i as usize, *s as usize, db.invs[*i as usize].pos, db.invs[*i as usize].face)).collect();
        Some((e.stack.clone(), holders))
    })
    .flatten()?;
    let r = ItemResource::of(&stack);
    let mut left = count;
    let mut taken = 0u32;
    for (inv, slot, pos, face) in holders {
        if left == 0 {
            break;
        }
        let Some(cap) = items_at(host, level, pos, face) else { continue };
        let got = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract_at(host, tx, slot, &r, left).unwrap_or(0).min(left))).unwrap_or(0);
        // The slot is read again either way (NormalInventory.extractItem's scanSlot).
        let now = if slot < cap.size(host) { read_slot(host, &cap, slot) } else { None };
        with_db(dim, net, |db| {
            if db.invs.get(inv).is_some_and(|v| v.pos == pos && slot < v.slots.len()) {
                db.set_slot(inv, slot, now.as_ref());
            }
        });
        left -= got;
        taken += got;
    }
    fuel.use_power(extract_cost(taken));
    fuel.refuel();
    with_count(&stack, taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuel_keeps_half_a_mb() {
        let mut f = Fuel { power: 0.0, fluid: 10 };
        f.refuel();
        assert_eq!(f, Fuel { power: 800.0, fluid: 9 });
        let mut f = Fuel { power: 399.0, fluid: 10 };
        f.refuel();
        assert_eq!(f, Fuel { power: 1199.0, fluid: 9 });
        let mut f = Fuel { power: 400.0, fluid: 10 };
        f.refuel();
        assert_eq!(f.fluid, 10);
        let mut f = Fuel { power: 0.0, fluid: 0 };
        f.refuel();
        assert_eq!(f, Fuel { power: 0.0, fluid: 0 });
    }

    #[test]
    fn use_power_never_negative() {
        let mut f = Fuel { power: 10.0, fluid: 0 };
        assert!(f.use_power(100.0));
        assert_eq!(f.power, 0.0);
        assert!(!f.use_power(1.0));
    }

    #[test]
    fn extraction_allowance_and_cost() {
        // 800 power and no fluid: (800 - 32) / 32 = 24 items at most.
        assert_eq!(extract_allowance(&Fuel { power: 800.0, fluid: 0 }, 64), 24);
        assert_eq!(extract_allowance(&Fuel { power: 800.0, fluid: 0 }, 10), 10);
        assert_eq!(extract_allowance(&Fuel { power: 32.0, fluid: 0 }, 10), 0);
        // The fluid counts at 800 a mB.
        assert_eq!(extract_allowance(&Fuel { power: 0.0, fluid: 1 }, 64), 24);
        assert_eq!(extract_cost(0), 32.0);
        assert_eq!(extract_cost(64), 32.0 * 65.0);
    }

    #[test]
    fn scan_timings() {
        assert_eq!(rescan_delay(27), 30);
        assert_eq!(rescan_delay(540), 30.max(1 + (540 + 8) / 9));
        assert_eq!(rescan_delay(100_000), 1200);
        assert_eq!(scan_pause(27), 4);
        assert_eq!(scan_pause(540), 20);
        assert_eq!(scan_pause(0), 1);
    }
}
