//! The obelisks (machines/machine/obelisk): the attractor, aversion, relocator and inhibitor obelisks
//! (AbstractRangedObeliskEntity and its mob kinds), the weather obelisk (TileWeatherObelisk) and the XP obelisk
//! (TileExperienceObelisk), on the machine framework (`machine.rs`: capacitors, energy, side IO, redstone modes, the
//! item keeping their data). Every machine whose `Kind::world()` is true comes through here (the vacuums go on to
//! `vacuum.rs`): its tick, slot rules, menu data, buttons and screen.
//!
//! What the obelisks do to the world goes through Sunrise's hooks:
//! - aversion and relocator: `mob_spawn_position_check` (LivingSpawnEvent.CheckSpawn, natural and chunk spawns,
//!   never a spawner's), the relocator's catch then `entity_join_level`;
//! - inhibitor: `ender_entity_teleport` (endermen, shulkers), `item_consumption_teleport` (chorus fruit) and
//!   `ender_pearl_teleport` (EnderTeleportEvent's three cases);
//! - attractor: a mod goal (`AttractGoal`, AttractTask) on the vanilla mobs, driven by the obelisk's tracking list;
//!   the endermen it tracks never teleport (EndermanFixer).
//! - the range boxes (RangeParticle) are the client's own toggle, drawn with `submit_custom_geometry`.

use crate::config;
use crate::machine::*;
use crate::machines2;
use crate::recipes::Caches;
use crate::ui::{BUTTON, ICON_CAPACITOR, button, ec, ec_stretch, fill, icon, inside, power_bar, spr, spr_alpha, text};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

// ---- Numbers (machines/config: AttractorConfig, WeatherConfig, XPObeliskConfig, ExperienceConfig)

/// AttractorConfig.maxMobsAttracted.
pub(crate) fn max_attracted() -> usize { config::int(config::k::ATTRACTOR_MAX_MOBS_ATTRACTED) as usize }
/// XpUtil.RATIO: mB of XP juice a point.
pub(crate) const XP_RATIO: i64 = 20;
/// XpUtil.getMaxLevelsStorableL (XPObeliskConfig.maxLevels' limit).
pub(crate) const MAX_LEVELS_L: i32 = 1_431_655_783;
/// XpUtil.getMaxLevelsStorable: a player above it is refused (TooManyXPLevelsException).
pub(crate) fn max_levels() -> i32 { config::i32(config::k::XPOBELISK_MAX_LEVELS_STORED) }
/// ExperienceConfig.maxIO: mB a tick in or out of the XP obelisk.
fn xp_max_io() -> i64 { config::int(config::k::EXPERIENCE_MAX_IO) }
pub(crate) const XP: &str = "enderio:xp_juice";
const FIREWORK: &str = "minecraft:firework_rocket";
const SOUL_VIAL: &str = "enderio:soul_vial";
const FILLED_VIAL: &str = "enderio:filled_soul_vial";

// ---- Particle keys, asked for while registering

const PARTICLES: [&str; 9] = [
    "minecraft:portal", "minecraft:happy_villager", "minecraft:heart", "minecraft:dust", "minecraft:explosion_emitter",
    "minecraft:instant_effect", "minecraft:effect", "minecraft:firework", "minecraft:reverse_portal",
];

static PKEYS: std::sync::OnceLock<HashMap<&'static str, ParticleKey>> = std::sync::OnceLock::new();

pub(crate) fn pkey(name: &str) -> Option<ParticleKey> {
    PKEYS.get()?.get(name).copied()
}

/// The obelisks' registration: the particle keys, the attraction goal on the mobs, the XP tanks' FLUIDS.
pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = PKEYS.set(PARTICLES.iter().map(|p| (*p, r.particle_key(p))).collect());
    for t in MOB_TYPES {
        r.entity_part(t, Attractable);
    }
    let machines = r.block_entity_type_key("enderio:machine");
    r.block_entity_capability_before_game(&FLUIDS, &machines, |level, at, state, _, offer| {
        if level.state_block(state).and_then(mach).is_some_and(|m| matches!(m.kind, Kind::XpObelisk | Kind::XpVacuum)) {
            offer.offer(|| Box::new(XpFluids(at)) as Box<dyn ResourceHandler<FluidResource>>);
        }
    });
}

// ---- Kinds

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Ob {
    Attractor,
    Aversion,
    Relocator,
    Inhibitor,
}

pub(crate) fn ob(m: &Mach) -> Option<Ob> {
    match m.id {
        "enderio:attractor_obelisk" => Some(Ob::Attractor),
        "enderio:aversion_obelisk" => Some(Ob::Aversion),
        "enderio:relocator_obelisk" => Some(Ob::Relocator),
        "enderio:inhibitor_obelisk" => Some(Ob::Inhibitor),
        _ => None,
    }
}

// ---- XP (XpUtil, ExperienceContainer)

/// XpUtil.getExperienceForLevelL.
pub(crate) fn exp_for_level(level: i32) -> i64 {
    machines2::exp_for_level(level)
}

/// XpUtil.getLevelForExperience: the highest level whose total is not above `xp`.
pub(crate) fn level_for_xp(xp: i64) -> i32 {
    let (mut lo, mut hi) = (0i32, MAX_LEVELS_L);
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        if exp_for_level(mid) <= xp { lo = mid } else { hi = mid - 1 }
    }
    lo
}

/// XpUtil.getXpBarCapacity.
pub(crate) fn bar_cap(level: i32) -> i64 {
    machines2::xp_bar_cap(level)
}

/// The XP obelisk's maximum: getExperienceForLevelL(maxLevelsStored).
pub(crate) fn obelisk_max_xp() -> i64 {
    exp_for_level(MAX_LEVELS_L)
}

pub(crate) fn xp_of(n: &Compound) -> i64 {
    gc(n, "xpCont").map_or(0, |c| if has(c, "xp") { gl(c, "xp") } else { i64::from(gi(c, "experienceTotal", 0)) }).max(0)
}

pub(crate) fn xp_nbt(xp: i64) -> Compound {
    let mut c = Compound::new();
    sl(&mut c, "xp", xp.max(0));
    si(&mut c, "experienceTotal", xp.clamp(0, i64::from(i32::MAX)) as i32);
    c
}

/// ExperienceContainer.givePlayerXp(levels) as arithmetic: from the player's total and the container's, a level at a
/// time (givePlayerXpLevel) while the container has any. Returns (player total, container) after.
pub(crate) fn give_levels(mut player: i64, mut cont: i64, levels: i64) -> (i64, i64) {
    let mut n = 0;
    while n < levels && cont > 0 {
        let level = level_for_xp(player);
        if level >= max_levels() {
            break;
        }
        let need = (exp_for_level(level + 1) - player).max(0);
        let take = need.min(cont);
        player += take;
        cont -= take;
        n += 1;
    }
    (player, cont)
}

/// ExperienceContainer.drainPlayerXpToReachPlayerLevel(level): what leaves the player, clamped to the room.
pub(crate) fn drain_to_level(player: i64, cont: i64, max: i64, level: i32) -> i64 {
    let drain = player - exp_for_level(level);
    if drain <= 0 {
        return 0;
    }
    drain.min((max - cont).max(0))
}

// ---- Shared state (the guards, inhibitors, attraction and relocation lists, rockets)

#[derive(Clone, Debug)]
pub(crate) struct Guard {
    kind: Ob,
    bounds: [f64; 6],
    mobs: Vec<String>,
    active: bool,
    seen: i64,
}

#[derive(Default)]
struct State {
    /// SpawningObeliskController's guards (aversion, relocator), by level and position.
    guards: HashMap<(String, Pos), Guard>,
    /// InhibitorHandler's obelisks: bounds, active, last tick seen.
    inhibitors: HashMap<(String, Pos), ([f64; 6], bool, i64)>,
    /// The attractors' tracking: mob id -> (level, obelisk, target point).
    attracted: HashMap<u32, (String, Pos, [f64; 3])>,
    /// Endermen the attractors hold (EIO:tracked).
    tracked_endermen: HashSet<u32>,
    /// Spawns a relocator let through: (level, kind, position, relocator, game time).
    pending: Vec<(String, String, [f64; 3], Pos, i64)>,
    /// Each relocator's queue: mob ids.
    queues: HashMap<(String, Pos), Vec<u32>>,
    /// Weather rockets in flight: (level, entity id, task, ticks).
    rockets: Vec<(String, u32, usize, i32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

fn now(host: &dyn Host) -> i64 {
    level_of(host).and_then(|l| l.game_time(host)).unwrap_or(0)
}

/// BoundingBox(pos).expand(r): the block's cube grown by `r` each way.
pub(crate) fn bounds(pos: Pos, r: f64) -> [f64; 6] {
    let [x, y, z] = pos.map(f64::from);
    [x - r, y - r, z - r, x + 1.0 + r, y + 1.0 + r, z + 1.0 + r]
}

/// AxisAlignedBB.contains(Vec3d): strictly inside.
pub(crate) fn inside_box(b: &[f64; 6], p: [f64; 3]) -> bool {
    p[0] > b[0] && p[0] < b[3] && p[1] > b[1] && p[1] < b[4] && p[2] > b[2] && p[2] < b[5]
}

/// AxisAlignedBB.intersects.
pub(crate) fn boxes_meet(a: &[f64; 6], b: &[f64; 6]) -> bool {
    a[3] > b[0] && a[0] < b[3] && a[4] > b[1] && a[1] < b[4] && a[5] > b[2] && a[2] < b[5]
}

// ---- Per-obelisk numbers

/// getRange: the capacitor's area (the attractor, aversion and relocator round it, the inhibitor keeps its float).
pub(crate) fn range(c: &Caches, e: &Fields, m: &Mach) -> f32 {
    let cap = cap_data(e, m);
    match ob(m) {
        Some(Ob::Inhibitor) => c.float(&m.key("range"), &cap),
        Some(_) => c.int(&m.key("range"), &cap) as f32,
        None => 0.0,
    }
}

/// The soul vials' mobs (getEntities): CapturedMob.create of each input slot.
fn filter_mobs(e: &Fields, m: &Mach) -> Vec<String> {
    m.inputs.iter().filter_map(|s| e.items.get(*s).cloned().flatten()).filter_map(|s| machines2::soul_of(&s)).collect()
}

/// canWork: a vial in any input slot (the inhibitor always).
fn can_work(e: &Fields, m: &Mach) -> bool {
    ob(m) == Some(Ob::Inhibitor) || m.inputs.iter().any(|s| e.items.get(*s).is_some_and(Option::is_some))
}

fn redstone_ok(e: &Fields) -> bool {
    gi(&e.nbt, "redstoneCheckPassed", 1) != 0
}

// ---- isActive, slot rules

pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    match m.kind {
        Kind::Obelisk => redstone_ok(e) && energy(e) > 0,
        Kind::Weather => gi(&e.nbt, "hz_can_active", 1) != 0 && gi(&e.nbt, "hz_task", 0) > 0,
        Kind::XpObelisk => true,
        _ => crate::vacuum::is_active(e, m),
    }
}

pub(crate) fn valid_for_slot(host: &dyn Host, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    let _ = e;
    match m.kind {
        // AbstractMobObeliskEntity: CapturedMob.containsSoul in an input slot.
        Kind::Obelisk => m.inputs.contains(&slot) && machines2::soul_of(stack).is_some(),
        Kind::Weather => slot == 0 && sid(stack) == FIREWORK,
        Kind::XpObelisk => false,
        _ => crate::vacuum::valid_for_slot(host, m, slot, stack),
    }
}

pub(crate) fn slot_rule(m: &Mach, slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    match m.kind {
        Kind::Obelisk => (m.inputs.contains(&slot) && sid(stack) == FILLED_VIAL && machines2::soul_of(stack).is_some(), None),
        Kind::Weather => (slot == 0 && sid(stack) == FIREWORK, None),
        Kind::XpObelisk | Kind::XpVacuum => (false, None),
        _ => crate::vacuum::slot_rule(m, slot, stack),
    }
}

// ---- The tick (processTasks)

fn work_off(e: &Fields, interval: i32, offset: i32) -> bool {
    (gi(&e.nbt, "hz_t", 0) + gi(&e.nbt, "hz_off", 0) + offset).rem_euclid(interval) == 0
}

pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &'static Mach, passed: bool) {
    match m.kind {
        Kind::Obelisk => obelisk_tick(host, c, level, pos, e, m, passed),
        Kind::Weather => weather_tick(host, c, level, pos, e, m, passed),
        Kind::XpObelisk => {}
        _ => crate::vacuum::tick(host, level, pos, e, m, passed),
    }
}

fn obelisk_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    let Some(kind) = ob(m) else { return };
    let dim = host.dimension().to_owned();
    let t = now(&*host);
    let r = range(c, e, m);
    let b = bounds(pos, f64::from(r) / 2.0);
    let working = passed && energy(e) > 0 && can_work(e, m);
    match kind {
        Ob::Inhibitor => {
            // TileInhibitorObelisk.processTasks: power used whenever redstone allows.
            if passed {
                let want = power_use(c, e, m);
                use_power(c, e, m, want);
            }
            let active = energy(e) > 0 && passed;
            st(|s| s.inhibitors.insert((dim, pos), (b, active, t)));
        }
        Ob::Aversion | Ob::Relocator => {
            if kind == Ob::Relocator {
                relocate(host, level, pos, e);
            }
            // AbstractSpawningObeliskEntity.processTasks: registered once it worked, then always asked.
            if working {
                si(&mut e.nbt, "hz_registered", 1);
                let want = power_use(c, e, m);
                use_power(c, e, m, want);
            }
            if gi(&e.nbt, "hz_registered", 0) != 0 {
                let guard = Guard { kind, bounds: b, mobs: filter_mobs(e, m), active: redstone_ok(e) && energy(e) > 0, seen: t };
                st(|s| s.guards.insert((dim, pos), guard));
            }
        }
        Ob::Attractor => {
            if working {
                let want = power_use(c, e, m);
                use_power(c, e, m, want);
                let mobs = filter_mobs(e, m);
                if work_off(e, 60, 5) {
                    clean_tracked(host, level, &dim, pos, &b, &mobs);
                }
                if work_off(e, 10, 0) {
                    tick_tracked(host, &dim, pos);
                }
                steer_slimes(host, &dim, pos);
                let n = st(|s| s.attracted.values().filter(|v| v.0 == dim && v.1 == pos).count());
                if n < max_attracted() && work_off(e, 20, 5) {
                    collect(host, level, &dim, pos, &b, &mobs);
                }
            } else {
                untrack_all(&dim, pos);
            }
        }
    }
}

/// The removal of an obelisk (invalidate): its guard, inhibitor and attracted mobs go.
pub(crate) fn removed(dim: &str, pos: Pos) {
    let k = (dim.to_owned(), pos);
    st(|s| {
        s.guards.remove(&k);
        s.inhibitors.remove(&k);
        s.queues.remove(&k);
    });
    untrack_all(dim, pos);
}

// ---- The attractor (TileAttractor, AttractionHandlers)

/// The target the mobs walk to: the obelisk's FakePlayer, at the block's centre and a block up.
fn target_of(pos: Pos) -> [f64; 3] {
    [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 1.5, f64::from(pos[2]) + 0.5]
}

fn kind_id(host: &dyn Host, e: EntityRef) -> Option<String> {
    e.kind(host).and_then(|k| k.id(host)).map(|n| n.as_str().to_owned())
}

/// canAttract: in the filter and its box meets the obelisk's.
fn can_attract(host: &dyn Host, e: EntityRef, b: &[f64; 6], mobs: &[String]) -> bool {
    let Some(kind) = kind_id(host, e) else { return false };
    if !mobs.contains(&kind) {
        return false;
    }
    let Some([lo, hi]) = e.bounding_box(host) else { return false };
    boxes_meet(b, &[lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]])
}

fn untrack_all(dim: &str, pos: Pos) {
    st(|s| {
        let gone: Vec<u32> = s.attracted.iter().filter(|(_, v)| v.0 == dim && v.1 == pos).map(|(k, _)| *k).collect();
        for id in gone {
            s.attracted.remove(&id);
            s.tracked_endermen.remove(&id);
        }
    });
}

fn mine(dim: &str, pos: Pos) -> Vec<u32> {
    st(|s| s.attracted.iter().filter(|(_, v)| v.0 == dim && v.1 == pos).map(|(k, _)| *k).collect())
}

fn particles(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3], kinds: &[&str]) {
    for k in kinds {
        if let Some(key) = pkey(k) {
            let _ = level.send_particles(host, &ParticleOptions::simple(key), None, [at[0], at[1] + 0.5, at[2]], [0.3, 0.5, 0.3], 0.0, 1);
        }
    }
}

/// cleanTrackedEntities: the dead and the ones it may no longer attract go; one in four of the rest sparkles.
fn clean_tracked(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos, b: &[f64; 6], mobs: &[String]) {
    for id in mine(dim, pos) {
        let e = host.entity(id);
        let keep = e.is_some_and(|e| e.is_alive(&*host) == Some(true) && can_attract(&*host, e, b, mobs));
        if !keep {
            st(|s| {
                s.attracted.remove(&id);
                s.tracked_endermen.remove(&id);
            });
        } else if let Some(at) = e.and_then(|e| e.position(&*host))
            && (next_float(host) * 4.0) as i32 == 0
        {
            particles(host, level, at, &["minecraft:portal", "minecraft:portal", "minecraft:happy_villager"]);
        }
    }
}

/// The mobs Java attracts by making the obelisk's FakePlayer their attack target: TargetAttractionHandler (zombified
/// piglins, spiders), SilverfishAttractorHandler and EndermanAttractionHandler (set every tick).
const TARGETING: &[&str] = &["minecraft:zombified_piglin", "minecraft:spider", "minecraft:cave_spider", "minecraft:silverfish", "minecraft:enderman"];

/// TileAttractor.getTarget: the obelisk's FakePlayer (Target: one per obelisk, a block above it), a connectionless
/// player of the level the attractor is in.
fn target_player(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<PlayerRef> {
    // One stable id per obelisk position (Java's GameProfile names the block and its location).
    let uuid = 0x454e_4445_5249_4f00_0000_0000_0000_0000u128
        ^ (u128::from(pos[0] as u32) << 64)
        ^ (u128::from(pos[1] as u32) << 32)
        ^ u128::from(pos[2] as u32);
    let p = host.fake_player(level, uuid, "[Attractor]")?;
    let _ = p.entity().teleport_to(host, target_of(pos), None);
    Some(p)
}

/// tickTrackedEntities: the handlers' tick. The goal does the walking; a mob without it (a type not in `MOB_TYPES`)
/// is sent along a path from here, as AttractTask would. The targeting handlers aim the mob at the obelisk's
/// FakePlayer (a brain-driven mob refuses the write, as vanilla's setter leaves its brain memory alone).
fn tick_tracked(host: &mut dyn ServerHost, dim: &str, pos: Pos) {
    let target = target_of(pos);
    let mut fake: Option<PlayerRef> = None;
    for id in mine(dim, pos) {
        let Some(e) = host.entity(id) else { continue };
        let kind = kind_id(&*host, e).unwrap_or_default();
        if TARGETING.contains(&kind.as_str())
            && let Some(mob) = host.mob(e)
        {
            if fake.is_none() {
                fake = host.level(dim).and_then(|level| target_player(host, level, pos));
            }
            if let Some(p) = fake {
                let _ = mob.set_target(host, Some(LivingRef::new(p.entity())));
            }
        }
        if !MOB_TYPES.contains(&kind.as_str())
            && let Some(mob) = host.mob(e)
        {
            let _ = mob.move_to(host, target, 1.0);
        }
    }
}

/// collectEntities: the mobs in the box it may attract, up to maxMobsAttracted; one another attractor holds stays
/// with it (ALREADY_ATTRACTING).
fn collect(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos, b: &[f64; 6], mobs: &[String]) {
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, [b[0], b[1], b[2]], [b[3], b[4], b[5]], &mut |e| {
        found.push(e);
        std::ops::ControlFlow::Continue(())
    });
    let target = target_of(pos);
    for e in found {
        if host.mob(e).is_none() || e.is_alive(&*host) != Some(true) || !can_attract(&*host, e, b, mobs) {
            continue;
        }
        let id = e.id();
        let other = st(|s| s.attracted.get(&id).cloned());
        if let Some((d, p, _)) = other {
            if d == dim && p == pos {
                continue;
            }
            // Another attractor's task that still runs keeps the mob.
            let still = host.level(&d).and_then(|l| l.block(&*host, p)).and_then(|k| k.id(&*host).map(str::to_owned)).as_deref() == Some("enderio:attractor_obelisk");
            if still {
                continue;
            }
        }
        let enderman = kind_id(&*host, e).as_deref() == Some("minecraft:enderman");
        st(|s| {
            s.attracted.insert(id, (dim.to_owned(), pos, target));
            if enderman {
                s.tracked_endermen.insert(id);
            }
        });
        if let Some(at) = e.position(&*host) {
            particles(host, level, at, &["minecraft:heart", "minecraft:portal", "minecraft:portal", "minecraft:portal", "minecraft:portal", "minecraft:portal", "minecraft:happy_villager"]);
        }
        if mine(dim, pos).len() >= max_attracted() {
            return;
        }
    }
}

/// The mob types the attraction goal is added to (`entity_part` takes a type id at registration; a mod's mob is
/// walked from the obelisk's tick instead).
pub(crate) const MOB_TYPES: &[&str] = &[
    "minecraft:zombie", "minecraft:husk", "minecraft:drowned", "minecraft:zombie_villager", "minecraft:zombified_piglin",
    "minecraft:skeleton", "minecraft:stray", "minecraft:bogged", "minecraft:wither_skeleton", "minecraft:creeper",
    "minecraft:spider", "minecraft:cave_spider", "minecraft:enderman", "minecraft:endermite", "minecraft:silverfish",
    "minecraft:witch", "minecraft:slime", "minecraft:magma_cube", "minecraft:blaze", "minecraft:ghast", "minecraft:guardian",
    "minecraft:elder_guardian", "minecraft:phantom", "minecraft:pillager", "minecraft:vindicator", "minecraft:evoker",
    "minecraft:illusioner", "minecraft:ravager", "minecraft:vex", "minecraft:cow", "minecraft:mooshroom", "minecraft:pig",
    "minecraft:sheep", "minecraft:chicken", "minecraft:horse", "minecraft:donkey", "minecraft:mule", "minecraft:llama",
    "minecraft:trader_llama", "minecraft:cat", "minecraft:ocelot", "minecraft:wolf", "minecraft:fox", "minecraft:rabbit",
    "minecraft:polar_bear", "minecraft:panda", "minecraft:parrot", "minecraft:turtle", "minecraft:bee", "minecraft:dolphin",
    "minecraft:squid", "minecraft:glow_squid", "minecraft:iron_golem", "minecraft:snow_golem", "minecraft:strider",
    "minecraft:wandering_trader", "minecraft:zombie_horse", "minecraft:skeleton_horse", "minecraft:villager",
];

/// The mobs' Part: the attraction goal.
pub(crate) struct Attractable;

#[mod_api::sunrise_part]
impl EntityPart for Attractable {
    fn register_goals(&self, _host: &mut dyn ServerHost, event: &mut RegisterGoalsEvent<'_, '_>) {
        // AIAttractionHandler.startAttracting: the task goes in at priority 0.
        event.goals.add_goal(0, AttractGoal { updates: 0 });
    }
}

/// SlimeAttractTask.doUpdateTask, every tick: a slime's move control reads only its direction, so the slime is turned
/// toward the obelisk's target by at most 10 degrees a tick (faceEntity(target, 10, 20)) and that yaw goes to
/// SlimeMoveControl.setDirection(yaw, false) (sunrise#6124). Run from the obelisk's tick: a goal has no server host.
fn steer_slimes(host: &mut dyn ServerHost, dim: &str, pos: Pos) {
    for id in mine(dim, pos) {
        let Some(e) = host.entity(id) else { continue };
        if !matches!(kind_id(&*host, e).as_deref(), Some("minecraft:slime" | "minecraft:magma_cube")) {
            continue;
        }
        let (Some(mob), Some(at), Some(rot)) = (host.mob(e), e.position(&*host), e.rotation(&*host)) else { continue };
        let Some(t) = st(|s| s.attracted.get(&id).map(|v| v.2)) else { continue };
        let (dx, dz) = (t[0] - at[0], t[2] - at[2]);
        let want = (dz.atan2(dx).to_degrees() - 90.0) as f32;
        let mut step = (want - rot[0]) % 360.0;
        if step >= 180.0 {
            step -= 360.0;
        } else if step < -180.0 {
            step += 360.0;
        }
        let _ = mob.set_slime_direction(host, rot[0] + step.clamp(-10.0, 10.0), false, 1.0);
    }
}

/// AttractTask: while the mob's attractor holds it, a path to the obelisk's target every 20 ticks (and to a block
/// beside it when none is found). Java's task claims mutex bit 2; here MOVE and LOOK, the flags its pathing takes in
/// 26.3's selector. A slime is also steered by `steer_slimes` (SlimeAttractTask).
pub(crate) struct AttractGoal {
    updates: i32,
}

impl AttractGoal {
    fn target(cx: &GoalContext<'_>) -> Option<[f64; 3]> {
        let id = cx.mob().entity().id();
        st(|s| s.attracted.get(&id).map(|v| v.2))
    }
}

impl Goal for AttractGoal {
    fn flags(&self) -> GoalFlags {
        GoalFlags::MOVE.union(GoalFlags::LOOK)
    }
    fn name(&self) -> &'static str {
        "AttractTask"
    }
    fn can_use(&mut self, cx: &mut GoalContext<'_>) -> bool {
        Self::target(cx).is_some()
    }
    fn stop(&mut self, _cx: &mut GoalContext<'_>) {
        self.updates = 0;
    }
    fn requires_update_every_tick(&self) -> bool {
        true
    }
    fn is_interruptable(&self) -> bool {
        true
    }
    fn tick(&mut self, cx: &mut GoalContext<'_>) {
        let Some(t) = Self::target(cx) else { return };
        cx.look_at(t);
        self.updates -= 1;
        if self.updates > 0 {
            return;
        }
        self.updates = 20;
        if !cx.move_to(t, 1.0) {
            for d in [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]] {
                if cx.move_to([t[0] + d[0], t[1] + d[1], t[2] + d[2]], 1.0) {
                    break;
                }
            }
        }
    }
}

/// EndermanFixer: an enderman an attractor holds doesn't teleport.
pub(crate) fn ender_teleport(event: &mut EnderEntityTeleportEvent<'_>) -> Flow {
    if st(|s| s.tracked_endermen.contains(&event.entity)) {
        return Flow::Cancel;
    }
    if inhibited(None, event.from, *event.target) { Flow::Cancel } else { Flow::Continue }
}

// ---- The aversion and relocator obelisks (SpawningObeliskController)

fn stops_slimes() -> bool {
    crate::config::bool(crate::config::k::INHIBITOR_STOP_ALL_SLIMES)
}
fn stops_squid() -> bool {
    crate::config::bool(crate::config::k::INHIBITOR_STOP_ALL_SQUID)
}

/// onEntitySpawn (CheckSpawn without a spawner): the first guard that denies stops the spawn; a relocator that takes
/// it lets it spawn and queues it (DONE).
pub(crate) fn spawn_check(host: &dyn Host, event: &mut MobSpawnPositionCheckEvent<'_>) {
    if event.spawner.is_some() || !matches!(event.reason, SpawnReason::Natural | SpawnReason::ChunkGeneration) {
        return;
    }
    if *event.result == SpawnCheck::Fail {
        return;
    }
    let t = event.level.game_time(host).unwrap_or(0);
    let dim = event.dimension.to_owned();
    let (kind, at) = (event.kind.to_owned(), event.pos);
    // InhibitorConfig.stopAllSlimes (EntitySlime, magma cubes too) and stopAllSquid (EntitySquid exactly).
    if (stops_slimes() && matches!(kind.as_str(), "minecraft:slime" | "minecraft:magma_cube")) || (stops_squid() && kind == "minecraft:squid") {
        *event.result = SpawnCheck::Fail;
        return;
    }
    let deny = st(|s| {
        for ((d, p), g) in s.guards.iter() {
            if *d != dim || g.seen < t - 2 || !g.active || !inside_box(&g.bounds, at) || !g.mobs.contains(&kind) {
                continue;
            }
            match g.kind {
                Ob::Aversion => return true,
                Ob::Relocator => {
                    let p = *p;
                    if !s.pending.iter().any(|x| x.0 == dim && x.1 == kind && x.2 == at) {
                        s.pending.push((dim.clone(), kind.clone(), at, p, t));
                    }
                    return false;
                }
                _ => {}
            }
        }
        false
    });
    if deny {
        *event.result = SpawnCheck::Fail;
    }
}

/// A mob joining the level where a relocator let it spawn goes into that relocator's queue.
pub(crate) fn joined(host: &dyn Host, event: &EntityJoinLevelEvent<'_>) {
    if event.loaded_from_disk {
        return;
    }
    let id = event.subject.id();
    let t = host.level(event.dimension).and_then(|l| l.game_time(host)).unwrap_or(0);
    st(|s| {
        s.pending.retain(|x| x.4 >= t - 1);
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.01);
        if let Some(i) = s.pending.iter().position(|x| x.0 == event.dimension && x.1 == event.kind && near(x.2, event.pos)) {
            let x = s.pending.remove(i);
            s.queues.entry((x.0, x.3)).or_default().push(id);
        }
    });
}

/// TileRelocatorObelisk.processTasks: each queued mob, 2.5% a tick while powered, is teleported to a free spot within
/// 4 blocks (1.5 up or down) of the obelisk, unless it is already near; the dead, the gone, those older than 2400
/// ticks and a queue over 100 are dropped.
fn relocate(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &Fields) {
    let dim = host.dimension().to_owned();
    let queue = st(|s| s.queues.get(&(dim.clone(), pos)).cloned()).unwrap_or_default();
    if queue.is_empty() {
        return;
    }
    let [px, py, pz] = pos.map(f64::from);
    let near_box = [px - 4.0, py - 1.0, pz - 4.0, px + 5.0, py + 2.0, pz + 5.0];
    let mut keep = Vec::new();
    let too_many = queue.len() > 100;
    for id in queue {
        let Some(mob) = host.entity(id) else { continue };
        if too_many || mob.is_alive(&*host) != Some(true) || mob.tick_count(&*host).unwrap_or(0) > 2400 {
            continue;
        }
        if energy(e) <= 0 || next_float(host) >= 0.025 {
            keep.push(id);
            continue;
        }
        let Some([lo, hi]) = mob.bounding_box(&*host) else { continue };
        if boxes_meet(&near_box, &[lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]) {
            continue;
        }
        let x = px + 0.5 + next_double(host) * 8.0 - 4.0;
        let y = py + 0.5 + next_double(host) * 3.0 - 1.5;
        let z = pz + 0.5 + next_double(host) * 8.0 - 4.0;
        let (dx, dy, dz) = (hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
        let bb = [x - dx / 2.0, y, z - dz / 2.0, x + dx / 2.0, y + dy, z + dz / 2.0];
        let water = mob.classification(&*host).is_some_and(|c| c == MobCategory::WaterCreature);
        let clear = level.has_collisions(&*host, bb) == Some(false) && any_liquid(&*host, level, &bb) == water;
        if !clear {
            keep.push(id);
            continue;
        }
        if let Some(at) = mob.position(&*host) {
            particles(host, level, at, &["minecraft:portal", "minecraft:portal", "minecraft:portal"]);
        }
        let _ = mob.play_sound(host, "minecraft:entity.enderman.teleport", 1.0, 1.0);
        // setPositionAndUpdate(x - dx / 2, y + 0.05, z - dz / 2), as Java.
        let _ = mob.teleport_to(host, [x - dx / 2.0, y + 0.05, z - dz / 2.0], None);
        let _ = mob.play_sound(host, "minecraft:entity.enderman.teleport", 1.0, 1.0);
        if let Some(at) = mob.position(&*host) {
            particles(host, level, at, &["minecraft:portal", "minecraft:portal", "minecraft:portal"]);
        }
    }
    st(|s| s.queues.insert((dim, pos), keep));
}

/// World.containsAnyLiquid over the box's blocks.
fn any_liquid(host: &dyn Host, level: LevelRef, b: &[f64; 6]) -> bool {
    let (x0, y0, z0) = (b[0].floor() as i32, b[1].floor() as i32, b[2].floor() as i32);
    let (x1, y1, z1) = (b[3].ceil() as i32, b[4].ceil() as i32, b[5].ceil() as i32);
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                if level.fluid_state(host, [x, y, z]).is_some_and(|f| f.amount > 0) {
                    return true;
                }
            }
        }
    }
    false
}

// ---- The inhibitor (InhibitorHandler)

/// isInhibited: an active inhibitor whose box holds either end (BlockPos.contains: the block coordinates). `dim`
/// None: any level (the ender entity hook names none).
pub(crate) fn inhibited(dim: Option<&str>, from: [f64; 3], to: [f64; 3]) -> bool {
    let cell = |p: [f64; 3]| [p[0].floor(), p[1].floor(), p[2].floor()];
    let (a, b) = (cell(from), cell(to));
    let within = |bx: &[f64; 6], p: [f64; 3]| p[0] >= bx[0] && p[0] <= bx[3] && p[1] >= bx[1] && p[1] <= bx[4] && p[2] >= bx[2] && p[2] <= bx[5];
    st(|s| {
        let newest = s.inhibitors.values().map(|v| v.2).max().unwrap_or(0);
        s.inhibitors.iter().any(|((d, _), (bx, active, seen))| dim.is_none_or(|x| x == d) && *active && *seen >= newest - 2 && (within(bx, a) || within(bx, b)))
    })
}

pub(crate) fn chorus_teleport(host: &dyn Host, event: &ItemConsumptionTeleportEvent<'_>) -> Flow {
    if inhibited(Some(host.dimension()), event.from, *event.target) { Flow::Cancel } else { Flow::Continue }
}

pub(crate) fn pearl_teleport(host: &dyn Host, event: &EnderPearlTeleportEvent<'_>) -> Flow {
    if inhibited(Some(host.dimension()), event.from, *event.target) { Flow::Cancel } else { Flow::Continue }
}

// ---- The weather obelisk (TileWeatherObelisk.WeatherTask)

/// (fluid, mB, colour) of CLEAR, RAIN and STORM.
pub(crate) const TASKS: [(&str, i32, u32); 3] = [
    ("enderio:liquid_sunshine", 2000, 0xFFFF_FF00),
    ("enderio:cloud_seed", 500, 0xFF78_78FF),
    ("enderio:cloud_seed_concentrated", 1000, 0xFF40_4040),
];
/// WeatherConfig.weatherObeliskClear / Rain / ThunderFluidAmount (the numbers in `TASKS` are the defaults).
pub(crate) fn task_amount(task: usize) -> i32 {
    config::i32([config::k::WEATHER_WEATHER_OBELISK_CLEAR_FLUID_AMOUNT, config::k::WEATHER_WEATHER_OBELISK_RAIN_FLUID_AMOUNT, config::k::WEATHER_WEATHER_OBELISK_THUNDER_FLUID_AMOUNT][task.min(2)])
}

fn weather_tank_size() -> i32 { config::i32(config::k::WEATHER_TANK_SIZE) }

/// WeatherConfig.weatherObelisk{Clear, Rain, Thunder}FluidType: the config's fluid, the task's own (`TASKS`) while empty.
pub(crate) fn task_fluid(task: usize) -> String {
    let key = [config::k::WEATHER_WEATHER_OBELISK_CLEAR_FLUID_TYPE, config::k::WEATHER_WEATHER_OBELISK_RAIN_FLUID_TYPE, config::k::WEATHER_WEATHER_OBELISK_THUNDER_FLUID_TYPE][task.min(2)];
    let own = config::text(key);
    if own.is_empty() { TASKS[task.min(2)].0.to_owned() } else { config::fluid(key) }
}

pub(crate) fn weather_fluid(f: &str) -> bool {
    task_of_fluid(f).is_some()
}

fn task_of_fluid(f: &str) -> Option<usize> {
    (0..3).find(|t| task_fluid(*t) == f)
}

fn weather_tank(e: &Fields) -> (Option<String>, i32) {
    let Some(t) = gc(&e.nbt, "inputTank") else { return (None, 0) };
    let n = gi(t, "Amount", 0).max(0);
    (gs(t, "FluidName").filter(|f| n > 0 && !f.is_empty()), n)
}

fn set_weather_tank(e: &mut Fields, f: Option<&str>, n: i32) {
    let mut c = Compound::new();
    match f {
        Some(f) if n > 0 => {
            ss(&mut c, "FluidName", f);
            si(&mut c, "Amount", n);
        }
        _ => {
            ss(&mut c, "FluidName", "");
            si(&mut c, "Amount", 0);
        }
    }
    si(&mut c, "Capacity", weather_tank_size());
    sc(&mut e.nbt, "inputTank", c);
}

/// worldIsState: the level already has the task's weather.
fn world_is(host: &dyn Host, level: LevelRef, task: usize) -> bool {
    if level.is_raining(host) == Some(true) {
        task == if level.is_thundering(host) == Some(true) { 2 } else { 1 }
    } else {
        task == 0
    }
}

/// canStartTask on the server.
fn can_start(host: &dyn Host, level: LevelRef, e: &Fields) -> bool {
    let (f, n) = weather_tank(e);
    let Some(task) = f.as_deref().and_then(task_of_fluid) else { return false };
    gi(&e.nbt, "hz_task", 0) == 0 && !world_is(host, level, task) && n >= task_amount(task) && e.items.first().is_some_and(Option::is_some)
}

/// startTask: the task of the tank's fluid, one firework used.
fn start(host: &dyn Host, level: LevelRef, e: &mut Fields) -> bool {
    if gi(&e.nbt, "hz_task", 0) != 0 || weather_tank(e).1 <= 0 {
        return false;
    }
    si(&mut e.nbt, "fluidUsed", 0);
    if !can_start(host, level, e) {
        return false;
    }
    let task = weather_tank(e).0.as_deref().and_then(task_of_fluid).unwrap_or(0);
    shrink(&mut e.items[0], 1);
    si(&mut e.nbt, "hz_task", task as i32 + 1);
    true
}

fn weather_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    // updateRedstoneState: a rising signal starts the task.
    let powered = level.best_neighbor_signal(&*host, pos).unwrap_or(0) > 0;
    if powered && gi(&e.nbt, "redstoneActivePrev", 0) == 0 {
        start(&*host, level, e);
    }
    si(&mut e.nbt, "redstoneActivePrev", i32::from(powered));
    if !passed {
        si(&mut e.nbt, "hz_can_active", 0);
        return;
    }
    si(&mut e.nbt, "hz_can_active", 1);
    let (fluid, amount) = weather_tank(e);
    // The task isn't saved, its fluid used is: it comes back from the tank's fluid.
    if gi(&e.nbt, "fluidUsed", 0) > 0 && gi(&e.nbt, "hz_task", 0) == 0 && amount > 0 {
        si(&mut e.nbt, "hz_task", fluid.as_deref().and_then(task_of_fluid).map_or(0, |t| t as i32 + 1));
    }
    let task = gi(&e.nbt, "hz_task", 0) - 1;
    if task < 0 {
        return;
    }
    let task = task as usize;
    let need = task_amount(task);
    let used = gi(&e.nbt, "fluidUsed", 0);
    let use_ = power_use(c, e, m);
    if energy(e) > use_ && amount > 0 {
        let max = max_energy(c, e, m);
        set_energy(e, energy(e) - use_, max);
        let per = c.int(&m.key("fluid_use"), &cap_data(e, m));
        let take = per.min(need - used).min(amount).max(0);
        set_weather_tank(e, fluid.as_deref(), amount - take);
        si(&mut e.nbt, "fluidUsed", used + take);
    }
    let used = gi(&e.nbt, "fluidUsed", 0);
    let progress = used as f32 / need as f32;
    // doLoadingParticles (client in Java): the fluid's colour rising from the corners; the fuse at 90%.
    if progress < 0.9 && gi(&e.nbt, "hz_t", 0) % 2 == 0 {
        let col = TASKS[task].2;
        let rgb = [((col >> 16) & 0xFF) as f32 / 255.0, ((col >> 8) & 0xFF) as f32 / 255.0, (col & 0xFF) as f32 / 255.0];
        if let Some(key) = pkey("minecraft:dust") {
            let [x, y, z] = pos.map(f64::from);
            for (ox, oz) in [(0.3, 0.3), (0.7, 0.3), (0.7, 0.7), (0.3, 0.7)] {
                let _ = level.send_particles(host, &ParticleOptions::dust(key, rgb, 0.6), None, [x + ox + 0.1, y + 0.4, z + oz + 0.1], [0.0, 0.1, 0.0], 0.0, 1);
            }
        }
    } else if progress >= 0.9 && gi(&e.nbt, "hz_fuse", 0) == 0 {
        level.play_sound(host, "minecraft:entity.tnt.primed", centre(pos), SoundSource::Blocks, 1.0, 1.0, None);
        si(&mut e.nbt, "hz_fuse", 1);
    }
    if used >= need {
        // EntityWeatherRocket: a firework of 70 ticks; the weather changes when it is gone.
        let mut nbt = Compound::new();
        si(&mut nbt, "LifeTime", 70);
        let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
        if let Ok(Some(rocket)) = level.summon(host, "minecraft:firework_rocket", at, nbt) {
            let dim = host.dimension().to_owned();
            st(|s| s.rockets.push((dim, rocket.id(), task, 0)));
        } else {
            complete(host, level, task);
        }
        si(&mut e.nbt, "hz_task", 0);
        si(&mut e.nbt, "fluidUsed", 0);
        si(&mut e.nbt, "hz_fuse", 0);
    }
}

/// WeatherTask.complete.
fn complete(host: &mut dyn ServerHost, level: LevelRef, task: usize) {
    let (rain, thunder) = match task {
        0 => (false, false),
        1 => (true, false),
        _ => (true, true),
    };
    // setRaining / setThundering flip the states and leave the timers: 0 lets the level draw new ones.
    let _ = level.set_weather(host, 0, 0, rain, thunder);
}

/// The rockets in flight: EntityWeatherRocket.doEffect (sparks of the task's colour and the blast sounds every 7 ticks
/// after 30, here sent from the server), and the weather once the rocket has gone (setDead).
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let rockets = st(|s| std::mem::take(&mut s.rockets));
    let mut keep = Vec::new();
    for (dim, id, task, age) in rockets {
        let Some(level) = host.level(&dim) else { continue };
        let alive = host.entity(id).filter(|e| e.is_alive(&*host) == Some(true));
        let Some(e) = alive else {
            complete(host, level, task);
            continue;
        };
        let age = age + 1;
        if age % 7 == 0 && age > 30
            && let Some(at) = e.position(&*host)
        {
            let sound = if age > 40 { "minecraft:entity.firework_rocket.blast_far" } else { "minecraft:entity.firework_rocket.blast" };
            level.play_sound(host, sound, at, SoundSource::Blocks, 20.0, 1.0, None);
            let col = TASKS[task].2;
            let rgb = [((col >> 16) & 0xFF) as f32 / 255.0, ((col >> 8) & 0xFF) as f32 / 255.0, (col & 0xFF) as f32 / 255.0];
            if let Some(key) = pkey("minecraft:dust") {
                let _ = level.send_particles(host, &ParticleOptions::dust(key, rgb, 1.5), None, at, [2.5, 2.5, 2.5], 0.0, 120);
            }
        }
        keep.push((dim, id, task, age));
    }
    st(|s| s.rockets.extend(keep));
}

// ---- The XP obelisk's buttons (ContainerExperienceObelisk) and its fluid (ExperienceContainer)

pub(crate) const B_XP_STORE: i32 = 520; // + 0 one level, 1 ten, 2 all
pub(crate) const B_XP_RETRIEVE: i32 = 523; // + 0 one, 1 ten, 2 all
pub(crate) const B_RANGE_UP: i32 = 500;
pub(crate) const B_RANGE_DOWN: i32 = 501;
pub(crate) const B_WEATHER_START: i32 = 510;

fn levels_of(i: i32) -> i64 {
    match i {
        0 => 1,
        1 => 10,
        _ => i64::from(MAX_LEVELS_L),
    }
}

fn too_many(host: &mut dyn ServerHost, p: PlayerRef) {
    let _ = p.action_bar(host, Text::literal("You have more than 21862 levels, that's too much XP"));
}

fn xp_button(host: &mut dyn ServerHost, player: u128, e: &mut Fields, id: i32) {
    let Some(p) = host.player(player) else { return };
    let creative = p.is_creative(&*host).unwrap_or(false);
    let cont = xp_of(&e.nbt);
    let max = obelisk_max_xp();
    let have = machines2::player_total_xp(&*host, p);
    if (B_XP_STORE..B_XP_STORE + 3).contains(&id) {
        // doDrainXP.
        let levels = levels_of(id - B_XP_STORE);
        if creative {
            let cl = level_for_xp(cont);
            let target = (i64::from(cl) + levels).min(i64::from(level_for_xp(max))) as i32;
            let add = (exp_for_level(target) - exp_for_level(cl)).max(0).min(max - cont);
            sc(&mut e.nbt, "xpCont", xp_nbt(cont + add));
        } else {
            let pl = level_for_xp(have);
            if pl > max_levels() {
                too_many(host, p);
                return;
            }
            let level = (i64::from(pl) - levels).clamp(0, i64::from(pl)) as i32;
            let drain = drain_to_level(have, cont, max, level);
            if drain > 0 {
                sc(&mut e.nbt, "xpCont", xp_nbt(cont + drain));
                machines2::add_player_xp(host, p, -drain);
            }
        }
    } else {
        // doAddXP.
        let levels = levels_of(id - B_XP_RETRIEVE);
        if creative {
            let cl = level_for_xp(cont);
            let target = (i64::from(cl) - levels).max(0) as i32;
            let diff = (exp_for_level(cl) - exp_for_level(target)).min(cont);
            sc(&mut e.nbt, "xpCont", xp_nbt(cont - diff));
            machines2::add_player_xp(host, p, diff);
        } else {
            let (after, left) = give_levels(have, cont, levels);
            if after == have && cont > 0 && level_for_xp(have) >= max_levels() {
                too_many(host, p);
                return;
            }
            sc(&mut e.nbt, "xpCont", xp_nbt(left));
            machines2::add_player_xp(host, p, after - have);
        }
    }
}

/// The XP obelisk's and the XP vacuum's FLUIDS: one tank of XP juice (20 mB a point, whole points only).
pub(crate) struct XpFluids(pub BlockSide);

impl XpFluids {
    fn read(&self, host: &dyn Host) -> Option<(&'static Mach, BlockEntityRef, Compound)> {
        let (m, entity, f) = read_at(host, &self.0)?;
        if !matches!(m.kind, Kind::XpObelisk | Kind::XpVacuum) {
            return None;
        }
        if m.kind == Kind::XpObelisk && self.0.side.is_some_and(|d| face_modes(&f.nbt)[face_index(d)] == IO_DISABLED) {
            return None;
        }
        Some((m, entity, f.nbt))
    }
    fn max(m: &Mach) -> i64 {
        if m.kind == Kind::XpObelisk { obelisk_max_xp() } else { i64::from(i32::MAX) }
    }
    fn write(host: &mut dyn ServerHost, entity: BlockEntityRef, xp: i64) -> bool {
        let mut c = Compound::new();
        sc(&mut c, "xpCont", xp_nbt(xp));
        matches!(entity.merge_keep(host, c), Ok(true))
    }
}

impl ResourceHandler<FluidResource> for XpFluids {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        usize::from(self.read(&*host).is_some())
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let (_, _, n) = self.read(&*host)?;
        let mb = (XP_RATIO * xp_of(&n)).min(i64::from(i32::MAX)) as u32;
        (mb > 0).then(|| machines2::fluid_res(&*host, XP, mb)).flatten()
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.read(&*host).map_or(0, |(_, _, n)| (XP_RATIO * xp_of(&n)).min(i64::from(i32::MAX)) as u32)
    }
    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: Option<&FluidResource>) -> u32 {
        let Some((m, _, _)) = self.read(&*host) else { return 0 };
        if resource.is_some_and(|r| machines2::fluid_id(&*host, r).as_deref() != Some(XP)) {
            return 0;
        }
        (XP_RATIO.saturating_mul(Self::max(m))).min(i64::from(i32::MAX)) as u32
    }
    fn insert_at(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
            let Some((m, entity, n)) = self.read(&*host) else { return 0 };
            if machines2::fluid_id(&*host, resource).as_deref() != Some(XP) || resource.to_stack(1).has_components() {
                return 0;
            }
            // The XP vacuum takes XP only until it is formed (xpCon.setCanFill(!formed)).
            if m.kind == Kind::XpVacuum && gi(&n, "formed", 0) != 0 {
                return 0;
            }
            let have = xp_of(&n);
            let points = (i64::from(amount) / XP_RATIO).min(Self::max(m) - have);
            if points <= 0 {
                return 0;
            }
            if Self::write(host, entity, have + points) { (points * XP_RATIO) as u32 } else { 0 }
        })())
    }
    fn extract_at(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
            let Some((_, entity, n)) = self.read(&*host) else { return 0 };
            if machines2::fluid_id(&*host, resource).as_deref() != Some(XP) {
                return 0;
            }
            let have = xp_of(&n);
            let points = (i64::from(amount) / XP_RATIO).min(have);
            if points <= 0 {
                return 0;
            }
            if Self::write(host, entity, have - points) { (points * XP_RATIO) as u32 } else { 0 }
        })())
    }
}

/// TileExperienceObelisk.doPull: up to 200 mB of XP from the neighbour, in whole points.
pub(crate) fn fluid_pull(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: usize) -> bool {
    if m.kind != Kind::XpObelisk {
        return false;
    }
    let have = xp_of(&e.nbt);
    let room = obelisk_max_xp() - have;
    if room <= 0 {
        return false;
    }
    let Some(cap) = level.capability(host, &FLUIDS, step(pos, f), Some(FACES[opposite(f)])) else { return false };
    let Some(res) = machines2::fluid_res(&*host, XP, 1) else { return false };
    let want = (xp_max_io().min(room.saturating_mul(XP_RATIO)) / XP_RATIO * XP_RATIO) as u32;
    if want == 0 {
        return false;
    }
    let got = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, &res, want).unwrap_or(0).min(want))).unwrap_or(0);
    let points = i64::from(got) / XP_RATIO;
    sc(&mut e.nbt, "xpCont", xp_nbt(have + points));
    points > 0
}

/// doPush: up to 200 mB into the neighbour, in whole points (all of an offer or none).
pub(crate) fn fluid_push(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: usize) -> bool {
    if m.kind != Kind::XpObelisk {
        return false;
    }
    let have = xp_of(&e.nbt);
    let moved = push_xp(host, level, pos, f, have, xp_max_io());
    sc(&mut e.nbt, "xpCont", xp_nbt(have - moved));
    moved > 0
}

/// Points of XP (`have` at most, `max_mb` mB at most) pushed into the neighbour on face `f`: whole points, the most
/// first; how many went.
pub(crate) fn push_xp(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, f: usize, have: i64, max_mb: i64) -> i64 {
    if have <= 0 {
        return 0;
    }
    let Some(cap) = level.capability(host, &FLUIDS, step(pos, f), Some(FACES[opposite(f)])) else { return 0 };
    let Some(res) = machines2::fluid_res(&*host, XP, 1) else { return 0 };
    let mut want = (have.saturating_mul(XP_RATIO)).min(max_mb) / XP_RATIO * XP_RATIO;
    // Accepted in whole points: what the neighbour takes is rounded down.
    while want >= XP_RATIO {
        let n = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &res, want as u32).unwrap_or(0))).unwrap_or(0) as i64;
        if n <= 0 {
            return 0;
        }
        if n % XP_RATIO == 0 {
            return n / XP_RATIO;
        }
        // Not a whole number of points: roll back by asking for less.
        let _ = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, &res, n as u32).unwrap_or(0)));
        want = n / XP_RATIO * XP_RATIO;
    }
    0
}

/// BlockEnder's fluid container click on the XP obelisk: a bucket of XP juice in (50 points), an empty bucket out.
pub(crate) fn bucket_click(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, m: &Mach, click: &BlockClick<'_>) -> bool {
    if m.kind != Kind::XpObelisk {
        return false;
    }
    let Some(held) = click.stack.cloned() else { return false };
    let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
    let creative = host.player(click.player).and_then(|p| p.is_creative(&*host)).unwrap_or(false);
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let Some(nbt) = entity.data(&*host) else { return false };
    let have = xp_of(&nbt);
    let write = |host: &mut dyn ServerHost, xp: i64| {
        let mut c = Compound::new();
        sc(&mut c, "xpCont", xp_nbt(xp));
        let _ = entity.merge_keep(host, c);
    };
    if let Some((Some(f), a, _)) = machines2::place_fluid(host, &place).filter(|(_, a, _)| *a > 0) {
        if f != XP {
            return false;
        }
        let room = obelisk_max_xp() - have;
        let points = (i64::from(a) / XP_RATIO).min(room);
        if points <= 0 {
            return false;
        }
        let n = if creative { (points * XP_RATIO) as i32 } else { machines2::place_drain(host, &place, (points * XP_RATIO) as i32).map_or(0, |(_, n)| n) };
        if n > 0 {
            write(host, have + i64::from(n) / XP_RATIO);
            return true;
        }
        return false;
    }
    if sid(&held) != "minecraft:bucket" || have * XP_RATIO < 1000 {
        return false;
    }
    let Some((n, full)) = machines2::item_fill(host, &held, XP, (have * XP_RATIO).min(i64::from(i32::MAX)) as i32) else { return false };
    if !creative {
        let Some(full) = full else { return false };
        let ok = host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(&full), 1) == Ok(1) { Ok(()) } else { Err(()) }).is_ok();
        if !ok {
            return false;
        }
    }
    write(host, have - i64::from(n) / XP_RATIO);
    true
}

// ---- Menu buttons (server side)

pub(crate) fn menu_button(host: &mut dyn ServerHost, player: u128, pos: Pos, e: &mut Fields, m: &Mach, id: i32, carried: Option<&ItemStack>) -> bool {
    match m.kind {
        Kind::Weather if id == B_WEATHER_START => {
            if let Some(level) = level_of(&*host) {
                start(&*host, level, e);
            }
            true
        }
        Kind::XpObelisk if (B_XP_STORE..B_XP_STORE + 6).contains(&id) => {
            xp_button(host, player, e, id);
            if let Some(level) = level_of(&*host) {
                level.play_sound(host, "minecraft:entity.experience_orb.pickup", centre(pos), SoundSource::Blocks, 0.1, 0.5, None);
            }
            true
        }
        Kind::Vacuum | Kind::XpVacuum => crate::vacuum::menu_button(host, player, pos, e, m, id, carried),
        _ => false,
    }
}

// ---- The item's data (writeCustomNBT beyond KEPT)

pub(crate) fn item_data(e: &Fields, m: &Mach, root: &mut Compound) {
    if !m.kind.world() {
        return;
    }
    let Some(Tag::Compound(d)) = root.get_mut(&js("data")) else { return };
    for k in ["range", "fluidUsed", "formed"] {
        if let Some(v) = e.nbt.get(&js(k)) {
            d.insert(js(k), v.clone());
        }
    }
}

pub(crate) fn placed_data(root: &Compound, e: &mut Fields, m: &Mach) {
    let _ = (root, e, m);
}

// ---- Menu data

pub(crate) fn fill_data(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    match m.kind {
        Kind::Obelisk => {
            d[D_X] = range(c, e, m) as i32;
            d[D_X + 1] = i32::from(can_work(e, m));
        }
        Kind::Weather => {
            let task = gi(&e.nbt, "hz_task", 0);
            d[D_X] = task;
            d[D_X + 1] = i32::from(level_of(host).is_some_and(|l| can_start(host, l, e)));
            d[D_PROGRESS] = if task > 0 && is_active(e, m) {
                let need = task_amount((task - 1) as usize);
                (gi(&e.nbt, "fluidUsed", 0) as f32 / need as f32 * 10000.0) as i32 + 1
            } else {
                0
            };
        }
        Kind::XpObelisk => put4(d, D_X, xp_of(&e.nbt)),
        _ => crate::vacuum::fill_data(e, m, d),
    }
}

// ---- Screens

/// The slot positions: ContainerRangedObelisk's 3 x 4 grid from (62, 10), the capacitor at (12, 60);
/// ContainerWeatherObelisk's (80, 11); none on the XP obelisk.
pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    match m.kind {
        Kind::Obelisk if ob(m) == Some(Ob::Inhibitor) => vec![Some([12.0, 60.0])],
        Kind::Obelisk => {
            let mut v: Vec<Option<[f32; 2]>> = (0..12).map(|i| Some([62.0 + 18.0 * (i % 4) as f32, 10.0 + 18.0 * (i / 4) as f32])).collect();
            v.push(Some([12.0, 60.0]));
            v
        }
        Kind::Weather => vec![Some([80.0, 11.0])],
        Kind::XpObelisk => vec![None],
        _ => crate::vacuum::slots(m),
    }
}

pub(crate) fn texture(m: &Mach) -> &'static str {
    match m.kind {
        Kind::Obelisk if ob(m) == Some(Ob::Inhibitor) => "enderio:gui/40/inhibitor",
        Kind::Obelisk => "enderio:gui/40/attractor",
        Kind::Weather => "enderio:gui/40/weather_obelisk",
        Kind::XpObelisk => "enderio:gui/40/experience_obelisk",
        Kind::Vacuum => "enderio:gui/40/vacuum_chest",
        _ => "enderio:gui/40/xp_vacuum",
    }
}

pub(crate) fn rs_button(m: &'static Mach) -> Option<[f32; 4]> {
    (m.kind == Kind::Vacuum).then_some([153.0, 104.0, 16.0, 16.0])
}

/// The client's screen state at the opening (the vacuum chest's filter view comes from the block's data).
pub(crate) fn opening(host: &dyn ClientHost, block: &str, pos: Option<Pos>) {
    if mach(block).is_some_and(|m| m.kind == Kind::Vacuum) {
        crate::vacuum::opening(host, pos);
    }
}

pub(crate) fn layout(m: &Mach) -> MenuScreenLayout {
    let (w, h, inv) = match m.kind {
        // GuiExperienceObelisk: 116 high, no player inventory (its menu type declares `player_inventory: false`).
        Kind::XpObelisk => (176.0, 116.0, [8.0, 84.0]),
        Kind::Vacuum | Kind::XpVacuum => return crate::vacuum::layout(m),
        _ => (176.0, 166.0, [8.0, 84.0]),
    };
    MenuScreenLayout {
        width: w,
        height: h,
        slots: slots(m).into_iter().map(|s| s.map(slot_at)).collect(),
        inventory_y: inv[1],
        inventory_x: inv[0],
        own_labels: true,
        own_background: true,
        ..MenuScreenLayout::default()
    }
}

pub(crate) fn filter_view(m: &Mach, data: &[i32]) -> bool {
    m.kind == Kind::Vacuum && crate::vacuum::filter_open(data)
}

/// A slot's stack on the client's menu.
pub(crate) fn client_slot(host: &dyn ClientHost, i: usize) -> Option<ItemStack> {
    host.local_player()?.container_menu(host)?.slot(host, i)?
}

/// GhostBackgroundItemSlot: the item drawn in an empty slot, greyed by the background over it at 0.75.
pub(crate) fn ghost(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], tex: &str, slot: usize, at: [f32; 2], item: &str) {
    if client_slot(host, slot).is_some() {
        return;
    }
    if let Some(st) = new_stack(item, 1) {
        d.item_stack(&st, [o[0] + at[0], o[1] + at[1]], 16.0);
    }
    spr_alpha(d, tex, o, at, [at[0], at[1], 16.0, 16.0], 0.75);
}

// IconEIO.
pub(crate) const ICON_SHOW_RANGE: [f32; 2] = [144.0, 176.0];
pub(crate) const ICON_HIDE_RANGE: [f32; 2] = [160.0, 176.0];
const ICON_TICK: [f32; 2] = [0.0, 192.0];
const ICON_XP: [[f32; 2]; 6] = [[240.0, 192.0], [224.0, 192.0], [208.0, 192.0], [240.0, 208.0], [224.0, 208.0], [208.0, 208.0]];
const BUTTON_DISABLED: [f32; 2] = [32.0, 208.0];
const BUTTON_HIGHLIGHT: [f32; 2] = [16.0, 208.0];

/// GuiRangedObelisk's show-range toggle (xSize - 5 - 16, 44).
const SHOW_RANGE: [f32; 4] = [155.0, 44.0, 16.0, 16.0];
/// GuiWeatherObelisk: the start button (xSize / 2 - 8, 58), the tank, the progress tooltip.
const WEATHER_START: [f32; 4] = [80.0, 58.0, 16.0, 16.0];
const WEATHER_TANK_R: [f32; 4] = [22.0, 11.0, 16.0, 63.0];
const WEATHER_PROGRESS: [f32; 4] = [79.0, 29.0, 18.0, 31.0];
/// GuiExperienceObelisk's six 20 x 20 buttons: + at y 20, - at y 75, x 53, 78, 103.
fn xp_rects() -> [[f32; 4]; 6] {
    std::array::from_fn(|i| [53.0 + 25.0 * (i % 3) as f32, if i < 3 { 20.0 } else { 75.0 }, 20.0, 20.0])
}

/// An IconButton: the button frame (disabled grey), the icon inside.
pub(crate) fn icon_button(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], uv: [f32; 2], enabled: bool, mouse: [f32; 2], margin: f32) {
    let frame = if !enabled { BUTTON_DISABLED } else if inside(r, mouse) { BUTTON_HIGHLIGHT } else { BUTTON };
    if r[2] == 16.0 && r[3] == 16.0 {
        ec(d, o, [r[0], r[1]], [frame[0], frame[1], 16.0, 16.0]);
    } else {
        ec_stretch(d, o, [frame[0], frame[1], 16.0, 16.0], r);
    }
    let s = [r[2] - 2.0 * margin, r[3] - 2.0 * margin];
    icon(d, o, [r[0] + margin, r[1] + margin], uv, [16.0, 16.0], s);
}

/// ToggleButton(SHOW_RANGE, HIDE_RANGE): pressed while the range shows.
pub(crate) fn range_toggle(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], on: bool, mouse: [f32; 2]) {
    button(d, o, r, on, mouse);
    icon(d, o, [r[0], r[1]], if on { ICON_HIDE_RANGE } else { ICON_SHOW_RANGE }, [16.0, 16.0], [16.0, 16.0]);
}

fn centred(d: &mut dyn DrawContext, o: [f32; 2], s: &str, cx: f32, y: f32, argb: u32, shadow: bool) {
    let w = d.text_width(s);
    text(d, s, o[0] + cx - (w / 2.0).floor(), o[1] + y, argb, shadow);
}

fn local_xp(host: &dyn ClientHost) -> i64 {
    host.local_player().map_or(0, |p| machines2::player_total_xp(host, p))
}

/// Whether each XP button is enabled (the client's view, as GuiExperienceObelisk's isEnabled).
fn xp_enabled(host: &dyn ClientHost, data: &[i32]) -> [bool; 6] {
    let px = local_xp(host);
    let cx = get4(data, D_X);
    let one = exp_for_level(1);
    [px >= one, px >= exp_for_level(10), px > 0, cx >= one, cx >= exp_for_level(10), cx > 0]
}

pub(crate) fn draw(host: &dyn ClientHost, m: &'static Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let tex = texture(m);
    match m.kind {
        Kind::Obelisk => {
            spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            if ob(m) != Some(Ob::Inhibitor) {
                for (i, s) in slots(m).iter().take(12).enumerate() {
                    if let Some(at) = s {
                        ghost(host, d, o, tex, i, *at, SOUL_VIAL);
                    }
                }
            }
            if m.cap.is_some() && data[D_CAP] == 0 {
                icon(d, o, [12.0, 60.0], ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
            }
            power_bar(d, o, [16.0, 14.0, 9.0, 42.0], f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
            range_toggle(d, o, SHOW_RANGE, range_shown(host), mouse);
            // At width / 2 + 9 of the window: the screen's centre + 9.
            if data[D_X + 1] == 0 {
                let s = lang(host, "enderio.gui.obelisk.no_vials", "Need Soul Vials!");
                centred(d, o, &s, 97.0, 68.0, 0xFFFF_0000, true);
            } else {
                let s = lang(host, "enderio.gui.ranged.range", "Range: %s").replacen("%s", &data[D_X].to_string(), 1);
                centred(d, o, &s, 97.0, 68.0, 0xFFFF_FFFF, true);
            }
        }
        Kind::Weather => {
            spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            let fluid = machines2::fluid_of_no(data[D_TANK0]);
            if let Some(f) = fluid {
                machines2::gui_tank(d, o, f, get2(data, D_TANK0 + 3), get2(data, D_TANK0 + 1), WEATHER_TANK_R);
            }
            spr(d, tex, o, [22.0, 11.0], [186.0, 33.0, 16.0, 63.0]);
            let task = data[D_X];
            if task > 0 && data[D_PROGRESS] > 0 {
                let p = (data[D_PROGRESS] - 1) as f32 / 10000.0;
                let h = (p * 31.0) as i32 as f32;
                let col = TASKS[(task - 1) as usize].2;
                if h > 0.0 {
                    d.sprite(tex, [176.0, 32.0 - h, 12.0, h], [o[0] + 81.0, o[1] + 58.0 - h, 12.0, h], Some(col));
                }
            }
            ghost(host, d, o, tex, 0, [80.0, 11.0], FIREWORK);
            power_bar(d, o, [9.0, 11.0, 9.0, 63.0], f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), true);
            icon_button(d, o, WEATHER_START, ICON_TICK, data[D_X + 1] != 0, mouse, 0.0);
        }
        Kind::XpObelisk => {
            spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 116.0]);
            let en = xp_enabled(host, data);
            for (i, r) in xp_rects().iter().enumerate() {
                icon_button(d, o, *r, ICON_XP[i], en[i], mouse, 2.0);
            }
            xp_bar(d, o, [33.0, 55.0], 110.0, get4(data, D_X));
        }
        _ => crate::vacuum::draw(host, m, data, d, o, mouse),
    }
}

/// ExperienceBarRenderer: the level above, the bar's ends and its fill.
pub(crate) fn xp_bar(d: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], len: f32, xp: i64) {
    let level = level_for_xp(xp);
    let [x, y] = at;
    centred(d, o, &level.to_string(), x + (len / 2.0).floor(), y - 11.0, 0xFF80_FF20, true);
    icon(d, o, [x, y], [0.0, 91.0], [1.0, 5.0], [1.0, 5.0]);
    icon(d, o, [x + 1.0, y], [1.0, 91.0], [len - 2.0, 5.0], [len - 2.0, 5.0]);
    icon(d, o, [x + len - 1.0, y], [125.0, 91.0], [1.0, 5.0], [1.0, 5.0]);
    let cap = bar_cap(level) as f64;
    let frac = ((xp - exp_for_level(level)) as f64 / cap.max(1.0)).clamp(0.0, 1.0);
    let filled = (frac * f64::from(len - 2.0)).floor() as f32;
    if filled > 0.0 {
        fill(d, o, [x + 1.0, y + 1.0, filled, 3.0], 0xFF00_7F0E);
    }
}

pub(crate) fn click(host: &dyn ClientHost, m: &'static Mach, data: &[i32], at: [f32; 2], right: bool, shift: bool) -> Option<i32> {
    if right {
        return None;
    }
    match m.kind {
        Kind::Obelisk if inside(SHOW_RANGE, at) => {
            toggle_range(host, m, data);
            None
        }
        Kind::Weather if inside(WEATHER_START, at) && data[D_X + 1] != 0 => Some(B_WEATHER_START),
        Kind::XpObelisk => {
            let en = xp_enabled(host, data);
            xp_rects().iter().position(|r| inside(*r, at)).filter(|i| en[*i]).map(|i| B_XP_STORE + i as i32)
        }
        Kind::Vacuum | Kind::XpVacuum => crate::vacuum::click(host, m, data, at, right, shift),
        _ => None,
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &'static Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    let power = |r: [f32; 4], lines: &mut Vec<String>| {
        if !inside(r, at) {
            return;
        }
        if m.cap.is_some() && data[D_CAP] == 0 {
            lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
            return;
        }
        lines.push(lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &crate::ui::rft(i64::from(get2(data, D_USE))), 1));
        lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
    };
    match m.kind {
        Kind::Obelisk => {
            if inside(SHOW_RANGE, at) {
                lines.push(range_tip(host));
            }
            power([16.0, 14.0, 9.0, 42.0], lines);
        }
        Kind::Weather => {
            if inside(WEATHER_TANK_R, at) {
                lines.push(lang(host, "enderio.gui.weather_obelisk.fuelTank", "Catalyst Tank"));
                let amount = get2(data, D_TANK0 + 1);
                let name = machines2::fluid_of_no(data[D_TANK0]).map(|f| lang(host, &format!("fluid.{}", f.replace(':', ".")), f)).unwrap_or_default();
                lines.push(format!("{} {} / {} mB", name, commas(i64::from(amount)), commas(i64::from(get2(data, D_TANK0 + 3)))).trim().to_owned());
            } else if inside(WEATHER_PROGRESS, at) && data[D_PROGRESS] > 0 {
                let p = ((data[D_PROGRESS] - 1) as f32 / 100.0) as i32;
                lines.push(lang(host, "enderio.gui.generic.progress", "Progress %s%%").replacen("%s", &p.to_string(), 1).replace("%%", "%"));
            }
            power([9.0, 11.0, 9.0, 63.0], lines);
        }
        Kind::XpObelisk => {
            let Some(i) = xp_rects().iter().position(|r| inside(*r, at)) else { return };
            let k = ["store.1", "store.10", "store.all", "retrieve.1", "retrieve.10", "retrieve.all"][i];
            let e1 = ["Store 1", "Store 10", "Store all", "Retrieve 1", "Retrieve 10", "Retrieve all"][i];
            let e2 = ["player XP level", "player XP levels", "player XP levels", "player XP level", "player XP levels", "player XP levels"][i];
            lines.push(lang(host, &format!("enderio.gui.xp_obelisk.button.{k}.line1"), e1));
            lines.push(lang(host, &format!("enderio.gui.xp_obelisk.button.{k}.line2"), e2));
            let cont = get4(data, D_X);
            if i < 3 && local_xp(host) <= 0 {
                lines.push(lang(host, "enderio.gui.xp_obelisk.button.store.empty", "§4You have no XP"));
            } else if i >= 3 && cont <= 0 {
                lines.push(lang(host, "enderio.gui.xp_obelisk.button.retrieve.empty", "§4XP Obelisk is empty"));
            } else if i == 5 {
                let l = level_for_xp(cont + local_xp(host));
                lines.push(lang(host, "enderio.gui.xp_obelisk.button.retrieve.all.line3", "§aGets you to level %d").replacen("%d", &l.to_string(), 1));
            }
        }
        _ => crate::vacuum::tooltip_lines(host, m, data, at, lines),
    }
}

// ---- The range boxes (RangeParticle), the client's own

#[derive(Clone)]
struct Shown {
    boxes: Vec<([f64; 6], u32)>,
    since: std::time::Instant,
}

static SHOWN: Mutex<Option<HashMap<(String, Pos), Shown>>> = Mutex::new(None);

fn shown<T>(f: impl FnOnce(&mut HashMap<(String, Pos), Shown>) -> T) -> T {
    let mut g = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

/// The open screen's block shows its range.
pub(crate) fn range_shown(host: &dyn ClientHost) -> bool {
    let Some(pos) = host.screen_pos() else { return false };
    let dim = host.dimension().to_owned();
    shown(|s| s.contains_key(&(dim, pos)))
}

pub(crate) fn range_tip(host: &dyn ClientHost) -> String {
    if range_shown(host) { lang(host, "enderio.gui.ranged.hideRange", "Hide Range") } else { lang(host, "enderio.gui.ranged.showRange", "Show Range") }
}

/// The box (and colour) a machine shows: the obelisks' white (the relocator's red landing box too), the vacuum chest's
/// blue, the XP vacuum's green.
fn range_boxes(m: &Mach, pos: Pos, data: &[i32]) -> Vec<([f64; 6], u32)> {
    let range = f64::from(data[D_X]);
    match m.kind {
        Kind::Obelisk => {
            let mut v = vec![(bounds(pos, range / 2.0), 0x66FF_FFFF)];
            if ob(m) == Some(Ob::Relocator) {
                let [x, y, z] = pos.map(f64::from);
                v.push(([x - 4.0, y - 1.0, z - 4.0, x + 5.0, y + 2.0, z + 5.0], 0x66F0_1C1C));
            }
            v
        }
        Kind::Vacuum => vec![(bounds(pos, range + if range == 0.0 { 0.03125 } else { 0.0 }), 0x661C_1CF0)],
        _ => vec![(bounds(pos, range + if range == 0.0 { 0.03125 } else { 0.0 }), 0x6675_FF4A)],
    }
}

pub(crate) fn toggle_range(host: &dyn ClientHost, m: &Mach, data: &[i32]) {
    let Some(pos) = host.screen_pos() else { return };
    let k = (host.dimension().to_owned(), pos);
    let boxes = range_boxes(m, pos, data);
    shown(|s| {
        if s.remove(&k).is_none() {
            s.insert(k, Shown { boxes, since: std::time::Instant::now() });
        }
    });
}

/// `submit_custom_geometry`: each shown box, grown from the block over its first 20 ticks; gone after 12000 ticks
/// or when the block is no longer the one that showed it.
pub(crate) fn draw_ranges(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let dim = host.dimension().to_owned();
    let Some(level) = host.level(&dim) else { return };
    let list: Vec<((String, Pos), Shown)> = shown(|s| s.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
    let mut quads = Vec::new();
    for ((d, pos), sh) in list {
        if d != dim {
            continue;
        }
        let ticks = sh.since.elapsed().as_millis() as f64 / 50.0;
        let ours = level.block(host, pos).and_then(|b| b.id(host)).and_then(mach).is_some_and(|m| m.kind.world());
        if ticks > 12000.0 || !ours {
            shown(|s| s.remove(&(d.clone(), pos)));
            continue;
        }
        let scale = (ticks / 20.0).min(1.0);
        let c = centre(pos);
        for (b, col) in sh.boxes {
            let sc = |i: usize| c[i % 3] + (b[i] - c[i % 3]) * scale;
            let bb = [sc(0) - 0.01, sc(1) - 0.01, sc(2) - 0.01, sc(3) + 0.01, sc(4) + 0.01, sc(5) + 0.01];
            for q in box_faces(bb) {
                quads.push(WorldQuad::new(q, col, WorldDepth::Tested));
            }
        }
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

fn box_faces(b: [f64; 6]) -> [[[f64; 3]; 4]; 6] {
    let [x0, y0, z0, x1, y1, z1] = b;
    [
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ]
}

// ---- The floating item (ObeliskSpecialRenderer)

/// `block_entity_submit` of an obelisk: the item turning above it at 0.7 - 0.15, 1.1 big (the aversion obelisk's
/// tormented enderman skull, reanimated while active; the relocator's prismarine; the attractor's crystal; the
/// weather obelisk's firework while active; the inhibitor's ender pearl; the XP obelisk's experience rod).
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(m) = mach(event.block) else { return };
    let active = host.block_state_string(event.state).is_some_and(|s| s.contains("active=true"));
    let item = match m.id {
        "enderio:attractor_obelisk" => "enderio:attractor_crystal",
        "enderio:aversion_obelisk" => if active { "enderio:reanimated_tormented_enderman_head" } else { "enderio:tormented_enderman_head" },
        "enderio:relocator_obelisk" => "minecraft:prismarine",
        "enderio:inhibitor_obelisk" => "minecraft:ender_pearl",
        "enderio:weather_obelisk" if active => FIREWORK,
        "enderio:xp_obelisk" => "enderio:experience_rod",
        _ => return,
    };
    let Some(stack) = new_stack(item, 1).or_else(|| new_stack("minecraft:ender_eye", 1)) else { return };
    let pos = event.pos;
    let seed = pos[0].wrapping_add(pos[1]).wrapping_add(pos[2]);
    let d = &mut *event.draw;
    d.push();
    d.spin([0.0, 1.0, 0.0], [0.5, 0.0, 0.5], 2.865, (seed.rem_euclid(360)) as f32);
    d.translate([0.5, 0.55, 0.5]);
    d.scale([1.1, 1.1, 1.1]);
    let _ = d.item(&stack, ItemDisplayContext::Ground, None, seed);
    d.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_round_trip() {
        for l in [0, 1, 15, 16, 17, 30, 31, 32, 100, 21862] {
            assert_eq!(level_for_xp(exp_for_level(l)), l);
            if l > 0 {
                assert_eq!(level_for_xp(exp_for_level(l) - 1), l - 1);
            }
        }
        assert_eq!(exp_for_level(30), 1395);
    }

    #[test]
    fn retrieve_levels() {
        // Retrieve 1 from 0 XP: 7 points to level 1.
        assert_eq!(give_levels(0, 100, 1), (7, 93));
        // Retrieve 10: to level 10 (160 points).
        assert_eq!(give_levels(0, 1000, 10), (160, 840));
        // A container short of a level gives what it has.
        assert_eq!(give_levels(0, 5, 1), (5, 0));
    }

    #[test]
    fn store_levels() {
        // A level-10 player (160 points) storing 1 level keeps level 9 (135), giving 25.
        assert_eq!(drain_to_level(160, 0, i64::MAX, 9), 25);
        // Clamped by the room.
        assert_eq!(drain_to_level(160, 90, 100, 0), 10);
    }

    #[test]
    fn obelisk_bounds() {
        let b = bounds([0, 64, 0], 8.0);
        assert!(inside_box(&b, [8.9, 64.0, -7.9]));
        assert!(!inside_box(&b, [9.0, 64.0, 0.0]));
        assert!(boxes_meet(&b, &[8.5, 60.0, 0.0, 9.5, 61.0, 1.0]));
    }

    #[test]
    fn weather_tasks() {
        assert_eq!(task_of_fluid("enderio:cloud_seed"), Some(1));
        assert!(weather_fluid("enderio:liquid_sunshine"));
        assert!(!weather_fluid("minecraft:water"));
    }
}
