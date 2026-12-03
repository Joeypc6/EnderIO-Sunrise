//! The insulated redstone conduit (InsulatedRedstoneConduit, RedstoneConduitNetwork, BundledSignal): sixteen colour
//! channels (each the sum of its signals, 15 at most), read on OUTPUT / IN_OUT faces with the fork's per-face signal
//! read (`LevelRef::signal`, Java's getRedstonePower(pos, dir)), emitted weak (and strong with signalStrong) on
//! INPUT / IN_OUT faces through the bundle's `block_signal`, neighbours told by `update_neighbors` when it changes.

use super::model::*;
use super::model::Hit;
use super::nets::{members, nets, receptors_changed};
use super::{Sv, st};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set while a conduit reads the world: the network's own output is 0 then (setNetworkEnabled(false)).
static READING: AtomicBool = AtomicBool::new(false);

pub(crate) fn reading<T>(f: impl FnOnce() -> T) -> T {
    READING.store(true, Ordering::SeqCst);
    let v = f();
    READING.store(false, Ordering::SeqCst);
    v
}

#[derive(Default)]
pub(crate) struct RedstoneNet {
    pub dirty: bool,
    /// BundledSignal: each colour's strength.
    pub bundled: [i32; 16],
    /// Each emitting face: (weak, strong).
    pub outputs: HashMap<(Pos, usize), (i32, i32)>,
    /// A member has an input signal filter (timer, sensor): the network ticks it (RedstoneConduitNetwork.tickEnd).
    pub ticking: bool,
}

/// ConnectivityTool.shouldAutoConnectRedstone: the redstone-aware blocks.
fn redstone_aware(block: &str) -> bool {
    let b = block.strip_prefix("minecraft:").unwrap_or(block);
    matches!(
        b,
        "redstone_lamp" | "dispenser" | "dropper" | "note_block" | "piston" | "sticky_piston" | "tnt" | "redstone_wire" | "repeater"
            | "comparator" | "lever" | "redstone_torch" | "redstone_wall_torch" | "redstone_block" | "observer" | "daylight_detector"
            | "target" | "hopper" | "powered_rail" | "activator_rail" | "detector_rail" | "trapped_chest" | "tripwire_hook"
            | "light_weighted_pressure_plate" | "heavy_weighted_pressure_plate" | "command_block" | "crafter"
    ) || b.ends_with("_button")
        || b.ends_with("_pressure_plate")
        || b.ends_with("_door")
        || b.ends_with("_trapdoor")
        || b.ends_with("_fence_gate")
}

pub(crate) fn external(sv: &Sv<'_>, pos: Pos, c: &Conduit, d: usize) -> bool {
    match c.forced(d) {
        Some(DISABLED) => false,
        Some(IN_OUT | OUTPUT | INPUT) => true,
        _ => {
            let n = sv.block(step(pos, d));
            !is_bundle_id(&n) && redstone_aware(&n)
        }
    }
}

/// getExternalPowerLevel of face `d`: the signal the neighbour gives towards the conduit (the network's own output
/// held at 0 while it reads).
pub(crate) fn face_input(sv: &Sv<'_>, pos: Pos, d: usize) -> i32 {
    let n = step(pos, d);
    reading(|| sv.level.signal(&*sv.host, n, FACES[d]).unwrap_or(0))
}

fn update(sv: &mut Sv<'_>, id: u32) {
    let members = members(id);
    let mut bundled = [0i32; 16];
    let mut outs: HashMap<(Pos, usize), (i32, i32)> = HashMap::new();
    let mut cons: Vec<(Pos, Conduit)> = Vec::new();
    for p in &members {
        let Some(b) = sv.bundle_at(*p) else { continue };
        let Some(i) = find(&b, Base::Redstone) else { continue };
        cons.push((*p, b[i].clone()));
    }
    for (p, c) in &cons {
        for d in (0..6).filter(|d| c.has_ext(*d) && accepts_output(c.mode(*d))) {
            // acceptSignalsForDir: not from another redstone conduit.
            if sv.bundle_at(step(*p, d)).is_some_and(|nb| find(&nb, Base::Redstone).is_some()) {
                continue;
            }
            let raw = face_input(sv, *p, d);
            let level = super::signal_filters::apply_input(sv, c, *p, d, raw);
            let col = c.rs_input_color(d) as usize;
            bundled[col] = (bundled[col] + level).min(15);
        }
    }
    // The stateful output filters' new item NBT (Java keeps it on the filter in the conduit).
    let mut states: Vec<(Pos, usize, ItemStack)> = Vec::new();
    let mut ticking = false;
    for (p, c) in &cons {
        for d in (0..6).filter(|d| accepts_input(c.mode(*d))) {
            let (weak, state) = super::signal_filters::apply_output(sv, c, *p, d, c.rs_output_color(d), &bundled);
            states.extend(state.map(|s| (*p, d, s)));
            outs.insert((*p, d), (weak, if c.rs_strong(d) { weak } else { 0 }));
        }
        ticking |= (0..6).any(|d| super::signal_filters::input_filter(&*sv.host, c, d).is_some());
    }
    for (p, d, s) in states {
        if let Some(mut b) = sv.bundle_at(p) {
            if let Some(i) = find(&b, Base::Redstone) {
                b[i].set_stack(&*sv.host, "inputFilterUpgrades", d, Some(&s));
                let mut c = Compound::new();
                c.insert(js("conduits"), conduits_tag(&b));
                sv.merge(p, c);
            }
        }
    }
    if std::env::var_os("EIO_DEBUG_DATA").is_some() {
        eprintln!("[eio] redstone net {id} members {members:?} bundled {bundled:?} outs {outs:?}");
    }
    let changed = nets(|n| {
        let Some(r) = n.nets.get_mut(&id).and_then(|x| x.redstone.as_mut()) else { return false };
        let changed = r.outputs != outs || r.bundled != bundled;
        r.outputs = outs;
        r.bundled = bundled;
        r.dirty = false;
        r.ticking = ticking;
        changed
    });
    if changed {
        // notifyNeigborsOfSignalUpdate: every member's neighbours, and theirs (strong signals pass on).
        for p in &members {
            if let Some(state) = sv.level.block_state(&*sv.host, *p) {
                let _ = sv.level.update_neighbors(sv.host, *p, state, NeighbourUpdate::Neighbours);
                for d in 0..6 {
                    let n = step(*p, d);
                    if !sv.is_bundle(n) {
                        let _ = sv.level.update_neighbors(sv.host, n, state, NeighbourUpdate::NeighboursExcept(FACES[opposite(d)]));
                    }
                }
            }
        }
        // The other conduits' redstone control reads the channels.
        for p in &members {
            receptors_changed(&sv.dim, *p);
        }
    }
}

pub(crate) fn tick(sv: &mut Sv<'_>, id: u32) {
    let members = members(id);
    let dim = sv.dim.clone();
    let touched = st(|s| members.iter().any(|p| s.rs_dirty.contains(&(dim.clone(), *p))));
    let (dirty, ticking) = nets(|n| n.nets.get(&id).and_then(|x| x.redstone.as_ref()).map_or((false, false), |r| (r.dirty, r.ticking)));
    // checkTickingFilters: each member's timers count; one at its time (or the sensor) reads the inputs again.
    let mut due = false;
    if ticking {
        for p in &members {
            let Some(b) = sv.bundle_at(*p) else { continue };
            let Some(i) = find(&b, Base::Redstone) else { continue };
            for d in 0..6 {
                due |= super::signal_filters::tick(sv, &b[i], *p, d);
            }
        }
    }
    if dirty || touched || due {
        update(sv, id);
    }
}

/// getInternalRedstoneSignalForColor: the bundle's redstone network's channel.
pub(crate) fn internal_signal(dim: &str, pos: Pos, color: i32) -> i32 {
    let Some(id) = super::nets::net_of(dim, pos, Base::Redstone) else { return 0 };
    nets(|n| n.nets.get(&id).and_then(|x| x.redstone.as_ref()).map_or(0, |r| r.bundled[color.clamp(0, 15) as usize]))
}

/// `block_signal`: isProvidingWeakPower / isProvidingStrongPower of the bundle's face, from the network's answer.
pub(crate) fn block_signal(dim: &str, pos: Pos, d: usize, direct: bool) -> i32 {
    if READING.load(Ordering::SeqCst) {
        return 0;
    }
    let Some(id) = super::nets::net_of(dim, pos, Base::Redstone) else { return 0 };
    let v = nets(|n| n.nets.get(&id).and_then(|x| x.redstone.as_ref()).and_then(|r| r.outputs.get(&(pos, d)).copied()));
    v.map_or(0, |(weak, strong)| if direct { strong } else { weak })
}

/// canConnectRedstone: the face (or the wire's side of it) has a redstone conduit's external connection.
pub(crate) fn connects(dim: &str, pos: Pos, d: usize) -> bool {
    let Some(id) = super::nets::net_of(dim, pos, Base::Redstone) else { return false };
    nets(|n| n.nets.get(&id).and_then(|x| x.redstone.as_ref()).is_some_and(|r| r.outputs.contains_key(&(pos, d)) || r.outputs.contains_key(&(pos, opposite(d)))))
}

pub(crate) fn rs_dirty(dim: &str, pos: Pos) {
    if let Some(id) = super::nets::net_of(dim, pos, Base::Redstone) {
        nets(|n| {
            if let Some(r) = n.nets.get_mut(&id).and_then(|x| x.redstone.as_mut()) {
                r.dirty = true;
            }
        });
    }
}

/// InsulatedRedstoneConduit.onBlockActivated: a dye on an arm sets its colour (the output one where it emits); the
/// wrench joins (both faces NOT_SET first), forces an external face IN_OUT, cycles it, or disconnects.
pub(crate) fn activated(sv: &mut Sv<'_>, pos: Pos, b: &mut Vec<Conduit>, i: usize, held: Option<&ItemStack>, hit: Hit) -> bool {
    let wrench = held.is_some_and(|h| sid(h) == WRENCH);
    if let (Some(col), Some(d)) = (held.and_then(dye_of), hit.comp.dir.filter(|_| hit.comp.kind != Ck::Core)) {
        let key = if accepts_input(b[i].mode(d)) { "outputSignalColor" } else { "inputSignalColor" };
        b[i].set_dir_i(key, d, col);
        sv.write_bundle(pos, b);
        rs_dirty(&sv.dim, pos);
        return true;
    }
    if !wrench {
        return false;
    }
    match hit.comp.dir.filter(|_| hit.comp.kind != Ck::Core) {
        None => {
            let d = hit.face;
            let n = step(pos, d);
            if let Some(mut nb) = sv.bundle_at(n) {
                if let Some(j) = find(&nb, Base::Redstone) {
                    if nb[j].mode(opposite(d)) == DISABLED {
                        nb[j].force(opposite(d), NOT_SET);
                        sv.write_bundle(n, &nb);
                    }
                }
                b[i].force(d, NOT_SET);
                return super::bundle::connect(sv, pos, b, i, d);
            }
            b[i].force(d, IN_OUT);
            b[i].ext |= 1 << d;
            sv.write_bundle(pos, b);
            super::nets::destroy_at(sv, pos, Base::Redstone);
            true
        }
        Some(d) => {
            if b[i].has_ext(d) {
                let next = (b[i].mode(d) + 1) % 5;
                b[i].force(d, next);
                if !external(sv, pos, &b[i], d) {
                    b[i].ext &= !(1 << d);
                }
                sv.write_bundle(pos, b);
                super::nets::destroy_at(sv, pos, Base::Redstone);
            } else if b[i].has_conn(d) {
                super::bundle::disconnect(sv, pos, b, i, d);
            }
            true
        }
    }
}

/// The probe's lines for a redstone conduit.
pub(crate) fn probe_lines(sv: &mut Sv<'_>, pos: Pos, c: &Conduit, net: Option<u32>, lines: &mut Vec<String>) {
    let l = |sv: &Sv<'_>, k: &str, e: &str| super::lang(&*sv.host, k, e);
    if c.ext == 0 {
        lines.push(format!("\u{a7}a{}", l(sv, "enderio.gui.conduit_probe.redstone.heading.no_connections", "Redstone Conduit has no external connections")));
    }
    for d in (0..6).filter(|d| c.has_ext(*d)) {
        let name = sv.block(step(pos, d));
        lines.push(format!("\u{a7}a{}", l(sv, "enderio.gui.conduit_probe.redstone.heading", "Redstone Conduit connection to: %s").replacen("%s", &name, 1)));
        let out = net.and_then(|id| nets(|n| n.nets.get(&id).and_then(|x| x.redstone.as_ref()).and_then(|r| r.outputs.get(&(pos, d)).copied()))).unwrap_or((0, 0));
        if accepts_input(c.mode(d)) {
            lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.redstone.strong", " - Provides strong signal level %s").replacen("%s", &out.1.to_string(), 1)));
            lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.redstone.weak", " - Provides weak signal level %s").replacen("%s", &out.0.to_string(), 1)));
        }
        if accepts_output(c.mode(d)) {
            let v = face_input(sv, pos, d);
            lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.redstone.external", " - Reads redstone level %s").replacen("%s", &v.to_string(), 1)));
        }
    }
}
