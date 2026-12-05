//! Grains of Infinity made in the world and the Infinity blocks (base/material/material/MaterialCraftingHandler,
//! InfinityConfig, BlockFluidEio.FireWater, base/block/infinity/BlockInfinity).
//!
//! - **Fire on bedrock** (`inWorldCraftingFireEnabled`): a fire lit on bedrock (InfinityConfig `infiniteBlocks`) is
//!   remembered with the time it may first die (`fireMinAge`, 260 ticks); when it goes out on its own after that
//!   (its block becomes air), it drops the `enderio:infinity` loot (`enderio:infinity/<below's id>` first) as burning
//!   items that don't burn up, with a firework blast each (`makesSound`). With the fire tick rule off a fire never
//!   dies, so a due fire is put out (one a tick). Only in the overworld (`enableInDimensions` = {0}).
//! - **Fire Water on bedrock** (`inWorldCraftingFireWaterEnabled`): each random tick rolls `enderio:infinityfluid`
//!   (world_fx.rs gives the random ticks).
//! - **Infinity blocks** (`infinity_block`, `compressed_`, `double_compressed_`: Java's LEVEL 0, 1, 2), falling blocks
//!   (the gravel template): touching a liquid on any side but the bottom, placed or on a neighbour update, they break
//!   up into 9, 81 or 729 Grains of Infinity (handfuls of 1 to count / 5, at most 64); an entity falling on one breaks
//!   it up with the chance (level + 1) x distance / 10 (and falls 3 blocks less hard); with (level + 1) x 30% an
//!   endermite comes out; the break effect plays. Their dark sparks (randomDisplayTick) are drawn on the client.
//!
//! Not 1:1: rain breaking them up (BlockInfinity.fillWithRain, (level + 1) x 2.5% a rain tick) needs a precipitation
//! hook. TODO(sunrise): `Block.handlePrecipitation` as a block part hook. The falling-dust particle under a hanging
//! block is not drawn (vanilla's falling block draws its own while it hangs over air).
//! Grains dropped by the infinity fog's creatures are in fog.rs.

use crate::config::{self, k};
use crate::util::*;
use crate::world_fx::{rnd, rnd_int};
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// InfinityConfig.fireMinAge (260 ticks).
fn fire_min_age() -> i64 {
    config::int(k::INFINITY_POWDER_FIRE_MIN_AGE)
}
/// MaterialCraftingHandler.LOOT_TABLE and FireWater.LOOT_TABLE.
pub(crate) const TABLE_FIRE: &str = "enderio:infinity";
pub(crate) const TABLE_FLUID: &str = "enderio:infinityfluid";
const POWDER: &str = "enderio:grains_of_infinity";
/// InfinityConfig.isEnabledInDimension: `enableInAllDimensions`, or the dimension's numeric id (0 overworld, -1 nether, 1
/// end; a full dimension id also goes) in `enableInDimensions` (the overworld by default).
pub(crate) fn enabled_in_dimension(dim: &str) -> bool {
    if config::bool(k::INFINITY_POWDER_ENABLE_IN_ALL_DIMENSIONS) {
        return true;
    }
    let number = match dim {
        "minecraft:overworld" => Some("0"),
        "minecraft:the_nether" => Some("-1"),
        "minecraft:the_end" => Some("1"),
        _ => None,
    };
    config::list(k::INFINITY_POWDER_ENABLE_IN_DIMENSIONS).iter().any(|d| Some(d.trim()) == number || d.trim() == dim)
}
const BLOCKS: [&str; 3] = ["enderio:infinity_block", "enderio:compressed_infinity_block", "enderio:double_compressed_infinity_block"];
/// BlockInfinity.COLS (the sparks' colours).
const COLOURS: [u32; 5] = [65_793, 1_118_481, 2_236_962, 3_355_443, 16_777_215];

/// InfinityConfig.infiniteBlocks.
pub(crate) fn is_infinite_block(id: &str) -> bool {
    config::list(k::INFINITY_POWDER_INFINITE_BLOCKS).iter().any(|b| b.strip_prefix("block:").unwrap_or(b) == id)
}

pub(crate) fn level_of_block(id: &str) -> Option<i32> {
    BLOCKS.iter().position(|b| *b == id).map(|i| i as i32)
}

/// The Grains a broken-up block gives (9, 81 or 729).
pub(crate) fn grains(level: i32) -> u32 {
    match level {
        1 => 81,
        2 => 729,
        _ => 9,
    }
}

/// BlockInfinity.breakup's handfuls: `clamp(nextInt(max(count / 5, 1)), 1, min(count, 64))` until none are left.
pub(crate) fn handfuls(mut count: u32, mut next_int: impl FnMut(i32) -> i32) -> Vec<u32> {
    let mut out = Vec::new();
    while count > 0 {
        let n = (next_int((count / 5).max(1) as i32).max(0) as u32).clamp(1, count.min(64));
        count -= n;
        out.push(n);
    }
    out
}

/// The loot table Java tries first: `<table>/<below's registry name, ':' as '/'>`, other characters made safe.
pub(crate) fn sub_table(table: &str, below: &str) -> String {
    let name: String = below.replace(':', "/").chars().map(|c| if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '/' { c } else { '_' }).collect();
    format!("{table}/{name}")
}

pub(crate) struct Infinity;

pub(crate) fn register(r: &mut dyn Registrar) {
    for id in BLOCKS {
        let k = r.block_key(id);
        r.block_part(k, Infinity);
    }
}

#[derive(Default)]
struct State {
    /// Fires on bedrock: (level, pos) -> the game time from which their death drops the loot.
    fires: HashMap<(String, Pos), i64>,
    /// neighbor_notify's reports (level, pos, is fire), for the server tick.
    notes: Vec<(String, Pos, bool)>,
    /// Infinity blocks to break up: (level, pos, base chance).
    breakups: Vec<(String, Pos, f32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

fn block_id(host: &dyn Host, level: LevelRef, pos: Pos) -> String {
    level.block(host, pos).and_then(|b| b.id(host).map(str::to_owned)).unwrap_or_default()
}

/// MaterialCraftingHandler.on(NeighborNotifyEvent): a block at `pos` tells its neighbours it changed (the work is done
/// on the server tick).
pub(crate) fn neighbor_notify(level: &dyn LevelHost, event: &NeighborNotifyEvent) {
    let dim = event.dimension.key().id();
    if !config::bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_FIRE_ENABLED) || !enabled_in_dimension(dim) {
        return;
    }
    let fire = level.state_block(event.state) == Some("minecraft:fire");
    let pos = pa(event.pos);
    let known = !fire && st(|s| !s.fires.is_empty() && s.fires.contains_key(&(dim.to_owned(), pos)));
    if fire || known {
        st(|s| s.notes.push((dim.to_owned(), pos, fire)));
    }
}

/// Whether the fire tick rule lets fires burn out (doFireTick; 26.3's fire spread radius, 0 = off).
fn fire_ticks(host: &dyn Host, level: LevelRef) -> bool {
    match level.game_rule(host, "minecraft:fire_spread_radius_around_player") {
        Ok(Some(GameRuleValue::Int(n))) => return n != 0,
        Ok(Some(GameRuleValue::Bool(b))) => return b,
        _ => {}
    }
    !matches!(level.game_rule(host, "minecraft:do_fire_tick"), Ok(Some(GameRuleValue::Bool(false))))
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let notes = st(|s| std::mem::take(&mut s.notes));
    for (dim, pos, fire) in notes {
        let Some(level) = host.level(&dim) else { continue };
        let now = level.game_time(&*host).unwrap_or(0);
        let below = block_id(&*host, level, [pos[0], pos[1] - 1, pos[2]]);
        if fire && is_infinite_block(&below) {
            st(|s| {
                if s.fires.len() > 100 {
                    let big = s.fires.len() > 500;
                    s.fires.retain(|_, due| !big && *due >= now);
                }
                s.fires.entry((dim.clone(), pos)).or_insert(now + fire_min_age());
            });
        } else if let Some(due) = st(|s| s.fires.remove(&(dim.clone(), pos))) {
            let air = matches!(block_id(&*host, level, pos).as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air");
            if air && is_infinite_block(&below) && now > due {
                spawn_powder(host, level, pos, TABLE_FIRE);
            }
        }
    }
    // onWorldTick: with fire ticks off, one due fire is put out a tick.
    let fires: Vec<((String, Pos), i64)> = st(|s| s.fires.iter().map(|(k, v)| (k.clone(), *v)).collect());
    if let Some((first_dim, _)) = fires.first().map(|f| f.0.clone())
        && let Some(level) = host.level(&first_dim)
        && !fire_ticks(&*host, level)
        && config::bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_ENABLED)
        && enabled_in_dimension(&first_dim)
    {
        let now = level.game_time(&*host).unwrap_or(0);
        for ((dim, pos), due) in fires {
            if dim != first_dim || now <= due {
                continue;
            }
            if block_id(&*host, level, pos) == "minecraft:fire" {
                if let Some(air) = host.block_state_id("minecraft:air") {
                    let _ = level.set_block(host, pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
                }
            } else {
                st(|s| s.fires.remove(&(dim.clone(), pos)));
            }
            break;
        }
    }
    let breakups = st(|s| std::mem::take(&mut s.breakups));
    for (dim, pos, chance) in breakups {
        if let Some(level) = host.level(&dim) {
            breakup(host, level, pos, chance);
        }
    }
}

/// FireWater.randomTick over bedrock (world_fx.rs calls it): the fluid's own roll.
pub(crate) fn fire_water_tick(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos) {
    if config::bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_FIRE_WATER_ENABLED) && enabled_in_dimension(dim) {
        spawn_powder(host, level, pos, TABLE_FLUID);
    }
}

/// MaterialCraftingHandler.spawnInfinityPowder: the loot at a random spot of the cell, burning (10 s) but not burnt
/// (`attackEntityFrom(inFire, -100)`: fire immune here), with its pickup delay and a firework blast each.
pub(crate) fn spawn_powder(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, table: &str) {
    let below = block_id(&*host, level, [pos[0], pos[1] - 1, pos[2]]);
    let c = centre(pos);
    let sub = sub_table(table, &below);
    let rolled = match level.roll_loot(host, &sub, c, None, None) {
        Ok(Some(v)) => v,
        _ => match level.roll_loot(host, table, c, None, None) {
            Ok(Some(v)) => v,
            _ => return,
        },
    };
    for stack in rolled {
        if stack.count() == 0 {
            continue;
        }
        let at = [
            f64::from(pos[0]) + f64::from(rnd() * 0.5 + 0.25),
            f64::from(pos[1]) + f64::from(rnd() * 0.5 + 0.25),
            f64::from(pos[2]) + f64::from(rnd() * 0.5 + 0.25),
        ];
        if let Ok(Some(e)) = level.spawn_item(host, at[0], at[1], at[2], stack, 10) {
            let _ = e.set_fire_immunity(host, true);
            let _ = e.set_remaining_fire_ticks(host, 200);
        }
        if config::bool(k::INFINITY_POWDER_MAKES_SOUND) {
            level.play_sound(host, "minecraft:entity.firework_rocket.blast", c, SoundSource::Blocks, 1.0, rnd() * 0.4 + 0.8, None);
        }
    }
}

/// BlockInfinity.breakup: with chance (level + 1) x `base`, the block goes, its grains drop and maybe an endermite.
fn breakup(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, base: f32) {
    let Some(state) = level.block_state(&*host, pos) else { return };
    let Some(l) = level_of_block(&block_id(&*host, level, pos)) else { return };
    if rnd() >= (l + 1) as f32 * base {
        return;
    }
    let Some(air) = host.block_state_id("minecraft:air") else { return };
    let _ = level.set_block(host, pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    let _ = level.block_break_effect(host, pos, state);
    for n in handfuls(grains(l), rnd_int) {
        if let Some(s) = new_stack(POWDER, n) {
            let _ = level.pop_resource(host, pos, s);
        }
    }
    if rnd() < (l + 1) as f32 * 0.3 {
        // CapturedMob.doSpawn(world, pos.down(), UP): standing on the cell below's top.
        let c = centre(pos);
        let _ = level.spawn_mob(host, "minecraft:endermite", [c[0], f64::from(pos[1]), c[2]], SpawnReason::MobSummoned);
    }
}

/// tryTouchWater: a liquid on any side but the bottom.
fn touches_liquid(level: &dyn LevelHost, pos: Pos) -> bool {
    (1..6).any(|face| level.fluid_state(step(pos, face)).is_some_and(|f| !f.is_empty()))
}

fn queue_breakup(dim: &LevelDimension, pos: Pos, chance: f32) {
    let d = dim.key().id().to_owned();
    st(|s| s.breakups.push((d, pos, chance)));
}

#[mod_api::sunrise_part]
impl BlockPart for Infinity {
    /// onBlockAdded: tryTouchWater.
    fn on_place(&self, level: &mut dyn LevelWriteHost, event: &mut OnPlaceEvent) {
        let pos = pa(event.pos);
        if touches_liquid(&*level, pos) {
            queue_breakup(&event.dimension, pos, 1.0);
        }
    }

    /// neighborChanged: tryTouchWater.
    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        let pos = pa(event.pos);
        if touches_liquid(&*level, pos) {
            queue_breakup(&event.dimension, pos, 1.0);
        }
    }

    /// onFallenUpon: a chance of fall distance / 10 (times the level + 1) to break up, the faller then landing 3 blocks
    /// softer.
    fn fall_on(&self, level: &mut dyn LevelRandomHost, event: &mut FallOnEvent<'_>) {
        let Some(l) = level.state_block(event.state).and_then(level_of_block) else { return };
        let chance = event.distance as f32 / 10.0;
        if rnd() < (l + 1) as f32 * chance {
            // Rolled here; the break is made on the server tick with a sure roll.
            let dim = event.dimension.to_owned();
            let pos = pa(event.pos);
            st(|s| s.breakups.push((dim, pos, 1.0)));
            event.distance = (event.distance - 3.0).max(0.0);
        }
    }

    /// randomDisplayTick: (level + 1) x 25% a coloured spark on a free side.
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        let Some(text) = host.block_state_string(event.state) else { return };
        let Some(l) = level_of_block(crate::redstone::block_of(&text)) else { return };
        if event.random.next_float() < (l + 1) as f32 * 0.25 {
            crate::world_fx::side_dust(host, pa(event.pos), &COLOURS, &mut *event.random);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakup_counts() {
        assert_eq!(grains(0), 9);
        assert_eq!(grains(1), 81);
        assert_eq!(grains(2), 729);
        // With the largest draws, handfuls never pass 64 and always add up.
        for count in [9, 81, 729] {
            let h = handfuls(count, |b| b - 1);
            assert_eq!(h.iter().sum::<u32>(), count);
            assert!(h.iter().all(|n| (1..=64).contains(n)));
            let low = handfuls(count, |_| 0);
            assert_eq!(low.len() as u32, count);
        }
        assert_eq!(level_of_block("enderio:compressed_infinity_block"), Some(1));
        assert_eq!(level_of_block("minecraft:gravel"), None);
    }

    #[test]
    fn defaults_match_the_old_constants() {
        assert_eq!(fire_min_age(), 260);
        assert!(is_infinite_block("minecraft:bedrock") && !is_infinite_block("minecraft:stone"));
        assert!(enabled_in_dimension("minecraft:overworld") && !enabled_in_dimension("minecraft:the_nether"));
        assert!(config::bool(k::INFINITY_POWDER_MAKES_SOUND) && config::bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_ENABLED));
    }

    #[test]
    fn sub_tables() {
        assert_eq!(sub_table("enderio:infinity", "minecraft:bedrock"), "enderio:infinity/minecraft/bedrock");
        assert_eq!(sub_table("enderio:infinityfluid", "mod:Weird-Block"), "enderio:infinityfluid/mod/_eird__lock");
    }
}
