//! The mob machines on the machine framework (`machine.rs`): the powered spawner (TilePoweredSpawner, SpawnerLogic),
//! the creative spawner (TileCreativeSpawner) and Killer Joe (TileKillerJoe, FakePlayerKillerJoe), with their screens
//! (GuiPoweredSpawner, GuiCreativeSpawner, GuiKillerJoe), the spawner's entity data (EntityDataRegistry, read from
//! `data/enderio/recipe/powered_spawner/*.json`), the anvil recipe that binds a spawner to a broken spawner's mob, the
//! spawned mobs' despawn protection, the notifications over the spawner and the range boxes.
//!
//! Where things run:
//! - the tick (energy, the task, Killer Joe's swing timer, mending, wireless charging) is the block entity's;
//! - the spawns and Killer Joe's attacks run at the level's tick (`level_tick`), where Sunrise lets a fake player act
//!   and a new mob joins at once (in a block entity's tick an open transaction would refuse the fake's action and
//!   leave a spawned mob's handle stale until the commit);
//! - the screens ask; every button is a menu button the server checks (`menu_button`), the creative spawner's only
//!   from an operator.

use crate::config;
use crate::machine::*;
use crate::machines2::{self, gui_tank};
use crate::recipes::{Caches, Ing, caches, ingredient};
use crate::ui::{self, button, fill, icon, inside, power_bar, progress, rft, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub(crate) const SPAWNER: &str = "enderio:powered_spawner";
pub(crate) const CREATIVE: &str = "enderio:creative_spawner";
pub(crate) const JOE: &str = "enderio:killer_joe";
const SOUL_VIAL: &str = "enderio:soul_vial";
const FILLED_VIAL: &str = "enderio:filled_soul_vial";
const BROKEN_SPAWNER: &str = "enderio:broken_spawner";
const NUTRIENT: &str = "enderio:nutrient_distillation";

/// The framework kinds this module answers for.
pub(crate) fn ours(m: &Mach) -> bool {
    matches!(m.kind, Kind::Spawner | Kind::CreativeSpawner | Kind::KillerJoe)
}

// ======== Config (SpawnerConfig, KillerJoeConfig: Java's defaults)

/// powerSpawnerAddSpawnerCost: the levels the anvil asks to bind a broken spawner's mob.
pub(crate) fn add_spawner_cost() -> i32 { config::i32(config::k::SPAWNER_POWER_SPAWNER_ADD_SPAWNER_COST) }
/// poweredSpawnerDespawnTimeSeconds.
pub(crate) fn despawn_seconds() -> i64 { config::int(config::k::SPAWNER_POWERED_SPAWNER_DESPAWN_TIME_SECONDS) }
/// poweredSpawnerSpawnRange (X/Z).
pub(crate) fn spawn_range() -> i32 { config::i32(config::k::SPAWNER_POWERED_SPAWNER_SPAWN_RANGE) }
pub(crate) fn min_delay() -> i32 { config::i32(config::k::SPAWNER_POWERED_SPAWNER_MIN_DELAY_TICKS) }
pub(crate) fn max_delay() -> i32 { config::i32(config::k::SPAWNER_POWERED_SPAWNER_MAX_DELAY_TICKS) }
/// poweredSpawnerMaxPlayerDistance: 0 removes the player check.
pub(crate) fn max_player_distance() -> i32 { config::i32(config::k::SPAWNER_POWERED_SPAWNER_MAX_PLAYER_DISTANCE) }
pub(crate) fn spawn_count() -> i32 { config::i32(config::k::SPAWNER_POWERED_SPAWNER_SPAWN_COUNT) }
pub(crate) fn max_nearby() -> usize { config::int(config::k::SPAWNER_POWERED_SPAWNER_MAX_NEARBY_ENTITIES) as usize }
pub(crate) fn max_spawn_tries() -> i32 { config::i32(config::k::SPAWNER_POWERED_SPAWNER_MAX_SPAWN_TRIES) }
/// homeZoneEnabled, homeZoneSize, homeZoneLimit (the creative spawner).
pub(crate) fn home_zone() -> bool { config::bool(config::k::CREATIVE_HOME_ZONE_ENABLED) }
pub(crate) fn home_zone_size() -> i32 { config::i32(config::k::CREATIVE_HOME_ZONE_SIZE) }
pub(crate) fn home_zone_limit() -> usize { config::int(config::k::CREATIVE_HOME_ZONE_LIMIT) as usize }

pub(crate) fn joe_attack_height() -> f64 { config::f64(config::k::KILLERJOE_KILLER_JOE_ATTACK_HEIGHT) }
pub(crate) fn joe_attack_width() -> f64 { config::f64(config::k::KILLERJOE_KILLER_JOE_ATTACK_WIDTH) }
pub(crate) fn joe_attack_length() -> f64 { config::f64(config::k::KILLERJOE_KILLER_JOE_ATTACK_LENGTH) }
pub(crate) fn joe_xp_height() -> f64 { config::f64(config::k::KILLERJOE_KILLER_JOE_HOOVER_XP_HEIGHT) }
pub(crate) fn joe_xp_width() -> f64 { config::f64(config::k::KILLERJOE_KILLER_JOE_HOOVER_XP_WIDTH) }
pub(crate) fn joe_xp_length() -> f64 { config::f64(config::k::KILLERJOE_KILLER_JOE_HOOVER_XP_LENGTH) }
/// killerJoeMustSee.
pub(crate) fn joe_must_see() -> bool { config::bool(config::k::KILLERJOE_KILLER_JOE_MUST_SEE) }
/// killerMendingEnabled.
pub(crate) fn joe_mending() -> bool { config::bool(config::k::KILLERJOE_KILLER_MENDING_ENABLED) }
/// killerJoeNutrientUsePerAttackMb.
pub(crate) fn joe_nutrient_per_attack() -> i32 { config::i32(config::k::KILLERJOE_KILLER_JOE_NUTRIENT_USE_PER_ATTACK_MB) }
/// The tank: SmartTank(nutrient distillation, 2000); getActivationAmount: 70% of it.
pub(crate) const JOE_TANK: i32 = 2000;
pub(crate) const JOE_ACTIVATION: i32 = (JOE_TANK as f32 * 0.7) as i32;
/// FakePlayerKillerJoe's UUID (3baa66fa-a69a-11e4-89d3-123b93f75cba) and DUMMY_PROFILE's name.
const JOE_UUID: u128 = 0x3baa_66fa_a69a_11e4_89d3_123b_93f7_5cba;
const JOE_NAME: &str = "[Killer Joe]";
/// TileKillerJoe.getArmSwingAnimationEnd.
const SWING_TICKS: i64 = 6;

// ======== Notifications (SpawnerNotification), a bit each

pub(crate) const N_AREA_FULL: i32 = 1;
pub(crate) const N_NO_LOCATION_FOUND: i32 = 2;
pub(crate) const N_NO_LOCATION_AT_ALL: i32 = 4;
pub(crate) const N_BAD_SOUL: i32 = 8;
pub(crate) const N_NO_PLAYER: i32 = 16;
pub(crate) const N_DENIED: i32 = 32;
const NOTES: [(i32, &str, &str); 6] = [
    (N_AREA_FULL, "areaFull", "Too many mobs"),
    (N_NO_LOCATION_FOUND, "noLocationFound", "No space found"),
    (N_NO_LOCATION_AT_ALL, "noLocationAtAll", "No viable space"),
    (N_BAD_SOUL, "badSoul", "Bad soul, cannot create entity"),
    (N_NO_PLAYER, "noPlayer", "No player in range"),
    (N_DENIED, "denied", "Denied by another mod"),
];

// ======== Buttons and data slots

const B_SPAWN_MODE: i32 = 450;
/// D_X: the spawner's mode (1 spawn, 0 capture), D_X + 1 its notifications.
const D_MODE_X: usize = D_X;

// ======== The spawner's entity data (EntityDataRegistry, Entity.java's wildcards)

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Selector {
    Exact(String),
    /// WILDCARD1 `ns:pre*post` (ns may be `*`) and WILDCARD2 `pre*post:path` (path may be `*`).
    Path { ns: Option<String>, pre: String, post: String },
    Domain { pre: String, post: String, path: Option<String> },
}

impl Selector {
    pub(crate) fn parse(name: &str) -> Option<Selector> {
        let name = name.trim();
        if !name.contains('*') {
            let id = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
            return Some(Selector::Exact(id));
        }
        let (a, b) = name.split_once(':')?;
        let ok = |s: &str| s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if b.matches('*').count() == 1 && (a == "*" || (ok(a) && !a.is_empty())) {
            let (pre, post) = b.split_once('*')?;
            if ok(pre) && ok(post) {
                return Some(Selector::Path { ns: (a != "*").then(|| a.to_owned()), pre: pre.into(), post: post.into() });
            }
        }
        if a.matches('*').count() == 1 && (b == "*" || (ok(b) && !b.is_empty())) {
            let (pre, post) = a.split_once('*')?;
            if ok(pre) && ok(post) {
                return Some(Selector::Domain { pre: pre.into(), post: post.into(), path: (b != "*").then(|| b.to_owned()) });
            }
        }
        None
    }

    pub(crate) fn test(&self, id: &str) -> bool {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let wild = |s: &str, pre: &str, post: &str| s.len() >= pre.len() + post.len() && s.starts_with(pre) && s.ends_with(post);
        match self {
            Selector::Exact(e) => e == id,
            Selector::Path { ns: n, pre, post } => n.as_deref().is_none_or(|n| n == ns) && wild(path, pre, post),
            Selector::Domain { pre, post, path: p } => p.as_deref().is_none_or(|p| p == path) && wild(ns, pre, post),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct EntityEntry {
    pub selector: Selector,
    pub cost: f64,
    pub disabled: bool,
    pub soulvial: bool,
    pub clone: bool,
}

/// EntityDataRegistry: the defaults (`*`), the entries in order, and the ender dragon's own (blacklisted, never cheap).
#[derive(Clone, Debug)]
pub(crate) struct EntityData {
    pub default_cost: f64,
    pub default_disabled: bool,
    pub default_soulvial: bool,
    /// `*boss*`: whether bosses may go into a vial (CapturedMob.setBossesBlacklisted).
    pub bosses_soulvial: bool,
    pub entries: Vec<EntityEntry>,
}

impl Default for EntityData {
    fn default() -> Self {
        EntityData {
            default_cost: 1.0,
            default_disabled: false,
            default_soulvial: true,
            bosses_soulvial: true,
            entries: vec![EntityEntry { selector: Selector::Exact("minecraft:ender_dragon".into()), cost: f64::MAX, disabled: true, soulvial: false, clone: true }],
        }
    }
}

impl EntityData {
    /// Entity.register for each `entities` element of the recipe files.
    pub(crate) fn add(&mut self, name: &str, cost: f64, disabled: bool, soulvial: bool, clone: bool) {
        match name.trim() {
            "*" | "*:*" => {
                self.default_cost = cost;
                self.default_disabled = disabled;
                self.default_soulvial = soulvial;
            }
            "*boss*" | "*:*boss*" => self.bosses_soulvial = soulvial,
            n => {
                if let Some(selector) = Selector::parse(n) {
                    self.entries.push(EntityEntry { selector, cost, disabled, soulvial, clone });
                }
            }
        }
    }
    /// getCostMultiplierFor: the largest positive cost of the matching entries, else the default.
    pub(crate) fn cost(&self, id: &str) -> f64 {
        self.entries.iter().filter(|e| e.selector.test(id) && e.cost > 0.0).map(|e| e.cost).reduce(f64::max).unwrap_or(self.default_cost)
    }
    /// isBlackListedForSpawning: any matching entry disabled (the default when none matches).
    pub(crate) fn blacklisted(&self, id: &str) -> bool {
        let m: Vec<bool> = self.entries.iter().filter(|e| e.selector.test(id)).map(|e| e.disabled).collect();
        if m.is_empty() { self.default_disabled } else { m.iter().any(|b| *b) }
    }
}

struct Loaded {
    /// The recipe caches the data was read with (`caches` is made again when the recipe table changes).
    stamp: usize,
    data: EntityData,
    weapons: Option<Ing>,
}

static DATA: Mutex<Option<Loaded>> = Mutex::new(None);

fn load(host: &dyn Host) -> usize {
    let c = caches(host);
    let stamp = std::sync::Arc::as_ptr(&c) as usize;
    let mut g = DATA.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_none_or(|l| l.stamp != stamp) {
        let mut data = EntityData::default();
        for r in host.recipes_of_type("enderio:spawner_entity").iter() {
            for e in r.json.get("entities").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
                let Some(name) = e.get("entity").and_then(|x| x.as_str()) else { continue };
                let b = |k: &str, d: bool| e.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
                data.add(name, e.get("cost_multiplier").and_then(|x| x.as_f64()).unwrap_or(1.0), b("disabled", false), b("soul_vial", true), b("clone", false));
            }
        }
        // TileKillerJoe.WEAPONS and isMachineItemValidForSlot's ItemSword / ItemAxe: the sword and axe tags, the stick,
        // the dark steel sword and axe (Tinkers' weapons are not in this pack).
        let weapons = ingredient(host, &serde_json::json!(["#minecraft:swords", "#minecraft:axes", "minecraft:stick", "enderio:dark_steel_sword", "enderio:dark_steel_axe"]));
        *g = Some(Loaded { stamp, data, weapons });
    }
    stamp
}

fn with_data<T>(host: &dyn Host, f: impl FnOnce(&EntityData) -> T) -> T {
    load(host);
    let g = DATA.lock().unwrap_or_else(|e| e.into_inner());
    f(&g.as_ref().map(|l| l.data.clone()).unwrap_or_default())
}

/// EntityDataRegistry.isBlackListedForSpawning (BrokenSpawnerHandler.isBlackListed).
pub(crate) fn spawn_blacklisted(host: &dyn Host, id: &str) -> bool {
    with_data(host, |d| d.blacklisted(id))
}

/// The last data read (for the hooks without a host, after a tick read it): the cost multiplier of `id`.
fn cost_cached(id: &str) -> f64 {
    DATA.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(1.0, |l| l.data.cost(id))
}

fn is_weapon(host: &dyn Host, stack: &ItemStack) -> bool {
    load(host);
    DATA.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|l| l.weapons.as_ref().map(|w| w.test(host, stack))).unwrap_or(false)
}

// ======== Captured mobs (CapturedMob): `entityId` in the stack's custom data

/// CapturedMob.create(stack): the mob a soul vial, broken spawner or powered spawner item holds.
pub(crate) fn soul_of(stack: &ItemStack) -> Option<String> {
    let d = custom_data(stack)?;
    gs(&d, "entityId").or_else(|| gc(&d, "entity").and_then(|c| gs(c, "id"))).filter(|s| !s.is_empty())
}

/// CapturedMob.toGenericStack: an item with just the mob's id.
fn generic_stack(item: &str, mob: &str) -> Option<ItemStack> {
    let mut s = new_stack(item, 1)?;
    let mut d = Compound::new();
    ss(&mut d, "entityId", mob);
    set_custom_data(&mut s, d);
    Some(s)
}

pub(crate) fn mob_of(e: &Fields) -> Option<String> {
    gc(&e.nbt, "capturedMob").and_then(|c| gs(c, "entityId")).filter(|s| !s.is_empty())
}

fn set_mob(e: &mut Fields, mob: Option<&str>) {
    match mob {
        Some(m) => {
            let mut c = Compound::new();
            ss(&mut c, "entityId", m);
            sc(&mut e.nbt, "capturedMob", c);
        }
        None => rm(&mut e.nbt, "capturedMob"),
    }
}

/// The creative spawner's mob: its vial slot's (getEntity).
fn creative_mob(e: &Fields) -> Option<String> {
    e.items.first().cloned().flatten().and_then(|s| soul_of(&s))
}

fn spawn_mode(e: &Fields) -> bool {
    gi(&e.nbt, "isSpawnMode", 1) != 0
}

fn notes(e: &Fields) -> i32 {
    gi(&e.nbt, "hz_notes", 0)
}

/// The mob's name for a screen or tooltip (CapturedMob.getDisplayName).
pub(crate) fn mob_name(host: &dyn ClientHost, id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    lang(host, &format!("entity.{ns}.{path}"), path)
}

// ======== The framework's calls

/// getPowerUsePerTick / getMaxEnergyRecieved x the mob's cost multiplier (0 without a mob).
pub(crate) fn cost_scaled(e: &Fields, m: &Mach, v: i32) -> i32 {
    if m.kind != Kind::Spawner {
        return v;
    }
    match mob_of(e) {
        Some(id) => (f64::from(v) * cost_cached(&id)) as i32,
        None => 0,
    }
}

/// isMachineItemValidForSlot.
pub(crate) fn valid_for_slot(host: &dyn Host, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    match m.kind {
        // Only in capture mode, an empty soul vial into the input.
        Kind::Spawner => !spawn_mode(e) && slot == 0 && sid(stack) == SOUL_VIAL && soul_of(stack).is_none(),
        Kind::CreativeSpawner => match slot {
            // Filters.WITH_MOB_SOUL.
            0 => soul_of(stack).is_some(),
            1 => true,
            // The offering: what the pattern is (ItemUtil.areStacksEqual).
            2 => e.items.get(1).cloned().flatten().is_some_and(|p| p.is_stackable_with(stack)),
            _ => false,
        },
        Kind::KillerJoe => slot == 0 && is_weapon(host, stack),
        _ => false,
    }
}

/// The menu's slot rule without a host (the server's tick and `menu_valid` check the rest).
pub(crate) fn slot_rule(m: &Mach, slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    match m.kind {
        Kind::Spawner => (slot == 0 && sid(stack) == SOUL_VIAL && soul_of(stack).is_none(), None),
        Kind::CreativeSpawner => match slot {
            0 => (soul_of(stack).is_some(), Some(1)),
            1 | 2 => (true, None),
            _ => (false, None),
        },
        Kind::KillerJoe => (slot == 0, None),
        _ => (false, None),
    }
}

/// The rules that read the menu's other slots or the block entity: the spawner's mode, the creative spawner's offering
/// (the pattern slot), Killer Joe's weapons.
pub(crate) fn menu_valid(host: &dyn Host, m: &Mach, slot: usize, stack: &ItemStack, context: &MenuSlotContext) -> bool {
    let mut e = Fields { items: (0..m.slots).map(|i| context.slot(MenuContainer::Main, i)).collect(), ..Fields::default() };
    if let Some(pos) = context.pos
        && let Some(nbt) = host.level(host.dimension()).and_then(|l| host.block_entity(l, pos)).and_then(|b| b.data(host))
    {
        e.nbt = nbt;
    }
    valid_for_slot(host, &e, m, slot, stack)
}

/// The slot limits: the creative spawner's soul (InventorySlot(WITH_MOB_SOUL, 1)).
pub(crate) fn slot_limit(m: &Mach, slot: usize) -> Option<u32> {
    (m.kind == Kind::CreativeSpawner && slot == 0).then_some(1)
}

/// isActive.
pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    match m.kind {
        // TileCreativeSpawner.isActive: a free spawner (no payment template).
        Kind::CreativeSpawner => e.items.get(1).cloned().flatten().is_none(),
        Kind::KillerJoe => false,
        _ => task(e).is_some_and(|t| t.progress() >= 0.0) && energy(e) > 0 && gi(&e.nbt, "redstoneCheckPassed", 1) != 0,
    }
}

/// What the dropped item keeps besides the framework's: the spawner's mob (also at the item's root as `entityId`,
/// CapturedMob.toNbt on the stack) and mode, Killer Joe's facing.
pub(crate) fn kept(m: &Mach) -> &'static [&'static str] {
    match m.kind {
        Kind::Spawner => &["capturedMob", "isSpawnMode", "hz_notes"],
        Kind::KillerJoe => &["facing"],
        _ => &[],
    }
}

pub(crate) fn item_data(e: &Fields, m: &Mach, root: &mut Compound) {
    if m.kind == Kind::Spawner
        && let Some(mob) = mob_of(e)
    {
        ss(root, "entityId", &mob);
    }
}

/// readCustomNBT: the spawner's mob from the item (an anvil-bound or creative-tab spawner has only `entityId`).
pub(crate) fn placed_data(root: &Compound, e: &mut Fields, m: &Mach) {
    if m.kind == Kind::Spawner {
        let mob = gs(root, "entityId").filter(|s| !s.is_empty());
        set_mob(e, mob.as_deref());
    }
}

/// The placer's heading on the first tick: Killer Joe faces the way the player looked (BlockKillerJoe
/// getFacingForHeading: the machine's front turned around).
pub(crate) fn placed_yaw(e: &mut Fields, m: &Mach, yaw: f32) {
    if m.kind != Kind::KillerJoe || !yaw.is_finite() {
        return;
    }
    ss(&mut e.nbt, "facing", look_facing(yaw));
}

/// The horizontal direction a yaw looks (Util.getFacingFromEntity, turned around).
pub(crate) fn look_facing(yaw: f32) -> &'static str {
    let y = yaw.rem_euclid(360.0);
    if !(45.0..315.0).contains(&y) {
        "south"
    } else if y < 135.0 {
        "west"
    } else if y < 225.0 {
        "north"
    } else {
        "east"
    }
}

fn facing_vec(f: &str) -> [i32; 3] {
    match f {
        "north" => [0, 0, -1],
        "east" => [1, 0, 0],
        "west" => [-1, 0, 0],
        _ => [0, 0, 1],
    }
}

/// The update tag: the spawner's mob, mode and notifications, Killer Joe's facing, weapon and last swing.
pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    for k in ["capturedMob", "isSpawnMode", "hz_notes", "facing", "hz_weapon", "hz_swung"] {
        if let Some(v) = e.nbt.get(&js(k)) {
            out.insert(js(k), v.clone());
        }
    }
}

pub(crate) fn fill_data(e: &Fields, m: &Mach, d: &mut [i32]) {
    if m.kind == Kind::Spawner {
        d[D_MODE_X] = i32::from(spawn_mode(e));
        d[D_MODE_X + 1] = notes(e);
    }
}

// ======== Requests run at the level's tick

enum Req {
    /// TilePoweredSpawner.taskComplete in spawn mode / TileCreativeSpawner.processTasks: `count` tries.
    Spawn { pos: Pos, mob: String, creative: bool },
    /// Killer Joe's swing is due.
    Attack { pos: Pos },
    /// Open a spawner's screen again for its viewers (the layout changes with the mode).
    Reopen { pos: Pos, players: Vec<u128>, wait: i32 },
}

static REQS: Mutex<Vec<(String, Req)>> = Mutex::new(Vec::new());

fn request(dim: &str, r: Req) {
    REQS.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), r));
}

// ======== The tick

pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &'static Mach, passed: bool) {
    load(&*host);
    match m.kind {
        Kind::Spawner => spawner_tick(host, c, level, pos, e, m, passed),
        Kind::CreativeSpawner => creative_tick(host, pos, e, passed),
        Kind::KillerJoe => joe_tick(host, c, level, pos, e, passed),
        _ => {}
    }
}

/// The spawner breaks itself without a mob (canStartNextTask / taskComplete: world.destroyBlock(pos, true)).
fn destroy_self(host: &mut dyn ServerHost, c: &Caches, pos: Pos, e: &Fields, m: &Mach) {
    let dim = host.dimension().to_owned();
    let drop = machine_drop(&*host, c, e, m);
    with_state(|s| {
        if !s.removals.iter().any(|r| r.0 == dim && r.1 == pos) {
            s.removals.push((dim, pos, m.id.to_owned(), drop));
        }
    });
}

fn set_notes(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, n: i32) {
    if notes(e) != n {
        si(&mut e.nbt, "hz_notes", n);
        crate::power::queue_sync(host.dimension(), pos);
    }
}

/// TilePoweredSpawner on AbstractPoweredTaskEntity.processTasks (hasInputStacks is always true).
fn spawner_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    if !passed {
        return;
    }
    // checkProgress.
    if let Some(mut t) = task(e)
        && energy(e) > 0
    {
        if !t.done() {
            let want = power_use(c, e, m);
            t.used += use_power(c, e, m, want) as f32;
            set_task(e, Some(&t));
        }
        if t.done() {
            set_task(e, None);
            spawner_done(host, c, pos, e, m);
        }
    }
    if task(e).is_some() || energy(e) <= 0 {
        return;
    }
    if gi(&e.nbt, "hz_failed", 0) != 0 {
        let n = gi(&e.nbt, "hz_since", 0) + 1;
        si(&mut e.nbt, "hz_since", n);
        if n < 20 {
            return;
        }
    }
    si(&mut e.nbt, "hz_since", 0);
    // canStartNextTask.
    if mob_of(e).is_none() {
        destroy_self(host, c, pos, e, m);
        return;
    }
    let start = if spawn_mode(e) {
        let mut n = notes(e);
        if max_player_distance() > 0 && !player_near(host, level, pos, f64::from(max_player_distance())) {
            set_notes(host, pos, e, n | N_NO_PLAYER);
            false
        } else {
            n &= !N_NO_PLAYER;
            set_notes(host, pos, e, n);
            true
        }
    } else {
        set_notes(host, pos, e, 0);
        e.items[0].is_some() && e.items[1].is_none()
    };
    if start {
        // createTask: spawn mode min + round((max - min) x random), capture mode max - (max - min) / 2; over the
        // capacitor's speed-up; the energy at the per-tick use for that many ticks.
        let delay = if spawn_mode(e) {
            min_delay() + (f64::from(max_delay() - min_delay()) * next_double(host)).round() as i32
        } else {
            max_delay() - (max_delay() - min_delay()) / 2
        };
        let speed = c.float("enderio:block_powered_spawner/speed", &cap_data(e, m)).max(0.0001);
        let delay = (delay as f32 / speed) as i32;
        let per_tick = power_use(c, e, m);
        let seed = next_long(host);
        set_task(e, Some(&Task::new(7, "DummyRecipe", (per_tick * delay.max(1)) as f32, seed)));
    }
    si(&mut e.nbt, "hz_failed", i32::from(!start));
}

/// TilePoweredSpawner.taskComplete.
fn spawner_done(host: &mut dyn ServerHost, c: &Caches, pos: Pos, e: &mut Fields, m: &Mach) {
    let Some(mob) = mob_of(e) else {
        destroy_self(host, c, pos, e, m);
        return;
    };
    if spawn_mode(e) {
        request(host.dimension(), Req::Spawn { pos, mob, creative: false });
        return;
    }
    set_notes(host, pos, e, 0);
    // The capture: one empty vial becomes a vial of the mob, into the empty output.
    if e.items[0].is_none() || e.items[1].is_some() {
        return;
    }
    if let Some(res) = generic_stack(FILLED_VIAL, &mob) {
        shrink(&mut e.items[0], 1);
        e.items[1] = Some(res);
    }
}

fn player_near(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, range: f64) -> bool {
    // World.getClosestPlayer(x, y, z, range, false), measured from the block's x on every axis as Java's does.
    let x = f64::from(pos[0]) + 0.5;
    let players = host.players().server_players();
    players.iter().any(|p| {
        p.entity().level(&*host) == Some(level) && p.entity().distance_to_sqr(&*host, [x, x, x]).is_some_and(|d| d <= range * range)
    })
}

/// TileCreativeSpawner.processTasks.
fn creative_tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, passed: bool) {
    let Some(mob) = creative_mob(e) else { return };
    if !passed || !work(e, 20) {
        return;
    }
    let pattern = e.items[1].clone();
    match pattern {
        // A free spawner: once a minute.
        None => {
            if !work(e, 1200) {
                return;
            }
        }
        Some(p) => {
            if e.items[2].as_ref().map_or(0, ItemStack::count) < p.count() {
                return;
            }
            // isAreaClear and the home zone are checked where the mobs are counted (the level's tick); the payment is
            // taken now, as Java takes it after both checks: a full area keeps it (`Spawn` gives it back).
            shrink(&mut e.items[2], p.count());
            let dim = host.dimension().to_owned();
            with_paid(|s| {
                s.insert((dim, pos), p.count());
            });
        }
    }
    request(host.dimension(), Req::Spawn { pos, mob, creative: true });
}

static PAID: Mutex<Option<HashMap<(String, Pos), u32>>> = Mutex::new(None);

fn with_paid<T>(f: impl FnOnce(&mut HashMap<(String, Pos), u32>) -> T) -> T {
    f(PAID.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

// ---- Killer Joe

/// The weapon's attack cooldown (EntityPlayer.getCooldownPeriod: 20 / attack speed), the player's 4 plus the item's
/// main-hand attack speed modifiers.
pub(crate) fn cooldown_ticks(host: &dyn Host, weapon: &ItemStack) -> f32 {
    let tag = component(weapon, "minecraft:attribute_modifiers").or_else(|| host.item_default_component(weapon.item(), "minecraft:attribute_modifiers"));
    20.0 / (4.0 + attack_speed_bonus(tag.as_ref())) as f32
}

pub(crate) fn attack_speed_bonus(tag: Option<&Tag>) -> f64 {
    let list = match tag {
        Some(Tag::List(l)) => l.iter().cloned().collect::<Vec<Tag>>(),
        Some(Tag::Compound(c)) => glist(c, "modifiers").to_vec(),
        _ => return 0.0,
    };
    list.iter()
        .filter_map(|t| if let Tag::Compound(c) = t { Some(c) } else { None })
        .filter(|c| gs(c, "type").is_some_and(|t| t == "minecraft:attack_speed" || t == "attack_speed"))
        .filter(|c| gs(c, "slot").is_none_or(|s| matches!(s.as_str(), "mainhand" | "hand" | "any")))
        .filter(|c| gs(c, "operation").is_none_or(|o| o == "add_value"))
        .map(|c| gd(c, "amount", 0.0))
        .sum()
}

/// getKillBounds / getHooverBounds: the block, `height` up and down, `length` in front (from the next block on), and
/// `width` to each side. As [min, max] corners.
pub(crate) fn joe_box(pos: Pos, facing: &str, height: f64, length: f64, width: f64) -> ([f64; 3], [f64; 3]) {
    let mut min = pos.map(f64::from);
    let mut max = [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0];
    max[1] += height;
    min[1] -= height;
    let d = facing_vec(facing).map(f64::from);
    let positive = d[0] + d[2] > 0.0;
    for i in [0, 2] {
        if positive {
            max[i] += d[i] * length;
            min[i] += d[i];
        } else {
            min[i] += d[i] * length;
            max[i] += d[i];
        }
    }
    let side = if d[0] == 0.0 { 0 } else { 2 };
    min[side] -= width;
    max[side] += width;
    (min, max)
}

fn joe_facing(n: &Compound) -> String {
    gs(n, "facing").unwrap_or_else(|| "south".into())
}

fn joe_tank(e: &Fields) -> machines2::Tank {
    machines2::tanks(e, mach(JOE).expect("killer_joe is a machine")).first().cloned().unwrap_or_default()
}

/// TileKillerJoe.processTasks: the weapon shown, the swing timer (the fake player's ticksSinceLastSwing, counted only
/// while Joe could act, as FakePlayerKillerJoe.onUpdate is called), mending, wireless charging; the attack is due once
/// the cooldown is over.
fn joe_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, passed: bool) {
    // The weapon drawn in Joe's hand (renderWeapon, sent to the client).
    let weapon = e.items.first().cloned().flatten();
    let shown = weapon.as_ref().map(|w| stack_to_nbt(&*host, w));
    if gc(&e.nbt, "hz_weapon") != shown.as_ref() {
        match shown {
            Some(w) => sc(&mut e.nbt, "hz_weapon", w),
            None => rm(&mut e.nbt, "hz_weapon"),
        }
        crate::power::queue_sync(host.dimension(), pos);
    }
    if !passed || joe_tank(e).amount < JOE_ACTIVATION {
        return;
    }
    let Some(weapon) = weapon else { return };
    if joe_mending() && needs_mending(&*host, &weapon) {
        let mending = gi(&e.nbt, "hz_mending", 0) != 0 || bar_left(&*host, &weapon) > 0.1;
        si(&mut e.nbt, "hz_mending", i32::from(mending));
        if mending {
            hoover_xp(host, level, pos, e);
            if !e.items[0].as_ref().is_some_and(|w| needs_mending(&*host, w)) {
                si(&mut e.nbt, "hz_mending", 0);
            }
        }
    } else {
        si(&mut e.nbt, "hz_mending", 0);
    }
    // FakePlayerKillerJoe.onUpdate: the weapon charged by the wireless chargers in range.
    charge_wirelessly(host, c, pos, e);
    let since = gi(&e.nbt, "hz_swing", 0).saturating_add(1);
    si(&mut e.nbt, "hz_swing", since);
    let Some(weapon) = e.items[0].clone() else { return };
    if since as f32 >= cooldown_ticks(&*host, &weapon) {
        request(host.dimension(), Req::Attack { pos });
    }
}

fn max_damage(host: &dyn Host, stack: &ItemStack) -> i32 {
    match component(stack, "minecraft:max_damage").or_else(|| host.item_default_component(stack.item(), "minecraft:max_damage")) {
        Some(Tag::Int(n)) => n.max(0),
        _ => 0,
    }
}

fn enchant_level(stack: &ItemStack, ench: &str) -> i32 {
    let Some(Tag::Compound(c)) = component(stack, "minecraft:enchantments") else { return 0 };
    let map = match c.get(&js("levels")) {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    gi(&map, ench, 0)
}

/// needsMending: damaged and enchanted with Mending.
fn needs_mending(host: &dyn Host, w: &ItemStack) -> bool {
    max_damage(host, w) > 0 && w.damage() > 0 && enchant_level(w, "minecraft:mending") > 0
}

/// getDurabilityForDisplay: the share of the durability used.
fn bar_left(host: &dyn Host, w: &ItemStack) -> f64 {
    let max = max_damage(host, w);
    if max <= 0 { 0.0 } else { f64::from(w.damage() as i32) / f64::from(max) }
}

/// hooverXP: the orbs in the hoover box are drawn to Joe; one within 1.5 blocks mends the weapon, 2 durability a
/// point (what is left of the orb stays).
fn hoover_xp(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields) {
    let (min, max) = joe_box(pos, &joe_facing(&e.nbt), joe_xp_height(), joe_xp_length(), joe_xp_width() * 2.0);
    let mut orbs = Vec::new();
    let _ = level.visit_experience_orbs(&*host, min, max, &mut |o| {
        orbs.push(o);
        std::ops::ControlFlow::Continue(())
    });
    let max_dist = joe_xp_height().max(joe_xp_length().max(joe_xp_width()));
    let c = centre(pos);
    for orb in orbs {
        let ent = orb.entity();
        let Some(at) = ent.position(&*host) else { continue };
        let (dx, dy, dz) = (c[0] - at[0], c[1] - at[1], c[2] - at[2]);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist < 1.5 {
            let (Ok(value), Ok(count)) = (orb.value(&*host), orb.count(&*host)) else { continue };
            let Some(mut w) = e.items[0].clone() else { return };
            let mut xp = i64::from(value) * i64::from(count);
            let fix = (xp * 2).min(i64::from(w.damage() as i32));
            xp -= fix / 2;
            w.set_damage((w.damage() as i64 - fix).max(0) as u32);
            e.items[0] = Some(w);
            if xp > 0 {
                let _ = orb.set_count(host, 1);
                let _ = orb.set_value(host, xp.min(i64::from(i32::MAX)) as i32);
            } else {
                ent.discard(host);
            }
            if !e.items[0].as_ref().is_some_and(|w| needs_mending(&*host, w)) {
                return;
            }
        } else if dist > 0.0 {
            // MagnetUtil: pulled at 0.01 to 0.03 a tick, up over a step.
            let d = 1.0 - dist.max(0.1) / max_dist;
            let speed = 0.01 + d * 0.02;
            let v = ent.delta_movement(&*host).unwrap_or([0.0; 3]);
            let mut nv = [v[0] + dx / dist * speed, v[1] + dy / dist * speed, v[2] + dz / dist * speed];
            if dy > 0.5 {
                nv[1] = 0.12;
            }
            let _ = ent.set_delta_movement(host, nv);
        }
    }
}

/// WirelessChargedLocation.chargeItems on the weapon: each charger in range, nearest first, gives what the weapon
/// takes, up to the charger's per-tick output (ChargerConfig.singleCharger is off: every charger may give).
fn charge_wirelessly(host: &mut dyn ServerHost, c: &Caches, pos: Pos, e: &mut Fields) {
    let dim = host.dimension().to_owned();
    let chargers = crate::wireless::chargers_at(&dim, pos);
    if chargers.is_empty() {
        return;
    }
    let output = c.default_float("enderio:block_wireless_charger/charge").max(0.0) as i32;
    for (cpos, ch) in chargers {
        let Some(w) = e.items[0].clone() else { return };
        if w.count() != 1 || !(ch.active)(host, &dim, cpos) {
            continue;
        }
        let ((given, ok), left) = machines2::with_scratch(host, w, |host, place| {
            let Some(cap) = place.capability(host, &ITEM_ENERGY) else { return (0, false) };
            let room = cap.capacity(host).saturating_sub(cap.amount(host)).min(output.max(0) as u32) as i32;
            if room <= 0 {
                return (0, true);
            }
            let got = (ch.take)(host, &dim, cpos, room);
            let put = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, got.max(0) as u32).unwrap_or(0))).unwrap_or(0);
            (put, true)
        });
        if !ok {
            return;
        }
        if given > 0 {
            e.items[0] = left;
        }
    }
}

// ======== The level's tick: spawns, attacks, screens opened again

pub(crate) fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    let dim = host.dimension().to_owned();
    let mine: Vec<Req> = {
        let mut q = REQS.lock().unwrap_or_else(|e| e.into_inner());
        if q.is_empty() {
            return;
        }
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *q).into_iter().partition(|(d, _)| *d == dim);
        *q = rest;
        mine.into_iter().map(|(_, r)| r).collect()
    };
    for r in mine {
        match r {
            Req::Spawn { pos, mob, creative } => spawn_now(host, level, pos, &mob, creative),
            Req::Attack { pos } => attack_now(host, level, pos),
            Req::Reopen { pos, players, wait } => {
                if wait > 0 {
                    request(&dim, Req::Reopen { pos, players, wait: wait - 1 });
                    continue;
                }
                let Some(entity) = host.block_entity(level, pos) else { continue };
                for u in players {
                    if let Some(p) = host.player(u) {
                        with_state(|s| s.open.insert(u, pos));
                        let _ = p.open_menu(host, entity);
                    }
                }
            }
        }
    }
}

/// The mob kinds whose ids the game knows (EntityList.createEntityByIDFromName answering null resets the spawner).
fn known_kind(host: &dyn Host, id: &str) -> bool {
    static KNOWN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    let mut g = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let set = g.get_or_insert_with(|| host.entity_type_keys().into_iter().filter_map(|k| k.id(host).map(|n| n.to_string())).collect());
    set.contains(id)
}

/// Sizes learnt from a first spawn, only for a kind `entity_type_dimensions` (sunrise#6334) does not answer.
static SIZES: Mutex<Option<HashMap<String, [f64; 2]>>> = Mutex::new(None);

/// EntityType.spawnDimensionsScale: 4 for slimes and magma cubes, 2 for the sulfur cube, else 1.
fn spawn_dimensions_scale(kind: &str) -> f64 {
    match kind {
        "minecraft:slime" | "minecraft:magma_cube" => 4.0,
        "minecraft:sulfur_cube" => 2.0,
        _ => 1.0,
    }
}

fn size_of(host: &dyn Host, kind: &str) -> Option<[f64; 2]> {
    if let Some(d) = host.entity_type_dimensions(kind) {
        // EntityType.getSpawnAABB: the dimensions times spawnDimensionsScale (not in getDimensions).
        let k = spawn_dimensions_scale(kind);
        return Some([f64::from(d.width) * k, f64::from(d.height) * k]);
    }
    SIZES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(kind).copied())
}

fn learn_size(kind: &str, s: [f64; 2]) {
    SIZES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(kind.to_owned(), s);
}

/// EntityLiving.isNotColliding (useVanillaSpawnChecks off): no liquid in its box, no block collision, no other entity
/// that blocks spawns (living things, boats, minecarts).
fn space_free(host: &dyn Host, level: LevelRef, at: [f64; 3], size: [f64; 2], except: Option<EntityRef>) -> bool {
    let h = size[0] / 2.0;
    let b = [at[0] - h, at[1], at[2] - h, at[0] + h, at[1] + size[1], at[2] + h];
    if level.has_collisions(host, b) != Some(false) {
        return false;
    }
    for x in b[0].floor() as i32..=(b[3] - 1e-7).floor() as i32 {
        for y in b[1].floor() as i32..=(b[4] - 1e-7).floor() as i32 {
            for z in b[2].floor() as i32..=(b[5] - 1e-7).floor() as i32 {
                if level.fluid_state(host, [x, y, z]).is_some_and(|f| !f.is_empty()) {
                    return false;
                }
            }
        }
    }
    let mut blocked = false;
    let _ = level.visit_entities_in(host, [b[0], b[1], b[2]], [b[3], b[4], b[5]], &mut |e| {
        if Some(e) != except && blocks_spawns(host, e) {
            blocked = true;
            return std::ops::ControlFlow::Break(());
        }
        std::ops::ControlFlow::Continue(())
    });
    !blocked
}

/// Entity.preventEntitySpawning: living entities (alive), boats, minecarts.
fn blocks_spawns(host: &dyn Host, e: EntityRef) -> bool {
    if host.living(e).is_some() {
        return e.is_alive(host) == Some(true);
    }
    let kind = e.kind(host).and_then(|k| k.id(host).map(|n| n.to_string())).unwrap_or_default();
    kind.contains("boat") || kind.contains("raft") || kind.contains("minecart")
}

/// isAreaClear: fewer than `amount` living mobs of the kind within `xz` and `y` of the block.
fn area_clear(host: &dyn Host, level: LevelRef, pos: Pos, kind: &str, xz: i32, y: i32, amount: usize) -> bool {
    if amount == 0 {
        return true;
    }
    let p = pos.map(f64::from);
    let (min, max) = ([p[0] - f64::from(xz), p[1] - f64::from(y), p[2] - f64::from(xz)], [p[0] + 1.0 + f64::from(xz), p[1] + 1.0 + f64::from(y), p[2] + 1.0 + f64::from(xz)]);
    let mut n = 0;
    let _ = level.visit_entities_in(host, min, max, &mut |e| {
        if e.is_alive(host) == Some(true) && e.kind(host).and_then(|k| k.id(host).map(|n| n.to_string())).as_deref() == Some(kind) {
            n += 1;
        }
        std::ops::ControlFlow::Continue(())
    });
    n < amount
}

/// The mob and its riders and mounts leave (cleanupUnspawnedEntity).
fn cleanup(host: &mut dyn ServerHost, e: EntityRef) {
    let mut others = Vec::new();
    let _ = e.visit_passengers(&*host, &mut |p| {
        others.push(p);
        std::ops::ControlFlow::Continue(())
    });
    others.extend(e.vehicle(&*host));
    for o in others {
        o.discard(host);
    }
    e.discard(host);
}

/// Mobs that are not EntityCreature (no home area): bats, ghasts, slimes, squids and the like.
fn creature(kind: &str) -> bool {
    !matches!(
        kind,
        "minecraft:bat" | "minecraft:ghast" | "minecraft:slime" | "minecraft:magma_cube" | "minecraft:squid" | "minecraft:glow_squid" | "minecraft:phantom"
            | "minecraft:ender_dragon" | "minecraft:shulker"
    )
}

/// SpawnerLogic.trySpawnEntity: Ok on a spawn, else the notification.
fn try_spawn(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &str, creative: bool) -> Result<(), i32> {
    if !area_clear(&*host, level, pos, kind, spawn_range(), 2, max_nearby()) {
        return Err(N_AREA_FULL);
    }
    let size = size_of(&*host, kind).ok_or(N_BAD_SOUL)?;
    // #6259 runs vanilla placement and mod hooks together. Any light still runs the
    // non-light vanilla rules, so the separate Java settings only match when both are on.
    let check_rules = config::bool(config::k::SPAWNER_POWERED_SPAWNER_USE_VANILLA_SPAWN_CHECKS)
        && config::bool(config::k::SPAWNER_POWERED_SPAWNER_USE_FORGE_SPAWN_CHECKS);
    let rng = f64::from(spawn_range());
    for _ in 0..max_spawn_tries() {
        let (a, b) = (next_double(host), next_double(host));
        let x = f64::from(pos[0]) + 0.5 + (a - b) * rng;
        let y = f64::from(pos[1] + level_random(host, level, |r| r.next_int_bound(3)).unwrap_or(1) - 1);
        let (a, b) = (next_double(host), next_double(host));
        let z = f64::from(pos[2]) + 0.5 + (a - b) * rng;
        let yaw = next_float(host) * 360.0;
        let at = [x, y, z];
        if !space_free(&*host, level, at, size, None) {
            continue;
        }
        if check_rules {
            let block = at.map(|coord| coord.floor() as i32);
            if level.check_spawn_rules(&*host, kind, block, SpawnReason::Spawner, LightOverride::Real) != Ok(true) {
                continue;
            }
        }
        let Some(mob) = level.spawn_mob(host, kind, at, SpawnReason::Spawner) else {
            // Not a mob (EntityLiving), or one the level refuses (Peaceful).
            return Err(N_BAD_SOUL);
        };
        if host.mob(mob).is_none() {
            cleanup(host, mob);
            return Err(N_BAD_SOUL);
        }
        // Finalization can produce a variant larger than the registered type. Recheck
        // only those variants, without treating the spawn as a source of type dimensions.
        if let Some(actual) = mob.dimensions(&*host)
            && (actual[0] > size[0] || actual[1] > size[1])
            && !space_free(&*host, level, at, actual, Some(mob))
        {
            cleanup(host, mob);
            continue;
        }
        let _ = mob.set_rotation(host, yaw, 0.0);
        // createEntity(forceAlive): no player distance check and a despawn time: the mob stays for that time.
        if max_player_distance() <= 0 && despawn_seconds() > 0
            && let Some(t) = level.game_time(&*host)
        {
            mob.add_tag(host, &format!("{SPAWNED_TAG}{t}"));
        }
        // TileCreativeSpawner.setHome.
        if creative && home_zone() && creature(kind)
            && let Some(m) = host.mob(mob)
        {
            m.restrict_to(host, pos, home_zone_size());
        }
        // CapturedMob.getEntity: a wither skeleton holds a dark steel sword one time in ten (it almost never drops).
        if kind == "minecraft:wither_skeleton"
            && next_double(host) < 0.1
            && let Some(sword) = new_stack("enderio:dark_steel_sword", 1)
            && let Some(l) = host.living(mob)
        {
            let _ = l.set_equipment(host, EquipmentSlot::MainHand, Some(sword));
            mob.add_tag(host, SWORD_TAG);
        }
        level.level_event(host, 2004, pos, 0);
        mob.broadcast_event(host, 20);
        return Ok(());
    }
    Err(N_NO_LOCATION_FOUND)
}

/// The tag a spawned mob carries with its spawn time (Java: `spawnedByPoweredSpawner` in the entity's data).
const SPAWNED_TAG: &str = "enderio.spawned_by_powered_spawner.";
/// A wither skeleton with the spawner's dark steel sword (drop chance 0.00001).
const SWORD_TAG: &str = "enderio.spawner_sword";

/// SpawnerLogic.anyLocationInRange: some place in reach where the mob fits.
fn any_location(host: &dyn Host, level: LevelRef, pos: Pos, kind: &str) -> bool {
    let Some(size) = size_of(&*host, kind) else { return true };
    let r = spawn_range();
    let near1 = 1.0 - f64::EPSILON / 2.0;
    let lo = |p: i32| (f64::from(p) - near1 * f64::from(r)).floor() as i32;
    let hi = |p: i32| (f64::from(p) + near1 * f64::from(r)).floor() as i32;
    for x in lo(pos[0])..=hi(pos[0]) {
        for y in pos[1] - 1..=pos[1] + 1 {
            for z in lo(pos[2])..=hi(pos[2]) {
                if space_free(host, level, [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5], size, None) {
                    return true;
                }
            }
        }
    }
    false
}

fn spawn_now(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &str, creative: bool) {
    let dim = host.dimension().to_owned();
    let Some(entity) = host.block_entity(level, pos) else { return };
    if !known_kind(&*host, kind) {
        // resetCapturedMob: the spawner then breaks itself.
        if !creative {
            let mut mob = Compound::new();
            ss(&mut mob, "entityId", "");
            let mut c = Compound::new();
            sc(&mut c, "capturedMob", mob);
            let _ = entity.merge_keep(host, c);
        }
        return;
    }
    if creative {
        let paid = with_paid(|s| s.remove(&(dim.clone(), pos)));
        // isAreaClear (a paying spawner) and the home zone.
        let clear = (paid.is_none() || area_clear(&*host, level, pos, kind, spawn_range(), 2, max_nearby()))
            && (!home_zone() || area_clear(&*host, level, pos, kind, home_zone_size(), home_zone_size(), home_zone_limit()));
        if !clear {
            // The payment stays (Java checked before taking it).
            if let Some(n) = paid {
                give_back(host, entity, n);
            }
            return;
        }
        for _ in 0..spawn_count() {
            let _ = try_spawn(host, level, pos, kind, true);
        }
        return;
    }
    let mut n = entity.data(&*host).map_or(0, |d| gi(&d, "hz_notes", 0));
    let mut spawned = false;
    for _ in 0..spawn_count() {
        match try_spawn(host, level, pos, kind, false) {
            Ok(()) => {
                spawned = true;
                n &= !N_AREA_FULL;
            }
            Err(note) => n |= note,
        }
    }
    if spawned {
        n = 0;
    }
    if n & N_NO_LOCATION_FOUND != 0 {
        if any_location(&*host, level, pos, kind) { n &= !N_NO_LOCATION_AT_ALL } else { n |= N_NO_LOCATION_AT_ALL }
    }
    let mut c = Compound::new();
    si(&mut c, "hz_notes", n);
    let _ = entity.merge_keep(host, c);
    crate::power::queue_sync(&dim, pos);
}

/// The creative spawner's payment, back into its offering slot.
fn give_back(host: &mut dyn ServerHost, entity: BlockEntityRef, n: u32) {
    let pattern = entity.item_slot(&*host, 1).ok().flatten();
    let have = entity.item_slot(&*host, 2).ok().flatten();
    let Some(p) = pattern else { return };
    let next = match have {
        Some(h) => with_count(&h, h.count() + n),
        None => with_count(&p, n),
    };
    let _ = host.transaction(|host, tx| entity.set_item_slot(host, tx, 2, next.clone()).map(|_| ()).map_err(|_| ()));
}

/// The block's face midpoints (TileKillerJoe.faceMidPoints) by our face index (down, up, north, south, west, east).
const FACE_MID: [[f64; 3]; 6] = [[0.5, 0.0, 0.5], [0.5, 1.0, 0.5], [0.5, 0.5, 0.0], [0.5, 0.5, 1.0], [0.0, 0.5, 0.5], [1.0, 0.5, 0.5]];

fn face_of(f: &str) -> usize {
    match f {
        "north" => 2,
        "south" => 3,
        "west" => 4,
        _ => 5,
    }
}

/// canJoeSee: the target's eyes seen from the front face or a side face.
fn joe_sees(host: &dyn Host, level: LevelRef, pos: Pos, facing: &str, target: EntityRef) -> bool {
    let Some(eye) = target.eye_position(host) else { return false };
    let f = face_of(facing);
    let sides = match facing {
        "north" | "south" => [f, 5, 4],
        _ => [f, 2, 3],
    };
    sides.iter().any(|&s| {
        let from = [f64::from(pos[0]) + FACE_MID[s][0], f64::from(pos[1]) + FACE_MID[s][1], f64::from(pos[2]) + FACE_MID[s][2]];
        level.line_of_sight(host, from, eye) == Some(true)
    })
}

/// FakePlayerKillerJoe.faceEntity: the yaw and pitch from the fake's eye to the target's.
pub(crate) fn face_entity(eye: [f64; 3], target: [f64; 3]) -> (f32, f32) {
    let (dx, dy, dz) = (target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]);
    let h = (dx * dx + dz * dz).sqrt();
    let pitch = -(dy.atan2(h).to_degrees());
    let yaw = dz.atan2(dx).to_degrees() - 90.0;
    (wrap_degrees(yaw as f32), wrap_degrees(pitch as f32))
}

fn wrap_degrees(v: f32) -> f32 {
    let mut v = v % 360.0;
    if v >= 180.0 {
        v -= 360.0;
    }
    if v < -180.0 {
        v += 360.0;
    }
    v
}

/// The swing (TileKillerJoe.processTasks's loop): the first living thing in the kill box that can be hurt now is
/// attacked by Joe's fake player with the weapon (its enchantments, its wear, the drops and XP of a player's kill);
/// 5 mB of nutrient go, the swing timer starts again.
fn attack_now(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let Some(entity) = host.block_entity(level, pos) else { return };
    let Some(nbt) = entity.data(&*host) else { return };
    let Some(weapon) = entity.item_slot(&*host, 0).ok().flatten() else { return };
    let mut tank = machines2::Tank { fluid: None, amount: 0, capacity: JOE_TANK };
    if let Some(t) = gc(&nbt, "tank") {
        tank.amount = gi(t, "Amount", 0);
        tank.fluid = gs(t, "FluidName").filter(|f| !f.is_empty());
    }
    if tank.amount < JOE_ACTIVATION {
        return;
    }
    let facing = joe_facing(&nbt);
    let (min, max) = joe_box(pos, &facing, joe_attack_height(), joe_attack_length(), joe_attack_width());
    let mut targets = Vec::new();
    let _ = level.visit_entities_in(&*host, min, max, &mut |e| {
        targets.push(e);
        std::ops::ControlFlow::Continue(())
    });
    let Some(fake) = host.fake_player(level, JOE_UUID, JOE_NAME) else { return };
    let me = fake.entity();
    let feet = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let eye = [feet[0], feet[1] + 1.62, feet[2]];
    for t in targets {
        let mut toggle_pvp = false;
        if t == me || host.living(t).is_none() || t.is_alive(&*host) != Some(true) {
            continue;
        }
        // isEntityInvulnerable(GENERIC), hurtResistantTime, a creative player.
        if t.invulnerable_to_damage(&*host, "minecraft:generic") == Some(true) || t.invulnerable_time(&*host).unwrap_or(0) > 0 {
            continue;
        }
        if t.kind(&*host).and_then(|k| k.id(&*host).map(|n| n.to_string())).as_deref() == Some("minecraft:player") {
            let creative = t.uuid(host).and_then(|u| host.player(u)).and_then(|p| p.is_creative(&*host)).unwrap_or(false);
            if creative {
                continue;
            }
            // PvP off (the `pvp` game rule): `killerPvPoffDisablesSwing` skips players; `killerPvPoffIsIgnored` swings
            // anyway, the rule on for the blow.
            if matches!(level.game_rule(&*host, "minecraft:pvp"), Ok(Some(GameRuleValue::Bool(false)))) {
                if config::bool(config::k::KILLERJOE_KILLER_PV_POFF_DISABLES_SWING) {
                    continue;
                }
                toggle_pvp = config::bool(config::k::KILLERJOE_KILLER_PV_POFF_IS_IGNORED);
            }
        }
        if joe_must_see() && !joe_sees(&*host, level, pos, &facing, t) {
            continue;
        }
        let at = t.eye_position(&*host).unwrap_or(feet);
        let (yaw, pitch) = face_entity(eye, at);
        if toggle_pvp {
            level.set_game_rule(host, "minecraft:pvp", GameRuleValue::Bool(true));
        }
        let mut setup = PlayerActionSetup::new(Some(weapon.clone()), eye, yaw, pitch, false);
        // The fake's own cooldown is the swing timer (`hz_swing`), over by now: a full charge.
        setup.full_attack_charge = true;
        let outcome = fake.perform_action_scoped(host, PlayerAction::Attack { target: t }, setup);
        if toggle_pvp {
            level.set_game_rule(host, "minecraft:pvp", GameRuleValue::Bool(false));
        }
        match outcome {
            Ok(r) => {
                let held = r.held;
                if held.as_ref() != Some(&weapon) {
                    let _ = host.transaction(|host, tx| entity.set_item_slot(host, tx, 0, held.clone()).map(|_| ()).map_err(|_| ()));
                }
                tank.amount -= joe_nutrient_per_attack().min(tank.amount);
                let mut c = Compound::new();
                let mut tc = Compound::new();
                ss(&mut tc, "FluidName", if tank.amount > 0 { tank.fluid.as_deref().unwrap_or(NUTRIENT) } else { "" });
                si(&mut tc, "Amount", tank.amount);
                si(&mut tc, "Capacity", JOE_TANK);
                sc(&mut c, "tank", tc);
                si(&mut c, "hz_swing", 0);
                // swingWeapon (PacketSwing): the client starts the arm's swing from this time.
                let start = gl(&nbt, "hz_swung");
                let now = level.game_time(&*host).unwrap_or(0);
                if now - start >= SWING_TICKS / 2 {
                    sl(&mut c, "hz_swung", now);
                }
                let _ = entity.merge_keep(host, c);
                crate::power::queue_sync(host.dimension(), pos);
                return;
            }
            // A player's turn or an open transaction: the swing waits for the next tick.
            Err(ActionRefused::Busy | ActionRefused::Stale) => return,
            // Out of the fake's reach, protected, or no longer a target: the next one.
            Err(_) => continue,
        }
    }
}

// ======== Hooks

/// `mob_despawn`: a mob a powered spawner made stays for poweredSpawnerDespawnTimeSeconds (BlockPoweredSpawner's
/// persistenceRequired while it is young); then vanilla's rules again.
pub(crate) fn mob_despawn(host: &dyn Host, event: &mut MobDespawnEvent<'_>) {
    let e = event.mob.entity();
    let Some(tags) = e.tags(host) else { return };
    let mut spawned = None;
    for t in tags.iter_utf16() {
        let s = String::from_utf16_lossy(t);
        if let Some(n) = s.strip_prefix(SPAWNED_TAG) {
            spawned = n.parse::<i64>().ok();
            break;
        }
    }
    let Some(at) = spawned else { return };
    let Some(now) = e.level(host).and_then(|l| l.game_time(host)) else { return };
    if now - at <= despawn_seconds() * 20 {
        *event.result = Despawn::Deny;
    }
}

/// `get_equipment_drop_chance`: the spawner's dark steel sword drops at 0.00001.
pub(crate) fn drop_chance(host: &mut dyn ServerHost, event: &mut GetEquipmentDropChanceEvent<'_>) {
    if !matches!(event.slot, EquipmentSlot::MainHand) || sid(event.stack) != "enderio:dark_steel_sword" {
        return;
    }
    let Some(e) = host.entity(event.entity) else { return };
    let tagged = e.tags(&*host).is_some_and(|t| t.iter_utf16().any(|s| String::from_utf16_lossy(s) == SWORD_TAG));
    if tagged {
        event.chance = 1.0e-5;
    }
}

/// BlockPoweredSpawner.handleAnvilEvent: a powered spawner and a broken spawner (one each) make the spawner of the
/// broken spawner's mob for 16 levels, unless the mob may not be spawned.
pub(crate) fn anvil_update(host: HostSide, event: &mut AnvilUpdateEvent<'_>) {
    let left = event.inputs.left;
    let Some(right) = event.inputs.right else { return };
    if sid(left) != SPAWNER || left.count() != 1 || sid(right) != BROKEN_SPAWNER || right.count() != 1 {
        return;
    }
    let Some(mob) = soul_of(right) else { return };
    let h: &dyn Host = match &host {
        HostSide::Server(h) => &**h,
        HostSide::Client(h) => &**h,
    };
    if with_data(h, |d| d.blacklisted(&mob)) {
        return;
    }
    let mut out = left.clone();
    let mut d = custom_data(&out).unwrap_or_default();
    ss(&mut d, "entityId", &mob);
    set_custom_data(&mut out, d);
    event.edits.output = StackResult::Set(Some(out));
    event.edits.xp_cost = add_spawner_cost();
}

/// The powered spawner's tooltip (addCommonEntries): its mob and cost multiplier, or "Empty".
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    if sid(stack) != SPAWNER {
        return;
    }
    match soul_of(stack) {
        Some(mob) => {
            lines.push((Text::literal(&mob_name(host, &mob)), u32::MAX));
            let cost = with_data(host, |d| d.cost(&mob));
            let line = lang(host, "enderio.block_powered_spawner.tooltip.cost", "Cost Multiplier: %sx").replacen("%s", &java_float(cost), 1);
            lines.push((Text::literal(&line), u32::MAX));
        }
        None => lines.push((Text::literal(&lang(host, "enderio.block_powered_spawner.tooltip.empty", "Empty")), u32::MAX)),
    }
}

fn java_float(v: f64) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_owned()
}

/// The spawner's item refuses to be placed without a mob (PoweredBlockItem.onItemUse: STATUS_SPAWNER_UNBOUND), on
/// both sides.
pub(crate) fn refuse_unbound(host: HostSide<'_>, stack: &ItemStack, player: u128) -> bool {
    if sid(stack) != SPAWNER || soul_of(stack).is_some() {
        return false;
    }
    if let HostSide::Server(h) = host
        && let Some(p) = h.player(player)
    {
        let _ = p.action_bar(h, Text::literal("§4Cannot spawn \"nothing\""));
    }
    true
}

/// BlockPoweredSpawner.getSubBlocks: the spawner, and the samples bound to a mob (enderman, chicken, skeleton, wither
/// skeleton, stray); with poweredSpawnerAddAllMobsCreative every soul instead (CapturedMob.getAllSouls: here the
/// vanilla mobs the soul binder knows) that isn't blacklisted for spawning.
pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "enderio:machines" {
        return;
    }
    let Some(anchor) = new_stack(SPAWNER, 1) else { return };
    let mut after = anchor;
    let mobs: Vec<String> = if config::bool(config::k::SPAWNER_POWERED_SPAWNER_ADD_ALL_MOBS_CREATIVE) {
        crate::machines2::all_souls().into_iter().filter(|id| !spawn_blacklisted(host, id)).collect()
    } else {
        ["enderman", "chicken", "skeleton", "wither_skeleton", "stray"].iter().map(|m| format!("minecraft:{m}")).collect()
    };
    for mob in mobs {
        let Some(s) = generic_stack(SPAWNER, &mob) else { continue };
        if event.output.insert(CreativeTabPlacement::After(after.clone()), s.clone(), CreativeTabVisibility::Both).is_ok() {
            after = s;
        }
    }
}

/// Whether `player` is a server admin for the creative spawner (DefaultPermissionLevel.OP).
fn admin(host: &dyn Host, player: u128) -> bool {
    host.player(player).and_then(|p| p.permission_level(host)).is_some_and(|l| l >= 2)
}

/// BlockCreativeSpawner.openGui: a player who isn't an operator gets the payment screen, and none while the spawner
/// is free.
pub(crate) fn may_open(host: &dyn Host, player: u128, level: LevelRef, pos: Pos) -> bool {
    let Some(block) = level.block(host, pos).and_then(|b| b.id(host).map(str::to_owned)) else { return true };
    if block != CREATIVE || admin(host, player) {
        return true;
    }
    let pattern = host.block_entity(level, pos).and_then(|b| b.item_slot(host, 1).ok().flatten());
    pattern.is_some()
}

/// The wrench's dismantle and face toggle on the creative spawner: operators only (permissionNodeWrenching,
/// permissionNodeIOWrenching).
pub(crate) fn may_wrench(host: &dyn Host, player: u128, block: &str) -> bool {
    block != CREATIVE || admin(host, player)
}

/// The creative spawner's redstone and IO buttons: operators only (GuiCreativeSpawner disables them otherwise).
pub(crate) fn may_press(host: &dyn Host, player: u128, m: &Mach) -> bool {
    m.kind != Kind::CreativeSpawner || admin(host, player)
}

/// The creative spawner's soul and template slots are an operator's (ContainerCreativeSpawnerUser has the offering
/// only).
pub(crate) fn locked_slot(host: &dyn Host, m: &Mach, slot: usize, context: &MenuSlotContext) -> bool {
    m.kind == Kind::CreativeSpawner && slot < 2 && !context.player.is_some_and(|p| admin(host, p))
}

/// `menu_extra_data`: the spawner's mode and the creative spawner's admin view, for the screen's layout.
pub(crate) fn extra_data(host: &mut dyn ServerHost, event: &MenuExtraDataEvent<'_>) -> Option<Vec<u8>> {
    match event.block {
        SPAWNER => {
            let level = host.level(host.dimension())?;
            let nbt = host.block_entity(level, event.pos)?.data(&*host)?;
            Some(vec![u8::from(gi(&nbt, "isSpawnMode", 1) != 0)])
        }
        CREATIVE => Some(vec![u8::from(admin(&*host, event.player))]),
        _ => None,
    }
}

/// The spawner's and Killer Joe's buttons.
pub(crate) fn menu_button(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, m: &Mach, id: i32) -> bool {
    match (m.kind, id) {
        // ContainerPoweredSpawner.doSetSpawnMode: the mode flips, the task in progress goes.
        (Kind::Spawner, B_SPAWN_MODE) => {
            let next = !spawn_mode(e);
            si(&mut e.nbt, "isSpawnMode", i32::from(next));
            set_task(e, None);
            si(&mut e.nbt, "hz_failed", 0);
            crate::power::queue_sync(host.dimension(), pos);
            // The screens show the other slots: each viewer's opens again once the mode reached the client.
            let level = level_of(&*host);
            let players: Vec<PlayerRef> = level.and_then(|l| host.block_entity(l, pos)).and_then(|b| b.viewers(&*host)).unwrap_or_default();
            let viewers: Vec<u128> = players.into_iter().filter_map(|p| p.entity().uuid(host)).collect();
            request(host.dimension(), Req::Reopen { pos, players: viewers, wait: 2 });
            true
        }
        _ => false,
    }
}

// ======== Screens

const SPAWN_TEX: [&str; 2] = ["enderio:gui/40/powered_spawner_capture", "enderio:gui/40/powered_spawner_spawn"];
const CREATIVE_TEX: [&str; 2] = ["enderio:gui/40/creative_spawner_user", "enderio:gui/40/creative_spawner_admin"];
const JOE_TEX: &str = "enderio:gui/40/killer_joe";
const ICON_SHOW_RANGE: [f32; 2] = [144.0, 176.0];
const ICON_HIDE_RANGE: [f32; 2] = [160.0, 176.0];
const RANGE_BUTTON: [f32; 4] = [155.0, 44.0, 16.0, 16.0];
const MODE_BUTTON: [f32; 4] = [115.0, 10.0, 10.0, 16.0];
const JOE_TANK_RECT: [f32; 4] = [18.0, 11.0, 15.0, 47.0];
const POWER_RECT: [f32; 4] = [16.0, 14.0, 9.0, 42.0];

/// The client's state: the extra bytes of the open screen, the blocks whose range is shown.
#[derive(Default)]
struct Client {
    extra: Vec<u8>,
    ranges: HashSet<(String, Pos)>,
    /// The spawners' notifications seen this frame, drawn over them with the world's labels.
    labels: Vec<(Pos, Vec<String>)>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn client<T>(f: impl FnOnce(&mut Client) -> T) -> T {
    f(CLIENT.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Client::default))
}

/// Every slot at its place (the server's rules and the hidden-slot check use this; `screen_slots` lays the open
/// screen out).
pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    match m.kind {
        Kind::Spawner => vec![Some([54.0, 42.0]), Some([105.0, 42.0]), Some([12.0, 60.0])],
        Kind::CreativeSpawner => vec![Some([26.0, 12.0]), Some([26.0, 30.0]), Some([26.0, 48.0])],
        Kind::KillerJoe => vec![Some([48.0, 24.0])],
        _ => Vec::new(),
    }
}

/// The open screen's slots from the server's extra bytes: the spawner's in spawn mode are off the screen
/// (setSlotVisibility); a player who isn't an operator sees the creative spawner's offering only, at (26, 30).
pub(crate) fn screen_slots(block: &str, extra: &[u8]) -> Option<Vec<Option<[f32; 2]>>> {
    let m = mach(block).filter(|m| ours(m))?;
    client(|c| c.extra = extra.to_vec());
    let mut s = slots(m);
    match m.kind {
        Kind::Spawner if extra.first().copied().unwrap_or(1) != 0 => {
            s[0] = None;
            s[1] = None;
        }
        Kind::CreativeSpawner if extra.first().copied().unwrap_or(0) == 0 => {
            s = vec![None, None, Some([26.0, 30.0])];
        }
        _ => {}
    }
    Some(s)
}

fn extra_flag(default: bool) -> bool {
    client(|c| c.extra.first().map_or(default, |b| *b != 0))
}

/// The side buttons (redstone, IO): every one of these screens has both at GuiMachineBase's places.
pub(crate) fn side_buttons(_m: &Mach) -> (Option<[f32; 4]>, Option<[f32; 4]>) {
    (Some([155.0, 5.0, 16.0, 16.0]), Some([155.0, 24.0, 16.0, 16.0]))
}

fn range_shown(host: &dyn ClientHost) -> bool {
    let Some(pos) = host.screen_pos() else { return false };
    let dim = host.dimension().to_owned();
    client(|c| c.ranges.contains(&(dim, pos)))
}

fn centred(d: &mut dyn DrawContext, o: [f32; 2], s: &str, cx: f32, y: f32, argb: u32, shadow: bool) {
    let w = d.text_width(s);
    text(d, s, o[0] + cx - (w / 2.0).floor(), o[1] + y, argb, shadow);
}

/// The block entity of the open screen, as the client has it (its update tag).
fn screen_nbt(host: &dyn ClientHost) -> Option<Compound> {
    let pos = host.screen_pos()?;
    let level = host.level(host.dimension())?;
    host.block_entity(level, pos)?.data(host)
}

/// A ghost item in an empty slot (GhostBackgroundItemSlot): the item under a grey wash.
fn ghost(d: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], item: &str) {
    if let Some(k) = item_key(item) {
        d.item(k, [o[0] + at[0], o[1] + at[1]], 16.0);
        fill(d, o, [at[0], at[1], 16.0, 16.0], 0xA08B_8B8B);
    }
}

const GHOST_WEAPONS: [&str; 11] = [
    "minecraft:wooden_sword", "minecraft:stone_sword", "minecraft:iron_sword", "minecraft:golden_sword", "minecraft:diamond_sword",
    "enderio:dark_steel_sword", "minecraft:wooden_axe", "minecraft:iron_axe", "minecraft:golden_axe", "minecraft:diamond_axe",
    "enderio:dark_steel_axe",
];

pub(crate) fn draw(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    match m.kind {
        Kind::Spawner => {
            let spawn = data[D_MODE_X] != 0;
            let tex = SPAWN_TEX[usize::from(spawn)];
            spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            if let Some(p) = progress(data) {
                if spawn {
                    let s = ((p * 14.0) as i32 + 1) as f32;
                    spr(d, tex, o, [81.0, 34.0 + 14.0 - s + 3.0], [176.0, 14.0 - s, 14.0, s]);
                } else {
                    let s = (p * 24.0) as i32 as f32;
                    spr(d, tex, o, [76.0, 43.0], [176.0, 14.0, s + 1.0, 16.0]);
                }
            }
            let header = if spawn { lang(host, "enderio.gui.powered_spawner.spawn", "Spawn") } else { lang(host, "enderio.gui.powered_spawner.capture", "Capture") };
            centred(d, o, &header, 88.0, 15.0, 0xFFFF_FFFF, true);
            if let Some(mob) = screen_nbt(host).and_then(|n| gc(&n, "capturedMob").and_then(|c| gs(c, "entityId"))) {
                let name = format!("§o{}", mob_name(host, &mob));
                centred(d, o, &name, 88.0, 61.0, 0xFFFF_FFFF, true);
            }
            if !spawn && extra_flag(true) == spawn {
                // The vial's ghost in the empty input (createGhostSlots).
                ghost(d, o, [54.0, 42.0], SOUL_VIAL);
            }
            // The mode arrow (MultiIconButton.createRightArrowButton, 10 x 16).
            let hover = inside(MODE_BUTTON, mouse);
            let uv = if hover { [232.0, 48.0, 8.0, 16.0] } else { [232.0, 32.0, 8.0, 16.0] };
            ui::ec_stretch(d, o, uv, MODE_BUTTON);
            if data[D_CAP] == 0 {
                icon(d, o, [12.0, 60.0], ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
            }
            power_bar(d, o, POWER_RECT, f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
            range_button(host, d, o, mouse);
        }
        Kind::CreativeSpawner => {
            let admin = extra_flag(false);
            spr(d, CREATIVE_TEX[usize::from(admin)], o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            let t = |k: &str, e: &str| lang(host, &format!("enderio.block_creative_spawner.gui.{k}"), e);
            if admin {
                text(d, &t("vial", "Soul"), o[0] + 46.0, o[1] + 16.0, 0xFFFF_FFFF, true);
                text(d, &t("template", "Payment Template"), o[0] + 46.0, o[1] + 34.0, 0xFFFF_FFFF, true);
                text(d, &t("offering", "Pay here"), o[0] + 46.0, o[1] + 52.0, 0xFFFF_FFFF, true);
            } else {
                text(d, &t("offering", "Pay here"), o[0] + 46.0, o[1] + 34.0, 0xFFFF_FFFF, true);
            }
        }
        Kind::KillerJoe => {
            spr(d, JOE_TEX, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            let t = machines2::tank_of_data(data, D_TANK0);
            if let Some(f) = &t.fluid {
                gui_tank(d, o, f, t.capacity, t.amount, [18.0, 11.0, 16.0, 47.0]);
            }
            if screen_nbt(host).is_some_and(|n| gc(&n, "hz_weapon").is_none()) {
                let i = (ui::ticks() / 20) as usize % GHOST_WEAPONS.len();
                ghost(d, o, [48.0, 24.0], GHOST_WEAPONS[i]);
            }
            range_button(host, d, o, mouse);
        }
        _ => {}
    }
}

fn range_button(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let on = range_shown(host);
    button(d, o, RANGE_BUTTON, on, mouse);
    icon(d, o, [RANGE_BUTTON[0], RANGE_BUTTON[1]], if on { ICON_HIDE_RANGE } else { ICON_SHOW_RANGE }, [16.0, 16.0], [16.0, 16.0]);
}

/// The hovered face's highlights.
pub(crate) fn tint_rects(m: &Mach) -> Vec<([f32; 4], bool)> {
    match m.kind {
        Kind::Spawner => vec![([54.0, 42.0, 16.0, 16.0], true), ([105.0, 42.0, 16.0, 16.0], false)],
        Kind::CreativeSpawner => vec![([26.0, 12.0, 16.0, 16.0], true), ([26.0, 30.0, 16.0, 16.0], true), ([26.0, 48.0, 16.0, 16.0], true)],
        // GuiKillerJoe.renderSlotHighlights: the tank (16, 9, 19, 51) and the weapon.
        Kind::KillerJoe => vec![([16.0, 9.0, 19.0, 51.0], true), ([48.0, 24.0, 16.0, 16.0], true)],
        _ => Vec::new(),
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    let range = || {
        if range_shown(host) {
            lang(host, "enderio.gui.ranged.hideRange", "Hide Range")
        } else {
            lang(host, "enderio.gui.ranged.showRange", "Show Range")
        }
    };
    match m.kind {
        Kind::Spawner => {
            if inside(RANGE_BUTTON, at) {
                lines.push(range());
            } else if inside(POWER_RECT, at) {
                if data[D_CAP] == 0 {
                    lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
                    lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
                    lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
                } else {
                    lines.push(lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1));
                    lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
                }
            } else if let Some(p) = progress(data) {
                let r = if data[D_MODE_X] != 0 { [80.0, 34.0, 14.0, 14.0] } else { [52.0, 40.0, 72.0, 21.0] };
                if inside(r, at) {
                    lines.push(lang(host, "enderio.gui.generic.progress", "Progress %s%%").replacen("%s", &((p * 100.0) as i32).to_string(), 1).replace("%%", "%"));
                }
            }
        }
        Kind::KillerJoe => {
            if inside(RANGE_BUTTON, at) {
                lines.push(range());
            } else if inside(JOE_TANK_RECT, at) {
                let t = machines2::tank_of_data(data, D_TANK0);
                lines.push(lang(host, "enderio.gui.killerJoe.fuelTank", "Nutrient Tank"));
                lines.push(format!("{} / {} mB", commas(i64::from(t.amount)), commas(i64::from(t.capacity))));
                if t.amount < JOE_ACTIVATION {
                    let mb = format!("{} mB", commas(i64::from(JOE_ACTIVATION)));
                    lines.push(lang(host, "enderio.gui.killerJoe.fluid.minReq", "%s Required for activation").replacen("%s", &mb, 1));
                }
            }
        }
        _ => {}
    }
}

/// Clicks: the spawner's mode (a button the server checks), the range boxes (the client's own).
pub(crate) fn click(host: &dyn ClientHost, m: &Mach, _data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    if right {
        return None;
    }
    if matches!(m.kind, Kind::Spawner | Kind::KillerJoe) && inside(RANGE_BUTTON, at) {
        if let Some(pos) = host.screen_pos() {
            let k = (host.dimension().to_owned(), pos);
            client(|c| {
                if !c.ranges.remove(&k) {
                    c.ranges.insert(k);
                }
            });
        }
        return None;
    }
    if m.kind == Kind::Spawner && inside(MODE_BUTTON, at) {
        return Some(B_SPAWN_MODE);
    }
    None
}

// ======== In the world: Joe's weapon and tank, the spawner's notifications, the range boxes

/// `block_entity_submit`: Killer Joe's weapon in his hand (KillerJoeRenderer.renderSword) with its swing; a spawner's
/// notifications are kept for `draw_world` (labels are the world's).
/// TODO(sunrise#5275): the mob drawn turning inside the powered spawner (an entity model from a block entity's submit).
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    match event.block {
        JOE => {
            let nbt = event.entity.nbt();
            let Some(w) = gc(nbt, "hz_weapon").and_then(|c| stack_from_nbt(host, c)) else { return };
            let facing = joe_facing(nbt);
            // getHorizontalIndex: S 0, W 1, N 2, E 3; the 270 offset turns the other way along x.
            let index = match facing.as_str() {
                "west" => 1.0,
                "north" => 2.0,
                "east" => 3.0,
                _ => 0.0,
            };
            let offset = if matches!(facing.as_str(), "east" | "west") { -270.0 } else { 270.0 };
            let elapsed = (event.draw.game_time() - gl(nbt, "hz_swung")) as f32 + event.draw.partial();
            let swing = if gl(nbt, "hz_swung") > 0 && (0.0..SWING_TICKS as f32).contains(&elapsed) { elapsed / SWING_TICKS as f32 } else { 0.0 };
            let d = &mut *event.draw;
            d.push();
            d.rotate_about([0.0, 1.0, 0.0], index * 90.0 + offset, [0.5, 0.0, 0.5]);
            if swing > 0.0 {
                let f6 = (swing * swing * std::f32::consts::PI).sin();
                let f7 = (swing.sqrt() * std::f32::consts::PI).sin();
                d.rotate_about([1.0, 0.0, 0.0], f6 * 5.0, [0.0; 3]);
                d.rotate_about([0.0, 0.0, 1.0], -f7 * 30.0, [0.0; 3]);
            }
            d.translate([0.85, 0.6, 14.5 / 16.0]);
            d.scale([0.75, 0.75, 0.75]);
            d.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
            d.rotate_about([0.0, 0.0, 1.0], 90.0, [0.0; 3]);
            d.item(&w, ItemDisplayContext::None, None, 0);
            d.pop();
        }
        SPAWNER => {
            let nbt = event.entity.nbt();
            let n = gi(nbt, "hz_notes", 0);
            let active = host.block_state_string(event.state).is_some_and(|s| s.contains("active=true"));
            if n == 0 || !active {
                return;
            }
            let lines: Vec<String> = NOTES
                .iter()
                .filter(|(b, _, _)| n & b != 0)
                .map(|(_, k, e)| lang(host, &format!("enderio.block_powered_spawner.note.{k}"), e))
                .collect();
            client(|c| c.labels.push((event.pos, lines)));
        }
        _ => {}
    }
}

/// `submit_custom_geometry`: the notifications over the spawners drawn this frame (drawBillboardedText, through
/// walls), and the range boxes shown (RangeParticle: a red box at 0.4 alpha).
pub(crate) fn draw_world(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let labels = client(|c| std::mem::take(&mut c.labels));
    // SpawnerConfig.disableNotification: the notifications over the spawner stay undrawn.
    let hidden = config::bool(config::k::SPAWNER_DISABLE_NOTIFICATION);
    for (pos, lines) in labels.into_iter().filter(|_| !hidden) {
        for (i, line) in lines.iter().enumerate() {
            let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 1.5 + 0.375 * i as f64, f64::from(pos[2]) + 0.5];
            let _ = draw.name_tag(at, &Text::literal(line), NameTagOptions::new(true, true, 0xF0));
        }
    }
    let dim = host.dimension().to_owned();
    let shown: Vec<Pos> = client(|c| c.ranges.iter().filter(|(d, _)| *d == dim).map(|(_, p)| *p).collect());
    let Some(level) = host.level(host.dimension()) else { return };
    let mut quads = Vec::new();
    let mut gone = Vec::new();
    for pos in shown {
        let block = level.block(host, pos).and_then(|b| b.id(host).map(str::to_owned)).unwrap_or_default();
        let (min, max) = match block.as_str() {
            SPAWNER => {
                // ISpawnerCallback.getBounds: the range across, one block up and down.
                let p = pos.map(f64::from);
                let r = f64::from(spawn_range());
                ([p[0] - r, p[1] - 1.0, p[2] - r], [p[0] + 1.0 + r, p[1] + 2.0, p[2] + 1.0 + r])
            }
            JOE => {
                let facing = host.block_entity(level, pos).and_then(|b| b.data(host)).map(|n| joe_facing(&n)).unwrap_or_else(|| "south".into());
                joe_box(pos, &facing, joe_attack_height(), joe_attack_length(), joe_attack_width())
            }
            _ => {
                gone.push(pos);
                continue;
            }
        };
        quads.extend(box_quads(min, max, 0x66F0_1C1C));
    }
    if !gone.is_empty() {
        client(|c| c.ranges.retain(|(d, p)| !(*d == dim && gone.contains(p))));
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

fn box_quads(a: [f64; 3], b: [f64; 3], color: u32) -> Vec<WorldQuad> {
    let c = |x: f64, y: f64, z: f64| [x, y, z];
    let faces = [
        [c(a[0], a[1], a[2]), c(b[0], a[1], a[2]), c(b[0], a[1], b[2]), c(a[0], a[1], b[2])],
        [c(a[0], b[1], a[2]), c(a[0], b[1], b[2]), c(b[0], b[1], b[2]), c(b[0], b[1], a[2])],
        [c(a[0], a[1], a[2]), c(a[0], b[1], a[2]), c(b[0], b[1], a[2]), c(b[0], a[1], a[2])],
        [c(a[0], a[1], b[2]), c(b[0], a[1], b[2]), c(b[0], b[1], b[2]), c(a[0], b[1], b[2])],
        [c(a[0], a[1], a[2]), c(a[0], a[1], b[2]), c(a[0], b[1], b[2]), c(a[0], b[1], a[2])],
        [c(b[0], a[1], a[2]), c(b[0], b[1], a[2]), c(b[0], b[1], b[2]), c(b[0], a[1], b[2])],
    ];
    faces.into_iter().map(|f| WorldQuad::new(f, color, WorldDepth::Tested)).collect()
}

/// A screen closed: its extra bytes go (the range boxes stay, as Java's particles did).
pub(crate) fn closed() {
    client(|c| c.extra.clear());
}

#[cfg(test)]
mod tests {
    #[test]
    fn spawn_scale() {
        assert_eq!(super::spawn_dimensions_scale("minecraft:slime"), 4.0);
        assert_eq!(super::spawn_dimensions_scale("minecraft:sulfur_cube"), 2.0);
        assert_eq!(super::spawn_dimensions_scale("minecraft:zombie"), 1.0);
    }

    use super::*;

    #[test]
    fn wildcards_match_as_entity_java() {
        assert!(Selector::parse("minecraft:*skeleton").unwrap().test("minecraft:wither_skeleton"));
        assert!(!Selector::parse("minecraft:*skeleton").unwrap().test("other:skeleton_horse"));
        assert!(Selector::parse("*:zombie*").unwrap().test("mod:zombie_pig"));
        assert!(Selector::parse("thermal*:*").unwrap().test("thermalfoundation:blizz"));
        assert!(Selector::parse("pig").unwrap().test("minecraft:pig"));
        assert!(Selector::parse("a*b*c:d").is_none());
    }

    #[test]
    fn costs_take_the_largest_match_and_the_default() {
        let mut d = EntityData::default();
        d.add("*", 1.0, false, true, false);
        d.add("*boss*", 1.0, false, false, false);
        d.add("minecraft:blaze", 5.0, false, false, false);
        d.add("minecraft:*", 0.5, false, false, false);
        d.add("minecraft:villager", 1.0, true, true, false);
        assert_eq!(d.cost("minecraft:blaze"), 5.0);
        assert_eq!(d.cost("minecraft:pig"), 0.5);
        assert_eq!(d.cost("mod:thing"), 1.0);
        assert!(d.blacklisted("minecraft:villager"));
        assert!(!d.blacklisted("minecraft:pig"));
        assert!(d.blacklisted("minecraft:ender_dragon"));
        assert!(!d.bosses_soulvial);
    }

    #[test]
    fn the_kill_box_reaches_four_ahead_two_aside_two_up_and_down() {
        // Facing south (+z): z from 1 to 5 ahead, x 2 either side, y 2 up and down.
        let (min, max) = joe_box([0, 64, 0], "south", 2.0, 4.0, 2.0);
        assert_eq!(min, [-2.0, 62.0, 1.0]);
        assert_eq!(max, [3.0, 67.0, 5.0]);
        // Facing west (-x): x from -4 to 0.
        let (min, max) = joe_box([0, 64, 0], "west", 2.0, 4.0, 2.0);
        assert_eq!(min, [-4.0, 62.0, -2.0]);
        assert_eq!(max, [0.0, 67.0, 3.0]);
        // The hoover box: 10 ahead, 10 aside.
        let (min, max) = joe_box([0, 0, 0], "east", 2.0, 10.0, 10.0);
        assert_eq!(min, [1.0, -2.0, -10.0]);
        assert_eq!(max, [11.0, 3.0, 11.0]);
    }

    #[test]
    fn joe_faces_where_the_placer_looked() {
        assert_eq!(look_facing(0.0), "south");
        assert_eq!(look_facing(90.0), "west");
        assert_eq!(look_facing(180.0), "north");
        assert_eq!(look_facing(-90.0), "east");
    }

    #[test]
    fn swords_and_axes_cool_down_as_their_attack_speed() {
        let sword = Tag::List(
            vec![Tag::Compound({
                let mut c = Compound::new();
                ss(&mut c, "type", "minecraft:attack_speed");
                sd(&mut c, "amount", -2.4);
                ss(&mut c, "operation", "add_value");
                ss(&mut c, "slot", "mainhand");
                c
            })]
            .into(),
        );
        let bonus = attack_speed_bonus(Some(&sword));
        assert!((bonus + 2.4).abs() < 1e-9);
        assert!((20.0 / (4.0 + bonus) - 12.5).abs() < 1e-6);
        assert_eq!(attack_speed_bonus(None), 0.0);
    }

    #[test]
    fn the_fake_turns_to_its_target() {
        let (yaw, pitch) = face_entity([0.0, 0.0, 0.0], [0.0, 0.0, 5.0]);
        assert!(yaw.abs() < 1e-4 && pitch.abs() < 1e-4);
        let (yaw, _) = face_entity([0.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
        assert!((yaw + 90.0).abs() < 1e-4);
        let (_, pitch) = face_entity([0.0, 0.0, 0.0], [0.0, 5.0, 5.0]);
        assert!((pitch + 45.0).abs() < 1e-4);
    }

    #[test]
    fn the_activation_is_seventy_percent_of_the_tank() {
        assert_eq!(JOE_ACTIVATION, 1400);
    }
}
