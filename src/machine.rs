//! The legacy machine framework (spec-machines 1, 2.1-2.4, 5): capacitors and energy in µI, tasks, side IO,
//! redstone, the active state, the item keeping its NBT; the alloy smelter family, the SAG mill family with grinding
//! balls, the simple powered furnace and the Stirling generators. The phase-2 machines are `machines2.rs`, the
//! capacitor bank `bank.rs`, the screens `ui.rs`.
//!
//! On the fork, the machines meet the world through its capabilities: other blocks reach their slots through ITEMS
//! (`MachineItems`, the face IO modes and isMachineItemValidForSlot), their buffer through ENERGY (`MachineEnergy`,
//! AbstractPowerConsumerEntity.receiveEnergy with the per-face SOFT guard), and the machines push and pull through
//! their neighbours' ITEMS and ENERGY in transactions.

use crate::machines2;
use crate::recipes::*;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub(crate) type Fields = mod_api::item::containers::ModBlockEntityFields;

// ---- The machines

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Alloy,
    Sag,
    Stirling,
    Combustion,
    Zombie,
    Vat,
    Soul,
    Slice,
    Enchanter,
    Tank,
    Charger,
    Painter,
    // The power group (power.rs): buffers, the impulse hopper, the lava heat exchanger, the power monitors.
    Buffer,
    Hopper,
    LavaGen,
    Monitor,
    // The transceiver group (transceiver.rs): the Dimensional Transceiver.
    Transceiver,
    // The mobs group (mobs.rs): the powered and creative spawners, Killer Joe.
    Spawner,
    CreativeSpawner,
    KillerJoe,
    /// The ranged obelisks (attractor, aversion, relocator, inhibitor; `obelisk.rs`).
    Obelisk,
    /// TileWeatherObelisk.
    Weather,
    /// TileExperienceObelisk.
    XpObelisk,
    /// TileVacuumChest (`vacuum.rs`).
    Vacuum,
    /// TileXPVacuum (`vacuum.rs`; not a machine in Java, kept here for its item data and screen).
    XpVacuum,
    // The automation group (automation.rs, farm.rs, crafter.rs): the farming station, the crafters.
    Farm,
    Crafter,
    // The invpanel group (invpanel/): the inventory panel and the inventory sensor.
    InvPanel,
    InvSensor,
    /// TileNiard (`niard.rs`).
    Niard,
}

impl Kind {
    /// Machines with an energy buffer (the tank and the enchanter have none).
    pub(crate) fn powered(self) -> bool {
        !matches!(self, Kind::Enchanter | Kind::Tank | Kind::CreativeSpawner | Kind::KillerJoe | Kind::XpObelisk | Kind::Vacuum | Kind::XpVacuum | Kind::InvPanel)
    }
    /// The machines `obelisk.rs` and `vacuum.rs` run (their tick, slots, data, buttons and screens).
    pub(crate) fn world(self) -> bool {
        matches!(self, Kind::Obelisk | Kind::Weather | Kind::XpObelisk | Kind::Vacuum | Kind::XpVacuum)
    }
    /// Generators: energy leaves them only by their own push.
    pub(crate) fn generator(self) -> bool {
        matches!(self, Kind::Stirling | Kind::Combustion | Kind::Zombie | Kind::LavaGen)
    }
}

/// OperatingProfile (alloy smelters), and one each for the others' screens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Profile {
    SimpleAlloy,
    SimpleFurnace,
    Auto,
    /// AlloySmelterConfig.Profile ALLOY_ONLY and FURNACE_ONLY: a fixed mode with the redstone control and the
    /// normal screens' textures (the config picks them, never the table).
    AlloyOnly,
    FurnaceOnly,
    Sag,
    Stirling,
    Other,
    /// The obelisks' and vacuums' screens (`obelisk.rs`, `vacuum.rs`).
    World,
}

impl Mach {
    /// The operating profile: an alloy smelter's is the `alloysmelter.profile*` config (AlloySmelterConfig), read when
    /// used; the other machines' is fixed.
    pub(crate) fn profile(&self) -> Profile {
        use crate::config::{self, k};
        let key = match self.id {
            "enderio:simple_alloy_smelter" => k::ALLOYSMELTER_PROFILE_SIMPLE_ALLOY,
            "enderio:simple_powered_furnace" => k::ALLOYSMELTER_PROFILE_SIMPLE_FURNACE,
            "enderio:alloy_smelter" => k::ALLOYSMELTER_PROFILE_NORMAL,
            "enderio:enhanced_alloy_smelter" => k::ALLOYSMELTER_PROFILE_ENHANCED_ALLOY,
            _ => return self.profile,
        };
        profile_named(&config::text(key)).unwrap_or(self.profile)
    }
}

/// AlloySmelterConfig.Profile by name (an unknown name keeps the machine's own).
pub(crate) fn profile_named(name: &str) -> Option<Profile> {
    Some(match name.to_ascii_uppercase().as_str() {
        "SIMPLE_ALLOY" => Profile::SimpleAlloy,
        "SIMPLE_FURNACE" => Profile::SimpleFurnace,
        "ALLOY_ONLY" => Profile::AlloyOnly,
        "FURNACE_ONLY" => Profile::FurnaceOnly,
        "AUTO" => Profile::Auto,
        _ => return None,
    })
}

pub(crate) struct Mach {
    pub id: &'static str,
    pub kind: Kind,
    /// RecipeLevel: 0 SIMPLE, 1 NORMAL, 2 ADVANCED.
    pub level: u8,
    /// The capacitor keys' owner: `<keys>/intake`, `/buffer`, `/use` (or `/gen`).
    pub keys: &'static str,
    pub loss: Option<&'static str>,
    pub efficiency: Option<&'static str>,
    pub double_op: Option<&'static str>,
    /// Enhanced: two blocks high, +1 capacitor level, its top face NONE only.
    pub enhanced: bool,
    pub cap: Option<usize>,
    pub slots: usize,
    pub inputs: &'static [usize],
    pub outputs: &'static [usize],
    profile: Profile,
}

const ALLOY_IN: &[usize] = &[0, 1, 2];
const ALLOY_OUT: &[usize] = &[3];
const SAG_IN: &[usize] = &[0, 1];
const SAG_OUT: &[usize] = &[2, 3, 4, 5];

macro_rules! m {
    ($id:expr, $kind:ident, $level:expr, $keys:expr, $loss:expr, $eff:expr, $dbl:expr, $enh:expr, $cap:expr, $slots:expr, $in:expr, $out:expr, $prof:ident) => {
        Mach {
            id: $id,
            kind: Kind::$kind,
            level: $level,
            keys: $keys,
            loss: $loss,
            efficiency: $eff,
            double_op: $dbl,
            enhanced: $enh,
            cap: $cap,
            slots: $slots,
            inputs: $in,
            outputs: $out,
            profile: Profile::$prof,
        }
    };
}

const VIALS: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const CHEST: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26];

pub(crate) static MACHINES: &[Mach] = &[
    // TileAlloySmelter.Furnace: the simple alloy smelter's keys, the simple Stirling's loss (line 182, as Java).
    m!("enderio:simple_powered_furnace", Alloy, 0, "enderio:block_simple_alloy_smelter", Some("enderio:block_simple_stirling_generator/loss"), None, None, false, None, 4, ALLOY_IN, ALLOY_OUT, SimpleFurnace),
    m!("enderio:simple_alloy_smelter", Alloy, 0, "enderio:block_simple_alloy_smelter", Some("enderio:block_simple_alloy_smelter/loss"), None, None, false, None, 4, ALLOY_IN, ALLOY_OUT, SimpleAlloy),
    m!("enderio:alloy_smelter", Alloy, 1, "enderio:block_alloy_smelter", None, None, None, false, Some(4), 5, ALLOY_IN, ALLOY_OUT, Auto),
    m!("enderio:enhanced_alloy_smelter", Alloy, 2, "enderio:block_enhanced_alloy_smelter", None, Some("enderio:block_enhanced_alloy_smelter/efficiency"), Some("enderio:block_enhanced_alloy_smelter/double_op_chance"), true, Some(4), 5, ALLOY_IN, ALLOY_OUT, Auto),
    m!("enderio:simple_sag_mill", Sag, 0, "enderio:block_simple_sag_mill", Some("enderio:block_simple_sag_mill/loss"), None, None, false, None, 6, SAG_IN, SAG_OUT, Sag),
    m!("enderio:sag_mill", Sag, 1, "enderio:block_sag_mill", None, None, None, false, Some(6), 7, SAG_IN, SAG_OUT, Sag),
    m!("enderio:enhanced_sag_mill", Sag, 2, "enderio:block_enhanced_sag_mill", None, Some("enderio:block_enhanced_sag_mill/efficiency"), Some("enderio:block_enhanced_sag_mill/double_op_chance"), true, Some(6), 7, SAG_IN, SAG_OUT, Sag),
    m!("enderio:simple_stirling_generator", Stirling, 0, "enderio:block_simple_stirling_generator", Some("enderio:block_simple_stirling_generator/loss"), None, None, false, None, 1, &[0], &[], Stirling),
    m!("enderio:stirling_generator", Stirling, 1, "enderio:block_stirling_generator", Some("enderio:block_stirling_generator/loss"), None, None, false, Some(1), 2, &[0], &[], Stirling),
    // TileCombustionGenerator (.Enhanced: +1 level, efficiency 2.0, the top block).
    m!("enderio:combustion_generator", Combustion, 1, "enderio:block_combustion_generator", Some("enderio:block_combustion_generator/loss"), None, None, false, Some(0), 1, &[], &[], Other),
    m!("enderio:enhanced_combustion_generator", Combustion, 2, "enderio:block_enhanced_combustion_generator", Some("enderio:block_enhanced_combustion_generator/loss"), Some("enderio:block_enhanced_combustion_generator/efficiency"), None, true, Some(0), 1, &[], &[], Other),
    // TileZombieGenerator, TileFrankenZombieGenerator, TileEnderGenerator.
    m!("enderio:zombie_generator", Zombie, 1, "enderio:block_zombie_generator", Some("enderio:block_zombie_generator/loss"), None, None, false, Some(0), 1, &[], &[], Other),
    m!("enderio:franken_zombie_generator", Zombie, 1, "enderio:block_franken_zombie_generator", Some("enderio:block_franken_zombie_generator/loss"), None, None, false, Some(0), 1, &[], &[], Other),
    m!("enderio:ender_generator", Zombie, 1, "enderio:block_ender_generator", Some("enderio:block_ender_generator/loss"), None, None, false, Some(0), 1, &[], &[], Other),
    // TileVat (.Enhanced never sets its efficiency: it stays 1).
    m!("enderio:vat", Vat, 1, "enderio:block_vat", None, None, None, false, Some(2), 3, &[0, 1], &[], Other),
    m!("enderio:enhanced_vat", Vat, 2, "enderio:block_enhanced_vat", None, None, Some("enderio:block_enhanced_vat/double_op_chance"), true, Some(2), 3, &[0, 1], &[], Other),
    m!("enderio:soul_binder", Soul, 1, "enderio:block_soul_binder", None, None, None, false, Some(4), 5, &[0, 1], &[2, 3], Other),
    // TileSliceAndSplice: the grid 0-5, the axe 6, the shears 7, the output 8.
    m!("enderio:slice_and_splice", Slice, 1, "enderio:block_slice_and_splice", None, None, None, false, Some(9), 10, &[0, 1, 2, 3, 4, 5, 6, 7], &[8], Other),
    // TileEnchanter: no energy, no capacitor, no side IO.
    m!("enderio:enchanter", Enchanter, 1, "", None, None, None, false, None, 4, &[0, 1, 2], &[3], Other),
    // TileTank: SlotDefinition(0,2, 3,4, -1,-1); NORMAL and ADVANCED (pressurized).
    m!("enderio:fluid_tank", Tank, 1, "", None, None, None, false, None, 5, &[0, 1, 2], &[3, 4], Other),
    m!("enderio:pressurized_fluid_tank", Tank, 2, "", None, None, None, false, None, 5, &[0, 1, 2], &[3, 4], Other),
    // TileWiredCharger (.Simple: no capacitor, a loss; .Enhanced: the top block, no +1 level).
    m!("enderio:simple_wired_charger", Charger, 0, "enderio:block_simple_wired_charger", Some("enderio:block_simple_wired_charger/loss"), None, None, false, None, 2, &[0], &[1], Other),
    m!("enderio:wired_charger", Charger, 1, "enderio:block_wired_charger", None, None, None, false, Some(2), 3, &[0], &[1], Other),
    m!("enderio:enhanced_wired_charger", Charger, 2, "enderio:block_enhanced_wired_charger", None, None, None, true, Some(2), 3, &[0], &[1], Other),
    // TileEntityPainter: SlotDefinition(2,1), the capacitor at 3.
    m!("enderio:painting_machine", Painter, 1, "enderio:block_painter", None, None, None, false, Some(3), 4, &[0, 1], &[2], Other),
    // TileBuffer: Item and Creative SlotDefinition(9) (the nine slots in and out, no capacitor), Omni (0,8,0,8,9,9),
    // Power (0,0,1): the capacitor only. The creative buffer's keys are `<key>_creative` (Mach::key).
    m!("enderio:item_buffer", Buffer, 1, "enderio:block_buffer", None, None, None, false, None, 9, BUF_SLOTS, BUF_SLOTS, Other),
    m!("enderio:power_buffer", Buffer, 1, "enderio:block_buffer", None, None, None, false, Some(0), 1, &[], &[], Other),
    m!("enderio:omni_buffer", Buffer, 1, "enderio:block_buffer", None, None, None, false, Some(9), 10, BUF_SLOTS, BUF_SLOTS, Other),
    m!("enderio:creative_buffer", Buffer, 1, "enderio:block_buffer", None, None, None, false, None, 9, BUF_SLOTS, BUF_SLOTS, Other),
    // TileImpulseHopper: INPUT0-5, OUTPUT0-5, the capacitor.
    m!("enderio:impulse_hopper", Hopper, 1, "enderio:block_impulse_hopper", None, None, None, false, Some(12), 13, &[0, 1, 2, 3, 4, 5], &[6, 7, 8, 9, 10, 11], Other),
    // TileLavaGenerator: OUTCOB, OUTSTO, OUTOBS, the capacitor.
    m!("enderio:lava_heat_exchanger", LavaGen, 1, "enderio:block_lava_generator", Some("enderio:block_lava_generator/loss"), None, None, false, Some(3), 4, &[], &[0, 1, 2], Other),
    // TilePowerMonitor: SlotDefinition(0, 0, 0), no capacitor slot (BASIC); one slot kept off the screen (a menu needs one).
    m!("enderio:power_monitor", Monitor, 1, "enderio:block_power_monitor", None, None, None, false, None, 1, &[], &[], Other),
    m!("enderio:advanced_power_monitor", Monitor, 1, "enderio:block_power_monitor", None, None, None, false, None, 1, &[], &[], Other),
    // TileTransceiver: SlotDefinition(8, 8, 1): the inputs 0-7, the outputs 8-15, the capacitor 16.
    m!("enderio:dimensional_transceiver", Transceiver, 1, "enderio:block_transceiver", None, None, None, false, Some(16), 17, crate::transceiver::IN, crate::transceiver::OUT, Other),
    // TilePoweredSpawner: SlotDefinition(1, 1, 1): the vial in, the filled vial out, the capacitor.
    m!("enderio:powered_spawner", Spawner, 1, "enderio:block_powered_spawner", None, None, None, false, Some(2), 3, &[0], &[1], Other),
    // TileCreativeSpawner: VIAL, PATTERN, OFFERING (all INPUT), no energy.
    m!("enderio:creative_spawner", CreativeSpawner, 1, "", None, None, None, false, None, 3, &[0, 1, 2], &[], Other),
    // TileKillerJoe: SlotDefinition(1, 0, 0): the weapon; no energy, the nutrient tank.
    m!("enderio:killer_joe", KillerJoe, 1, "", None, None, None, false, None, 1, &[0], &[], Other),
    // The obelisks (obelisk.rs): SlotDefinition(12, 0) with the capacitor at 12; the inhibitor (0, 0, 1); the weather
    // obelisk (1, 0, 0): no capacitor slot (BASIC); the XP obelisk (0, 0, 0): no slots and no energy (one slot kept
    // off its screen, a menu needs one).
    m!("enderio:attractor_obelisk", Obelisk, 1, "enderio:block_attractor_obelisk", None, None, None, false, Some(12), 13, VIALS, &[], World),
    m!("enderio:aversion_obelisk", Obelisk, 1, "enderio:block_aversion_obelisk", None, None, None, false, Some(12), 13, VIALS, &[], World),
    m!("enderio:relocator_obelisk", Obelisk, 1, "enderio:block_relocator_obelisk", None, None, None, false, Some(12), 13, VIALS, &[], World),
    m!("enderio:inhibitor_obelisk", Obelisk, 1, "enderio:block_inhibitor_obelisk", None, None, None, false, Some(0), 1, &[], &[], World),
    m!("enderio:weather_obelisk", Weather, 1, "enderio:block_weather_obelisk", None, None, None, false, None, 1, &[0], &[], World),
    m!("enderio:xp_obelisk", XpObelisk, 1, "", None, None, None, false, None, 1, &[], &[], World),
    // The vacuums (vacuum.rs): the chest's 27 INOUT slots and its filter (27); the XP vacuum keeps one slot off its
    // screen and, level 0, no redstone control (TileXPVacuum has none).
    m!("enderio:vacuum_chest", Vacuum, 1, "", None, None, None, false, None, 28, CHEST, CHEST, World),
    m!("enderio:xp_vacuum", XpVacuum, 0, "", None, None, None, false, None, 1, &[], &[], World),
    // TileFarmStation: SlotDefinition(9, 6, 1): tools 0-2, fertilizer 3-4, seeds 5-8 in; outputs 9-14; the capacitor 15.
    m!("enderio:farming_station", Farm, 1, "enderio:block_farm_station", None, None, None, false, Some(15), 16, crate::farm::INPUTS, crate::farm::OUTPUTS, Other),
    // TileCrafter: INPUT0-8, OUTPUT, the capacitor (.Simple: a fixed capacitor its screen doesn't show).
    m!("enderio:crafter", Crafter, 1, "enderio:block_crafter", None, None, None, false, Some(10), 11, crate::crafter::INPUTS, &[9], Other),
    m!("enderio:simple_crafter", Crafter, 0, "enderio:block_simple_crafter", None, None, None, false, None, 10, crate::crafter::INPUTS, &[9], Other),
    // TileInventoryPanel: SlotDefinition(0, 8, 11, 25, 21, 20): the grid 0-8, the result 9, the filter 10, the return
    // area 11-25; no energy (its power is Nutrient Distillation), no capacitor.
    m!("enderio:inventory_panel", InvPanel, 1, "", None, None, None, false, None, 26, crate::invpanel::PANEL_IN, crate::invpanel::PANEL_OUT, Other),
    // TileInventoryPanelSensor: SlotDefinition(0, 0, 0), its machine name's keys (intake 20, buffer 10,000, use 2), one
    // slot kept off the screen (a menu needs one).
    m!("enderio:inventory_panel_sensor", InvSensor, 1, "enderio:block_inventory_panel_sensor", None, None, None, false, None, 1, &[], &[], Other),
    // TileNiard: the input container, the emptied one, the capacitor.
    m!("enderio:niard", Niard, 1, "enderio:block_niard", None, None, None, false, Some(2), 3, &[0], &[1], Other),
];

const BUF_SLOTS: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8];

pub(crate) fn mach(id: &str) -> Option<&'static Mach> {
    MACHINES.iter().find(|m| m.id == id)
}

/// STIRLING_POWER_EFFICIENCY: both Stirlings read the normal one's (getBurnEfficiency).
const STIRLING_EFFICIENCY: &str = "enderio:block_stirling_generator/efficiency";

pub(crate) fn top_of(id: &str) -> Option<&'static str> {
    match id {
        "enderio:enhanced_alloy_smelter" => Some("enderio:enhanced_alloy_smelter_top"),
        "enderio:enhanced_sag_mill" => Some("enderio:enhanced_sag_mill_top"),
        "enderio:enhanced_combustion_generator" => Some("enderio:enhanced_combustion_generator_top"),
        "enderio:enhanced_vat" => Some("enderio:enhanced_vat_top"),
        "enderio:enhanced_wired_charger" => Some("enderio:enhanced_wired_charger_top"),
        _ => None,
    }
}

pub(crate) fn bottom_of(top: &str) -> Option<&'static str> {
    MACHINES.iter().map(|m| m.id).find(|id| top_of(id) == Some(top))
}

pub(crate) const TOPS: [&str; 5] = [
    "enderio:enhanced_alloy_smelter_top",
    "enderio:enhanced_sag_mill_top",
    "enderio:enhanced_combustion_generator_top",
    "enderio:enhanced_vat_top",
    "enderio:enhanced_wired_charger_top",
];

impl Mach {
    pub(crate) fn key(&self, short: &str) -> String {
        if self.id == crate::power::CREATIVE_BUFFER {
            // CREATIVE_BUFFER_POWER_*: intake_creative, buffer_creative, use_creative.
            return format!("{}/{short}_creative", self.keys);
        }
        format!("{}/{short}", self.keys)
    }
    pub(crate) fn use_key(&self) -> String {
        self.key(if self.kind.generator() { "gen" } else { "use" })
    }
    /// The machine's sound loop: event, volume, and the file's length in ticks (it is played again then).
    pub(crate) fn sound(&self) -> Option<(&'static str, f32, i32)> {
        match self.kind {
            Kind::Sag => Some(("enderio:machine.sagmill", 0.125, 272)),
            Kind::Stirling => Some(("enderio:generator.stirling", 1.0, 199)),
            // TileVat: volume x 0.3 at pitch 0.3 (176 ticks of sound, played 1/0.3 slower).
            Kind::Vat => Some(("enderio:machine.vat", 0.3, 587)),
            Kind::Slice => Some(("enderio:machine.slicensplice", 1.0, 232)),
            // TileSoulBinder: its pitch is drawn per play (machines2::soul_pitch).
            Kind::Soul => Some(("enderio:machine.soulbinder", 1.0, 165)),
            _ => None,
        }
    }
    /// The input slots side IO and automation reach (the simple SAG mill has no ball slot).
    pub(crate) fn io_inputs(&self) -> Vec<usize> {
        self.inputs.iter().copied().filter(|s| !(self.kind == Kind::Sag && self.level == 0 && *s == 1)).collect()
    }
}

// ---- Capacitor and energy

/// The raw `capacitorData` field (getMaxUsage reads it): BASIC without a slot, the slot's data, or NONE.
pub(crate) fn raw_cap(e: &Fields, m: &Mach) -> Cap {
    match m.cap {
        None => Cap::basic(),
        Some(s) => e.items.get(s).cloned().flatten().and_then(|st| cap_of(&st)).unwrap_or_else(Cap::none),
    }
}

/// getCapacitorData: the raw data, one level up on an enhanced machine.
pub(crate) fn cap_data(e: &Fields, m: &Mach) -> Cap {
    let raw = raw_cap(e, m);
    // TileWiredCharger.Enhanced keeps the level (only its top face is NONE).
    if m.enhanced && m.kind != Kind::Charger { raw.increased(1.0) } else { raw }
}

pub(crate) fn energy_of(n: &Compound) -> i32 {
    gi(n, "energy", 0).max(0)
}

pub(crate) fn energy(e: &Fields) -> i32 {
    energy_of(&e.nbt)
}

pub(crate) fn set_energy(e: &mut Fields, v: i32, max: i32) {
    si(&mut e.nbt, "energy", v.clamp(0, max.max(0)));
}

pub(crate) fn max_energy(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    c.int(&m.key("buffer"), &cap_data(e, m))
}

pub(crate) fn power_use(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    // TilePoweredSpawner.getPowerUsePerTick: times the mob's cost multiplier.
    crate::mobs::cost_scaled(e, m, c.int(&m.use_key(), &raw_cap(e, m)))
}

pub(crate) fn power_loss(c: &Caches, e: &Fields, m: &Mach) -> f32 {
    m.loss.map_or(0.0, |k| c.float(k, &cap_data(e, m)))
}

pub(crate) fn intake(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    // TilePoweredSpawner.getMaxEnergyRecieved: times the mob's cost multiplier.
    crate::mobs::cost_scaled(e, m, c.int(&m.key("intake"), &cap_data(e, m)))
}

pub(crate) fn efficiency(c: &Caches, e: &Fields, m: &Mach) -> f32 {
    // LEGACY_ENERGY_EFFICIENCY is 1 FIXED.
    m.efficiency.map_or(1.0, |k| c.float(k, &cap_data(e, m)))
}

/// getBurnEfficiency at a capacitor's data.
pub(crate) fn burn_efficiency(c: &Caches, cap: &Cap) -> f32 {
    c.float(STIRLING_EFFICIENCY, cap)
}

// ---- The task (PoweredTask), kept as `currentTask`

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Task {
    /// 0 alloying, 1 the furnace (VanillaSmeltingRecipe), 2 SAG milling, 3-6 the phase-2 machines.
    pub kind: i32,
    pub recipe: String,
    pub used: f32,
    pub required: f32,
    pub seed: i64,
    pub out_mult: f32,
    pub chance_mult: f32,
    /// The furnace's batch (1-3) and the item it smelts.
    pub batch: u32,
    pub item: String,
    /// The results worked out at the start from the inputs it took (soul binder, slice'n'splice, painter), and the
    /// vat's fluids (in, out, the out mB).
    pub results: Vec<ItemStack>,
    pub fluid_in: String,
    pub fluid_out: String,
    pub out_mb: i32,
}

impl Task {
    pub(crate) fn new(kind: i32, recipe: &str, required: f32, seed: i64) -> Task {
        Task {
            kind,
            recipe: recipe.to_owned(),
            used: 0.0,
            required,
            seed,
            out_mult: 1.0,
            chance_mult: 1.0,
            batch: 1,
            item: String::new(),
            results: Vec::new(),
            fluid_in: String::new(),
            fluid_out: String::new(),
            out_mb: 0,
        }
    }
    pub(crate) fn progress(&self) -> f32 {
        if self.required <= 0.0 { 1.0 } else { (self.used / self.required).clamp(0.0, 1.0) }
    }
    pub(crate) fn done(&self) -> bool {
        self.used >= self.required
    }
}

/// The task's result stacks are kept as `{id, count, components}` without a host (ids by the item maps).
fn stack_c(s: &ItemStack) -> Compound {
    let mut c = Compound::new();
    ss(&mut c, "id", sid(s));
    si(&mut c, "count", s.count() as i32);
    if let Some(comp) = s.components() {
        c.insert(js("components"), Tag::Compound(Compound::from(comp)));
    }
    c
}

fn c_stack(c: &Compound) -> Option<ItemStack> {
    let mut s = new_stack(&gs(c, "id")?, gi(c, "count", 1).max(1) as u32)?;
    if let Some(comp) = gc(c, "components") {
        let _ = s.set_components(comp.clone());
    }
    Some(s)
}

pub(crate) fn task(e: &Fields) -> Option<Task> {
    let t = gc(&e.nbt, "currentTask")?;
    Some(Task {
        kind: gi(t, "kind", 0),
        recipe: gs(t, "recipeUid").unwrap_or_default(),
        used: gf(t, "usedEnergy", 0.0),
        required: gf(t, "requiredEnergy", 0.0),
        seed: gl(t, "seed"),
        out_mult: gf(t, "chance1", 1.0),
        chance_mult: gf(t, "chance2", 1.0),
        batch: gi(t, "batch", 1).max(1) as u32,
        item: gs(t, "item").unwrap_or_default(),
        results: glist(t, "results").iter().filter_map(|x| if let Tag::Compound(c) = x { c_stack(c) } else { None }).collect(),
        fluid_in: gs(t, "fluidIn").unwrap_or_default(),
        fluid_out: gs(t, "fluidOut").unwrap_or_default(),
        out_mb: gi(t, "outMb", 0),
    })
}

pub(crate) fn set_task(e: &mut Fields, t: Option<&Task>) {
    match t {
        None => rm(&mut e.nbt, "currentTask"),
        Some(t) => {
            let mut c = Compound::new();
            si(&mut c, "kind", t.kind);
            ss(&mut c, "recipeUid", &t.recipe);
            sf(&mut c, "usedEnergy", t.used);
            sf(&mut c, "requiredEnergy", t.required);
            sl(&mut c, "seed", t.seed);
            sf(&mut c, "chance1", t.out_mult);
            sf(&mut c, "chance2", t.chance_mult);
            si(&mut c, "batch", t.batch as i32);
            ss(&mut c, "item", &t.item);
            if !t.results.is_empty() {
                c.insert(js("results"), Tag::List(t.results.iter().map(|s| Tag::Compound(stack_c(s))).collect()));
            }
            if !t.fluid_out.is_empty() {
                ss(&mut c, "fluidIn", &t.fluid_in);
                ss(&mut c, "fluidOut", &t.fluid_out);
                si(&mut c, "outMb", t.out_mb);
            }
            sc(&mut e.nbt, "currentTask", c);
        }
    }
}

// ---- Alloying (base/recipe/Recipe.java, BasicManyToOneRecipe, AlloyRecipeManager)

pub(crate) fn slot_stacks(e: &Fields, slots: &[usize]) -> Vec<Option<ItemStack>> {
    slots.iter().map(|s| e.items.get(*s).cloned().flatten()).collect()
}

fn distinct(stacks: &[Option<ItemStack>]) -> bool {
    let ids: Vec<ItemKey> = stacks.iter().flatten().map(ItemStack::item).collect();
    (0..ids.len()).all(|a| (a + 1..ids.len()).all(|b| ids[a] != ids[b]))
}

/// Recipe.isInputForRecipe: every stack is an input of the recipe, each credited to the first still-open input it
/// fits (its whole count), and every input filled.
fn alloy_matches(host: &dyn Host, r: &AlloyRecipe, stacks: &[Option<ItemStack>]) -> bool {
    if stacks.iter().all(Option::is_none) {
        return false;
    }
    if stacks.iter().flatten().any(|s| !r.inputs.iter().any(|(i, _)| i.test(host, s))) {
        return false;
    }
    if r.dedupe && !distinct(stacks) {
        return false;
    }
    let mut open: Vec<(usize, i64)> = r.inputs.iter().enumerate().map(|(i, (_, c))| (i, i64::from(*c))).collect();
    for s in stacks.iter().flatten() {
        let Some(at) = open.iter().position(|(i, _)| r.inputs[*i].0.test(host, s)) else { return false };
        open[at].1 -= i64::from(s.count());
        if open[at].1 <= 0 {
            open.remove(at);
        }
    }
    open.is_empty()
}

/// BasicManyToOneRecipe.isValidRecipeComponents: each stack fits a different input.
fn alloy_components(host: &dyn Host, r: &AlloyRecipe, stacks: &[Option<ItemStack>]) -> bool {
    if r.dedupe && !distinct(stacks) {
        return false;
    }
    let mut left: Vec<usize> = (0..r.inputs.len()).collect();
    for s in stacks.iter().flatten() {
        let Some(at) = left.iter().position(|i| r.inputs[*i].0.test(host, s)) else { return false };
        left.remove(at);
    }
    true
}

/// getQuantitiesConsumed: each input in order takes what it needs from the slots in order.
fn alloy_consumed(host: &dyn Host, r: &AlloyRecipe, stacks: &[Option<ItemStack>]) -> Vec<(usize, u32)> {
    let mut avail: Vec<u32> = stacks.iter().map(|s| s.as_ref().map_or(0, ItemStack::count)).collect();
    let mut out = Vec::new();
    for (ing, count) in &r.inputs {
        let mut need = *count;
        for (i, s) in stacks.iter().enumerate() {
            let Some(s) = s else { continue };
            if avail[i] == 0 || !ing.test(host, s) {
                continue;
            }
            let take = need.min(avail[i]);
            need -= take;
            avail[i] -= take;
            out.push((i, take));
            if need == 0 {
                break;
            }
        }
    }
    out
}

pub(crate) fn alloy_recipe<'a>(host: &dyn Host, c: &'a Caches, stacks: &[Option<ItemStack>]) -> Option<&'a AlloyRecipe> {
    c.alloys().find(|r| alloy_matches(host, r, stacks))
}

/// VanillaSmeltingRecipe.isRecipe: every stack smelts, all to the same result.
fn furnace_matches(host: &dyn Host, stacks: &[Option<ItemStack>]) -> Option<(ItemStack, String)> {
    let mut out: Option<(ItemStack, String)> = None;
    for s in stacks.iter().flatten() {
        let (r, _) = smelt(host, s)?;
        match &out {
            None => out = Some((r, sid(s).to_owned())),
            Some((o, _)) if same(o, &r) => {}
            Some(_) => return None,
        }
    }
    out
}

/// getNumInputs: up to 3 of the stacks that smelt.
fn furnace_batch(host: &dyn Host, stacks: &[Option<ItemStack>]) -> u32 {
    stacks.iter().flatten().filter(|s| smelt(host, s).is_some()).map(ItemStack::count).sum::<u32>().min(3)
}

/// OperatingMode (ALL, ALLOY, FURNACE) of an alloy smelter: its profile's, or `mode` when it may switch.
pub(crate) fn alloy_mode(e: &Fields, m: &Mach) -> i32 {
    match m.profile() {
        Profile::SimpleAlloy | Profile::AlloyOnly => 1,
        Profile::SimpleFurnace | Profile::FurnaceOnly => 2,
        _ => gi(&e.nbt, "mode", 0).clamp(0, 2),
    }
}

/// isMachineItemValidForSlot, for each machine.
pub(crate) fn valid_for_slot(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    if Some(slot) == m.cap {
        return cap_of(stack).is_some();
    }
    match m.kind {
        Kind::Alloy => {
            if !m.inputs.contains(&slot) {
                return false;
            }
            if e.items.get(slot).cloned().flatten().is_some_and(|s| s.same_item(stack)) {
                return true;
            }
            let mode = alloy_mode(e, m);
            if mode != 2 {
                let mut st = slot_stacks(e, m.inputs);
                st[slot] = Some(stack.clone());
                if c.alloys().any(|r| alloy_components(host, r, &st)) {
                    return true;
                }
            }
            if mode != 1 {
                for &i in m.inputs {
                    if i != slot && e.items.get(i).cloned().flatten().is_some_and(|s| !s.same_item(stack)) {
                        return false;
                    }
                }
                if smelt(host, stack).is_some() {
                    return true;
                }
            }
            false
        }
        Kind::Sag => match slot {
            0 => c.sag.iter().any(|r| r.input.test(host, stack)),
            1 => m.level > 0 && c.ball(sid(stack)).is_some(),
            _ => false,
        },
        Kind::Stirling => slot == 0 && burn_time(host, stack) > 0 && (m.level > 0 || remainder(host, stack).is_none()),
        Kind::Buffer | Kind::Hopper | Kind::LavaGen | Kind::Monitor => crate::power::valid_for_slot(host, e, m, slot, stack),
        Kind::Transceiver => crate::transceiver::valid_for_slot(slot),
        Kind::Niard => crate::niard::valid_for_slot(slot, stack),
        Kind::Spawner | Kind::CreativeSpawner | Kind::KillerJoe => crate::mobs::valid_for_slot(host, e, m, slot, stack),
        k if k.world() => crate::obelisk::valid_for_slot(host, e, m, slot, stack),
        Kind::Farm | Kind::Crafter => crate::automation::valid_for_slot(host, c, e, m, slot, stack),
        Kind::InvPanel | Kind::InvSensor => crate::invpanel::valid_for_slot(m, slot, stack),
        _ => machines2::valid_for_slot(host, c, e, m, slot, stack),
    }
}

/// The most a slot holds of `stack` (the item's limit, a phase-2 slot's own limit, 1 for the capacitor).
pub(crate) fn slot_most(host: &dyn Host, m: &Mach, slot: usize, stack: &ItemStack) -> u32 {
    let own = max_stack(host, stack);
    if Some(slot) == m.cap || (m.kind == Kind::Vacuum && slot == crate::vacuum::FILTER_SLOT) {
        return 1;
    }
    machines2::slot_limit(m, slot).map_or(own, |l| l.min(own))
}

/// [`slot_most`] with the machine's own fields: a limit that reads them (the transceiver's "Limit to single items", the
/// farm's seed slots by its capacitor, the crafter's inputs by its buffering mode).
pub(crate) fn slot_most_e(host: &dyn Host, m: &Mach, e: &Fields, slot: usize, stack: &ItemStack) -> u32 {
    let mut most = slot_most(host, m, slot, stack);
    if m.kind == Kind::Transceiver && Some(slot) != m.cap {
        most = most.min(crate::transceiver::limit_of(e));
    }
    crate::automation::slot_limit(e, m, slot).map_or(most, |l| l.min(most))
}

/// [`slot_most`] for no item in particular (NeoForge's general slot capacity): the slot's own limit, else the
/// largest stack any item has (`Item.ABSOLUTE_MAX_STACK_SIZE`).
pub(crate) fn slot_most_general(m: &Mach, slot: usize) -> u32 {
    if Some(slot) == m.cap || (m.kind == Kind::Vacuum && slot == crate::vacuum::FILTER_SLOT) {
        return 1;
    }
    machines2::slot_limit(m, slot).map_or(99, |l| l.min(99))
}

// ---- Results (PoweredTask.getCompletedResult, AbstractMachineRecipe.getCompletedResult)

fn sag_roll(r: &SagRecipe, seed: i64, chance_mult: f32) -> Vec<ItemStack> {
    let mut rand = LegacyRandomSource::new(seed);
    let mut out = Vec::new();
    for (stack, chance) in &r.outputs {
        let mut n = 0;
        for _ in 0..stack.count() {
            if rand.next_float() < chance * chance_mult {
                n += 1;
            }
        }
        if let Some(s) = with_count(stack, n) {
            out.push(s);
        }
    }
    out
}

pub(crate) fn task_results(host: &dyn Host, c: &Caches, t: &Task) -> Vec<ItemStack> {
    match t.kind {
        0 => c.alloy_by_uid(&t.recipe).map(|r| vec![r.output.clone()]).unwrap_or_default(),
        3..=6 => t.results.clone(),
        1 => new_stack(&t.item, 1)
            .and_then(|s| smelt(host, &s))
            .and_then(|(r, _)| with_count(&r, r.count() * t.batch))
            .map(|s| vec![s])
            .unwrap_or_default(),
        _ => {
            let Some(r) = c.sag_by_uid(&t.recipe) else { return Vec::new() };
            let mut rand = LegacyRandomSource::new(t.seed);
            let cm = if r.bonus.chances() { t.chance_mult } else { 1.0 };
            let mut out = sag_roll(r, rand.next_long(), cm);
            if r.bonus.multiply() {
                let mut mul = t.out_mult - 1.0;
                while mul > 0.0 {
                    if rand.next_float() < mul {
                        out.extend(sag_roll(r, rand.next_long(), cm));
                    }
                    mul -= 1.0;
                }
            }
            out
        }
    }
}

/// mergeItemResult: top up equal stacks, then the first empty slot; the count merged, 0 when it didn't all fit.
pub(crate) fn merge_item(host: &dyn Host, item: &ItemStack, outs: &mut [Option<ItemStack>]) -> u32 {
    let mut left = item.count();
    let mut free = None;
    for (i, o) in outs.iter_mut().enumerate() {
        match o {
            Some(s) => {
                if s.is_stackable_with(item) {
                    let n = max_stack(host, s).saturating_sub(s.count()).min(left);
                    if n > 0 {
                        let _ = s.grow(n);
                        left -= n;
                    }
                    if left == 0 {
                        return item.count();
                    }
                }
            }
            None => {
                if free.is_none() {
                    free = Some(i);
                }
            }
        }
    }
    match free {
        Some(i) => {
            outs[i] = with_count(item, left);
            item.count()
        }
        None => 0,
    }
}

// ---- Shared state

#[derive(Default)]
pub(crate) struct State {
    /// Blocks whose neighbours changed: redstone, receptors, displays are looked at again (by dimension).
    pub dirty: HashSet<(String, Pos)>,
    /// Who has which machine's screen open (for the smelting XP, the enchanter), and who took from an output slot.
    pub open: HashMap<u128, Pos>,
    pub taken: Vec<(u128, Pos)>,
    /// The item a machine or bank broken by a player becomes (made when the break began, its slots then emptied so
    /// nothing spills), until `block_drops` hands it out.
    pub made: HashMap<(String, Pos), ItemStack>,
    /// A machine or bank whose block item the loot kept on a removal that was not a player's break (an explosion's
    /// 1 / size, `/setblock … destroy`): its position and dimension, until its block entity leaves.
    pub survived: HashMap<Pos, String>,
    /// Those block entities as they left (`pre_remove_side_effects`), made into their items on the next server tick,
    /// which has the host the item data needs.
    pub left: Vec<(String, Pos, String, Fields)>,
    /// Blocks to take away on the next server tick (a hook amid a block's change can't set blocks), with a drop.
    pub removals: Vec<(String, Pos, String, Option<ItemStack>)>,
    /// Blocks to set on the next server tick (the enhanced machines' tops).
    pub placements: Vec<(String, Pos, String)>,
    /// What a machine item being placed carries, by player (from use_on), then by position (from entity_place); its
    /// block entity reads it on its first tick. With the placer's yaw.
    pub placing_item: HashMap<u128, (ItemStack, f32)>,
    pub placing: HashMap<(String, Pos), (ItemStack, f32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(crate) fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

pub(crate) fn mark_dirty(dim: &str, pos: Pos) {
    with_state(|s| {
        s.dirty.insert((dim.to_owned(), pos));
    });
}

pub(crate) fn mark_around(dim: &str, pos: Pos) {
    with_state(|s| {
        s.dirty.insert((dim.to_owned(), pos));
        for d in 0..6 {
            s.dirty.insert((dim.to_owned(), step(pos, d)));
        }
    });
}

fn take_dirty(dim: &str, pos: Pos) -> bool {
    with_state(|s| s.dirty.remove(&(dim.to_owned(), pos)))
}

pub(crate) fn level_of(host: &dyn Host) -> Option<LevelRef> {
    host.level(host.dimension())
}

pub(crate) fn next_long(host: &mut dyn ServerHost) -> i64 {
    let level = level_of(&*host);
    level.and_then(|l| level_random(host, l, |r| r.next_long())).unwrap_or_else(|| {
        LegacyRandomSource::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64)).next_long()
    })
}

pub(crate) fn next_float(host: &mut dyn ServerHost) -> f32 {
    let level = level_of(&*host);
    level.and_then(|l| level_random(host, l, |r| r.next_float())).unwrap_or(0.5)
}

pub(crate) fn next_double(host: &mut dyn ServerHost) -> f64 {
    let level = level_of(&*host);
    level.and_then(|l| level_random(host, l, |r| r.next_double())).unwrap_or(0.5)
}

/// shouldDoWorkThisTick(interval): the machine's own phase.
pub(crate) fn work(e: &Fields, interval: i32) -> bool {
    (gi(&e.nbt, "hz_t", 0) + gi(&e.nbt, "hz_off", 0)).rem_euclid(interval) == 0
}

// ---- The block entity's declarations

pub(crate) fn container(m: &Mach) -> ModContainer {
    // LegacyMachineWrapper: inputs in, outputs out; never the capacitor. The faces' IO modes are `MachineItems`'.
    let io: Vec<usize> = if m.kind == Kind::Enchanter {
        Vec::new()
    } else {
        let mut v: Vec<usize> = m.io_inputs().into_iter().chain(m.outputs.iter().copied()).collect();
        // The vacuum chest's slots are INOUT: once each.
        v.sort_unstable();
        v.dedup();
        v
    };
    let outputs = if m.kind == Kind::Stirling { vec![0] } else { m.outputs.to_vec() };
    // The capacitor slot is an input for commands (/item); automation reaches the slots through `MachineItems`.
    let mut inputs = m.inputs.to_vec();
    inputs.extend(m.cap);
    ModContainer { slots: m.slots, faces: std::array::from_fn(|_| io.clone()), inputs, outputs, insert_rules: Vec::new(), menu: Some(m.id.to_owned()) }
}

// ---- The tick

pub(crate) fn tick(host: &mut dyn ServerHost, pos: Pos, m: &'static Mach, e: &mut Fields) {
    let c = caches(&*host);
    let Some(level) = level_of(&*host) else { return };
    let dim = host.dimension().to_owned();
    if e.items.len() < m.slots {
        e.items.resize(m.slots, None);
    }
    if e.data.len() < DATA_SLOTS {
        e.data.resize(DATA_SLOTS, 0);
    }
    // A machine item placed this tick: its kept NBT (readCustomNBT).
    if let Some((stack, yaw)) = with_state(|s| s.placing.remove(&(dim.clone(), pos))) {
        read_item_data(&*host, &stack, m, e);
        crate::mobs::placed_yaw(e, m, yaw);
    }
    let t = gi(&e.nbt, "hz_t", 0); // the game time (tick_copy)
    if !has(&e.nbt, "hz_off") {
        // checkOffset = (int)(Math.random() * 20)
        let off = (next_float(host) * 20.0) as i32;
        si(&mut e.nbt, "hz_off", off);
    }
    // The per-face intake of the last tick (receiveEnergy's SOFT guard) starts again.
    rm(&mut e.nbt, "hz_rx_f");
    let max = max_energy(&c, e, m);
    let now = energy(e);
    if now > max {
        set_energy(e, now, max);
    }
    // 1. Redstone, when dirty (a neighbour changed, the mode changed, or never checked).
    if take_dirty(&dim, pos) || !has(&e.nbt, "redstoneCheckPassed") || gi(&e.nbt, "hz_rs", 0) != 0 {
        let signal = level.best_neighbor_signal(&*host, pos).unwrap_or(0);
        let passed = condition_met(gi(&e.nbt, "redstoneControlMode", 0), signal);
        si(&mut e.nbt, "redstoneCheckPassed", i32::from(passed));
        si(&mut e.nbt, "hz_rs", 0);
    }
    let passed = gi(&e.nbt, "redstoneCheckPassed", 1) != 0;
    // XP for what a player took from the output (SlotSmelter.onTake).
    if m.kind == Kind::Alloy {
        award_xp(host, &c, pos, e);
    }
    // 2. Side IO: every 5 ticks, each move again every 20 (the same phase).
    if work(e, 5) && work(e, 20) {
        // TileBuffer.doPush / doPull of the creative buffer: its inventory is put back after (pulled items vanish,
        // pushed ones stay).
        let keep = (m.id == crate::power::CREATIVE_BUFFER).then(|| e.items.clone());
        side_io(host, &c, level, pos, e, m);
        if let Some(k) = keep {
            e.items = k;
        }
    }
    // 3. Tasks.
    match m.kind {
        Kind::Alloy | Kind::Sag => process_tasks(host, &c, pos, e, m, passed),
        Kind::Stirling => stirling_tick(host, &c, level, pos, e, m, passed),
        Kind::Buffer | Kind::Hopper | Kind::LavaGen | Kind::Monitor => crate::power::tick(host, &c, level, pos, e, m, passed),
        Kind::Transceiver => crate::transceiver::tick(host, &c, level, pos, e, m, passed),
        Kind::Niard => crate::niard::tick(host, &c, level, pos, e, m, passed),
        Kind::Spawner | Kind::CreativeSpawner | Kind::KillerJoe => crate::mobs::tick(host, &c, level, pos, e, m, passed),
        k if k.world() => crate::obelisk::tick(host, &c, level, pos, e, m, passed),
        Kind::Farm | Kind::Crafter => crate::automation::tick(host, &c, level, pos, e, m, passed),
        Kind::InvPanel | Kind::InvSensor => crate::invpanel::tick(host, level, pos, e, m),
        _ => machines2::tick(host, &c, level, pos, e, m, passed),
    }
    // 4. The loss (AbstractPoweredMachineEntity.doUpdate after the rest).
    lose_power(&c, e, m);
    if m.kind == Kind::Alloy {
        let n = e.items.get(3).cloned().flatten().map_or(0, |s| s.count());
        si(&mut e.nbt, "hz_out", n as i32);
    }
    let active = is_active(e, m);
    active_state(host, pos, e, active);
    if let Some((sound, volume, period)) = m.sound() {
        let left = gi(&e.nbt, "hz_snd", 0);
        if active {
            if left <= 0 {
                let pitch = match m.kind {
                    Kind::Soul => machines2::soul_pitch(host),
                    Kind::Vat => 0.3,
                    _ => 1.0,
                };
                level.play_sound(host, sound, centre(pos), SoundSource::Blocks, volume, pitch, None);
                let period = if m.kind == Kind::Soul { (period as f32 / pitch).round() as i32 } else { period };
                si(&mut e.nbt, "hz_snd", period);
            } else {
                si(&mut e.nbt, "hz_snd", left - 1);
            }
        } else if left != 0 {
            si(&mut e.nbt, "hz_snd", 0);
        }
    }
    machines2::screen_flags(host, e, m);
    fill_machine_data(&*host, &c, e, m);
    if std::env::var_os("EIO_DEBUG_DATA").is_some() && t % 100 == 0 {
        eprintln!("[eio] {pos:?} {} data {:?}", m.id, &e.data[..12.min(e.data.len())]);
    }
}

/// isActive: a task under way with power and redstone; a Stirling while it burns.
pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    match m.kind {
        Kind::Stirling => gi(&e.nbt, "burnTime", 0) > 0,
        Kind::Combustion | Kind::Zombie => gi(&e.nbt, "active", 0) != 0,
        // TileNiard.isActive: never.
        Kind::Enchanter | Kind::Tank | Kind::Charger | Kind::Niard => false,
        Kind::Buffer | Kind::Hopper | Kind::LavaGen | Kind::Monitor => crate::power::is_active(e, m),
        Kind::Transceiver => crate::transceiver::is_active(e),
        Kind::Spawner | Kind::CreativeSpawner | Kind::KillerJoe => crate::mobs::is_active(e, m),
        k if k.world() => crate::obelisk::is_active(e, m),
        Kind::Farm | Kind::Crafter => crate::automation::is_active(e, m),
        Kind::InvPanel | Kind::InvSensor => crate::invpanel::is_active(e, m),
        _ => task(e).is_some() && energy(e) > 0 && gi(&e.nbt, "redstoneCheckPassed", 1) != 0,
    }
}

/// The client's smoothing (updateEntityClient): the `active` state turns on after more than 4 ticks and off after
/// more than 20 of the other answer; set from the server here.
pub(crate) fn active_state(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, active: bool) {
    let shown = gi(&e.nbt, "hz_shown", 0) != 0;
    if active == shown {
        si(&mut e.nbt, "hz_flip", 0);
        return;
    }
    let n = gi(&e.nbt, "hz_flip", 0) + 1;
    if (active && n > 4) || (!active && n > 20) {
        si(&mut e.nbt, "hz_shown", i32::from(active));
        si(&mut e.nbt, "hz_flip", 0);
        set_prop(host, pos, "active", if active { "true" } else { "false" });
    } else {
        si(&mut e.nbt, "hz_flip", n);
    }
}

/// losePower: under 1 µI/t, 1 µI every so often by an accumulator; from 1 up, whole µI.
pub(crate) fn lose_power(c: &Caches, e: &mut Fields, m: &Mach) {
    let loss = power_loss(c, e, m);
    if loss <= 0.0 {
        return;
    }
    let max = max_energy(c, e, m);
    let stored = energy(e);
    if loss < 1.0 {
        let mut partial = gf(&e.nbt, "partialEnergyLoss", 0.0);
        if partial < loss {
            if stored <= 0 {
                sf(&mut e.nbt, "partialEnergyLoss", 0.0);
                return;
            }
            set_energy(e, stored - 1, max);
            partial += 1.0;
        }
        partial -= loss;
        sf(&mut e.nbt, "partialEnergyLoss", partial);
    } else {
        let used = (stored as f32).min(loss) as i32;
        if used > 0 {
            set_energy(e, stored - used, max);
        }
    }
}

/// usePower(want): what there is, up to `want`; the SAG mill wears its ball by what was used.
pub(crate) fn use_power(c: &Caches, e: &mut Fields, m: &Mach, want: i32) -> i32 {
    let max = max_energy(c, e, m);
    let stored = energy(e);
    let used = stored.min(want).max(0);
    set_energy(e, stored - used, max);
    if m.kind == Kind::Sag {
        wear_ball(c, e, used);
    }
    used
}

/// TileSagMill.usePower: the ball in use wears by the energy used; a worn one is replaced from slot 1 at once.
fn wear_ball(c: &Caches, e: &mut Fields, used: i32) {
    let Some(t) = task(e) else { return };
    if t.kind != 2 || !c.sag_by_uid(&t.recipe).is_some_and(|r| r.bonus != Bonus::None) {
        return;
    }
    if gc(&e.nbt, "grindingBall").is_some() {
        let mut u = gi(&e.nbt, "grindingBallDurabilityUsed", 0) + used;
        let max = gi(&e.nbt, "grindingBallDurabilityMax", 0);
        if u >= max {
            u -= max;
            si(&mut e.nbt, "grindingBallDurabilityMax", 0);
            rm(&mut e.nbt, "grindingBall");
        }
        si(&mut e.nbt, "grindingBallDurabilityUsed", u);
    }
    if gc(&e.nbt, "grindingBall").is_none() {
        let Some(st) = e.items.get(1).cloned().flatten() else { return };
        let Some(b) = c.ball(sid(&st)).cloned() else { return };
        let mut ball = Compound::new();
        ss(&mut ball, "item", &b.item);
        sf(&mut ball, "grindingMultiplier", b.grinding);
        sf(&mut ball, "chanceMultiplier", b.chance);
        sf(&mut ball, "powerMultiplier", b.power);
        si(&mut ball, "durationMJ", b.durability);
        sc(&mut e.nbt, "grindingBall", ball);
        si(&mut e.nbt, "grindingBallDurabilityMax", b.durability);
        shrink(&mut e.items[1], 1);
    }
}

pub(crate) fn ball_loaded(e: &Fields) -> Option<(f32, f32, f32)> {
    let b = gc(&e.nbt, "grindingBall")?;
    Some((gf(b, "grindingMultiplier", 1.0), gf(b, "chanceMultiplier", 1.0), gf(b, "powerMultiplier", 1.0)))
}

/// AbstractPoweredTaskEntity.processTasks.
pub(crate) fn process_tasks(host: &mut dyn ServerHost, c: &Caches, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    if !passed {
        return;
    }
    // TileSliceAndSplice: without both tools no task starts and none goes on.
    if !machines2::can_work(&*host, e, m) {
        return;
    }
    // checkProgress
    if let Some(mut t) = task(e)
        && energy(e) > 0
    {
        if !t.done() {
            let want = power_use(c, e, m);
            let eff = efficiency(c, e, m);
            let used = use_power(c, e, m, want);
            machines2::power_used(host, e, m, want);
            t = task(e).unwrap_or(t);
            t.used += used as f32 * eff;
            set_task(e, Some(&t));
            // shouldDoubleTick (enhanced): the level times this tick's use over the task's energy.
            if let Some(key) = m.double_op {
                let chance = f64::from(cap_data(e, m).unscaled(key)) * (f64::from(want) / f64::from(t.required.max(1.0)));
                if next_double(host) < chance {
                    let used = use_power(c, e, m, want);
                    machines2::power_used(host, e, m, want);
                    t = task(e).unwrap_or(t);
                    t.used += used as f32 * eff;
                    set_task(e, Some(&t));
                }
            }
        }
        if t.done() {
            task_complete(host, c, e, m, &t);
        }
    }
    let inputs = slot_stacks(e, m.inputs);
    if task(e).is_some() || energy(e) <= 0 || inputs.iter().all(Option::is_none) {
        return;
    }
    if gi(&e.nbt, "hz_failed", 0) != 0 {
        let n = gi(&e.nbt, "hz_since", 0) + 1;
        si(&mut e.nbt, "hz_since", n);
        // MachineConfig.sleepBetweenFailedTries (20)
        if n < crate::config::i32(crate::config::k::MACHINES_SLEEP_BETWEEN_FAILED_TRIES) {
            return;
        }
    }
    si(&mut e.nbt, "hz_since", 0);
    // theNextSeed: drawn once, kept until a task starts.
    let seed = if has(&e.nbt, "hz_seed") {
        gl(&e.nbt, "hz_seed")
    } else {
        let s = next_long(host);
        sl(&mut e.nbt, "hz_seed", s);
        s
    };
    let started = match next_task(&*host, c, e, m, seed) {
        Some((t, consumed)) if can_insert(&*host, c, e, m, &t) => {
            for (slot, n) in consumed {
                let s = m.inputs[slot];
                shrink(&mut e.items[s], n);
            }
            machines2::task_started(host, e, m, &t);
            set_task(e, Some(&t));
            rm(&mut e.nbt, "hz_seed");
            true
        }
        _ => false,
    };
    si(&mut e.nbt, "hz_failed", i32::from(!started));
    let _ = pos;
}

/// The task the inputs make now (canStartNextTask, createTask) and what starting it consumes, by input index.
fn next_task(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, seed: i64) -> Option<(Task, Vec<(usize, u32)>)> {
    let inputs = slot_stacks(e, m.inputs);
    match m.kind {
        Kind::Alloy => {
            let mode = alloy_mode(e, m);
            if mode != 2
                && let Some(r) = alloy_recipe(host, c, &inputs)
            {
                let t = Task::new(0, &r.uid, r.energy as f32, seed);
                return Some((t, alloy_consumed(host, r, &inputs)));
            }
            if mode != 1
                && let Some((_, item)) = furnace_matches(host, &inputs)
            {
                let batch = furnace_batch(host, &inputs);
                // RF_PER_ITEM: coal's 1600 ticks x 10 / 8.
                let mut t = Task::new(1, "VanillaSmeltingRecipe", (batch * 2000) as f32, seed);
                t.batch = batch;
                t.item = item;
                let mut left = 3u32;
                let mut consumed = Vec::new();
                for (i, s) in inputs.iter().enumerate() {
                    let Some(s) = s else { continue };
                    if left == 0 || smelt(host, s).is_none() {
                        continue;
                    }
                    let n = left.min(s.count());
                    consumed.push((i, n));
                    left -= n;
                }
                return Some((t, consumed));
            }
            None
        }
        Kind::Sag => {
            let s = inputs[0].clone()?;
            let r = c.sag.iter().find(|r| r.input.test(host, &s) && s.count() >= r.count)?;
            let mut t = Task::new(2, &r.uid, r.energy as f32, seed);
            // createTask: with a ball already in use (not the one in slot 1), its multipliers and power.
            if let Some((g, ch, p)) = ball_loaded(e).filter(|_| r.bonus.chances()) {
                t.out_mult = g;
                t.chance_mult = ch;
                t.required *= p;
            }
            Some((t, vec![(0, r.count)]))
        }
        Kind::Stirling => None,
        _ => machines2::next_task(host, c, e, m, seed),
    }
}

/// canInsertResult: the task's real results must all fit, and not every output slot may be full.
fn can_insert(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, t: &Task) -> bool {
    // canInsertResultFluid (the vat's output tank), the soul binder's XP.
    if !machines2::can_insert(e, m, t) {
        return false;
    }
    if m.outputs.is_empty() {
        return true;
    }
    let mut outs: Vec<Option<ItemStack>> = slot_stacks(e, m.outputs);
    if outs.iter().all(|o| o.as_ref().is_some_and(|s| s.count() >= max_stack(host, s))) {
        return false;
    }
    task_results(host, c, t).iter().all(|r| merge_item(host, r, &mut outs) != 0)
}

/// taskComplete: the last recipe (for XP), the results merged into the outputs.
fn task_complete(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, m: &Mach, t: &Task) {
    machines2::task_done(host, e, m, t);
    let last = if t.kind == 1 { format!("furnace:{}", t.item) } else { t.recipe.clone() };
    ss(&mut e.nbt, "lastCompletedRecipe", &last);
    let mut outs = slot_stacks(e, m.outputs);
    for r in task_results(&*host, c, t) {
        merge_item(&*host, &r, &mut outs);
    }
    for (i, s) in m.outputs.iter().enumerate() {
        e.items[*s] = outs[i].take();
    }
    set_task(e, None);
}

/// getExperienceForOutput through lastCompletedRecipe, paid as Util.giveExperience: whole points, and the fraction
/// as a chance.
fn award_xp(host: &mut dyn ServerHost, c: &Caches, pos: Pos, e: &mut Fields) {
    let takers = takers(pos);
    let before = gi(&e.nbt, "hz_out", 0);
    let out = e.items.get(3).cloned().flatten();
    let now = out.as_ref().map_or(0, |s| s.count() as i32);
    let Some(uuid) = takers.first().copied() else { return };
    let n = before - now;
    if n <= 0 {
        return;
    }
    let last = gs(&e.nbt, "lastCompletedRecipe").unwrap_or_default();
    let taken_item = out
        .as_ref()
        .map(|s| sid(s).to_owned())
        .or_else(|| c.alloy_by_uid(&last).map(|r| sid(&r.output).to_owned()))
        .unwrap_or_default();
    let xp = if let Some(item) = last.strip_prefix("furnace:") {
        new_stack(item, 1).and_then(|s| smelt(&*host, &s)).map_or(0.0, |(_, x)| x.min(1.0) * n as f32)
    } else if c.alloy_by_uid(&last).is_some() {
        // AlloyRecipeManager.getExperienceForOutput: the first recipe with that output, not times the count.
        c.alloys().find(|r| sid(&r.output) == taken_item).map_or(0.0, |r| r.exp)
    } else {
        0.0
    };
    let whole = xp.floor();
    let mut points = whole as u32;
    if next_float(host) < xp - whole {
        points += 1;
    }
    if points > 0
        && let Some(p) = host.player(uuid)
    {
        p.give_experience_points(host, points.min(i32::MAX as u32) as i32);
    }
}

// ---- The Stirling generator (TileStirlingGenerator.processTasks, AbstractGeneratorEntity, PowerDistributor)

fn stirling_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    let max = max_energy(c, e, m);
    let generated = power_use(c, e, m);
    let mut burn = gi(&e.nbt, "burnTime", 0);
    if burn > 0 {
        let stored = energy(e);
        if stored < max {
            set_energy(e, stored + generated, max);
        }
        burn -= 1;
        si(&mut e.nbt, "burnTime", burn);
    }
    // transmitEnergy: up to twice the generation (no send key), round robin over the faces that may output.
    let stored = energy(e);
    if stored > 0 {
        let sent = distribute(host, level, pos, e, stored.min(2 * generated));
        set_energy(e, stored - sent, max);
    }
    if passed && burn <= 0 && energy(e) < max
        && let Some(fuel) = e.items[0].clone()
    {
        let bt = stirling_burn_time(&*host, c, e, m, &fuel);
        if bt > 0 {
            si(&mut e.nbt, "burnTime", bt);
            si(&mut e.nbt, "totalBurnTime", bt);
            let lava = sid(&fuel) == "minecraft:lava_bucket";
            if lava != (gi(&e.nbt, "isLavaFired", 0) != 0) {
                si(&mut e.nbt, "isLavaFired", i32::from(lava));
            }
            let rest = remainder(&*host, &fuel);
            shrink(&mut e.items[0], 1);
            if let Some(r) = rest {
                if e.items[0].is_none() {
                    e.items[0] = Some(r);
                } else {
                    let at = centre(pos);
                    let _ = level.spawn_item(host, at[0], at[1], at[2], r, 10);
                }
            }
        }
    }
}

/// getBurnTime(item, maxUsage, data): vanilla burn time over the generation's step up, times the efficiency, a
/// fifth for fluid containers, over a fifteenth of the base generation; rounded.
pub(crate) fn stirling_burn_time(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, fuel: &ItemStack) -> i32 {
    let data = cap_data(e, m);
    let gen_key = m.use_key();
    let default = c.default_float(&gen_key);
    if default <= 0.0 {
        return 0;
    }
    let rate = c.int(&gen_key, &data) as f32;
    let mut base = burn_time(host, fuel) as f32 / (rate / default) * burn_efficiency(c, &data);
    if sid(fuel).ends_with("_bucket") {
        base /= 5.0;
    }
    (base / (default / 15.0)).round() as i32
}

/// PowerDistributor.transmitEnergy: each receptor offered the whole rest in turn, from where it stopped last tick;
/// through the receptors' ENERGY capability, in a transaction each.
pub(crate) fn distribute(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, mut available: i32) -> i32 {
    let modes = face_modes(&e.nbt);
    let receptors: Vec<usize> = (0..6)
        .filter(|&f| can_output(modes[f]))
        .filter(|&f| level.capability(host, &ENERGY, step(pos, f), Some(FACES[opposite(f)])).is_some())
        .collect();
    if receptors.is_empty() {
        return 0;
    }
    let mut at = gi(&e.nbt, "hz_rr", 0).max(0) as usize % receptors.len();
    let mut sent = 0;
    for _ in 0..receptors.len() {
        if available <= 0 {
            break;
        }
        let f = receptors[at];
        at = (at + 1) % receptors.len();
        let used = give_energy(host, level, step(pos, f), Some(FACES[opposite(f)]), available);
        sent += used;
        available -= used;
    }
    si(&mut e.nbt, "hz_rr", at as i32);
    sent
}

/// Puts up to `amount` into the ENERGY handler at `pos` (from its `side`), committed: what it took.
pub(crate) fn give_energy(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Option<Direction>, amount: i32) -> i32 {
    if amount <= 0 {
        return 0;
    }
    let Some(cap) = level.capability(host, &ENERGY, pos, side) else { return 0 };
    let took = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, amount as u32).unwrap_or(0).min(amount as u32))).unwrap_or(0);
    took as i32
}

// ---- Side IO (AbstractMachineEntity.doSideIo, AbstractInventoryMachineEntity.doPush/doPull, ItemTools.move)

fn side_io(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let modes = face_modes(&e.nbt);
    for f in 0..6 {
        if pulls(modes[f]) && (pull(host, c, level, pos, e, m, f) || machines2::fluid_pull(host, level, pos, e, m, f) || crate::obelisk::fluid_pull(host, level, pos, e, m, f)) {
            return;
        }
        if pushes(modes[f]) && (push(host, level, pos, e, m, f) || machines2::fluid_push(host, level, pos, e, m, f) || crate::obelisk::fluid_push(host, level, pos, e, m, f)) {
            return;
        }
    }
}

fn push_slots(host: &dyn Host, e: &Fields, m: &Mach) -> Vec<usize> {
    if m.kind == Kind::Stirling {
        // hasStuffToPush: a non-fuel item in the fuel slot (the bucket a lava bucket leaves).
        return e.items[0].as_ref().filter(|s| burn_time(host, s) <= 0).map(|_| vec![0]).unwrap_or_default();
    }
    m.outputs.to_vec()
}

/// doPush: the first output stack that the neighbour's ITEMS takes any of.
fn push(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: usize) -> bool {
    let there = step(pos, f);
    let Some(cap) = level.capability(host, &ITEMS, there, Some(FACES[opposite(f)])) else { return false };
    for s in push_slots(&*host, e, m) {
        let Some(st) = e.items[s].clone() else { continue };
        let n = st.count().min(64);
        let res = ItemResource::of(&st);
        let moved = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &res, n).unwrap_or(0).min(n))).unwrap_or(0);
        if moved > 0 {
            shrink(&mut e.items[s], moved);
            return true;
        }
    }
    false
}

/// doPull: the first stack of the neighbour's ITEMS that our inputs take, as much as fits.
fn pull(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: usize) -> bool {
    let inputs = m.io_inputs();
    // hasSpaceToPull
    if !inputs.iter().any(|&s| e.items[s].as_ref().is_none_or(|st| st.count() < slot_most_e(&*host, m, e, s, st))) {
        return false;
    }
    let there = step(pos, f);
    let Some(cap) = level.capability(host, &ITEMS, there, Some(FACES[opposite(f)])) else { return false };
    for index in 0..cap.size(host) {
        let Some(res) = cap.resource(host, index) else { continue };
        let have = cap.amount(host, index);
        if have == 0 {
            continue;
        }
        let Some(stack) = res.to_stack(1) else { continue };
        // What our input slots take of it: merged into equal stacks, then an empty valid slot.
        let mut room = 0u32;
        for &s in &inputs {
            match &e.items[s] {
                Some(h) if h.is_stackable_with(&stack) => room += slot_most_e(&*host, m, e, s, h).saturating_sub(h.count()),
                None if valid_for_slot(&*host, c, e, m, s, &stack) => room += slot_most_e(&*host, m, e, s, &stack),
                _ => {}
            }
        }
        let want = have.min(64).min(room);
        if want == 0 {
            continue;
        }
        let got = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract_at(host, tx, index, &res, want).unwrap_or(0).min(want))).unwrap_or(0);
        if got == 0 {
            continue;
        }
        let mut left = got;
        for &s in &inputs {
            if left == 0 {
                break;
            }
            let limit = slot_most_e(&*host, m, e, s, &stack);
            if let Some(h) = e.items[s].as_mut().filter(|h| h.is_stackable_with(&stack)) {
                let most = limit;
                let n = most.saturating_sub(h.count()).min(left);
                if n > 0 {
                    let _ = h.grow(n);
                    left -= n;
                }
            }
        }
        for &s in &inputs {
            if left == 0 {
                break;
            }
            if e.items[s].is_none() && valid_for_slot(&*host, c, e, m, s, &stack) {
                let n = slot_most_e(&*host, m, e, s, &stack).min(left);
                e.items[s] = res.to_stack(n);
                left -= n;
            }
        }
        if left > 0 {
            // Rejected leftovers go back where they came from, or into the world.
            let back = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &res, left).unwrap_or(0).min(left))).unwrap_or(0);
            if left > back
                && let Some(rest) = res.to_stack(left - back)
            {
                let _ = level.spawn_item(host, f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 1.0, f64::from(pos[2]) + 0.5, rest, 10);
            }
        }
        si(&mut e.nbt, "hz_failed", 0);
        return true;
    }
    false
}

// ---- The capabilities other blocks reach the machines through

/// The machine at `at`: its block, its type and its fields (saved compound and slots).
pub(crate) fn read_at(host: &dyn Host, at: &BlockSide) -> Option<(&'static Mach, BlockEntityRef, Fields)> {
    let block = at.level.block(host, at.pos)?.id(host).unwrap_or_default().to_owned();
    let m = mach(&block)?;
    let entity = host.block_entity(at.level, at.pos)?;
    let nbt = entity.data(host)?;
    let items = (0..m.slots as u32).map(|i| entity.item_slot(host, i).ok().flatten()).collect();
    let mut f = Fields::default();
    f.nbt = nbt;
    f.items = items;
    Some((m, entity, f))
}

/// ITEMS of a machine (LegacyMachineWrapper with the face's IO mode): inputs take what isMachineItemValidForSlot
/// allows through a face that may receive; outputs give through a face that may output. No side: every IO slot.
pub(crate) struct MachineItems(pub BlockSide);

impl MachineItems {
    fn mode(&self, e: &Fields) -> i32 {
        // A machine that closes its item handler for now (the inventory panel while extraction is disabled).
        if gi(&e.nbt, "hz_items_closed", 0) != 0 {
            return IO_DISABLED;
        }
        self.0.side.map_or(IO_NONE, |d| face_modes(&e.nbt)[face_index(d)])
    }
    fn slots(m: &Mach) -> Vec<usize> {
        if m.kind == Kind::Enchanter {
            return Vec::new();
        }
        let mut v = m.io_inputs();
        v.extend(m.outputs.iter().copied());
        if matches!(m.kind, Kind::Stirling | Kind::Buffer | Kind::Vacuum) {
            v.sort_unstable();
            v.dedup();
        }
        v
    }
}

impl ResourceHandler<ItemResource> for MachineItems {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        read_at(&*host, &self.0).map_or(0, |(m, _, e)| if self.mode(&e) == IO_DISABLED { 0 } else { Self::slots(m).len() })
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let (m, _, e) = read_at(&*host, &self.0)?;
        let slot = *Self::slots(m).get(index)?;
        e.items[slot].as_ref().map(ItemResource::of)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some((m, _, e)) = read_at(&*host, &self.0) else { return 0 };
        Self::slots(m).get(index).and_then(|s| e.items[*s].as_ref()).map_or(0, ItemStack::count)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: Option<&ItemResource>) -> u32 {
        let Some((m, _, e)) = read_at(&*host, &self.0) else { return 0 };
        let Some(slot) = Self::slots(m).get(index).copied() else { return 0 };
        match resource {
            Some(resource) => slot_most_e(&*host, m, &e, slot, resource.as_stack()),
            None => slot_most_general(m, slot),
        }
    }

    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((m, entity, e)) = read_at(&*host, &self.0) else { return 0 };
        let Some(slot) = Self::slots(m).get(index).copied() else { return 0 };
        let stack = resource.as_stack();
        let c = caches(&*host);
        // container_accepts: a receiving face, an input slot, what the slot takes.
        if amount == 0 || !can_receive(self.mode(&e)) || !m.io_inputs().contains(&slot) || !valid_for_slot(&*host, &c, &e, m, slot, stack) {
            return 0;
        }
        let most = slot_most_e(&*host, m, &e, slot, stack);
        let (have, room) = match e.items[slot].as_ref() {
            Some(h) if !h.is_stackable_with(stack) => return 0,
            Some(h) => (h.count(), most.saturating_sub(h.count())),
            None => (0, most),
        };
        let n = room.min(amount);
        if n == 0 {
            return 0;
        }
        let Some(next) = resource.to_stack(have + n) else { return 0 };
        match entity.set_item_slot(host, tx, slot as u32, Some(next)) {
            Ok(true) => {
                // A new input: the machine may try again at once (the failed-start sleep ends).
                let mut c = Compound::new();
                si(&mut c, "hz_failed", 0);
                let _ = entity.merge_keep(host, c);
                n
            }
            _ => 0,
        }
    })())
    }

    fn extract_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((m, entity, e)) = read_at(&*host, &self.0) else { return 0 };
        let Some(slot) = Self::slots(m).get(index).copied() else { return 0 };
        let Some(held) = e.items[slot].as_ref() else { return 0 };
        if !resource.matches(held) || !can_output(self.mode(&e)) {
            return 0;
        }
        // Containers::can_take: only outputs (the Stirling's fuel slot: what doesn't burn; Killer Joe's weapon through a
        // face that may output, LegacyKillerJoeWrapper.extractItem).
        let ok = if m.kind == Kind::Stirling {
            slot == 0 && burn_time(&*host, held) <= 0
        } else {
            m.outputs.contains(&slot) || m.kind == Kind::KillerJoe
        };
        if !ok {
            return 0;
        }
        let n = held.count().min(amount);
        if n == 0 {
            return 0;
        }
        let rest = with_count(held, held.count() - n);
        match entity.set_item_slot(host, tx, slot as u32, rest) {
            Ok(true) => n,
            _ => 0,
        }
    })())
    }
}

/// ENERGY of a machine: AbstractPowerConsumerEntity.receiveEnergy with the SOFT overflow guard (per call the
/// intake, and per face per tick no more than the intake in total); nothing comes out (machines push); generators
/// take nothing; DISABLED faces reach nothing.
pub(crate) struct MachineEnergy(pub BlockSide);

impl EnergyHandler for MachineEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        read_at(&*host, &self.0).map_or(0, |(_, _, e)| energy(&e) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        let Some((m, _, e)) = read_at(&*host, &self.0) else { return 0 };
        if !m.kind.powered() {
            return 0;
        }
        let c = caches(&*host);
        if m.kind == Kind::Buffer {
            return crate::power::buffer_capacity(&c, &e, m).max(0) as u32;
        }
        max_energy(&c, &e, m).max(0) as u32
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let _ = tx;
        let Some((m, entity, e)) = read_at(&*host, &self.0) else { return 0 };
        if !m.kind.powered() || m.kind.generator() || amount == 0 || !crate::power::has_power(m) {
            return 0;
        }
        let f = self.0.side.map(face_index);
        if f.is_some_and(|f| face_modes(&e.nbt)[f] == IO_DISABLED) {
            return 0;
        }
        // TileBuffer.receiveEnergy: only through faces that may receive, up to getMaxInput; the creative buffer takes
        // it all as a simulation (its energy never changes).
        let buffer = m.kind == Kind::Buffer;
        if buffer && f.is_some_and(|f| !can_receive(face_modes(&e.nbt)[f])) {
            return 0;
        }
        let c = caches(&*host);
        let take = if buffer { crate::power::max_input(&e, m) } else { intake(&c, &e, m) };
        let max = max_energy(&c, &e, m);
        let stored = energy(&e);
        let mut rx: [i32; 6] = match e.nbt.get(&js("hz_rx_f")) {
            Some(Tag::IntArray(a)) if a.len() == 6 => std::array::from_fn(|i| a[i]),
            _ => [0; 6],
        };
        let per_face = f.map_or(take, |f| take - rx[f]);
        let n = (amount.min(i32::MAX as u32) as i32).min(take).min(max - stored).min(per_face).max(0);
        if n <= 0 {
            return 0;
        }
        let mut out = Compound::new();
        si(&mut out, "energy", if m.id == crate::power::CREATIVE_BUFFER { stored } else { stored + n });
        if let Some(f) = f {
            rx[f] += n;
            sia(&mut out, "hz_rx_f", rx.to_vec());
        }
        match entity.merge_keep(host, out) {
            Ok(true) => n as u32,
            _ => 0,
        }
    })())
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        0
    })())
    }
}

// ---- Menu data slots (16 bits each; ints go in two, longs in four)

pub(crate) const D_ENERGY: usize = 0; // 2
pub(crate) const D_MAX: usize = 2; // 2
pub(crate) const D_USE: usize = 4; // 2: getMaxUsage
pub(crate) const D_LOSS: usize = 6; // 2: loss per tick x 10000
pub(crate) const D_CAP: usize = 8; // a capacitor (or no slot)
pub(crate) const D_PROGRESS: usize = 9; // progress x 10000 + 1, 0 without a task
pub(crate) const D_FACES: usize = 10; // 6
pub(crate) const D_REDSTONE: usize = 16;
pub(crate) const D_ACTIVE: usize = 17;
pub(crate) const D_MODE: usize = 18;
pub(crate) const D_BALL: usize = 19; // ballDurationScaled(1000) + 1, 0 without a ball
pub(crate) const D_BALL_STATS: usize = 20; // 3: grinding, chance, power x 100
pub(crate) const D_BURN: usize = 23; // 2
pub(crate) const D_BURN_TOTAL: usize = 25; // 2
pub(crate) const D_EFFICIENCY: usize = 27; // burn efficiency x 1000
pub(crate) const D_CAP_EFF: usize = 28; // 2: the activated and octadic capacitors' efficiency x 1000
pub(crate) const D_NET_ENERGY: usize = 30; // 4
pub(crate) const D_NET_MAX: usize = 34; // 4
pub(crate) const D_MAX_IO: usize = 38; // 2
pub(crate) const D_MAX_IN: usize = 40; // 2
pub(crate) const D_MAX_OUT: usize = 42; // 2
pub(crate) const D_IN_MODE: usize = 44;
pub(crate) const D_OUT_MODE: usize = 45;
pub(crate) const D_AVG: usize = 46; // 2: round(avg change), an int
pub(crate) const D_MEMBERS: usize = 48;
pub(crate) const D_SETTINGS_SEEN: usize = 49; // counts the settings changes (the screen refills its fields)
// Phase 2 (machines2.rs): two tanks (fluid number, amount, capacity) and four of the machine's own.
pub(crate) const D_TANK0: usize = 50; // 5: fluid + 1, amount (2), capacity (2)
pub(crate) const D_TANK1: usize = 55; // 5
pub(crate) const D_X: usize = 60; // 4
pub(crate) const DATA_SLOTS: usize = 64;

pub(crate) fn put2(d: &mut [i32], at: usize, v: i32) {
    d[at] = v & 0xFFFF;
    d[at + 1] = (v >> 16) & 0xFFFF;
}

pub(crate) fn put4(d: &mut [i32], at: usize, v: i64) {
    for i in 0..4 {
        d[at + i] = ((v >> (16 * i)) & 0xFFFF) as i32;
    }
}

pub(crate) fn get2(d: &[i32], at: usize) -> i32 {
    (d.get(at).copied().unwrap_or(0) & 0xFFFF) | ((d.get(at + 1).copied().unwrap_or(0) & 0xFFFF) << 16)
}

pub(crate) fn get4(d: &[i32], at: usize) -> i64 {
    (0..4).map(|i| i64::from(d.get(at + i).copied().unwrap_or(0) & 0xFFFF) << (16 * i)).fold(0, |a, b| a | b)
}

pub(crate) fn fill_machine_data(host: &dyn Host, c: &Caches, e: &mut Fields, m: &Mach) {
    let mut d = vec![0; DATA_SLOTS];
    put2(&mut d, D_ENERGY, energy(e));
    put2(&mut d, D_MAX, max_energy(c, e, m));
    put2(&mut d, D_USE, power_use(c, e, m));
    put2(&mut d, D_LOSS, (power_loss(c, e, m) * 10000.0).round() as i32);
    d[D_CAP] = i32::from(!raw_cap(e, m).none);
    d[D_PROGRESS] = match m.kind {
        Kind::Stirling => {
            let total = gi(&e.nbt, "totalBurnTime", 0);
            let burn = gi(&e.nbt, "burnTime", 0);
            if burn > 0 && total > 0 { (burn as f32 / total as f32 * 10000.0) as i32 + 1 } else { 0 }
        }
        _ => task(e).map_or(0, |t| (t.progress() * 10000.0) as i32 + 1),
    };
    let modes = face_modes(&e.nbt);
    d[D_FACES..D_FACES + 6].copy_from_slice(&modes);
    d[D_REDSTONE] = gi(&e.nbt, "redstoneControlMode", 0);
    d[D_ACTIVE] = i32::from(is_active(e, m));
    d[D_MODE] = if m.kind == Kind::Alloy { alloy_mode(e, m) } else { 0 };
    if m.kind == Kind::Sag {
        let max = gi(&e.nbt, "grindingBallDurabilityMax", 0);
        if let Some((g, ch, p)) = ball_loaded(e).filter(|_| max > 0) {
            let used = gi(&e.nbt, "grindingBallDurabilityUsed", 0);
            d[D_BALL] = ((1000.0 * (1.0 - used as f32 / max as f32)) as i32).clamp(0, 1000) + 1;
            d[D_BALL_STATS] = (g * 100.0).round() as i32;
            d[D_BALL_STATS + 1] = (ch * 100.0).round() as i32;
            d[D_BALL_STATS + 2] = (p * 100.0).round() as i32;
        }
    }
    if m.kind == Kind::Stirling {
        put2(&mut d, D_BURN, gi(&e.nbt, "burnTime", 0));
        put2(&mut d, D_BURN_TOTAL, gi(&e.nbt, "totalBurnTime", 0));
        d[D_EFFICIENCY] = (burn_efficiency(c, &cap_data(e, m)) * 1000.0).round() as i32;
        d[D_CAP_EFF] = (burn_efficiency(c, &Cap { none: false, level: 2.0, keys: Vec::new() }) * 1000.0).round() as i32;
        d[D_CAP_EFF + 1] = (burn_efficiency(c, &Cap { none: false, level: 3.0, keys: Vec::new() }) * 1000.0).round() as i32;
    }
    machines2::fill_data(host, c, e, m, &mut d);
    if m.kind == Kind::Niard {
        crate::niard::fill_data(host, c, e, m, &mut d);
    }
    crate::mobs::fill_data(e, m, &mut d);
    if crate::power::ours(m) {
        crate::power::fill_data(host, c, e, m, &mut d);
    }
    crate::transceiver::fill_data(c, e, m, &mut d);
    if m.kind.world() {
        crate::obelisk::fill_data(host, c, e, m, &mut d);
    }
    if crate::automation::ours(m) {
        crate::automation::fill_data(host, c, e, m, &mut d);
    }
    if crate::invpanel::ours(m) {
        crate::invpanel::fill_data(host, e, m, &mut d);
    }
    if e.data != d {
        e.data = d;
    }
}

// ---- Menu buttons, checked and applied on the server

pub(crate) const B_REDSTONE: i32 = 120; // + mode
pub(crate) const B_FACE: i32 = 200; // + face
pub(crate) const B_RESET_IO: i32 = 210;
pub(crate) const B_MODE_NEXT: i32 = 300;
pub(crate) const B_MODE_PREV: i32 = 301;

pub(crate) fn has_redstone_control(m: &Mach) -> bool {
    !matches!(m.profile(), Profile::SimpleAlloy | Profile::SimpleFurnace) && !(m.level == 0 && m.kind != Kind::Alloy) && m.kind != Kind::Enchanter
}

pub(crate) fn button(host: &mut dyn ServerHost, player: u128, pos: Pos, m: &'static Mach, e: &mut Fields, id: i32, carried: &mut Option<ItemStack>) {
    // The creative spawner's settings are an operator's.
    if !crate::mobs::may_press(&*host, player, m) {
        return;
    }
    let dim = host.dimension().to_owned();
    match id {
        // RedstoneModeButton (the simple machines have none: OperatingProfile.hasRedstoneControl).
        B_REDSTONE..=123 if has_redstone_control(m) => {
            si(&mut e.nbt, "redstoneControlMode", id - B_REDSTONE);
            si(&mut e.nbt, "hz_rs", 1);
        }
        200..=205 => toggle_face(&dim, pos, m, e, (id - B_FACE) as usize),
        B_RESET_IO => set_face_modes(&mut e.nbt, [IO_NONE; 6]),
        B_MODE_NEXT | B_MODE_PREV if m.profile() == Profile::Auto => {
            let cur = gi(&e.nbt, "mode", 0).clamp(0, 2);
            let next = if id == B_MODE_NEXT { (cur + 1) % 3 } else { (cur + 2) % 3 };
            si(&mut e.nbt, "mode", next);
        }
        _ if crate::power::ours(m) && crate::power::menu_button(host, pos, e, m, id, carried) => {}
        _ if crate::transceiver::is(m) && crate::transceiver::menu_button(e, id) => {}
        _ if crate::automation::ours(m) && crate::automation::menu_button(host, pos, e, m, id, carried) => {}
        _ if crate::invpanel::ours(m) && crate::invpanel::menu_button(host, player, pos, e, m, id, carried) => {}
        _ if machines2::menu_button(host, player, pos, e, m, id) => {}
        _ if crate::mobs::ours(m) && crate::mobs::menu_button(host, pos, e, m, id) => {}
        _ if m.kind.world() && crate::obelisk::menu_button(host, player, pos, e, m, id, carried.as_ref()) => {}
        _ => return,
    }
    let c = caches(&*host);
    fill_machine_data(&*host, &c, e, m);
}

/// toggleIoModeForFace of a machine: next() until supportsMode (an enhanced machine's top: NONE only).
pub(crate) fn machine_next_mode(m: &Mach, f: usize, cur: i32) -> i32 {
    // supportsMode: an enhanced machine's top and the enchanter NONE only; the combustion and zombie generators
    // never PUSH or PUSH_PULL.
    if let Some(n) = crate::invpanel::next_mode(m, cur) {
        return n;
    }
    if (m.enhanced && f == 1) || m.kind == Kind::Enchanter || crate::power::none_only(m) {
        return IO_NONE;
    }
    let mut next = (cur + 1) % 5;
    while matches!(m.kind, Kind::Combustion | Kind::Zombie) && (next == IO_PUSH || next == IO_PUSH_PULL) {
        next = (next + 1) % 5;
    }
    next
}

/// Toggles one face of a machine; setIoMode notifies the neighbours (a bank beside it looks at its receptors again).
pub(crate) fn toggle_face(dim: &str, pos: Pos, m: &Mach, e: &mut Fields, f: usize) {
    let mut modes = face_modes(&e.nbt);
    modes[f] = machine_next_mode(m, f, modes[f]);
    set_face_modes(&mut e.nbt, modes);
    mark_around(dim, pos);
}

// ---- The item keeping the machine's NBT

const KEPT: [&str; 21] = [
    "redstoneControlMode", "faceModes", "currentTask", "lastCompletedRecipe", "mode", "grindingBall",
    "grindingBallDurabilityUsed", "grindingBallDurabilityMax", "burnTime", "totalBurnTime", "isLavaFired",
    "partialEnergyLoss", "fuelTank", "coolantTank", "ticksRemaingFuel", "ticksRemaingCoolant", "tank", "inputTank",
    "outputTank", "xpCont", "voidMode",
];

/// What the dropped machine item keeps (writeCustomNBT): its config, inventory, task and energy, under `data`.
fn machine_item_data(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach) -> Compound {
    let mut data = Compound::new();
    for k in KEPT.iter().chain(crate::power::kept(m).iter()).chain(crate::transceiver::kept(m).iter()).chain(crate::mobs::kept(m).iter()).chain(crate::automation::kept(m).iter()).chain(crate::invpanel::kept(m).iter()) {
        if let Some(v) = e.nbt.get(&js(k)) {
            data.insert(js(k), v.clone());
        }
    }
    let inv: Vec<Tag> = e
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let s = s.as_ref()?;
            let mut c = stack_to_nbt(host, s);
            si(&mut c, "Slot", i as i32);
            Some(Tag::Compound(c))
        })
        .collect();
    if !inv.is_empty() {
        data.insert(js("inventory"), Tag::List(inv));
    }
    let mut root = Compound::new();
    sc(&mut root, "data", data);
    if m.kind.powered() {
        si(&mut root, "Energy", energy(e));
        si(&mut root, "MaxEnergy", max_energy(c, e, m));
    }
    machines2::item_data(e, m, &mut root);
    crate::mobs::item_data(e, m, &mut root);
    crate::obelisk::item_data(e, m, &mut root);
    root
}

pub(crate) fn machine_drop(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach) -> Option<ItemStack> {
    let mut st = new_stack(m.id, 1)?;
    set_custom_data(&mut st, machine_item_data(host, c, e, m));
    Some(st)
}

/// readCustomNBT of a placed machine item.
fn read_item_data(host: &dyn Host, stack: &ItemStack, m: &Mach, e: &mut Fields) {
    let Some(root) = custom_data(stack) else { return };
    if let Some(data) = gc(&root, "data") {
        for (k, v) in data {
            if key_str(k) == "inventory" {
                e.items = vec![None; m.slots];
                if let Tag::List(l) = v {
                    for t in l.iter() {
                        let Tag::Compound(c) = t else { continue };
                        let slot = gi(c, "Slot", -1);
                        if slot >= 0 && (slot as usize) < m.slots {
                            e.items[slot as usize] = stack_from_nbt(host, c);
                        }
                    }
                }
            } else {
                e.nbt.insert(k.clone(), v.clone());
            }
        }
    }
    si(&mut e.nbt, "energy", gi(&root, "Energy", 0).max(0));
    machines2::placed_data(&root, e, m);
    crate::power::placed(e, m);
    crate::mobs::placed_data(&root, e, m);
    crate::obelisk::placed_data(&root, e, m);
}

/// The players who took from slot 3 of the machine at `pos` since it last looked.
pub(crate) fn takers(pos: Pos) -> Vec<u128> {
    with_state(|s| {
        let mine: Vec<u128> = s.taken.iter().filter(|(_, p)| *p == pos).map(|(u, _)| *u).collect();
        s.taken.retain(|(_, p)| *p != pos);
        mine
    })
}

/// Who opened the screen of the machine at `pos` last (the enchanter charges them).
pub(crate) fn opener(pos: Pos) -> Option<u128> {
    with_state(|s| s.open.iter().find(|(_, p)| **p == pos).map(|(u, _)| *u))
}

/// `native_menu_quick_move` (AbstractMachineContainer.transferStackInSlot): from the player, the capacitor slot
/// first, then the inputs. The rest is the game's own routing.
pub(crate) fn quick_move(host: &dyn Host, m: &Mach, e: &mut Fields, container_slots: usize, slot: usize, moving: &mut ItemStack) -> bool {
    if crate::invpanel::ours(m) {
        return crate::invpanel::quick_move(host, m, e, container_slots, slot, moving);
    }
    // Sunrise routes shift-clicks from the charger’s player-equipment slots back to the inventory.
    if slot < container_slots || (m.kind == Kind::Charger && slot >= container_slots + 36) {
        return false;
    }
    // (The menu's open path pads the slots, sunrise-org/sunrise#4463; never index past what the entity holds.)
    if e.items.len() < m.slots {
        e.items.resize(m.slots, None);
    }
    let c = caches(host);
    let mut targets: Vec<usize> = m.cap.into_iter().collect();
    // ContainerVacuumChest: the filter slot comes first.
    if m.kind == Kind::Vacuum {
        targets.push(crate::vacuum::FILTER_SLOT);
    }
    targets.extend(m.io_inputs());
    let start = moving.count();
    let mut left = start;
    for t in targets {
        if left == 0 {
            break;
        }
        if !valid_for_slot(host, &c, e, m, t, moving) {
            continue;
        }
        let most = slot_most_e(host, m, e, t, moving);
        match e.items[t].as_mut() {
            Some(have) if have.is_stackable_with(moving) => {
                let n = most.saturating_sub(have.count()).min(left);
                if n > 0 {
                    let _ = have.grow(n);
                    left -= n;
                }
            }
            None => {
                let n = most.min(left);
                e.items[t] = with_count(moving, n);
                left -= n;
            }
            _ => {}
        }
        if (Some(t) == m.cap || (m.kind == Kind::Vacuum && t == crate::vacuum::FILTER_SLOT)) && left < start {
            break;
        }
    }
    if left < start {
        // All of it moved: the hook's source empties (`set_count(0)` would leave the stack as it was).
        if left == 0 {
            quick_empty();
        } else {
            let _ = moving.set_count(left);
        }
        si(&mut e.nbt, "hz_failed", 0);
        return true;
    }
    false
}

thread_local! {
    /// The last quick move took the whole stack: the hook empties its source (`menu_quick_move`'s `stack` = None).
    static QUICK_EMPTY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn quick_empty() {
    QUICK_EMPTY.with(|c| c.set(true));
}

pub(crate) fn take_quick_empty() -> bool {
    QUICK_EMPTY.with(|c| c.replace(false))
}

/// `block_entity_update_tag`: what the client draws with (the IO faces, the Stirling's lava, the alloy mode).
pub(crate) fn update_tag(e: &Fields) -> Compound {
    let mut out = Compound::new();
    // "tank": the fluid tank and the zombie generators draw it in the world (tank_render.rs).
    // "hz_layout": the vacuum chest's screen (its filter view); "xpCont": the XP vacuum's formed look.
    for k in ["faceModes", "isLavaFired", "faceDisplayTypes", "mode", "tank", "hz_layout", "xpCont"] {
        if let Some(v) = e.nbt.get(&js(k)) {
            out.insert(js(k), v.clone());
        }
    }
    crate::power::update_tag(e, &mut out);
    crate::transceiver::update_tag(e, &mut out);
    crate::mobs::update_tag(e, &mut out);
    crate::automation::update_tag(e, &mut out);
    crate::invpanel::update_tag(e, &mut out);
    crate::machine_render::update_tag(e, &mut out);
    crate::bank_display::update_tag(e, &mut out);
    out
}

pub(crate) fn lang_power(host: &dyn ClientHost, v: i64) -> String {
    lang(host, "enderio.power.format", "%s µI").replacen("%s", &commas(v), 1)
}

/// 1,234,567.
pub(crate) fn commas(v: i64) -> String {
    let s = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if v < 0 { format!("-{out}") } else { out }
}

/// isMachineItemValidForSlot for the machines whose input rule reads their other slots (the alloy smelter's alloy
/// and furnace modes, the soul binder's pair, the slice'n'splice grid, the vat's two inputs, the painter's target and
/// paint), from the menu's own slots (`MenuSlotContext`, the same on the server and the client's prediction). The
/// alloy mode is read from the block entity (it is in the update tag, so the client has it); the vat's tank is not
/// synced, so the menu checks the two inputs and its tick and `MachineItems` check the fluid, as before. True for
/// every other slot and machine (their rule is `slot_rule`'s).
pub(crate) fn menu_valid(host: &dyn Host, m: &Mach, slot: usize, stack: &ItemStack, context: &MenuSlotContext) -> bool {
    if m.kind == Kind::Hopper {
        return crate::power::hopper_menu_valid(host, slot, stack, context);
    }
    if crate::mobs::ours(m) {
        return Some(slot) == m.cap || crate::mobs::menu_valid(host, m, slot, stack, context);
    }
    if crate::automation::ours(m) {
        return crate::automation::menu_valid(host, m, slot, stack, context);
    }
    if !matches!(m.kind, Kind::Alloy | Kind::Soul | Kind::Slice | Kind::Vat | Kind::Painter) || Some(slot) == m.cap || !m.inputs.contains(&slot) {
        return true;
    }
    let Some(c) = crate::recipes::cached() else { return true };
    let mut e = Fields { items: (0..m.slots).map(|i| context.slot(MenuContainer::Main, i)).collect(), ..Fields::default() };
    if m.kind == Kind::Alloy && m.profile() == Profile::Auto
        && let Some(mode) = context.pos.and_then(|pos| {
            let level = host.level(host.dimension())?;
            let data = host.block_entity(level, pos)?.data(host)?;
            Some(gi(&data, "mode", 0))
        })
    {
        si(&mut e.nbt, "mode", mode);
    }
    valid_for_slot(host, &c, &e, m, slot, stack)
}

/// The menu's slot rule from the caches' item sets: whether a player may put `stack` into `slot`, and how many.
/// `menu_valid` adds the rules that read the other slots. Automation goes through `MachineItems` with the exact rules.
pub(crate) fn slot_rule(m: &Mach, slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    if Some(slot) == m.cap {
        return (cap_of(stack).is_some(), Some(1));
    }
    if m.outputs.contains(&slot) && !m.inputs.contains(&slot) {
        return (false, None);
    }
    let Some(c) = crate::recipes::cached() else { return (true, None) };
    let k = stack.item();
    match m.kind {
        Kind::Alloy => {
            let ok = match m.profile() {
                Profile::SimpleAlloy | Profile::AlloyOnly => c.alloy_items.contains(&k),
                Profile::SimpleFurnace | Profile::FurnaceOnly => c.smeltable.contains(&k),
                _ => c.alloy_items.contains(&k) || c.smeltable.contains(&k),
            };
            (ok, None)
        }
        Kind::Sag => match slot {
            0 => (c.sag_items.contains(&k), None),
            1 => (m.level > 0 && c.ball(sid(stack)).is_some(), None),
            _ => (false, None),
        },
        Kind::Stirling => (slot == 0 && c.fuels.contains(&k), None),
        Kind::Buffer | Kind::Hopper | Kind::LavaGen | Kind::Monitor => crate::power::slot_rule(m, slot, stack),
        Kind::Transceiver => crate::transceiver::slot_rule(slot),
        Kind::Niard => crate::niard::slot_rule(slot, stack),
        Kind::Spawner | Kind::CreativeSpawner | Kind::KillerJoe => crate::mobs::slot_rule(m, slot, stack),
        k if k.world() => crate::obelisk::slot_rule(m, slot, stack),
        Kind::Farm | Kind::Crafter => crate::automation::slot_rule(m, slot),
        Kind::InvPanel | Kind::InvSensor => crate::invpanel::slot_rule(m, slot, stack),
        _ => machines2::slot_rule(&c, m, slot, stack),
    }
}
