//! Dark Steel and End Steel (base/item/darksteel, base/handler/darksteel, base/item/darksteel/upgrade,
//! machines/darksteel/upgrade/solar): the gear, its Empowered energy, the ~40 upgrades, their keys and states.
//!
//! - `energy`: the Empowered framework and the upgrade data on a stack (one model with the inventory chargers and the
//!   travel staff).
//! - this file: the items (IDarkSteelItem's answers), the upgrades (UpgradeRegistry, each upgrade's rules), the
//!   upgrade items (ItemUpgrades), the per-player upgrade states (StateController) and their keys (KeyTracker's
//!   Dark Steel keys), the payloads.
//! - `armor`: the armour (ItemDarkSteelArmor) and the armour upgrades' effects (DarkSteelController, the upgrades'
//!   onPlayerTick, SpeedController, PaddingHandler, SoundDetector, SolarUpgrade).
//! - `tools`: the sword, pickaxe, axe, shears, crook, backhoe, treetap, bow and shield, and the tool upgrades
//!   (explosive, direct, spoon, fork).
//! - `screen`: the upgrade screen (DSU) with its anvil tab, and the Dark Steel anvils.
//! - `storage`: the armour inventory (the inventory upgrade).
//!
//! Server-authoritative: a key press is a payload the server checks (the upgrade worn) before a state changes; the
//! client only predicts its own movement (glider, multi-jump) as Java's client did, and the server takes the energy.

pub(crate) mod armor;
pub(crate) mod energy;
pub(crate) mod loot;
pub(crate) mod screen;
pub(crate) mod storage;
pub(crate) mod tools;

use crate::util::*;
use energy::{DS_KEYS, Holder};
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub(crate) const CHANNEL: &str = "enderio:darksteel";
pub(crate) const DS_INGOT: &str = "enderio:dark_steel_ingot";
pub(crate) const ES_INGOT: &str = "enderio:end_steel_ingot";

// ---- The items (IDarkSteelItem)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Helmet,
    Chestplate,
    Leggings,
    Boots,
    Sword,
    Pickaxe,
    Axe,
    Shears,
    Crook,
    Hand,
    Treetap,
    Bow,
    Shield,
    /// The inventory chargers (ItemInventoryCharger: off hand, EquipmentData.DARK_STEEL).
    Charger,
    /// The Staff of Traveling (ItemTravelStaff: main hand, EquipmentData.IRON).
    Staff,
}

pub(crate) struct DsItem {
    pub id: &'static str,
    pub kind: Kind,
    /// EquipmentData's tier: Dark Steel 1, End Steel 2.
    pub tier: i32,
    /// getIngotsRequiredForFullRepair.
    pub ingots: i32,
    /// isItemForRepair's ingot (the bows: nutritious stick / infinity rod, getBowRepairIngotOredict).
    pub repair: &'static str,
}

const fn ds(id: &'static str, kind: Kind, tier: i32, ingots: i32, repair: &'static str) -> DsItem {
    DsItem { id, kind, tier, ingots, repair }
}

pub(crate) const DS_ITEMS: [DsItem; 22] = [
    ds("enderio:dark_steel_helmet", Kind::Helmet, 1, 5, DS_INGOT),
    ds("enderio:dark_steel_chestplate", Kind::Chestplate, 1, 8, DS_INGOT),
    ds("enderio:dark_steel_leggings", Kind::Leggings, 1, 7, DS_INGOT),
    ds("enderio:dark_steel_boots", Kind::Boots, 1, 4, DS_INGOT),
    ds("enderio:dark_steel_sword", Kind::Sword, 1, 3, DS_INGOT),
    ds("enderio:dark_steel_pickaxe", Kind::Pickaxe, 1, 3, DS_INGOT),
    ds("enderio:dark_steel_axe", Kind::Axe, 1, 3, DS_INGOT),
    ds("enderio:dark_steel_shears", Kind::Shears, 1, 2, DS_INGOT),
    ds("enderio:dark_steel_crook", Kind::Crook, 1, 2, DS_INGOT),
    ds("enderio:dark_steel_backhoe", Kind::Hand, 1, 6, DS_INGOT),
    ds("enderio:dark_steel_treetap", Kind::Treetap, 1, 3, DS_INGOT),
    ds("enderio:dark_steel_bow", Kind::Bow, 1, 2, "enderio:nutritious_stick"),
    ds("enderio:dark_steel_shield", Kind::Shield, 1, 6, DS_INGOT),
    ds("enderio:end_steel_helmet", Kind::Helmet, 2, 5, ES_INGOT),
    ds("enderio:end_steel_chestplate", Kind::Chestplate, 2, 8, ES_INGOT),
    ds("enderio:end_steel_leggings", Kind::Leggings, 2, 7, ES_INGOT),
    ds("enderio:end_steel_boots", Kind::Boots, 2, 4, ES_INGOT),
    ds("enderio:end_steel_sword", Kind::Sword, 2, 3, ES_INGOT),
    ds("enderio:end_steel_pickaxe", Kind::Pickaxe, 2, 3, ES_INGOT),
    // ItemDarkSteelAxe.isItemForRepair names the Dark Steel ingot for both axes.
    ds("enderio:end_steel_axe", Kind::Axe, 2, 3, DS_INGOT),
    ds("enderio:end_steel_bow", Kind::Bow, 2, 2, "enderio:infinity_rod"),
    ds("enderio:end_steel_shield", Kind::Shield, 2, 6, ES_INGOT),
];

pub(crate) fn item(id: &str) -> Option<&'static DsItem> {
    DS_ITEMS.iter().find(|i| i.id == id)
}

pub(crate) fn item_of(s: &ItemStack) -> Option<&'static DsItem> {
    item(sid(s))
}

/// The other IDarkSteelItems: what takes upgrades without being Dark Steel gear (their energy is their own module's).
pub(crate) const OTHER_ITEMS: [DsItem; 5] = [
    ds("enderio:simple_inventory_charger", Kind::Charger, 1, 0, ""),
    ds("enderio:basic_inventory_charger", Kind::Charger, 1, 0, ""),
    ds("enderio:inventory_charger", Kind::Charger, 1, 0, ""),
    ds("enderio:vibrant_inventory_charger", Kind::Charger, 1, 0, ""),
    ds("enderio:staff_of_travelling", Kind::Staff, 0, 0, ""),
];

/// Any IDarkSteelItem: the gear, the inventory chargers, the staff (what the upgrade screen edits).
pub(crate) fn upgradeable(s: &ItemStack) -> Option<&'static DsItem> {
    item_of(s).or_else(|| OTHER_ITEMS.iter().find(|i| i.id == sid(s)))
}

impl DsItem {
    /// isForSlot.
    pub(crate) fn slot(&self) -> Option<EquipmentSlot> {
        match self.kind {
            Kind::Helmet => Some(EquipmentSlot::Head),
            Kind::Chestplate => Some(EquipmentSlot::Chest),
            Kind::Leggings => Some(EquipmentSlot::Legs),
            Kind::Boots => Some(EquipmentSlot::Feet),
            Kind::Shield | Kind::Charger => Some(EquipmentSlot::OffHand),
            Kind::Hand => None,
            _ => Some(EquipmentSlot::MainHand),
        }
    }
    pub(crate) fn is_armor(&self) -> bool {
        matches!(self.kind, Kind::Helmet | Kind::Chestplate | Kind::Leggings | Kind::Boots)
    }
    /// isWeapon: a sword or an axe.
    pub(crate) fn is_weapon(&self) -> bool {
        matches!(self.kind, Kind::Sword | Kind::Axe)
    }
    pub(crate) fn is_pickaxe(&self) -> bool {
        self.kind == Kind::Pickaxe
    }
    pub(crate) fn is_axe(&self) -> bool {
        self.kind == Kind::Axe
    }
    /// isBlockBreakingTool: the pickaxe and axe, and the crook and shears (their own override).
    pub(crate) fn is_block_breaking(&self) -> bool {
        matches!(self.kind, Kind::Pickaxe | Kind::Axe | Kind::Crook | Kind::Shears)
    }
    /// getMaxEmpoweredLevel: Empowered IV for Dark Steel, V from End Steel on.
    pub(crate) fn max_level(&self) -> i32 {
        if self.tier >= 2 { 4 } else { 3 }
    }
    /// hasUpgradeCallbacks.
    pub(crate) fn callbacks(&self, u: U) -> bool {
        match self.kind {
            Kind::Helmet | Kind::Chestplate | Kind::Leggings | Kind::Boots => u == U::Elytra,
            Kind::Sword => u == U::Travel,
            Kind::Pickaxe => matches!(u, U::Tnt | U::Spoon | U::Travel),
            Kind::Axe | Kind::Crook => u == U::Hoe,
            _ => false,
        }
    }
    /// getMaxDamage: the armour's material (maxDamageFactor 35 / 50 times 13, 15, 16, 11), the tools' maxUses 2000,
    /// the bow's 300, the shears' 238 x 5, the backhoe's 6000, the shield's 36 x maxDamageFactor.
    pub(crate) fn max_damage(&self) -> i32 {
        let factor = if self.tier >= 2 { 50 } else { 35 };
        match self.kind {
            Kind::Boots => 13 * factor,
            Kind::Leggings => 15 * factor,
            Kind::Chestplate => 16 * factor,
            Kind::Helmet => 11 * factor,
            Kind::Bow => 300,
            Kind::Shears => 238 * 5,
            Kind::Hand => 6000,
            Kind::Shield => 36 * factor,
            _ => 2000,
        }
    }
    /// AnvilUpgrade.INoAnvilUpgrade: the shields.
    pub(crate) fn no_anvil(&self) -> bool {
        self.kind == Kind::Shield
    }
}

/// The Empowered holder of a Dark Steel stack (EnergyUpgradeManager.loadFromItem).
pub(crate) fn holder(s: &ItemStack) -> Option<Holder> {
    let it = item_of(s)?;
    energy::holder_with(s, &DS_KEYS, None, it.max_level())
}

pub(crate) fn energy_of(s: &ItemStack) -> i32 {
    holder(s).map_or(0, |h| h.energy)
}

/// The stack's energy set (clamped to its capacity); nothing without an Empowered upgrade.
pub(crate) fn set_energy(s: &mut ItemStack, v: i32) {
    if let Some(mut h) = holder(s) {
        h.energy = v.clamp(0, h.capacity);
        energy::write(s, &h);
    }
}

/// IItemOfTravel.isActive (ItemDarkSteelSword / ItemDarkSteelPickaxe.isTravelUpgradeActive): sneaking with the travel
/// upgrade on.
pub(crate) fn travel_active(host: &dyn Host, p: PlayerRef, s: &ItemStack) -> bool {
    item_of(s).is_some() && has_kind(s, U::Travel) && sneaking(host, p)
}

fn holder_for_cap(s: &ItemStack) -> Option<(Holder, bool)> {
    holder(s).map(|h| (h, false))
}

// ---- The upgrades (UpgradeRegistry, AbstractUpgrade and its subclasses)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum U {
    Energy,
    Speed,
    Jump,
    StepAssist,
    NightVision,
    Padding,
    Swim,
    Glider,
    Elytra,
    Travel,
    Direct,
    Spoon,
    Hoe,
    Anvil,
    Tnt,
    Carpet,
    Depth,
    Sound,
    Inv,
    Solar,
}

#[derive(Clone)]
pub(crate) struct Upgrade {
    /// This port's item for the upgrade (Java: ItemUpgrades with `dsu` naming it).
    pub item: &'static str,
    pub kind: U,
    /// The NBT id under `enderio.darksteel.upgrade.` (and the state key).
    pub id: &'static str,
    pub variant: i32,
    /// getUnlocalizedName (`.name` is its display name).
    pub unloc: &'static str,
    /// getLevelCost: DarkSteelConfig's / SolarConfig's upgradeCost.
    pub cost: i32,
}

const fn up(item: &'static str, kind: U, id: &'static str, variant: i32, unloc: &'static str, cost: i32) -> Upgrade {
    Upgrade { item, kind, id, variant, unloc, cost }
}

/// Every upgrade, in UpgradeRegistry's order (sorted by `id + variant`).
pub(crate) const UPGRADES: [Upgrade; 39] = [
    up("enderio:dark_steel_upgrade_anvil_1", U::Anvil, "anvil", 0, "enderio.darksteel.upgrade.anvil.0", 1),
    up("enderio:dark_steel_upgrade_anvil_2", U::Anvil, "anvil", 1, "enderio.darksteel.upgrade.anvil.1", 2),
    up("enderio:dark_steel_upgrade_anvil_3", U::Anvil, "anvil", 2, "enderio.darksteel.upgrade.anvil.2", 4),
    up("enderio:dark_steel_upgrade_explosive_carpet", U::Carpet, "carpet", 0, "enderio.darksteel.upgrade.carpet", 8),
    up("enderio:dark_steel_upgrade_explosive_depth", U::Depth, "depth", 0, "enderio.darksteel.upgrade.depth", 8),
    up("enderio:dark_steel_upgrade_direct", U::Direct, "direct", 0, "enderio.darksteel.upgrade.direct", 8),
    up("enderio:dark_steel_upgrade_elytra", U::Elytra, "elytra", 0, "enderio.darksteel.upgrade.elytra", 10),
    up("enderio:dark_steel_upgrade_empowered_1", U::Energy, "energyUpgrade", 0, "enderio.darksteel.upgrade.empowered_one", 4),
    up("enderio:dark_steel_upgrade_empowered_2", U::Energy, "energyUpgrade", 1, "enderio.darksteel.upgrade.empowered_two", 8),
    up("enderio:dark_steel_upgrade_empowered_3", U::Energy, "energyUpgrade", 2, "enderio.darksteel.upgrade.empowered_three", 12),
    up("enderio:dark_steel_upgrade_empowered_4", U::Energy, "energyUpgrade", 3, "enderio.darksteel.upgrade.empowered_four", 16),
    up("enderio:dark_steel_upgrade_empowered_5", U::Energy, "energyUpgrade", 4, "enderio.darksteel.upgrade.empowered_five", 20),
    up("enderio:dark_steel_upgrade_glider", U::Glider, "glide", 0, "enderio.darksteel.upgrade.glider", 4),
    up("enderio:dark_steel_upgrade_hoe", U::Hoe, "hoe", 0, "enderio.darksteel.upgrade.hoe", 4),
    up("enderio:dark_steel_upgrade_inventory_1", U::Inv, "inv", 0, "enderio.darksteel.upgrade.inv.0", 12),
    up("enderio:dark_steel_upgrade_inventory_2", U::Inv, "inv", 1, "enderio.darksteel.upgrade.inv.1", 20),
    up("enderio:dark_steel_upgrade_inventory_3", U::Inv, "inv", 2, "enderio.darksteel.upgrade.inv.2", 32),
    up("enderio:dark_steel_upgrade_jump_1", U::Jump, "jumpBoost", 1, "enderio.darksteel.upgrade.jump_one", 4),
    up("enderio:dark_steel_upgrade_jump_2", U::Jump, "jumpBoost", 2, "enderio.darksteel.upgrade.jump_two", 6),
    up("enderio:dark_steel_upgrade_jump_3", U::Jump, "jumpBoost", 3, "enderio.darksteel.upgrade.jump_three", 8),
    up("enderio:dark_steel_upgrade_night_vision", U::NightVision, "nightVision", 0, "enderio.darksteel.upgrade.nightVision", 4),
    up("enderio:dark_steel_upgrade_padding", U::Padding, "padding", 0, "enderio.darksteel.upgrade.padding", 4),
    up("enderio:dark_steel_upgrade_solar_1", U::Solar, "solar", 0, "enderio.darksteel.upgrade.solar_0", 4),
    up("enderio:dark_steel_upgrade_solar_2", U::Solar, "solar", 1, "enderio.darksteel.upgrade.solar_1", 8),
    up("enderio:dark_steel_upgrade_solar_3", U::Solar, "solar", 2, "enderio.darksteel.upgrade.solar_2", 16),
    up("enderio:dark_steel_upgrade_solar_4", U::Solar, "solar", 3, "enderio.darksteel.upgrade.solar_3", 24),
    up("enderio:dark_steel_upgrade_sound_detector", U::Sound, "soundDetector", 0, "enderio.darksteel.upgrade.sound", 4),
    up("enderio:dark_steel_upgrade_speed_1", U::Speed, "speedBoost", 1, "enderio.darksteel.upgrade.speed_one", 4),
    up("enderio:dark_steel_upgrade_speed_2", U::Speed, "speedBoost", 2, "enderio.darksteel.upgrade.speed_two", 6),
    up("enderio:dark_steel_upgrade_speed_3", U::Speed, "speedBoost", 3, "enderio.darksteel.upgrade.speed_three", 8),
    up("enderio:dark_steel_upgrade_spoon", U::Spoon, "spoon", 0, "enderio.darksteel.upgrade.spoon", 4),
    up("enderio:dark_steel_upgrade_step_assist", U::StepAssist, "step_assist", 0, "enderio.darksteel.upgrade.step_assist", 2),
    up("enderio:dark_steel_upgrade_swim", U::Swim, "swim", 0, "enderio.darksteel.upgrade.swim", 4),
    up("enderio:dark_steel_upgrade_explosive_1", U::Tnt, "tnt", 0, "enderio.darksteel.upgrade.tnt.0", 8),
    up("enderio:dark_steel_upgrade_explosive_2", U::Tnt, "tnt", 1, "enderio.darksteel.upgrade.tnt.1", 12),
    up("enderio:dark_steel_upgrade_explosive_3", U::Tnt, "tnt", 2, "enderio.darksteel.upgrade.tnt.2", 18),
    up("enderio:dark_steel_upgrade_explosive_4", U::Tnt, "tnt", 3, "enderio.darksteel.upgrade.tnt.3", 26),
    up("enderio:dark_steel_upgrade_explosive_5", U::Tnt, "tnt", 4, "enderio.darksteel.upgrade.tnt.4", 36),
    up("enderio:dark_steel_upgrade_travel", U::Travel, "travel", 0, "enderio.darksteel.upgrade.travel", 16),
];

/// The registered upgrades (the Thaumcraft, Forestry and The One Probe ones have no 26.3 equivalent: GAPS 1.16).
pub(crate) fn upgrades() -> &'static [Upgrade] {
    // DarkSteelConfig.disabledUpgrades: registry ids (`enderio:energyUpgrade1`, `enderiomachines:solar2`; a bare id
    // is `minecraft:`'s, as Java's ResourceLocation) taken out of the list. Kept per value of the setting.
    static CACHE: std::sync::Mutex<Option<(String, &'static [Upgrade])>> = std::sync::Mutex::new(None);
    let text = crate::config::text(crate::config::k::UPGRADES_DISABLED);
    if text.trim().is_empty() {
        return &UPGRADES;
    }
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, list)) = c.as_ref()
        && *t == text
    {
        return list;
    }
    let off: Vec<String> = text
        .split([',', ';'])
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .map(|s| if s.contains(':') { s } else { format!("minecraft:{s}") })
        .collect();
    let list: &'static [Upgrade] = Vec::leak(UPGRADES.iter().filter(|u| !off.contains(&u.registry_name())).cloned().collect());
    *c = Some((text, list));
    list
}

pub(crate) fn upgrade_by_item(id: &str) -> Option<&'static Upgrade> {
    upgrades().iter().find(|u| u.item == id)
}

pub(crate) fn find(kind: U, variant: i32) -> Option<&'static Upgrade> {
    upgrades().iter().find(|u| u.kind == kind && u.variant == variant)
}

impl Upgrade {
    /// AbstractUpgrade's registry name: `<domain>:<id><variant, when not 0>`, lower case (ResourceLocation).
    fn registry_name(&self) -> String {
        let domain = if self.kind == U::Solar { "enderiomachines" } else { "enderio" };
        let v = if self.variant != 0 { self.variant.to_string() } else { String::new() };
        format!("{domain}:{}{v}", self.id).to_ascii_lowercase()
    }
    /// getLevelCost: the config's upgradeCost for this upgrade (DarkSteelConfig, SolarConfig), read at each use; the
    /// `cost` field is Java's default. An upgrade with no key of its own (explosive depth) keeps the default.
    pub(crate) fn level_cost(&self) -> i32 {
        use crate::config::k;
        let v = self.variant.max(0) as usize;
        let key = match self.kind {
            U::Anvil => [k::ANVIL_UPGRADE_COST1, k::ANVIL_UPGRADE_COST2, k::ANVIL_UPGRADE_COST3].get(v).copied(),
            U::Carpet | U::Depth => Some(k::CARPET_UPGRADE_COST),
            U::Direct => Some(k::DIRECT_UPGRADE_COST),
            U::Elytra => Some(k::ELYTRA_UPGRADE_COST),
            U::Energy => {
                [k::EMPOWERED_UPGRADE_COST1, k::EMPOWERED_UPGRADE_COST2, k::EMPOWERED_UPGRADE_COST3, k::EMPOWERED_UPGRADE_COST4, k::EMPOWERED_UPGRADE_COST5].get(v).copied()
            }
            U::Glider => Some(k::GLIDER_UPGRADE_COST),
            U::Hoe => Some(k::HOE_DARK_STEEL_HOE_COST),
            U::Inv => [k::INVENTORY_UPGRADE_COST1, k::INVENTORY_UPGRADE_COST2, k::INVENTORY_UPGRADE_COST3].get(v).copied(),
            // Jump and speed variants count from 1.
            U::Jump => [k::JUMP_UPGRADE_COST1, k::JUMP_UPGRADE_COST2, k::JUMP_UPGRADE_COST3].get(v.wrapping_sub(1)).copied(),
            U::NightVision => Some(k::NIGHT_VISION_UPGRADE_COST),
            U::Padding => Some(k::PADDING_UPGRADE_COST),
            U::Solar => [k::SOLAR_DARK_STEEL_SOLAR0_COST, k::SOLAR_DARK_STEEL_SOLAR1_COST, k::SOLAR_DARK_STEEL_SOLAR2_COST, k::SOLAR_DARK_STEEL_SOLAR3_COST].get(v).copied(),
            U::Sound => Some(k::SOUND_LOCATOR_UPGRADE_COST),
            U::Speed => [k::SPEED_UPGRADE_COST1, k::SPEED_UPGRADE_COST2, k::SPEED_UPGRADE_COST3].get(v.wrapping_sub(1)).copied(),
            U::Spoon => Some(k::SPOON_UPGRADE_COST),
            U::StepAssist => Some(k::STEP_ASSIST_UPGRADE_COST),
            U::Swim => Some(k::SWIM_UPGRADE_COST),
            U::Tnt => [k::EXPLOSIVE_UPGRADE_COST1, k::EXPLOSIVE_UPGRADE_COST2, k::EXPLOSIVE_UPGRADE_COST3, k::EXPLOSIVE_UPGRADE_COST4, k::EXPLOSIVE_UPGRADE_COST5].get(v).copied(),
            U::Travel => Some(k::TRAVEL_UPGRADE_COST),
            _ => None,
        };
        key.map_or(self.cost, crate::config::i32)
    }
    /// The state key (getKeybindingID: `enderio.darksteel.upgrade.<id>`).
    pub(crate) fn state_key(&self) -> String {
        format!("{}{}", energy::PREFIX, self.id)
    }
    /// keybindingDefault: speed, jump, step assist and the explosive start on.
    pub(crate) fn default_active(&self) -> bool {
        matches!(self.kind, U::Speed | U::Jump | U::StepAssist | U::Tnt)
    }
    pub(crate) fn name_key(&self) -> String {
        format!("{}.name", self.unloc)
    }
    /// hasUpgrade: this exact variant is on the stack.
    pub(crate) fn on(&self, root: &Compound) -> bool {
        if self.kind == U::Energy {
            return energy::empowered_in(root) == Some(self.variant);
        }
        energy::variant_in(root, self.id) == Some(self.variant)
    }
    /// The lowest variant (getMinVariant: speed and jump count from 1).
    fn min_variant(&self) -> i32 {
        if matches!(self.kind, U::Speed | U::Jump) { 1 } else { 0 }
    }
    /// addToItem.
    pub(crate) fn add(&self, s: &mut ItemStack) {
        let mut root = custom_data(s).unwrap_or_default();
        energy::set_variant_in(&mut root, self.id, Some(self.variant));
        set_custom_data(s, root);
        armor::upgrade_components(s);
        tools::upgrade_components(s);
    }
    /// removeFromItem: one variant down, or gone at the lowest.
    pub(crate) fn remove(&self, s: &mut ItemStack) {
        let mut root = custom_data(s).unwrap_or_default();
        let next = (self.variant > self.min_variant()).then_some(self.variant - 1);
        energy::set_variant_in(&mut root, self.id, next);
        set_custom_data(s, root);
        armor::upgrade_components(s);
        tools::upgrade_components(s);
    }
}

/// A rule's answer (IRule.CheckResult): a pass, a silent fail, or a fail with its reason (a translation key and
/// its argument's key).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Pass,
    Silent,
    Reason(&'static str, Option<String>),
}

fn any_of(root: &Compound, kind: U) -> bool {
    upgrades().iter().any(|u| u.kind == kind && u.on(root))
}

/// Rules.withLevels(variant, list): the first needs none of the list on; a later one needs the one below.
fn with_levels(root: &Compound, u: &Upgrade, below_first: Option<i32>) -> Check {
    let first = below_first.unwrap_or(0);
    if u.variant == first {
        if upgrades().iter().any(|o| o.kind == u.kind && o.on(root)) { Check::Silent } else { Check::Pass }
    } else {
        prerequisite(root, find(u.kind, u.variant - 1))
    }
}

fn prerequisite(root: &Compound, p: Option<&'static Upgrade>) -> Check {
    match p {
        Some(p) if p.on(root) => Check::Pass,
        Some(p) => Check::Reason("enderio.darksteel.upgrades.check.prerequisite.missing", Some(p.name_key())),
        None => Check::Silent,
    }
}

/// EnergyUpgrade.HAS_ANY.
fn has_energy(root: &Compound) -> Check {
    if energy::empowered_in(root).is_some() { Check::Pass } else { Check::Reason("enderio.darksteel.upgrades.check.prerequisite.energy", None) }
}

fn slot_is(it: &DsItem, slot: EquipmentSlot) -> Check {
    if it.slot() == Some(slot) { Check::Pass } else { Check::Silent }
}

fn yes(b: bool) -> Check {
    if b { Check::Pass } else { Check::Silent }
}

/// getRules, each in order; the first that fails is the answer.
pub(crate) fn rules(u: &Upgrade, root: &Compound, it: &DsItem) -> Vec<Check> {
    match u.kind {
        U::Energy => vec![
            with_levels(root, u, None),
            yes(it.max_level() >= u.variant),
        ],
        U::Speed => vec![slot_is(it, EquipmentSlot::Legs), has_energy(root), with_levels(root, u, Some(1))],
        U::Jump => vec![slot_is(it, EquipmentSlot::Feet), has_energy(root), with_levels(root, u, Some(1))],
        U::StepAssist => vec![
            slot_is(it, EquipmentSlot::Feet),
            has_energy(root),
            if any_of(root, U::Jump) { Check::Pass } else { prerequisite(root, find(U::Jump, 1)) },
        ],
        U::NightVision | U::Padding | U::Sound => vec![slot_is(it, EquipmentSlot::Head)],
        U::Swim => vec![slot_is(it, EquipmentSlot::Feet)],
        U::Glider => vec![slot_is(it, EquipmentSlot::Chest), yes(!any_of(root, U::Elytra))],
        U::Elytra => vec![slot_is(it, EquipmentSlot::Chest), yes(it.callbacks(U::Elytra)), yes(!any_of(root, U::Glider))],
        U::Travel => vec![slot_is(it, EquipmentSlot::MainHand), yes(it.callbacks(U::Travel)), has_energy(root)],
        U::Direct => vec![
            slot_is(it, EquipmentSlot::MainHand),
            yes(it.is_block_breaking() || it.is_weapon()),
            has_energy(root),
        ],
        U::Spoon => vec![yes(it.callbacks(U::Spoon)), yes(it.is_pickaxe()), has_energy(root)],
        U::Hoe => vec![yes(it.callbacks(U::Hoe)), has_energy(root)],
        U::Anvil => vec![with_levels(root, u, None), yes(!it.no_anvil())],
        U::Tnt => vec![yes(it.callbacks(U::Tnt)), yes(it.is_pickaxe()), has_energy(root), with_levels(root, u, None)],
        U::Carpet | U::Depth => vec![
            if any_of(root, U::Tnt) { Check::Pass } else { prerequisite(root, find(U::Tnt, 0)) },
            yes(it.callbacks(U::Tnt)),
            yes(it.is_pickaxe()),
            has_energy(root),
        ],
        U::Inv => vec![yes(it.is_armor()), has_energy(root), with_levels(root, u, None)],
        U::Solar => vec![slot_is(it, EquipmentSlot::Head), has_energy(root), with_levels(root, u, None)],
    }
}

/// canAddToItem: not on yet and every rule passes. The first failing rule's answer otherwise.
pub(crate) fn can_add(u: &Upgrade, s: &ItemStack) -> Check {
    let Some(it) = upgradeable(s) else { return Check::Silent };
    let root = custom_data(s).unwrap_or_default();
    if u.on(&root) {
        return Check::Silent;
    }
    rules(u, &root, it).into_iter().find(|c| *c != Check::Pass).unwrap_or(Check::Pass)
}

/// canOtherBeRemoved, asked of every upgrade on the stack: the lowest Empowered upgrade stays while an upgrade that
/// needs energy is on; the first jump while step assist is; the first explosive while carpet or depth is.
pub(crate) fn can_remove(u: &Upgrade, s: &ItemStack) -> bool {
    let root = custom_data(s).unwrap_or_default();
    if !u.on(&root) {
        return false;
    }
    upgrades().iter().filter(|o| o.on(&root)).all(|o| match o.kind {
        U::Speed | U::Jump | U::StepAssist | U::Travel | U::Direct | U::Spoon | U::Hoe | U::Tnt | U::Inv | U::Solar
            if u.kind == U::Energy && u.variant == 0 =>
        {
            false
        }
        U::StepAssist if u.kind == U::Jump && u.variant == 1 => false,
        U::Carpet | U::Depth if u.kind == U::Tnt && u.variant == 0 => false,
        _ => true,
    })
}

/// The upgrades on a stack (each kind's highest variant, as it is the one there).
pub(crate) fn installed(s: &ItemStack) -> Vec<&'static Upgrade> {
    let root = custom_data(s).unwrap_or_default();
    upgrades().iter().filter(|u| u.on(&root)).collect()
}

pub(crate) fn has_kind(s: &ItemStack, kind: U) -> bool {
    custom_data(s).is_some_and(|r| any_of(&r, kind))
}

/// The installed variant of a multi-level upgrade (loadAnyFromItem), None without one.
pub(crate) fn level_of(s: &ItemStack, kind: U) -> Option<i32> {
    let root = custom_data(s)?;
    upgrades().iter().filter(|u| u.kind == kind && u.on(&root)).map(|u| u.variant).max()
}

// ---- The upgrade items (ItemUpgrades)

const ENABLED: &str = "enabled";
const GLINT: &str = "minecraft:enchantment_glint_override";
pub(crate) const BLANK: &str = "enderio:dark_steel_upgrade_blank";

/// isEnabled: activated with XP levels (NbtValue.ENABLED).
pub(crate) fn upgrade_enabled(s: &ItemStack) -> bool {
    custom_data(s).is_some_and(|c| gb(&c, ENABLED))
}

/// setEnabled, with the glint that shows it (hasEffect).
pub(crate) fn set_upgrade_enabled(s: &mut ItemStack, on: bool) {
    let mut c = custom_data(s).unwrap_or_default();
    sb(&mut c, ENABLED, on);
    set_custom_data(s, c);
    set_component(s, GLINT, on.then_some(Tag::Byte(1)));
}

/// UpgradeRegistry.getUpgradeFromItem: one enabled upgrade item.
pub(crate) fn upgrade_from_item(s: &ItemStack) -> Option<&'static Upgrade> {
    (s.count() == 1 && upgrade_enabled(s)).then(|| upgrade_by_item(sid(s))).flatten()
}

pub(crate) fn upgrade_item(u: &Upgrade, enabled: bool) -> Option<ItemStack> {
    let mut s = new_stack(u.item, 1)?;
    if enabled {
        set_upgrade_enabled(&mut s, true);
    }
    Some(s)
}

pub(crate) struct UpgradeItem;

#[mod_api::sunrise_part]
impl ItemPart for UpgradeItem {
    /// onItemRightClick: sneaking opens the upgrade screen; otherwise a disabled upgrade (alone in its stack) is
    /// activated for its level cost.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let sneak = h.local_player().is_some_and(|p| sneaking(&*h, p));
                if sneak {
                    return Some(InteractionResult::Success);
                }
                let u = upgrade_by_item(sid(event.stack))?;
                (!upgrade_enabled(event.stack) && event.stack.count() == 1).then_some(()).map(|_| {
                    let _ = u;
                    InteractionResult::Success
                })
            }
            HostSide::Server(h) => {
                ensure_ids(&*h);
                let p = h.player(event.player)?;
                if sneaking(&*h, p) {
                    // ModObject.blockDarkSteelAnvil.openGui at (0,-1,0): the upgrade screen, no anvil block.
                    screen::open(h, p, None);
                    return Some(InteractionResult::Success);
                }
                let u = upgrade_by_item(sid(event.stack))?;
                if upgrade_enabled(event.stack) || event.stack.count() != 1 {
                    return None;
                }
                let creative = p.is_creative(&*h).unwrap_or(false);
                let levels = p.experience(&*h).map_or(0, |e| e.level);
                if levels < u.level_cost() && !creative {
                    let _ = p.action_bar(h, Text::translate("enderio.darksteel.upgrades.gui.not_levels", vec![Text::literal(u.level_cost().to_string())]));
                    return Some(InteractionResult::Success);
                }
                if !creative {
                    let _ = p.give_levels(h, -u.level_cost());
                }
                let mut s = event.stack.clone();
                set_upgrade_enabled(&mut s, true);
                let _ = LivingRef::new(p.entity()).set_hand_item(h, event.hand, Some(s));
                let _ = p.action_bar(h, Text::translate("enderio.darksteel.upgrades.gui.activated", Vec::new()));
                Some(InteractionResult::Success)
            }
        }
    }
}

/// addDetailedEntries of an upgrade item: what it does, what it needs, what it fits, and its activation.
pub(crate) fn upgrade_item_tooltip(host: &dyn ClientHost, s: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    let Some(u) = upgrade_by_item(sid(s)) else { return };
    let line = |k: &str, e: &str| lang(host, k, e);
    lines.push((Text::literal(line("enderio.darksteel.upgrades.tooltip.main", "Upgrade for Dark Steel Items")), u32::MAX));
    let item_line = |t: String| format!("{}", line("enderio.darksteel.upgrades.tooltip.lineitem", " * %s").replace("%s", &t));
    for i in 1..=4 {
        let k = format!("{}.tooltip.detailed.line{i}", u.unloc);
        let Some(t) = host.translate(&k) else { break };
        if !t.contains('$') {
            lines.push((legacy_text(&item_line(t)), u32::MAX));
        }
    }
    let deps: Vec<&Upgrade> = match u.kind {
        U::Speed | U::Jump | U::Anvil | U::Tnt | U::Inv | U::Solar | U::Energy if u.variant > u.min_variant() => {
            find(u.kind, u.variant - 1).into_iter().collect()
        }
        U::StepAssist => find(U::Jump, 1).into_iter().collect(),
        U::Carpet | U::Depth => find(U::Tnt, 0).into_iter().collect(),
        _ => Vec::new(),
    };
    if !deps.is_empty() {
        lines.push((Text::literal(line("enderio.darksteel.upgrades.tooltip.dependencies", "Depends on:")), u32::MAX));
        for d in deps {
            lines.push((legacy_text(&item_line(lang(host, &d.name_key(), d.unloc))), u32::MAX));
        }
    }
    lines.push((Text::literal(line("enderio.darksteel.upgrades.tooltip.itemclasses", "Can be applied to:")), u32::MAX));
    for (k, e) in classes(u) {
        lines.push((legacy_text(&item_line(line(k, e))), u32::MAX));
    }
    if !upgrade_enabled(s) {
        let l1 = line("enderio.darksteel.upgrades.tooltip.levels.line1", "%s levels needed to activate this upgrade").replace("%s", &u.level_cost().to_string());
        lines.push((legacy_text(&format!("§d{l1}")), u32::MAX));
        lines.push((Text::literal(line("enderio.darksteel.upgrades.tooltip.levels.line2", "(Activate this upgrade by right-clicking)")), u32::MAX));
    } else {
        lines.push((legacy_text(&format!("§d{}", line("enderio.darksteel.upgrades.tooltip.apply.line1", "Needs to be applied to an item"))), u32::MAX));
        lines.push((Text::literal(line("enderio.darksteel.upgrades.tooltip.apply.line2", "")), u32::MAX));
    }
}

/// The rules' IRule.ItemType tooltips.
fn classes(u: &Upgrade) -> Vec<(&'static str, &'static str)> {
    match u.kind {
        U::Speed => vec![("enderio.darksteel.upgrades.armor.legs", "Dark Steel Leg Armor")],
        U::Jump | U::StepAssist | U::Swim => vec![("enderio.darksteel.upgrades.armor.feet", "Dark Steel Boots")],
        U::NightVision | U::Padding | U::Sound | U::Solar => vec![("enderio.darksteel.upgrades.armor.head", "Dark Steel Helmets")],
        U::Glider | U::Elytra => vec![("enderio.darksteel.upgrades.armor.chest", "Dark Steel Chestplates")],
        U::Travel => vec![
            ("enderio.darksteel.upgrades.weapons.sword", "Dark Steel Swords"),
            ("enderio.darksteel.upgrades.tools.pickaxe", "Dark Steel Pickaxes"),
        ],
        U::Direct => vec![("enderio.darksteel.upgrades.weapons", "Dark Steel Weapons"), ("enderio.darksteel.upgrades.tools", "Dark Steel Tools")],
        U::Spoon | U::Tnt | U::Carpet | U::Depth => vec![("enderio.darksteel.upgrades.tools.pickaxe", "Dark Steel Pickaxes")],
        U::Hoe => vec![("enderio.darksteel.upgrades.tools.axe", "Dark Steel Axes"), ("enderio.darksteel.upgrades.tools.crook", "Dark Steel Crooks")],
        U::Inv => vec![("enderio.darksteel.upgrades.armor", "Dark Steel Armors")],
        U::Energy | U::Anvil => vec![("enderio.darksteel.upgrades.everything", "Any Dark Steel Item")],
    }
}

// ---- Upgrade states (StateController, PacketUpgradeState)

/// The player's saved states (`enderio:flags`, NeoForge's persistent data as Java's entity data).
const FLAGS: &str = "enderio:flags";

/// isActive on the server.
pub(crate) fn active(host: &dyn Host, player: PlayerRef, u: &Upgrade) -> bool {
    let k = u.state_key();
    player.persistent_data(host).and_then(|d| gc(d, FLAGS)).filter(|f| has(f, &k)).map_or(u.default_active(), |f| gb(f, &k))
}

/// setActive on the server: saved, and sent to every player (Java: the dimension's).
pub(crate) fn set_active(host: &mut dyn ServerHost, player: PlayerRef, u: &Upgrade, on: bool) {
    let mut flags = player.persistent_data(&*host).and_then(|d| gc(d, FLAGS)).cloned().unwrap_or_default();
    sb(&mut flags, &u.state_key(), on);
    let _ = player.set_persistent_data_key(host, &js(FLAGS), Some(&Tag::Compound(flags)));
    let mut b = vec![S_STATE];
    put_i32(&mut b, player.entity().id() as i32);
    b.push(1);
    put_str(&mut b, &u.state_key());
    b.push(u8::from(on));
    let all = host.players().server_players();
    for p in all {
        let _ = p.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(b.clone()));
    }
}

/// updateFlags: every saved state of `target` to `to` (login, respawn, dimension change, tracking).
pub(crate) fn send_flags(host: &mut dyn ServerHost, to: PlayerRef, target: PlayerRef) {
    let Some(flags) = target.persistent_data(&*host).and_then(|d| gc(d, FLAGS)).cloned() else { return };
    let mut b = vec![S_STATE];
    put_i32(&mut b, target.entity().id() as i32);
    let entries: Vec<(String, bool)> = flags.keys().map(|k| key_str(k)).map(|k| (k.clone(), gb(&flags, &k))).take(255).collect();
    b.push(entries.len() as u8);
    for (k, v) in entries {
        put_str(&mut b, &k);
        b.push(u8::from(v));
    }
    let _ = to.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(b));
}

#[derive(Default)]
pub(crate) struct Client {
    /// Each player's states as the server sent them (by entity id).
    pub states: HashMap<i32, HashMap<String, bool>>,
    pub armor: armor::ClientArmor,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

pub(crate) fn cl<T>(f: impl FnOnce(&mut Client) -> T) -> T {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

/// isActive on a client: the state the server sent, else the default.
pub(crate) fn client_active(entity: i32, u: &Upgrade) -> bool {
    let k = u.state_key();
    cl(|c| c.states.get(&entity).and_then(|m| m.get(&k).copied())).unwrap_or(u.default_active())
}

// ---- Keys (KeyTracker's Dark Steel keys)

/// (id, LWJGL 2 default key as a 26.3 key name, what it toggles). `gogglesofrevealing` and `top` are Thaumcraft and
/// The One Probe only (GAPS 1.16); `inventory` and `dsu` open screens.
pub(crate) const KEYS: [(&str, &str); 9] = [
    ("inventory", "key.keyboard.i"),
    ("dsu", "key.keyboard.unknown"),
    ("glidertoggle", "key.keyboard.g"),
    ("soundlocator", "key.keyboard.unknown"),
    ("nightvision", "key.keyboard.p"),
    ("stepassist", "key.keyboard.unknown"),
    ("speed", "key.keyboard.unknown"),
    ("jump", "key.keyboard.unknown"),
    ("tnt", "key.keyboard.unknown"),
];

fn register_keys(r: &mut dyn Registrar) {
    for (id, key) in KEYS {
        r.register_key_mapping(
            KeyRegistration::new(id, key)
                .label(&format!("enderio.keybind.{id}"))
                .category("key.category.darksteelarmor")
                .context(KeyConflictContext::InGame),
        );
    }
}

/// onKeyInput: each Dark Steel key's click goes to the server, which checks and acts.
fn poll_keys(host: &mut dyn ClientHost) {
    for (i, (id, _)) in KEYS.iter().enumerate() {
        let Ok(k) = host.mod_key_mapping("enderio", id) else { continue };
        while k.consume_click(host).unwrap_or(false) {
            send(host, vec![C_KEY, i as u8]);
        }
    }
}

/// toggleStateAction / NightVisionAction on the server: the upgrade must be worn; the new state is announced on the
/// action bar (StringUtil.sendEnabledChatMessage).
fn key_from_client(host: &mut dyn ServerHost, p: PlayerRef, key: usize) {
    let Some((id, _)) = KEYS.get(key) else { return };
    let worn = |host: &dyn Host, slot: EquipmentSlot, kind: U| {
        LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten().is_some_and(|s| item_of(&s).is_some() && has_kind(&s, kind))
    };
    let toggle = |host: &mut dyn ServerHost, u: &'static Upgrade| -> bool {
        let on = !active(&*host, p, u);
        set_active(host, p, u, on);
        let key = format!("{}{}", u.unloc, if on { ".enabled" } else { ".disabled" });
        let _ = p.action_bar(host, Text::translate(&key, Vec::new()));
        on
    };
    match *id {
        "glidertoggle" => {
            if worn(&*host, EquipmentSlot::Chest, U::Glider)
                && let Some(u) = find(U::Glider, 0)
            {
                toggle(host, u);
            }
            if worn(&*host, EquipmentSlot::Chest, U::Elytra)
                && let Some(u) = find(U::Elytra, 0)
            {
                let on = toggle(host, u);
                armor::elytra_toggled(host, p, on);
            }
        }
        "soundlocator" if worn(&*host, EquipmentSlot::Head, U::Sound) => {
            find(U::Sound, 0).map(|u| toggle(host, u));
        }
        "nightvision" if worn(&*host, EquipmentSlot::Head, U::NightVision) => {
            if let Some(u) = find(U::NightVision, 0) {
                let on = toggle(host, u);
                // SoundRegistry.NIGHTVISION_ON / _OFF at 0.1.
                let (sound, pitch) = if on { ("enderio:ds.nightvision.on", 1.0) } else { ("enderio:ds.nightvision.off", 1.0) };
                let _ = p.entity().play_sound(host, sound, 0.1, pitch);
            }
        }
        "stepassist" if worn(&*host, EquipmentSlot::Feet, U::StepAssist) => {
            find(U::StepAssist, 0).map(|u| toggle(host, u));
        }
        "speed" if worn(&*host, EquipmentSlot::Legs, U::Speed) => {
            find(U::Speed, 1).map(|u| toggle(host, u));
        }
        "jump" if worn(&*host, EquipmentSlot::Feet, U::Jump) => {
            find(U::Jump, 1).map(|u| toggle(host, u));
        }
        "tnt" => {
            let held = LivingRef::new(p.entity()).with_hand_item(&*host, Hand::Main, |s| s.project()).flatten();
            if held.is_some_and(|s| has_kind(&s, U::Tnt)) {
                find(U::Tnt, 0).map(|u| toggle(host, u));
            }
        }
        // PacketOpenDSU (no slot: the chestplate's tab first) and PacketOpenInventory.
        "dsu" => screen::open(host, p, None),
        "inventory" => storage::open(host, p),
        _ => {}
    }
}

// ---- Payloads

/// Client to server: a Dark Steel key's click (the key's index in KEYS).
pub(crate) const C_KEY: u8 = 1;
/// Client to server: a multi-jump the client made (PacketDarkSteelPowerUse + PacketDarkSteelSFX).
pub(crate) const C_JUMP: u8 = 2;
/// Client to server: the upgrade screen's rename text.
pub(crate) const C_DSU_NAME: u8 = 3;
/// Client to server: the armour inventory's tab.
pub(crate) const C_INV_TAB: u8 = 4;
/// Client to server: the magnet key (PacketMagnetState).
pub(crate) const C_MAGNET: u8 = 5;
/// Server to client: upgrade states (PacketUpgradeState).
pub(crate) const S_STATE: u8 = 1;
/// Server to client: a player's multi-jump effect for the others (PacketDarkSteelSFX).
pub(crate) const S_JUMP_SFX: u8 = 2;

pub(crate) fn send(host: &mut dyn ClientHost, bytes: Vec<u8>) {
    let _ = host.send_payload_to_server(&PayloadId(CHANNEL.into()), PayloadBytes(bytes));
}

pub(crate) fn put_i32(b: &mut Vec<u8>, v: i32) {
    b.extend_from_slice(&v.to_be_bytes());
}

pub(crate) fn put_str(b: &mut Vec<u8>, s: &str) {
    let s = &s.as_bytes()[..s.len().min(255)];
    b.push(s.len() as u8);
    b.extend_from_slice(s);
}

pub(crate) struct Rd<'a>(pub &'a [u8]);

impl Rd<'_> {
    pub(crate) fn u8(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }
    pub(crate) fn i32(&mut self) -> Option<i32> {
        if self.0.len() < 4 {
            return None;
        }
        let v = i32::from_be_bytes([self.0[0], self.0[1], self.0[2], self.0[3]]);
        self.0 = &self.0[4..];
        Some(v)
    }
    pub(crate) fn str(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        if self.0.len() < n {
            return None;
        }
        let s = String::from_utf8_lossy(&self.0[..n]).into_owned();
        self.0 = &self.0[n..];
        Some(s)
    }
}

struct FromClient;

impl IPayloadHandler for FromClient {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(player) = cx.player() else { return Ok(()) };
        let Ok(host) = cx.server_host() else { return Ok(()) };
        ensure_ids(&*host);
        let mut r = Rd(&payload.0);
        match r.u8() {
            Some(C_KEY) => {
                if let Some(k) = r.u8() {
                    key_from_client(host, player, k as usize);
                }
            }
            Some(C_JUMP) => armor::jump_from_client(host, player),
            Some(C_MAGNET) => crate::magnet::toggle_from_client(host, player),
            Some(C_DSU_NAME) => {
                if let Some(n) = r.str() {
                    screen::name_from_client(host, player, n);
                }
            }
            Some(C_INV_TAB) => {
                if let Some(t) = r.u8() {
                    storage::tab_from_client(host, player, t);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

struct ToClient;

impl IPayloadHandler for ToClient {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(host) = cx.client_host() else { return Ok(()) };
        let mut r = Rd(&payload.0);
        match r.u8() {
            Some(S_STATE) => {
                let Some(entity) = r.i32() else { return Ok(()) };
                let n = r.u8().unwrap_or(0);
                let mut got = Vec::new();
                for _ in 0..n {
                    let (Some(k), Some(v)) = (r.str(), r.u8()) else { break };
                    got.push((k, v != 0));
                }
                cl(|c| c.states.entry(entity).or_default().extend(got));
            }
            Some(S_JUMP_SFX) => {
                if let Some(entity) = r.i32() {
                    armor::jump_sfx(host, entity, false);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ---- A small random source (Java's Random draws: absorption, drops)

static SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0x2545_F491_4F6C_DD1D);

/// A uniform draw in [0, 1).
pub(crate) fn rand() -> f64 {
    use std::sync::atomic::Ordering;
    let mut x = SEED.load(Ordering::Relaxed);
    if x == 0x2545_F491_4F6C_DD1D {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        x ^= t | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

// ---- Registration

/// The Dark Steel items' Part (the armour's and the tools' hooks are in `armor` and, later, `tools`).
pub(crate) struct DsPart;

pub(crate) fn register(r: &mut dyn Registrar) {
    for it in DS_ITEMS.iter() {
        let k = r.item_key(it.id);
        r.item_part(k, DsPart);
        let id = it.id;
        r.item_capability(&ITEM_ENERGY, id, move |_, place: &ItemPlace| {
            Some(Box::new(energy::EmpoweredEnergy { place: place.clone(), id, of: holder_for_cap }))
        });
    }
    for u in upgrades() {
        let k = r.item_key(u.item);
        r.item_part(k, UpgradeItem);
    }
    register_keys(r);
    armor::register(r);
    tools::register(r);
    screen::register(r);
    storage::register(r);
    loot::register(r);
    // One channel, both directions: two separate registrations of one id are refused at load.
    r.payload_handlers().registrar("1").play_bidirectional(PayloadId(CHANNEL.into()), Arc::new(FromClient), Some(Arc::new(ToClient)));
}

#[mod_api::sunrise_part]
impl ItemPart for DsPart {
    /// absorbDamageWithEnergy in setDamage: with power, the absorption ratio's share of the wear is paid in energy.
    fn damage_item(&self, host: &mut dyn ServerHost, event: &mut DamageItemEvent<'_>) -> Flow {
        armor::damage_item(host, event)
    }

    /// onItemRightClick: a sword or pickaxe with the travel upgrade travels (or blinks) while sneaking; the armour's
    /// sneaking right click opens the upgrade screen, otherwise it is worn.
    fn hurt_enemy(&self, host: &mut dyn ServerHost, event: &mut HurtEnemyEvent<'_>) {
        tools::hurt_enemy(host, event);
    }

    /// The spoon's paths and the fork's tilling (onItemUse).
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(h) => {
                ensure_ids(&*h);
                tools::use_on(h, event)
            }
            HostSide::Client(h) => tools::right_click_place(h, event),
        }
    }

    /// The powered shears shear the shearable mobs around the one clicked.
    fn item_interact_mob(&self, host: HostSide, event: &mut ItemInteractMobEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(h) = host else { return None };
        if item_of(event.stack).is_some_and(|it| it.kind == Kind::Shears)
            && let Some(p) = h.players().acting_player()
        {
            tools::shear_mobs(h, p, event.entity as u32, event.stack);
        }
        None
    }

    fn use_item(&self, mut host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if event.hand == Hand::Main && has_kind(event.stack, U::Travel) {
            match host.reborrow() {
                HostSide::Client(h) => {
                    if let Some(p) = h.local_player()
                        && travel_active(&*h, p, event.stack)
                    {
                        // activateTravelAccessable to the selected target, else doBlink (asked of the server).
                        if !crate::travel::controller::staff_use_client(event.hand) {
                            let _ = h.send_payload_to_server(&PayloadId(crate::travel::CHANNEL.into()), PayloadBytes(vec![crate::travel::P_BLINK, 0]));
                        }
                        return Some(InteractionResult::Success);
                    }
                }
                HostSide::Server(h) => {
                    if let Some(p) = h.player(event.player)
                        && travel_active(&*h, p, event.stack)
                    {
                        return Some(InteractionResult::Success);
                    }
                }
            }
        }
        if item_of(event.stack).is_some_and(|it| !it.is_armor()) {
            return tools::sneak_use(host, event);
        }
        armor::use_item(host, event)
    }

    /// PowerBarOverlayRenderHelper.instance_upgradeable: Java draws the energy bar as its own bar beside vanilla's
    /// durability bar (the wear stays the vanilla one, `item_bar` is not replaced).
    fn item_decorations(&self, _host: &dyn ClientHost, event: &mut ItemDecorationsEvent<'_>) {
        let Some(h) = holder(event.stack) else { return };
        if h.capacity <= 0 {
            return;
        }
        let offset = bar_offset(event.stack.count() != 1, event.stack.damage() > 0);
        let _ = draw_energy_bar(event.draw, event.x, event.y, f64::from(h.energy) / f64::from(h.capacity), offset);
    }
}

/// PowerBarOverlayRenderHelper.render's offset: 12 for a stack of more than one, else 2 above a shown durability bar,
/// else 0.
pub(crate) fn bar_offset(stacked: bool, durability_shown: bool) -> i32 {
    if stacked {
        12
    } else if durability_shown {
        2
    } else {
        0
    }
}

/// The bar's pieces in item-icon pixels, as `(x, w, [r, g, b])` strips one pixel high (`render(level, ...)`): the
/// gradient (25,3,40) to (185,109,237) over the first (12 + width) / 2 pixels, the background (14,1,22) to the right.
pub(crate) fn energy_bar_strips(level: f64) -> Vec<(f64, f64, [u8; 3])> {
    let level = level.clamp(0.0, 1.0);
    let width = level * 12.0;
    let grad_w = (12.0 + width) / 2.0;
    let (l, r) = ([25.0, 3.0, 40.0], [185.0, 109.0, 237.0]);
    let mut out = Vec::new();
    let cols = grad_w.ceil() as i32;
    for i in 0..cols {
        let w = (grad_w - f64::from(i)).min(1.0);
        let t = ((f64::from(i) + w / 2.0) / grad_w).clamp(0.0, 1.0);
        let c = |k: usize| (l[k] + (r[k] - l[k]) * t).round() as u8;
        out.push((2.0 + f64::from(i), w, [c(0), c(1), c(2)]));
    }
    out.push((14.0 - (12.0 - width), 12.0 - width, [14, 1, 22]));
    out
}

fn draw_energy_bar(draw: &mut dyn GuiCanvas, x: f32, y: f32, level: f64, offset: i32) -> Result<(), GuiDrawError> {
    let top = y + 13.0 - offset as f32;
    // colorShadow, 13 wide and 2 high (the shadow flag is true).
    draw.fill([x + 2.0, top, 13.0, 2.0], 0xFF00_0000)?;
    for (sx, w, [r, g, b]) in energy_bar_strips(level) {
        if w > 0.0 {
            draw.fill([x + sx as f32, top, w as f32, 1.0], 0xFF00_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))?;
        }
    }
    Ok(())
}

// ---- Tooltips (DarkSteelTooltipManager, the items' addDetailedEntries)

pub(crate) fn shift_down(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

pub(crate) fn tooltip(host: &dyn ClientHost, s: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    if upgrade_by_item(sid(s)).is_some() {
        if shift_down(host) {
            upgrade_item_tooltip(host, s, lines);
        }
        return;
    }
    let Some(it) = item_of(s) else { return };
    let root = custom_data(s).unwrap_or_default();
    let on: Vec<&Upgrade> = upgrades().iter().filter(|u| u.on(&root)).collect();
    if !shift_down(host) {
        // addBasicEntries: the installed upgrades' names.
        for u in &on {
            lines.push((legacy_text(&format!("§3{}", lang(host, &u.name_key(), u.unloc))), u32::MAX));
        }
        return;
    }
    // addDetailedEntries: durability, energy, the item's own lines, then each upgrade's, then what could go on.
    if let Some(h) = holder(s) {
        let line = format!("{} / {}", crate::machine::commas(i64::from(h.energy)), crate::machine::lang_power(host, i64::from(h.capacity)));
        lines.push((Text::literal(&line), u32::MAX));
        if it.is_armor() {
            let l = lang(host, "item.item_dark_steel_armor.tooltip.line1", "%sBetter protection when powered").replace("%s", "§f");
            lines.push((legacy_text(&l), u32::MAX));
            if it.kind == Kind::Boots {
                let l = lang(host, "item.item_dark_steel_boots.tooltip.line1", "Fall damage negated when powered");
                lines.push((legacy_text(&format!("§f{l}")), u32::MAX));
            }
        }
    }
    for u in &on {
        lines.push((legacy_text(&format!("§3{}", lang(host, &u.name_key(), u.unloc))), u32::MAX));
        for i in 1..=4 {
            let k = format!("{}.tooltip.detailed.line{i}", u.unloc);
            let Some(mut t) = host.translate(&k) else { break };
            if u.kind == U::Energy
                && let Some(h) = holder(s)
            {
                t = t.replace("$P", &crate::machine::lang_power(host, i64::from(h.capacity)));
                t = t.replace("$D", &format!("{}", (energy::absorption(h.level) * 100.0).round() as i32));
            }
            lines.push((legacy_text(&t), u32::MAX));
        }
    }
    let can: Vec<&Upgrade> = upgrades().iter().filter(|u| !u.on(&root) && can_add(u, s) == Check::Pass).collect();
    if !can.is_empty() {
        lines.push((legacy_text(&format!("§e{} ", lang(host, "enderio.tooltip.anvilupgrades", "Possible Upgrades:"))), u32::MAX));
        for u in can {
            lines.push((legacy_text(&format!("§3§o{}", lang(host, &u.name_key(), u.unloc))), u32::MAX));
        }
    }
}

// ---- The creative tab (getSubItems)

pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "enderio:items" {
        return;
    }
    ensure_ids(host);
    for it in DS_ITEMS.iter() {
        let Some(plain) = new_stack(it.id, 1) else { continue };
        let mut anchor = plain.clone();
        for s in armor::sub_items(it, &plain) {
            if event.output.insert(CreativeTabPlacement::After(anchor.clone()), s.clone(), CreativeTabVisibility::Both).is_ok() {
                anchor = s;
            }
        }
    }
    // ItemUpgrades.getSubItems: each upgrade disabled and enabled.
    for u in upgrades() {
        let (Some(off), Some(on)) = (upgrade_item(u, false), upgrade_item(u, true)) else { continue };
        let _ = event.output.insert(CreativeTabPlacement::After(off), on, CreativeTabVisibility::Both);
    }
}

/// Every applicable upgrade put on a full, highest-Empowered copy (the armour's getSubItems loop: three passes, so
/// the levels climb).
pub(crate) fn fully_upgraded(it: &DsItem, plain: &ItemStack, skip: &[U]) -> ItemStack {
    let mut s = plain.clone();
    if let Some(u) = find(U::Energy, it.max_level()) {
        u.add(&mut s);
    }
    set_full(&mut s);
    for _ in 0..=2 {
        for u in upgrades() {
            if u.kind != U::Energy && !skip.contains(&u.kind) && can_add(u, &s) == Check::Pass {
                u.add(&mut s);
            }
        }
    }
    s
}

/// setPowerFull.
pub(crate) fn set_full(s: &mut ItemStack) {
    if let Some(mut h) = holder(s) {
        h.energy = h.capacity;
        energy::write(s, &h);
    }
}

// ---- Repair (DarkSteelRepairRecipe: the anvil with the item's ingots)

/// handleAnvilEvent: a Dark Steel item on the left, its repair ingots on the right; each ingot takes back a share of
/// the durability (maxDamage / ingots for a full repair), only as many as needed are used.
pub(crate) fn anvil_update(event: &mut AnvilUpdateEvent<'_>) {
    let left = event.inputs.left;
    let Some(right) = event.inputs.right else { return };
    let Some(it) = item_of(left) else { return };
    if left.count() != 1 || sid(right) != it.repair {
        return;
    }
    let Some(max) = max_damage(left).filter(|m| *m > 0) else { return };
    let damage = left.damage() as i32;
    let (ingots, left_damage) = repair(damage, max, it.ingots, right.count() as i32);
    if ingots <= 0 {
        return;
    }
    let mut out = left.clone();
    let _ = out.set_damage(left_damage.max(0) as u32);
    event.edits.output = StackResult::Set(Some(out.clone()));
    event.edits.xp_cost = ingots + (f64::from(enchantment_repair_cost(&out)) / 2.0).ceil() as i32;
    event.edits.material_cost = ingots;
}

/// (ingots used, damage left).
pub(crate) fn repair(damage: i32, max: i32, full: i32, have: i32) -> (i32, i32) {
    let required = (f64::from(damage) / f64::from(max) * f64::from(full)).ceil() as i32;
    let used = have.min(required);
    let per = (f64::from(max) / f64::from(full)).ceil() as i32;
    (used, (damage - per * used).max(0))
}

fn max_damage(s: &ItemStack) -> Option<i32> {
    match component(s, "minecraft:max_damage") {
        Some(Tag::Int(v)) => Some(v),
        _ => item_of(s).map(DsItem::max_damage),
    }
}

/// getEnchantmentRepairCost: each enchantment's cost by its rarity (26.3's anvil_cost) times its level.
fn enchantment_repair_cost(s: &ItemStack) -> i32 {
    let Some(Tag::Compound(c)) = component(s, "minecraft:enchantments") else { return 0 };
    let levels = match c.get(&js("levels")) {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    levels.iter().map(|(k, v)| {
        let level = match v {
            Tag::Int(i) => *i,
            Tag::Byte(b) => i32::from(*b),
            Tag::Short(x) => i32::from(*x),
            _ => 1,
        };
        anvil_cost(&key_str(k)) * level
    }).sum()
}

/// Vanilla enchantments' anvil_cost (Java's rarity: common 1, uncommon 2, rare 4, very rare 8).
fn anvil_cost(id: &str) -> i32 {
    match id.trim_start_matches("minecraft:") {
        "protection" | "sharpness" | "efficiency" | "power" | "loyalty" | "piercing" => 1,
        "fire_protection" | "feather_falling" | "projectile_protection" | "smite" | "bane_of_arthropods" | "knockback"
        | "unbreaking" | "quick_charge" | "density" => 2,
        "thorns" | "binding_curse" | "soul_speed" | "swift_sneak" | "silk_touch" | "infinity" | "channeling" | "vanishing_curse" => 8,
        _ => 4,
    }
}

// ---- Upgrade recipes (config/recipes GenericUpgradeRecipe: a machine crafted from its lesser one keeps its data)

/// The recipes Java marks `upgrade="true"` (base.xml, machines.xml, invpanel.xml), by this port's recipe id.
pub(crate) const UPGRADE_RECIPES: [&str; 22] = [
    "enderio:alloy_smelter_upgrade", "enderio:sag_mill_upgrade", "enderio:stirling_generator_upgrade",
    "enderio:wired_charger_upgrade", "enderio:enhanced_alloy_smelter_upgrade", "enderio:enhanced_sag_mill_upgrade",
    "enderio:enhanced_combustion_generator_upgrade", "enderio:enhanced_wired_charger_upgrade", "enderio:the_enhanced_vat_upgrade",
    "enderio:wireless_charger_antenna_upgrade", "enderio:wireless_charger_antenna_enhanced_upgrade_1",
    "enderio:wireless_charger_antenna_enhanced_upgrade_2", "enderio:detector_block_silent_upgrade",
    "enderio:painted_pressure_plate_wood_silent_upgrade", "enderio:painted_pressure_plate_stone_silent_upgrade",
    "enderio:painted_pressure_plate_iron_silent_upgrade", "enderio:painted_pressure_plate_gold_silent_upgrade",
    "enderio:painted_pressure_plate_dark_steel_silent_upgrade", "enderio:painted_pressure_plate_soularium_silent_upgrade",
    "enderio:painted_pressure_plate_tuned_silent_upgrade", "enderio:advanced_inventory_panel_remote",
    "enderio:ender_inventory_panel_remote",
];

/// GenericUpgradeRecipe.getCraftingResult: the result takes the data (every component but the custom name) of the
/// grid's stack of the same item, else of the first Ender IO stack with data. The take has happened when this hook
/// hears it, so the crafted stack is found where it went (the cursor, else the inventory) and edited there; the
/// grid's preview shows the plain result (Sunrise's prepare hook can't see the grid of a crafting table).
pub(crate) fn item_crafted(host: &mut dyn ServerHost, event: &ItemCraftedEvent<'_>) {
    if !UPGRADE_RECIPES.contains(&event.recipe) && !event.recipe.starts_with("enderio:inventory_chest_") {
        return;
    }
    let result = event.stack;
    let with_data = |s: &&ItemStack| s.components().is_some_and(|c| !c.as_nbt().is_empty());
    let src = event.inputs.iter().flatten().filter(with_data).find(|s| s.item() == result.item())
        .or_else(|| event.inputs.iter().flatten().filter(with_data).find(|s| sid(s).starts_with("enderio:")));
    let Some(src) = src.cloned() else { return };
    let Some(p) = host.player(event.player) else { return };
    let mut patch = src.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
    patch.remove(&js("minecraft:custom_name"));
    let apply = move |st: &mut ItemStack| {
        let mut mine = st.components().map(Compound::from).unwrap_or_default();
        for (k, v) in patch.iter() {
            mine.insert(k.clone(), v.clone());
        }
        let _ = st.set_components(mine);
    };
    let plain = |s: &ItemStack| s.item() == result.item() && s.components().is_none_or(|c| c.as_nbt().is_empty() || same(s, result));
    if let Some(menu) = p.container_menu(&*host)
        && menu.carried(&*host).flatten().is_some_and(|c| plain(&c))
    {
        energy::edit_place(host, &menu.cursor(), apply);
        return;
    }
    let Some(uuid) = p.entity().uuid(host) else { return };
    for slot in 0..36 {
        let place = ItemPlace::PlayerSlot { player: uuid, slot };
        if place.with_stack(host, |v| v.project()).flatten().is_some_and(|s| plain(&s) && s.count() == result.count()) {
            energy::edit_place(host, &place, apply);
            return;
        }
    }
}

// ---- Hooks called from lib.rs

/// getAttributeModifiers of every Dark Steel item.
pub(crate) fn attribute_modifiers(s: &ItemStack, m: &mut ItemAttributeModifiers) {
    match item_of(s) {
        Some(it) if it.is_armor() => armor::attribute_modifiers(s, m),
        Some(_) => tools::attribute_modifiers(s, m),
        None => {}
    }
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    ensure_ids(&*host);
    tools::server_tick(host);
    screen::server_tick(host);
    storage::server_tick(host);
}

pub(crate) fn player_tick_pre(host: HostSide, player: PlayerRef) {
    if let HostSide::Client(h) = host {
        armor::client_player_tick(h, player);
    }
}

pub(crate) fn player_tick_post(host: HostSide, player: PlayerRef) {
    if let HostSide::Server(h) = host {
        ensure_ids(&*h);
        armor::server_player_tick(h, player);
    }
}

pub(crate) fn client_tick_post(host: &mut dyn ClientHost) {
    ensure_ids(&*host);
    tools::right_click_place_tick(host);
    poll_keys(host);
    armor::client_tick(host);
    screen::client_tick(host);
    storage::client_tick(host);
}

/// onLogin / onRespawn / onChangedDimension: the player's states to themselves, and everyone's to them.
pub(crate) fn player_joined(host: &mut dyn ServerHost, player: PlayerRef) {
    let all = host.players().server_players();
    for other in all {
        send_flags(host, player, other);
        if other != player {
            send_flags(host, other, player);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every upgrade's config cost default is the cost it was compiled with.
    #[test]
    fn level_costs_default_to_the_compiled_costs() {
        for u in UPGRADES.iter() {
            assert_eq!(u.level_cost(), u.cost, "{}", u.item);
        }
    }

    fn root_with(us: &[(&str, i32)]) -> Compound {
        let mut r = Compound::new();
        for (id, v) in us {
            energy::set_variant_in(&mut r, id, Some(*v));
        }
        r
    }

    #[test]
    fn table_is_complete() {
        assert_eq!(upgrades().len(), 39);
        // Every upgrade item of the content has one entry, and the blank none.
        let mut items: Vec<&str> = upgrades().iter().map(|u| u.item).collect();
        items.sort();
        items.dedup();
        assert_eq!(items.len(), 39);
        assert!(upgrade_by_item(BLANK).is_none());
        assert_eq!(DS_ITEMS.iter().filter(|i| i.tier == 2).count(), 9);
    }

    #[test]
    fn level_rules() {
        let boots = item("enderio:dark_steel_boots").unwrap();
        let j1 = find(U::Jump, 1).unwrap();
        let j2 = find(U::Jump, 2).unwrap();
        // No energy: jump needs Empowered first.
        let r = Compound::new();
        assert_eq!(rules(j1, &r, boots)[1], Check::Reason("enderio.darksteel.upgrades.check.prerequisite.energy", None));
        let r = root_with(&[("energyUpgrade", 0)]);
        assert!(rules(j1, &r, boots).iter().all(|c| *c == Check::Pass));
        // Jump II needs Jump I.
        assert!(matches!(rules(j2, &r, boots)[2], Check::Reason(..)));
        let r = root_with(&[("energyUpgrade", 0), ("jumpBoost", 1)]);
        assert!(rules(j2, &r, boots).iter().all(|c| *c == Check::Pass));
        // Jump I can't go on twice, and is the only one on once Jump II replaced it.
        assert_eq!(rules(j1, &r, boots)[2], Check::Silent);
        // Not on a helmet.
        let helmet = item("enderio:dark_steel_helmet").unwrap();
        assert_eq!(rules(j1, &r, helmet)[0], Check::Silent);
    }

    #[test]
    fn empowered_levels_by_tier() {
        let ds = item("enderio:dark_steel_sword").unwrap();
        let es = item("enderio:end_steel_sword").unwrap();
        let e5 = find(U::Energy, 4).unwrap();
        let r = root_with(&[("energyUpgrade", 3)]);
        assert_eq!(rules(e5, &r, ds)[1], Check::Silent);
        assert!(rules(e5, &r, es).iter().all(|c| *c == Check::Pass));
    }

    #[test]
    fn glider_and_elytra_exclude_each_other() {
        let chest = item("enderio:dark_steel_chestplate").unwrap();
        let g = find(U::Glider, 0).unwrap();
        let e = find(U::Elytra, 0).unwrap();
        let r = root_with(&[("glide", 0)]);
        assert_eq!(rules(e, &r, chest)[2], Check::Silent);
        let r = root_with(&[("elytra", 0)]);
        assert_eq!(rules(g, &r, chest)[1], Check::Silent);
    }

    #[test]
    fn callbacks() {
        let pick = item("enderio:dark_steel_pickaxe").unwrap();
        let sword = item("enderio:dark_steel_sword").unwrap();
        let axe = item("enderio:dark_steel_axe").unwrap();
        assert!(pick.callbacks(U::Tnt) && pick.callbacks(U::Spoon) && pick.callbacks(U::Travel));
        assert!(sword.callbacks(U::Travel) && !sword.callbacks(U::Tnt));
        assert!(axe.callbacks(U::Hoe) && axe.is_weapon() && axe.is_block_breaking());
        assert!(item("enderio:dark_steel_shield").unwrap().no_anvil());
    }

    #[test]
    fn random_is_in_range() {
        for _ in 0..1000 {
            let r = rand();
            assert!((0.0..1.0).contains(&r));
        }
    }
}

#[cfg(test)]
mod bar_tests {
    use super::*;

    #[test]
    fn bar_numbers() {
        assert_eq!(bar_offset(false, false), 0);
        assert_eq!(bar_offset(false, true), 2);
        assert_eq!(bar_offset(true, true), 12);
        // Empty: the gradient is 6 pixels, the background the other 12 - 0 wide, ending at x 14.
        let e = energy_bar_strips(0.0);
        assert_eq!(e.last().unwrap(), &(2.0, 12.0, [14, 1, 22]));
        // Full: the gradient is 12 pixels, no background.
        let f = energy_bar_strips(1.0);
        assert_eq!(f.len(), 13);
        assert_eq!(f.last().unwrap().1, 0.0);
    }
}
