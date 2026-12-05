//! Ender IO's three fogs (base/block/holy: BlockHolyBase, BlockHolyFog, BlockHolierFog, HolyChunkData; base/block/infinity:
//! BlockInfinityFog, InfinityFogDropHandler).
//!
//! - **Holy fog** ("Glowstone Nano-Particles (old)"): 16 quanta in the block's `amount` (0 to 15, quanta = amount + 1).
//! - **Holier fog** ("Glowstone Nano-Particles"): up to 2^30 quanta, kept per block (Java: a sparse array on the chunk;
//!   here on the block's block entity, `q`, default 128 = BlockConfig.holyQuanta).
//!   Both are invisible light sources (light 15) that flow like a thin fluid: down into air or into fog below, else
//!   spread over the four sides and the cell itself, every 5 ticks, at most 40 changes a tick per kind (updateTick).
//!   Rain thins them (randomTick), water beside them halves what they hold, undead creatures inside take 1 damage 5% of
//!   the ticks.
//! - **Infinity fog** ("Infinity Dust"): ages, spreads, and when it dies (or has nowhere to go) spawns Ender IO's fog
//!   creatures, primes TNT, explodes or strikes lightning, and hurts, pushes, burns, heals or gives effects to what is in
//!   it.
//!
//! Scheduled updates of Java (`world.scheduleUpdate`) are a `wait` counter on the block's block entity, which also keeps
//! them across a restart. A neighbour update wakes a holy fog in 5 ticks (neighborChanged). Not ported: the custom
//! particle (InfinityParticle; vanilla `end_rod` and `smoke` stand in on the client), `isAir` (the fogs count as
//! blocks to the other blocks' air tests), the head turn (`setRotationYawHead`) an infinity fog gives a creature.

use crate::config;
use crate::machine::Fields;
use crate::util::*;
use mod_api::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub(crate) const HOLY: &str = "enderio:holy_fog";
pub(crate) const HOLIER: &str = "enderio:holier_fog";
pub(crate) const INFINITY: &str = "enderio:infinity_fog";
const POWDER_INFINITY: &str = "enderio:grains_of_infinity";
/// The scoreboard tag on creatures an infinity fog spawned (NbtValue.INFINITY).
pub(crate) const INFINITY_TAG: &str = "enderio:infinity";
/// BlockConfig.holyQuanta.
/// BlockConfig.holyQuanta (`maxQuanty`, 128): the quanta of a holier fog block without its own.
pub(crate) fn holier_quanta() -> i32 {
    config::i32(config::k::DARK_STEEL_ANVIL_MAX_QUANTY)
}
const HOLY_MAX: i32 = 16;
const HOLIER_MAX: i32 = 1_073_741_823;
/// InfinityConfig.dropChanceFogCreatures.
pub(crate) fn drop_chance() -> f32 { config::f32(config::k::INFINITY_POWDER_DROP_CHANCE_FOG_CREATURES) }
/// Changes a kind makes in one tick (BlockHolyBase.countPerTick).
const PER_TICK: i32 = 40;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Holy,
    Holier,
    Infinity,
}

pub(crate) fn kind_of(id: &str) -> Option<Kind> {
    match id {
        HOLY => Some(Kind::Holy),
        HOLIER => Some(Kind::Holier),
        INFINITY => Some(Kind::Infinity),
        _ => None,
    }
}

pub(crate) struct Fog;

/// The vanilla undead (EnumCreatureAttribute.UNDEAD: `#minecraft:undead`).
const UNDEAD: [&str; 17] = [
    "minecraft:zombie", "minecraft:husk", "minecraft:drowned", "minecraft:zombie_villager", "minecraft:zombified_piglin",
    "minecraft:zoglin", "minecraft:skeleton", "minecraft:stray", "minecraft:wither_skeleton", "minecraft:bogged",
    "minecraft:skeleton_horse", "minecraft:zombie_horse", "minecraft:phantom", "minecraft:wither", "minecraft:parched",
    "minecraft:camel_husk", "minecraft:zombie_nautilus",
];

/// The potion effects an infinity fog may give (MobEffects, each with its chance in `ENTITY_EFFECTS`).
const EFFECT_IDS: [&str; 7] = [
    "minecraft:nausea", "minecraft:speed", "minecraft:slowness", "minecraft:blindness", "minecraft:hunger", "minecraft:glowing",
    "minecraft:levitation",
];
/// (effect index, chance): 5% each, levitation 33%.
const ENTITY_EFFECTS: [(usize, f32); 7] = [(0, 0.05), (1, 0.05), (2, 0.05), (3, 0.05), (4, 0.05), (5, 0.05), (6, 0.33)];

static KEYS: OnceLock<Vec<EffectKey>> = OnceLock::new();
/// The sparkles drawn in place of InfinityParticle: (holy fogs, infinity fog).
static SPARKS: OnceLock<(ParticleKey, ParticleKey)> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(EFFECT_IDS.iter().map(|e| r.effect_key(e)).collect());
    let _ = SPARKS.set((r.particle_key("minecraft:end_rod"), r.particle_key("minecraft:smoke")));
    let ty = r.block_entity_type("fog").blocks(&[HOLY, HOLIER, INFINITY]).build();
    r.block_entity_part(&ty, Fog).expect("enderio:fog is a native block entity type");
    // (block_entity_part attaches the Part to the type's blocks too; a second block_part is refused at load.)
}

// ---- Randomness (the fogs' own java.util.Random, not the level's)

static SEED: AtomicU64 = AtomicU64::new(0);

fn next_u64() -> u64 {
    let mut x = SEED.load(Ordering::Relaxed);
    if x == 0 {
        x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9_7F4A_7C15, |d| d.as_nanos() as u64) | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    x
}

/// nextFloat: 0 up to 1.
fn rnd() -> f32 {
    (next_u64() >> 40) as f32 / (1u64 << 24) as f32
}

/// nextInt(bound).
fn rnd_int(bound: i32) -> i32 {
    ((next_u64() >> 33) % bound.max(1) as u64) as i32
}

// ---- Shared state

#[derive(Default)]
struct State {
    /// Fogs a neighbour update touched (neighborChanged schedules an update in 5 ticks).
    nudged: HashSet<(String, Pos)>,
    /// (tick, changes so far) per holy kind.
    budget: [(i64, i32); 2],
    /// Creatures an infinity fog hurt, to heal on the server tick (the sweep's host has no heal).
    heals: Vec<u32>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

// ---- The distribution (BlockHolyBase.updateTick, the sideways part)

/// One cell the fog spreads over: air, or fog block holding `q` quanta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cell {
    pub air: bool,
    pub q: i32,
}

/// The quanta each cell ends with when `total` is shared over `cells` (cell 0 is the block itself): an even share, air
/// cells dropped first when the share rounds to nothing, the remainder to the cells not already holding a share plus one.
/// Returns (cell index, new quanta) for the cells whose quanta change.
pub(crate) fn spread(total: i32, cells: &[Cell]) -> Vec<(usize, i32)> {
    let mut list: Vec<(usize, Cell)> = cells.iter().copied().enumerate().collect();
    let mut per = total / list.len() as i32;
    if total > 0 && per == 0 {
        let mut i = 0;
        while i < list.len() {
            if list[i].1.air {
                list.remove(i);
                per = total / list.len() as i32;
                if per > 0 {
                    break;
                }
            } else {
                i += 1;
            }
        }
    }
    let mut extra = total - per * list.len() as i32;
    if extra > 0 {
        let mut i = 0;
        while i < list.len() {
            if list[i].1.q == per + 1 {
                list.remove(i);
                extra -= 1;
                if extra == 0 {
                    break;
                }
            } else {
                i += 1;
            }
        }
    }
    let mut out = Vec::new();
    for (idx, cell) in list {
        let mut q = per;
        if extra > 0 {
            q += 1;
            extra -= 1;
        }
        if cell.q != q {
            out.push((idx, q));
        }
    }
    out
}

// ---- Reading and writing the world

fn state_text(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> Option<String> {
    level.block_state(host, pos).and_then(|s| host.block_state_string(s))
}

fn is_plain_air(text: &str) -> bool {
    crate::redstone::block_of(text) == "minecraft:air"
}

/// Material.isLiquid for the blocks beside a fog: water and lava (and what holds them).
fn is_liquid(text: &str) -> bool {
    matches!(crate::redstone::block_of(text), "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column")
}

/// getQuanta of the block at `pos` for `kind` (0 for any other block).
fn quanta(host: &dyn ServerHost, level: LevelRef, pos: Pos, kind: Kind, text: &str) -> i32 {
    match kind {
        Kind::Holy if crate::redstone::block_of(text) == HOLY => crate::redstone::prop(text, "amount").and_then(|a| a.parse::<i32>().ok()).map_or(0, |a| a + 1),
        Kind::Holier if crate::redstone::block_of(text) == HOLIER => {
            host.block_entity(level, pos).and_then(|e| e.data(host)).map_or(holier_quanta(), |d| gi(&d, "q", holier_quanta()))
        }
        _ => 0,
    }
}

fn set_air(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    if let Some(air) = host.block_state_id("minecraft:air") {
        let _ = level.set_block(host, pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
}

/// Writes fields to the block entity at `pos`, or to `f` when that is the ticking block itself.
fn write_fields(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, me: Pos, f: &mut Fields, fields: &[(&str, i32)]) {
    if pos == me {
        for (k, v) in fields {
            si(&mut f.nbt, k, *v);
        }
    } else if let Some(entity) = host.block_entity(level, pos) {
        let mut c = Compound::new();
        for (k, v) in fields {
            si(&mut c, k, *v);
        }
        let _ = entity.merge_keep(host, c);
    }
}

/// BlockHolyFog.setQuanta / BlockHolierFog.setQuanta: the block at `pos` holds `q` quanta and updates in `delay` ticks
/// (a holier fog's delay is that times 1 to 7); no quanta, no block.
fn set_quanta(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, me: Pos, f: &mut Fields, kind: Kind, q: i32, delay: i32) {
    if q <= 0 {
        set_air(host, level, pos);
        return;
    }
    match kind {
        Kind::Holy => {
            let want = format!("{HOLY}[amount={}]", (q - 1).clamp(0, 15));
            if state_text(&*host, level, pos).as_deref() != Some(want.as_str())
                && let Some(s) = host.block_state_id(&want)
            {
                let _ = level.set_block(host, pos, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
            write_fields(host, level, pos, me, f, &[("wait", delay)]);
        }
        _ => {
            if state_text(&*host, level, pos).is_none_or(|t| crate::redstone::block_of(&t) != HOLIER)
                && let Some(s) = host.block_state_id(HOLIER)
            {
                let _ = level.set_block(host, pos, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
            write_fields(host, level, pos, me, f, &[("q", q), ("wait", delay * (1 + rnd_int(7)))]);
        }
    }
}

/// BlockHolyBase.updateTick.
fn holy_update(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, f: &mut Fields, kind: Kind, text: &str, now: i64) {
    let slot = usize::from(kind == Kind::Holier);
    let max = if kind == Kind::Holy { HOLY_MAX } else { HOLIER_MAX };
    let used = st(|s| {
        if s.budget[slot].0 <= now {
            s.budget[slot] = (now + 1, 0);
        }
        s.budget[slot].1
    });
    if used > PER_TICK {
        si(&mut f.nbt, "wait", 5);
        return;
    }
    let count = |n: i32| st(|s| s.budget[slot].1 += n);
    let our = match kind {
        Kind::Holy => quanta(&*host, level, pos, kind, text),
        _ => gi(&f.nbt, "q", holier_quanta()),
    };
    let down_pos = step(pos, 0);
    let down = state_text(&*host, level, down_pos);
    if down.as_deref().is_some_and(is_plain_air) {
        set_quanta(host, level, pos, pos, f, kind, 0, 0);
        set_quanta(host, level, down_pos, pos, f, kind, our, 5);
        count(1);
        return;
    }
    if down.as_deref().is_some_and(is_liquid) {
        set_quanta(host, level, pos, pos, f, kind, 0, 0);
        count(1);
        return;
    }
    let down_q = down.as_deref().map_or(0, |t| quanta(&*host, level, down_pos, kind, t));
    if down_q > 0 && down_q < max {
        let sum = down_q + our;
        if sum <= max {
            set_quanta(host, level, pos, pos, f, kind, 0, 0);
            set_quanta(host, level, down_pos, pos, f, kind, sum, 5);
        } else {
            set_quanta(host, level, pos, pos, f, kind, sum - max, 6);
            set_quanta(host, level, down_pos, pos, f, kind, max, 5);
        }
        count(1);
        return;
    }
    // Sideways: the four horizontal neighbours that are air or fog.
    let mut total = our;
    let mut near_water = false;
    let mut cells = vec![Cell { air: false, q: our }];
    let mut at = vec![pos];
    for face in [2, 3, 4, 5] {
        let p = step(pos, face);
        let Some(t) = state_text(&*host, level, p) else { continue };
        if is_plain_air(&t) {
            cells.push(Cell { air: true, q: 0 });
            at.push(p);
        } else {
            let q = quanta(&*host, level, p, kind, &t);
            if q > 0 {
                total += q;
                cells.push(Cell { air: false, q });
                at.push(p);
            } else if is_liquid(&t) {
                near_water = true;
            }
        }
    }
    if !near_water && cells.len() == 1 {
        return;
    }
    if near_water {
        total /= 2;
    }
    let changes = spread(total, &cells);
    if !changes.is_empty() {
        for (i, q) in &changes {
            set_quanta(host, level, at[*i], pos, f, kind, *q, 5);
        }
        count(1);
    }
}

// ---- Infinity fog

/// The spawns an infinity fog's death makes (BlockInfinityFog.spawnResult): kind ids, in the order they are made.
pub(crate) fn spawn_result(roll: &mut dyn FnMut() -> f32, pick: i32) -> Vec<&'static str> {
    let mut out = Vec::new();
    if roll() < 0.1 {
        out.push("minecraft:endermite");
    }
    match pick {
        0 | 1 => {
            // Case 1 falls through to case 2.
            if roll() < 0.2 {
                out.push("minecraft:silverfish");
            }
            if roll() < 0.1 {
                out.extend(["minecraft:silverfish", "minecraft:silverfish"]);
            }
        }
        2 => {
            if roll() < 0.1 {
                out.extend(["minecraft:silverfish", "minecraft:silverfish"]);
            }
        }
        3 => {
            if roll() < 0.2 {
                out.push("minecraft:slime");
            }
        }
        4 => {
            if roll() < 0.33 {
                out.push("minecraft:enderman");
            } else if roll() < 0.01 {
                out.extend(["minecraft:enderman"; 5]);
            }
        }
        5 => {
            out.push("minecraft:enderman");
            if roll() < 0.15 {
                out.push("minecraft:bat");
            }
            if roll() < 0.15 {
                out.push("minecraft:bat");
            }
        }
        6 => {
            if roll() < 0.15 {
                out.push("minecraft:bat");
            }
            if roll() < 0.15 {
                out.push("minecraft:bat");
            }
        }
        7 => {
            if roll() < 0.15 {
                out.push("minecraft:bat");
            }
        }
        8 => {
            if roll() < 0.025 {
                out.push("minecraft:tnt");
            }
        }
        _ => {
            if roll() < 0.25 {
                out.push("minecraft:endermite");
            }
        }
    }
    out
}

fn spawn_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: &str) {
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]), f64::from(pos[2]) + 0.5];
    if kind == "minecraft:tnt" {
        let dim = host.dimension().to_owned();
        let _ = host.commands().run_command(&format!("execute in {dim} run summon minecraft:tnt {} {} {}", at[0], at[1], at[2]));
        let _ = level.play_sound(host, "minecraft:entity.tnt.primed", at, SoundSource::Blocks, 1.0, 1.0, None);
        return;
    }
    if let Some(e) = level.spawn_entity(host, kind, at, &EntitySpawn::new(SpawnBody::Living { reason: SpawnReason::Spawner })) {
        let _ = e.add_tag(host, INFINITY_TAG);
    }
}

fn spawn_results(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    // The "celebration" snowman of Java is a date-gated easter egg and is not ported.
    let pick = rnd_int(10);
    for kind in spawn_result(&mut rnd, pick) {
        spawn_at(host, level, pos, kind);
    }
}

fn infinity_state(age: i32, harmless: bool) -> String {
    format!("{INFINITY}[age={age},harmless={harmless}]")
}

fn put_infinity(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, age: i32, harmless: bool, me: Pos, f: &mut Fields) {
    if let Some(s) = host.block_state_id(&infinity_state(age, harmless)) {
        let _ = level.set_block(host, pos, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
    write_fields(host, level, pos, me, f, &[("wait", rnd_int(40))]);
}

/// BlockInfinityFog.updateTick.
fn infinity_update(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, f: &mut Fields, text: &str) {
    let age: i32 = crate::redstone::prop(text, "age").and_then(|a| a.parse().ok()).unwrap_or(0);
    let harmless = crate::redstone::prop(text, "harmless") == Some("true");
    if level.can_see_sky(&*host, pos).unwrap_or(false) {
        set_air(host, level, pos);
        let _ = level.strike_lightning(host, centre(pos).map(|c| c - 0.5), true);
        return;
    }
    let new_age = if rnd() < 0.165 { (age + 1) % 8 } else { age };
    if new_age == 7 {
        set_air(host, level, pos);
        if !harmless {
            if rnd() < 0.165 {
                spawn_results(host, level, pos);
            }
            if rnd() < 0.33 {
                spawn_results(host, level, pos);
            }
            spawn_results(host, level, pos);
            if rnd() < 0.05
                && let Some(stack) = new_stack(INFINITY, 1)
            {
                let c = centre(pos);
                let _ = level.spawn_item(host, c[0], c[1], c[2], stack, 10);
            }
        }
        return;
    }
    if rnd() < 0.33 {
        let mut airs: Vec<Pos> = Vec::new();
        for face in 0..6 {
            let p = step(pos, face);
            if let Some(t) = state_text(&*host, level, p) {
                if is_plain_air(&t) || (crate::redstone::block_of(&t) == INFINITY && crate::redstone::prop(&t, "harmless") == Some("true")) {
                    airs.push(p);
                }
            }
        }
        if airs.len() >= 2 {
            if !harmless && airs.len() >= 3 && rnd() < 0.025 {
                let a = airs.remove(rnd_int(airs.len() as i32) as usize);
                let b = airs.remove(rnd_int(airs.len() as i32) as usize);
                put_infinity(host, level, a, new_age, harmless, pos, f);
                put_infinity(host, level, b, new_age, harmless, pos, f);
                set_air(host, level, pos);
                return;
            }
            if !harmless && rnd() < 0.025 {
                let a = airs.remove(rnd_int(airs.len() as i32) as usize);
                put_infinity(host, level, a, 0, harmless, pos, f);
                put_infinity(host, level, pos, new_age, harmless, pos, f);
                return;
            }
            if rnd() < 0.5 {
                let a = airs.remove(rnd_int(airs.len() as i32) as usize);
                put_infinity(host, level, a, new_age, harmless, pos, f);
                set_air(host, level, pos);
                return;
            }
            if !harmless {
                let a = airs.remove(rnd_int(airs.len() as i32) as usize);
                put_infinity(host, level, a, 0, true, pos, f);
            }
        } else if !harmless {
            set_air(host, level, pos);
            let c = centre(pos);
            let _ = level.explode(host, None, c, 0.1, false, ExplosionInteraction::Block, ExplosionSettings::default());
            return;
        }
    }
    if new_age != age {
        put_infinity(host, level, pos, new_age, harmless, pos, f);
    } else {
        si(&mut f.nbt, "wait", rnd_int(40));
    }
}

// ---- The block entity tick

fn fog_tick(host: &mut dyn ServerHost, pos: Pos, f: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(text) = state_text(&*host, level, pos) else { return };
    let Some(kind) = kind_of(crate::redstone::block_of(&text)) else { return };
    let now = level.game_time(&*host).unwrap_or(0);
    let holy = kind != Kind::Infinity;
    // randomTick: rain thins the fog (3 random ticks in 4096 per block each tick).
    if holy && rnd_int(4096) < 3 && level.is_raining_at(&*host, pos).unwrap_or(false) && rnd() < 0.1 {
        let q = match kind {
            Kind::Holy => quanta(&*host, level, pos, kind, &text),
            _ => gi(&f.nbt, "q", holier_quanta()),
        };
        let left = (q as f32 * rnd()) as i32;
        set_quanta(host, level, pos, pos, f, kind, left, 0);
        if left <= 0 {
            return;
        }
    }
    let mut wait = gi(&f.nbt, "wait", if holy { 5 } else { rnd_int(40) });
    if holy && st(|s| s.nudged.remove(&(dim.clone(), pos))) {
        wait = if wait < 0 { 5 } else { wait.min(5) };
    }
    if wait < 0 {
        return;
    }
    wait -= 1;
    if wait > 0 {
        si(&mut f.nbt, "wait", wait);
        return;
    }
    si(&mut f.nbt, "wait", -1);
    if holy {
        // Updates run on the 5-tick beat.
        let beat = now.rem_euclid(5);
        if beat != 0 {
            si(&mut f.nbt, "wait", (5 - beat) as i32);
            return;
        }
        holy_update(host, level, pos, f, kind, &text, now);
    } else {
        infinity_update(host, level, pos, f, &text);
    }
}

/// The server tick: creatures an infinity fog hurt heal a little (the sweep has no heal).
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let heals = st(|s| std::mem::take(&mut s.heals));
    for id in heals {
        if let Some(living) = host.entity(id).and_then(|e| host.living(e)) {
            let _ = living.heal(host, 1.0);
        }
    }
}

/// InfinityFogDropHandler: a creature an infinity fog spawned drops Grains of Infinity 31.4% of the time.
pub(crate) fn drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    let Some(entity) = host.entity(event.entity) else { return };
    if !entity.tags(&*host).is_some_and(|t| t.contains(INFINITY_TAG)) || rnd() >= drop_chance() {
        return;
    }
    let Some(stack) = new_stack(POWDER_INFINITY, 1) else { return };
    let at = entity.position(&*host).unwrap_or([0.0; 3]);
    event.drops.push(ItemDrop::new(stack, at, [0.0; 3], 10));
}

#[mod_api::sunrise_part]
impl BlockPart for Fog {
    /// BlockHolyFog.getStateForPlacement: the full 16 quanta.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        if level.state_block(event.state) != Some(HOLY) {
            return None;
        }
        level.state_with_property(event.state, "amount", "15").map(Some)
    }

    /// BlockHolyBase.neighborChanged: an update in 5 ticks.
    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        if level.state_block(event.state).is_some_and(|b| b == HOLY || b == HOLIER) {
            let key = (event.dimension.key().id().to_owned(), pa(event.pos));
            st(|s| s.nudged.insert(key));
        }
    }

    /// BlockHolyBase.onEntityCollidedWithBlock and BlockInfinityFog.onEntityCollidedWithBlock.
    fn entity_inside(&self, level: &mut dyn LevelRandomHost, event: &mut EntityInsideEvent<'_>) {
        let Some(kind) = level.state_block(event.state).and_then(kind_of) else { return };
        if kind != Kind::Infinity {
            if UNDEAD.contains(&event.kind) && rnd() < 0.05 {
                event.run_after(InsideEffect::Extinguish, |v| {
                    v.hurt("minecraft:hot_floor", 1.0);
                });
            }
            return;
        }
        // Every roll is made here, in Java's order.
        let push = (rnd() < 0.5).then(|| [rnd() * 2.0 - 1.0, rnd(), rnd() * 2.0 - 1.0]);
        let put_out = rnd() < 0.1;
        let burn = rnd() < 0.1;
        let heal = rnd() < 0.1;
        let effects: Vec<usize> = ENTITY_EFFECTS.iter().filter(|(_, chance)| rnd() < *chance).map(|(i, _)| *i).collect();
        let id = event.entity;
        if heal && let Ok(id) = u32::try_from(id) {
            st(|s| s.heals.push(id));
        }
        event.run_after(InsideEffect::Extinguish, move |v| {
            v.hurt("minecraft:out_of_world", 1.0);
            if let Some(d) = push {
                v.push([f64::from(d[0]), f64::from(d[1]), f64::from(d[2])]);
            }
            if put_out {
                v.set_remaining_fire_ticks(0);
            }
            if burn {
                v.set_remaining_fire_ticks(20);
            }
            if let Some(keys) = KEYS.get() {
                for i in &effects {
                    if let Some(k) = keys.get(*i) {
                        // new PotionEffect(effect, 20, 0, true, true)
                        v.add_effect(*k, 20, 0);
                    }
                }
            }
        });
    }

    /// Client particles, in place of InfinityParticle: the fogs' sparkle (the holy fogs by their quanta, the infinity
    /// fog always).
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        let Some(text) = host.block_state_string(event.state) else { return };
        let Some(kind) = kind_of(crate::redstone::block_of(&text)) else { return };
        let r = &mut *event.random;
        let chance = match kind {
            Kind::Holy => {
                let q = crate::redstone::prop(&text, "amount").and_then(|a| a.parse::<f32>().ok()).unwrap_or(0.0) + 1.0;
                (if q >= 16.0 { 1.0 } else if q > 10.0 { 0.01 } else { 0.001 }) * q
            }
            // The client does not know a holier fog's quanta: Java draws with 1 (0.001 a tick).
            Kind::Holier => 0.001,
            Kind::Infinity => 1.0,
        };
        if r.next_float() >= chance {
            return;
        }
        let pos = pa(event.pos).map(f64::from);
        let at = [pos[0] + 0.25 + 0.5 * f64::from(r.next_float()), pos[1] + 0.25 + 0.5 * f64::from(r.next_float()), pos[2] + 0.25 + 0.5 * f64::from(r.next_float())];
        let Some((holy, infinity)) = SPARKS.get() else { return };
        let key = if kind == Kind::Infinity { *infinity } else { *holy };
        let _ = host.add_particle(&ParticleOptions::simple(key), at, [0.0; 3]);
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Fog {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, fog_tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: Cell = Cell { air: true, q: 0 };

    fn total_of(cells: &[Cell], changes: &[(usize, i32)]) -> i32 {
        cells.iter().enumerate().map(|(i, c)| changes.iter().find(|(j, _)| *j == i).map_or(c.q, |(_, q)| *q)).sum()
    }

    #[test]
    fn spreading_over_air_keeps_every_quantum() {
        let cells = [Cell { air: false, q: 8 }, AIR, AIR, AIR, AIR];
        let changes = spread(8, &cells);
        // 8 over 5 cells: 1 each and the remainder (3) to the first three.
        assert_eq!(total_of(&cells, &changes), 8);
        assert!(changes.iter().all(|(_, q)| *q == 1 || *q == 2));
    }

    #[test]
    fn a_share_that_rounds_to_nothing_skips_air() {
        let cells = [Cell { air: false, q: 4 }, AIR, AIR, AIR, AIR];
        let changes = spread(4, &cells);
        // 4 over 5 would be 0 each: air cells are dropped until a share is 1 (self and three airs).
        assert_eq!(total_of(&cells, &changes), 4);
        assert_eq!(changes.len(), 4);
        assert!(changes.iter().all(|(_, q)| *q == 1));
        // The first air cell (index 1) is the one dropped.
        assert!(changes.iter().all(|(i, _)| *i != 1));
    }

    #[test]
    fn cells_already_one_over_keep_their_share() {
        // Total 7 over 3 cells: 2 each, 1 left; the cell already at 3 keeps it and nothing else changes.
        let cells = [Cell { air: false, q: 3 }, Cell { air: false, q: 2 }, Cell { air: false, q: 2 }];
        assert!(spread(7, &cells).is_empty());
    }

    #[test]
    fn even_cells_do_not_change() {
        let cells = [Cell { air: false, q: 5 }, Cell { air: false, q: 5 }];
        assert!(spread(10, &cells).is_empty());
    }

    #[test]
    fn fog_creature_table_follows_java() {
        // Roll 0 (always under every chance): the endermite first, then branch 0's silverfish, 2 more.
        let mut zero = || 0.0f32;
        assert_eq!(spread_len(&mut zero, 0), 1 + 1 + 2);
        // Roll 0.99 (never under a chance): nothing.
        let mut high = || 0.99f32;
        for pick in (0..10).filter(|p| *p != 5) {
            assert!(spawn_result(&mut high, pick).is_empty(), "pick {pick}");
        }
        // Case 5 always gives the enderman.
        assert_eq!(spawn_result(&mut high, 5), vec!["minecraft:enderman"]);
    }

    fn spread_len(roll: &mut dyn FnMut() -> f32, pick: i32) -> usize {
        spawn_result(roll, pick).len()
    }

    #[test]
    fn kinds_by_id() {
        assert_eq!(kind_of(HOLY), Some(Kind::Holy));
        assert_eq!(kind_of(HOLIER), Some(Kind::Holier));
        assert_eq!(kind_of(INFINITY), Some(Kind::Infinity));
        assert_eq!(kind_of("enderio:light"), None);
    }

    #[test]
    fn random_floats_stay_in_range() {
        for _ in 0..1000 {
            let f = rnd();
            assert!((0.0..1.0).contains(&f));
            assert!((0..40).contains(&rnd_int(40)));
        }
    }
}
