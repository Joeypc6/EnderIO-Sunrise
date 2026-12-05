//! The power group's machines on the machine framework (`machine.rs`): the buffers (TileBuffer), the impulse hopper
//! (TileImpulseHopper), the lava heat exchanger (TileLavaGenerator) and the power monitors (TilePowerMonitor), with
//! their screens (GuiBuffer, GuiImpulseHopper, GuiLavaGenerator, GuiPowerMonitor). The framework calls in here for
//! these kinds; capacitors, energy, side IO, redstone modes and the kept item data are the framework's.

use crate::config;
use crate::machine::*;
use crate::machines2;
use crate::recipes::*;
use crate::ui::{self, button, fill, icon, inside, power_bar, rft, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const ITEM_BUFFER: &str = "enderio:item_buffer";
pub(crate) const POWER_BUFFER: &str = "enderio:power_buffer";
pub(crate) const OMNI_BUFFER: &str = "enderio:omni_buffer";
pub(crate) const CREATIVE_BUFFER: &str = "enderio:creative_buffer";
pub(crate) const HOPPER: &str = "enderio:impulse_hopper";
pub(crate) const LAVA_GEN: &str = "enderio:lava_heat_exchanger";
pub(crate) const MONITOR: &str = "enderio:power_monitor";
pub(crate) const ADV_MONITOR: &str = "enderio:advanced_power_monitor";

/// The framework kinds this module answers for.
pub(crate) fn ours(m: &Mach) -> bool {
    matches!(m.kind, Kind::Buffer | Kind::Hopper | Kind::LavaGen | Kind::Monitor)
}

// ---- Data slots of these screens (the framework's 0..18 and the tank's 50.. stay)

const P_A: usize = 19;
const P_B: usize = 20;
const P_C: usize = 21;
const P_D: usize = 22;
const P_E: usize = 23; // 2

// ---- Buttons (checked on the server)

const B_HOPPER_GHOST: i32 = 500; // + slot x 4 + action (0 left, 1 right, 2 wheel up, 3 wheel down)
const B_HOPPER_LOCK: i32 = 530; // + 0 / 1
const B_MON_ENGINE: i32 = 600; // + 0 / 1
const B_MON_START: i32 = 700; // + percent 0..100
const B_MON_STOP: i32 = 900; // + percent 0..100

// ======== Buffers (TileBuffer, BufferType)

/// BufferType: (hasInventory, hasPower, isCreative).
pub(crate) fn buffer_type(m: &Mach) -> (bool, bool, bool) {
    match m.id {
        ITEM_BUFFER => (true, false, false),
        POWER_BUFFER => (false, true, false),
        OMNI_BUFFER => (true, true, false),
        _ => (true, true, true),
    }
}

pub(crate) fn has_power(m: &Mach) -> bool {
    m.kind != Kind::Buffer || buffer_type(m).1
}

fn creative(m: &Mach) -> bool {
    m.kind == Kind::Buffer && buffer_type(m).2
}

/// getMaxIO: the intake key at the capacitor (the creative one's own key, FIXED).
fn max_io(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    c.int(&m.key("intake"), &cap_data(e, m))
}

/// getMaxInput / getMaxOutput: 0 without a capacitor.
pub(crate) fn max_input(e: &Fields, m: &Mach) -> i32 {
    if raw_cap(e, m).none { 0 } else { gi(&e.nbt, "maxIn", 0).max(0) }
}

fn max_output(e: &Fields, m: &Mach) -> i32 {
    if raw_cap(e, m).none { 0 } else { gi(&e.nbt, "maxOut", 0).max(0) }
}

/// The buffer's max energy (getMaxEnergyStored: none without power).
pub(crate) fn buffer_capacity(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    if has_power(m) { max_energy(c, e, m) } else { 0 }
}

/// initMaxIO: a fresh buffer starts at the max I/O both ways; a value that was at the max follows the max when the
/// capacitor changes; both stay in 0..=max. Without a capacitor nothing changes (the getters answer 0). Java keeps
/// the "was at max" marks in memory only (a reload with a value of 0 put it back to the max); here they are saved.
fn init_io(c: &Caches, e: &mut Fields, m: &Mach) {
    if raw_cap(e, m).none {
        return;
    }
    let max = max_io(c, e, m);
    if !has(&e.nbt, "maxIn") {
        si(&mut e.nbt, "maxIn", max);
        si(&mut e.nbt, "maxOut", max);
        si(&mut e.nbt, "hz_iomax", max);
        return;
    }
    let last = gi(&e.nbt, "hz_iomax", max);
    for k in ["maxIn", "maxOut"] {
        let mut v = gi(&e.nbt, k, 0);
        if v == last && last != max {
            v = max;
        }
        si(&mut e.nbt, k, v.clamp(0, max));
    }
    si(&mut e.nbt, "hz_iomax", max);
}

/// setIO (PacketBufferIO), clamped by initMaxIO.
fn set_io(c: &Caches, e: &mut Fields, m: &Mach, input: Option<i32>, output: Option<i32>) {
    if raw_cap(e, m).none {
        return;
    }
    let max = max_io(c, e, m);
    if let Some(v) = input {
        si(&mut e.nbt, "maxIn", v.clamp(0, max));
    }
    if let Some(v) = output {
        si(&mut e.nbt, "maxOut", v.clamp(0, max));
    }
    let k = gi(&e.nbt, "hz_settings", 0) + 1;
    si(&mut e.nbt, "hz_settings", k);
}

/// TileBuffer.processTasks: with the redstone check passed and energy stored, up to getMaxOutput goes to the
/// neighbours (PowerDistributor); the creative buffer keeps its energy.
fn buffer_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    let (_, power, creative) = buffer_type(m);
    if !power {
        set_energy(e, 0, 0);
        return;
    }
    let max = max_energy(c, e, m);
    if creative {
        set_energy(e, max / 2, max);
    }
    init_io(c, e, m);
    let stored = energy(e);
    if passed && stored > 0 {
        let sent = distribute(host, level, pos, e, max_output(e, m).min(stored));
        if !creative {
            set_energy(e, stored - sent, max);
        }
    }
}

// ======== The impulse hopper (TileImpulseHopper)

const HOPPER_SLOTS: usize = 6;

/// The ghost slots ("items"): full stacks with their counts, by slot.
pub(crate) fn ghosts(host: &dyn Host, n: &Compound) -> Vec<Option<ItemStack>> {
    let mut out = vec![None; HOPPER_SLOTS];
    for t in glist(n, "ghost") {
        let Tag::Compound(c) = t else { continue };
        let slot = gi(c, "Slot", -1);
        if (0..HOPPER_SLOTS as i32).contains(&slot) {
            out[slot as usize] = stack_from_nbt(host, c);
        }
    }
    out
}

fn set_ghosts(host: &dyn Host, n: &mut Compound, g: &[Option<ItemStack>]) {
    let list: Vec<Tag> = g
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let mut c = stack_to_nbt(host, s.as_ref()?);
            si(&mut c, "Slot", i as i32);
            Some(Tag::Compound(c))
        })
        .collect();
    n.insert(js("ghost"), Tag::List(list.into()));
}

fn locked(n: &Compound) -> bool {
    gi(n, "outputLocked", 0) != 0
}

/// checkInputSlot: a ghost, an input of its item with at least the ghost's count.
fn check_input(ghost: Option<&ItemStack>, input: Option<&ItemStack>) -> bool {
    matches!((ghost, input), (Some(g), Some(i)) if g.same_item(i) && g.count() <= i.count())
}

/// checkOutputSlot: an empty output, or one the ghost's count still fits on (unless the output is locked).
fn check_output(host: &dyn Host, ghost: Option<&ItemStack>, output: Option<&ItemStack>, locked: bool) -> bool {
    match (ghost, output) {
        (_, None) => true,
        (Some(g), Some(o)) => g.is_stackable_with(o) && o.count() + g.count() <= max_stack(host, o) && !locked,
        _ => false,
    }
}

/// useEnergy(key): the key's use at the capacitor, taken only when all of it is there.
fn use_energy(e: &mut Fields, amount: i32) -> bool {
    let stored = energy(e);
    if amount <= stored {
        let max = i32::MAX;
        set_energy(e, stored - amount, max);
        true
    } else {
        false
    }
}

/// TileImpulseHopper.processTasks: every ceil(20 / speed) ticks, with redstone and the use energy taken, each ghost
/// slot whose input holds its count and whose output has room moves the ghost's count over, all or none; then the
/// use again and the per-item use for every item moved.
fn hopper_tick(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, m: &Mach, passed: bool) {
    let cap = raw_cap(e, m);
    let speed = c.int(&m.key("speed"), &cap);
    if speed <= 0 {
        return;
    }
    let interval = (20.0 / f64::from(speed)).ceil() as i32;
    let use_tick = c.int(&m.key("use"), &cap);
    if !(work(e, interval.max(1)) && passed && use_energy(e, use_tick)) {
        return;
    }
    let g = ghosts(&*host, &e.nbt);
    let lock = locked(&e.nbt);
    let mut needed = 0i32;
    let mut any = false;
    for slot in 0..HOPPER_SLOTS {
        let Some(gs) = g[slot].as_ref() else { continue };
        if !check_input(Some(gs), e.items[slot].as_ref()) || !check_output(&*host, Some(gs), e.items[slot + 6].as_ref(), lock) {
            return;
        }
        any = true;
        needed += gs.count() as i32;
    }
    let per_item = c.int(&m.key("use_item"), &cap);
    if !any || per_item * needed > energy(e) {
        return;
    }
    for slot in 0..HOPPER_SLOTS {
        let (Some(gs), Some(input)) = (g[slot].clone(), e.items[slot].clone()) else { continue };
        let n = gs.count();
        e.items[slot + 6] = match e.items[slot + 6].take() {
            Some(mut out) => {
                let _ = out.grow(n);
                Some(out)
            }
            None => with_count(&input, n),
        };
        e.items[slot] = with_count(&input, input.count().saturating_sub(n));
    }
    use_energy(e, use_tick);
    for _ in 0..needed {
        use_energy(e, per_item);
    }
}

/// A ghost slot clicked (GhostSlotHandler, setUpdateServer): the server's own cursor decides.
fn ghost_click(host: &dyn Host, e: &mut Fields, slot: usize, action: i32, carried: &Option<ItemStack>) {
    let mut g = ghosts(host, &e.nbt);
    let existing = g[slot].clone();
    let limit = 64u32;
    let hand = carried.as_ref();
    let next = match action {
        0 => match (hand, existing) {
            (None, _) => None,
            (Some(h), None) => with_count(h, h.count().min(limit)),
            (Some(h), Some(x)) if x.is_stackable_with(h) => {
                if x.count() < max_stack(host, &x) && x.count() < limit { with_count(&x, x.count() + 1) } else { Some(x) }
            }
            (Some(h), Some(_)) => with_count(h, h.count().min(limit)),
        },
        1 => match (hand, existing) {
            (None, _) => None,
            (Some(h), None) => with_count(h, 1),
            (Some(h), Some(x)) if x.is_stackable_with(h) => with_count(&x, x.count().saturating_sub(1)),
            (Some(h), Some(_)) => with_count(h, 1),
        },
        2 => existing.map(|x| if x.count() < max_stack(host, &x) && x.count() < limit { with_count(&x, x.count() + 1) } else { Some(x) }).unwrap_or(None),
        _ => existing.and_then(|x| with_count(&x, x.count().saturating_sub(1))),
    };
    g[slot] = next;
    set_ghosts(host, &mut e.nbt, &g);
}

// ======== The lava heat exchanger (TileLavaGenerator, LavaGenConfig)

fn heat_gain() -> i32 { config::i32(config::k::LAVAGEN_HEAT_GAIN) }
fn heat_loss_passive() -> i32 { config::i32(config::k::LAVAGEN_HEAT_LOSS_PASSIVE) }
fn heat_loss_active() -> i32 { config::i32(config::k::LAVAGEN_HEAT_LOSS_ACTIVE) }
fn max_heat_factor() -> i32 { config::i32(config::k::LAVAGEN_MAX_HEAT_FACTOR) }
/// useVanillaBurnTime: a lava bucket's 20,000 ticks (the fixed number when on; off, Java asks the furnace's fuel table,
/// which gives a lava bucket the same 20,000).
fn lava_burn() -> i32 {
    // Both branches of Java's `useVanillaBurnTime ? 20000 : fuel table` are 20,000 on 26.3.
    let _vanilla = config::bool(config::k::LAVAGEN_USE_VANILLA_BURN_TIME);
    20000
}
fn evaporates_water() -> f32 { config::f32(config::k::LAVAGEN_ACTIVE_COOLING_EVAPORATES_WATER) }
fn liquefies_ice() -> f32 { config::f32(config::k::LAVAGEN_ACTIVE_COOLING_LIQUEFIES_ICE) }
fn min_efficiency() -> f32 { config::f32(config::k::LAVAGEN_MIN_EFFICIENCY) }
fn overheat() -> f32 { config::f32(config::k::LAVAGEN_OVERHEAT_THRESHOLD) }
fn output_amount() -> i32 { config::i32(config::k::LAVAGEN_OUTPUT_AMOUNT) }
const OUTPUTS: [&str; 3] = ["minecraft:cobblestone", "minecraft:stone", "minecraft:obsidian"];
/// LavaGenConfig.cobbleEnabled, stoneEnabled, obsidianEnabled: the outputs in OUTPUTS' order.
fn output_enabled(slot: usize) -> bool {
    config::bool([config::k::LAVAGEN_OUTPUT_COBBLE_ENABLED, config::k::LAVAGEN_OUTPUT_STONE_ENABLED, config::k::LAVAGEN_OUTPUT_OBSIDIAN_ENABLED][slot])
}
const WATER_K: f32 = 300.0;
const LAVA_K: f32 = 1300.0;

fn max_heat() -> i32 {
    lava_burn() * max_heat_factor()
}

fn heat_ratio(e: &Fields) -> f32 {
    gi(&e.nbt, "heat", 0) as f32 / max_heat() as f32
}

/// getHeatFactor.
fn heat_factor(e: &Fields) -> f32 {
    min_efficiency().max(1.0 - heat_ratio(e))
}

/// getHeatDisplayValue in kelvin: water's temperature to lava's by the heat.
fn heat_kelvin(e: &Fields) -> f32 {
    WATER_K + (LAVA_K - WATER_K) * heat_ratio(e)
}

/// getPowerGenPerTick.
fn lava_gen_per_tick(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    if raw_cap(e, m).none { 0 } else { ((power_use(c, e, m) as f32 * heat_factor(e)) as i32).max(1) }
}

/// isOutputFull: the first output that isn't empty and is full.
fn output_full(host: &dyn Host, e: &Fields) -> bool {
    for s in 0..3 {
        match e.items.get(s).cloned().flatten() {
            None => return false,
            Some(st) if st.count() >= max_stack(host, &st) => return true,
            _ => {}
        }
    }
    false
}

fn rand_int(host: &mut dyn ServerHost, level: LevelRef, bound: i32) -> i32 {
    level_random(host, level, |r| r.next_int_bound(bound)).unwrap_or(0)
}

fn rand_float(host: &mut dyn ServerHost, level: LevelRef) -> f32 {
    level_random(host, level, |r| r.next_float()).unwrap_or(0.5)
}

fn add_points(e: &mut Fields, key: &str, n: i32) {
    let v = gi(&e.nbt, key, 0) + n;
    si(&mut e.nbt, key, v);
}

/// What a neighbour's fluid answers to drain(1000, false): a handler's first fluid, or a world fluid (a source gives
/// a bucket, a flowing one nothing; Forge's fluid block wrapper). (fluid, amount, from a handler).
fn cooling_fluid(host: &mut dyn ServerHost, level: LevelRef, at: Pos, side: usize) -> Option<(Option<(String, i32)>, bool)> {
    if let Some(cap) = level.capability(host, &FLUIDS, at, Some(FACES[side])) {
        for i in 0..cap.size(host) {
            let n = cap.amount(host, i);
            if n == 0 {
                continue;
            }
            let Some(r) = cap.resource(host, i) else { continue };
            let id = r.fluid().key().and_then(|k| k.id(&*host).map(str::to_owned));
            return Some((id.map(|f| (f, n.min(1000) as i32)), true));
        }
        return Some((None, true));
    }
    let fs = level.fluid_state(&*host, at)?;
    if fs.amount == 0 {
        return None;
    }
    let id = fs.fluid.id(&*host).map(str::to_owned)?;
    Some((fs.source.then_some((id, 1000)), false))
}

fn extinguish_fx(host: &mut dyn ServerHost, level: LevelRef, at: Pos, n: i32, top: bool) {
    let r = rand_float(host, level) - rand_float(host, level);
    let c = centre(at);
    level.play_sound(host, "minecraft:block.fire.extinguish", c, SoundSource::Blocks, 0.5, 2.6 + r * 0.8, None);
    if let Some(key) = KEYS.get().map(|k| k.large_smoke) {
        for _ in 0..n {
            let p = [
                f64::from(at[0]) + f64::from(rand_float(host, level)),
                f64::from(at[1]) + if top { 1.0 } else { f64::from(rand_float(host, level)) },
                f64::from(at[2]) + f64::from(rand_float(host, level)),
            ];
            let _ = level.send_particles(host, &ParticleOptions::simple(key), None, p, [0.0; 3], 0.0, 1);
        }
    }
}

/// doActiveCooling: one neighbour a tick, in turn; a colder fluid or ice takes heat and decides what the lava
/// turns into.
fn active_cooling(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields) {
    if gi(&e.nbt, "heat", 0) <= 0 {
        return;
    }
    let side = (gi(&e.nbt, "hz_cool", 0) + 1) % 6;
    si(&mut e.nbt, "hz_cool", side);
    let at = step(pos, side as usize);
    let Some(block) = level.block(&*host, at).map(|b| b.id(&*host).unwrap_or_default().to_owned()) else { return };
    let heat_k = heat_kelvin(e);
    let lose = |e: &mut Fields| {
        let h = (gi(&e.nbt, "heat", 0) - heat_loss_active()).max(0);
        si(&mut e.nbt, "heat", h);
    };
    if let Some((fluid, handler)) = cooling_fluid(host, level, at, opposite(side as usize)) {
        let Some((f, amount)) = fluid else { return };
        let temp = machines2::temperature(&f) as f32;
        if temp >= heat_k {
            return;
        }
        let factor = amount as f32 / 1000.0;
        let points = (heat_loss_active() as f32 * factor).floor() as i32;
        lose(e);
        if f == "minecraft:water" {
            if heat_k > 373.15 && rand_float(host, level) < evaporates_water() {
                // drain(amount, true): the handler's water, or the source block.
                if handler {
                    if let (Some(cap), Some(k)) = (level.capability(host, &FLUIDS, at, Some(FACES[opposite(side as usize)])), host.fluid_key(&f)) {
                        let res = FluidResource::of(&FluidStack::new(k, 1));
                        let want = amount as u32;
                        let _ = host.transaction(|h, tx| Ok::<u32, ()>(cap.extract(h, tx, &res, want).unwrap_or(0)));
                    }
                } else if let Some(air) = host.block_state_id("minecraft:air") {
                    let _ = level.set_block(host, at, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
                }
                extinguish_fx(host, level, at, 8, false);
                add_points(e, "stonePoints", points);
            } else {
                add_points(e, "cobblePoints", points);
            }
        } else if temp < 273.15 {
            add_points(e, "obsidianPoints", points);
        } else {
            add_points(e, "cobblePoints", points);
        }
        return;
    }
    if matches!(block.as_str(), "minecraft:ice" | "minecraft:packed_ice" | "minecraft:frosted_ice") {
        lose(e);
        add_points(e, "obsidianPoints", heat_loss_active());
        if rand_float(host, level) < liquefies_ice() {
            // doesWaterVaporize (the Nether's ultrawarm): the ice is gone; else it melts to water.
            let nether = host.dimension() == "minecraft:the_nether";
            let to = if nether { "minecraft:air" } else { "minecraft:water" };
            if let Some(s) = host.block_state_id(to) {
                let _ = level.set_block(host, at, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
            extinguish_fx(host, level, at, if nether { 8 } else { 4 }, !nether);
        }
    }
}

/// doGenOutput: per 1000 mB used, the block of the most points (cobble, obsidian, stone), merged into its slot.
fn gen_output(host: &dyn Host, e: &mut Fields) {
    while gi(&e.nbt, "lavaUsed", 0) >= output_amount() {
        let (cob, sto, obs) = (gi(&e.nbt, "cobblePoints", 0), gi(&e.nbt, "stonePoints", 0), gi(&e.nbt, "obsidianPoints", 0));
        let slot = if cob > sto && cob > obs {
            si(&mut e.nbt, "cobblePoints", 0);
            0
        } else if obs > sto {
            si(&mut e.nbt, "obsidianPoints", 0);
            2
        } else {
            si(&mut e.nbt, "stonePoints", 0);
            1
        };
        if !output_enabled(slot) {
            // Java `continue`s without using the lava; with every point gone it would pick the disabled stone
            // forever, so stop there instead (the lava waits).
            if slot == 1 && ["cobblePoints", "stonePoints", "obsidianPoints"].iter().all(|p| gi(&e.nbt, *p, 0) <= 0) {
                break;
            }
            continue;
        }
        let Some(stack) = new_stack(OUTPUTS[slot], 1) else { break };
        let merged = match e.items[slot].as_mut() {
            None => {
                e.items[slot] = Some(stack);
                true
            }
            Some(old) if old.is_stackable_with(&stack) && old.count() < max_stack(host, old) => {
                let _ = old.grow(1);
                true
            }
            _ => false,
        };
        if !merged {
            break;
        }
        add_points(e, "lavaUsed", -output_amount());
    }
}

/// TileLavaGenerator.processTasks.
fn lava_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    if gi(&e.nbt, "heat", 0) > 0 {
        let h = (gi(&e.nbt, "heat", 0) - heat_loss_passive()).max(0);
        si(&mut e.nbt, "heat", h);
        add_points(e, "cobblePoints", heat_loss_passive());
        active_cooling(host, level, pos, e);
    }
    let max = max_energy(c, e, m);
    if passed && energy(e) < max && !raw_cap(e, m).none && !output_full(&*host, e) {
        let mut burn = gi(&e.nbt, "burnTime", 0);
        if burn > 0 {
            let made = lava_gen_per_tick(c, e, m);
            set_energy(e, energy(e) + made, max);
            burn -= 1;
            let h = (gi(&e.nbt, "heat", 0) + heat_gain()).min(max_heat());
            si(&mut e.nbt, "heat", h);
        }
        let mut tank = machines2::tanks(e, m).into_iter().next().unwrap_or_default();
        if burn <= 0 && tank.amount > 0 {
            tank.remove(1);
            machines2::set_tank(e, m, 0, &tank);
            let per_mb = c.int(&m.key("use"), &raw_cap(e, m)).max(1);
            burn = lava_burn() / 1000 / per_mb;
            add_points(e, "lavaUsed", 1);
            gen_output(&*host, e);
        }
        si(&mut e.nbt, "burnTime", burn);
    }
    if heat_ratio(e) > overheat() && work(e, 20) {
        let dx = rand_int(host, level, 8) - rand_int(host, level, 8);
        let dy = rand_int(host, level, 4) - rand_int(host, level, 4);
        let dz = rand_int(host, level, 8) - rand_int(host, level, 8);
        let at = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
        let air = level.block(&*host, at).is_some_and(|b| matches!(b.id(&*host), Some("minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")));
        if air && let Some(fire) = host.block_state_id("minecraft:fire") {
            let _ = level.set_block(host, at, fire, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
        }
    }
    // transmitEnergy: up to twice the nominal generation.
    let stored = energy(e);
    let can = stored.min(power_use(c, e, m) * 2);
    if can > 0 {
        let sent = distribute(host, level, pos, e, can);
        set_energy(e, stored - sent, max);
    }
}

// ======== The power monitors (TilePowerMonitor, StatCollector)

/// The collectors: (collectTarget, max values): 10 s, 1 m, 10 m, 1 h, 6 h, 24 h, 7 d, and the front's icon.
const COLLECTORS: [(i32, usize); 8] = [(2, 100), (12, 100), (120, 100), (720, 100), (7200, 100), (17280, 100), (120960, 100), (1500, 28)];

/// StatCollector over 6-bit values (StatArray): mins and maxs by position, the ring's position and fill.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stat {
    pub mins: Vec<u8>,
    pub maxs: Vec<u8>,
    pub pos: i32,
    pub count: i32,
}

impl Stat {
    pub(crate) fn new(target: i32) -> Stat {
        Stat { mins: vec![0; 100], maxs: vec![0; 100], pos: -1, count: target }
    }
    /// addValue.
    pub(crate) fn add(&mut self, target: i32, max_values: usize, value: i32) {
        let v = value.clamp(0, 63) as u8;
        if self.count >= target {
            self.pos += 1;
            if self.pos >= max_values as i32 {
                self.pos = 0;
            }
            self.mins[self.pos as usize] = v;
            self.maxs[self.pos as usize] = v;
            self.count = 1;
        } else {
            let p = self.pos.max(0) as usize;
            if v < self.mins[p] {
                self.mins[p] = v;
            }
            if v > self.maxs[p] {
                self.maxs[p] = v;
            }
            self.count += 1;
        }
    }
    /// getValues: oldest first.
    pub(crate) fn values(&self, max_values: usize) -> (Vec<i32>, Vec<i32>) {
        let mut mins = vec![0; 100];
        let mut maxs = vec![0; 100];
        for i in 0..max_values {
            let mut j = i as i32 + self.pos + 1;
            if j >= max_values as i32 {
                j -= max_values as i32;
            }
            let j = j.clamp(0, 99) as usize;
            mins[i] = i32::from(self.mins[j]);
            maxs[i] = i32::from(self.maxs[j]);
        }
        (mins, maxs)
    }
}

fn read_stat(n: &Compound, i: usize) -> Stat {
    let Some(c) = gc(n, &format!("stats{i}")) else { return Stat::new(COLLECTORS[i].0) };
    let mut s = Stat::new(COLLECTORS[i].0);
    let b = gba(c, "v");
    if b.len() == 200 {
        s.mins = b[..100].to_vec();
        s.maxs = b[100..].to_vec();
    }
    s.pos = gi(c, "pos", -1);
    s.count = gi(c, "count", COLLECTORS[i].0);
    s
}

fn write_stat(n: &mut Compound, i: usize, s: &Stat) {
    let mut c = Compound::new();
    let mut b = s.mins.clone();
    b.extend_from_slice(&s.maxs);
    sba(&mut c, "v", b);
    si(&mut c, "pos", s.pos);
    si(&mut c, "count", s.count);
    sc(n, &format!("stats{i}"), c);
}

/// logSrqt2: twice the highest bit, plus one when the next bit is set; 62 / 63 for the int range's top.
pub(crate) fn log_sqrt2(value: i64) -> i32 {
    if value <= 0 {
        return 0;
    }
    if value >= 4_294_967_294 {
        return 63;
    }
    if value >= 2_147_483_647 {
        return 62;
    }
    for i in (0..=30).rev() {
        if value & (1 << i) != 0 {
            if i == 0 {
                return 1;
            }
            return if value & (1 << (i - 1)) != 0 { i * 2 + 1 } else { i * 2 };
        }
    }
    0
}

/// NetworkPowerManager's figures for the monitor's screen (StatData).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct StatData {
    pub conduits: i64,
    pub conduits_max: i64,
    pub banks: i64,
    pub banks_max: i64,
    pub machines: i64,
    pub machines_max: i64,
    pub sent: f32,
    pub received: f32,
}

/// getPowerManager: the energy conduit network of the last face that had one, else the back, else any face.
fn power_net(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields) -> Option<StatData> {
    use crate::conduits::model::{Base, DISABLED, find};
    let dim = host.dimension().to_owned();
    let facing = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)).map_or(2, |s| {
        if s.contains("facing=south") {
            3
        } else if s.contains("facing=west") {
            4
        } else if s.contains("facing=east") {
            5
        } else {
            2
        }
    });
    let last = gi(&e.nbt, "lastConduitConnection", -1);
    let mut order: Vec<usize> = Vec::new();
    if (0..6).contains(&last) {
        order.push(last as usize);
    }
    order.push(opposite(facing));
    order.extend(0..6);
    let mut found = None;
    {
        let _ = level;
        let mut sv = crate::conduits::Sv::here(host)?;
        for d in order {
            let n = step(pos, d);
            let Some(b) = sv.bundle_at(n) else { continue };
            let Some(i) = find(&b, Base::Energy) else { continue };
            if !b[i].has_ext(opposite(d)) || b[i].mode(opposite(d)) == DISABLED {
                continue;
            }
            if let Some(id) = crate::conduits::nets::net_of(&dim, n, Base::Energy) {
                found = Some((d, id));
                break;
            }
        }
        let (d, id) = found?;
        si(&mut e.nbt, "lastConduitConnection", d as i32);
        let info = crate::conduits::nets::nets(|n| {
            n.nets.get(&id).and_then(|x| x.energy.as_ref()).map(|en| {
                let (sent, recv) = en.tracker.averages();
                (en.energy, en.max, en.in_banks, en.max_banks, en.receptors.iter().map(|r| (r.pos, r.d)).collect::<Vec<_>>(), sent, recv)
            })
        })?;
        let (energy, emax, banks, bmax, receptors, sent, recv) = info;
        let mut seen = std::collections::HashSet::new();
        let (mut r, mut rmax) = (0i64, 0i64);
        for (p, d) in receptors {
            let n = step(p, d);
            if seen.insert(n)
                && let Some(cap) = sv.energy_cap(n, opposite(d))
            {
                r += i64::from(cap.amount(sv.host));
                rmax += i64::from(cap.capacity(sv.host));
            }
        }
        Some(StatData { conduits: energy, conduits_max: emax, banks, banks_max: bmax, machines: r, machines_max: rmax, sent, received: recv })
    }
}

fn write_stat_data(n: &mut Compound, s: Option<&StatData>) {
    let mut c = Compound::new();
    if let Some(s) = s {
        sl(&mut c, "pc", s.conduits);
        sl(&mut c, "pcm", s.conduits_max);
        sl(&mut c, "pb", s.banks);
        sl(&mut c, "pbm", s.banks_max);
        sl(&mut c, "pm", s.machines);
        sl(&mut c, "pmm", s.machines_max);
        sf(&mut c, "sent", s.sent);
        sf(&mut c, "recv", s.received);
    }
    sc(n, "hz_statData", c);
}

fn read_stat_data(n: &Compound) -> Option<StatData> {
    let c = gc(n, "hz_statData")?;
    if !has(c, "pcm") {
        return None;
    }
    Some(StatData {
        conduits: gl(c, "pc"),
        conduits_max: gl(c, "pcm"),
        banks: gl(c, "pb"),
        banks_max: gl(c, "pbm"),
        machines: gl(c, "pm"),
        machines_max: gl(c, "pmm"),
        sent: gf(c, "sent", 0.0),
        received: gf(c, "recv", 0.0),
    })
}

/// The monitors' redstone output (getRedstoneLevel), by level and position.
static SIGNALS: Mutex<Option<HashMap<(String, Pos), bool>>> = Mutex::new(None);

pub(crate) fn monitor_signal(dim: &str, pos: Pos) -> i32 {
    let on = SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(dim.to_owned(), pos)).copied()).unwrap_or(false);
    if on { 15 } else { 0 }
}

/// The monitors whose engine control is on (canConnectRedstone), as their last tick saw it.
static ENGINE: Mutex<Option<HashMap<(String, Pos), bool>>> = Mutex::new(None);

pub(crate) fn monitor_engine_on(dim: &str, pos: Pos) -> bool {
    ENGINE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(dim.to_owned(), pos)).copied()).unwrap_or(false)
}

fn set_signal(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, on: bool) {
    let dim = host.dimension().to_owned();
    SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert((dim, pos), on);
    // broadcastSignal: notifyNeighborsOfStateChange.
    if let Some(state) = level.block_state(&*host, pos) {
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
    }
}

pub(crate) fn monitor_removed(dim: &str, pos: Pos) {
    if let Some(m) = SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&(dim.to_owned(), pos));
    }
}

/// TilePowerMonitor.checkProgress (a ContinuousTask: the use every tick), the graph's sync every 150 ticks.
fn monitor_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let want = power_use(c, e, m);
    use_power(c, e, m, want);
    let advanced = m.id == ADV_MONITOR;
    let engine = gi(&e.nbt, "engineControlEnabled", 0) != 0;
    let dim = host.dimension().to_owned();
    ENGINE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert((dim.clone(), pos), engine);
    // The signal after a load (initialized = false): sent again.
    let known = SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains_key(&(dim.clone(), pos)));
    let mut on = gi(&e.nbt, "redStoneOn", 0) != 0;
    if !known {
        set_signal(host, level, pos, on);
    }
    if !(advanced || engine) {
        return;
    }
    let slow = gi(&e.nbt, "hz_slow", 100);
    if slow > 0 {
        si(&mut e.nbt, "hz_slow", slow - 1);
        return;
    }
    let data = power_net(host, level, pos, e);
    if let Some(d) = data {
        if advanced {
            let v = log_sqrt2(d.banks);
            for (i, (target, max_values)) in COLLECTORS.iter().enumerate() {
                let mut s = read_stat(&e.nbt, i);
                s.add(*target, *max_values, v);
                write_stat(&mut e.nbt, i, &s);
            }
        }
        if engine {
            let denom = (d.conduits_max + d.banks_max) as f64;
            let level_full = if denom > 0.0 { (d.conduits + d.banks) as f64 / denom } else { f64::NAN };
            let start = f64::from(gf(&e.nbt, "startLevel", 0.75));
            let stop = f64::from(gf(&e.nbt, "stopLevel", 0.99));
            if level_full < start {
                if !on {
                    on = true;
                    set_signal(host, level, pos, true);
                }
            } else if level_full >= stop && on {
                on = false;
                set_signal(host, level, pos, false);
            }
            si(&mut e.nbt, "redStoneOn", i32::from(on));
        }
    }
    write_stat_data(&mut e.nbt, data.as_ref());
    // PacketPowerMonitorGraph / StatData: what the screen and the front show, to the clients (every 10 ticks while
    // a screen is open, as the screen asked; every 150 for the front).
    let open = with_state(|s| s.open.values().any(|p| *p == pos));
    if (advanced && work(e, 150)) || (open && work(e, 10)) {
        with_sync(|s| {
            s.insert((dim.clone(), pos));
        });
    }
}

/// Positions whose update tag changed this tick, sent at the end of the server tick.
static SYNC: Mutex<Option<std::collections::HashSet<(String, Pos)>>> = Mutex::new(None);

fn with_sync<T>(f: impl FnOnce(&mut std::collections::HashSet<(String, Pos)>) -> T) -> T {
    f(SYNC.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default))
}

/// Sends the block entity's update tag at the end of this server tick.
pub(crate) fn queue_sync(dim: &str, pos: Pos) {
    with_sync(|s| {
        s.insert((dim.to_owned(), pos));
    });
}

/// The server tick's end: the queued update tags.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let all = with_sync(std::mem::take);
    for (dim, pos) in all {
        if let Some(level) = host.level(&dim) {
            sync_in(host, level, pos);
        }
    }
}

// ======== The framework's calls

pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    match m.kind {
        Kind::Buffer => buffer_tick(host, c, level, pos, e, m, passed),
        Kind::Hopper => hopper_tick(host, c, e, m, passed),
        Kind::LavaGen => lava_tick(host, c, level, pos, e, m, passed),
        Kind::Monitor => monitor_tick(host, c, level, pos, e, m),
        _ => {}
    }
}

/// isActive.
pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    match m.kind {
        Kind::Buffer => false,
        Kind::Hopper => energy(e) > 0 && gi(&e.nbt, "redstoneCheckPassed", 1) != 0,
        Kind::LavaGen => gi(&e.nbt, "burnTime", 0) > 0,
        _ => true,
    }
}

/// isMachineItemValidForSlot.
pub(crate) fn valid_for_slot(host: &dyn Host, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    match m.kind {
        Kind::Buffer => buffer_type(m).0 && slot < 9,
        // PredicateItemStackMatch: input.isItemEqual(ghost).
        Kind::Hopper => slot < HOPPER_SLOTS && ghosts(host, &e.nbt)[slot].as_ref().is_some_and(|g| g.same_item(stack)),
        _ => false,
    }
}

/// The menu's rule (no host): the buffer's slots take anything; the hopper's inputs are checked with the ghosts
/// (`hopper_menu_valid`).
pub(crate) fn slot_rule(m: &Mach, slot: usize, _stack: &ItemStack) -> (bool, Option<u32>) {
    match m.kind {
        Kind::Buffer => (buffer_type(m).0 && slot < 9, None),
        Kind::Hopper => (slot < HOPPER_SLOTS, None),
        _ => (false, None),
    }
}

/// The hopper's input slot rule in the menu, with its ghosts (from the block entity: the update tag carries them).
pub(crate) fn hopper_menu_valid(host: &dyn Host, slot: usize, stack: &ItemStack, context: &MenuSlotContext) -> bool {
    if slot >= HOPPER_SLOTS {
        return true;
    }
    let Some(n) = context.pos.and_then(|p| host.block_entity(host.level(host.dimension())?, p)?.data(host)) else { return true };
    ghosts(host, &n)[slot].as_ref().is_some_and(|g| g.same_item(stack))
}

/// supportsMode: the monitors NONE only.
pub(crate) fn none_only(m: &Mach) -> bool {
    m.kind == Kind::Monitor
}

/// What the dropped item keeps besides the framework's keys.
pub(crate) fn kept(m: &Mach) -> &'static [&'static str] {
    match m.kind {
        Kind::Buffer => &["maxIn", "maxOut", "hz_iomax"],
        Kind::Hopper => &["ghost", "outputLocked"],
        Kind::LavaGen => &["heat", "lavaUsed", "cobblePoints", "stonePoints", "obsidianPoints"],
        Kind::Monitor => &[
            "engineControlEnabled", "startLevel", "stopLevel", "stats0", "stats1", "stats2", "stats3", "stats4", "stats5", "stats6",
            "stats7",
        ],
        _ => &[],
    }
}

/// readCustomNBT of a buffer: the creative one at half its buffer.
pub(crate) fn placed(e: &mut Fields, m: &Mach) {
    if m.kind == Kind::Monitor {
        si(&mut e.nbt, "hz_slow", 100);
    }
}

/// The update tag: the hopper's ghosts and lock, the monitor's figures and graphs.
pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    let keys: &[&str] = &[
        "ghost", "outputLocked", "hz_statData", "stats0", "stats1", "stats2", "stats3", "stats4", "stats5", "stats6", "stats7",
        "engineControlEnabled",
    ];
    for k in keys {
        if let Some(v) = e.nbt.get(&js(k)) {
            out.insert(js(k), v.clone());
        }
    }
}

pub(crate) fn fill_data(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    match m.kind {
        Kind::Buffer => {
            put2(d, D_MAX, buffer_capacity(c, e, m));
            put2(d, D_MAX_IO, max_io(c, e, m));
            put2(d, D_MAX_IN, max_input(e, m));
            put2(d, D_MAX_OUT, max_output(e, m));
            d[D_SETTINGS_SEEN] = gi(&e.nbt, "hz_settings", 0) & 0xFFFF;
        }
        Kind::Hopper => {
            let g = ghosts(host, &e.nbt);
            let lock = locked(&e.nbt);
            let (mut set, mut inp, mut out) = (0, 0, 0);
            for s in 0..HOPPER_SLOTS {
                if g[s].is_some() {
                    set |= 1 << s;
                }
                if check_input(g[s].as_ref(), e.items.get(s).and_then(Option::as_ref)) {
                    inp |= 1 << s;
                }
                if check_output(host, g[s].as_ref(), e.items.get(s + 6).and_then(Option::as_ref), lock) {
                    out |= 1 << s;
                }
            }
            d[P_A] = set;
            d[P_B] = inp;
            d[P_C] = out;
            d[P_D] = i32::from(lock);
        }
        Kind::LavaGen => {
            d[P_A] = (heat_ratio(e) * 10000.0).round() as i32;
            d[P_B] = (heat_factor(e) * 10000.0).round() as i32;
            d[P_C] = (heat_kelvin(e) * 10.0).round() as i32 & 0xFFFF;
            put2(d, P_E, lava_gen_per_tick(c, e, m));
        }
        Kind::Monitor => {
            d[P_A] = gi(&e.nbt, "engineControlEnabled", 0);
            d[P_B] = (gf(&e.nbt, "startLevel", 0.75) * 100.0) as i32;
            d[P_C] = (gf(&e.nbt, "stopLevel", 0.99) * 100.0) as i32;
            d[P_D] = gi(&e.nbt, "redStoneOn", 0);
        }
        _ => {}
    }
}

/// The screens' buttons, applied on the server after its checks. True when `id` was one of ours.
pub(crate) fn menu_button(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, m: &Mach, id: i32, carried: &Option<ItemStack>) -> bool {
    let c = caches(&*host);
    match (m.kind, id) {
        (Kind::Buffer, 0x1_0000..=0x1_FFFF) if has_power(m) => si(&mut e.nbt, "hz_low", id & 0xFFFF),
        (Kind::Buffer, 0x2_0000..=0x3_FFFF) if has_power(m) => {
            let v = ((id & 0xFFFF) << 16) | (gi(&e.nbt, "hz_low", 0) & 0xFFFF);
            if id < crate::bank::B_SET_OUT {
                set_io(&c, e, m, Some(v), None);
            } else {
                set_io(&c, e, m, None, Some(v));
            }
        }
        (Kind::Hopper, B_HOPPER_GHOST..=523) => {
            let n = id - B_HOPPER_GHOST;
            ghost_click(&*host, e, (n / 4) as usize, n % 4, carried);
        }
        (Kind::Hopper, 530 | 531) => si(&mut e.nbt, "outputLocked", id - B_HOPPER_LOCK),
        (Kind::Monitor, 600 | 601) => {
            let on = id == B_MON_ENGINE + 1;
            si(&mut e.nbt, "engineControlEnabled", i32::from(on));
            if !on && gi(&e.nbt, "redStoneOn", 0) != 0 {
                si(&mut e.nbt, "redStoneOn", 0);
                if let Some(level) = level_of(&*host) {
                    set_signal(host, level, pos, false);
                }
            }
            let k = gi(&e.nbt, "hz_settings", 0) + 1;
            si(&mut e.nbt, "hz_settings", k);
        }
        (Kind::Monitor, 700..=800) => sf(&mut e.nbt, "startLevel", (id - B_MON_START) as f32 / 100.0),
        (Kind::Monitor, 900..=1000) => sf(&mut e.nbt, "stopLevel", (id - B_MON_STOP) as f32 / 100.0),
        _ => return false,
    }
    // The update tag carries the ghosts, the lock and the monitor's settings.
    let dim = host.dimension().to_owned();
    with_sync(|s| {
        s.insert((dim, pos));
    });
    true
}

// ======== Particles (randomDisplayTick)

pub(crate) struct Keys {
    pub smoke: ParticleKey,
    pub large_smoke: ParticleKey,
    pub lava: ParticleKey,
    pub dust: ParticleKey,
}

pub(crate) static KEYS: std::sync::OnceLock<Keys> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(Keys {
        smoke: r.particle_key("minecraft:smoke"),
        large_smoke: r.particle_key("minecraft:large_smoke"),
        lava: r.particle_key("minecraft:lava"),
        dust: r.particle_key("minecraft:dust"),
    });
}

pub(crate) fn animate_tick(host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
    let Some(state) = host.block_state_string(event.state) else { return };
    let (id, props) = state.split_once('[').unwrap_or((state.as_str(), ""));
    let pos = pa(event.pos);
    let [x, y, z] = pos.map(f64::from);
    match id {
        LAVA_GEN => {
            if !props.contains("active=true") {
                return;
            }
            let (fx, fz) = if props.contains("facing=south") {
                (0.0, 1.0)
            } else if props.contains("facing=west") {
                (-1.0, 0.0)
            } else if props.contains("facing=east") {
                (1.0, 0.0)
            } else {
                (0.0, -1.0)
            };
            let Some(k) = KEYS.get() else { return };
            let (smoke, lava) = (k.smoke, k.lava);
            for _ in 0..2 {
                let (mut px, mut pz) = (x + 0.5 + fx * 0.6, z + 0.5 + fz * 0.6);
                let (mut vx, mut vz) = (0.0, 0.0);
                if fx != 0.0 {
                    pz += f64::from(event.random.next_float()) * 0.9 - 0.45;
                    vx = fx * 0.05;
                } else {
                    px += f64::from(event.random.next_float()) * 0.9 - 0.45;
                    vz = fz * 0.05;
                }
                if event.random.next_int_bound(20) == 0 {
                    let _ = host.add_particle(&ParticleOptions::simple(lava), [px, y + 0.1, pz], [0.0; 3]);
                }
                let _ = host.add_particle(&ParticleOptions::simple(smoke), [px, y + 0.1, pz], [vx, 0.0, vz]);
            }
        }
        HOPPER => {
            // BlockImpulseHopper: a redstone speck over the top while active and the block above isn't opaque.
            if !props.contains("active=true") {
                return;
            }
            let above_opaque = host
                .level(host.dimension())
                .and_then(|l| l.block(&*host, [pos[0], pos[1] + 1, pos[2]]))
                .and_then(|b| b.id(&*host).map(str::to_owned))
                .is_some_and(|b| !matches!(b.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") && !b.contains("glass"));
            if above_opaque {
                return;
            }
            let Some(dust) = KEYS.get().map(|k| k.dust) else { return };
            let sx = x + 0.8 - f64::from(event.random.next_float()) * 0.6;
            let sz = z + 0.8 - f64::from(event.random.next_float()) * 0.6;
            let _ = host.add_particle(&ParticleOptions::dust(dust, [1.0, 0.0, 0.0], 1.0), [sx, y + 1.0, sz], [0.0; 3]);
        }
        _ => {}
    }
}

// ======== Screens

const BUFFER_TEX: &str = "enderio:gui/40/buffer_full";
const HOPPER_TEX: &str = "enderio:gui/40/impulse_hopper";
const LAVA_TEX: &str = "enderio:gui/40/lava_generator";
const PMON_TEX: [&str; 2] = ["enderio:gui/40/pmon", "enderio:gui/40/pmon2"];

const ICON_LOCK_UNLOCKED: [f32; 2] = [32.0, 192.0];
const ICON_LOCK_LOCKED: [f32; 2] = [48.0, 192.0];
const LOCK_BUTTON: [f32; 4] = [153.0, 63.0, 16.0, 16.0];
const HOPPER_TANK_RECT: [f32; 4] = [70.0, 21.0, 16.0, 47.0];
const HEAT_RECT: [f32; 4] = [91.0, 21.0, 16.0, 47.0];
const BUTTON_CHECKED: [f32; 2] = [112.0, 208.0];

/// The client's state of these screens: the focused text field and its texts, the monitor's tab and timebase.
#[derive(Default)]
struct PUi {
    pos: Option<Pos>,
    block: String,
    field: Option<usize>,
    texts: [String; 2],
    seen: i32,
    tab: Option<usize>,
    timebase: i32,
    timebase_offset: i32,
    last_tick: u64,
    /// The CONTROL tab's check box and fields as last drawn (the click needs the font's widths).
    ctl: Option<([f32; 2], [[f32; 4]; 2])>,
}

static PUI: Mutex<Option<PUi>> = Mutex::new(None);

fn pui<T>(f: impl FnOnce(&mut PUi) -> T) -> T {
    f(PUI.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(PUi::default))
}

fn psync(host: &dyn ClientHost, block: &str) {
    let pos = host.screen_pos();
    pui(|u| {
        if u.pos != pos || u.block != block {
            *u = PUi { pos, block: block.to_owned(), seen: -1, timebase: 2, ..PUi::default() };
        }
    });
}

pub(crate) fn closed() {
    pui(|u| *u = PUi::default());
}

fn centred(d: &mut dyn DrawContext, o: [f32; 2], s: &str, cx: f32, y: f32, argb: u32, shadow: bool) {
    let w = d.text_width(s);
    text(d, s, o[0] + cx - (w / 2.0).floor(), o[1] + y, argb, shadow);
}

/// Java's NumberFormat with one decimal and grouping (LangPower.format(float)).
pub(crate) fn fmt1(v: f32) -> String {
    let r = (f64::from(v) * 10.0).round() as i64;
    let sign = if r < 0 { "-" } else { "" };
    let a = r.abs();
    format!("{sign}{}.{}", commas(a / 10), a % 10)
}

/// The slots of these screens, at Java's positions.
pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    match m.kind {
        Kind::Buffer => {
            let (inv, power, _) = buffer_type(m);
            let x0 = if power { 96.0 } else { 62.0 };
            let mut v: Vec<Option<[f32; 2]>> = Vec::new();
            if inv {
                for i in 0..9 {
                    v.push(Some([x0 + (i % 3) as f32 * 18.0, 15.0 + (i / 3) as f32 * 18.0]));
                }
            }
            if m.cap.is_some() {
                v.push(Some([12.0, 60.0]));
            }
            v
        }
        Kind::Hopper => {
            let mut v: Vec<Option<[f32; 2]>> = (0..6).map(|i| Some([44.0 + i as f32 * 18.0, 9.0])).collect();
            v.extend((0..6).map(|i| Some([44.0 + i as f32 * 18.0, 63.0])));
            v.push(Some([11.0, 60.0]));
            v
        }
        Kind::LavaGen => vec![Some([134.0, 54.0]), Some([134.0, 36.0]), Some([134.0, 18.0]), Some([12.0, 60.0])],
        _ => vec![None],
    }
}

/// The side buttons: (redstone, IO config); None hides one (the monitor has neither).
pub(crate) fn side_buttons(m: &Mach) -> (Option<[f32; 4]>, Option<[f32; 4]>) {
    match m.kind {
        Kind::Buffer => (Some([153.0, 14.0, 16.0, 16.0]), Some([153.0, 32.0, 16.0, 16.0])),
        Kind::Monitor => (None, None),
        _ => (Some([155.0, 5.0, 16.0, 16.0]), Some([155.0, 24.0, 16.0, 16.0])),
    }
}

fn buffer_fields(m: &Mach) -> [[f32; 4]; 2] {
    let full = buffer_type(m).0 && buffer_type(m).1;
    let x = if full { 32.0 } else { 58.0 };
    [[x, 28.0, 60.0, 12.0], [x, 57.0, 60.0, 12.0]]
}

const MON_BAR: [f32; 4] = [7.0, 10.0, 4.0, 66.0];

/// The monitor's tabs shown, in order: STAT (0), CONTROL (1), GRAPH (2, the advanced one's).
fn mon_tab(m: &Mach) -> usize {
    pui(|u| u.tab).unwrap_or(if m.id == ADV_MONITOR { 2 } else { 0 })
}

fn tab_rect(i: usize) -> [f32; 4] {
    [176.0 - 3.0, 4.0 + 24.0 * i as f32, 24.0, 24.0]
}

/// GuiContainerBaseEIO.tabAreas of a monitor's screen (window-relative): STAT and CONTROL, and the advanced one's GRAPH.
pub(crate) fn tab_areas(m: &Mach) -> Vec<[f32; 4]> {
    (0..if m.id == ADV_MONITOR { 3 } else { 2 }).map(tab_rect).collect()
}

/// renderStdTab: the active tab drawn in full, the others 3 pixels in.
fn draw_tab(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], i: usize, item: &str, on: bool) {
    let r = tab_rect(i);
    let bx = if on { 0.0 } else { 3.0 };
    let w = 24.0 - 3.0 - bx;
    icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 48.0], [w, 24.0], [w, 24.0]);
    icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 24.0], [w, 24.0], [w, 24.0]);
    icon(d, o, [r[0] + 3.0, r[1]], [208.0 + 48.0 - 21.0, 0.0], [21.0, 24.0], [21.0, 24.0]);
    let _ = host;
    if let Some(k) = item_key(item) {
        d.item(k, [o[0] + r[0] + 12.0 - 8.0, o[1] + r[1] + 12.0 - 8.0], 16.0);
    }
}

/// The monitor's figures and graph (from the update tag).
fn monitor_nbt(host: &dyn ClientHost) -> Option<Compound> {
    let pos = host.screen_pos()?;
    let level = host.level(host.dimension())?;
    host.block_entity(level, pos)?.data(host)
}

/// CONTROL tab's flow: the check box, the words and the two fields wrapped at 162 pixels.
fn control_layout(host: &dyn ClientHost, d: &dyn DrawContext) -> (Vec<(String, [f32; 2])>, [f32; 2], [[f32; 4]; 2]) {
    let t = |k: &str, e: &str| lang(host, &format!("enderio.gui.power_monitor.{k}"), e).trim().to_owned();
    let words = |s: String| s.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    enum El {
        Check,
        Word(String),
        Field(usize),
    }
    let mut els = vec![El::Check];
    els.extend(words(t("engine_section1", "Emit signal when storage less")).into_iter().map(El::Word));
    els.extend(words(t("engine_section2", "than")).into_iter().map(El::Word));
    els.push(El::Field(0));
    els.extend(words(t("engine_section3", "% full.")).into_iter().map(El::Word));
    els.extend(words(t("engine_section4", "Stop when storage greater than")).into_iter().map(El::Word));
    els.extend(words(t("engine_section5", "or equal to")).into_iter().map(El::Word));
    els.push(El::Field(1));
    els.extend(words(t("engine_section3", "% full.")).into_iter().map(El::Word));
    let space = d.text_width(" ");
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    let mut check = [7.0, 7.0];
    let mut fields = [[0.0; 4]; 2];
    for el in els {
        let w = match &el {
            El::Check => 16.0,
            El::Word(s) => d.text_width(s),
            El::Field(_) => 28.0,
        };
        if x + w > 162.0 {
            x = 0.0;
            y += 16.0;
        }
        match el {
            El::Check => check = [7.0 + x, 7.0 + y],
            El::Word(s) => out.push((s, [7.0 + x, 7.0 + y + 4.0])),
            El::Field(i) => fields[i] = [7.0 + x, 7.0 + y, 28.0, 14.0],
        }
        x += w + space;
    }
    (out, check, fields)
}

fn draw_field(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], s: &str, focus: bool) {
    fill(d, o, [r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 0xFFA0_A0A0);
    fill(d, o, r, 0xFF00_0000);
    let mut s = s.to_owned();
    if focus && (ui::ticks() / 6) % 2 == 0 {
        s.push('_');
    }
    text(d, &s, o[0] + r[0] + 4.0, o[1] + r[1] + (r[3] - 8.0) / 2.0, 0xFFE0_E0E0, true);
}

pub(crate) fn draw(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    psync(host, m.id);
    match m.kind {
        Kind::Buffer => draw_buffer(host, m, data, d, o),
        Kind::Hopper => draw_hopper(host, data, d, o, mouse),
        Kind::LavaGen => draw_lava(host, m, data, d, o),
        Kind::Monitor => draw_monitor(host, m, data, d, o, mouse),
        _ => {}
    }
}

fn draw_buffer(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2]) {
    let (inv, power, creative) = buffer_type(m);
    let full = inv && power;
    spr(d, BUFFER_TEX, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    if power {
        // drawPowerBg(sx, sy + 2).
        spr(d, BUFFER_TEX, o, [14.0, 14.0], [186.0, 0.0, 12.0, 44.0]);
        if !creative {
            spr(d, BUFFER_TEX, o, [11.0, 61.0], [176.0, 54.0, 19.0, 19.0]);
        }
    }
    if inv {
        spr(d, BUFFER_TEX, o, [if full { 95.0 } else { 61.0 }, 14.0], [198.0, 0.0, 54.0, 54.0]);
    }
    let name = lang(host, &format!("block.{}", m.id.replace(':', ".")), m.id);
    centred(d, o, &name, 88.0, 4.0, 0xFFFF_FFFF, true);
    if power {
        let x = if full { 32.0 } else { 58.0 };
        text(d, &lang(host, "enderio.gui.buffer.in", "Max In:"), o[0] + x, o[1] + 17.0, 0xFFFF_FFFF, true);
        text(d, &lang(host, "enderio.gui.buffer.out", "Max Out:"), o[0] + x, o[1] + 46.0, 0xFFFF_FFFF, true);
        let seen = data[D_SETTINGS_SEEN];
        let (inp, out) = (get2(data, D_MAX_IN), get2(data, D_MAX_OUT));
        pui(|u| {
            if (u.seen != seen || u.texts[0].is_empty() && u.texts[1].is_empty()) && u.field.is_none() {
                u.seen = seen;
                u.texts = [inp.to_string(), out.to_string()];
            }
        });
        let (texts, focus) = pui(|u| (u.texts.clone(), u.field));
        for (i, r) in buffer_fields(m).into_iter().enumerate() {
            draw_field(d, o, r, &texts[i], focus == Some(i));
        }
        if m.cap.is_some() && data[D_CAP] == 0 {
            icon(d, o, [12.0, 60.0], ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
        }
        power_bar(d, o, [16.0, 15.0, 9.0, 40.0], f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0 || m.cap.is_none());
    }
}

fn draw_hopper(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    spr(d, HOPPER_TEX, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    for s in 0..6 {
        if data[P_A] & (1 << s) == 0 {
            continue;
        }
        let x = 44.0 + s as f32 * 18.0 - 1.0;
        let ok_in = data[P_B] & (1 << s) != 0;
        let ok_out = data[P_C] & (1 << s) != 0;
        spr(d, HOPPER_TEX, o, [x, 9.0 + 18.0 - 1.0], [200.0, if ok_in { 9.0 } else { 0.0 }, 18.0, 9.0]);
        spr(d, HOPPER_TEX, o, [x, 36.0 + 18.0 - 1.0], [200.0, if ok_out { 9.0 } else { 0.0 }, 18.0, 9.0]);
    }
    // The ghost slots (GhostSlot with the standard overlay: the count).
    if let Some(n) = monitor_nbt(host) {
        for (s, g) in ghosts(host, &n).iter().enumerate() {
            if let Some(g) = g {
                let n = g.count().to_string();
                d.gui_draw_item_with(g, [o[0] + 44.0 + s as f32 * 18.0, o[1] + 36.0], if g.count() > 1 { Some(n.as_str()) } else { None });
            }
        }
    }
    if data[D_CAP] == 0 {
        icon(d, o, [11.0, 60.0], ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
    }
    power_bar(d, o, [15.0, 9.0, 9.0, 47.0], f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
    let lock = data[P_D] != 0;
    button(d, o, LOCK_BUTTON, lock, mouse);
    icon(d, o, [LOCK_BUTTON[0], LOCK_BUTTON[1]], if lock { ICON_LOCK_LOCKED } else { ICON_LOCK_UNLOCKED }, [16.0, 16.0], [16.0, 16.0]);
}

fn draw_lava(_host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2]) {
    let _ = m;
    spr(d, LAVA_TEX, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    // The ghost backgrounds of the outputs (GhostBackgroundItemSlot): cobblestone, stone, obsidian greyed.
    for (i, (id, at)) in [("minecraft:cobblestone", [134.0, 54.0]), ("minecraft:stone", [134.0, 36.0]), ("minecraft:obsidian", [134.0, 18.0])].iter().enumerate() {
        // A disabled output shows a barrier (ContainerLavaGenerator.createGhostSlots).
        let id = if output_enabled(i) { *id } else { "minecraft:barrier" };
        if let Some(st) = new_stack(id, 1) {
            d.item_stack(&st, [o[0] + at[0], o[1] + at[1]], 16.0);
            ui::spr_alpha(d, LAVA_TEX, o, *at, [at[0], at[1], 16.0, 16.0], 0.75);
        }
    }
    let amount = get2(data, D_TANK0 + 1);
    let capacity = get2(data, D_TANK0 + 3);
    if amount > 0 {
        machines2::gui_tank(d, o, "minecraft:lava", capacity, amount, HOPPER_TANK_RECT);
    }
    // GenericBar: the heat from the bottom, coloured by how hot.
    let level = data[P_A] as f32 / 10000.0;
    let colour = if level < 0.5 {
        0xB02F_E219u32
    } else if level < 0.75 {
        0xB0FF_E21Fu32
    } else {
        0xB0F1_D118u32
    };
    let h = (HEAT_RECT[3] * level).round();
    if h > 0.0 {
        fill(d, o, [HEAT_RECT[0], HEAT_RECT[1] + HEAT_RECT[3] - h, HEAT_RECT[2], h], colour);
    }
    if data[D_CAP] == 0 {
        icon(d, o, [12.0, 60.0], ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
    }
    power_bar(d, o, [16.0, 14.0, 9.0, 42.0], f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
}

fn draw_monitor(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let advanced = m.id == ADV_MONITOR;
    let tab = mon_tab(m);
    let nbt = monitor_nbt(host).unwrap_or_default();
    match tab {
        2 if advanced => {
            spr(d, PMON_TEX[0], o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            // drawTimebase: the label strip slides to the new timebase.
            let (tb, off) = pui(|u| {
                let now = ui::ticks();
                if u.last_tick != now {
                    u.last_tick = now;
                    if u.timebase_offset < 0 {
                        u.timebase_offset += 1 - u.timebase_offset / 8;
                    } else if u.timebase_offset > 0 {
                        u.timebase_offset -= 1 + u.timebase_offset / 8;
                    }
                }
                (u.timebase, u.timebase_offset)
            });
            let v = (tb * 16 + off).clamp(0, 96) as f32;
            spr(d, PMON_TEX[0], o, [149.0, 35.0], [200.0, v, 18.0, 16.0]);
            let s = read_stat(&nbt, tb.clamp(0, 6) as usize);
            let (mins, maxs) = s.values(100);
            for i in 0..100 {
                let (mn, mx) = (mins[i], maxs[i]);
                if mx >= mn {
                    spr(d, PMON_TEX[0], o, [48.0 + i as f32, 11.0 + 63.0 - mx as f32], [220.0, 63.0 - mx as f32, 1.0, (mx - mn + 1) as f32]);
                }
            }
            power_bar(d, o, MON_BAR, f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), true);
        }
        1 => {
            spr(d, PMON_TEX[1], o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            let on = data[P_A] != 0;
            let colour = if on { 0xFF00_0000 } else { 0xFF40_4040 };
            let (words, check, fields) = control_layout(host, d);
            pui(|u| u.ctl = Some((check, fields)));
            for (w, at) in words {
                text(d, &w, o[0] + at[0], o[1] + at[1], colour, false);
            }
            let r = [check[0], check[1], 16.0, 16.0];
            button(d, o, r, false, mouse);
            if on {
                ui::ec(d, o, [r[0], r[1]], [BUTTON_CHECKED[0], BUTTON_CHECKED[1], 16.0, 16.0]);
            }
            let seen = data[D_SETTINGS_SEEN];
            let (start, stop) = (data[P_B], data[P_C]);
            pui(|u| {
                if (u.seen != seen || u.texts[0].is_empty() && u.texts[1].is_empty()) && u.field.is_none() {
                    u.seen = seen;
                    u.texts = [start.to_string(), stop.to_string()];
                }
            });
            let (texts, focus) = pui(|u| (u.texts.clone(), u.field));
            for i in 0..2 {
                draw_field(d, o, fields[i], &texts[i], focus == Some(i));
            }
        }
        _ => {
            spr(d, PMON_TEX[1], o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
            draw_stats(host, d, o, &nbt);
        }
    }
    // The tabs: STAT, CONTROL, and GRAPH on the advanced monitor.
    draw_tab(host, d, o, 0, MONITOR, tab == 0);
    draw_tab(host, d, o, 1, "minecraft:redstone", tab == 1);
    if advanced {
        draw_tab(host, d, o, 2, ADV_MONITOR, tab == 2);
    }
}

fn draw_stats(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], nbt: &Compound) {
    let (x, y) = (7.0, 7.0);
    let black = 0xFF00_0000;
    let Some(s) = read_stat_data(nbt).filter(|s| s.conduits_max != 0) else {
        // drawSplitString at 162 wide, red.
        let msg = lang(host, "enderio.gui.power_monitor.no_network_error", "No conduit network attached.");
        let mut line = String::new();
        let mut ly = y;
        for w in msg.split_whitespace() {
            let next = if line.is_empty() { w.to_owned() } else { format!("{line} {w}") };
            if d.text_width(&next) > 162.0 && !line.is_empty() {
                text(d, &line, o[0] + x, o[1] + ly, 0xFFFF_0000, false);
                ly += 9.0;
                line = w.to_owned();
            } else {
                line = next;
            }
        }
        if !line.is_empty() {
            text(d, &line, o[0] + x, o[1] + ly, 0xFFFF_0000, false);
        }
        return;
    };
    for (id, dy) in [("enderio:ender_energy_conduit", 0.0), ("enderio:vibrant_capacitor_bank", 18.0), ("enderio:alloy_smelter", 54.0)] {
        if let Some(k) = item_key(id) {
            d.item(k, [o[0] + x, o[1] + y + dy], 16.0);
        }
    }
    spr(d, PMON_TEX[1], o, [x, y + 36.0], [180.0, 31.0, 16.0, 16.0]);
    spr(d, PMON_TEX[1], o, [x + 81.0, y + 36.0], [196.0, 31.0, 16.0, 16.0]);
    let rf = |a: i64, b: i64| lang(host, "enderio.power.format.of", "%s / %s µI").replacen("%s", &commas(a), 1).replacen("%s", &commas(b), 1);
    let rft_f = |v: f32| lang(host, "enderio.power.format.pertick", "%s µI/t").replacen("%s", &fmt1(v), 1);
    text(d, &rf(s.conduits, s.conduits_max), o[0] + x + 18.0, o[1] + y + 4.0, black, false);
    text(d, &rf(s.banks, s.banks_max), o[0] + x + 18.0, o[1] + y + 22.0, black, false);
    text(d, &rf(s.machines, s.machines_max), o[0] + x + 18.0, o[1] + y + 58.0, black, false);
    text(d, &rft_f(s.sent), o[0] + x + 18.0, o[1] + y + 40.0, black, false);
    text(d, &rft_f(s.received), o[0] + x + 99.0, o[1] + y + 40.0, black, false);
}

/// The highlight rectangles of the hovered face (blue pulling, orange pushing).
pub(crate) fn tint_rects(m: &Mach) -> Vec<([f32; 4], bool)> {
    let s = slots(m);
    let sq = |i: usize| s.get(i).copied().flatten().map(|p| [p[0], p[1], 16.0, 16.0]);
    let mut out = Vec::new();
    match m.kind {
        Kind::Buffer => {
            for i in 0..9 {
                if let Some(r) = sq(i) {
                    out.push((r, true));
                    out.push((r, false));
                }
            }
        }
        Kind::Hopper => {
            for i in 0..6 {
                out.extend(sq(i).map(|r| (r, true)));
                out.extend(sq(i + 6).map(|r| (r, false)));
            }
        }
        Kind::LavaGen => {
            out.push(([68.0, 19.0, 20.0, 51.0], true));
            for i in 0..3 {
                out.extend(sq(i).map(|r| (r, false)));
            }
        }
        _ => {}
    }
    out
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    let energy_lines = |lines: &mut Vec<String>, max_line: String| {
        if data[D_CAP] == 0 && m.cap.is_some() {
            lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
        } else {
            lines.push(max_line);
            lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
        }
    };
    let max_line = || lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1);
    match m.kind {
        Kind::Buffer => {
            if buffer_type(m).1 && inside([16.0, 15.0, 9.0, 40.0], at) {
                let l = lang(host, "enderio.gui.buffer.maxio", "In/Out Max: %s").replacen("%s", &rft(i64::from(get2(data, D_MAX_IO))), 1);
                energy_lines(lines, l);
            }
        }
        Kind::Hopper => {
            if inside([15.0, 9.0, 9.0, 47.0], at) {
                energy_lines(lines, max_line());
            } else if inside(LOCK_BUTTON, at) {
                if data[P_D] != 0 {
                    lines.push(lang(host, "enderio.gui.impulse_hopper.locked", "Output Locked"));
                    lines.push(lang(host, "enderio.gui.impulse_hopper.locked.tooltip", ""));
                } else {
                    lines.push(lang(host, "enderio.gui.impulse_hopper.unlocked", "Output Unlocked"));
                }
            }
        }
        Kind::LavaGen => {
            if inside([16.0, 14.0, 9.0, 42.0], at) {
                energy_lines(lines, max_line());
            } else if inside(HOPPER_TANK_RECT, at) {
                lines.push(lang(host, "enderio.gui.tank.tank", "Tank"));
                let (a, cap) = (get2(data, D_TANK0 + 1), get2(data, D_TANK0 + 3));
                let name = if a > 0 { format!(" of {}", host.fluid_name("minecraft:lava")) } else { String::new() };
                lines.push(format!("{} / {} mB{name}", commas(i64::from(a)), commas(i64::from(cap))));
            } else if inside(HEAT_RECT, at) {
                lines.push(lang(host, "enderio.gui.lavagen.heat", "Heat"));
                let k = (data[P_C] & 0xFFFF) as f32 / 10.0;
                lines.push(lang(host, "enderio.temperature.format.deg_c", "%s °C").replacen("%s", &fmt1(k - 273.15), 1));
                let pct = (data[P_B] as f32 / 100.0) as i32;
                lines.push(lang(host, "enderio.format.percent_efficiency", "%s%% efficiency").replacen("%s", &pct.to_string(), 1).replace("%%", "%"));
                lines.push(rft(i64::from(get2(data, P_E))));
            }
        }
        Kind::Monitor => {
            let tab = mon_tab(m);
            if (0..if m.id == ADV_MONITOR { 3 } else { 2 }).any(|i| inside(tab_rect(i), at)) {
                return;
            }
            match tab {
                2 => {
                    if inside(MON_BAR, at) {
                        energy_lines(lines, max_line());
                    } else if inside([154.0, 28.0, 8.0, 8.0], at) {
                        lines.push("+".into());
                    } else if inside([154.0, 52.0, 8.0, 8.0], at) {
                        lines.push("-".into());
                    }
                }
                0 => {
                    let Some(n) = monitor_nbt(host) else { return };
                    if read_stat_data(&n).is_none_or(|s| s.conduits_max == 0) {
                        return;
                    }
                    let k = if inside([7.0, 7.0, 162.0, 16.0], at) {
                        Some(("conduit_storage", "Conduit Storage"))
                    } else if inside([7.0, 25.0, 162.0, 16.0], at) {
                        Some(("capbank_storage", "Capacitor Bank Storage"))
                    } else if inside([7.0, 61.0, 162.0, 16.0], at) {
                        Some(("machine_buffer", "Machine Buffers"))
                    } else if inside([7.0, 43.0, 81.0, 16.0], at) {
                        Some(("average_output", "Average output over 5 seconds"))
                    } else if inside([88.0, 43.0, 81.0, 16.0], at) {
                        Some(("average_input", "Average input over 5 seconds"))
                    } else {
                        None
                    };
                    if let Some((k, e)) = k {
                        lines.push(lang(host, &format!("enderio.gui.power_monitor.{k}"), e));
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// A click on one of these screens: the button to send, or None (a client-only change: a tab, a field's focus, the
/// timebase).
pub(crate) fn click(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    psync(host, m.id);
    match m.kind {
        Kind::Buffer => {
            let f = buffer_fields(m);
            let hit = (0..2).find(|i| buffer_type(m).1 && inside(f[*i], at));
            pui(|u| u.field = hit);
            None
        }
        Kind::Hopper => {
            if inside(LOCK_BUTTON, at) && !right {
                return Some(B_HOPPER_LOCK + i32::from(data[P_D] == 0));
            }
            (0..6).find(|s| inside([44.0 + *s as f32 * 18.0, 36.0, 16.0, 16.0], at)).map(|s| B_HOPPER_GHOST + s as i32 * 4 + i32::from(right))
        }
        Kind::Monitor => {
            let advanced = m.id == ADV_MONITOR;
            if let Some(t) = (0..if advanced { 3 } else { 2 }).find(|i| inside(tab_rect(*i), at)) {
                if !right {
                    pui(|u| {
                        u.tab = Some(t);
                        u.field = None;
                    });
                }
                return None;
            }
            match mon_tab(m) {
                2 => {
                    pui(|u| {
                        if inside([154.0, 28.0, 8.0, 8.0], at) && u.timebase < 6 {
                            u.timebase += 1;
                            u.timebase_offset -= 16;
                        } else if inside([154.0, 52.0, 8.0, 8.0], at) && u.timebase > 0 {
                            u.timebase -= 1;
                            u.timebase_offset += 16;
                        }
                    });
                    None
                }
                1 => {
                    let Some((check, fields)) = pui(|u| u.ctl) else { return None };
                    let on = data[P_A] != 0;
                    if inside([check[0], check[1], 16.0, 16.0], at) && !right {
                        return Some(B_MON_ENGINE + i32::from(!on));
                    }
                    let hit = (0..2).find(|i| inside(fields[*i], at));
                    pui(|u| u.field = hit);
                    None
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The mouse wheel over a hopper ghost slot (GhostSlotHandler's wheel): the button to send.
pub(crate) fn scrolled(block: &str, at: [f32; 2], scroll: f64) -> Option<i32> {
    if block != HOPPER || scroll == 0.0 {
        return None;
    }
    let s = (0..6).find(|s| inside([44.0 + *s as f32 * 18.0, 36.0, 16.0, 16.0], at))?;
    Some(B_HOPPER_GHOST + s as i32 * 4 + if scroll > 0.0 { 2 } else { 3 })
}

fn field_block(screen: &ScreenView<'_>) -> Option<&'static Mach> {
    let m = mach(screen.menu?)?;
    (m.kind == Kind::Monitor || (m.kind == Kind::Buffer && has_power(m))).then_some(m)
}

/// The focused field's value sent to the server: the buffer's max in / out (16 bits at a time), the monitor's start /
/// stop percent (getInt: 0 when not 0..100), with the engine flag as it is.
fn commit(m: &Mach, i: usize) {
    let (s, data) = pui(|u| (u.texts[i].clone(), ()));
    let _ = data;
    let v: i64 = if s.is_empty() { 0 } else { s.parse().unwrap_or(0) };
    let mut q = Vec::new();
    if m.kind == Kind::Buffer {
        let v = v.clamp(0, i64::from(i32::MAX)) as i32;
        q.push(crate::bank::B_LOW | (v & 0xFFFF));
        q.push(if i == 0 { crate::bank::B_SET_IN } else { crate::bank::B_SET_OUT } | ((v >> 16) & 0xFFFF));
    } else {
        let p = if (0..=100).contains(&v) { v as i32 } else { 0 };
        q.push(if i == 0 { B_MON_START } else { B_MON_STOP } + p);
    }
    ui::with_ui(|u| u.queued.extend(q));
}

pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    let Some(m) = field_block(screen) else { return false };
    let Some(i) = pui(|u| u.field) else { return false };
    match key {
        "key.keyboard.backspace" => {
            pui(|u| {
                u.texts[i].pop();
            });
            commit(m, i);
            true
        }
        "key.keyboard.escape" => false,
        _ => true,
    }
}

pub(crate) fn char_typed(screen: &ScreenView<'_>, c: char) -> bool {
    let Some(m) = field_block(screen) else { return false };
    let Some(i) = pui(|u| u.field) else { return false };
    if !c.is_ascii_digit() {
        return true;
    }
    let most = if m.kind == Kind::Monitor { 3 } else { 10 };
    let next = pui(|u| format!("{}{c}", u.texts[i]));
    if next.len() <= most && next.parse::<i64>().is_ok() {
        pui(|u| u.texts[i] = next);
        commit(m, i);
    }
    true
}

/// The advanced monitor's front (TESRPowerMonitor, DynaTextureProviderPMon): the screen texture with the icon
/// collector's 28 columns in the colour texture, drawn on the front behind the frame.
pub(crate) fn submit_monitor(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    if event.block != ADV_MONITOR {
        return;
    }
    let Some(state) = host.block_state_string(event.state) else { return };
    let deg = if state.contains("facing=south") {
        0.0
    } else if state.contains("facing=west") {
        270.0
    } else if state.contains("facing=east") {
        90.0
    } else {
        180.0
    };
    let nbt = event.entity.nbt().clone();
    let s = read_stat(&nbt, 7);
    let (mins, maxs) = s.values(28);
    let d = &mut *event.draw;
    d.push();
    // The model's front is south before its turn (y 180 for north).
    d.rotate_about([0.0, 1.0, 0.0], -deg, [0.5, 0.5, 0.5]);
    let z = 15.7 / 16.0;
    // Texture pixel (0..32) to block: 2..30 span 1/16..15/16.
    let bx = |p: f32| (1.0 + (p - 2.0) * 14.0 / 28.0) / 16.0;
    let quad = |d: &mut dyn BlockEntityDrawContext, sprite: &str, x0: f32, x1: f32, y0: f32, y1: f32| {
        // Seen from the south: x runs right to left in the texture.
        let (ax, bxx) = (1.0 - bx(x0), 1.0 - bx(x1));
        let (top, bottom) = (1.0 - bx(y0), 1.0 - bx(y1));
        let _ = d.quad(sprite, [[ax, top, z], [ax, bottom, z], [bxx, bottom, z], [bxx, top, z]], [x0 / 2.0, y0 / 2.0, x1 / 2.0, y1 / 2.0], 0xFF_FFFF);
    };
    quad(d, "enderio:block/block_pm_on_screen", 2.0, 30.0, 2.0, 30.0);
    for x in 2..=27usize {
        let lo = maxs[x] * 23 / 63 + 5;
        let hi = mins[x] * 23 / 63 + 5;
        // Rows y where 32 - y is in [hi, lo] (min .. max).
        let (y0, y1) = ((32 - lo).max(2), (32 - hi + 1).min(30));
        if y1 > y0 {
            quad(d, "enderio:block/block_pm_on_color", x as f32, x as f32 + 1.0, y0 as f32, y1 as f32);
        }
    }
    d.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_sqrt2_matches_java() {
        assert_eq!(log_sqrt2(0), 0);
        assert_eq!(log_sqrt2(1), 1);
        assert_eq!(log_sqrt2(2), 2);
        assert_eq!(log_sqrt2(3), 3);
        assert_eq!(log_sqrt2(4), 4);
        assert_eq!(log_sqrt2(6), 5);
        assert_eq!(log_sqrt2(1_000_000), 39);
        assert_eq!(log_sqrt2(2_147_483_647), 62);
        assert_eq!(log_sqrt2(5_000_000_000), 63);
    }

    #[test]
    fn stat_collector_rings() {
        let mut s = Stat::new(2);
        s.add(2, 100, 10);
        s.add(2, 100, 5);
        s.add(2, 100, 20);
        assert_eq!(s.pos, 1);
        assert_eq!((s.mins[0], s.maxs[0]), (5, 10));
        assert_eq!((s.mins[1], s.maxs[1]), (20, 20));
        let (mins, maxs) = s.values(100);
        assert_eq!((mins[98], maxs[98]), (5, 10));
        assert_eq!((mins[99], maxs[99]), (20, 20));
    }

    #[test]
    fn icon_collector_wraps_at_28() {
        let mut s = Stat::new(1);
        for v in 0..30 {
            s.add(1, 28, v);
        }
        assert_eq!(s.pos, 1);
        let (_, maxs) = s.values(28);
        assert_eq!(maxs[27], 29);
        assert_eq!(maxs[0], 2);
    }

    #[test]
    fn lava_numbers() {
        assert_eq!(max_heat(), 160_000);
        // A bucket of lava: 1000 mB at 20000 / 1000 / 2 ticks each.
        assert_eq!(lava_burn() / 1000 / 2, 10);
    }

    #[test]
    fn fmt1_groups() {
        assert_eq!(fmt1(1234.56), "1,234.6");
        assert_eq!(fmt1(0.0), "0.0");
        assert_eq!(fmt1(-26.85), "-26.9");
    }
}
