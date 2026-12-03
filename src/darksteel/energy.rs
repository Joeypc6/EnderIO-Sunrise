//! The Empowered energy framework (base/item/darksteel/upgrade/energy: EnergyUpgrade, EnergyUpgradeManager,
//! EnergyUpgradeCap) and the upgrade data on a stack (AbstractUpgrade's NBT).
//!
//! One model for every item that holds Empowered energy: the Dark Steel and End Steel gear, the inventory chargers
//! and the Staff of Traveling. The stack's `minecraft:custom_data` is Java's root tag: each upgrade is a compound
//! under `enderio.darksteel.upgrade.<id>` holding its `level` (the variant), and the Empowered upgrade's compound
//! (`enderio.darksteel.upgrade.energyUpgrade`) also holds the `energy`. Stacks written by earlier builds of this
//! port (`eio_energy_upgrade` and a root `energy`) are still read, and rewritten in Java's place on the next write.
//!
//! Capacity, intake and use are the item's capacitor keys (capacitor.xml) at the Empowered level plus one through
//! the key's IndexedScaler; the absorption ratio is the `absorption` key (`idx(1)0:0.5:0.6:0.7:0.85:0.95`).

use crate::util::*;
use mod_api::*;

/// A component by its full id, its value its raw tag (for removing an override by id).
struct RawComponent(String);

impl Component for RawComponent {
    type Value = Tag;
    fn id(&self) -> &str {
        &self.0
    }
    fn decode(&self, value: &Tag) -> Option<Tag> {
        Some(value.clone())
    }
    fn encode(&self, value: Tag) -> Tag {
        value
    }
}

/// AbstractUpgrade.KEY_UPGRADE_PREFIX.
pub(crate) const PREFIX: &str = "enderio.darksteel.upgrade.";
/// EnergyUpgradeManager.UPGRADE_NAME.
pub(crate) const ENERGY_ID: &str = "energyUpgrade";
const KEY_LEVEL: &str = "level";
const KEY_ENERGY: &str = "energy";
/// The port's earlier keys (inv_charger.rs and the travel staff before this model).
const LEGACY_LEVEL: &str = "eio_energy_upgrade";
const LEGACY_ENERGY: &str = "energy";

/// `idx(1)0:1:1.5:2.5:10:25`: the Dark Steel items' and the travel staff's energy keys.
pub(crate) const SCALE_DS: [f32; 6] = [0.0, 1.0, 1.5, 2.5, 10.0, 25.0];
/// `idx(1)0:1:1.5:2.5:5`: the inventory chargers' keys.
pub(crate) const SCALE_CHARGER: [f32; 5] = [0.0, 1.0, 1.5, 2.5, 5.0];
/// `idx(1)0:0.5:0.6:0.7:0.85:0.95`: the `absorption` keys.
pub(crate) const SCALE_ABSORB: [f32; 6] = [0.0, 0.5, 0.6, 0.7, 0.85, 0.95];

/// IndexedScaler(1, keys) at an integer capacitor level: the key at that index, the last one past the end.
pub(crate) fn scaled(keys: &[f32], level: i32) -> f32 {
    let i = level.max(0) as usize;
    keys[i.min(keys.len() - 1)]
}

/// An item's three energy keys (base values) and scaler, and whether it gives energy back (allowExtractEnergy).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Keys {
    pub buffer: i32,
    pub intake: i32,
    pub output: i32,
    pub scale: &'static [f32],
    pub extract: bool,
}

/// Every Dark Steel item (item_dark_steel_*/energy_* in capacitor.xml: 100,000 / 1,000 / 1,000) and the staff.
pub(crate) const DS_KEYS: Keys = Keys { buffer: 100_000, intake: 1_000, output: 1_000, scale: &SCALE_DS, extract: false };

impl Keys {
    /// (capacity, max input, max output) at an Empowered level (0 = Empowered I): ICapacitorKey.get, truncated.
    pub(crate) fn limits(&self, level: i32) -> (i32, i32, i32) {
        let s = scaled(self.scale, level + 1);
        ((self.buffer as f32 * s) as i32, (self.intake as f32 * s) as i32, (self.output as f32 * s) as i32)
    }
}

/// The absorption ratio at an Empowered level (getAbsorptionRatio).
pub(crate) fn absorption(level: i32) -> f32 {
    scaled(&SCALE_ABSORB, level + 1)
}

// ---- Upgrade data on a stack (AbstractUpgrade.hasUpgrade, getUpgradeVariantLevel, addToItem, removeFromItem)

fn key(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// The upgrade `id`'s variant on the stack (getUpgradeVariantLevel), None without it.
pub(crate) fn variant_in(root: &Compound, id: &str) -> Option<i32> {
    let c = gc(root, &key(id))?;
    has(c, KEY_LEVEL).then(|| gi(c, KEY_LEVEL, 0))
}

pub(crate) fn variant(s: &ItemStack, id: &str) -> Option<i32> {
    let root = custom_data(s)?;
    if id == ENERGY_ID {
        return empowered_in(&root);
    }
    variant_in(&root, id)
}

/// addToItem: the upgrade's compound with its `level` (kept: the Empowered upgrade's energy).
pub(crate) fn set_variant(s: &mut ItemStack, id: &str, v: Option<i32>) {
    let mut root = custom_data(s).unwrap_or_default();
    set_variant_in(&mut root, id, v);
    set_custom_data(s, root);
}

pub(crate) fn set_variant_in(root: &mut Compound, id: &str, v: Option<i32>) {
    if id == ENERGY_ID {
        migrate(root);
    }
    let k = key(id);
    match v {
        Some(v) => si(gc_mut(root, &k), KEY_LEVEL, v),
        None => rm(root, &k),
    }
}

/// An earlier build's keys moved to Java's place.
fn migrate(root: &mut Compound) {
    if has(root, LEGACY_LEVEL) {
        let level = gi(root, LEGACY_LEVEL, 0);
        let energy = gi(root, LEGACY_ENERGY, 0);
        rm(root, LEGACY_LEVEL);
        rm(root, LEGACY_ENERGY);
        let c = gc_mut(root, &key(ENERGY_ID));
        if !has(c, KEY_LEVEL) {
            si(c, KEY_LEVEL, level);
        }
        if !has(c, KEY_ENERGY) {
            si(c, KEY_ENERGY, energy);
        }
    }
}

/// EnergyUpgrade.loadAnyFromItem's level: the Empowered upgrade on the stack (0 = Empowered I), None without one.
pub(crate) fn empowered_in(root: &Compound) -> Option<i32> {
    variant_in(root, ENERGY_ID).or_else(|| has(root, LEGACY_LEVEL).then(|| gi(root, LEGACY_LEVEL, 0)))
}

pub(crate) fn empowered_level(s: &ItemStack) -> Option<i32> {
    custom_data(s).and_then(|r| empowered_in(&r))
}

/// The energy on the stack, unclamped (EnergyUpgradeHolder reads `energy` from the upgrade's compound).
pub(crate) fn raw_energy(s: &ItemStack) -> i32 {
    let Some(root) = custom_data(s) else { return 0 };
    match gc(&root, &key(ENERGY_ID)) {
        Some(c) if has(c, KEY_ENERGY) => gi(c, KEY_ENERGY, 0),
        _ => gi(&root, LEGACY_ENERGY, 0),
    }
}

/// EnergyUpgradeHolder.writeToItem: the upgrade (at `level` if the stack names none) and `energy`.
pub(crate) fn set_raw_energy(s: &mut ItemStack, energy: i32, level: i32) {
    let mut root = custom_data(s).unwrap_or_default();
    migrate(&mut root);
    let c = gc_mut(&mut root, &key(ENERGY_ID));
    if !has(c, KEY_LEVEL) {
        si(c, KEY_LEVEL, level);
    }
    si(c, KEY_ENERGY, energy.max(0));
    set_custom_data(s, root);
}

/// The Empowered upgrade put on at `level` (EnergyUpgrade.addToItem), its energy kept.
pub(crate) fn set_empowered(s: &mut ItemStack, level: Option<i32>) {
    set_variant(s, ENERGY_ID, level);
}

// ---- A holder over a stack (EnergyUpgradeHolder): what every Empowered item reads and writes

/// What a stack's Empowered upgrade holds: its level, energy and limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Holder {
    pub level: i32,
    pub energy: i32,
    pub capacity: i32,
    pub input: i32,
    pub output: i32,
}

impl Holder {
    /// receiveEnergy: min(room, max input, offered).
    pub(crate) fn receivable(&self, offered: i32) -> i32 {
        (self.capacity - self.energy).min(self.input).min(offered).max(0)
    }
    /// extractEnergy: min(stored, max output, asked).
    pub(crate) fn extractable(&self, asked: i32) -> i32 {
        self.energy.min(self.output).min(asked).max(0)
    }
}

/// EnergyUpgradeManager.loadFromItem for an item with these keys; `default_level` is the level an item always has
/// (the staff's Empowered I), `max_level` its getMaxEmpoweredLevel.
pub(crate) fn holder_with(s: &ItemStack, keys: &Keys, default_level: Option<i32>, max_level: i32) -> Option<Holder> {
    let level = empowered_level(s).or(default_level)?.clamp(0, max_level);
    let (capacity, input, output) = keys.limits(level);
    Some(Holder { level, energy: raw_energy(s).clamp(0, capacity), capacity, input, output })
}

/// A holder written back to the stack (writeToItem).
pub(crate) fn write(s: &mut ItemStack, h: &Holder) {
    set_raw_energy(s, h.energy.clamp(0, h.capacity), h.level);
}

// ---- ITEM_ENERGY (EnergyUpgradeCap) over any Empowered item

/// Reads an item's holder from its stack; each item kind gives its own (keys, levels).
pub(crate) type HolderOf = fn(&ItemStack) -> Option<(Holder, bool)>;

/// EnergyUpgradeCap: ITEM_ENERGY on an Empowered item; insert always, extract only when the item allows it.
pub(crate) struct EmpoweredEnergy {
    pub place: ItemPlace,
    pub id: &'static str,
    pub of: HolderOf,
}

impl EmpoweredEnergy {
    fn read(&self, host: &mut dyn ServerHost) -> Option<(ItemStack, Holder, bool)> {
        let s = self.place.with_stack(host, |s| s.project()).flatten().filter(|s| sid(s) == self.id)?;
        let (h, extract) = (self.of)(&s)?;
        Some((s, h, extract))
    }

    /// Rewrites one of the stack with `energy` (an exchange of one, as writeToItem rewrites its NBT).
    fn write(&self, host: &mut dyn ServerHost, tx: &TransactionContext, s: &ItemStack, h: &Holder) -> bool {
        let Some(mut one) = with_count(s, 1) else { return false };
        write(&mut one, h);
        self.place.exchange(host, tx, &ItemResource::of(&one), 1) == Ok(1)
    }
}

impl EnergyHandler for EmpoweredEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |(_, h, _)| h.energy as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |(_, h, _)| h.capacity as u32)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((s, mut h, _)) = self.read(host) else { return Ok(0) };
        let k = h.receivable(amount.min(i32::MAX as u32) as i32);
        if k <= 0 {
            return Ok(0);
        }
        h.energy += k;
        Ok(if self.write(host, tx, &s, &h) { k as u32 } else { 0 })
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((s, mut h, extract)) = self.read(host) else { return Ok(0) };
        if !extract {
            return Ok(0);
        }
        let k = h.extractable(amount.min(i32::MAX as u32) as i32);
        if k <= 0 {
            return Ok(0);
        }
        h.energy -= k;
        Ok(if self.write(host, tx, &s, &h) { k as u32 } else { 0 })
    }
}

// ---- Editing a stack in place (no equip sound, no replaced stack)

/// The stack's changed components staged on the editor (the item and count kept).
pub(crate) fn stage_edit(ed: &mut ItemComponentEditor<'_>, f: impl FnOnce(&mut ItemStack)) -> bool {
    let Some(before) = ed.original().project() else { return false };
    let mut after = before.clone();
    f(&mut after);
    if after.item() != before.item() || after.count() != before.count() {
        return false;
    }
    let old = before.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
    let new = after.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
    if old == new {
        return true;
    }
    for k in old.keys() {
        if !new.contains_key(k) {
            ed.remove(&RawComponent(k.to_string_lossy().trim_start_matches('!').to_owned()));
        }
    }
    let mut changed = Compound::new();
    for (k, v) in new.iter() {
        if old.get(k) != Some(v) {
            changed.insert(k.clone(), v.clone());
        }
    }
    ed.apply_components(&changed).is_ok()
}

/// Edits the stack at `place` in a transaction of its own; false when nothing was written.
pub(crate) fn edit_place(host: &mut dyn ServerHost, place: &ItemPlace, f: impl FnOnce(&mut ItemStack)) -> bool {
    host.transaction(|host, tx| {
        let mut ok = false;
        place.edit(host, tx, |ed| ok = stage_edit(ed, f)).map_err(|_| ())?;
        if ok { Ok(()) } else { Err(()) }
    })
    .is_ok()
}

/// The player's slot by the inventory_tick numbers for an equipment slot (armour 100..=103, off hand -106); the
/// main hand is the selected hotbar slot.
pub(crate) fn place_of(host: &dyn Host, player: PlayerRef, uuid: u128, slot: EquipmentSlot) -> Option<ItemPlace> {
    let n = match slot {
        EquipmentSlot::Feet => 100,
        EquipmentSlot::Legs => 101,
        EquipmentSlot::Chest => 102,
        EquipmentSlot::Head => 103,
        EquipmentSlot::OffHand => -106,
        EquipmentSlot::MainHand => player.selected_slot(host)? as i32,
        _ => return None,
    };
    Some(ItemPlace::PlayerSlot { player: uuid, slot: n })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_steel_limits_by_level() {
        assert_eq!(DS_KEYS.limits(0), (100_000, 1_000, 1_000));
        assert_eq!(DS_KEYS.limits(1), (150_000, 1_500, 1_500));
        assert_eq!(DS_KEYS.limits(2), (250_000, 2_500, 2_500));
        assert_eq!(DS_KEYS.limits(3), (1_000_000, 10_000, 10_000));
        assert_eq!(DS_KEYS.limits(4), (2_500_000, 25_000, 25_000));
        assert_eq!(absorption(0), 0.5);
        assert_eq!(absorption(3), 0.85);
        assert_eq!(absorption(4), 0.95);
    }

    #[test]
    fn holder_rules() {
        let h = Holder { level: 0, energy: 99_500, capacity: 100_000, input: 1_000, output: 1_000 };
        assert_eq!(h.receivable(5_000), 500);
        assert_eq!(h.extractable(5_000), 1_000);
        let empty = Holder { energy: 0, ..h };
        assert_eq!(empty.extractable(10), 0);
    }

    #[test]
    fn upgrade_nbt_layout() {
        let mut root = Compound::new();
        set_variant_in(&mut root, "speedBoost", Some(2));
        assert_eq!(variant_in(&root, "speedBoost"), Some(2));
        assert!(gc(&root, "enderio.darksteel.upgrade.speedBoost").is_some());
        set_variant_in(&mut root, "speedBoost", None);
        assert_eq!(variant_in(&root, "speedBoost"), None);
        // An earlier build's keys move into the Empowered upgrade's compound.
        let mut old = Compound::new();
        si(&mut old, "eio_energy_upgrade", 2);
        si(&mut old, "energy", 1234);
        assert_eq!(empowered_in(&old), Some(2));
        set_variant_in(&mut old, ENERGY_ID, Some(3));
        assert_eq!(empowered_in(&old), Some(3));
        assert_eq!(gi(gc(&old, "enderio.darksteel.upgrade.energyUpgrade").unwrap(), "energy", 0), 1234);
        assert!(!has(&old, "eio_energy_upgrade"));
    }
}
