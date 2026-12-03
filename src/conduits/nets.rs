//! The conduit networks (AbstractConduitNetwork and its subclasses): cached per base type and rebuilt only when a
//! connection changes (a place, a break, a wrench, a neighbour change), never scanned per tick. They live in memory;
//! what a conduit holds (energy, fluid) is written back into its block entity by its own tick.

use super::energy::EnergyNet;
use super::fluids::FluidNet;
use super::items::ItemNet;
use super::model::*;
use super::data::DataNet;
use super::redstone::RedstoneNet;
use super::{Sv, st};
use crate::util::*;
use mod_api::Compound;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

pub(crate) struct Net {
    pub dim: String,
    pub base: Base,
    pub members: Vec<Pos>,
    pub energy: Option<EnergyNet>,
    pub item: Option<ItemNet>,
    pub fluid: Option<FluidNet>,
    pub redstone: Option<RedstoneNet>,
    pub data: Option<DataNet>,
}

#[derive(Default)]
pub(crate) struct Nets {
    pub of: HashMap<(String, Pos, Base), u32>,
    pub nets: HashMap<u32, Net>,
    pub next: u32,
}

static NETS: Mutex<Option<Nets>> = Mutex::new(None);

/// The networks, locked for `f` (never call into the game inside).
pub(crate) fn nets<T>(f: impl FnOnce(&mut Nets) -> T) -> T {
    let mut g = NETS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Nets::default))
}

pub(crate) fn net_of(dim: &str, pos: Pos, base: Base) -> Option<u32> {
    nets(|n| n.of.get(&(dim.to_owned(), pos, base)).copied())
}

pub(crate) fn members(id: u32) -> Vec<Pos> {
    nets(|n| n.nets.get(&id).map(|x| x.members.clone())).unwrap_or_default()
}

/// destroyNetwork: the members forget it and rebuild on their next tick; each conduit keeps its share of energy and
/// fluid (written into its block entity).
pub(crate) fn destroy_network(sv: &mut Sv<'_>, id: u32) {
    let Some(net) = nets(|n| {
        let net = n.nets.remove(&id)?;
        for p in &net.members {
            n.of.remove(&(net.dim.clone(), *p, net.base));
        }
        Some(net)
    }) else {
        return;
    };
    if net.dim != sv.dim {
        return;
    }
    if let Some(en) = &net.energy {
        for (p, v) in &en.stored {
            if let Some(mut b) = sv.bundle_at(*p) {
                if let Some(i) = find(&b, Base::Energy) {
                    si(&mut b[i].nbt, "energyStoredRF", *v);
                    let mut c = Compound::new();
                    c.insert(js("conduits"), conduits_tag(&b));
                    sv.merge(*p, c);
                }
            }
        }
    }
    if let Some(f) = &net.fluid {
        for p in &net.members {
            let (fl, v) = super::fluids::share(f, &net.members, *p);
            if let Some(mut b) = sv.bundle_at(*p) {
                if let Some(i) = find(&b, Base::Fluid) {
                    b[i].set_tank(fl.as_deref(), v);
                    let mut c = Compound::new();
                    c.insert(js("conduits"), conduits_tag(&b));
                    sv.merge(*p, c);
                }
            }
        }
    }
}

pub(crate) fn destroy_at(sv: &mut Sv<'_>, pos: Pos, base: Base) {
    if let Some(id) = net_of(&sv.dim, pos, base) {
        destroy_network(sv, id);
    }
}

/// ConduitUtil.ensureValidNetwork: the conduits joined to this one, one network (the neighbours' old ones end). None
/// when a joined conduit's chunk isn't loaded (setNetworkBuildFailed).
pub(crate) fn build_network(sv: &mut Sv<'_>, pos: Pos, own: &[Conduit], base: Base) -> Option<u32> {
    let mut members = vec![pos];
    let mut seen = HashSet::from([pos]);
    let mut queue = VecDeque::from([(pos, own.to_vec())]);
    let mut old = HashSet::new();
    while let Some((at, b)) = queue.pop_front() {
        let Some(i) = find(&b, base) else { continue };
        for d in (0..6).filter(|d| b[i].has_conn(*d)) {
            let n = step(at, d);
            if seen.contains(&n) {
                continue;
            }
            if !sv.loaded(n) {
                return None;
            }
            let Some(nb) = sv.bundle_at(n) else { continue };
            if find(&nb, base).is_none() {
                continue;
            }
            seen.insert(n);
            members.push(n);
            if let Some(id) = net_of(&sv.dim, n, base) {
                old.insert(id);
            }
            queue.push_back((n, nb));
        }
    }
    for id in old {
        destroy_network(sv, id);
    }
    // The old networks wrote their shares back: read them now.
    let mut energies: HashMap<Pos, i32> = HashMap::new();
    let mut tier = 0usize;
    if let Some(i) = find(own, base) {
        energies.insert(pos, own[i].energy());
        tier = own[i].def.tier;
    }
    for p in &members[1..] {
        if let Some(nb) = sv.bundle_at(*p) {
            if let Some(j) = find(&nb, base) {
                energies.insert(*p, nb[j].energy());
            }
        }
    }
    let fluid = (base == Base::Fluid).then(|| super::fluids::net_new(sv, &members, own, pos));
    let energy = (base == Base::Energy).then(|| {
        let max_io = energy_max_io(tier.min(2));
        EnergyNet {
            max_io,
            stored: energies.into_iter().map(|(p, v)| (p, v.clamp(0, max_io))).collect(),
            receptors_dirty: true,
            ..EnergyNet::default()
        }
    });
    let dim = sv.dim.clone();
    Some(nets(|n| {
        n.next = n.next.wrapping_add(1);
        let id = n.next;
        for p in &members {
            n.of.insert((dim.clone(), *p, base), id);
        }
        let item = (base == Base::Item).then(|| ItemNet { routes_dirty: true, ..ItemNet::default() });
        let redstone = (base == Base::Redstone).then(|| RedstoneNet { dirty: true, ..RedstoneNet::default() });
        let data = (base == Base::Data).then(|| DataNet { dirty: true, ..DataNet::default() });
        n.nets.insert(id, Net { dim: dim.clone(), base, members, energy, item, fluid, redstone, data });
        id
    }))
}

/// The energy networks' receptors are looked at again (a face's mode, a neighbour, an external connection changed);
/// the item networks' routes (ItemConduitNetwork.routesChanged) and the fluid networks' outputs too.
pub(crate) fn receptors_changed(dim: &str, pos: Pos) {
    nets(|n| {
        for base in [Base::Energy, Base::Item, Base::Fluid, Base::Data] {
            let Some(id) = n.of.get(&(dim.to_owned(), pos, base)).copied() else { continue };
            let Some(x) = n.nets.get_mut(&id) else { continue };
            if let Some(e) = x.energy.as_mut() {
                e.receptors_dirty = true;
            }
            if let Some(i) = x.item.as_mut() {
                i.routes_dirty = true;
            }
            if let Some(f) = x.fluid.as_mut() {
                f.dirty = true;
            }
            if let Some(d) = x.data.as_mut() {
                d.dirty = true;
            }
        }
    });
}

/// `level_tick_post`: each network's tickEnd; members gone (a chunk unloaded, the block changed) end it.
pub(crate) fn level_tick(sv: &mut Sv<'_>) {
    let dim = sv.dim.clone();
    let ids: Vec<(u32, Base)> = nets(|n| n.nets.iter().filter(|(_, x)| x.dim == dim).map(|(id, x)| (*id, x.base)).collect());
    for (id, base) in ids {
        let members = members(id);
        let gone = members.iter().any(|p| !sv.loaded(*p) || !sv.is_bundle(*p));
        if gone {
            destroy_network(sv, id);
            continue;
        }
        match base {
            Base::Energy => super::energy::tick(sv, id),
            Base::Item => super::items::tick(sv, id),
            Base::Fluid => super::fluids::tick(sv, id),
            Base::Redstone => super::redstone::tick(sv, id),
            Base::Data => super::data::tick(sv, id),
            // MEConduitNetwork does nothing of its own: AE2's grid carries the channels.
            Base::Me => {}
        }
    }
    st(|s| s.rs_dirty.retain(|(d, _)| *d != dim));
}

// ---- Redstone control (ConduitUtil.isRedstoneControlModeMet)

/// The block's own redstone level (getExternalRedstoneLevel), cached until a neighbour changes.
pub(crate) fn external_signal(sv: &mut Sv<'_>, pos: Pos) -> i32 {
    let k = sv.dp(pos);
    if let Some(v) = st(|s| s.ext_signal.get(&k).copied()) {
        return v;
    }
    let v = super::redstone::reading(|| sv.level.best_neighbor_signal(&*sv.host, pos).unwrap_or(0));
    st(|s| s.ext_signal.insert(k, v));
    v
}

pub(crate) fn rs_met(sv: &mut Sv<'_>, pos: Pos, mode: i32, color: i32) -> bool {
    match mode {
        RS_IGNORE => true,
        RS_NEVER => false,
        _ => {
            let mut s = super::redstone::internal_signal(&sv.dim, pos, color);
            if s < 1 && color == RED {
                s = s.max(external_signal(sv, pos));
            }
            condition_met(mode, s)
        }
    }
}
