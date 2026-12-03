//! The charges (base/block/charge): the confusion, concussion and ender charges, TNT-like blocks whose primed entity
//! (EntityPrimedCharge) goes off with its own effect instead of an explosion.
//!
//! The blocks are TNT (their template): lit, or set off by a blast, the game primes them as TNT. The primed TNT that
//! joins at a charge's place is taken as that charge's (it is drawn as the charge's block, `block_state`), and when
//! it would explode the explosion is cancelled (`explosion_start`) and the charge's effect runs (ICharge.explode):
//! - confusion: the blast sound, nausea II for the players within 6 blocks (300 ticks at the centre, less farther:
//!   BlockConfusionCharge.explodeEffect, which Java ran on each client; the server applies it here), a huge
//!   explosion's particles and 100 spell particles of the effect's colour;
//! - ender: every living thing within 6 blocks is teleported up to 64 blocks away (RandomTeleportUtil: 15 tries, on
//!   ground, clear of blocks and liquid; 15% an endermite; the fall damage 5, 1 for a small mob), the portal particles;
//! - concussion: both.

use crate::config;
use crate::obelisk::{inhibited, pkey};
use crate::util::*;
use mod_api::*;
use std::sync::Mutex;

pub(crate) const CHARGES: [&str; 3] = ["enderio:confusion_charge", "enderio:concussion_charge", "enderio:ender_charge"];

/// BlockConfig: confusingChargeRange, confusingChargeEffectDuration, enderChargeRange.
fn confusion_range() -> f64 { config::f64(config::k::CONFUSION_RANGE) }
fn confusion_duration() -> f64 { config::f64(config::k::CONFUSION_DURATION) }
fn ender_range() -> f64 { config::f64(config::k::ENDER_RANGE) }
/// MobEffects.CONFUSION's colour.
const NAUSEA_RGB: u32 = 0x551D4A;

#[derive(Default)]
struct State {
    /// Charges being primed: (level, block, kind, game time).
    priming: Vec<(String, Pos, usize, i64)>,
    /// Primed charges: (level, entity id, kind, its look set).
    primed: Vec<(String, u32, usize, bool)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

static NAUSEA: std::sync::OnceLock<EffectKey> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = NAUSEA.set(r.effect_key("minecraft:nausea"));
    register_blocks(r);
}

fn charge_at(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<usize> {
    let id = level.block(host, pos)?.id(host)?.to_owned();
    CHARGES.iter().position(|c| *c == id)
}

fn now(host: &dyn Host, level: LevelRef) -> i64 {
    level.game_time(host).unwrap_or(0)
}

/// `tnt_primed`: a charge being lit (onBlockDestroyedByPlayer with the explode state, a fire, a signal).
pub(crate) fn primed(host: &mut dyn ServerHost, event: &TntPrimedEvent) {
    let Some(level) = level_of_here(&*host) else { return };
    let Some(kind) = charge_at(&*host, level, event.pos) else { return };
    let dim = host.dimension().to_owned();
    let t = now(&*host, level);
    st(|s| s.priming.push((dim, event.pos, kind, t)));
}

/// `on_block_exploded`: a charge set off by a blast (onBlockExploded: a short fuse).
pub(crate) fn exploded(host: &mut dyn ServerHost, event: &OnBlockExplodedEvent<'_>) {
    let Some(id) = host.block_state_string(event.state) else { return };
    let block = id.split('[').next().unwrap_or("").to_owned();
    let Some(kind) = CHARGES.iter().position(|c| *c == block) else { return };
    let Some(level) = level_of_here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let t = now(&*host, level);
    st(|s| s.priming.push((dim, pa(event.pos), kind, t)));
}

fn level_of_here(host: &dyn Host) -> Option<LevelRef> {
    host.level(host.dimension())
}

/// `entity_join_level`: a primed TNT where a charge is being primed is that charge.
pub(crate) fn joined(host: &dyn Host, event: &EntityJoinLevelEvent<'_>) {
    if event.loaded_from_disk || event.kind != "minecraft:tnt" {
        return;
    }
    let t = host.level(event.dimension).and_then(|l| l.game_time(host)).unwrap_or(0);
    let id = event.subject.id();
    st(|s| {
        s.priming.retain(|p| p.3 >= t - 1);
        let at = event.pos;
        if let Some(i) = s.priming.iter().position(|p| {
            p.0 == event.dimension && (at[0] - (f64::from(p.1[0]) + 0.5)).abs() < 0.01 && (at[1] - f64::from(p.1[1])).abs() < 0.01 && (at[2] - (f64::from(p.1[2]) + 0.5)).abs() < 0.01
        }) {
            let p = s.priming.remove(i);
            s.primed.push((p.0, id, p.2, false));
        }
    });
}

/// The server tick: the primed charges look like their block; the gone ones are forgotten.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let list = st(|s| std::mem::take(&mut s.primed));
    let mut keep = Vec::new();
    for (dim, id, kind, shown) in list {
        let Some(e) = host.entity(id) else { continue };
        if e.is_alive(&*host) != Some(true) {
            continue;
        }
        if !shown {
            let mut state = Compound::new();
            ss(&mut state, "Name", CHARGES[kind]);
            let mut nbt = Compound::new();
            sc(&mut nbt, "block_state", state);
            let _ = e.merge_nbt(host, nbt);
        }
        keep.push((dim, id, kind, true));
    }
    st(|s| s.primed.extend(keep));
}

/// `explosion_start`: a primed charge's explosion is replaced by its effect.
pub(crate) fn explosion(host: &mut dyn ServerHost, event: &ExplosionStartEvent<'_>) -> Flow {
    let Some(src) = event.explosion.source else { return Flow::Continue };
    let id = src.id();
    let Some((dim, _, kind, _)) = st(|s| {
        let i = s.primed.iter().position(|p| p.1 == id)?;
        Some(s.primed.remove(i))
    }) else {
        return Flow::Continue;
    };
    let Some(level) = host.level(&dim) else { return Flow::Cancel };
    let at = src.position(&*host).unwrap_or(event.explosion.center);
    match kind {
        0 => confusion(host, level, at),
        1 => {
            confusion(host, level, at);
            ender(host, level, &dim, at, false);
        }
        _ => ender(host, level, &dim, at, true),
    }
    Flow::Cancel
}

fn rnd(host: &mut dyn ServerHost, level: LevelRef) -> f64 {
    level_random(host, level, |r| r.next_double()).unwrap_or(0.5)
}

fn gauss(host: &mut dyn ServerHost, level: LevelRef) -> f64 {
    level_random(host, level, |r| r.next_gaussian()).unwrap_or(0.0)
}

/// The nausea of a player `dist_sq` from the centre: ceil(300 x e^(1 - d²/r²) / e) ticks, none at the range.
pub(crate) fn confusion_ticks(dist_sq: f64) -> Option<i32> {
    let max = confusion_range() * confusion_range();
    if dist_sq >= max {
        return None;
    }
    let scale = (1.0 - dist_sq / max).exp() / std::f64::consts::E;
    Some((confusion_duration() * scale).ceil() as i32)
}

fn confusion(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3]) {
    let pitch = 1.4 + ((rnd(host, level) - rnd(host, level)) * 0.2) as f32;
    level.play_sound(host, "minecraft:entity.generic.explode", at, SoundSource::Blocks, 3.0, pitch, None);
    let r = confusion_range();
    let mut players = Vec::new();
    let _ = level.visit_entities_in(&*host, [at[0] - r, at[1] - r, at[2] - r], [at[0] + r, at[1] + r, at[2] + r], &mut |e| {
        players.push(e);
        std::ops::ControlFlow::Continue(())
    });
    for e in players {
        if kind_id(&*host, e).as_deref() != Some("minecraft:player") {
            continue;
        }
        let Some(p) = e.position(&*host) else { continue };
        let d = (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2);
        if let (Some(ticks), Some(key), Some(l)) = (confusion_ticks(d), NAUSEA.get().copied(), host.living(e)) {
            let _ = l.add_effect(host, &ActiveEffect::new(key, ticks, 1, false, true, true));
        }
    }
    if let Some(k) = pkey("minecraft:explosion_emitter") {
        let _ = level.send_particles(host, &ParticleOptions::simple(k), None, at, [0.0; 3], 0.0, 1);
    }
    if let Some(k) = pkey("minecraft:instant_effect") {
        let c = NAUSEA_RGB;
        let rgba = [((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0, 1.0];
        let _ = level.send_particles(host, &ParticleOptions::colored(k, rgba), None, at, [2.5, 2.5, 2.5], 1.0, 100);
    }
}

fn kind_id(host: &dyn Host, e: EntityRef) -> Option<String> {
    e.kind(host).and_then(|k| k.id(host)).map(|n| n.as_str().to_owned())
}

fn ender(host: &mut dyn ServerHost, level: LevelRef, dim: &str, at: [f64; 3], huge: bool) {
    let p1 = 1.4 + ((rnd(host, level) - rnd(host, level)) * 0.2) as f32;
    let p2 = 1.0 + ((rnd(host, level) - rnd(host, level)) * 0.2) as f32;
    level.play_sound(host, "minecraft:entity.generic.explode", at, SoundSource::Blocks, 1.0, p1, None);
    level.play_sound(host, "minecraft:entity.enderman.teleport", at, SoundSource::Blocks, 2.0, p2, None);
    if huge && let Some(k) = pkey("minecraft:explosion_emitter") {
        let _ = level.send_particles(host, &ParticleOptions::simple(k), None, at, [0.0; 3], 0.0, 1);
    }
    if let Some(k) = pkey("minecraft:portal") {
        let _ = level.send_particles(host, &ParticleOptions::simple(k), None, at, [1.0, 1.0, 1.0], 1.0, 100);
    }
    let r = ender_range();
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, [at[0] - r, at[1] - r, at[2] - r], [at[0] + r, at[1] + r, at[2] + r], &mut |e| {
        found.push(e);
        std::ops::ControlFlow::Continue(())
    });
    for e in found {
        if host.living(e).is_some() {
            teleport_randomly(host, level, dim, e, 64.0);
        }
    }
}

/// RandomTeleportUtil.teleportEntity(world, entity, false, true, range).
fn teleport_randomly(host: &mut dyn ServerHost, level: LevelRef, dim: &str, e: EntityRef, range: f64) {
    let Some(orig) = e.position(&*host) else { return };
    let Some([lo, hi]) = e.bounding_box(&*host) else { return };
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    let oy = orig[1].clamp(1.0, 255.0);
    let clear = |host: &dyn Host, x: f64, y: f64, z: f64| {
        let bb = [x - w / 2.0, y, z - w / 2.0, x + w / 2.0, y + h, z + w / 2.0];
        level.has_collisions(host, bb) == Some(false) && !liquid(host, level, &bb)
    };
    let ground = |host: &dyn Host, x: f64, y: f64, z: f64| {
        let (bx, by, bz) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
        by > 1 && level.has_collisions(host, [f64::from(bx), f64::from(by - 1), f64::from(bz), f64::from(bx) + 1.0, f64::from(by), f64::from(bz) + 1.0]) == Some(true)
    };
    for _ in 0..15 {
        let x = orig[0] + gauss(host, level) * range;
        let mut y = -1.0;
        let mut guard = 0;
        while y < 1.1 && guard < 100 {
            y = oy + gauss(host, level) * (range / 2.0);
            guard += 1;
        }
        let z = orig[2] + gauss(host, level) * range;
        y = y.floor() + 0.05;
        while y >= 2.0 && (!ground(&*host, x, y, z) || !clear(&*host, x, y, z)) {
            y -= 1.0;
        }
        if y < 2.0 || !clear(&*host, x, y, z) {
            continue;
        }
        // The EnderTeleportEvent it posts: an inhibitor stops it.
        if inhibited(Some(dim), orig, [x, y, z]) {
            continue;
        }
        let spawning = level.game_rule(&*host, "minecraft:spawn_mobs").ok().flatten().is_none_or(|v| v != GameRuleValue::Bool(false))
            && level.game_rule(&*host, "minecraft:do_mob_spawning").ok().flatten().is_none_or(|v| v != GameRuleValue::Bool(false));
        if rnd(host, level) < 0.15 && spawning && kind_id(&*host, e).as_deref() != Some("minecraft:endermite") {
            let _ = level.summon(host, "minecraft:endermite", orig, Compound::new());
        }
        let _ = e.stop_riding(host);
        let _ = e.eject_passengers(host);
        let small = host.living(e).and_then(|l| l.max_health(&*host)).is_some_and(|m| m < 10.0);
        // TRAVEL_SOURCE_BLOCK at both ends: this port has no travel sounds (the travel system is not ported), the
        // enderman teleport stands in.
        if e.teleport_to(host, [x, y, z], None) {
            let _ = e.reset_fall_distance(host);
            let _ = e.hurt(host, "minecraft:fall", if small { 1.0 } else { 5.0 }, None, None);
            level.play_sound(host, "minecraft:entity.enderman.teleport", orig, SoundSource::Blocks, 1.0, 1.0, None);
            level.play_sound(host, "minecraft:entity.enderman.teleport", [x, y, z], SoundSource::Blocks, 1.0, 1.0, None);
        }
        return;
    }
}

fn liquid(host: &dyn Host, level: LevelRef, b: &[f64; 6]) -> bool {
    for x in b[0].floor() as i32..b[3].ceil() as i32 {
        for y in b[1].floor() as i32..b[4].ceil() as i32 {
            for z in b[2].floor() as i32..b[5].ceil() as i32 {
                if level.fluid_state(host, [x, y, z]).is_some_and(|f| f.amount > 0) {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn nausea_by_distance() {
        assert_eq!(super::confusion_ticks(0.0), Some(300));
        assert!(super::confusion_ticks(35.0).is_some_and(|t| t < 120));
        assert_eq!(super::confusion_ticks(36.0), None);
    }
}

/// The charge blocks' Part: a blast sets them off (onBlockExploded).
pub(crate) struct ChargeBlock;

pub(crate) fn register_blocks(r: &mut dyn Registrar) {
    for c in CHARGES {
        let k = r.block_key(c);
        r.block_part(k, ChargeBlock);
    }
}

#[mod_api::sunrise_part]
impl BlockPart for ChargeBlock {
    fn on_block_exploded(&self, host: &mut dyn ServerHost, event: &mut OnBlockExplodedEvent<'_>) {
        exploded(host, event);
    }
}
