//! The inventory chargers (base/item/darksteel: ItemInventoryCharger, SlotNeighborHelper; the Empowered upgrade's
//! energy, EnergyUpgrade / EnergyUpgradeManager / EnergyUpgradeCap): `simple_inventory_charger`,
//! `basic_inventory_charger`, `inventory_charger`, `vibrant_inventory_charger`.
//!
//! - A charger holds energy only with an Empowered upgrade on it; its buffer, intake and output are its capacitor keys
//!   (`enderio:item_inventory_charger*/energy_buffer`, `energy_intake`, `energy_use`) at the upgrade's level plus one
//!   through the `idx(1)0:1:1.5:2.5:5` scaler. It answers `ITEM_ENERGY` (it takes energy and gives it back,
//!   allowExtractEnergy), so the wired and wireless chargers and every other mod's charger fill it.
//! - A right click turns it on or off (only with the upgrade; "Inventory Charger enabled" on the action bar); an enabled
//!   one has the enchantment glint (hasEffect).
//! - Every 20 ticks, each enabled charger in the player's inventory gives each energy item up to its output: the simple
//!   one only to the slots around its own (SlotNeighborHelper's map of the 1.12 inventory: hotbar, main rows, armour,
//!   off hand), the others to the whole inventory, until it is empty. Chargers don't charge each other.
//! - Data on the stack (`minecraft:custom_data`): the Empowered upgrade and its energy in Java's upgrade NBT, the model
//!   every Empowered item shares (`darksteel::energy`: `enderio.darksteel.upgrade.energyUpgrade` with `level` and
//!   `energy`; an earlier build's `eio_energy_upgrade` / `energy` are still read), and `enabled`.
//! - The creative tab lists each one plain, with Empowered I, and with Empowered IV full (getSubItems).
//!
//! The Empowered upgrade goes on in survival through the Dark Steel upgrade screen (`darksteel`, opened by a sneaking
//! right click).

use crate::util::*;
use mod_api::*;

/// One charger: its id, the base values of its three capacitor keys (capacitor.xml) and whether it charges only the
/// slots around it (createSimple's rangeLimited).
pub(crate) struct Tier {
    pub id: &'static str,
    pub buffer: i32,
    pub intake: i32,
    pub output: i32,
    pub range_limited: bool,
}

pub(crate) const TIERS: [Tier; 4] = [
    Tier { id: "enderio:simple_inventory_charger", buffer: 100_000, intake: 200, output: 50, range_limited: true },
    Tier { id: "enderio:basic_inventory_charger", buffer: 1_000_000, intake: 1_000, output: 200, range_limited: false },
    Tier { id: "enderio:inventory_charger", buffer: 5_000_000, intake: 5_000, output: 1_000, range_limited: false },
    Tier { id: "enderio:vibrant_inventory_charger", buffer: 25_000_000, intake: 25_000, output: 5_000, range_limited: false },
];

/// IDarkSteelItem.getMaxEmpoweredLevel for EquipmentData.DARK_STEEL (tier 1): Empowered IV.
pub(crate) const MAX_LEVEL: i32 = 3;
/// The ticks between charges (`getServerTickCount() % 20`).
const PERIOD: i64 = 20;
const ENABLED: &str = "enabled";
const GLINT: &str = "minecraft:enchantment_glint_override";
/// EnergyUpgrade.UPGRADES' names by level.
const UPGRADE_NAMES: [(&str, &str); 5] = [
    ("enderio.darksteel.upgrade.empowered_one.name", "Empowered"),
    ("enderio.darksteel.upgrade.empowered_two.name", "Empowered II"),
    ("enderio.darksteel.upgrade.empowered_three.name", "Empowered III"),
    ("enderio.darksteel.upgrade.empowered_four.name", "Empowered IV"),
    ("enderio.darksteel.upgrade.empowered_five.name", "Empowered V"),
];

pub(crate) fn tier(id: &str) -> Option<&'static Tier> {
    TIERS.iter().find(|t| t.id == id)
}

/// The `idx(1)0:1:1.5:2.5:5` scaler (IndexedScaler) at the Empowered level plus one (EnergyUpgrade's capData).
pub(crate) fn scale(level: i32) -> f32 {
    const KEYS: [f32; 5] = [0.0, 1.0, 1.5, 2.5, 5.0];
    let idx = (level + 1).max(0) as usize;
    KEYS[idx.min(KEYS.len() - 1)]
}

/// (buffer, intake, output) at an Empowered level: ICapacitorKey.get, truncated.
pub(crate) fn limits(t: &Tier, level: i32) -> (i32, i32, i32) {
    let s = scale(level);
    ((t.buffer as f32 * s) as i32, (t.intake as f32 * s) as i32, (t.output as f32 * s) as i32)
}

/// EnergyUpgrade.loadAnyFromItem: the Empowered level on the stack, none without the upgrade.
pub(crate) fn upgrade_level(s: &ItemStack) -> Option<i32> {
    crate::darksteel::energy::empowered_level(s).map(|l| l.clamp(0, MAX_LEVEL))
}

fn stack_limits(s: &ItemStack) -> Option<(i32, i32, i32)> {
    Some(limits(tier(sid(s))?, upgrade_level(s)?))
}

pub(crate) fn energy_of(s: &ItemStack) -> i32 {
    let Some((max, _, _)) = stack_limits(s) else { return 0 };
    crate::darksteel::energy::raw_energy(s).clamp(0, max)
}

fn set_energy(s: &mut ItemStack, v: i32) {
    let max = stack_limits(s).map_or(0, |l| l.0);
    let level = upgrade_level(s).unwrap_or(0);
    crate::darksteel::energy::set_raw_energy(s, v.clamp(0, max), level);
}

pub(crate) fn enabled(s: &ItemStack) -> bool {
    custom_data(s).is_some_and(|c| gb(&c, ENABLED))
}

/// NbtValue.ENABLED, and the glint that shows it (hasEffect).
fn set_enabled(s: &mut ItemStack, on: bool) {
    let mut c = custom_data(s).unwrap_or_default();
    sb(&mut c, ENABLED, on);
    set_custom_data(s, c);
    set_component(s, GLINT, on.then_some(Tag::Byte(1)));
}

/// A charger with an upgrade at `level` (EnergyUpgrade.addToItem), full or empty.
pub(crate) fn upgraded(t: &Tier, level: i32, full: bool) -> Option<ItemStack> {
    let mut s = new_stack(t.id, 1)?;
    crate::darksteel::energy::set_empowered(&mut s, Some(level));
    if full {
        let max = limits(t, level).0;
        set_energy(&mut s, max);
    }
    Some(s)
}

// ---- The 1.12 inventory's slot numbers and SlotNeighborHelper

/// A Sunrise player slot (0..36, armour 100..=103 feet to head, off hand -106) as the 1.12 InventoryPlayer index
/// (0..36, armour 36..=39 feet to head, off hand 40).
pub(crate) fn java_slot(slot: i32) -> Option<usize> {
    match slot {
        0..=35 => Some(slot as usize),
        100..=103 => Some((slot - 100 + 36) as usize),
        -106 => Some(40),
        _ => None,
    }
}

pub(crate) fn sunrise_slot(java: usize) -> i32 {
    match java {
        0..=35 => java as i32,
        36..=39 => java as i32 - 36 + 100,
        _ => -106,
    }
}

/// SlotNeighborHelper.getSlotNeighbors: the slots the simple charger reaches from `slot`.
pub(crate) fn neighbours(slot: usize) -> Vec<usize> {
    let i = slot.min(40);
    match i {
        0 => vec![27, 28, 40, 1],
        1..=7 => vec![i + 26, i + 27, i + 28, i - 1, i + 1],
        8 => vec![34, 25, 7],
        9 => vec![36, 10, 18, 19],
        10 | 11 | 15 | 16 => vec![i + 8, i + 9, i + 10, i - 1, i + 1],
        12..=14 => vec![40, i + 8, i + 9, i + 10, i - 1, i + 1],
        17 => vec![16, 25, 26],
        18 => vec![9, 10, 19, 27, 28],
        19..=25 => vec![i + 8, i + 9, i + 10, i - 1, i + 1, i - 10, i - 9, i - 8],
        26 => vec![16, 17, 25, 34, 35],
        27 => vec![18, 19, 28, 40, 0, 1],
        28..=34 => vec![i - 28, i - 27, i - 26, i - 1, i + 1, i - 10, i - 9, i - 8],
        35 => vec![25, 26, 34, 7, 8],
        36 => vec![9, 10, 40, 37],
        37 => vec![36, 38, 40],
        38 => vec![37, 39, 40],
        39 => vec![38, 40],
        _ => vec![36, 37, 38, 39, 12, 13, 14, 0, 27],
    }
}

// ---- Registration and ITEM_ENERGY (EnergyUpgradeCap)

pub(crate) struct InvCharger;

pub(crate) fn register(r: &mut dyn Registrar) {
    for t in TIERS.iter() {
        let k = r.item_key(t.id);
        r.item_part(k, InvCharger);
        r.item_capability(&ITEM_ENERGY, t.id, move |_, place: &ItemPlace| Some(Box::new(InvChargerEnergy(place.clone(), t))));
    }
}

pub(crate) struct InvChargerEnergy(pub ItemPlace, pub &'static Tier);

impl InvChargerEnergy {
    fn read(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        self.0.with_stack(host, |s| s.project()).flatten().filter(|s| sid(s) == self.1.id)
    }

    /// Rewrites the stack with `energy` (an exchange of one, as EnergyUpgradeHolder.writeToItem rewrites its NBT).
    fn write(&self, host: &mut dyn ServerHost, tx: &TransactionContext, s: &ItemStack, energy: i32) -> bool {
        let Some(mut one) = with_count(s, 1) else { return false };
        set_energy(&mut one, energy);
        self.0.exchange(host, tx, &ItemResource::of(&one), 1) == Ok(1)
    }
}

impl EnergyHandler for InvChargerEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |s| energy_of(&s) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).and_then(|s| stack_limits(&s)).map_or(0, |l| l.0 as u32)
    }

    /// EnergyUpgradeHolder.receiveEnergy: min(room, maxInput, offered); nothing without the upgrade.
    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.read(host) else { return Ok(0) };
        let Some((max, intake, _)) = stack_limits(&s) else { return Ok(0) };
        let have = energy_of(&s);
        let k = (amount.min(i32::MAX as u32) as i32).min(intake).min(max - have).max(0);
        Ok(if k > 0 && self.write(host, tx, &s, have + k) { k as u32 } else { 0 })
    }

    /// EnergyUpgradeHolder.extractEnergy: min(stored, maxOutput, asked) (allowExtractEnergy).
    fn extract(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.read(host) else { return Ok(0) };
        let Some((_, _, output)) = stack_limits(&s) else { return Ok(0) };
        let have = energy_of(&s);
        let k = (amount.min(i32::MAX as u32) as i32).min(output).min(have).max(0);
        Ok(if k > 0 && self.write(host, tx, &s, have - k) { k as u32 } else { 0 })
    }
}

// ---- Charging (ItemInventoryCharger.onTick, charge, chargeSingleItem)

fn charge(host: &mut dyn ServerHost, player: u128, slot: i32, t: &Tier) {
    let me = ItemPlace::PlayerSlot { player, slot };
    let Some(stack) = me.with_stack(host, |s| s.project()).flatten() else { return };
    if !enabled(&stack) || upgrade_level(&stack).is_none() || energy_of(&stack) <= 0 {
        return;
    }
    let Some(own) = java_slot(slot) else { return };
    let targets: Vec<usize> = if t.range_limited { neighbours(own) } else { (0..=40).collect() };
    for j in targets {
        let target = ItemPlace::PlayerSlot { player, slot: sunrise_slot(j) };
        if charge_single(host, &me, &target) && me.with_stack(host, |s| s.project()).flatten().is_none_or(|s| energy_of(&s) <= 0) {
            return;
        }
    }
    // Baubles: no 26.3 equivalent (the vanilla inventory has no accessory slots).
}

/// chargeSingleItem: an energy item that isn't a charger and isn't full takes what the charger can give at once.
fn charge_single(host: &mut dyn ServerHost, me: &ItemPlace, target: &ItemPlace) -> bool {
    let Some(st) = target.with_stack(host, |s| s.project()).flatten() else { return false };
    if tier(sid(&st)).is_some() {
        return false;
    }
    let Some(cap) = target.capability(host, &ITEM_ENERGY) else { return false };
    if cap.amount(host) >= cap.capacity(host) {
        return false;
    }
    let Some(mine) = me.capability(host, &ITEM_ENERGY) else { return false };
    let Some(offer) = me.with_stack(host, |s| s.project()).flatten().and_then(|s| Some(energy_of(&s).min(stack_limits(&s)?.2))) else { return false };
    if offer <= 0 {
        return false;
    }
    host.transaction(|host, tx| {
        let added = cap.insert(host, tx, offer as u32).unwrap_or(0);
        if added == 0 {
            return Ok(false);
        }
        if mine.extract(host, tx, added).unwrap_or(0) != added {
            return Err(());
        }
        Ok(true)
    })
    .unwrap_or(false)
}

#[mod_api::sunrise_part]
impl ItemPart for InvCharger {
    /// onTick: every 20 server ticks, each charger the player carries charges.
    fn inventory_tick(&self, host: &mut dyn ServerHost, event: &mut InventoryTickEvent<'_>) {
        ensure_ids(&*host);
        let &ItemPlace::PlayerSlot { player, slot } = event.place else { return };
        let Some(t) = tier(key_id(event.item)) else { return };
        let Some(level) = host.player(player).and_then(|p| p.entity().level(&*host)) else { return };
        // getServerTickCount() % 20: the level's game time keeps the same beat.
        if level.game_time(&*host).unwrap_or(1) % PERIOD != 0 {
            return;
        }
        charge(host, player, slot, t);
    }

    /// onItemRightClick: sneaking opens the upgrade screen; otherwise a charger with an upgrade turns on or off.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let sneak = h.local_player().is_some_and(|p| sneaking(&*h, p));
                (sneak || upgrade_level(event.stack).is_some()).then_some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                ensure_ids(&*h);
                let p = h.player(event.player)?;
                if sneaking(&*h, p) {
                    // openUpgradeGui: the Dark Steel upgrade screen on this hand's tab.
                    crate::darksteel::screen::open(h, p, Some(event.hand));
                    return Some(InteractionResult::Success);
                }
                upgrade_level(event.stack)?;
                let mut s = event.stack.clone();
                let on = !enabled(&s);
                set_enabled(&mut s, on);
                let _ = LivingRef::new(p.entity()).set_hand_item(h, event.hand, Some(s));
                let key = if on { "enderio.tooltip.inventory_charger.enabled" } else { "enderio.tooltip.inventory_charger.disabled" };
                let _ = p.action_bar(h, Text::translate(key, Vec::new()));
                Some(InteractionResult::Success)
            }
        }
    }

    /// PowerBarOverlayRenderHelper: the energy bar (Java's is vertical; the vanilla bar stands in).
    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        let Some((max, _, _)) = stack_limits(event.stack) else { return };
        if max <= 0 {
            return;
        }
        let e = energy_of(event.stack);
        let f = (e as f32 / max as f32).clamp(0.0, 1.0);
        let r = ((1.0 - f) * 255.0) as u32;
        let g = (f * 255.0) as u32;
        *event.bar = Some((((13.0 * f64::from(e) / f64::from(max)).round() as i32).clamp(0, 13), 0xFF00_0000 | (r << 16) | (g << 8)));
    }
}

/// addCommonEntries / addDetailedEntries: "No Empowered Upgrade installed!", or the upgrade and the stored energy.
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    let Some(t) = tier(sid(stack)) else { return };
    match upgrade_level(stack) {
        None => {
            let line = lang(host, "enderio.tooltip.inventory_charger.need_upgrade", "§4No Empowered Upgrade installed!");
            lines.push((legacy_text(&line), u32::MAX));
        }
        Some(level) => {
            let (key, english) = UPGRADE_NAMES[level as usize];
            lines.push((legacy_text(&format!("§3{}", lang(host, key, english))), u32::MAX));
            let max = limits(t, level).0;
            let line = format!("{} / {}", crate::machine::commas(i64::from(energy_of(stack))), crate::machine::lang_power(host, i64::from(max)));
            lines.push((Text::literal(&line), u32::MAX));
        }
    }
}

/// getSubItems: each charger plain, with Empowered I, and with Empowered IV full, in Ender IO's items tab.
pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "enderio:items" {
        return;
    }
    ensure_ids(host);
    for t in TIERS.iter() {
        let Some(plain) = new_stack(t.id, 1) else { continue };
        let mut anchor = plain;
        for (level, full) in [(0, false), (3, true)] {
            let Some(s) = upgraded(t, level, full) else { continue };
            if event.output.insert(CreativeTabPlacement::After(anchor.clone()), s.clone(), CreativeTabVisibility::Both).is_ok() {
                anchor = s;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacitor_values_by_level() {
        let simple = tier("enderio:simple_inventory_charger").unwrap();
        // Empowered I: the base values; IV: five times.
        assert_eq!(limits(simple, 0), (100_000, 200, 50));
        assert_eq!(limits(simple, 1), (150_000, 300, 75));
        assert_eq!(limits(simple, 2), (250_000, 500, 125));
        assert_eq!(limits(simple, 3), (500_000, 1_000, 250));
        let vibrant = tier("enderio:vibrant_inventory_charger").unwrap();
        assert_eq!(limits(vibrant, 3), (125_000_000, 125_000, 25_000));
        // Past the scaler's last key it stays at the last one.
        assert_eq!(scale(4), 5.0);
        assert_eq!(scale(-1), 0.0);
    }

    #[test]
    fn slot_numbers_round_trip() {
        for s in (0..36).chain(100..104).chain([-106]) {
            let j = java_slot(s).unwrap();
            assert_eq!(sunrise_slot(j), s);
        }
        assert_eq!(java_slot(100), Some(36));
        assert_eq!(java_slot(-106), Some(40));
        assert_eq!(java_slot(50), None);
    }

    #[test]
    fn neighbour_map_matches_java() {
        assert_eq!(neighbours(0), vec![27, 28, 40, 1]);
        assert_eq!(neighbours(4), vec![30, 31, 32, 3, 5]);
        assert_eq!(neighbours(13), vec![40, 21, 22, 23, 12, 14]);
        assert_eq!(neighbours(22), vec![30, 31, 32, 21, 23, 12, 13, 14]);
        assert_eq!(neighbours(30), vec![2, 3, 4, 29, 31, 20, 21, 22]);
        assert_eq!(neighbours(40), vec![36, 37, 38, 39, 12, 13, 14, 0, 27]);
        // Every neighbour is a real slot and never the charger's own.
        for i in 0..=40 {
            for n in neighbours(i) {
                assert!(n <= 40 && n != i, "{i} -> {n}");
            }
        }
    }
}
