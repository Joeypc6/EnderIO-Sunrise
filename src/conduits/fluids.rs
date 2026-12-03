//! Fluid conduits (LiquidConduit, AdvancedLiquidConduit, EnderLiquidConduit and their networks). Neighbour tanks are
//! reached only through their `FLUIDS` capability (fills, drains and a fill tried in a transaction that is then rolled
//! back, for an offer), so any fork tank, machine or cauldron takes part. The conduits' own contents live in the
//! network and are written back into each bundle's block entity by its tick.

use super::Sv;
use super::model::*;
use super::nets::{members, nets, rs_met};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;

/// ConduitConfig: tier1/2/3 extractRate and maxIO, mB.
pub(crate) fn fluid_extract(tier: usize) -> i32 {
    use crate::config::{self, k};
    config::i32([k::FLUID_TIER1_EXTRACT_RATE, k::FLUID_TIER2_EXTRACT_RATE, k::FLUID_TIER3_EXTRACT_RATE][tier.min(2)])
}

pub(crate) fn fluid_max_io(tier: usize) -> i32 {
    use crate::config::{self, k};
    config::i32([k::FLUID_TIER1_MAX_IO, k::FLUID_TIER2_MAX_IO, k::FLUID_TIER3_MAX_IO][tier.min(2)])
}

// ---- Fluids by id, through the fork's fluid keys

pub(crate) fn resource(host: &dyn Host, fluid: &str) -> Option<FluidResource> {
    let key = host.fluid_key(fluid)?;
    Some(FluidResource::of(&FluidStack::new(key, 1)))
}

pub(crate) fn id_of(host: &dyn Host, r: &FluidResource) -> Option<String> {
    Some(r.to_stack(1).key()?.id(host).unwrap_or_default().to_owned())
}

pub(crate) fn external(sv: &mut Sv<'_>, pos: Pos, d: usize) -> bool {
    let n = step(pos, d);
    !sv.is_bundle(n) && sv.fluids_cap(n, opposite(d)).is_some_and(|c| c.size(sv.host) > 0)
}

/// The first drainable fluid the neighbour holds: its id and amount.
fn ext_available(sv: &mut Sv<'_>, n: Pos, face: usize) -> Option<(String, i32)> {
    let cap = sv.fluids_cap(n, face)?;
    for i in 0..cap.size(sv.host) {
        let a = cap.amount(sv.host, i);
        if a == 0 {
            continue;
        }
        if let Some(id) = cap.resource(sv.host, i).and_then(|r| id_of(&*sv.host, &r)) {
            return Some((id, a.min(i32::MAX as u32) as i32));
        }
    }
    None
}

/// What a fill would take: tried in a transaction that is rolled back.
fn ext_offer(sv: &mut Sv<'_>, n: Pos, face: usize, fluid: &str, amount: i32) -> i32 {
    if amount <= 0 {
        return 0;
    }
    let (Some(cap), Some(r)) = (sv.fluids_cap(n, face), resource(&*sv.host, fluid)) else { return 0 };
    let want = amount as u32;
    match sv.host.transaction(|host, tx| Err::<(), u32>(cap.insert(host, tx, &r, want).unwrap_or(0).min(want))) {
        Err(TransactionError::Aborted(v)) => v as i32,
        _ => 0,
    }
}

fn ext_fill(sv: &mut Sv<'_>, n: Pos, face: usize, fluid: &str, amount: i32) -> i32 {
    if amount <= 0 {
        return 0;
    }
    let (Some(cap), Some(r)) = (sv.fluids_cap(n, face), resource(&*sv.host, fluid)) else { return 0 };
    let want = amount as u32;
    sv.host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &r, want).unwrap_or(0).min(want))).unwrap_or(0) as i32
}

/// drain(FluidStack): only that fluid.
fn ext_drain(sv: &mut Sv<'_>, n: Pos, face: usize, fluid: &str, amount: i32) -> i32 {
    if amount <= 0 {
        return 0;
    }
    let (Some(cap), Some(r)) = (sv.fluids_cap(n, face), resource(&*sv.host, fluid)) else { return 0 };
    let want = amount as u32;
    sv.host.transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, &r, want).unwrap_or(0).min(want))).unwrap_or(0) as i32
}

/// autoExtractForDir: extract mode and the redstone condition.
fn auto_extract(sv: &mut Sv<'_>, c: &Conduit, pos: Pos, d: usize) -> bool {
    accepts_input(c.mode(d)) && rs_met(sv, pos, c.rs_mode(d), c.rs_color(d))
}

/// The fluid filter (FluidFilter) of a face: an empty filter passes all.
pub(crate) fn filter_passes(host: &dyn Host, c: &Conduit, d: usize, input: bool, fluid: &str) -> bool {
    let key = if input { "inputFilterUpgrades" } else { "outputFilterUpgrades" };
    let Some(s) = c.stack(host, key, d).filter(|s| sid(s) == super::filters::FLUID_FILTER) else { return true };
    let (fluids, black) = super::filters::read_fluids(&s);
    if fluids.iter().all(Option::is_none) {
        return true;
    }
    fluids.iter().flatten().any(|x| x == fluid) != black
}

#[derive(Default)]
pub(crate) struct FluidNet {
    pub tier: usize,
    pub dirty: bool,
    pub cons: HashMap<Pos, Conduit>,
    pub fluid: Option<String>,
    pub locked: bool,
    ticks_empty: i32,
    /// Normal: each conduit's tank, its push direction and token, its failed-extract counter.
    pub tanks: HashMap<Pos, i32>,
    start_dir: HashMap<Pos, usize>,
    token_seen: HashMap<Pos, i32>,
    token: i32,
    last_flow: usize,
    extract_ticks: HashMap<Pos, i32>,
    /// Pressurized: the network's one tank, its outputs and their round robin.
    pub amount: i32,
    outputs: Vec<(Pos, usize)>,
    out_at: usize,
    /// Ender: the network tanks by priority, each one's round robin.
    etanks: Vec<(Pos, usize)>,
    iters: HashMap<(Pos, usize), i32>,
}

fn rebuild(sv: &mut Sv<'_>, id: u32) {
    let members = members(id);
    let mut cons: HashMap<Pos, Conduit> = HashMap::new();
    for p in &members {
        if let Some(b) = sv.bundle_at(*p) {
            if let Some(i) = find(&b, Base::Fluid) {
                cons.insert(*p, b[i].clone());
            }
        }
    }
    nets(|n| {
        let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) else { return };
        // Pressurized: the outputs are the faces that take output.
        f.outputs = members
            .iter()
            .flat_map(|p| {
                let c = cons.get(p);
                (0..6).filter_map(move |d| c.filter(|c| c.has_ext(d) && accepts_output(c.mode(d))).map(|_| (*p, d)))
            })
            .collect();
        // Ender: NetworkTank per external connection, priority high first.
        let mut et: Vec<(Pos, usize, i32)> = members
            .iter()
            .flat_map(|p| {
                let c = cons.get(p);
                (0..6).filter_map(move |d| c.filter(|c| c.has_ext(d)).map(|c| (*p, d, c.priority(d))))
            })
            .collect();
        et.sort_by(|a, b| b.2.cmp(&a.2));
        f.etanks = et.into_iter().map(|(p, d, _)| (p, d)).collect();
        for (p, c) in &cons {
            let cap = c.tank_capacity();
            if let Some(v) = f.tanks.get_mut(p) {
                *v = (*v).min(cap);
            }
        }
        f.cons = cons;
        f.dirty = false;
    });
}

pub(crate) fn net_new(sv: &mut Sv<'_>, members: &[Pos], own: &[Conduit], pos: Pos) -> FluidNet {
    let mut f = FluidNet { dirty: true, ..FluidNet::default() };
    for p in members {
        let b = if *p == pos { Some(own.to_vec()) } else { sv.bundle_at(*p) };
        let Some(b) = b else { continue };
        let Some(i) = find(&b, Base::Fluid) else { continue };
        let c = &b[i];
        f.tier = c.def.tier;
        let (fl, amount) = c.tank();
        if f.fluid.is_none() {
            f.fluid = fl.clone();
        }
        f.locked |= c.fluid_locked();
        if fl.is_some() && fl == f.fluid {
            f.tanks.insert(*p, amount);
            f.amount += amount;
        }
    }
    f.amount = f.amount.min(1000 * members.len() as i32);
    f
}

/// The share each conduit keeps (AdvancedLiquidConduitNetwork.setConduitVolumes for the pressurized one).
pub(crate) fn share(f: &FluidNet, members: &[Pos], pos: Pos) -> (Option<String>, i32) {
    if f.tier == 1 {
        let n = members.len().max(1) as i32;
        let i = members.iter().position(|p| *p == pos).unwrap_or(0) as i32;
        let v = f.amount / n + i32::from(i < f.amount % n);
        return (f.fluid.clone(), v);
    }
    (f.fluid.clone(), f.tanks.get(&pos).copied().unwrap_or(0))
}

pub(crate) fn tick(sv: &mut Sv<'_>, id: u32) {
    if nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).is_some_and(|f| f.dirty)) {
        rebuild(sv, id);
    }
    let Some((tier, members)) = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref().map(|f| (f.tier, x.members.clone())))) else { return };
    // Each conduit's doExtract: while it succeeds every tick, after a failure every 16th.
    for p in &members {
        let Some(c) = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).and_then(|f| f.cons.get(p).cloned())) else { continue };
        if tier == 0 {
            advance_push_dir(id, *p, &c);
        }
        if !(0..6).any(|d| c.has_ext(d) && accepts_input(c.mode(d))) {
            continue;
        }
        let t = nets(|n| {
            let f = n.nets.get_mut(&id)?.fluid.as_mut()?;
            let e = f.extract_ticks.entry(*p).or_insert(0);
            let v = *e;
            *e = e.wrapping_add(1);
            Some(v)
        })
        .unwrap_or(1);
        if t & 15 != 0 {
            continue;
        }
        for d in (0..6).filter(|d| c.has_ext(*d)) {
            if auto_extract(sv, &c, *p, d) {
                let ok = match tier {
                    0 => normal_extract(sv, id, *p, &c, d),
                    1 => pressurized_extract(sv, id, *p, d),
                    _ => ender_extract(sv, id, *p, &c, d),
                };
                if ok {
                    nets(|n| {
                        if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
                            f.extract_ticks.insert(*p, 0);
                        }
                    });
                }
            }
        }
    }
    match tier {
        0 => normal_flow(sv, id, &members),
        1 => pressurized_push(sv, id),
        _ => {}
    }
}

// ---- Normal: each its own tank, pushed by token, flowing down and levelling (LiquidConduitNetwork)

fn advance_push_dir(id: u32, p: Pos, c: &Conduit) {
    nets(|n| {
        let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) else { return };
        let start = f.start_dir.get(&p).copied().unwrap_or(0);
        let mut v = (start + 1) % 6;
        while v != start && !c.connected(v) {
            v = (v + 1) % 6;
        }
        f.start_dir.insert(p, v);
    });
}

/// pushLiquid: into this conduit's tank, then each direction from its start (not back, not an auto-extracting face):
/// neighbour conduits recursively, external tanks filled.
#[allow(clippy::too_many_arguments)]
fn push_liquid(sv: &mut Sv<'_>, id: u32, p: Pos, from: Option<usize>, fluid: &str, amount: i32, token: i32, depth: u32) -> i32 {
    let Some((c, seen, start, have)) = nets(|n| {
        let f = n.nets.get(&id)?.fluid.as_ref()?;
        Some((f.cons.get(&p)?.clone(), f.token_seen.get(&p).copied(), f.start_dir.get(&p).copied().unwrap_or(0), f.tanks.get(&p).copied().unwrap_or(0)))
    }) else {
        return 0;
    };
    if seen == Some(token) || amount <= 0 || depth > 512 {
        return 0;
    }
    let cap = c.tank_capacity();
    let local = amount.min(cap - have).max(0);
    nets(|n| {
        if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
            f.token_seen.insert(p, token);
            *f.tanks.entry(p).or_insert(0) += local;
            if f.fluid.is_none() && local > 0 {
                f.fluid = Some(fluid.to_owned());
            }
        }
    });
    let mut pushed = local;
    let mut left = amount - local;
    let mut d = start;
    loop {
        if left <= 0 {
            break;
        }
        let out_ok = Some(d) != from && accepts_output(c.mode(d)) && c.connected(d) && !auto_extract(sv, &c, p, d);
        if out_ok {
            let got = if c.has_conn(d) {
                push_liquid(sv, id, step(p, d), Some(opposite(d)), fluid, left, token, depth + 1)
            } else {
                ext_fill(sv, step(p, d), opposite(d), fluid, left)
            };
            left -= got;
            pushed += got;
        }
        d = (d + 1) % 6;
        if d == start {
            break;
        }
    }
    pushed
}

/// LiquidConduit.doExtract: up to 50 mB of what the neighbour has, if this conduit's tank takes that fluid.
fn normal_extract(sv: &mut Sv<'_>, id: u32, p: Pos, c: &Conduit, d: usize) -> bool {
    let n = step(p, d);
    let face = opposite(d);
    let Some((fluid, avail)) = ext_available(sv, n, face) else { return false };
    let compatible = nets(|x| x.nets.get(&id).and_then(|x| x.fluid.as_ref()).is_none_or(|f| f.fluid.as_deref().is_none_or(|g| g == fluid)));
    if !accepts_input(c.mode(d)) || !compatible {
        return false;
    }
    let amount = avail.min(fluid_extract(0));
    let token = nets(|x| {
        x.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()).map_or(0, |f| {
            f.token += 1;
            f.token
        })
    });
    let used = push_liquid(sv, id, p, Some(d), &fluid, amount, token, 0);
    if used > 0 {
        let got = ext_drain(sv, n, face, &fluid, used);
        if got < used {
            // The source gave less than it offered: the difference comes out of this conduit's tank.
            nets(|x| {
                if let Some(f) = x.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
                    let t = f.tanks.entry(p).or_insert(0);
                    *t = (*t - (used - got)).max(0);
                }
            });
        }
        return true;
    }
    false
}

fn normal_flow(sv: &mut Sv<'_>, id: u32, members: &[Pos]) {
    let Some((fluid, locked, empty)) = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).map(|f| (f.fluid.clone(), f.locked, f.tanks.values().all(|v| *v <= 0)))) else { return };
    if empty {
        // An empty, unlocked network forgets its fluid after 40 ticks.
        nets(|n| {
            if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
                if !locked && f.fluid.is_some() {
                    f.ticks_empty += 1;
                    if f.ticks_empty > 40 {
                        f.fluid = None;
                        f.ticks_empty = 0;
                    }
                }
            }
        });
        return;
    }
    let Some(fluid) = fluid else { return };
    // Every max(1000, viscosity) / 500 ticks: water and the like every 2nd tick, lava (6000) every 12th.
    let visc = if fluid == "minecraft:lava" { 6000 } else { 1000 };
    if sv.game_time() % i64::from(visc / 500) != 0 {
        return;
    }
    let mut actions: Vec<(Pos, Pos, i32)> = Vec::new();
    let count = members.len().min(10);
    for _ in 0..count {
        let i = nets(|n| {
            n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()).map_or(0, |f| {
                if f.last_flow >= members.len() {
                    f.last_flow = 0;
                }
                let i = f.last_flow;
                f.last_flow += 1;
                i
            })
        });
        flow_from(sv, id, members[i], &fluid, &mut actions);
    }
    for (from, to, amount) in actions {
        nets(|n| {
            let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) else { return };
            let cap_to = f.cons.get(&to).map_or(0, |c| c.tank_capacity());
            let have_from = f.tanks.get(&from).copied().unwrap_or(0);
            let have_to = f.tanks.get(&to).copied().unwrap_or(0);
            let actual = amount.min(have_from).min(cap_to - have_to).max(0);
            *f.tanks.entry(from).or_insert(0) -= actual;
            *f.tanks.entry(to).or_insert(0) += actual;
        });
    }
    // When every conduit holds under 10 mB, each drains into the nearest external tank that takes it.
    let low = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).is_some_and(|f| members.iter().all(|p| f.tanks.get(p).copied().unwrap_or(0) < 10)));
    if !low {
        return;
    }
    let cons = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).map(|f| f.cons.clone()).unwrap_or_default());
    let mut externals: Vec<(Pos, usize)> = Vec::new();
    for p in members {
        let Some(c) = cons.get(p) else { continue };
        for d in (0..6).filter(|d| c.has_ext(*d)) {
            if accepts_output(c.mode(d)) && !auto_extract(sv, c, *p, d) {
                externals.push((*p, d));
            }
        }
    }
    for p in members {
        let have = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).and_then(|f| f.tanks.get(p).copied())).unwrap_or(0);
        if have <= 0 {
            continue;
        }
        let mut best: Option<(i64, Pos, usize)> = None;
        for (q, d) in &externals {
            let n = step(*q, *d);
            let dist = i64::from(n[0] - p[0]).pow(2) + i64::from(n[1] - p[1]).pow(2) + i64::from(n[2] - p[2]).pow(2);
            if best.is_none_or(|b| dist < b.0) && ext_offer(sv, n, opposite(*d), &fluid, have) > 0 {
                best = Some((dist, *q, *d));
            }
        }
        if let Some((_, q, d)) = best {
            let got = ext_fill(sv, step(q, d), opposite(d), &fluid, have);
            nets(|n| {
                if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
                    *f.tanks.entry(*p).or_insert(0) -= got;
                }
            });
        }
    }
}

/// flowFrom: down first, then the external outputs (an even share, 20 mB at most each), then level with the joined
/// conduits that aren't higher and less full.
fn flow_from(sv: &mut Sv<'_>, id: u32, p: Pos, fluid: &str, actions: &mut Vec<(Pos, Pos, i32)>) {
    let max_flow = 20;
    let Some((c, cons, mut tanks)) = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).and_then(|f| Some((f.cons.get(&p)?.clone(), f.cons.clone(), f.tanks.clone())))) else { return };
    let have = tanks.get(&p).copied().unwrap_or(0);
    if have <= 0 {
        return;
    }
    let cap = c.tank_capacity();
    if c.has_conn(0) {
        let down = step(p, 0);
        if let Some(dc) = cons.get(&down) {
            let room = dc.tank_capacity() - tanks.get(&down).copied().unwrap_or(0);
            let moved = have.min(room).min(fluid_max_io(0)).max(0);
            *tanks.entry(p).or_insert(0) -= moved;
            *tanks.entry(down).or_insert(0) += moved;
        }
    }
    let mut total = tanks.get(&p).copied().unwrap_or(0);
    if total > 0 {
        let mut requested = 0;
        let mut requests = 0;
        let mut outs: Vec<usize> = Vec::new();
        for d in (0..6).filter(|d| c.has_ext(*d) && accepts_output(c.mode(*d))) {
            if !auto_extract(sv, &c, p, d) {
                outs.push(d);
            }
        }
        for d in &outs {
            let a = ext_offer(sv, step(p, *d), opposite(*d), fluid, total);
            if a > 0 {
                requested += a;
                requests += 1;
            }
        }
        if requests > 0 {
            let per = (total.min(requested) / requests).min(max_flow);
            for d in &outs {
                let got = ext_fill(sv, step(p, *d), opposite(*d), fluid, per);
                if got > 0 {
                    *tanks.entry(p).or_insert(0) -= got;
                }
            }
        }
        total = tanks.get(&p).copied().unwrap_or(0);
    }
    if total > 0 {
        let ratio = |q: Pos, t: &HashMap<Pos, i32>| {
            let cc = cons.get(&q).map_or(0, |c| c.tank_capacity());
            if cc <= 0 { 0.0 } else { t.get(&q).copied().unwrap_or(0) as f32 / cc as f32 }
        };
        let my = ratio(p, &tanks);
        let joined: Vec<Pos> = (0..6).filter(|d| c.has_conn(*d)).map(|d| step(p, d)).filter(|q| cons.contains_key(q)).collect();
        let can = |q: Pos| q[1] <= p[1] && ratio(q, &tanks) < my;
        let (mut amount, mut capacity) = (total, cap);
        for q in joined.iter().filter(|q| can(**q)) {
            amount += tanks.get(q).copied().unwrap_or(0);
            capacity += cons.get(q).map_or(0, |c| c.tank_capacity());
        }
        if capacity > 0 {
            let target = amount as f32 / capacity as f32;
            let flow = (((target - my) * cap as f32).floor() as i32).min(max_flow);
            if flow.abs() >= 2 {
                for q in joined.iter().filter(|q| can(**q)) {
                    let qc = cons.get(q).map_or(0, |c| c.tank_capacity());
                    let v = ((target - ratio(*q, &tanks)) * qc as f32).floor() as i32;
                    if v > 0 {
                        actions.push((p, *q, v));
                    } else if v < 0 {
                        actions.push((*q, p, -v));
                    }
                }
            }
        }
    }
    nets(|n| {
        if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
            f.tanks = tanks;
        }
    });
}

// ---- Pressurized: one tank, 1000 mB a conduit, offered to the outputs in turn (AdvancedLiquidConduitNetwork)

fn pressurized_extract(sv: &mut Sv<'_>, id: u32, p: Pos, d: usize) -> bool {
    let n = step(p, d);
    let face = opposite(d);
    let Some((members, fluid, amount)) = nets(|x| x.nets.get(&id).and_then(|x| x.fluid.as_ref().map(|f| (x.members.len(), f.fluid.clone(), f.amount)))) else { return false };
    let cap = 1000 * members as i32;
    if amount >= cap {
        return false;
    }
    let max = fluid_extract(1).min(cap - amount);
    let fluid = match fluid.filter(|_| amount > 0) {
        Some(f) => f,
        None => match ext_available(sv, n, face) {
            Some((f, a)) if a > 0 => f,
            _ => return false,
        },
    };
    let got = ext_drain(sv, n, face, &fluid, max);
    if got <= 0 {
        return false;
    }
    nets(|x| {
        if let Some(f) = x.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
            f.fluid = Some(fluid);
            f.amount += got;
        }
    });
    true
}

fn pressurized_push(sv: &mut Sv<'_>, id: u32) {
    let Some((fluid, amount, locked, outputs, at, cons)) =
        nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).map(|f| (f.fluid.clone(), f.amount, f.locked, f.outputs.clone(), f.out_at, f.cons.clone())))
    else {
        return;
    };
    if fluid.is_none() || amount <= 0 || outputs.is_empty() {
        if amount <= 0 && !locked && fluid.is_some() {
            nets(|n| {
                if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
                    f.ticks_empty += 1;
                    if f.ticks_empty > 40 {
                        f.fluid = None;
                        f.ticks_empty = 0;
                    }
                }
            });
        }
        return;
    }
    let fluid = fluid.unwrap_or_default();
    let mut left = amount;
    let mut at = at;
    for _ in 0..outputs.len() {
        if left <= 0 {
            break;
        }
        if at >= outputs.len() {
            at = 0;
        }
        let (p, d) = outputs[at];
        at += 1;
        if cons.get(&p).is_some_and(|c| auto_extract(sv, c, p, d)) {
            continue;
        }
        left -= ext_fill(sv, step(p, d), opposite(d), &fluid, left);
    }
    nets(|n| {
        if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
            f.amount = left.max(0);
            f.out_at = at;
            f.ticks_empty = 0;
        }
    });
}

// ---- Ender: no storage, straight from a source to the targets (EnderLiquidConduitNetwork)

fn ender_extract(sv: &mut Sv<'_>, id: u32, p: Pos, c: &Conduit, d: usize) -> bool {
    let n = step(p, d);
    let face = opposite(d);
    let limit = (fluid_extract(2) as f32 * c.fluid_speed(&*sv.host, d)) as i32;
    let Some(cap) = sv.fluids_cap(n, face) else { return false };
    let mut fluids: Vec<(String, i32)> = Vec::new();
    for i in 0..cap.size(sv.host) {
        let a = cap.amount(sv.host, i);
        if a == 0 {
            continue;
        }
        if let Some(id) = cap.resource(sv.host, i).and_then(|r| id_of(&*sv.host, &r)) {
            fluids.push((id, a.min(i32::MAX as u32) as i32));
        }
    }
    let mut left = limit;
    for (fluid, amount) in fluids {
        if !filter_passes(&*sv.host, c, d, true, &fluid) {
            continue;
        }
        let want = amount.min(left);
        let accepted = fill_from(sv, id, (p, d), &fluid, want, false);
        if accepted <= 0 {
            continue;
        }
        let got = ext_drain(sv, n, face, &fluid, want.min(accepted));
        if got > 0 {
            let filled = fill_from(sv, id, (p, d), &fluid, got, true);
            if filled < got {
                ext_fill(sv, n, face, &fluid, got - filled);
            }
            left -= filled;
        }
        if left <= 0 {
            return true;
        }
    }
    left < limit
}

/// fillFrom: to the targets (not itself without self feed, insert allowed, the target's insert channel = the
/// source's extract channel, the filters), up to 800 x the speed; round robin keeps its place.
pub(crate) fn fill_from(sv: &mut Sv<'_>, id: u32, src: (Pos, usize), fluid: &str, amount: i32, execute: bool) -> i32 {
    let Some((tanks, cons, start)) = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref()).map(|f| (f.etanks.clone(), f.cons.clone(), f.iters.get(&src).copied().unwrap_or(-1)))) else { return 0 };
    let Some(sc) = cons.get(&src.0).cloned() else { return 0 };
    if !filter_passes(&*sv.host, &sc, src.1, true, fluid) {
        return 0;
    }
    let mut remaining = amount.min((fluid_max_io(2) as f32 * sc.fluid_speed(&*sv.host, src.1)) as i32);
    let mut filled = 0;
    let mut idx = start;
    let len = tanks.len() as i32;
    for _ in 0..len {
        idx += 1;
        if idx >= len {
            idx = 0;
        }
        let (tp, td) = tanks[idx as usize];
        let Some(tc) = cons.get(&tp) else { continue };
        if ((tp, td) == src && !sc.self_feed(src.1)) || !accepts_output(tc.mode(td)) || tc.out_color(td) != sc.in_color(src.1) || !filter_passes(&*sv.host, tc, td, false, fluid) {
            continue;
        }
        let n = step(tp, td);
        let vol = if execute { ext_fill(sv, n, opposite(td), fluid, remaining) } else { ext_offer(sv, n, opposite(td), fluid, remaining) };
        remaining -= vol;
        filled += vol;
        if remaining <= 0 || (!execute && filled > 0) {
            break;
        }
    }
    if execute {
        let keep = if sc.round_robin(src.1) { idx } else { -1 };
        nets(|n| {
            if let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) {
                f.iters.insert(src, keep);
            }
        });
    }
    filled
}

/// What the bundle's face shows other blocks (its FLUIDS handler): (fluid, amount, capacity) of the conduit's tank.
pub(crate) fn view(dim: &str, pos: Pos, c: &Conduit) -> (Option<String>, i32, i32) {
    let id = super::nets::net_of(dim, pos, Base::Fluid);
    let v = id.and_then(|id| nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref().map(|f| (f.fluid.clone(), if f.tier == 1 { f.amount } else { f.tanks.get(&pos).copied().unwrap_or(0) }, x.members.len())))));
    let (fluid, amount, members) = v.unwrap_or((c.tank().0, c.tank().1, 1));
    let capacity = match c.def.tier {
        0 => c.tank_capacity(),
        1 => 1000 * members as i32,
        _ => 0,
    };
    (fluid, amount, capacity)
}

/// Staged fills and drains of the bundle's handler (`hz_fin`, `hz_finf`, `hz_fout`) applied to the network.
pub(crate) fn fold_in(dim: &str, pos: Pos, nbt: &mut Compound) {
    let fin = gi(nbt, "hz_fin", 0);
    let fout = gi(nbt, "hz_fout", 0);
    if fin == 0 && fout == 0 {
        return;
    }
    let fluid = gs(nbt, "hz_finf");
    for k in ["hz_fin", "hz_fout", "hz_finf"] {
        rm(nbt, k);
    }
    let Some(id) = super::nets::net_of(dim, pos, Base::Fluid) else { return };
    nets(|n| {
        let Some(f) = n.nets.get_mut(&id).and_then(|x| x.fluid.as_mut()) else { return };
        if f.tier == 1 {
            f.amount = (f.amount + fin - fout).max(0);
            if fin > 0 && f.fluid.is_none() {
                f.fluid = fluid;
            }
        } else {
            let t = f.tanks.entry(pos).or_insert(0);
            *t = (*t + fin - fout).max(0);
        }
    });
}

/// AbstractTankConduit.onBlockActivated with an empty bucket or a fluid container (None for any other item): the
/// bucket unlocks the network's fluid; a second within 20 ticks empties it; a container locks it to its fluid while
/// the network is empty, under 500 mB or of that fluid. Every member's tank and fluidLocked change.
pub(crate) fn tank_click(sv: &mut Sv<'_>, pos: Pos, player: u128, held: &ItemStack) -> Option<bool> {
    let bucket = sid(held) == "minecraft:bucket";
    let fluid = if bucket {
        None
    } else {
        let place = ItemPlace::PlayerHand { player, hand: Hand::Main };
        let cap = place.capability(sv.host, &ITEM_FLUIDS)?;
        let mut f = None;
        for i in 0..cap.size(sv.host) {
            if cap.amount(sv.host, i) > 0 {
                f = cap.resource(sv.host, i).and_then(|r| id_of(&*sv.host, &r));
                break;
            }
        }
        Some(f?)
    };
    let Some(id) = super::nets::net_of(&sv.dim, pos, Base::Fluid) else { return Some(true) };
    let Some((members, net_fluid, total, locked)) = nets(|n| n.nets.get(&id).and_then(|x| x.fluid.as_ref().map(|f| (x.members.clone(), f.fluid.clone(), f.amount + f.tanks.values().sum::<i32>(), f.locked)))) else { return Some(true) };
    let k = sv.dp(pos);
    let change: Option<(Option<String>, bool, bool)> = if bucket {
        let now = sv.game_time();
        let n = super::st(|s| {
            let e = s.empty_clicks.entry(k.clone()).or_insert((i64::MIN / 2, 0));
            e.1 = if now - e.0 < 20 { e.1 + 1 } else { 1 };
            e.0 = now;
            e.1
        });
        if n < 2 {
            if locked {
                super::st(|s| s.empty_clicks.insert(k.clone(), (now, 0)));
                let line = super::lang(&*sv.host, "enderio.item_liquid_conduit.unlocked_type", "Fluid type unlocked");
                sv.action_bar(player, &line);
                Some((net_fluid.clone(), true, false))
            } else {
                None
            }
        } else {
            super::st(|s| s.empty_clicks.insert(k.clone(), (now, 0)));
            Some((None, false, locked))
        }
    } else {
        let f = fluid?;
        if net_fluid.is_none() || total < 500 || net_fluid.as_deref() == Some(f.as_str()) {
            let line = super::lang(&*sv.host, "enderio.item_liquid_conduit.locked_type", "Fluid type locked to");
            sv.action_bar(player, &format!("{line} {f}"));
            let same = net_fluid.as_deref() == Some(f.as_str());
            Some((Some(f), same, true))
        } else {
            None
        }
    };
    let Some((to, keep, lock)) = change else { return Some(true) };
    // The network's state goes back into its members first.
    super::nets::destroy_network(sv, id);
    for p in &members {
        let Some(mut b) = sv.bundle_at(*p) else { continue };
        let Some(i) = find(&b, Base::Fluid) else { continue };
        let (have, amount) = b[i].tank();
        let amount = if keep && have == to { amount } else { 0 };
        b[i].set_tank(to.as_deref(), amount);
        if to.is_some() && amount == 0 {
            // ConduitTank.setLiquid(type with 0 mB): the type stays without fluid.
            let mut t = Compound::new();
            ss(&mut t, "FluidName", to.as_deref().unwrap_or_default());
            si(&mut t, "Amount", 0);
            b[i].nbt.insert(js("tank"), Tag::Compound(t));
        }
        si(&mut b[i].nbt, "fluidLocked", i32::from(lock));
        sv.write_bundle(*p, &b);
        sv.mark_dirty(*p);
    }
    Some(true)
}
