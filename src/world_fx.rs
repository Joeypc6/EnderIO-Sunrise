//! Ender IO's world behaviours that are not machines (base/fluid/BlockFluidEio, Fluids; base/block/darksteel/ladder,
//! obsidian; base/block/insulation; base/machine/entity/EntityFallingMachine):
//!
//! - **The fluids in the world** (`FluidFx`, a part on each fluid's block): what touching them does
//!   (onEntityCollidedWithBlock: Hootch nausea 150 ticks; Liquid Sunshine levitation 50 and glowing 1200; Concentrated
//!   Cloud Seed blindness 40; Rocket Fuel jump boost IV 150; Vapor of Levity +0.1 upward motion; Nutrient Distillation
//!   1 food and 0.1 saturation every `nutrientFoodBoostDelay` (400) ticks for a player; Fire Water burns as lava), fire
//!   (Hootch, Rocket Fuel and Fire Water are fire sources and catch fire: spread 60, Hootch flammability 1), Rocket
//!   Fuel's explosions (`rocketFuelIsExplosive`: fire beside it, 50% a side, blows the column up: 2.0 at a source, then
//!   0.5 growing 5% a block to 7), Vapor of Levity's frost (5% of its updates turn a neighbour's air into a snow layer
//!   or a still water into ice; it keeps updating every 10 ticks while it can) and its coloured dust, Fire Water on
//!   bedrock (a random tick rolls `enderio:infinityfluid`, `infinity.rs`), XP Juice's light 10 and the fog colour under
//!   each fluid (BlockFluidEnder's fogColor).
//! - **Dark Steel Ladder** (`darkSteelLadderSpeedBoost`, 0.06 blocks a tick more than a ladder while a player climbs).
//! - **Reinforced Obsidian** (BlockReinforcedObsidianBase): no explosion breaks it, the wither and its skulls don't,
//!   pistons can't move it, and its dark dust particles.
//! - **Industrial Insulation** (BlockIndustrialInsulation.absorb): placed or touched, it removes the fluid blocks
//!   around it, 6 steps deep, up to 64 (plus the last ring).
//! - **Falling machines** (AbstractMachineBlock.checkFallable, `respectsGravitySimple`): the simple alloy smelter, SAG
//!   mill, Stirling generator, crafter and the inventory panel (`respectsGravity`) fall like sand when the block under them is air, a fire or a fluid.
//!
//! Not 1:1 (no 26.3 equivalent or no Sunrise API):
//! - A mod world fluid takes no random ticks in 26.3 (LiquidBlock ticks randomly only for lava), so Fire Water over
//!   bedrock is kept in a list from its scheduled ticks (`fluid_tick`) and given random ticks at the game's
//!   `random_tick_speed` here; one placed before a restart waits for its next flow tick.
//! - Fluid densities (Vapor of Levity is a gas that flows up in Java) and viscosity other than the tick delay: 26.3's
//!   FlowingFluid always flows down and Sunrise's `fluid_rules` has no direction.
//!   TODO(sunrise): a world fluid's flow direction (`FluidType.density` / `isLighterThanAir`).
//! - The ladder's downward boost: 26.3 clamps a climber's fall to 0.15 inside its travel (`handleOnClimbable`), after
//!   `living_travel`, so only the climb gets the extra 0.06. TODO(sunrise): a climbing-speed hook.
//! - Liquid Sunshine's scaled render level (getScaledLevel) is a rendering detail of Forge's fluid model: not ported.

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub(crate) const HOOTCH: &str = "enderio:hootch";
pub(crate) const SUNSHINE: &str = "enderio:liquid_sunshine";
pub(crate) const CLOUD_SEED_CONCENTRATED: &str = "enderio:cloud_seed_concentrated";
pub(crate) const ROCKET_FUEL: &str = "enderio:rocket_fuel";
pub(crate) const VAPOR: &str = "enderio:vapor_of_levity";
pub(crate) const NUTRIENT: &str = "enderio:nutrient_distillation";
pub(crate) const FIRE_WATER: &str = "enderio:fire_water";
const XP_JUICE: &str = "enderio:xp_juice";
const LADDER: &str = "enderio:dark_steel_ladder";
const INSULATION: &str = "enderio:industrial_insulation";
const OBSIDIAN: [&str; 3] = ["enderio:reinforced_obsidian_block", "enderio:painted_reinforced_obsidian", "enderio:painted_reinforced_obsidian_nonsolid"];

/// Fluids.java: each fluid block and BlockFluidEnder's fogColor.
pub(crate) const FLUIDS: [(&str, u32); 10] = [
    (NUTRIENT, 5_922_304),
    ("enderio:ender_distillation", 1_348_917),
    (VAPOR, 4_288_874),
    (HOOTCH, 16_777_215),
    (ROCKET_FUEL, 7_368_772),
    (FIRE_WATER, 9_062_671),
    // XP_JUICE has no fog colour of its own (Fluids.XP_JUICE: no material, so no BlockFluidEnder).
    (XP_JUICE, 0),
    (SUNSHINE, 13_813_089),
    ("enderio:cloud_seed", 2_393_481),
    (CLOUD_SEED_CONCENTRATED, 4_152_413),
];

/// FluidConfig.nutrientFoodBoostDelay (400 ticks).
pub(crate) fn nutrient_delay() -> i64 {
    config::int(k::FLUID_NUTRIENT_FOOD_BOOST_DELAY).max(1)
}
/// BlockConfig.darkSteelLadderSpeedBoost (0.06).
pub(crate) fn ladder_speed_boost() -> f64 {
    config::f64(k::BLOCKS_DARK_STEEL_LADDER_SPEED_BOOST)
}
/// VaporOfLevity.COLORS (its dust).
const VAPOR_COLOURS: [u32; 5] = [819_920, 9_488_620, 5_338_349, 864_101, 4_902_126];
/// BlockReinforcedObsidianBase.COLS.
const OBSIDIAN_COLOURS: [u32; 5] = [3_944_534, 2_367_025, 1_972_267, 921_109, 460_555];
/// The simple machines that respect gravity (AlloySmelterConfig, SagmillConfig, StirlingConfig, CrafterConfig
/// `respectsGravitySimple`, all true) and the inventory panel (InvpanelConfig `respectsGravity`, true).
pub(crate) const FALLING_MACHINES: [&str; 5] = [
    "enderio:simple_alloy_smelter",
    "enderio:simple_sag_mill",
    "enderio:simple_stirling_generator",
    "enderio:simple_crafter",
    "enderio:inventory_panel",
];

/// Whether a block in FALLING_MACHINES falls now: its config value (`respectsGravitySimple` / `respectsGravity`).
pub(crate) fn falls(block: &str) -> bool {
    let key = match block {
        "enderio:simple_alloy_smelter" => k::ALLOYSMELTER_RESPECTS_GRAVITY_SIMPLE,
        "enderio:simple_sag_mill" => k::SAGMILL_RESPECTS_GRAVITY_SIMPLE,
        "enderio:simple_stirling_generator" => k::STIRLING_RESPECTS_GRAVITY_SIMPLE,
        "enderio:simple_crafter" => k::CRAFTER_RESPECTS_GRAVITY_SIMPLE,
        "enderio:inventory_panel" => k::INVPANEL_RESPECTS_GRAVITY,
        _ => return false,
    };
    config::bool(key)
}

// ---- Randomness (Ender IO's own java.util.Random instances, not the level's)

static SEED: AtomicU64 = AtomicU64::new(0);

fn next_u64() -> u64 {
    let mut x = SEED.load(Ordering::Relaxed);
    if x == 0 {
        x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x2545_F491_4F6C_DD1D, |d| d.as_nanos() as u64) | 1;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    SEED.store(x, Ordering::Relaxed);
    x
}

/// nextFloat: 0 up to 1.
pub(crate) fn rnd() -> f32 {
    (next_u64() >> 40) as f32 / (1u64 << 24) as f32
}

/// nextDouble.
pub(crate) fn rnd_f64() -> f64 {
    (next_u64() >> 11) as f64 / (1u64 << 53) as f64
}

/// nextInt(bound).
pub(crate) fn rnd_int(bound: i32) -> i32 {
    ((next_u64() >> 33) % bound.max(1) as u64) as i32
}

/// nextGaussian (Box-Muller).
pub(crate) fn rnd_gaussian() -> f64 {
    let u = rnd_f64().max(1e-12);
    let v = rnd_f64();
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

// ---- Keys

struct Keys {
    nausea: EffectKey,
    levitation: EffectKey,
    glowing: EffectKey,
    blindness: EffectKey,
    jump_boost: EffectKey,
    dust: ParticleKey,
}

static KEYS: OnceLock<Keys> = OnceLock::new();

pub(crate) struct FluidFx;
pub(crate) struct Ladder;
pub(crate) struct Obsidian;
pub(crate) struct Insulation;

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        nausea: r.effect_key("minecraft:nausea"),
        levitation: r.effect_key("minecraft:levitation"),
        glowing: r.effect_key("minecraft:glowing"),
        blindness: r.effect_key("minecraft:blindness"),
        jump_boost: r.effect_key("minecraft:jump_boost"),
        dust: r.particle_key("minecraft:dust"),
    });
    for (id, _) in FLUIDS {
        let k = r.block_key(id);
        r.block_part(k, FluidFx);
    }
    let k = r.block_key(LADDER);
    r.block_part(k, Ladder);
    for id in OBSIDIAN {
        let k = r.block_key(id);
        r.block_part(k, Obsidian);
    }
    let k = r.block_key(INSULATION);
    r.block_part(k, Insulation);
}

// ---- Shared state

#[derive(Default)]
struct State {
    /// Rocket fuel blocks a neighbour update or flow tick touched: (level, pos), checked for fire on the server tick.
    fuel: HashSet<(String, Pos)>,
    /// Vapor of levity blocks still making snow and ice, with the tick of their next update.
    vapor: HashMap<(String, Pos), i64>,
    /// Fire water over bedrock (random ticks are given here, see the module doc).
    fire_water: HashSet<(String, Pos)>,
    /// Players in nutrient distillation this tick (entity id, level).
    fed: HashMap<i32, String>,
    /// The game time each player last got its nutrient boost (eioLastFoodBoost).
    last_boost: HashMap<i32, i64>,
    /// Fluid blocks an insulation removed, for one neighbour update each (notifyNeighborsRespectDebug).
    absorbed: Vec<(String, Pos)>,
    /// Machines to check for a fall: (level, pos) and the tick it is due (the block's tick rate, 10).
    falls: HashMap<(String, Pos), i64>,
    /// Falling machines in flight: the falling block's entity id -> (level, its item with the contents, last pos).
    falling: HashMap<u32, (String, ItemStack, [f64; 3], String)>,
    /// Ladder climbers: (client side, entity) seen in a dark steel ladder by `is_ladder`.
    climbing: HashSet<(bool, u32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

fn dim_of(d: &LevelDimension) -> String {
    d.key().id().to_owned()
}

fn is_air(id: &str) -> bool {
    matches!(id, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")
}

fn rgb(c: u32) -> [f32; 3] {
    [((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0]
}

/// The particle point just outside `face` of the block (the `xd / yd / zd` of Java's randomDisplayTick).
pub(crate) fn face_point(pos: Pos, face: usize, r: &mut dyn RandomSource) -> [f64; 3] {
    let n = step([0, 0, 0], face);
    let along = |d: i32, r: &mut dyn RandomSource| if d == 0 { r.next_double() } else if d < 0 { -0.05 } else { 1.05 };
    let x = along(n[0], r);
    let y = along(n[1], r);
    let z = along(n[2], r);
    [f64::from(pos[0]) + x, f64::from(pos[1]) + y, f64::from(pos[2]) + z]
}

/// A coloured dust on a random free side, as BlockReinforcedObsidianBase, VaporOfLevity and BlockInfinity draw
/// (EnumParticleTypes.REDSTONE with a colour).
pub(crate) fn side_dust(host: &mut dyn ClientHost, pos: Pos, colours: &[u32], r: &mut dyn RandomSource) {
    let Some(keys) = KEYS.get() else { return };
    let face = r.next_int_bound(6) as usize;
    let n = step(pos, face);
    let solid = here(&*host).and_then(|l| l.block_state(&*host, n)).and_then(|s| host.block_state_string(s)).is_some_and(|t| {
        let b = crate::redstone::block_of(&t);
        !is_air(b) && !FLUIDS.iter().any(|(f, _)| *f == b) && !matches!(b, "minecraft:water" | "minecraft:lava")
    });
    if solid {
        return;
    }
    let at = face_point(pos, face, r);
    let c = colours[r.next_int_bound(colours.len() as i32) as usize];
    let _ = host.add_particle(&ParticleOptions::dust(keys.dust, rgb(c), 1.0), at, [0.0; 3]);
}

// ---- The fluids

/// What touching a fluid does, in the order Java gives its effects (`new PotionEffect(effect, ticks, amplifier, true,
/// true)`).
pub(crate) fn touch_effects(fluid: &str) -> &'static [(&'static str, i32, u8)] {
    match fluid {
        HOOTCH => &[("nausea", 150, 0)],
        SUNSHINE => &[("levitation", 50, 0), ("glowing", 1200, 0)],
        CLOUD_SEED_CONCENTRATED => &[("blindness", 40, 0)],
        ROCKET_FUEL => &[("jump_boost", 150, 3)],
        _ => &[],
    }
}

fn effect_key(name: &str) -> Option<EffectKey> {
    let k = KEYS.get()?;
    Some(match name {
        "nausea" => k.nausea,
        "levitation" => k.levitation,
        "glowing" => k.glowing,
        "blindness" => k.blindness,
        "jump_boost" => k.jump_boost,
        _ => return None,
    })
}

/// (ignite odds, burn odds) of a fluid block (isFlammable, getFireSpreadSpeed, getFlammability): Forge's default
/// flammability is the fire block's table, which has none of Ender IO's fluids.
pub(crate) fn fire_odds_of(fluid: &str) -> Option<(i32, i32)> {
    match fluid {
        HOOTCH => Some((60, 1)),
        ROCKET_FUEL | FIRE_WATER => Some((60, 0)),
        _ => None,
    }
}

/// RocketFuel.checkForFire's blasts: (position, strength) for a column of `height` rocket fuel blocks from `pos` up,
/// the first at 0.5 and each next one 5% stronger up to 7, after the source's own 2.0 blast.
pub(crate) fn fuel_blasts(pos: Pos, height: i32, source: bool) -> Vec<(Pos, f32)> {
    let mut out = Vec::new();
    if source {
        out.push((pos, 2.0));
    }
    let mut strength = 0.5f32;
    for i in 0..height.max(1) {
        out.push(([pos[0], pos[1] + i, pos[2]], strength));
        strength = (strength * 1.05).min(7.0);
    }
    out
}

/// VaporOfLevity.getNeighbor: a random face; a horizontal one half the time goes on round the corner (the face, then
/// the face turned clockwise).
pub(crate) fn vapor_neighbour(pos: Pos, face: usize, corner: bool) -> Pos {
    let n = step(pos, face);
    if face < 2 || !corner {
        return n;
    }
    // EnumFacing.rotateY: north -> east -> south -> west -> north (FACES order: down up north south west east).
    let cw = match face {
        2 => 5,
        5 => 3,
        3 => 4,
        _ => 2,
    };
    step(n, cw)
}

#[mod_api::sunrise_part]
impl BlockPart for FluidFx {
    /// The fluids' onEntityCollidedWithBlock.
    fn entity_inside(&self, level: &mut dyn LevelRandomHost, event: &mut EntityInsideEvent<'_>) {
        let Some(fluid) = level.state_block(event.state).map(str::to_owned) else { return };
        let effects: Vec<(EffectKey, i32, u8)> =
            touch_effects(&fluid).iter().filter_map(|(n, t, a)| Some((effect_key(n)?, *t, *a))).collect();
        if !effects.is_empty() {
            event.run_after(InsideEffect::Extinguish, move |v| {
                for (k, t, a) in &effects {
                    v.add_effect(*k, *t, *a);
                }
            });
        }
        match fluid.as_str() {
            // VaporOfLevity: motionY += 0.1 (players on both sides in Java; the server's push reaches the client).
            VAPOR => {
                let kind = event.kind.to_owned();
                let living = level.entity_type_is_living(&kind).unwrap_or(false);
                if living {
                    event.run_after(InsideEffect::Extinguish, |v| {
                        let _ = v.push([0.0, 0.1, 0.0]);
                    });
                }
            }
            // NutrientDistillation: a player, on the server tick (feeding needs the player).
            NUTRIENT if event.kind == "minecraft:player" => {
                let dim = event.dimension.to_owned();
                let id = event.entity;
                st(|s| s.fed.insert(id, dim));
            }
            // FireWater.isEntityInsideMaterial: the entity is in lava as well (Entity.setOnFireFromLava).
            FIRE_WATER => {
                event.apply(InsideEffect::LavaIgnite);
                event.run_after(InsideEffect::LavaIgnite, |v| {
                    if v.fire_ticks() > 0 {
                        let _ = v.hurt("minecraft:lava", 4.0);
                    }
                });
            }
            _ => {}
        }
    }

    fn fire_odds(&self, level: LevelSide, event: &mut FireOddsEvent) -> Option<(i32, i32)> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        fire_odds_of(level.state_block(event.state)?)
    }

    /// isFireSource: a fire on hootch, rocket fuel or fire water burns on.
    fn is_fire_source(&self, level: &dyn LevelHost, event: &mut IsFireSourceEvent) -> Option<bool> {
        fire_odds_of(level.state_block(event.state)?).map(|_| true)
    }

    /// RocketFuel.neighborChanged: checkForFire (on the server tick, where explosions can be made).
    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        // FluidConfig.rocketFuelIsExplosive: off, the fuel never blows up.
        if level.state_block(event.state) == Some(ROCKET_FUEL) && config::bool(k::FLUID_ROCKET_FUEL_IS_EXPLOSIVE) {
            let key = (dim_of(&event.dimension), pa(event.pos));
            st(|s| s.fuel.insert(key));
        }
    }

    /// XP juice: Fluids.XP_JUICE.setLuminosity(10).
    fn light_emission(&self, host: &dyn Host, event: &mut LightEmissionEvent) -> Option<u8> {
        let text = host.block_state_string(event.state)?;
        (crate::redstone::block_of(&text) == XP_JUICE).then_some(10)
    }

    /// VaporOfLevity.randomDisplayTick: half the time a coloured dust on a free side.
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        let Some(text) = host.block_state_string(event.state) else { return };
        if crate::redstone::block_of(&text) != VAPOR || event.random.next_float() >= 0.5 {
            return;
        }
        side_dust(host, pa(event.pos), &VAPOR_COLOURS, &mut *event.random);
    }
}

/// `fluid_tick`: a fluid's scheduled tick (updateTick). Rocket fuel checks for fire, vapor of levity starts making
/// snow and ice, fire water over bedrock is remembered for its random ticks.
pub(crate) fn fluid_tick(level: &dyn LevelHost, event: &FluidTickEvent<'_>) {
    let fluid = event.fluid.trim_start_matches("enderio:flowing_");
    let fluid = if fluid.len() != event.fluid.len() { format!("enderio:{fluid}") } else { event.fluid.to_owned() };
    let key = (dim_of(&event.dimension), pa(event.pos));
    match fluid.as_str() {
        ROCKET_FUEL => {
            st(|s| s.fuel.insert(key));
        }
        VAPOR => {
            st(|s| {
                s.vapor.entry(key).or_insert(0);
            });
        }
        FIRE_WATER => {
            let below = [key.1[0], key.1[1] - 1, key.1[2]];
            if level.block_state(below).and_then(|s| level.state_block(s)).is_some_and(crate::infinity::is_infinite_block) {
                st(|s| s.fire_water.insert(key));
            }
        }
        _ => {}
    }
}

/// Whether the block at `pos` is in the block tag `tag`.
pub(crate) fn block_tagged(host: &dyn Host, level: LevelRef, pos: Pos, tag: &str) -> bool {
    let Some(b) = level.block(host, pos) else { return false };
    let tags = host.tags();
    Identifier::parse(tag).ok().and_then(|id| tags.key(&id)).and_then(|k| tags.block_in_tag(b, k.typed())).unwrap_or(false)
}

fn state_id(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<String> {
    let s = level.block_state(host, pos)?;
    host.block_state_string(s)
}

fn block_id(host: &dyn Host, level: LevelRef, pos: Pos) -> String {
    state_id(host, level, pos).map(|t| crate::redstone::block_of(&t).to_owned()).unwrap_or_default()
}

/// RocketFuel.checkForFire at `pos` (on the server tick).
fn check_fuel(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    if !config::bool(k::FLUID_ROCKET_FUEL_IS_EXPLOSIVE) || block_id(&*host, level, pos) != ROCKET_FUEL {
        return;
    }
    for face in 0..6 {
        // BlockFire but not Ender IO's cold fire (in 26.3 the soul fire is not a FireBlock either).
        if block_id(&*host, level, step(pos, face)) != "minecraft:fire" || rnd() >= 0.5 {
            continue;
        }
        let mut height = 1;
        while block_id(&*host, level, [pos[0], pos[1] + height, pos[2]]) == ROCKET_FUEL {
            height += 1;
        }
        let source = level.fluid_state(&*host, pos).is_some_and(|f| f.is_source());
        for (p, strength) in fuel_blasts(pos, height, source) {
            let c = centre(p);
            let _ = level.explode(host, None, c, strength, true, ExplosionInteraction::Block, ExplosionSettings::default());
        }
    }
}

/// VaporOfLevity.canMakeSnow: a replaceable cell that isn't snow or a fluid, over a block with a solid top.
fn can_make_snow(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let id = block_id(host, level, pos);
    if id == "minecraft:snow" || level.fluid_state(host, pos).is_some_and(|f| !f.is_empty()) {
        return false;
    }
    let replaceable = is_air(&id) || block_tagged(host, level, pos, "minecraft:replaceable");
    replaceable && level.block_face_sturdy(host, [pos[0], pos[1] - 1, pos[2]], BlockFace::Up, SupportType::Full).unwrap_or(false)
}

/// VaporOfLevity.canMakeIce: still water (level 0).
fn can_make_ice(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    state_id(host, level, pos).is_some_and(|t| crate::redstone::block_of(&t) == "minecraft:water" && crate::redstone::prop(&t, "level") == Some("0"))
}

/// VaporOfLevity.updateTick: 5% of the time one neighbour freezes; whether it can still make more around it.
fn vapor_update(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    if block_id(&*host, level, pos) != VAPOR {
        return false;
    }
    if rnd() < 0.05 {
        let face = rnd_int(6) as usize;
        let corner = face >= 2 && rnd_int(2) == 0;
        let n = vapor_neighbour(pos, face, corner);
        let to = if can_make_snow(&*host, level, n) {
            Some("minecraft:snow")
        } else if can_make_ice(&*host, level, n) {
            Some("minecraft:ice")
        } else {
            None
        };
        if let Some(state) = to.and_then(|b| host.block_state_id(b)) {
            let _ = level.set_block(host, n, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
        }
    }
    // canMakeMoreSnowOrIceAround: the eight cells around it on its own layer.
    for x in -1..=1 {
        for z in -1..=1 {
            if x == 0 && z == 0 {
                continue;
            }
            let n = [pos[0] + x, pos[1], pos[2] + z];
            if can_make_snow(&*host, level, n) || can_make_ice(&*host, level, n) {
                return true;
            }
        }
    }
    false
}

/// The game's `random_tick_speed` (3 by default): random ticks a section gets each tick.
fn random_tick_speed(host: &dyn Host, level: LevelRef) -> i32 {
    match level.game_rule(host, "minecraft:random_tick_speed") {
        Ok(Some(GameRuleValue::Int(n))) => n,
        _ => 3,
    }
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    // Rocket fuel.
    let fuel = st(|s| std::mem::take(&mut s.fuel));
    for (dim, pos) in fuel {
        if let Some(level) = host.level(&dim) {
            check_fuel(host, level, pos);
        }
    }
    // Vapor of levity: every tickRate * 10 (10 ticks) while it can make more.
    let vapor: Vec<((String, Pos), i64)> = st(|s| s.vapor.iter().map(|(k, v)| (k.clone(), *v)).collect());
    for ((dim, pos), due) in vapor {
        let Some(level) = host.level(&dim) else { continue };
        let now = level.game_time(&*host).unwrap_or(0);
        if now < due {
            continue;
        }
        let more = vapor_update(host, level, pos);
        st(|s| {
            if more {
                s.vapor.insert((dim.clone(), pos), now + 10);
            } else {
                s.vapor.remove(&(dim.clone(), pos));
            }
        });
    }
    // Fire water over bedrock: its random ticks (randomTickSpeed in 4096 a tick).
    let fw: Vec<(String, Pos)> = st(|s| s.fire_water.iter().cloned().collect());
    for (dim, pos) in fw {
        let Some(level) = host.level(&dim) else { continue };
        if !level.is_loaded(&*host, pos) {
            continue;
        }
        let below = block_id(&*host, level, [pos[0], pos[1] - 1, pos[2]]);
        if block_id(&*host, level, pos) != FIRE_WATER || !crate::infinity::is_infinite_block(&below) {
            st(|s| s.fire_water.remove(&(dim.clone(), pos)));
            continue;
        }
        if rnd_int(4096) < random_tick_speed(&*host, level) {
            crate::infinity::fire_water_tick(host, level, &dim, pos);
        }
    }
    // Nutrient distillation (NutrientDistillation.onEntityCollidedWithBlock).
    let fed = st(|s| std::mem::take(&mut s.fed));
    for (id, dim) in fed {
        let Some(level) = host.level(&dim) else { continue };
        let time = level.game_time(&*host).unwrap_or(0);
        if time % nutrient_delay() != 0 || st(|s| s.last_boost.get(&id) == Some(&time)) {
            continue;
        }
        let Some(e) = u32::try_from(id).ok().and_then(|i| host.entity(i)) else { continue };
        let Some(uuid) = e.uuid(host) else { continue };
        if let Some(p) = host.player(uuid) {
            let _ = p.feed(host, 1, 0.1);
            st(|s| s.last_boost.insert(id, time));
        }
    }
    // Insulation: the neighbours of what it took.
    let absorbed = st(|s| std::mem::take(&mut s.absorbed));
    if let Some(air) = host.block_state_id("minecraft:air") {
        for (dim, pos) in absorbed {
            if let Some(level) = host.level(&dim) {
                let _ = level.update_neighbors(host, pos, air, NeighbourUpdate::Neighbours);
            }
        }
    }
    falls_tick(host);
}

/// The fog colour under one of Ender IO's fluids (BlockFluidEnder's fogColor, through Forge's FogColors event).
pub(crate) fn fog_colour(host: &dyn ClientHost, event: &mut ComputeFogColorEvent<'_>) {
    let Some(level) = here(host) else { return };
    let c = event.camera;
    let pos = [c[0].floor() as i32, c[1].floor() as i32, c[2].floor() as i32];
    let Some(text) = level.block_state(host, pos).and_then(|s| host.block_state_string(s)) else { return };
    let block = crate::redstone::block_of(&text);
    let Some((_, colour)) = FLUIDS.iter().find(|(f, c)| *f == block && *c != 0) else { return };
    // Inside the fluid's surface only (the camera can be in the top cell above a lower fluid).
    let height = level.fluid_height_for_camera(host, pos).unwrap_or(1.0);
    if c[1] - f64::from(pos[1]) > f64::from(height) {
        return;
    }
    *event.rgb = rgb(*colour);
}

// ---- Dark steel ladder

#[mod_api::sunrise_part]
impl BlockPart for Ladder {
    /// The climber is in a dark steel ladder: remembered for its next travel (both sides, as the climb is predicted).
    fn is_ladder(&self, context: &dyn LoopContext, event: &mut IsLadderEvent) {
        if event.ladder {
            let client = matches!(context.side(), LoopSide::Client);
            st(|s| s.climbing.insert((client, event.entity)));
        }
    }
}

/// The extra climb a dark steel ladder gives to a velocity (BlockDarkSteelLadder.onEntityCollidedWithBlock: a move of
/// `darkSteelLadderSpeedBoost` in the direction the player climbs at 0.1 or more).
pub(crate) fn ladder_boost(vy: f64) -> f64 {
    let boost = ladder_speed_boost();
    if vy >= 0.1 { boost } else if vy <= -0.1 { -boost } else { 0.0 }
}

/// `living_travel`: a player climbing a dark steel ladder moves 0.06 more this tick (only up: see the module doc).
pub(crate) fn living_travel(context: &dyn LoopContext, event: &mut LivingTravelEvent<'_>) {
    if event.kind != "minecraft:player" || !matches!(event.mode, TravelMode::Air) {
        return;
    }
    let client = matches!(context.side(), LoopSide::Client);
    if !st(|s| s.climbing.remove(&(client, event.entity))) {
        return;
    }
    let boost = ladder_boost(event.velocity[1]);
    if boost > 0.0 {
        event.velocity[1] += boost;
    }
}

// ---- Reinforced obsidian

#[mod_api::sunrise_part]
impl BlockPart for Obsidian {
    /// canEntityDestroy: not the wither, nor its skulls.
    fn can_entity_destroy(&self, host: &dyn Host, event: &mut CanEntityDestroyEvent) -> Option<bool> {
        let kind = event.entity.kind(host).and_then(|k| k.id(host).map(|s| s.as_str().to_owned()))?;
        matches!(kind.as_str(), "minecraft:wither" | "minecraft:wither_skull").then_some(false)
    }

    /// onBlockExploded does nothing and canDropFromExplosion is false: no explosion takes it. 26.3 removes every
    /// block an explosion reaches, so the resistance is made too high for any (bedrock's 3,600,000).
    fn explosion_resistance(&self, _level: &dyn LevelHost, _event: &mut ExplosionResistanceEvent<'_>) -> Option<f32> {
        Some(3_600_000.0)
    }

    /// getPushReaction: BLOCK.
    fn piston_push_reaction(&self, _event: &mut PistonPushReactionEvent) -> Option<PushReaction> {
        Some(PushReaction::Immoveable)
    }

    /// randomDisplayTick: a dark dust a quarter of the time (machineParticlesEnabled).
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        if config::bool(k::PERSONAL_MACHINE_PARTICLES_ENABLED) && event.random.next_float() < 0.25 {
            side_dust(host, pa(event.pos), &OBSIDIAN_COLOURS, &mut *event.random);
        }
    }
}

// ---- Industrial insulation

/// Whether the state at `pos` is a fluid block (BlockFluidBase, or water's or lava's material): a block that is its
/// fluid's own block (a waterlogged block is not).
fn is_fluid_block(level: &dyn LevelHost, pos: Pos) -> bool {
    let Some(fluid) = level.fluid_state(pos).filter(|f| !f.is_empty()) else { return false };
    let _ = fluid;
    let Some(state) = level.block_state(pos) else { return false };
    // A LiquidBlock: its `level` property and no `waterlogged` one.
    level.state_string(state).is_some_and(|t| t.contains("level=") && !t.contains("waterlogged"))
}

/// BlockIndustrialInsulation.absorb: a breadth-first sweep from `pos`, 6 steps out, every fluid block set to air
/// (flags 2) until more than 64 are gone; their neighbours hear it after (the server tick).
fn absorb(level: &mut dyn LevelWriteHost, dim: &str, pos: Pos) {
    let Some(air) = level.block_state_id("minecraft:air") else { return };
    let mut queue = std::collections::VecDeque::from([(pos, 0)]);
    let mut taken = Vec::new();
    while let Some((p, depth)) = queue.pop_front() {
        for face in 0..6 {
            let n = step(p, face);
            if is_fluid_block(&*level, n) {
                level.set_block(n, air, BlockUpdateFlags::CLIENTS);
                taken.push(n);
                if depth < 6 {
                    queue.push_back((n, depth + 1));
                }
            }
        }
        if taken.len() > 64 {
            break;
        }
    }
    if !taken.is_empty() {
        st(|s| s.absorbed.extend(taken.into_iter().map(|p| (dim.to_owned(), p))));
    }
}

#[mod_api::sunrise_part]
impl BlockPart for Insulation {
    fn on_place(&self, level: &mut dyn LevelWriteHost, event: &mut OnPlaceEvent) {
        absorb(level, &dim_of(&event.dimension), pa(event.pos));
    }

    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        absorb(level, &dim_of(&event.dimension), pa(event.pos));
    }
}

// ---- Falling machines (EntityFallingMachine)

/// A falling machine's block, placed or with a neighbour changed: its tick in 10 (onBlockAdded / neighborChanged
/// scheduleUpdate with Block.tickRate 10).
pub(crate) fn machine_touched(dim: &str, pos: Pos, block: &str, now: Option<i64>) {
    if !falls(block) {
        return;
    }
    let due = now.map_or(i64::MIN, |t| t + 10);
    st(|s| {
        s.falls.entry((dim.to_owned(), pos)).or_insert(due);
    });
}

/// BlockFalling.canFallThrough: air, fire, a liquid or a replaceable block.
fn can_fall_through(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let id = block_id(host, level, pos);
    is_air(&id)
        || id == "minecraft:fire"
        || level.fluid_state(host, pos).is_some_and(|f| !f.is_empty()) && is_fluid_block_at(host, level, pos)
        || block_tagged(host, level, pos, "minecraft:replaceable")
}

fn is_fluid_block_at(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let id = block_id(host, level, pos);
    matches!(id.as_str(), "minecraft:water" | "minecraft:lava") || FLUIDS.iter().any(|(f, _)| *f == id)
}

fn falls_tick(host: &mut dyn ServerHost) {
    let due: Vec<((String, Pos), i64)> = st(|s| s.falls.iter().map(|(k, v)| (k.clone(), *v)).collect());
    for ((dim, pos), at) in due {
        let Some(level) = host.level(&dim) else {
            st(|s| s.falls.remove(&(dim.clone(), pos)));
            continue;
        };
        let now = level.game_time(&*host).unwrap_or(0);
        if at == i64::MIN {
            st(|s| s.falls.insert((dim.clone(), pos), now + 10));
            continue;
        }
        if now < at {
            continue;
        }
        st(|s| s.falls.remove(&(dim.clone(), pos)));
        fall(host, level, &dim, pos);
    }
    // The machines in flight: where each landed gets its contents (or its dropped item does).
    let flying: Vec<(u32, (String, ItemStack, [f64; 3], String))> = st(|s| s.falling.iter().map(|(k, v)| (*k, v.clone())).collect());
    for (id, (dim, stack, last, block)) in flying {
        if let Some(e) = host.entity(id)
            && e.is_alive(&*host) == Some(true)
        {
            if let Some(p) = e.position(&*host) {
                st(|s| {
                    if let Some(v) = s.falling.get_mut(&id) {
                        v.2 = p;
                    }
                });
            }
            continue;
        }
        st(|s| s.falling.remove(&id));
        let Some(level) = host.level(&dim) else { continue };
        landed(host, level, &dim, last, &block, stack);
    }
}

/// AbstractMachineBlock.checkFallable: air (or what a falling block passes) under it and above the world's floor.
fn fall(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos) {
    let Some(state) = level.block_state(&*host, pos) else { return };
    let Some(text) = host.block_state_string(state) else { return };
    let block = crate::redstone::block_of(&text).to_owned();
    if !falls(&block) {
        return;
    }
    let min_y = level.height(&*host).map_or(-64, |h| h.0);
    let below = [pos[0], pos[1] - 1, pos[2]];
    if below[1] < min_y || !can_fall_through(&*host, level, below) {
        return;
    }
    // The machine's item with its contents and settings, as a break makes it; its slots are emptied.
    let Some(stack) = crate::take_drop(host, level, pos, &block) else { return };
    let c = centre(pos);
    let spawned = level.spawn_falling_block(host, state, [c[0], f64::from(pos[1]), c[2]], [0.0; 3], {
        let mut f = Falling::default();
        f.drop_item = true;
        f.hurts = true;
        f
    });
    let Ok(Some(entity)) = spawned else {
        // No falling block: the item stays where the machine was.
        let _ = level.spawn_item(host, c[0], c[1], c[2], stack, 10);
        return;
    };
    if let Some(air) = host.block_state_id("minecraft:air") {
        let _ = level.set_block(host, pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
    st(|s| s.falling.insert(entity.id(), (dim.to_owned(), stack, c, block)));
}

/// The falling machine is gone: placed where it landed (its contents go in on its first tick, as a placed item's do),
/// or dropped as its plain item (that item gets the contents back), or lost (the void), as in Java.
fn landed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, at: [f64; 3], block: &str, stack: ItemStack) {
    let base = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
    for dy in [0, 1, -1] {
        let p = [base[0], base[1] + dy, base[2]];
        if block_id(&*host, level, p) == block {
            crate::machine::with_state(|s| s.placing.insert((dim.to_owned(), p), (stack.clone(), f32::NAN)));
            return;
        }
    }
    let item = item_key(block);
    let mut candidates = Vec::new();
    let _ = level.visit_entities_in(&*host, [at[0] - 1.5, at[1] - 1.5, at[2] - 1.5], [at[0] + 1.5, at[1] + 1.5, at[2] + 1.5], &mut |en| {
        candidates.push(en);
        std::ops::ControlFlow::Continue(())
    });
    for en in candidates {
        let Some(ie) = host.item_entity(en) else { continue };
        let Some(s) = ie.with_stack(&*host, |v| v.project()).flatten() else { continue };
        if Some(s.item()) == item && custom_data(&s).is_none() {
            let _ = ie.set_stack(host, Some(stack.clone()));
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rocket_fuel_column() {
        // A source three high: its own 2.0, then 0.5, 0.525, 0.55125 up the column.
        let b = fuel_blasts([0, 10, 0], 3, true);
        assert_eq!(b.len(), 4);
        assert_eq!(b[0], ([0, 10, 0], 2.0));
        assert_eq!(b[1], ([0, 10, 0], 0.5));
        assert!((b[2].1 - 0.525).abs() < 1e-6 && b[2].0 == [0, 11, 0]);
        assert!((b[3].1 - 0.55125).abs() < 1e-6 && b[3].0 == [0, 12, 0]);
        // A tall column caps at 7.
        let tall = fuel_blasts([0, 0, 0], 200, false);
        assert_eq!(tall.len(), 200);
        assert!((tall[199].1 - 7.0).abs() < 1e-6);
    }

    #[test]
    fn fluid_touch_numbers() {
        assert_eq!(touch_effects(HOOTCH), &[("nausea", 150, 0)]);
        assert_eq!(touch_effects(SUNSHINE), &[("levitation", 50, 0), ("glowing", 1200, 0)]);
        assert_eq!(touch_effects(CLOUD_SEED_CONCENTRATED), &[("blindness", 40, 0)]);
        assert_eq!(touch_effects(ROCKET_FUEL), &[("jump_boost", 150, 3)]);
        assert!(touch_effects(NUTRIENT).is_empty());
        assert_eq!(fire_odds_of(HOOTCH), Some((60, 1)));
        assert_eq!(fire_odds_of(ROCKET_FUEL), Some((60, 0)));
        assert_eq!(fire_odds_of(FIRE_WATER), Some((60, 0)));
        assert_eq!(fire_odds_of(VAPOR), None);
    }

    #[test]
    fn vapor_neighbours() {
        // Up and down never turn the corner.
        assert_eq!(vapor_neighbour([0, 0, 0], 1, true), [0, 1, 0]);
        // North, then east (rotateY).
        assert_eq!(vapor_neighbour([0, 0, 0], 2, true), [1, 0, -1]);
        assert_eq!(vapor_neighbour([0, 0, 0], 2, false), [0, 0, -1]);
        // West, then north.
        assert_eq!(vapor_neighbour([0, 0, 0], 4, true), [-1, 0, -1]);
    }

    #[test]
    fn ladder_numbers() {
        assert_eq!(ladder_boost(0.1176), 0.06);
        assert_eq!(ladder_boost(0.05), 0.0);
        assert_eq!(ladder_boost(-0.2), -0.06);
    }

    #[test]
    fn gaussian_is_centred() {
        let n = 20_000;
        let mean: f64 = (0..n).map(|_| rnd_gaussian()).sum::<f64>() / f64::from(n);
        assert!(mean.abs() < 0.05, "{mean}");
    }
}
