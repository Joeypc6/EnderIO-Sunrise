//! The Farming Station (machines/machine/farm: TileFarmStation, FarmLogic, FarmSlots, FarmStationContainer,
//! GuiFarmStation, FarmingStationSpecialRenderer, TicketFarmingStation) and Ender IO's farmers (base/farming:
//! FarmersRegistry, Commune, FlowerPicker, StemFarmer, TreeFarmer, the mushroom farmers, MelonFarmer, CustomSeedFarmer,
//! CocoaFarmer, ChorusFarmer, PlantableFarmer, TreeHarvester, the bone meal fertilizer) on the machine framework.
//!
//! 1.12's blocks map to their 26.3 ones: the crops wheat, carrots, potatoes and beetroots (PlantableFarmer's
//! IPlantable seeds), sugar cane and cactus (StemFarmer), `#minecraft:saplings` and `#minecraft:logs` (the treeSapling and
//! logWood ores), `#minecraft:leaves` (treeLeaves), `#minecraft:small_flowers` (the yellow and red flower blocks), the
//! huge mushroom blocks with 26.3's separate mushroom stem, melon and pumpkin stems, nether wart, cocoa on
//! `#minecraft:jungle_logs`, chorus. Drops are the blocks' 26.3 loot tables rolled with the tool the farmer holds and
//! its fake player as the breaker (`LevelRef::block_drops`); tilling and bone meal are the fake player's use of a hoe
//! or bone meal on the block (FarmLogic's farmerJoe).

use crate::config::{self, k};
use crate::machine::*;
use crate::machines2;
use crate::recipes::*;
use crate::ui::{button, fill, icon, inside, power_bar, rft, spr, spr_alpha, text};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub(crate) const FARM: &str = "enderio:farming_station";
pub(crate) const INPUTS: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8];
pub(crate) const OUTPUTS: &[usize] = &[9, 10, 11, 12, 13, 14];
const TOOL_SLOTS: [usize; 3] = [0, 1, 2];
const FERT_SLOTS: [usize; 2] = [3, 4];
const SEED_SLOTS: [usize; 4] = [5, 6, 7, 8];
const CAP_SLOT: usize = 15;

// ---- FarmConfig and FarmingConfig (`config::k::FARM_*`, `FARMING_*`; read when used)

fn bonemeal_delay_success() -> i32 {
    config::i32(k::FARM_FARM_BONEMEAL_DELAY_SUCCESS)
}
fn bonemeal_delay_fail() -> i32 {
    config::i32(k::FARM_FARM_BONEMEAL_DELAY_FAIL)
}
fn bonemeal_chance() -> f32 {
    config::f32(k::FARM_FARM_BONEMEAL_CHANCE)
}
fn bonemeal_energy_success() -> i32 {
    config::i32(k::FARM_FARM_BONEMEAL_ENERGY_USE_SUCCESS)
}
fn bonemeal_energy_fail() -> i32 {
    config::i32(k::FARM_FARM_BONEMEAL_ENERGY_USE_FAIL)
}
fn harvest_axe_energy() -> i32 {
    config::i32(k::FARM_FARM_HARVEST_AXE_ENERGY_USE)
}
fn harvest_energy() -> i32 {
    config::i32(k::FARM_FARM_HARVEST_ENERGY_USE)
}
fn plant_energy() -> i32 {
    config::i32(k::FARM_FARM_PLANT_ENERGY_USE)
}
fn till_energy() -> i32 {
    config::i32(k::FARM_FARM_TILL_ENERGY_USE)
}
/// farmToolDamageChance (1.0: every action wears the tool).
fn tool_damage_chance() -> f32 {
    config::f32(k::FARM_FARM_TOOL_DAMAGE_CHANCE)
}
fn sapling_reserve() -> i32 {
    config::i32(k::FARM_FARM_SAPLING_RESERVE_AMOUNT).max(1)
}
fn water_per_farmland() -> i32 {
    config::i32(k::FARM_WATER_PER_FARMLAND)
}
fn water_careful_care() -> i32 {
    config::i32(k::FARM_WATER_CAREFUL_CARE)
}
fn rain_water_chance() -> f32 {
    config::f32(k::FARM_RAIN_WATER_CHANCE)
}
fn rain_water_amount() -> i32 {
    config::i32(k::FARM_RAIN_WATER_AMOUNT)
}
/// FarmHarvestingTarget: the farm area plus `harvestRadius` sideways, `harvestHeight` up from the farm.
fn tree_extra_radius() -> i32 {
    config::i32(k::FARMING_HARVEST_RADIUS)
}
fn tree_height() -> i32 {
    config::i32(k::FARMING_HARVEST_HEIGHT)
}

/// FarmLogic's FARMER_PROFILE: c1ddfd7f-120a-4437-8b64-38660d3ec62d, "[EioFarmer]".
const FARMER_UUID: u128 = 0xc1dd_fd7f_120a_4437_8b64_3866_0d3e_c62d;
const FARMER_NAME: &str = "[EioFarmer]";

fn key(short: &str) -> String {
    format!("enderio:block_farm_station/{short}")
}

fn the_mach() -> &'static Mach {
    mach(FARM).expect("the farming station is a machine")
}

// ---- Notifications (api/farm/FarmNotification), in its order; kept as bits in `notes`, sent with the update tag

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Note {
    OutputFull = 0,
    NoSeeds = 1,
    NoAxe = 2,
    NoHoe = 3,
    NoTreetap = 4,
    NoPower = 5,
    NoShears = 6,
    NoCap = 7,
    NoWater = 8,
}

pub(crate) const NOTE_KEYS: [(&str, &str); 9] = [
    ("outputFull", "Output Full"),
    ("noSeeds", "No Seeds"),
    ("noAxe", "No Axe"),
    ("noHoe", "No Hoe"),
    ("noTreetap", "No Treetap"),
    ("noPower", "No Power"),
    ("noShears", "No Shears"),
    ("noCapacitor", "No Capacitor"),
    ("noWater", "No Water"),
];

/// The notifications cleared every minute (autoCleanup): no seeds, axe, hoe, treetap, shears.
const AUTO_CLEANUP: u32 = (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 6);

fn notes(e: &Fields) -> u32 {
    gi(&e.nbt, "notes", 0) as u32
}

fn set_notes(e: &mut Fields, n: u32) {
    si(&mut e.nbt, "notes", n as i32);
}

fn set_note(e: &mut Fields, n: Note) {
    let v = notes(e) | (1 << n as u32);
    set_notes(e, v);
}

/// setSingleNotification: that one, the others gone.
fn set_single(e: &mut Fields, n: Note) {
    set_notes(e, 1 << n as u32);
}

fn remove_note(e: &mut Fields, n: Note) {
    let v = notes(e) & !(1 << n as u32);
    set_notes(e, v);
}

// ---- Slots

/// FarmLogic.mapBlockPosToSeedSlot: the corner a position is in, by its offset from the farm (SEED1 south-west, SEED2
/// south-east, SEED3 north-west, SEED4 north-east).
pub(crate) fn seed_slot(farm: Pos, p: Pos) -> usize {
    let (x, z) = (p[0] - farm[0], p[2] - farm[2]);
    if x <= 0 && z > 0 {
        5
    } else if x > 0 && z >= 0 {
        6
    } else if x < 0 && z <= 0 {
        7
    } else {
        8
    }
}

fn locked_bits(n: &Compound) -> i32 {
    gi(n, "lockedSlots", 0)
}

fn slot_locked(n: &Compound, slot: usize) -> bool {
    (5..=8).contains(&slot) && locked_bits(n) & (1 << (slot - 5)) != 0
}

/// getFarmSize: base size plus the bonus, both read as floats and truncated.
pub(crate) fn farm_size(c: &Caches, cap: &Cap) -> i32 {
    (c.float(&key("base_size"), cap) + c.float(&key("bonus_size"), cap)) as i32
}

/// getInventoryStackLimit(slot): the tools 1, the seeds the capacitor's stack size limit (none without a capacitor,
/// at most 64), the rest 64.
pub(crate) fn stack_limit(c: &Caches, e: &Fields, slot: usize) -> Option<u32> {
    match slot {
        0..=2 => Some(1),
        5..=8 => {
            let cap = raw_cap(e, the_mach());
            Some(if cap.none { 0 } else { c.int(&key("stacksize_limit"), &cap).clamp(0, 64) as u32 })
        }
        _ => None,
    }
}

// ---- Tools (FarmingTool)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tool {
    Hand,
    Hoe,
    Axe,
    Treetap,
    Shears,
    None,
}

pub(crate) fn in_item_tag(host: &dyn Host, item: ItemKey, tag: &str) -> bool {
    let tags = host.tags();
    Identifier::parse(tag).ok().and_then(|id| tags.key(&id)).and_then(|k| tags.is_in_tag(item, k.typed())).unwrap_or(false)
}

pub(crate) fn in_block_tag(host: &dyn Host, block: &str, tag: &str) -> bool {
    let Some(b) = host.block_key(block) else { return false };
    let tags = host.tags();
    Identifier::parse(tag).ok().and_then(|id| tags.key(&id)).and_then(|k| tags.block_in_tag(b, k.typed())).unwrap_or(false)
}

/// FarmingTool.itemMatches: hoes (`#minecraft:hoes`, toolHoe), anything with an axe harvest level (`#minecraft:axes`
/// and the dark steel axe), the dark steel treetap (toolTreetap: no 26.3 item), shears (`#c:tools/shears`).
fn tool_matches(host: &dyn Host, t: Tool, s: &ItemStack) -> bool {
    let id = sid(s);
    match t {
        // FarmersRegistry.registerHoes("tconstruct", "mattock"): the Tinkers mattock counts as a hoe.
        Tool::Hoe => id == "tconstruct:mattock" || in_item_tag(host, s.item(), "minecraft:hoes"),
        Tool::Axe => id == "enderio:dark_steel_axe" || in_item_tag(host, s.item(), "minecraft:axes"),
        Tool::Treetap => id == "enderio:dark_steel_treetap",
        Tool::Shears => matches!(id, "minecraft:shears" | "enderio:dark_steel_shears") || in_item_tag(host, s.item(), "c:tools/shears"),
        Tool::Hand | Tool::None => false,
    }
}

/// FarmingTool.getToolType: the first type in the enum's order the stack is.
pub(crate) fn tool_type(host: &dyn Host, s: Option<&ItemStack>) -> Tool {
    let Some(s) = s else { return Tool::None };
    [Tool::Hoe, Tool::Axe, Tool::Treetap, Tool::Shears].into_iter().find(|t| tool_matches(host, *t, s)).unwrap_or(Tool::None)
}

/// The fertilizer registry: bone meal (Fertilizer.registerFertilizer; the other mods' fertilizers aren't in this pack).
fn is_fertilizer(s: &ItemStack) -> bool {
    sid(s) == "minecraft:bone_meal"
}

// ---- The farmers' blocks (1.12 -> 26.3)

/// PlantableFarmer's IPlantable seeds and their crops (EnumPlantType.Crop: tilled first), with the fully grown age.
const CROPS: [(&str, &str, i32); 4] = [
    ("minecraft:wheat_seeds", "minecraft:wheat", 7),
    ("minecraft:carrot", "minecraft:carrots", 7),
    ("minecraft:potato", "minecraft:potatoes", 7),
    ("minecraft:beetroot_seeds", "minecraft:beetroots", 3),
];
/// StemFarmer: reeds and cactus (the item and the block).
const STEMS: [&str; 2] = ["minecraft:sugar_cane", "minecraft:cactus"];
/// MelonFarmer: the seeds, the stem planted, the fruit harvested.
const MELONS: [(&str, &str, &str); 2] =
    [("minecraft:melon_seeds", "minecraft:melon_stem", "minecraft:melon"), ("minecraft:pumpkin_seeds", "minecraft:pumpkin_stem", "minecraft:pumpkin")];
/// BigMushroomFarmer: the mushroom planted, the huge mushroom's blocks (26.3's stem is its own block).
const BIG_MUSHROOMS: [(&str, [&str; 2]); 2] = [
    ("minecraft:red_mushroom", ["minecraft:red_mushroom_block", "minecraft:mushroom_stem"]),
    ("minecraft:brown_mushroom", ["minecraft:brown_mushroom_block", "minecraft:mushroom_stem"]),
];
/// The ground a huge mushroom is planted on (BigMushroomFarmer.canPlant) and a small one is left on (SmallMushroomFarmer).
const MUSHROOM_GROUND: [&str; 3] = ["minecraft:dirt", "minecraft:grass_block", "minecraft:mycelium"];
/// 1.12's IShearable blocks (BlockLeaves, BlockTallGrass, BlockDeadBush, BlockVine, BlockDoublePlant's grass and fern,
/// BlockWeb) as 26.3's: leaves are `#minecraft:leaves`.
const SHEARABLE: [&str; 7] =
    ["minecraft:short_grass", "minecraft:fern", "minecraft:dead_bush", "minecraft:vine", "minecraft:tall_grass", "minecraft:large_fern", "minecraft:cobweb"];

const NETHER_WART: &str = "minecraft:nether_wart";
const COCOA: &str = "minecraft:cocoa";
const COCOA_BEANS: &str = "minecraft:cocoa_beans";
const CHORUS_FLOWER: &str = "minecraft:chorus_flower";
const CHORUS_PLANT: &str = "minecraft:chorus_plant";
const FARMLAND: &str = "minecraft:farmland";

/// The farmers in the registry's order (FarmersRegistry.registerFarmers: all LOW but the default, LOWEST).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Farmer {
    Flowers,
    Stem(usize),
    Trees,
    SmallMushrooms,
    BigMushroom(usize),
    Melon(usize),
    Netherwart,
    Cocoa,
    Chorus,
    Plantable,
}

const FARMERS: [Farmer; 13] = [
    Farmer::Flowers,
    Farmer::Stem(0),
    Farmer::Stem(1),
    Farmer::Trees,
    Farmer::SmallMushrooms,
    Farmer::BigMushroom(0),
    Farmer::BigMushroom(1),
    Farmer::Melon(0),
    Farmer::Melon(1),
    Farmer::Netherwart,
    Farmer::Cocoa,
    Farmer::Chorus,
    Farmer::Plantable,
];

/// Commune.canPlant: some farmer plants it.
pub(crate) fn can_plant(host: &dyn Host, s: &ItemStack) -> bool {
    let id = sid(s);
    STEMS.contains(&id)
        || (in_item_tag(host, s.item(), "minecraft:saplings") && host.item_block(s.item()).is_some())
        || BIG_MUSHROOMS.iter().any(|(m, _)| *m == id)
        || MELONS.iter().any(|(seed, ..)| *seed == id)
        || id == NETHER_WART
        || id == COCOA_BEANS
        || id == CHORUS_FLOWER
        || CROPS.iter().any(|(seed, ..)| *seed == id)
}

/// isMachineItemValidForSlot.
pub(crate) fn valid_for_slot(host: &dyn Host, e: &Fields, slot: usize, stack: &ItemStack) -> bool {
    match slot {
        0..=2 => {
            // A tool, and no tool slot holding that type yet (getSlotForTool(type) == null).
            let t = tool_type(host, Some(stack));
            t != Tool::None && !TOOL_SLOTS.iter().any(|&s| tool_type(host, e.items.get(s).and_then(Option::as_ref)) == t)
        }
        3..=4 => is_fertilizer(stack),
        5..=8 => {
            if slot_locked(&e.nbt, slot) {
                e.items.get(slot).and_then(Option::as_ref).is_some_and(|h| same(h, stack))
            } else {
                can_plant(host, stack)
            }
        }
        _ => false,
    }
}

/// The menu's rule, with the menu's own slots and the lock bits the update tag carries.
pub(crate) fn menu_valid(host: &dyn Host, slot: usize, stack: &ItemStack, context: &MenuSlotContext) -> bool {
    let mut e = Fields { items: (0..16).map(|i| context.slot(MenuContainer::Main, i)).collect(), ..Fields::default() };
    if let Some(n) = context.pos.and_then(|p| host.block_entity(host.level(host.dimension())?, p)?.data(host)) {
        si(&mut e.nbt, "lockedSlots", locked_bits(&n));
    }
    valid_for_slot(host, &e, slot, stack)
}

/// The menu's stack limit of a slot (the seeds' with the capacitor in the menu's slot).
pub(crate) fn menu_limit(slot: usize, context: &MenuSlotContext) -> Option<u32> {
    let c = crate::recipes::cached()?;
    let mut e = Fields::default();
    e.items = vec![None; 16];
    e.items[CAP_SLOT] = context.slot(MenuContainer::Main, CAP_SLOT);
    stack_limit(&c, &e, slot)
}

// ---- The farm's transient state (TileFarmStation's unsaved fields), by dimension and position

#[derive(Default)]
struct Live {
    /// PlanarBlockIterator: the next (x, z) and the radius it was made with.
    iter: Option<(i32, i32, i32)>,
    /// getNextBoostCoord's shuffled positions.
    boost: Vec<Pos>,
    /// bonemealCooldown (starts at 4).
    bonemeal_cd: Option<i32>,
    /// TicketFarmingStation: the watered area held while the farm can water, and its bounds.
    ticket: Option<(WaterTicket, [i32; 6])>,
    /// The fraction of a mB the farmland in the area has drawn (see `watering`).
    water_debt: f64,
    /// The farmland in the watering area, counted every 20 ticks.
    farmland: Vec<Pos>,
    /// The server tick it last ran (a farm that stopped ticking gives its ticket back).
    seen: u64,
}

static LIVE: Mutex<Option<HashMap<(String, Pos), Live>>> = Mutex::new(None);
static SERVER_TICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn with_live<T>(dim: &str, pos: Pos, f: impl FnOnce(&mut Live) -> T) -> T {
    let mut g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry((dim.to_owned(), pos)).or_default())
}

/// The server tick's end: a farm that hasn't ticked for 2 seconds (broken, unloaded) gives its water ticket back.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let now = SERVER_TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let gone: Vec<WaterTicket> = {
        let mut g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(map) = g.as_mut() else { return };
        let mut out = Vec::new();
        map.retain(|_, l| {
            if now.saturating_sub(l.seen) > 40 {
                out.extend(l.ticket.take().map(|(t, _)| t));
                false
            } else {
                true
            }
        });
        out
    };
    for t in gone {
        let _ = t.remove(host);
    }
}

/// PlanarBlockIterator(HORIZONTAL): x fastest, then z, over the square of `r` round the farm at its height.
pub(crate) fn plane_next(cur: (i32, i32), farm: Pos, r: i32) -> ((i32, i32), Option<Pos>) {
    let (x, z) = cur;
    if z > farm[2] + r {
        return (cur, None);
    }
    let pos = [x, farm[1], z];
    let next = if x == farm[0] + r { (farm[0] - r, z + 1) } else { (x + 1, z) };
    (next, Some(pos))
}

// ---- The work

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Fertilize,
    Harvest,
    Plant,
    Till,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Prepared {
    Action,
    Claim,
    Next,
}

/// A block state read: its id, its properties text and the state.
struct St {
    id: String,
    props: String,
    state: Option<BlockState>,
}

impl St {
    fn prop(&self, k: &str) -> Option<&str> {
        self.props.split(',').find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| v))
    }
    fn age(&self) -> i32 {
        self.prop("age").and_then(|a| a.parse().ok()).unwrap_or(-1)
    }
}

/// IHarvestResult: the blocks harvested and the drops with where they came from.
#[derive(Default)]
struct Harvest {
    blocks: Vec<Pos>,
    drops: Vec<(Pos, ItemStack)>,
}

/// TileFarmStation with its FarmLogic (IFarmer) for one tick.
struct Farm<'a> {
    host: &'a mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    dim: String,
    e: &'a mut Fields,
    c: &'a Caches,
    m: &'static Mach,
    size: i32,
    fake: Option<Option<PlayerRef>>,
}

fn is_air_id(id: &str) -> bool {
    matches!(id, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

fn down(p: Pos) -> Pos {
    [p[0], p[1] - 1, p[2]]
}

fn up(p: Pos) -> Pos {
    [p[0], p[1] + 1, p[2]]
}

impl Farm<'_> {
    fn st(&self, p: Pos) -> St {
        if !self.level.is_loaded(&*self.host, p) {
            return St { id: "minecraft:air".into(), props: String::new(), state: None };
        }
        let state = self.level.block_state(&*self.host, p);
        let s = state.and_then(|s| self.host.block_state_string(s)).unwrap_or_else(|| "minecraft:air".into());
        let (id, props) = match s.split_once('[') {
            Some((a, b)) => (a.to_owned(), b.trim_end_matches(']').to_owned()),
            None => (s, String::new()),
        };
        St { id, props, state }
    }

    fn is_air(&self, p: Pos) -> bool {
        is_air_id(&self.st(p).id)
    }

    /// isOpen: air, or a block that may be replaced.
    fn is_open(&self, p: Pos) -> bool {
        let st = self.st(p);
        is_air_id(&st.id) || st.state.and_then(|s| self.host.block_states().replaceable(s)).unwrap_or(false)
    }

    fn rand(&mut self) -> f32 {
        level_random(self.host, self.level, |r| r.next_float()).unwrap_or(0.5)
    }

    fn set(&mut self, p: Pos, state: &str) -> bool {
        let Some(s) = self.host.block_state_id(state) else { return false };
        matches!(self.level.set_block(self.host, p, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS), Ok(true))
    }

    /// setBlockToAir.
    fn set_air(&mut self, p: Pos) {
        self.set(p, "minecraft:air");
    }

    /// canPlaceBlockAt and canSustainPlant: 26.3's canSurvive of the block's default state there.
    fn can_survive(&self, p: Pos, block: &str) -> bool {
        let Some(s) = self.host.block_state_id(block) else { return false };
        self.level.can_survive(&*self.host, p, s).unwrap_or(false)
    }

    fn note(&mut self, n: Note) {
        set_note(self.e, n);
    }

    fn fake(&mut self) -> Option<PlayerRef> {
        if self.fake.is_none() {
            self.fake = Some(self.host.fake_player(self.level, FARMER_UUID, FARMER_NAME));
        }
        self.fake.flatten()
    }

    // -- seeds

    fn seed_type(&self, p: Pos) -> Option<ItemStack> {
        self.e.items[seed_slot(self.pos, p)].clone()
    }

    fn locked_at(&self, p: Pos) -> bool {
        slot_locked(&self.e.nbt, seed_slot(self.pos, p))
    }

    /// takeSeedFromSupplies(seeds, pos, simulate): one of the corner's stack, if it is `seeds` (or any), and not the
    /// last of a locked slot.
    fn take_seed(&mut self, seeds: Option<&str>, p: Pos, simulate: bool) -> Option<ItemStack> {
        let slot = seed_slot(self.pos, p);
        let inv = self.e.items[slot].clone()?;
        if seeds.is_some_and(|s| sid(&inv) != s) || (inv.count() <= 1 && slot_locked(&self.e.nbt, slot)) {
            return None;
        }
        if !simulate {
            shrink(&mut self.e.items[slot], 1);
        }
        with_count(&inv, 1)
    }

    fn has_seed(&self, seed: &str, p: Pos) -> bool {
        self.seed_type(p).is_some_and(|s| sid(&s) == seed)
    }

    /// isLowOnSaplings: 90 x (reserve - saplings in store) / reserve.
    fn low_on_saplings(&self, p: Pos) -> i32 {
        let n = self.seed_type(p).map_or(0, |s| s.count() as i32);
        90 * (sapling_reserve() - n) / sapling_reserve()
    }

    // -- tools

    /// buildToolmapping: the slot holding a tool of type `t` (the last one, as the map is filled in slot order).
    fn tool_slot(&self, t: Tool) -> Option<usize> {
        TOOL_SLOTS.iter().rev().copied().find(|&s| tool_type(&*self.host, self.e.items[s].as_ref()) == t)
    }

    /// getTool: the stack, which clears its "no tool" notification.
    fn get_tool(&mut self, t: Tool) -> Option<(usize, ItemStack)> {
        let slot = self.tool_slot(t)?;
        let s = self.e.items[slot].clone()?;
        if !tool_matches(&*self.host, t, &s) {
            return None;
        }
        match t {
            Tool::Axe => remove_note(self.e, Note::NoAxe),
            Tool::Hoe => remove_note(self.e, Note::NoHoe),
            Tool::Treetap => remove_note(self.e, Note::NoTreetap),
            _ => {}
        }
        Some((slot, s))
    }

    fn has_tool(&mut self, t: Tool) -> bool {
        self.get_tool(t).is_some()
    }

    fn tool_stack(&mut self, t: Tool) -> Option<ItemStack> {
        self.get_tool(t).map(|(_, s)| s)
    }

    fn energy_use(a: Action, t: Tool) -> i32 {
        match a {
            Action::Fertilize => bonemeal_energy_success(),
            Action::Harvest if t == Tool::Axe => harvest_axe_energy(),
            Action::Harvest => harvest_energy(),
            Action::Plant => plant_energy(),
            Action::Till => till_energy(),
        }
    }

    /// checkAction: the tool (unless by hand), with its notification when it's missing, and the energy for it.
    fn check_action(&mut self, a: Action, t: Tool) -> bool {
        if t != Tool::Hand && !self.has_tool(t) {
            match t {
                Tool::Axe => self.note(Note::NoAxe),
                Tool::Hoe => self.note(Note::NoHoe),
                Tool::Treetap => self.note(Note::NoTreetap),
                Tool::Shears => self.note(Note::NoShears),
                _ => {}
            }
            return false;
        }
        energy(self.e) >= Self::energy_use(a, t)
    }

    /// registerAction: the energy, then the tool's wear (farmToolDamageChance): an axe by onBlockDestroyed (not on a
    /// block of no hardness), a hoe by its use on the block (never a tillable one there, so always 1), shears and a
    /// treetap by 1.
    fn register_action(&mut self, a: Action, t: Tool, at: Option<&St>) {
        let used = Self::energy_use(a, t);
        use_power(self.c, self.e, self.m, used);
        if matches!(t, Tool::Hand | Tool::None) {
            return;
        }
        let Some((slot, s)) = self.get_tool(t) else { return };
        if self.rand() > tool_damage_chance() {
            return;
        }
        if machines2::max_damage(&*self.host, &s) == 0 {
            return;
        }
        if t == Tool::Axe {
            let hardness = at.and_then(|st| st.state).and_then(|s| self.host.block_states().destroy_speed(s)).unwrap_or(1.0);
            if hardness == 0.0 {
                return;
            }
        }
        machines2::damage_tool(self.host, self.e, slot);
    }

    /// getLootingValue is the tool's own Fortune or Looting: its drops are rolled with the tool, so they apply there.
    fn drops(&mut self, p: Pos, tool: Option<&ItemStack>) -> Vec<ItemStack> {
        let breaker = self.fake().map(|f| f.entity());
        self.level.block_drops(self.host, p, tool, breaker).ok().flatten().unwrap_or_default()
    }

    /// handleExtraItem: into the corner's seed slot, any seed slot, the outputs, then the overflow queue
    /// (useOutputQueue).
    fn handle_extra(&mut self, stack: ItemStack, at: Option<Pos>) {
        let at = at.unwrap_or(self.pos);
        let mut left = Some(stack);
        let mut empty: Option<usize> = None;
        let first = seed_slot(self.pos, at);
        if self.insert_into(&mut left, first, &mut empty) {
            return;
        }
        for s in SEED_SLOTS {
            if self.insert_into(&mut left, s, &mut empty) {
                return;
            }
        }
        if self.finish(&mut left, &mut empty) {
            return;
        }
        for s in OUTPUTS.iter().copied() {
            if self.insert_into(&mut left, s, &mut empty) {
                return;
            }
        }
        if self.finish(&mut left, &mut empty) {
            return;
        }
        if let Some(rest) = left {
            if config::bool(k::FARM_USE_OUTPUT_QUEUE) {
                let mut q = queue(&*self.host, &self.e.nbt);
                q.push(rest);
                set_queue(&*self.host, &mut self.e.nbt, &q);
            } else {
                // Block.spawnAsEntity at the drop's position.
                let _ = self.level.spawn_item(self.host, f64::from(at[0]) + 0.5, f64::from(at[1]) + 0.5, f64::from(at[2]) + 0.5, rest, 10);
            }
        }
    }

    /// InsertCallback.apply: tops up a stack of the same item (to the item's and the slot's limit), or remembers the
    /// first empty slot that takes it.
    fn insert_into(&mut self, left: &mut Option<ItemStack>, slot: usize, empty: &mut Option<usize>) -> bool {
        let Some(stack) = left.clone() else { return true };
        let valid = OUTPUTS.contains(&slot) || valid_for_slot(&*self.host, self.e, slot, &stack);
        if !valid {
            return false;
        }
        let limit = stack_limit(self.c, self.e, slot).map_or(64, |l| l.min(64));
        match self.e.items[slot].clone() {
            None => {
                if empty.is_none() {
                    *empty = Some(slot);
                }
            }
            Some(have) if have.is_stackable_with(&stack) && have.count() < max_stack(&*self.host, &have) => {
                let n = max_stack(&*self.host, &have).min(limit).saturating_sub(have.count()).min(stack.count());
                self.e.items[slot] = with_count(&have, have.count() + n);
                *left = with_count(&stack, stack.count() - n);
            }
            _ => {}
        }
        left.is_none()
    }

    /// InsertCallback.finish: the whole rest into the empty slot found.
    fn finish(&mut self, left: &mut Option<ItemStack>, empty: &mut Option<usize>) -> bool {
        if let (Some(slot), Some(stack)) = (empty.take(), left.take()) {
            self.e.items[slot] = Some(stack);
        }
        left.is_none()
    }

    /// The fake player's use of `stack` on the top of `target` (FarmLogic's farmerJoe, standing on it): whether it took
    /// (an InteractionResult that consumed), what is left in its hand, and what else it picked up.
    fn use_on(&mut self, stack: ItemStack, target: Pos) -> Option<(bool, Option<ItemStack>, Vec<ItemStack>)> {
        let fake = self.fake()?;
        let [x, y, z] = target.map(f64::from);
        let hit = BlockHit::new([x + 0.5, y + 1.0, z + 0.5], [0, 1, 0], false);
        let setup = PlayerActionSetup::new(Some(stack), [x + 0.5, y + 1.0 + 1.62, z + 0.5], 0.0, 90.0, false);
        let r = fake.perform_action_scoped(self.host, PlayerAction::UseOn { hand: Hand::Main, pos: target, hit }, setup).ok()?;
        Some((matches!(r.outcome, ActionOutcome::Consumed), r.held, r.other))
    }

    /// PacketFarmAction: the portal sparkle over each position.
    fn sparkle(&mut self, ps: &[Pos]) {
        let Some(k) = KEYS.get().map(|k| k.portal) else { return };
        for p in ps {
            let at = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5];
            let _ = self.level.send_particles(self.host, &ParticleOptions::simple(k), None, at, [0.3, 0.05, 0.3], 0.75, 15);
        }
    }

    /// tillBlock: the hoe (a copy, as Java's) used on the ground under `p`.
    fn till(&mut self, p: Pos) -> bool {
        if self.st(p).id == FARMLAND {
            return true;
        }
        if !self.check_action(Action::Till, Tool::Hoe) {
            return false;
        }
        let Some(hoe) = self.tool_stack(Tool::Hoe) else { return false };
        let ground = down(p);
        let ground_st = self.st(ground);
        let Some((ok, _held, other)) = self.use_on(hoe, ground) else { return false };
        for s in other {
            self.handle_extra(s, None);
        }
        if !ok {
            return false;
        }
        self.sparkle(&[p]);
        self.register_action(Action::Till, Tool::Hoe, Some(&ground_st));
        true
    }

    // -- the farmers (IFarmerJoe)

    fn is_wood(&self, f: Farmer, id: &str) -> bool {
        match f {
            Farmer::Trees => in_block_tag(&*self.host, id, "minecraft:logs"),
            Farmer::BigMushroom(i) => BIG_MUSHROOMS[i].1.contains(&id),
            _ => false,
        }
    }

    fn is_leaves(&self, id: &str) -> bool {
        in_block_tag(&*self.host, id, "minecraft:leaves")
    }

    fn is_sapling_item(&self, f: Farmer, s: &ItemStack) -> bool {
        match f {
            Farmer::Trees => in_item_tag(&*self.host, s.item(), "minecraft:saplings") && self.host.item_block(s.item()).is_some(),
            Farmer::BigMushroom(i) => sid(s) == BIG_MUSHROOMS[i].0,
            _ => false,
        }
    }

    fn is_sapling_block(&self, f: Farmer, id: &str) -> bool {
        match f {
            Farmer::Trees => in_block_tag(&*self.host, id, "minecraft:saplings"),
            Farmer::BigMushroom(i) => BIG_MUSHROOMS[i].0 == id,
            _ => false,
        }
    }

    fn shearable(&self, id: &str) -> bool {
        SHEARABLE.contains(&id) || self.is_leaves(id)
    }

    /// Commune.tryPrepareBlock: the first farmer that acts on or claims the open position.
    fn prepare(&mut self, p: Pos, st: &St) -> Prepared {
        for f in FARMERS {
            let r = self.prepare_one(f, p, st);
            if r != Prepared::Next {
                return r;
            }
        }
        Prepared::Next
    }

    fn prepare_one(&mut self, f: Farmer, p: Pos, st: &St) -> Prepared {
        let acted = |b: bool| if b { Prepared::Action } else { Prepared::Next };
        match f {
            Farmer::Flowers | Farmer::SmallMushrooms => Prepared::Next,
            // StemFarmer.prepareBlock (plantFromInventory with its seeds).
            Farmer::Stem(i) => {
                let plant = STEMS[i];
                if st.id == plant {
                    return Prepared::Action;
                }
                acted(self.plant_custom_from_inventory(p, plant, Some(plant)))
            }
            // TreeFarmer.prepareBlock.
            Farmer::Trees | Farmer::BigMushroom(_) => {
                if self.is_sapling_block(f, &st.id) {
                    return Prepared::Action;
                }
                let Some(seed) = self.seed_type(p) else { return Prepared::Next };
                if !self.is_sapling_item(f, &seed) {
                    return Prepared::Next;
                }
                let sapling = self.take_seed(None, p, true);
                if self.plant_tree(f, p, sapling.as_ref()) {
                    let _ = self.take_seed(None, p, false);
                    return Prepared::Action;
                }
                Prepared::Next
            }
            // MelonFarmer.tryPrepareBlock: every other position is kept free for the fruit.
            Farmer::Melon(i) => {
                let (seeds, stem, _) = MELONS[i];
                let (xv, zv) = (self.pos[0] & 1, self.pos[2] & 1);
                if ((p[0] & 1) != xv) ^ ((p[2] & 1) != zv) {
                    return if self.seed_type(p).is_some_and(|s| sid(&s) == seeds) { Prepared::Claim } else { Prepared::Next };
                }
                if !self.has_seed(seeds, p) {
                    return Prepared::Next;
                }
                if self.st(down(p)).id != FARMLAND && !self.till(p) {
                    return Prepared::Next;
                }
                acted(self.plant_custom_from_inventory(p, stem, None))
            }
            // CustomSeedFarmer(nether wart): no tilling.
            Farmer::Netherwart => {
                if !self.has_seed(NETHER_WART, p) {
                    return Prepared::Next;
                }
                acted(self.plant_custom_from_inventory(p, NETHER_WART, None))
            }
            // CocoaFarmer: by hand, against a jungle log.
            Farmer::Cocoa => {
                if !self.has_seed(COCOA_BEANS, p) {
                    return Prepared::Next;
                }
                if self.cocoa_direction(p).is_none() || self.take_seed(None, p, true).is_none() || !self.plant_cocoa(p) {
                    return Prepared::Next;
                }
                let _ = self.take_seed(None, p, false);
                Prepared::Action
            }
            Farmer::Chorus => acted(self.plant_chorus(p)),
            // PlantableFarmer.prepareBlock: a crop's seed tills and plants.
            Farmer::Plantable => {
                let Some(seed) = self.seed_type(p) else {
                    if !self.locked_at(p) {
                        self.note(Note::NoSeeds);
                    }
                    return Prepared::Next;
                };
                let Some(&(_, crop, _)) = CROPS.iter().find(|(s, ..)| *s == sid(&seed)) else { return Prepared::Next };
                self.till(p);
                if self.can_survive(p, crop) && self.take_seed(None, p, true).is_some() && self.plant_plantable(p, crop) {
                    let _ = self.take_seed(None, p, false);
                    return Prepared::Action;
                }
                Prepared::Next
            }
        }
    }

    /// CustomSeedFarmer.plantFromInventory (StemFarmer's with its seeds).
    fn plant_custom_from_inventory(&mut self, p: Pos, block: &str, seeds: Option<&str>) -> bool {
        if self.can_survive(p, block) && self.take_seed(seeds, p, true).is_some() && self.plant_custom(p, block) {
            let _ = self.take_seed(seeds, p, false);
            return true;
        }
        false
    }

    /// CustomSeedFarmer.plant: cleared, then planted if it may be (with a hoe).
    fn plant_custom(&mut self, p: Pos, block: &str) -> bool {
        self.set_air(p);
        if self.can_survive(p, block) && self.check_action(Action::Plant, Tool::Hoe) {
            self.set(p, block);
            self.register_action(Action::Plant, Tool::Hoe, None);
            return true;
        }
        false
    }

    /// PlantableFarmer.plant.
    fn plant_plantable(&mut self, p: Pos, crop: &str) -> bool {
        self.set_air(p);
        if self.check_action(Action::Plant, Tool::Hoe) {
            self.set(p, crop);
            self.register_action(Action::Plant, Tool::Hoe, None);
            return true;
        }
        false
    }

    /// TreeFarmer.plant (and canPlant; BigMushroomFarmer's ground).
    fn plant_tree(&mut self, f: Farmer, p: Pos, sapling: Option<&ItemStack>) -> bool {
        let Some(sapling) = sapling else { return false };
        if !self.is_sapling_item(f, sapling) {
            return false;
        }
        let Some(block) = self.host.item_block(sapling.item()) else { return false };
        let Some(default) = self.host.block_state_default(block) else { return false };
        let Some(name) = self.host.block_state_string(default) else { return false };
        if matches!(f, Farmer::BigMushroom(_)) && !MUSHROOM_GROUND.contains(&self.st(down(p)).id.as_str()) {
            return false;
        }
        if !self.level.can_survive(&*self.host, p, default).unwrap_or(false) || !self.check_action(Action::Plant, Tool::Hoe) {
            return false;
        }
        self.set_air(p);
        self.set(p, &name);
        self.register_action(Action::Plant, Tool::Hoe, None);
        true
    }

    /// CocoaFarmer.getPlantDirection: an air position beside a jungle log (EnumFacing.HORIZONTALS' order).
    fn cocoa_direction(&self, p: Pos) -> Option<&'static str> {
        if !self.is_air(p) {
            return None;
        }
        [("south", [0, 0, 1]), ("west", [-1, 0, 0]), ("north", [0, 0, -1]), ("east", [1, 0, 0])]
            .into_iter()
            .find(|(_, d)| {
                let n = [p[0] + d[0], p[1], p[2] + d[2]];
                in_block_tag(&*self.host, &self.st(n).id, "minecraft:jungle_logs")
            })
            .map(|(name, _)| name)
    }

    /// CocoaFarmer.plant: facing the log, by hand.
    fn plant_cocoa(&mut self, p: Pos) -> bool {
        let Some(dir) = self.cocoa_direction(p) else { return false };
        if !self.check_action(Action::Plant, Tool::Hand) || !self.set(p, &format!("{COCOA}[facing={dir},age=0]")) {
            return false;
        }
        self.register_action(Action::Plant, Tool::Hand, None);
        true
    }

    /// ChorusFarmer.prepareBlock: a chorus flower where the 3x2x3 around it is free and it may stand.
    fn plant_chorus(&mut self, p: Pos) -> bool {
        if !self.seed_type(p).is_some_and(|s| sid(&s) == CHORUS_FLOWER) {
            return false;
        }
        for x in -1..=1 {
            for y in 0..=1 {
                for z in -1..=1 {
                    if !self.is_open([p[0] + x, p[1] + y, p[2] + z]) {
                        return false;
                    }
                }
            }
        }
        if !self.can_survive(p, CHORUS_FLOWER) {
            return false;
        }
        let old = self.st(p);
        if !self.set(p, &format!("{CHORUS_FLOWER}[age=0]")) {
            return false;
        }
        if self.take_seed(None, p, false).is_some() {
            let at = centre(p);
            let _ = self.level.play_sound(self.host, "minecraft:block.wood.place", at, SoundSource::Blocks, 1.0, 0.8, None);
            return true;
        }
        if let Some(s) = old.state {
            let _ = self.level.set_block(self.host, p, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
        }
        false
    }

    /// Commune.harvestBlock: the first farmer that may harvest it and gives a result (a tree farmer stands back where
    /// the corner holds cocoa beans: CocoaFarmer.disableTreeFarm).
    fn harvest(&mut self, p: Pos, st: &St) -> Option<Harvest> {
        for f in FARMERS {
            if matches!(f, Farmer::Trees | Farmer::BigMushroom(_)) && self.seed_type(p).is_some_and(|s| sid(&s) == COCOA_BEANS) {
                continue;
            }
            if self.can_harvest(f, p, st)
                && let Some(r) = self.harvest_one(f, p, st)
            {
                return Some(r);
            }
        }
        None
    }

    fn crop_at_max(&self, st: &St) -> Option<&'static (&'static str, &'static str, i32)> {
        CROPS.iter().find(|(_, b, max)| *b == st.id && st.age() >= *max)
    }

    fn can_harvest(&self, f: Farmer, p: Pos, st: &St) -> bool {
        match f {
            Farmer::Flowers => in_block_tag(&*self.host, &st.id, "minecraft:small_flowers") || self.shearable(&st.id),
            Farmer::Stem(i) => self.st(up(p)).id == STEMS[i],
            Farmer::Trees | Farmer::BigMushroom(_) => self.is_wood(f, &st.id),
            Farmer::SmallMushrooms => {
                matches!(st.id.as_str(), "minecraft:red_mushroom" | "minecraft:brown_mushroom")
                    && !MUSHROOM_GROUND.contains(&self.st(down(p)).id.as_str())
            }
            Farmer::Melon(i) => st.id == MELONS[i].2,
            Farmer::Netherwart => st.id == NETHER_WART && st.age() == 3,
            Farmer::Cocoa => st.id == COCOA && st.age() == 2,
            Farmer::Chorus => st.id == CHORUS_PLANT || st.id == CHORUS_FLOWER,
            Farmer::Plantable => self.crop_at_max(st).is_some(),
        }
    }

    fn harvest_one(&mut self, f: Farmer, p: Pos, st: &St) -> Option<Harvest> {
        match f {
            Farmer::Flowers => self.harvest_flower(p, st),
            Farmer::Stem(i) => Some(self.harvest_stem(p, STEMS[i])),
            Farmer::Trees | Farmer::BigMushroom(_) => self.harvest_tree(f, p),
            Farmer::SmallMushrooms => self.harvest_plantable(p, st, None),
            Farmer::Melon(i) => self.harvest_custom(p, st, Tool::Axe, MELONS[i].0, MELONS[i].1),
            Farmer::Netherwart => self.harvest_custom(p, st, Tool::Hoe, NETHER_WART, NETHER_WART),
            Farmer::Cocoa => self.harvest_custom(p, st, Tool::Hoe, COCOA_BEANS, COCOA),
            Farmer::Chorus => self.harvest_chorus(p),
            Farmer::Plantable => {
                let crop = self.crop_at_max(st).copied();
                self.harvest_plantable(p, st, crop)
            }
        }
    }

    /// FlowerPicker.harvestBlock: shearable plants with shears, flowers with a hoe.
    fn harvest_flower(&mut self, p: Pos, st: &St) -> Option<Harvest> {
        let drops = if self.shearable(&st.id) {
            if !self.has_tool(Tool::Shears) {
                self.note(Note::NoShears);
                return None;
            }
            let shears = self.tool_stack(Tool::Shears);
            // IShearable.isShearable: 26.3's shear loot gives something.
            let drops = self.drops(p, shears.as_ref());
            if drops.is_empty() || !self.check_action(Action::Harvest, Tool::Shears) {
                return None;
            }
            self.register_action(Action::Harvest, Tool::Shears, Some(st));
            drops
        } else {
            if !self.has_tool(Tool::Hoe) {
                self.note(Note::NoHoe);
                return None;
            }
            if !self.check_action(Action::Harvest, Tool::Hoe) {
                return None;
            }
            let hoe = self.tool_stack(Tool::Hoe);
            let drops = self.drops(p, hoe.as_ref());
            self.register_action(Action::Harvest, Tool::Hoe, Some(st));
            drops
        };
        self.set_air(p);
        Some(Harvest { blocks: vec![p], drops: drops.into_iter().map(|d| (p, d)).collect() })
    }

    /// StemFarmer.harvestBlock: everything of the plant above the base, cut from the top (an empty result without a hoe).
    fn harvest_stem(&mut self, p: Pos, plant: &str) -> Harvest {
        let mut res = Harvest::default();
        let mut has_hoe = self.has_tool(Tool::Hoe);
        if !(has_hoe && self.check_action(Action::Harvest, Tool::Hoe)) {
            return res;
        }
        let mut h = p;
        loop {
            h = up(h);
            let hs = self.st(h);
            if has_hoe && hs.id == plant {
                res.blocks.push(h);
                let hoe = self.tool_stack(Tool::Hoe);
                for d in self.drops(h, hoe.as_ref()) {
                    res.drops.push((p, d));
                }
                self.register_action(Action::Harvest, Tool::Hoe, Some(&hs));
                has_hoe = self.has_tool(Tool::Hoe);
            } else {
                if !has_hoe {
                    self.note(Note::NoHoe);
                }
                break;
            }
        }
        let mut clear = res.blocks.clone();
        clear.sort_by(|a, b| b[1].cmp(&a[1]));
        for c in clear {
            self.set_air(c);
        }
        res
    }

    /// CustomSeedFarmer.harvestBlock: one seed out of the drops replants (CocoaFarmer's replant finds no air there, so
    /// cocoa is only picked).
    fn harvest_custom(&mut self, p: Pos, st: &St, tool: Tool, seed: &str, plant: &str) -> Option<Harvest> {
        if !self.check_action(Action::Harvest, tool) {
            return None;
        }
        let t = self.tool_stack(tool);
        let drops = self.drops(p, t.as_ref());
        self.register_action(Action::Harvest, tool, Some(st));
        let mut res = Harvest { blocks: vec![p], drops: Vec::new() };
        let mut removed = false;
        for d in drops {
            if !removed && sid(&d) == seed {
                removed = true;
                if let Some(rest) = with_count(&d, d.count() - 1) {
                    res.drops.push((p, rest));
                }
            } else {
                res.drops.push((p, d));
            }
        }
        if removed {
            let replanted = if plant == COCOA { self.plant_cocoa(p) } else { self.plant_custom(p, plant) };
            if !replanted {
                if let Some(s) = new_stack(seed, 1) {
                    res.drops.push((p, s));
                }
                self.set_air(p);
            }
        } else {
            self.set_air(p);
        }
        Some(res)
    }

    /// PlantableFarmer.harvestBlock (SmallMushroomFarmer's with nothing to replant).
    fn harvest_plantable(&mut self, p: Pos, st: &St, crop: Option<(&str, &str, i32)>) -> Option<Harvest> {
        if !self.check_action(Action::Harvest, Tool::Hoe) {
            return None;
        }
        let hoe = self.tool_stack(Tool::Hoe);
        let drops = self.drops(p, hoe.as_ref());
        self.register_action(Action::Harvest, Tool::Hoe, Some(st));
        let mut res = Harvest { blocks: vec![p], drops: Vec::new() };
        let mut removed = None;
        for d in drops {
            if removed.is_none() && crop.is_some_and(|(seed, ..)| sid(&d) == seed) {
                removed = with_count(&d, 1);
                if let Some(rest) = with_count(&d, d.count() - 1) {
                    res.drops.push((p, rest));
                }
            } else {
                res.drops.push((p, d));
            }
        }
        match (removed, crop) {
            (Some(seed), Some((_, block, _))) => {
                if !self.plant_plantable(p, block) {
                    res.drops.push((p, seed));
                    self.set_air(p);
                }
            }
            _ => self.set_air(p),
        }
        Some(res)
    }

    /// TreeFarmer.harvestBlock: the tree's wood and leaves (TreeHarvester over FarmHarvestingTarget), cut from the top
    /// (BigMushroomFarmer: the farthest first), leaves sheared while there are saplings enough, then a sapling of the
    /// drops replanted.
    fn harvest_tree(&mut self, f: Farmer, bc: Pos) -> Option<Harvest> {
        let mut has_axe = self.has_tool(Tool::Axe);
        if !has_axe {
            self.note(Note::NoAxe);
            return None;
        }
        let mut has_shears = self.has_tool(Tool::Shears);
        let mut has_hoe = self.has_tool(Tool::Hoe);
        let no_shearing = self.low_on_saplings(bc);
        let mut shear_count = 0i32;
        let r = self.size + tree_extra_radius();
        let (fx, fy, fz) = (self.pos[0], self.pos[1], self.pos[2]);
        let in_bounds = |p: Pos| (fx - r..=fx + r).contains(&p[0]) && (fy..=fy + tree_height()).contains(&p[1]) && (fz - r..=fz + r).contains(&p[2]);
        let mut result = vec![bc];
        let mut seen: HashSet<Pos> = HashSet::from([bc]);
        let mut candidates = std::collections::VecDeque::from([bc]);
        while let Some(next) = candidates.pop_front() {
            for off in shell() {
                let n = [next[0] + off[0], next[1] + off[1], next[2] + off[2]];
                if seen.contains(&n) || !in_bounds(n) {
                    continue;
                }
                seen.insert(n);
                if !self.level.is_loaded(&*self.host, n) {
                    continue;
                }
                let id = self.st(n).id;
                if self.is_wood(f, &id) || self.is_leaves(&id) {
                    result.push(n);
                    candidates.push_back(n);
                }
            }
        }
        if matches!(f, Farmer::BigMushroom(_)) {
            let d2 = |p: &Pos| (0..3).map(|i| i64::from(p[i] - bc[i]).pow(2)).sum::<i64>();
            result.sort_by_key(|p| std::cmp::Reverse(d2(p)));
        } else {
            result.sort_by(|a, b| b[1].cmp(&a[1]));
        }
        let total = result.len() as i32;
        let mut res = Harvest::default();
        for coord in result {
            if !has_axe {
                break;
            }
            let st = self.st(coord);
            let leaves = self.is_leaves(&st.id);
            let drops = if leaves && has_shears && shear_count / total + no_shearing < 100 {
                if !self.check_action(Action::Harvest, Tool::Shears) {
                    continue;
                }
                let shears = self.tool_stack(Tool::Shears);
                let d = self.drops(coord, shears.as_ref());
                shear_count += 100;
                self.register_action(Action::Harvest, Tool::Shears, Some(&st));
                has_shears = self.has_tool(Tool::Shears);
                if !has_shears {
                    self.note(Note::NoShears);
                }
                d
            } else {
                let tool = if !self.is_wood(f, &st.id) && has_hoe { Tool::Hoe } else { Tool::Axe };
                if !self.check_action(Action::Harvest, tool) {
                    continue;
                }
                let t = self.tool_stack(tool);
                let d = self.drops(coord, t.as_ref());
                self.register_action(Action::Harvest, tool, Some(&st));
                if tool == Tool::Axe {
                    has_axe = self.has_tool(Tool::Axe);
                    if !has_axe {
                        self.note(Note::NoAxe);
                    }
                } else {
                    has_hoe = self.has_tool(Tool::Hoe);
                    if !has_hoe {
                        self.note(Note::NoHoe);
                    }
                }
                d
            };
            res.drops.extend(drops.into_iter().map(|d| (coord, d)));
            self.set_air(coord);
            res.blocks.push(coord);
        }
        // tryReplanting: a sapling of the drops (the locked corner's kind only) planted where the trunk stood.
        if self.is_air(bc) {
            let allowed = if self.locked_at(bc) { self.seed_type(bc) } else { None };
            for i in 0..res.drops.len() {
                let d = res.drops[i].1.clone();
                if allowed.as_ref().is_some_and(|a| !a.same_item(&d)) {
                    continue;
                }
                if self.plant_tree(f, bc, Some(&d)) {
                    // Java removes the whole drop entry; one sapling is planted, so one is taken.
                    match with_count(&d, d.count() - 1) {
                        Some(rest) => res.drops[i].1 = rest,
                        None => {
                            res.drops.remove(i);
                        }
                    }
                    break;
                }
            }
        }
        Some(res)
    }

    /// ChorusFarmer.harvestBlock: dead flowers, then the stems no live flower needs.
    fn harvest_chorus(&mut self, bc: Pos) -> Option<Harvest> {
        if !self.has_tool(Tool::Axe) {
            self.note(Note::NoAxe);
            return None;
        }
        let mut flowers = Vec::new();
        let mut stems = Vec::new();
        self.chorus_collect(bc, [0, -1, 0], &mut flowers, &mut stems, 0);
        if flowers.is_empty() && stems.is_empty() {
            return None;
        }
        let mut res = Harvest::default();
        while !flowers.is_empty() && self.check_action(Action::Harvest, Tool::Axe) {
            let p = flowers.remove(0);
            self.chorus_cut(p, &mut res);
        }
        while !stems.is_empty() && self.check_action(Action::Harvest, Tool::Axe) {
            let p = stems.pop().expect("not empty");
            self.chorus_cut(p, &mut res);
        }
        if res.drops.is_empty() && res.blocks.is_empty() { None } else { Some(res) }
    }

    /// ChorusWalker.collect: whether the plant at `p` leads to a live flower.
    fn chorus_collect(&self, p: Pos, from: [i32; 3], flowers: &mut Vec<Pos>, stems: &mut Vec<Pos>, depth: u32) -> bool {
        if depth > 256 {
            return true;
        }
        let st = self.st(p);
        if st.id == CHORUS_PLANT {
            let mut needed = false;
            for d in [[0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]] {
                if d != from {
                    let n = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                    needed |= self.chorus_collect(n, [-d[0], -d[1], -d[2]], flowers, stems, depth + 1);
                }
            }
            if !needed {
                stems.push(p);
            }
            needed
        } else if st.id == CHORUS_FLOWER {
            if st.age() == 5 {
                flowers.push(p);
                false
            } else {
                true
            }
        } else {
            false
        }
    }

    /// ChorusFarmer.doHarvest. Java also ran the block's harvestBlock into the fake player's PickupWorld, which drops
    /// the loot a second time; the drops are rolled once here.
    fn chorus_cut(&mut self, p: Pos, res: &mut Harvest) {
        let st = self.st(p);
        let axe = self.tool_stack(Tool::Axe);
        for d in self.drops(p, axe.as_ref()) {
            res.drops.push((p, d));
        }
        self.register_action(Action::Harvest, Tool::Axe, Some(&st));
        self.set_air(p);
        res.blocks.push(p);
    }

    // -- TileFarmStation

    /// findNextPos: up to 20 tries for a loaded position of the area that isn't the farm.
    fn next_pos(&mut self) -> Option<Pos> {
        for _ in 0..20 {
            let (dim, pos, r) = (self.dim.clone(), self.pos, self.size);
            let p = with_live(&dim, pos, |l| {
                let (cur, rr) = match l.iter {
                    Some((x, z, rr)) if z <= pos[2] + rr => ((x, z), rr),
                    _ => ((pos[0] - r, pos[2] - r), r),
                };
                let (next, p) = plane_next(cur, pos, rr);
                l.iter = Some((next.0, next.1, rr));
                p
            });
            let Some(p) = p else { continue };
            if p != self.pos && self.level.is_loaded(&*self.host, p) {
                return Some(p);
            }
        }
        None
    }

    /// doTick.
    fn do_tick(&mut self) {
        let Some(p) = self.next_pos() else { return };
        let st = self.st(p);
        let open = self.is_open(p);
        if open {
            match self.prepare(p, &st) {
                Prepared::Action => {
                    self.sparkle(&[p]);
                    return;
                }
                Prepared::Claim => return,
                Prepared::Next => {}
            }
        }
        if open || !self.execute_harvest(p, &st) {
            self.execute_bonemeal(p, open);
        }
    }

    fn execute_harvest(&mut self, p: Pos, st: &St) -> bool {
        let Some(h) = self.harvest(p, st) else { return false };
        if h.blocks.is_empty() && h.drops.is_empty() {
            return false;
        }
        if !h.blocks.is_empty() {
            self.sparkle(&h.blocks);
        }
        for (at, d) in h.drops {
            self.handle_extra(d, Some(at));
        }
        true
    }

    /// hasBonemeal: the second fertilizer slot moves into the first when it's empty.
    fn has_bonemeal(&mut self) -> bool {
        for s in FERT_SLOTS {
            if self.e.items[s].is_some() {
                if s != 3 {
                    self.e.items[3] = self.e.items[s].take();
                }
                return true;
            }
        }
        false
    }

    /// executeBonemeal: bone meal on a plant (applyOnPlant; not on air), with a cooldown after each try.
    fn execute_bonemeal(&mut self, p: Pos, open: bool) {
        if !self.has_bonemeal() {
            return;
        }
        let (dim, pos) = (self.dim.clone(), self.pos);
        let cd = with_live(&dim, pos, |l| {
            let v = l.bonemeal_cd.unwrap_or(4);
            l.bonemeal_cd = Some(v - 1);
            v
        });
        if cd > 0 || self.rand() > bonemeal_chance() || !self.check_action(Action::Fertilize, Tool::Hand) {
            return;
        }
        if open {
            return;
        }
        let Some(fert) = self.e.items[3].clone() else { return };
        let Some((applied, held, other)) = self.use_on(fert, p) else { return };
        if applied {
            self.e.items[3] = held;
            self.sparkle(&[p]);
            with_live(&dim, pos, |l| l.bonemeal_cd = Some(bonemeal_delay_success()));
            self.register_action(Action::Fertilize, Tool::Hand, None);
        } else {
            use_power(self.c, self.e, self.m, bonemeal_energy_fail());
            with_live(&dim, pos, |l| l.bonemeal_cd = Some(bonemeal_delay_fail()));
        }
        for s in other {
            self.handle_extra(s, Some(p));
        }
    }

    /// isOutputFull: the overflow queue is handed out again first; full while it isn't empty (useOutputQueue).
    fn output_full(&mut self) -> bool {
        let q = queue(&*self.host, &self.e.nbt);
        if !q.is_empty() {
            set_queue(&*self.host, &mut self.e.nbt, &[]);
            for s in q {
                self.handle_extra(s, None);
            }
        }
        if config::bool(k::FARM_USE_OUTPUT_QUEUE) {
            return !queue(&*self.host, &self.e.nbt).is_empty();
        }
        // Without the queue: full when no output slot is empty (or, with `farmStopOnNoOutputSlots` off, none has room).
        let stop = config::bool(k::FARM_FARM_STOP_ON_NO_OUTPUT_SLOTS);
        !OUTPUTS.iter().any(|&i| match &self.e.items[i] {
            None => true,
            Some(st) => !stop && (st.count() as i32) < max_stack(&*self.host, st) as i32,
        })
    }

    /// doBoost (enableCarefulCare): FARM_BOOST / 100 extra random ticks a work tick on the area's positions, in a
    /// shuffled order.
    fn do_boost(&mut self) {
        let mut boost = self.c.float(&key("boost"), &raw_cap(self.e, self.m)) / 100.0;
        let tank = machines2::tanks(self.e, self.m).first().cloned();
        if water_careful_care() != 0 && tank.as_ref().is_some_and(|t| t.amount <= 0) {
            self.note(Note::NoWater);
            return;
        }
        while boost > 0.0 {
            let p = self.next_boost();
            if (boost >= 1.0 || self.rand() < boost) && self.level.is_loaded(&*self.host, p) {
                self.level.block_random_tick(self.host, p);
                // `tank.drainInternal(waterCarefulCare)` (Java drains for a block that ticks randomly; every boosted position here).
                let care = water_careful_care();
                if care > 0
                    && let Some(mut t) = machines2::tanks(self.e, self.m).first().cloned()
                {
                    t.remove(care);
                    machines2::set_tank(self.e, self.m, 0, &t);
                }
            }
            boost -= 1.0;
        }
        if tank.is_some_and(|t| t.amount > 0) {
            remove_note(self.e, Note::NoWater);
        }
    }

    fn next_boost(&mut self) -> Pos {
        let (dim, pos, r) = (self.dim.clone(), self.pos, self.size);
        let empty = with_live(&dim, pos, |l| l.boost.is_empty());
        if empty {
            let mut all = Vec::new();
            let mut cur = (pos[0] - r, pos[2] - r);
            while let (next, Some(p)) = plane_next(cur, pos, r) {
                all.push(p);
                cur = next;
            }
            // Collections.shuffle with the level's random.
            for i in (1..all.len()).rev() {
                let j = level_random(self.host, self.level, |rnd| rnd.next_int_bound(i as i32 + 1)).unwrap_or(0) as usize;
                all.swap(i, j);
            }
            with_live(&dim, pos, |l| l.boost = all);
        }
        with_live(&dim, pos, |l| l.boost.pop()).unwrap_or(pos)
    }
}

/// NNList.SHELL: the 26 neighbours (Java shuffles the list once at start-up; this is its unshuffled order).
fn shell() -> impl Iterator<Item = [i32; 3]> {
    (-1..=1).flat_map(|y| (-1..=1).flat_map(move |z| (-1..=1).map(move |x| [x, y, z]))).filter(|o| *o != [0, 0, 0])
}

/// The overflow queue (`overflowQueue`, kept on the item).
fn queue(host: &dyn Host, n: &Compound) -> Vec<ItemStack> {
    glist(n, "overflowQueue").iter().filter_map(|t| if let Tag::Compound(c) = t { stack_from_nbt(host, c) } else { None }).collect()
}

fn set_queue(host: &dyn Host, n: &mut Compound, q: &[ItemStack]) {
    n.insert(js("overflowQueue"), Tag::List(q.iter().map(|s| Tag::Compound(stack_to_nbt(host, s))).collect::<Vec<_>>().into()));
}

/// getEnergyStoredScaled(scale).
pub(crate) fn energy_scaled(stored: i32, max: i32, scale: i32) -> i32 {
    if max <= 0 { 0 } else { ((scale as f32 * (stored as f32 / max as f32)).round() as i32).clamp(0, scale) }
}

/// TileFarmStation's tick: the water ticket, the rain, then (with redstone) checkProgress.
pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &'static Mach, passed: bool) {
    let dim = host.dimension().to_owned();
    let before = notes(e);
    let cap = raw_cap(e, m);
    let size = farm_size(c, &cap);
    si(&mut e.nbt, "hz_range", size);
    with_live(&dim, pos, |l| l.seen = SERVER_TICKS.load(std::sync::atomic::Ordering::Relaxed));
    watering(host, level, pos, &dim, e, m, size, passed);
    rain(host, level, pos, e, m);
    if passed {
        let mut f = Farm { host: &mut *host, level, pos, dim: dim.clone(), e: &mut *e, c, m, size, fake: None };
        // checkProgress: every minute the passing notifications go.
        if work(f.e, 1200) {
            let n = notes(f.e) & !AUTO_CLEANUP;
            set_notes(f.e, n);
        }
        if cap.none {
            set_single(f.e, Note::NoCap);
        } else if try_use_power(c, f.e, m) {
            remove_note(f.e, Note::NoPower);
            let interval = 10 - energy_scaled(energy(f.e), max_energy(c, f.e, m), 8);
            if work(f.e, interval.max(1)) {
                if f.output_full() {
                    f.note(Note::OutputFull);
                } else {
                    remove_note(f.e, Note::OutputFull);
                    f.do_tick();
                }
                if config::bool(k::FARM_ENABLE_CAREFUL_CARE) {
                    f.do_boost();
                }
            }
        } else {
            set_single(f.e, Note::NoPower);
        }
    }
    if notes(e) != before {
        crate::power::queue_sync(&dim, pos);
    }
}

/// tryToUsePower: the use a tick at the capacitor, taken only whole.
fn try_use_power(c: &Caches, e: &mut Fields, m: &Mach) -> bool {
    let want = power_use(c, e, m);
    if want <= 0 {
        return true;
    }
    if want <= energy(e) {
        use_power(c, e, m, want);
        return true;
    }
    false
}

/// isActive: power and redstone (its ContinuousTask is always there).
pub(crate) fn is_active(e: &Fields) -> bool {
    energy(e) > 0 && gi(&e.nbt, "redstoneCheckPassed", 1) != 0
}

/// TicketFarmingStation and canWater. Forge's FarmlandWaterManager asked the farm (canWater, taking 1 mB) each time
/// farmland in its area (the level below it) checked for water; Sunrise's water ticket has no question, so the farm
/// holds a ticket over that area while it could water (redstone, power, water in the tank), and the water the farmland
/// would have drawn is taken by its expected rate: each farmland block is random-ticked randomTickSpeed / 4096 times a
/// tick. With an empty tank the ticket goes and "No Water" shows, as canWater did.
#[allow(clippy::too_many_arguments)]
fn watering(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, dim: &str, e: &mut Fields, m: &Mach, size: i32, passed: bool) {
    let r = size;
    let bounds = [pos[0] - r, pos[1] - 1, pos[2] - r, pos[0] + r + 1, pos[1], pos[2] + r + 1];
    let t = gi(&e.nbt, "hz_t", 0);
    if t % 20 == 0 {
        let mut land = Vec::new();
        for x in bounds[0]..bounds[3] {
            for z in bounds[2]..bounds[5] {
                let p = [x, pos[1] - 1, z];
                if level.block(&*host, p).is_some_and(|b| b.id(&*host) == Some(FARMLAND)) {
                    land.push(p);
                }
            }
        }
        with_live(dim, pos, |l| l.farmland = land);
    }
    let mut tank = machines2::tanks(e, m).first().cloned();
    let has_water = tank.as_ref().is_some_and(|t| t.amount > 0);
    let can = passed && energy(e) > 0;
    let n = with_live(dim, pos, |l| l.farmland.len());
    if can && n > 0 {
        let speed = match level.game_rule(&*host, "minecraft:random_tick_speed") {
            Ok(Some(GameRuleValue::Int(v))) => v.max(0),
            _ => 3,
        };
        let due = with_live(dim, pos, |l| {
            l.water_debt += n as f64 * f64::from(speed) / 4096.0;
            let whole = l.water_debt.floor();
            l.water_debt -= whole;
            whole as i32
        });
        if due > 0 {
            if has_water || water_per_farmland() == 0 {
                if let Some(t) = tank.as_mut() {
                    t.remove(due * water_per_farmland());
                    machines2::set_tank(e, m, 0, t);
                }
                // waterFarmlandParticles, over a farmland block of the area.
                if config::bool(k::FARM_WATER_FARMLAND_PARTICLES) {
                    let pick = level_random(host, level, |rnd| rnd.next_int_bound(n as i32)).unwrap_or(0) as usize;
                    if let Some(p) = with_live(dim, pos, |l| l.farmland.get(pick).copied()) {
                        water_particles(host, level, up(up(p)));
                    }
                }
                if tank.as_ref().is_some_and(|t| t.amount > 0) {
                    remove_note(e, Note::NoWater);
                }
            } else {
                set_note(e, Note::NoWater);
            }
        }
    }
    let wet = can && (water_per_farmland() == 0 || tank.as_ref().is_some_and(|t| t.amount > 0));
    let held = with_live(dim, pos, |l| l.ticket);
    match (wet, held) {
        (true, Some((_, b))) if b == bounds => {}
        (true, old) => {
            if let Some((t, _)) = old {
                let _ = t.remove(host);
            }
            let new = level.add_water_ticket(host, [bounds[0], bounds[1], bounds[2]], [bounds[3], bounds[4], bounds[5]]);
            with_live(dim, pos, |l| l.ticket = new.map(|t| (t, bounds)));
        }
        (false, Some((t, _))) => {
            let _ = t.remove(host);
            with_live(dim, pos, |l| l.ticket = None);
        }
        (false, None) => {}
    }
}

/// PacketSpawnParticles(WATER_DROP, WATER_SPLASH, PORTAL).
fn water_particles(host: &mut dyn ServerHost, level: LevelRef, p: Pos) {
    let Some(k) = KEYS.get() else { return };
    let at = centre(p);
    for key in [k.drip, k.splash, k.portal] {
        let _ = level.send_particles(host, &ParticleOptions::simple(key), None, at, [0.25, 0.25, 0.25], 0.0, 3);
    }
}

/// BlockFarmStation.fillWithRain: 26.3's precipitation tick reaches a column 1 / (48 x 256) of the ticks (there is no
/// precipitation hook, so the farm draws that itself); rain on it (rainWaterChance) puts 100 mB into the tank.
fn rain(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let hit = level_random(host, level, |r| r.next_int_bound(48 * 256)).unwrap_or(1) == 0;
    if !hit || !level.is_raining_at(&*host, up(pos)).unwrap_or(false) {
        return;
    }
    if next_float(host) >= rain_water_chance() {
        return;
    }
    if let Some(mut t) = machines2::tanks(e, m).first().cloned() {
        t.fluid = Some("minecraft:water".into());
        t.amount = (t.amount + rain_water_amount()).min(t.capacity);
        machines2::set_tank(e, m, 0, &t);
    }
}

// ---- Particles

pub(crate) struct Keys {
    pub portal: ParticleKey,
    pub drip: ParticleKey,
    pub splash: ParticleKey,
}

pub(crate) static KEYS: std::sync::OnceLock<Keys> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        portal: r.particle_key("minecraft:portal"),
        drip: r.particle_key("minecraft:dripping_water"),
        splash: r.particle_key("minecraft:splash"),
    });
}

// ---- Buttons (checked on the server)

pub(crate) const B_LOCK: i32 = 1200; // + slot 5..8

pub(crate) fn menu_button(e: &mut Fields, id: i32) -> bool {
    match id {
        1205..=1208 => {
            // toggleLockedState(slot).
            let bit = 1 << (id - B_LOCK - 5);
            let v = locked_bits(&e.nbt) ^ bit;
            si(&mut e.nbt, "lockedSlots", v);
            true
        }
        _ => false,
    }
}

/// What the item keeps, and what the client draws with.
pub(crate) const KEPT: [&str; 2] = ["lockedSlots", "overflowQueue"];
pub(crate) const UPDATE: [&str; 3] = ["lockedSlots", "notes", "hz_range"];

// ---- The screen (GuiFarmStation)

const TEX: &str = "enderio:gui/40/farm_station";
pub(crate) const WIDTH: f32 = 184.0;
pub(crate) const HEIGHT: f32 = 169.0;
const TANK_RECT: [f32; 4] = [-35.0, 14.0, 16.0, 47.0];
const POWER_RECT: [f32; 4] = [16.0, 14.0, 9.0, 45.0];
const RANGE_BUTTON: [f32; 4] = [163.0, 43.0, 16.0, 16.0];
const LOCK_BUTTONS: [[f32; 4]; 4] = [[36.0, 43.0, 16.0, 16.0], [88.0, 43.0, 16.0, 16.0], [36.0, 63.0, 16.0, 16.0], [88.0, 63.0, 16.0, 16.0]];
const ICON_LOCK: [[f32; 2]; 2] = [[32.0, 192.0], [48.0, 192.0]];
const ICON_RANGE: [[f32; 2]; 2] = [[144.0, 176.0], [160.0, 176.0]];
/// Data slots of this screen (the framework's 0..18 and the tank's 50.. stay).
const D_LOCKS: usize = 19;

pub(crate) const SLOTS: [[f32; 2]; 16] = [
    [44.0, 19.0], [62.0, 19.0], [80.0, 19.0], [116.0, 19.0], [134.0, 19.0], [53.0, 44.0], [71.0, 44.0], [53.0, 62.0], [71.0, 62.0],
    [107.0, 44.0], [125.0, 44.0], [143.0, 44.0], [107.0, 62.0], [125.0, 62.0], [143.0, 62.0], [12.0, 63.0],
];

/// FarmStationContainer's ghost backgrounds: what each empty slot takes, cycling each second (FarmersRegistry's
/// slotItems lists, as 26.3 items).
const GHOST_HOES: &[&str] = &["minecraft:wooden_hoe", "minecraft:stone_hoe", "minecraft:iron_hoe", "minecraft:diamond_hoe", "minecraft:golden_hoe"];
const GHOST_AXES: &[&str] =
    &["minecraft:wooden_axe", "minecraft:stone_axe", "minecraft:iron_axe", "minecraft:diamond_axe", "minecraft:golden_axe", "enderio:dark_steel_axe"];
const GHOST_EXTRA: &[&str] = &["minecraft:shears", "enderio:dark_steel_shears", "enderio:dark_steel_treetap"];
const GHOST_FERT: &[&str] = &["minecraft:bone_meal"];
const GHOST_SEEDS: &[&str] = &[
    "minecraft:oak_sapling", "minecraft:spruce_sapling", "minecraft:birch_sapling", "minecraft:jungle_sapling", "minecraft:acacia_sapling",
    "minecraft:dark_oak_sapling", "minecraft:wheat_seeds", "minecraft:carrot", "minecraft:potato", "minecraft:red_mushroom",
    "minecraft:brown_mushroom", "minecraft:nether_wart", "minecraft:sugar_cane", "minecraft:pumpkin_seeds", "minecraft:melon_seeds",
    "minecraft:cactus", "minecraft:cocoa_beans",
];
const GHOST_PRODUCE: &[&str] = &[
    "minecraft:oak_log", "minecraft:spruce_log", "minecraft:birch_log", "minecraft:jungle_log", "minecraft:acacia_log", "minecraft:dark_oak_log",
    "minecraft:wheat", "minecraft:oak_leaves", "minecraft:apple", "minecraft:melon_slice", "minecraft:pumpkin", "minecraft:dandelion",
    "minecraft:poppy",
];

fn ghost_list(slot: usize) -> &'static [&'static str] {
    match slot {
        0 => GHOST_HOES,
        1 => GHOST_AXES,
        2 => GHOST_EXTRA,
        3 | 4 => GHOST_FERT,
        5..=8 => GHOST_SEEDS,
        9..=14 => GHOST_PRODUCE,
        _ => &[],
    }
}

/// The client's farm screens showing their range (TileFarmStation.showingRange, the client's own toggle).
static SHOWING: Mutex<Option<HashSet<(String, Pos)>>> = Mutex::new(None);

fn showing<T>(f: impl FnOnce(&mut HashSet<(String, Pos)>) -> T) -> T {
    f(SHOWING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new))
}

fn shown_here(host: &dyn ClientHost) -> bool {
    let Some(pos) = host.screen_pos() else { return false };
    showing(|s| s.contains(&(host.dimension().to_owned(), pos)))
}

fn the_menu_slot(host: &dyn ClientHost, slot: usize) -> Option<ItemStack> {
    let menu = host.local_player()?.container_menu(host)?;
    menu.slot(host, slot).flatten()
}

pub(crate) fn fill_data(e: &Fields, d: &mut [i32]) {
    d[D_LOCKS] = locked_bits(&e.nbt) & 0xF;
}

pub(crate) fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    spr(d, TEX, o, [0.0, 0.0], [0.0, 0.0, WIDTH, HEIGHT]);
    // The tank beside the screen (hasTank), its water over the gauge.
    spr(d, TEX, o, [-42.0, 0.0], [214.0, 0.0, 42.0, 72.0]);
    let (amount, capacity) = (get2(data, D_TANK0 + 1), get2(data, D_TANK0 + 3));
    if amount > 0 {
        machines2::gui_tank(d, o, "minecraft:water", capacity, amount, TANK_RECT);
    }
    // The ghost backgrounds of empty slots, greyed.
    let second = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis()) / 1000) as usize;
    for (slot, at) in SLOTS.iter().enumerate().take(15) {
        let list = ghost_list(slot);
        if list.is_empty() || the_menu_slot(host, slot).is_some() {
            continue;
        }
        if let Some(st) = new_stack(list[(second + slot) % list.len()], 1) {
            d.item_stack(&st, [o[0] + at[0], o[1] + at[1]], 16.0);
            spr_alpha(d, TEX, o, *at, [at[0], at[1], 16.0, 16.0], 0.75);
        }
    }
    // Locked seed slots are darkened (drawForegroundImpl).
    for slot in 5..=8usize {
        if data[D_LOCKS] & (1 << (slot - 5)) != 0 {
            let at = SLOTS[slot];
            fill(d, o, [at[0], at[1], 16.0, 16.0], 0x4000_0000);
        }
    }
    if data[D_CAP] == 0 {
        icon(d, o, SLOTS[CAP_SLOT], crate::ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
    }
    power_bar(d, o, POWER_RECT, f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
    for (i, r) in LOCK_BUTTONS.iter().enumerate() {
        let on = data[D_LOCKS] & (1 << i) != 0;
        button(d, o, *r, on, mouse);
        icon(d, o, [r[0], r[1]], ICON_LOCK[usize::from(on)], [16.0, 16.0], [16.0, 16.0]);
    }
    let shown = shown_here(host);
    button(d, o, RANGE_BUTTON, shown, mouse);
    icon(d, o, [RANGE_BUTTON[0], RANGE_BUTTON[1]], ICON_RANGE[usize::from(shown)], [16.0, 16.0], [16.0, 16.0]);
    // The corners' names over the seed slots, yellow.
    for (s, x, y) in [("SW", 55.0, 48.0), ("NW", 55.0, 66.0), ("SE", 73.0, 48.0), ("NE", 73.0, 66.0)] {
        text(d, s, o[0] + x, o[1] + y, 0xFFFF_FF59, true);
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if inside(POWER_RECT, at) {
        if data[D_CAP] == 0 {
            lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
        } else {
            lines.push(lang(host, "enderio.gui.farm.baseUse", "Base Use: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1));
            lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
        }
    } else if inside(TANK_RECT, at) {
        lines.push(lang(host, "enderio.gui.tank.tank", "Tank"));
        let (a, cap) = (get2(data, D_TANK0 + 1), get2(data, D_TANK0 + 3));
        let name = if a > 0 { format!(" of {}", host.fluid_name("minecraft:water")) } else { String::new() };
        lines.push(format!("{} / {} mB{name}", commas(i64::from(a)), commas(i64::from(cap))));
    } else if inside(RANGE_BUTTON, at) {
        lines.push(if shown_here(host) {
            lang(host, "enderio.gui.ranged.hideRange", "Hide Range")
        } else {
            lang(host, "enderio.gui.ranged.showRange", "Show Range")
        });
    }
}

pub(crate) fn click(host: &dyn ClientHost, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    let _ = data;
    if right {
        return None;
    }
    if inside(RANGE_BUTTON, at) {
        if let Some(pos) = host.screen_pos() {
            let k = (host.dimension().to_owned(), pos);
            showing(|s| {
                if !s.remove(&k) {
                    s.insert(k);
                }
            });
        }
        return None;
    }
    LOCK_BUTTONS.iter().position(|r| inside(*r, at)).map(|i| B_LOCK + 5 + i as i32)
}

pub(crate) fn tint_rects() -> Vec<([f32; 4], bool)> {
    let sq = |i: usize| [SLOTS[i][0], SLOTS[i][1], 16.0, 16.0];
    let mut out: Vec<([f32; 4], bool)> = INPUTS.iter().map(|&i| (sq(i), true)).collect();
    out.push(([TANK_RECT[0] - 2.0, TANK_RECT[1] - 2.0, TANK_RECT[2] + 4.0, TANK_RECT[3] + 4.0], true));
    out.extend(OUTPUTS.iter().map(|&i| (sq(i), false)));
    out
}

// ---- In the world: the range box (RangeParticle) and the notifications over the block (FarmingStationSpecialRenderer)

/// The client's farm notifications seen this frame: position and lines.
static NOTES_SEEN: Mutex<Vec<(Pos, u32, std::time::Instant)>> = Mutex::new(Vec::new());

/// `block_entity_submit` of a farm: its notifications, drawn with the world's geometry.
pub(crate) fn submit(event: &mut BlockEntitySubmitEvent<'_>) {
    if event.block != FARM {
        return;
    }
    let f = view_fields(&event.entity);
    let n = notes(&f);
    let mut g = NOTES_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|(p, ..)| *p != event.pos);
    if n != 0 {
        g.push((event.pos, n, std::time::Instant::now()));
    }
}

/// `submit_custom_geometry`: the range boxes of the farms whose screens show them, and the notifications (as name
/// tags: billboarded text 0.25 high, one line every 0.375 up from 1.5 over the block).
pub(crate) fn draw_world(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let dim = host.dimension().to_owned();
    let level = host.level(&dim);
    let shown: Vec<Pos> = showing(|s| s.iter().filter(|(d, _)| *d == dim).map(|(_, p)| *p).collect());
    let mut quads = Vec::new();
    for pos in shown {
        let Some(level) = level else { break };
        if !level.block(host, pos).is_some_and(|b| b.id(host) == Some(FARM)) {
            showing(|s| s.remove(&(dim.clone(), pos)));
            continue;
        }
        let r = host.block_entity(level, pos).and_then(|b| b.data(host)).map_or(1, |n| gi(&n, "hz_range", 1));
        let (x0, y0, z0) = (f64::from(pos[0] - r), f64::from(pos[1]), f64::from(pos[2] - r));
        let (x1, y1, z1) = (f64::from(pos[0] + r + 1), f64::from(pos[1] + 1), f64::from(pos[2] + r + 1));
        // RangeParticle's colour (0.57, 0.32, 0.08, 0.4).
        let col = 0x6691_5215;
        let faces = [
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
        ];
        quads.extend(faces.iter().map(|c| WorldQuad::new(*c, col, WorldDepth::Tested)));
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
    let seen: Vec<(Pos, u32)> = {
        let mut g = NOTES_SEEN.lock().unwrap_or_else(|e| e.into_inner());
        g.retain(|(.., t)| t.elapsed().as_millis() < 250);
        g.iter().map(|(p, n, _)| (*p, *n)).collect()
    };
    if config::bool(k::FARM_DISABLE_FARM_NOTIFICATION) {
        return;
    }
    for (pos, n) in seen {
        let mut offset = 0.0;
        for (i, (k, english)) in NOTE_KEYS.iter().enumerate() {
            if n & (1 << i) == 0 {
                continue;
            }
            let line = lang(host, &format!("enderio.farm.note.{k}"), english);
            let mut options = NameTagOptions::default();
            options.background = true;
            options.light = 0xF0;
            let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 1.0 + offset, f64::from(pos[2]) + 0.5];
            let _ = draw.name_tag(at, &Text::literal(line), options);
            offset += 0.375;
        }
    }
}

pub(crate) fn closed() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_slots_by_corner() {
        let f = [0, 64, 0];
        assert_eq!(seed_slot(f, [-1, 64, 1]), 5); // SW
        assert_eq!(seed_slot(f, [0, 64, 1]), 5);
        assert_eq!(seed_slot(f, [1, 64, 0]), 6); // SE
        assert_eq!(seed_slot(f, [1, 64, 3]), 6);
        assert_eq!(seed_slot(f, [-1, 64, 0]), 7); // NW
        assert_eq!(seed_slot(f, [-2, 64, -2]), 7);
        assert_eq!(seed_slot(f, [0, 64, -1]), 8); // NE
        assert_eq!(seed_slot(f, [2, 64, -1]), 8);
        // The farm's own position: SEED4 (FarmLogic's handleExtraItem with no position).
        assert_eq!(seed_slot(f, f), 8);
    }

    #[test]
    fn the_plane_goes_x_first_then_z() {
        let f = [10, 64, 20];
        let mut cur = (9, 19);
        let mut all = Vec::new();
        while let (next, Some(p)) = plane_next(cur, f, 1) {
            all.push(p);
            cur = next;
        }
        assert_eq!(all.len(), 9);
        assert_eq!(all[0], [9, 64, 19]);
        assert_eq!(all[1], [10, 64, 19]);
        assert_eq!(all[3], [9, 64, 20]);
        assert_eq!(all[8], [11, 64, 21]);
    }

    #[test]
    fn energy_scaled_rounds_and_clamps() {
        assert_eq!(energy_scaled(0, 1000, 8), 0);
        assert_eq!(energy_scaled(1000, 1000, 8), 8);
        assert_eq!(energy_scaled(500, 1000, 8), 4);
        assert_eq!(energy_scaled(60, 1000, 8), 0);
        assert_eq!(energy_scaled(70, 1000, 8), 1);
        assert_eq!(energy_scaled(5, 0, 8), 0);
    }

    #[test]
    fn shell_is_the_26_neighbours() {
        let all: Vec<[i32; 3]> = shell().collect();
        assert_eq!(all.len(), 26);
        assert!(!all.contains(&[0, 0, 0]));
    }

    #[test]
    fn auto_cleanup_notes() {
        for (n, auto) in [(Note::NoSeeds, true), (Note::NoAxe, true), (Note::NoHoe, true), (Note::NoTreetap, true), (Note::NoShears, true)] {
            assert_eq!(AUTO_CLEANUP & (1 << n as u32) != 0, auto);
        }
        for n in [Note::OutputFull, Note::NoPower, Note::NoCap, Note::NoWater] {
            assert_eq!(AUTO_CLEANUP & (1 << n as u32), 0);
        }
    }
}
