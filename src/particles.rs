//! The machines' randomDisplayTick (AbstractMachineBlock, BlockSagMill, BlockStirlingGenerator,
//! BlockCombustionGenerator, BlockZombieGenerator): smoke, a lava drip and bubbles while the block shows `active`,
//! drawn from the block's own `animate_tick` (ClientLevel.animateTick picks the blocks and the random).

use crate::util::*;
use mod_api::*;
use std::sync::OnceLock;

struct Particles {
    smoke: ParticleKey,
    lava: ParticleKey,
    bubble_pop: ParticleKey,
    spell: ParticleKey,
}

static KEYS: OnceLock<Particles> = OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Particles {
        smoke: r.particle_key("minecraft:smoke"),
        lava: r.particle_key("minecraft:lava"),
        bubble_pop: r.particle_key("minecraft:bubble_pop"),
        spell: r.particle_key("minecraft:effect"),
    });
}

/// The machines whose block draws Java's display tick (the others' randomDisplayTick draws nothing).
const MACHINES: [&str; 17] = [
    "simple_powered_furnace", "simple_alloy_smelter", "alloy_smelter", "enhanced_alloy_smelter", "simple_sag_mill", "sag_mill",
    "enhanced_sag_mill", "simple_stirling_generator", "stirling_generator", "vat", "enhanced_vat", "soul_binder", "slice_and_splice",
    "painting_machine", "combustion_generator", "enhanced_combustion_generator", "zombie_generator",
];
const ZOMBIES: [&str; 3] = ["zombie_generator", "franken_zombie_generator", "ender_generator"];

/// A machine block's display tick on the client.
pub(crate) fn animate_tick(host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
    // PersonalConfig.machineParticlesEnabled (the client's own option).
    if !crate::config::bool(crate::config::k::PERSONAL_MACHINE_PARTICLES_ENABLED) {
        return;
    }
    let Some(k) = KEYS.get() else { return };
    let Some(state) = host.block_state_string(event.state) else { return };
    let (id, props) = state.split_once('[').unwrap_or((state.as_str(), ""));
    let Some(path) = id.strip_prefix("enderio:") else { return };
    if !MACHINES.contains(&path) && !ZOMBIES.contains(&path) {
        return;
    }
    let prop = |name: &str| props.trim_end_matches(']').split(',').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| v));
    if prop("active") != Some("true") {
        return;
    }
    let (fx, fz) = match prop("facing").unwrap_or("north") {
        "south" => (0.0, 1.0),
        "west" => (-1.0, 0.0),
        "east" => (1.0, 0.0),
        _ => (0.0, -1.0),
    };
    let pos = pa(event.pos);
    let [x, y, z] = pos.map(f64::from);
    let r = &mut *event.random;
    let add = |host: &mut dyn ClientHost, key: ParticleKey, at: [f64; 3], v: [f64; 3]| {
        let _ = host.add_particle(&ParticleOptions::simple(key), at, v);
    };
    if path.ends_with("sag_mill") {
        // BlockSagMill: three puffs out of the front.
        for _ in 0..3 {
            let (mut px, mut pz) = (x + 0.5 + fx * 0.51, z + 0.5 + fz * 0.51);
            let py = y + f64::from(r.next_float()) * 0.8 + 0.1;
            let (mut vx, mut vz) = (0.0, 0.0);
            if fx != 0.0 {
                pz += f64::from(r.next_float()) * 0.8 - 0.4;
                vx = fx * 0.05;
            } else {
                px += f64::from(r.next_float()) * 0.8 - 0.4;
                vz = fz * 0.05;
            }
            add(host, k.smoke, [px, py, pz], [vx, 0.0, vz]);
        }
        return;
    }
    if path.ends_with("stirling_generator") {
        // BlockStirlingGenerator: two puffs at the front's base, and a lava drip now and then when lava-fired.
        let lava = host
            .block_entity(event.level, pos)
            .and_then(|b| b.data(&*host))
            .is_some_and(|n| gi(&n, "isLavaFired", 0) != 0);
        for _ in 0..2 {
            let (mut px, mut pz) = (x + 0.5 + fx * 0.6, z + 0.5 + fz * 0.6);
            let (mut vx, mut vz) = (0.0, 0.0);
            if fx != 0.0 {
                pz += f64::from(r.next_float()) * 0.9 - 0.45;
                vx = fx * 0.05;
            } else {
                px += f64::from(r.next_float()) * 0.9 - 0.45;
                vz = fz * 0.05;
            }
            if lava && r.next_int_bound(40) == 0 {
                add(host, k.lava, [px, y + 0.1, pz], [0.0; 3]);
            }
            add(host, k.smoke, [px, y + 0.1, pz], [vx, 0.0, vz]);
        }
        return;
    }
    if ZOMBIES.contains(&path) {
        // BlockZombieGenerator: one display tick in three, two bubbles rising from the base (Ender IO's BubbleFX,
        // drawn with vanilla's bubble pop, which lives out of water).
        if r.next_int_bound(3) == 0 {
            for _ in 0..2 {
                let px = x + 0.5 + f64::from(r.next_float()) * 0.6 - 0.3;
                let pz = z + 0.5 + f64::from(r.next_float()) * 0.6 - 0.3;
                add(host, k.bubble_pop, [px, y + 0.1, pz], [0.0, 0.05, 0.0]);
            }
        }
        return;
    }
    if path.ends_with("combustion_generator") {
        // BlockCombustionGenerator: puffs over the top, one cluster of two (the enhanced one three of five).
        let enhanced = path.starts_with("enhanced");
        let (clusters, puffs) = if enhanced { (3, 5) } else { (1, 2) };
        let top = if enhanced { 1.6875 } else { 1.0 };
        for _ in 0..clusters {
            let cx = x + 0.5 + f64::from(r.next_float()) * 0.5 - 0.25;
            let cz = z + 0.5 + f64::from(r.next_float()) * 0.5 - 0.25;
            for _ in 0..puffs {
                let px = cx + f64::from(r.next_float()) * 0.1 - 0.05;
                let pz = cz + f64::from(r.next_float()) * 0.1 - 0.05;
                add(host, k.smoke, [px, y + top, pz], [0.0, 0.02, 0.0]);
            }
        }
        return;
    }
    if path.ends_with("vat") {
        // BlockVat: 2 to 5 near-white puffs out of the front at 0.7 high, drifting forwards and down.
        let px = x + 0.5 + fx * 0.6;
        let pz = z + 0.5 + fz * 0.6;
        let vx = (r.next_double() * 0.075 + 0.025) * fx;
        let vz = (r.next_double() * 0.075 + 0.025) * fz;
        // Java tints them 0.8-1.0 white (setRBGColorF); vanilla smoke is drawn as it is.
        for _ in 0..r.next_int_bound(4) + 2 {
            add(host, k.smoke, [px, y + 0.7, pz], [vx, -0.06, vz]);
        }
        return;
    }
    if path == "soul_binder" {
        // BlockSoulBinder: two blue spell particles near the top's +x +z corner, rising at half speed.
        for _ in 0..2 {
            let ox = -0.2 - f64::from(r.next_float()) * 0.6;
            let oy = -0.1 + f64::from(r.next_float()) * 0.2;
            let oz = -0.2 - f64::from(r.next_float()) * 0.6;
            let _ = host.add_particle(&ParticleOptions::colored(k.spell, [0.2, 0.2, 0.8, 1.0]), [x + 1.0 + ox, y + 1.0 + oy, z + 1.0 + oz], [0.0; 3]);
        }
        return;
    }
    // AbstractMachineBlock.randomDisplayTick: four puffs near the top's +x +z corner.
    for _ in 0..4 {
        let ox = -0.2 - f64::from(r.next_float()) * 0.6;
        let oy = -0.1 + f64::from(r.next_float()) * 0.2;
        let oz = -0.2 - f64::from(r.next_float()) * 0.6;
        add(host, k.smoke, [x + 1.0 + ox, y + 1.0 + oy, z + 1.0 + oz], [0.0; 3]);
    }
}
