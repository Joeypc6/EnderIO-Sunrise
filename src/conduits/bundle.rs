//! The bundle itself: its tick (TileConduitBundle.doUpdate: external connections, networks, the conduits' shares,
//! the block state's arms), the right clicks (AbstractItemConduit.onItemUse, BlockConduitBundle.onBlockActivated: the
//! conduit items, facades, the probe, the Yeta wrench), adding and removing conduits, joining them, and breaking.

use super::model::*;
use super::model::Hit;
use super::nets::{build_network, destroy_at, net_of, nets, receptors_changed};
use super::{Sv, st};
use crate::util::*;
use mod_api::*;

// ---- External connections (canConnectToExternal)

pub(crate) fn can_connect_external(sv: &mut Sv<'_>, pos: Pos, c: &Conduit, d: usize) -> bool {
    match c.def.base {
        Base::Energy => super::energy::external(sv, pos, d),
        Base::Item => super::items::external(sv, pos, d),
        Base::Fluid => super::fluids::external(sv, pos, d),
        Base::Redstone => super::redstone::external(sv, pos, c, d),
        Base::Data => super::data::external(sv, pos, d),
        Base::Me => super::me::external(sv, pos, d),
    }
}

/// AbstractConduit.updateConnections: drop the external connections that went, add the new ones (not where a
/// conduit connection is); a joined conduit whose neighbour went without a break lets go. True when one changed.
fn update_externals(sv: &mut Sv<'_>, pos: Pos, b: &mut [Conduit]) -> bool {
    let mut changed = false;
    for c in b.iter_mut() {
        for d in 0..6 {
            if !c.has_conn(d) {
                continue;
            }
            let n = step(pos, d);
            if sv.loaded(n) && sv.bundle_at(n).is_none_or(|nb| find(&nb, c.def.base).is_none_or(|j| !nb[j].has_conn(opposite(d)))) {
                c.conns &= !(1 << d);
                changed = true;
            }
        }
        let mut ext = 0u8;
        for d in 0..6 {
            if !c.has_conn(d) && can_connect_external(sv, pos, c, d) {
                ext |= 1 << d;
            }
        }
        if ext != c.ext {
            c.ext = ext;
            changed = true;
        }
    }
    changed
}

/// What the client draws, as a key: when it changes, the client is sent the bundle again.
fn visual_key(b: &[Conduit]) -> String {
    let mut s = String::new();
    for c in b {
        s.push_str(&format!("{}:{}:{}:{:?}", c.def.item, c.conns, c.ext, c.modes));
        if c.def.base == Base::Fluid {
            let (f, a) = c.tank();
            let cap = if c.def.tier == 1 { 1000 } else { c.tank_capacity().max(1) };
            s.push_str(&format!("{f:?}{}", a * 16 / cap));
        }
        for d in 0..6 {
            if c.def.base == Base::Energy || c.def.base == Base::Item {
                s.push_str(&format!(",{}{}", c.rs_mode(d), c.rs_color(d)));
            }
        }
        s.push(';');
    }
    s
}

/// The published shapes' layout (`hz_shapes`): a bundle saved before it publishes again.
const SHAPES_VERSION: i32 = 1;

/// TileConduitBundle.doUpdate: each conduit's updateNetwork and updateConnections; the shares are written.
pub(crate) fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut mod_api::item::containers::ModBlockEntityFields) {
    let Some(mut sv) = Sv::here(host) else { return };
    let k = sv.dp(pos);
    let mut b = load(&e.nbt);
    let mut changed = super::energy::fold_in(&sv.dim, pos, &mut e.nbt, &mut b);
    super::fluids::fold_in(&sv.dim, pos, &mut e.nbt);
    let dirty = st(|s| s.dirty.remove(&k)) || !has(&e.nbt, "hz_seen");
    if dirty {
        si(&mut e.nbt, "hz_seen", 1);
        if update_externals(&mut sv, pos, &mut b) {
            changed = true;
            st(|s| s.shapes.insert(k.clone()));
        }
        receptors_changed(&sv.dim, pos);
    }
    let t = gi(&e.nbt, "hz_t", 0).wrapping_add(1);
    si(&mut e.nbt, "hz_t", t);
    for i in 0..b.len() {
        let base = b[i].def.base;
        if net_of(&sv.dim, pos, base).is_none() {
            // setNetworkBuildFailed: try again after 200 + rand * 100 ticks.
            let key = format!("hz_retry_{}", base.name());
            let retry = gi(&e.nbt, &key, 0);
            if retry > 0 && t < retry {
                continue;
            }
            match build_network(&mut sv, pos, &b, base) {
                Some(_) => {
                    rm(&mut e.nbt, &key);
                    receptors_changed(&sv.dim, pos);
                }
                None => {
                    let wait = 200 + (sv.float() * 100.0) as i32;
                    si(&mut e.nbt, &key, t.wrapping_add(wait));
                }
            }
        }
    }
    // The energy conduit's share of its network.
    if let Some(i) = find(&b, Base::Energy) {
        if let Some(id) = net_of(&sv.dim, pos, Base::Energy) {
            let v = nets(|n| n.nets.get(&id).and_then(|x| x.energy.as_ref()).and_then(|en| en.stored.get(&pos).copied()));
            if let Some(v) = v.filter(|v| *v != b[i].energy()) {
                si(&mut b[i].nbt, "energyStoredRF", v);
                changed = true;
            }
        }
    }
    // The fluid conduit's share of its network.
    if let Some(i) = find(&b, Base::Fluid) {
        if let Some(id) = net_of(&sv.dim, pos, Base::Fluid) {
            let share = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref().map(|f| super::fluids::share(f, &x.members, pos))));
            if let Some((fl, v)) = share {
                let fl = fl.filter(|_| v > 0);
                if b[i].tank() != (fl.clone(), v) {
                    b[i].set_tank(fl.as_deref(), v);
                    changed = true;
                }
            }
        }
    }
    if super::screen::tick(&mut sv, pos, e, &mut b) {
        changed = true;
    }
    if changed {
        save(&b, &mut e.nbt);
    }
    // A bundle left on the old hardened block (the port's swap before `explosion_resistance` read the facade) moves
    // back to the plain one.
    if sv.block(pos) == BUNDLE_HARDENED {
        super::facades::queue_swap(&sv, pos);
    }
    // The block's shapes follow the conduits (Java's collidable components, published by the block entity; a facade
    // makes a full block). The block state's arms stay as the declared fallback shape and for the chunk mesh.
    if st(|s| s.shapes.remove(&k)) || gi(&e.nbt, "hz_shapes", 0) != SHAPES_VERSION {
        let m = arm_mask(&b);
        for d in 0..6 {
            set_prop_in(sv.host, sv.level, pos, PROP_NAMES[d], if m & (1 << d) != 0 { "true" } else { "false" });
        }
        let faced = super::facades::bundle_facade(&e.nbt).is_some();
        set_prop_in(sv.host, sv.level, pos, "opaque", if faced { "true" } else { "false" });
        let boxes = shape_boxes(&b, faced);
        if let Some(be) = sv.host.block_entity(sv.level, pos) {
            let shapes = BlockEntityShapes { outline: boxes.clone(), collision: boxes };
            if be.set_shapes(sv.host, Some(shapes)).is_ok() {
                si(&mut e.nbt, "hz_shapes", SHAPES_VERSION);
            }
        }
    }
    // The ME conduit's grid node, every tick.
    if let Some(i) = find(&b, Base::Me) {
        super::me::tick(&mut sv, pos, &b[i]);
    }
    let key = visual_key(&b) + &gs(&e.nbt, "paintSource").unwrap_or_default();
    if gs(&e.nbt, "hz_vis").unwrap_or_default() != key {
        ss(&mut e.nbt, "hz_vis", &key);
        sv.sync(pos);
    }
}

/// `level_tick_post`: the networks, then the bundles to take away (the last conduit wrenched off).
pub(crate) fn level_tick(sv: &mut Sv<'_>) {
    super::nets::level_tick(sv);
    super::me::level_tick(sv);
    let dim = sv.dim.clone();
    let removals: Vec<Pos> = st(|s| {
        let (now, later): (Vec<_>, Vec<_>) = s.removals.drain().partition(|(d, _)| *d == dim);
        s.removals = later.into_iter().collect();
        now.into_iter().map(|(_, p)| p).collect()
    });
    let swaps: Vec<Pos> = st(|s| {
        let (now, later): (Vec<_>, Vec<_>) = s.harden.drain().partition(|(d, _)| *d == dim);
        s.harden = later.into_iter().collect();
        now.into_iter().map(|(_, p)| p).collect()
    });
    for p in swaps {
        super::facades::sync_block(sv, p);
    }
    for p in removals {
        let faced = sv.data(p).and_then(|d| super::facades::bundle_facade(&d)).is_some();
        if !faced && sv.bundle_at(p).is_some_and(|b| b.is_empty()) {
            if let Some(air) = sv.host.block_state_id("minecraft:air") {
                let _ = sv.level.set_block(sv.host, p, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
        }
    }
    // Reopened settings screens (a tab or a filter screen changed their layout).
    super::screen::reopen_due(sv);
}

// ---- Adding and removing conduits (TileConduitBundle.addConduit / removeConduit)

/// canConnectToConduit: neither side DISABLED towards the other, and the type's own rule (energy, fluid: one tier).
fn can_join(c: &Conduit, d: usize, other: &Conduit) -> bool {
    if c.mode(d) == DISABLED || other.mode(opposite(d)) == DISABLED || c.def.base != other.def.base {
        return false;
    }
    match c.def.base {
        // PowerConduit.canConnectToConduit: another tier joins only when ConduitConfig.canDifferentTiersConnect says so.
        Base::Energy => c.def.tier == other.def.tier || crate::config::bool(crate::config::k::ENERGY_CAN_DIFFERENT_TIERS_CONNECT),
        Base::Fluid => c.def.tier == other.def.tier,
        _ => true,
    }
}

/// onAddedToBundle: joined to the neighbours' conduits of its base type where both allow it, then the external ones.
fn added(sv: &mut Sv<'_>, pos: Pos, b: &mut [Conduit], i: usize) {
    let base = b[i].def.base;
    b[i].conns = 0;
    for d in 0..6 {
        let n = step(pos, d);
        let Some(mut nb) = sv.bundle_at(n) else { continue };
        let Some(j) = find(&nb, base) else { continue };
        if can_join(&nb[j], opposite(d), &b[i]) && can_join(&b[i], d, &nb[j]) {
            b[i].conns |= 1 << d;
            nb[j].conns |= 1 << opposite(d);
            nb[j].ext &= !(1 << opposite(d));
            sv.write_bundle(n, &nb);
            destroy_at(sv, n, base);
        }
    }
    b[i].ext = 0;
    for d in 0..6 {
        if !b[i].has_conn(d) && can_connect_external(sv, pos, &b[i], d) {
            b[i].ext |= 1 << d;
        }
    }
}

/// onAfterRemovedFromBundle: the neighbours let go, the network ends.
fn removed_conduit(sv: &mut Sv<'_>, pos: Pos, c: &Conduit) {
    let base = c.def.base;
    destroy_at(sv, pos, base);
    if base == Base::Me {
        super::me::removed(sv, pos);
    }
    for d in (0..6).filter(|d| c.has_conn(*d)) {
        let n = step(pos, d);
        let Some(mut nb) = sv.bundle_at(n) else { continue };
        let Some(j) = find(&nb, base) else { continue };
        nb[j].conns &= !(1 << opposite(d));
        sv.write_bundle(n, &nb);
        destroy_at(sv, n, base);
        sv.mark_dirty(n);
    }
}

fn metal_sound(sv: &mut Sv<'_>, pos: Pos) {
    // ConduitUtil.playBreakSound(SoundType.METAL): (volume + 1) / 2, pitch x 0.8.
    sv.sound(pos, "minecraft:block.metal.break", 1.0, 1.2);
}

fn bundle_full(sv: &mut Sv<'_>, player: u128) {
    let line = super::lang(&*sv.host, "enderio.gui.conduit_bundle_full", "Bundle Full");
    sv.action_bar(player, &line);
}

/// Adds a conduit of `def` to the bundle at `pos`: false when it's full (or already has the type).
/// A new conduit of `def` placed by `player` (the ME conduit keeps its owner: ItemMEConduit.createConduit).
fn new_conduit(def: &'static Def, player: u128) -> Conduit {
    let mut c = Conduit::new(def);
    if def.base == Base::Me {
        super::me::set_owner(&mut c, player);
    }
    c
}

fn add_conduit(sv: &mut Sv<'_>, pos: Pos, def: &'static Def, player: u128) -> bool {
    let Some(mut b) = sv.bundle_at(pos) else { return false };
    if b.len() >= MAX_CONDUITS || find(&b, def.base).is_some() {
        return false;
    }
    b.push(new_conduit(def, player));
    let i = b.len() - 1;
    added(sv, pos, &mut b, i);
    sv.write_bundle(pos, &b);
    for d in 0..6 {
        receptors_changed(&sv.dim, step(pos, d));
    }
    true
}

fn remove_conduit(sv: &mut Sv<'_>, pos: Pos, b: &mut Vec<Conduit>, i: usize) -> Conduit {
    let c = b.remove(i);
    removed_conduit(sv, pos, &c);
    c
}

/// ConduitUtil.connectConduits: joined to the neighbour's conduit there if both allow it; both networks end.
pub(crate) fn connect(sv: &mut Sv<'_>, pos: Pos, b: &mut [Conduit], i: usize, d: usize) -> bool {
    let n = step(pos, d);
    let base = b[i].def.base;
    let Some(mut nb) = sv.bundle_at(n) else { return false };
    let Some(j) = find(&nb, base) else { return false };
    if !(can_join(&b[i], d, &nb[j]) && can_join(&nb[j], opposite(d), &b[i])) {
        return false;
    }
    b[i].conns |= 1 << d;
    b[i].ext &= !(1 << d);
    nb[j].conns |= 1 << opposite(d);
    nb[j].ext &= !(1 << opposite(d));
    sv.write_bundle(pos, b);
    sv.write_bundle(n, &nb);
    destroy_at(sv, pos, base);
    destroy_at(sv, n, base);
    true
}

/// ConduitUtil.disconnectConduits: both sides let go, both networks end.
pub(crate) fn disconnect(sv: &mut Sv<'_>, pos: Pos, b: &mut [Conduit], i: usize, d: usize) {
    let n = step(pos, d);
    let base = b[i].def.base;
    b[i].conns &= !(1 << d);
    sv.write_bundle(pos, b);
    if let Some(mut nb) = sv.bundle_at(n) {
        if let Some(j) = find(&nb, base) {
            nb[j].conns &= !(1 << opposite(d));
            sv.write_bundle(n, &nb);
        }
    }
    destroy_at(sv, pos, base);
    destroy_at(sv, n, base);
    sv.mark_dirty(pos);
    sv.mark_dirty(n);
}

fn replaceable(sv: &Sv<'_>, pos: Pos) -> bool {
    // BlockBehaviour.canBeReplaced: air and the `minecraft:replaceable` blocks (grass, snow layers, fluids...).
    let Some(state) = sv.level.block_state(&*sv.host, pos) else { return false };
    sv.host.block_states().replaceable(state).unwrap_or(false)
}

fn place_bundle(sv: &mut Sv<'_>, at: Pos) -> bool {
    let Some(state) = sv.host.block_state_id(BUNDLE) else { return false };
    sv.level.set_block(sv.host, at, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS).unwrap_or(false)
}

fn facade_sound_and_sync(sv: &mut Sv<'_>, at: Pos) {
    super::facades::queue_swap(sv, at);
    // ConduitUtil.playPlaceSound(paint's SoundType): its place sound at (volume + 1) / 2, pitch x 0.8; stone's when the
    // paint has none.
    let paint_sound = sv
        .data(at)
        .and_then(|d| super::facades::bundle_facade(&d))
        .and_then(|(_, paint)| sv.host.block_state_id(&paint))
        .and_then(|state| sv.host.block_states().sound(state));
    match paint_sound {
        Some(t) => sv.sound(at, t.place.as_str(), (t.volume + 1.0) / 2.0, t.pitch * 0.8),
        None => sv.sound(at, "minecraft:block.stone.place", 1.0, 0.8),
    }
    sv.mark_dirty(at);
    sv.sync(at);
}

// ---- The right clicks

/// A conduit, facade or probe used on a block that is no bundle (onItemUse): a new bundle where the click lands (the
/// clicked block if replaceable, else beside it), or into the bundle there.
pub(crate) fn item_use_on(host: &mut dyn ServerHost, event: &mut UseOnEvent<'_>) -> Flow {
    let Some(mut sv) = Sv::here(host) else { return Flow::Continue };
    let pos = event.pos;
    if sv.is_bundle(pos) {
        return Flow::Continue;
    }
    let Some(f) = face_of_normal(event.face) else { return Flow::Continue };
    let player = event.player;
    let held = event.stack.clone();
    if super::facades::facade_type(sid(&held)).is_some() && super::facades::paint_of(&held).is_some() {
        let at = step(pos, f);
        if let Some(drop) = super::facades::place(&mut sv, at, &held, player) {
            if !sv.creative(player) {
                sv.use_one(player);
                if let Some(d) = drop {
                    sv.give(player, d);
                }
            }
            facade_sound_and_sync(&mut sv, at);
            return Flow::Cancel;
        }
        return Flow::Continue;
    }
    let Some(def) = def_of(sid(&held)) else { return Flow::Continue };
    let at = if replaceable(&sv, pos) { pos } else { step(pos, f) };
    if replaceable(&sv, at) && !sv.is_bundle(at) {
        if place_bundle(&mut sv, at) {
            if add_conduit(&mut sv, at, def, player) {
                metal_sound(&mut sv, at);
            } else {
                bundle_full(&mut sv, player);
            }
            sv.use_one(player);
        }
        return Flow::Cancel;
    }
    if sv.bundle_at(at).is_some_and(|b| find(&b, def.base).is_none()) {
        if add_conduit(&mut sv, at, def, player) {
            metal_sound(&mut sv, at);
            sv.use_one(player);
        } else {
            bundle_full(&mut sv, player);
        }
        return Flow::Cancel;
    }
    Flow::Continue
}

/// A right click on the bundle (BlockConduitBundle.onBlockActivated and the items' onItemUseFirst): None leaves it
/// to the held item.
pub(crate) fn use_on_bundle(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let mut sv = Sv::here(host)?;
    let pos = click.pos;
    let player = click.player;
    let f = face_of_normal(click.hit.face)?;
    let held = click.stack.cloned();
    let sneaking = sv.sneaking(player);
    let consumed = Some(InteractionResult::Success);
    // A painted facade: onto the bundle clicked.
    if let Some(h) = held.as_ref().filter(|h| super::facades::facade_type(sid(h)).is_some() && super::facades::paint_of(h).is_some()) {
        if let Some(drop) = super::facades::place(&mut sv, pos, h, player) {
            if !sv.creative(player) {
                sv.use_one(player);
                if let Some(d) = drop {
                    sv.give(player, d);
                }
            }
            facade_sound_and_sync(&mut sv, pos);
            return consumed;
        }
        return if sneaking { None } else { consumed };
    }
    if let Some(def) = held.as_ref().and_then(|h| def_of(sid(h))) {
        if !sneaking {
            let b = sv.bundle_at(pos).unwrap_or_default();
            match find(&b, def.base) {
                // onItemUseFirst: another tier of the same type swaps in, the old one's drops back.
                Some(i) if b[i].def.item != def.item => {
                    let mut b = b;
                    let old = remove_conduit(&mut sv, pos, &mut b, i);
                    b.push(new_conduit(def, player));
                    let j = b.len() - 1;
                    added(&mut sv, pos, &mut b, j);
                    sv.write_bundle(pos, &b);
                    if !sv.creative(player) {
                        sv.use_one(player);
                        for d in old.drops(&*sv.host) {
                            sv.give(player, d);
                        }
                    }
                    return consumed;
                }
                Some(_) => {}
                // handleConduitClick: the type goes into this bundle.
                None => {
                    if add_conduit(&mut sv, pos, def, player) {
                        metal_sound(&mut sv, pos);
                        sv.use_one(player);
                    } else {
                        bundle_full(&mut sv, player);
                    }
                    return consumed;
                }
            }
        }
        // onItemUse: into the bundle beside the face, or a new bundle there.
        let place = step(pos, f);
        if replaceable(&sv, place) && !sv.is_bundle(place) {
            if place_bundle(&mut sv, place) {
                if add_conduit(&mut sv, place, def, player) {
                    metal_sound(&mut sv, place);
                }
                sv.use_one(player);
            }
            return consumed;
        }
        if sv.bundle_at(place).is_some_and(|b| find(&b, def.base).is_none()) {
            if add_conduit(&mut sv, place, def, player) {
                metal_sound(&mut sv, place);
                sv.use_one(player);
            }
            return consumed;
        }
    }
    // ItemConduitProbe in probe mode: the bundle's lines to the player's chat.
    if let Some(h) = held.as_ref().filter(|h| sid(h) == PROBE) {
        if probe_mode(h) == 0 {
            probe(&mut sv, pos, player);
            return consumed;
        }
        // BlockConduitBundle.handleConduitProbeClick: copy / paste on a component other than a core.
        if probe_copy_paste(&mut sv, pos, player, h, sneaking) {
            return consumed;
        }
    }
    bundle_click(&mut sv, pos, player, held.as_ref(), sneaking)
}

/// AbstractConduit.writeConnectionSettingsToNBT for face `d`.
fn write_settings(c: &Conduit, d: usize) -> Compound {
    let mut r = Compound::new();
    let short = |r: &mut Compound, k: &str, v: i32| {
        r.insert(js(k), Tag::Short(v as i16));
    };
    short(&mut r, "connectionMode", i32::from(c.mode(d)));
    match c.def.base {
        Base::Redstone => {
            short(&mut r, "inputSignalColor", c.rs_input_color(d));
            short(&mut r, "outputSignalColor", c.rs_output_color(d));
            sb(&mut r, "signalStrong", c.rs_strong(d));
        }
        // DataConduit and MEConduit have no settings of their own beyond the connection mode.
        Base::Data | Base::Me => {}
        _ => {
            short(&mut r, "extractionSignalColor", c.rs_color(d));
            short(&mut r, "extractionRedstoneMode", c.rs_mode(d));
            if c.def.base == Base::Item || (c.def.base == Base::Fluid && c.def.tier == 2) {
                short(&mut r, "inputColor", c.in_color(d));
                short(&mut r, "outputColor", c.out_color(d));
                sb(&mut r, "selfFeed", c.self_feed(d));
                sb(&mut r, "roundRobin", c.round_robin(d));
                r.insert(js("outputPriority"), Tag::Int(c.priority(d)));
            }
        }
    }
    r
}

/// readConduitSettingsFromNBT / readTypeSettings.
fn read_settings(c: &mut Conduit, d: usize, r: &Compound) {
    if has(r, "connectionMode") {
        let m = gi(r, "connectionMode", i32::from(default_mode(c.def.base))).clamp(0, 4) as u8;
        c.set_mode(d, m);
    }
    let dir = DIR_NAMES[d];
    match c.def.base {
        Base::Redstone => {
            c.set_dir_i("inputSignalColor", d, gi(r, "inputSignalColor", RED).clamp(0, 15));
            c.set_dir_i("outputSignalColor", d, gi(r, "outputSignalColor", GREEN).clamp(0, 15));
            c.set_dir_i("signalStrong", d, i32::from(gi(r, "signalStrong", 0) != 0));
        }
        Base::Data | Base::Me => {}
        _ => {
            c.set_rs_color(d, gi(r, "extractionSignalColor", RED).clamp(0, 15));
            let key = if c.def.base == Base::Energy { "pRsMode" } else { "extRM" };
            c.set_short(&format!("{key}.{dir}"), gi(r, "extractionRedstoneMode", 0).clamp(0, 3));
            if c.def.base == Base::Item || (c.def.base == Base::Fluid && c.def.tier == 2) {
                c.set_short(&format!("inSC.{dir}"), gi(r, "inputColor", GREEN).clamp(0, 15));
                c.set_short(&format!("outSC.{dir}"), gi(r, "outputColor", GREEN).clamp(0, 15));
                c.set_dir_i("selfFeed", d, i32::from(gi(r, "selfFeed", 0) != 0));
                c.set_dir_i("roundRobin", d, i32::from(gi(r, "roundRobin", 0) != 0));
                c.set_dir_i("priority", d, gi(r, "outputPriority", 0));
            }
        }
    }
}

fn reach(sv: &Sv<'_>, player: u128) -> f64 {
    if sv.creative(player) { 5.0 } else { 4.5 }
}

fn hits(sv: &Sv<'_>, pos: Pos, player: u128, b: &[Conduit], mode: Mode) -> Vec<Hit> {
    let Some((eye, look)) = sv.eye_and_look(player) else { return Vec::new() };
    ray_all(eye, look, reach(sv, player), pos, b, mode)
}

/// ItemConduitProbe.copyPasteSettings: sneaking copies the settings of every conduit with an external connection on
/// the face looked at into the probe; else they are pasted onto the conduits that have or may have one there.
fn probe_copy_paste(sv: &mut Sv<'_>, pos: Pos, player: u128, held: &ItemStack, sneaking: bool) -> bool {
    let Some(mut b) = sv.bundle_at(pos) else { return false };
    let Some(hit) = hits(sv, pos, player, &b, Mode::All).into_iter().next() else { return false };
    if hit.comp.kind == Ck::Core {
        return false;
    }
    let Some(d) = hit.comp.dir else { return false };
    if sneaking {
        let mut data = Compound::new();
        for c in b.iter().filter(|c| c.has_ext(d)) {
            data.insert(js(c.def.base.java()), Tag::Compound(write_settings(c, d)));
        }
        if data.is_empty() {
            return false;
        }
        si(&mut data, "probeMode", 1);
        let mut new = held.clone();
        set_custom_data(&mut new, data);
        sync_probe_model(&mut new);
        sv.set_held(player, Some(new));
        let line = super::lang(&*sv.host, "enderio.gui.probe.copied", "Copied conduit settings");
        sv.action_bar(player, &line);
        return true;
    }
    let Some(data) = custom_data(held) else { return false };
    let mut done = false;
    for k in 0..b.len() {
        let Some(r) = gc(&data, b[k].def.base.java()).cloned() else { continue };
        let c = b[k].clone();
        if !c.has_ext(d) && !can_connect_external(sv, pos, &c, d) {
            continue;
        }
        read_settings(&mut b[k], d, &r);
        done = true;
    }
    if !done {
        return false;
    }
    sv.write_bundle(pos, &b);
    receptors_changed(&sv.dim, pos);
    super::redstone::rs_dirty(&sv.dim, pos);
    sv.mark_dirty(pos);
    let line = super::lang(&*sv.host, "enderio.gui.probe.pasted", "Pasted conduit settings");
    sv.action_bar(player, &line);
    true
}

/// The item model of each probe mode (1.12's `probe` and `copy`): custom_model_data flag 0, set from the mode.
pub(crate) fn sync_probe_model(stack: &mut ItemStack) {
    let copy = probe_mode(stack) == 1;
    if copy {
        let mut data = Compound::new();
        data.insert(js("flags"), Tag::List(vec![Tag::Byte(1)].into()));
        set_component(stack, "minecraft:custom_model_data", Some(Tag::Compound(data)));
    } else {
        set_component(stack, "minecraft:custom_model_data", None);
    }
}

/// BlockConduitBundle.onBlockActivated past the conduit items: the wrench's dismantle, then the components hit.
fn bundle_click(sv: &mut Sv<'_>, pos: Pos, player: u128, held: Option<&ItemStack>, sneaking: bool) -> Option<InteractionResult> {
    let wrench = held.is_some_and(|h| sid(h) == WRENCH);
    if wrench && sneaking {
        // handleWrenchClick: removedByPlayer, one conduit with its drops.
        remove_by_player(sv, pos, player, true);
        return Some(InteractionResult::Success);
    }
    let mode = display_mode(held);
    let b = sv.bundle_at(pos).unwrap_or_default();
    for hit in hits(sv, pos, player, &b, mode) {
        match hit.comp.kind {
            Ck::Internal => {
                if mode.is_all() {
                    return Some(InteractionResult::Success);
                }
            }
            Ck::External => {
                // The per-side settings screen (ExternalConnectionContainer): the menu opens on this face.
                let Some(d) = hit.comp.dir else { continue };
                super::screen::open_face(sv, pos, player, d);
                return Some(InteractionResult::Success);
            }
            _ => {
                let Some(base) = hit.comp.base else { continue };
                if !mode.renders(base) {
                    continue;
                }
                if conduit_activated(sv, pos, player, base, held, hit) {
                    return Some(InteractionResult::Success);
                }
            }
        }
    }
    // Nothing of the bundle's took it: no menu (only a plate opens one); sneaking leaves it to the held item.
    if sneaking { None } else { Some(InteractionResult::Success) }
}

/// IConduit.onBlockActivated of the conduit hit: a dye on its band, the wrench's connect / disconnect / mode.
fn conduit_activated(sv: &mut Sv<'_>, pos: Pos, player: u128, base: Base, held: Option<&ItemStack>, hit: Hit) -> bool {
    let Some(mut b) = sv.bundle_at(pos) else { return false };
    let Some(i) = find(&b, base) else { return false };
    if held.is_some_and(|h| sid(h) == PROBE) {
        return false;
    }
    let wrench = held.is_some_and(|h| sid(h) == WRENCH);
    // PowerConduit: a dye on a shown band sets the extraction signal colour.
    if base == Base::Energy {
        if let (Some(col), Some(d)) = (held.and_then(dye_of), hit.comp.dir) {
            if b[i].mode(d) != DISABLED && b[i].rs_mode(d) != RS_IGNORE {
                b[i].set_rs_color(d, col);
                sv.write_bundle(pos, &b);
                receptors_changed(&sv.dim, pos);
                return true;
            }
        }
    }
    if base == Base::Redstone {
        return super::redstone::activated(sv, pos, &mut b, i, held, hit);
    }
    // AbstractTankConduit (the normal and pressurized fluid conduits): an empty bucket, or a fluid container.
    if base == Base::Fluid && b[i].def.tier < 2 && !wrench {
        if let Some(h) = held {
            if let Some(done) = super::fluids::tank_click(sv, pos, player, h) {
                return done;
            }
        }
    }
    // DataConduit.onBlockActivated is the same wrench logic as the energy, item and fluid conduits'; MEConduit's too,
    // with its own two modes.
    if !wrench || !matches!(base, Base::Energy | Base::Item | Base::Fluid | Base::Data | Base::Me) {
        return false;
    }
    match hit.comp.dir.filter(|_| hit.comp.kind != Ck::Core) {
        None => {
            // On the core, at the face hit: a disabled face comes back, else join the neighbour there.
            let d = hit.face;
            if b[i].mode(d) == DISABLED {
                let m = next_mode(DISABLED);
                b[i].set_mode(d, m);
                let c = b[i].clone();
                if !c.has_conn(d) && can_connect_external(sv, pos, &c, d) {
                    b[i].ext |= 1 << d;
                }
                sv.write_bundle(pos, &b);
                destroy_at(sv, pos, base);
                sv.mark_dirty(pos);
                return true;
            }
            connect(sv, pos, &mut b, i, d)
        }
        Some(d) => {
            if b[i].has_ext(d) {
                let m = if base == Base::Me { super::me::next_mode(b[i].mode(d)) } else { next_mode(b[i].mode(d)) };
                b[i].set_mode(d, m);
                sv.write_bundle(pos, &b);
                receptors_changed(&sv.dim, pos);
                // setConnectionMode notifies the block beside it (a bank looks at its receptors again).
                if let Some(state) = sv.level.block_state(&*sv.host, pos) {
                    let _ = sv.level.neighbor_changed(sv.host, step(pos, d), state);
                }
            } else if b[i].has_conn(d) {
                disconnect(sv, pos, &mut b, i, d);
            }
            true
        }
    }
}

// ---- Breaking (BlockConduitBundle.removedByPlayer and breakConduit)

/// One conduit (the one looked at) leaves with its drops (not in creative). True when the bundle is now empty.
/// `wrenched`: the sneak + wrench dismantle, which takes the empty block away itself.
pub(crate) fn remove_by_player(sv: &mut Sv<'_>, pos: Pos, player: u128, wrenched: bool) -> bool {
    let Some(mut b) = sv.bundle_at(pos) else { return true };
    let held = sv.held(player);
    let creative = sv.creative(player);
    // BlockConduitBundle.removedByPlayer: a facade drawn solid goes first, the conduits stay.
    let facade = sv.data(pos).and_then(|d| super::facades::bundle_facade(&d));
    if let Some((t, paint)) = facade.as_ref() {
        if !super::facades::hides_facades(held.as_ref()) || b.is_empty() {
            sv.merge(pos, super::facades::facade_fields(None));
            super::facades::queue_swap(sv, pos);
            if !creative {
                let drops: Vec<ItemStack> = super::facades::facade_stack(*t, paint).into_iter().collect();
                sv.spawn(pos, drops);
            }
            sv.mark_dirty(pos);
            sv.sync(pos);
            let empty = b.is_empty();
            if empty && wrenched {
                let k = sv.dp(pos);
                st(|s| s.removals.insert(k));
            }
            return empty;
        }
    }
    let mode = display_mode(held.as_ref());
    let mut drops = Vec::new();
    let mut hit_bases: Vec<Option<Base>> = hits(sv, pos, player, &b, mode).into_iter().map(|h| h.comp.base).collect();
    if hit_bases.is_empty() {
        // The block's shape is wider than the components: a break that meets none acts on the connectors.
        hit_bases.push(None);
    }
    if let Some(hit) = hit_bases.into_iter().find(|h| h.is_none_or(|t| mode.renders(t))) {
        match hit {
            Some(t) => {
                if let Some(i) = find(&b, t) {
                    let c = remove_conduit(sv, pos, &mut b, i);
                    drops.extend(c.drops(&*sv.host));
                }
            }
            None => {
                // A connector: the unconnected conduits, or (none) every one shown.
                let loose: Vec<usize> = (0..b.len()).filter(|&i| !b[i].has_connections() && mode.renders(b[i].def.base)).collect();
                let take: Vec<usize> = if loose.is_empty() { (0..b.len()).filter(|&i| mode.renders(b[i].def.base)).collect() } else { loose };
                for i in take.into_iter().rev() {
                    let c = remove_conduit(sv, pos, &mut b, i);
                    drops.extend(c.drops(&*sv.host));
                }
            }
        }
    }
    sv.write_bundle(pos, &b);
    if !creative {
        sv.spawn(pos, drops);
    }
    let empty = b.is_empty();
    if empty && wrenched {
        let k = sv.dp(pos);
        st(|s| s.removals.insert(k));
    }
    empty
}

/// `break_block`: a player's break takes one conduit; the block stays while any is left.
pub(crate) fn break_block(host: &mut dyn ServerHost, pos: Pos) -> Flow {
    let Some(player) = host.players().acting_player().and_then(|p| p.entity().uuid(host)) else { return Flow::Continue };
    let Some(mut sv) = Sv::here(host) else { return Flow::Continue };
    if !sv.is_bundle(pos) {
        return Flow::Continue;
    }
    if remove_by_player(&mut sv, pos, player, false) { Flow::Continue } else { Flow::Cancel }
}

/// The bundle leaving the world (explosions, commands, the last conduit broken): every conduit's drops and the
/// facade; its networks end on the next level tick (a member gone).
/// The settings slots only mirror the conduits' filters and upgrades (they drop with the conduit): the caller keeps
/// the container's own contents from spilling.
pub(crate) fn removed(nbt: &Compound, drops: &mut Vec<ItemStack>) {
    if let Some((t, paint)) = super::facades::bundle_facade(nbt) {
        drops.extend(super::facades::facade_stack(t, &paint));
    }
    for c in load(nbt) {
        drops.extend(c.drops_raw());
    }
}

// ---- The probe

/// getConduitProbeInformation of each conduit (PacketConduitProbe): sent to the player's chat.
fn probe(sv: &mut Sv<'_>, pos: Pos, player: u128) {
    let Some(b) = sv.bundle_at(pos) else { return };
    let mut lines: Vec<String> = Vec::new();
    for c in &b {
        let net = net_of(&sv.dim, pos, c.def.base);
        if net.is_none() {
            lines.push(format!("\u{a7}c{}", super::lang(&*sv.host, "enderio.gui.conduit.network.unloaded", "Conduit partially in unloaded chunk(s)")));
        }
        match c.def.base {
            Base::Energy => super::energy::probe_lines(sv, pos, c, net, &mut lines),
            Base::Redstone => super::redstone::probe_lines(sv, pos, c, net, &mut lines),
            Base::Item => super::items::probe_lines(sv, pos, c, net, player, &mut lines),
            // AbstractConduit.getConduitProbeInformation: only the unloaded line above.
            Base::Fluid | Base::Data | Base::Me => {}
        }
    }
    for line in lines {
        sv.tell(player, &line);
    }
}

// ---- The wrench's and the probe's mode (PacketYetaWrenchDisplayMode / PacketConduitProbeMode)

pub(crate) const CHANNEL: &str = "enderio:conduit_tool";

/// `net_from_client`: sneak + wheel changed the held wrench's display mode or the probe's mode. The server checks
/// the slot is the player's selected one and the item is what it says.
pub(crate) fn net_from_client(host: &mut dyn ServerHost, player: u128, data: &[u8]) {
    if data.len() != 2 || data[1] > 8 {
        return;
    }
    let Some(sv) = Sv::here(host) else { return };
    let mut sv = sv;
    if sv.host.player(player).and_then(|p| p.selected_slot(&*sv.host)) != Some(usize::from(data[1])) {
        return;
    }
    let Some(held) = sv.held(player) else { return };
    let forward = data[0] == 0;
    let mut new = held.clone();
    let mut c = custom_data(&held).unwrap_or_default();
    if sid(&held) == WRENCH {
        let cur = display_mode(Some(&held));
        let modes = modes(super::me::ae2_installed(&*sv.host));
        let i = modes.iter().position(|m| *m == cur).unwrap_or(2);
        let n = if forward { (i + 1) % modes.len() } else { (i + modes.len() - 1) % modes.len() };
        ss(&mut c, "DISPLAYMODE", modes[n].name());
    } else if sid(&held) == PROBE {
        let m = 1 - probe_mode(&held);
        si(&mut c, "probeMode", m);
    } else {
        return;
    }
    set_custom_data(&mut new, c);
    if sid(&held) == PROBE {
        sync_probe_model(&mut new);
    }
    sv.set_held(player, Some(new));
}
