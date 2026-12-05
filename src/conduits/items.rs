//! Item conduits (ItemConduit, ItemConduitNetwork, NetworkedInventory): every external connection not DISABLED is an
//! inventory of the network; one that extracts takes up to its maximum from the next slot that holds something and
//! hands it to its targets (sticky first, then priority, then the conduit path length; or round robin), through the
//! filters. Inventories are reached only by their `ITEMS` capability, and each move is one transaction: what no target
//! takes stays where it was, so nothing is duplicated or lost.

use super::Sv;
use crate::config;
use super::filters::{ItemFilter, item_filter};
use super::model::*;
use super::nets::{members, nets, rs_met};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, VecDeque};

/// One external connection of the network (NetworkedInventory).
#[derive(Clone, Debug)]
pub(crate) struct NetInv {
    pub pos: Pos,
    pub d: usize,
    deficit: i32,
    slot: i32,
    /// sendPriority, as indices into the network's inventories.
    pub targets: Vec<usize>,
    /// RoundRobinIterator.index.
    rr: i32,
}

#[derive(Default)]
pub(crate) struct ItemNet {
    pub routes_dirty: bool,
    pub invs: Vec<NetInv>,
    /// The members' item conduits as the routes were made.
    pub cons: HashMap<Pos, Conduit>,
}

/// A container on the neighbour's side that is no bundle (ItemConduit.getExternalInventory).
pub(crate) fn external(sv: &mut Sv<'_>, pos: Pos, d: usize) -> bool {
    let n = step(pos, d);
    !sv.is_bundle(n) && sv.items_cap(n, opposite(d)).is_some_and(|c| c.size(sv.host) > 0)
}

/// A filter of the conduit's face that is valid, with the inventory it reads (the existing filter without a
/// snapshot reads the inventory beside the face).
pub(crate) fn valid_filter(sv: &mut Sv<'_>, c: &Conduit, key: &str, pos: Pos, d: usize) -> Option<ItemFilter> {
    let mut f = c.stack(&*sv.host, key, d).and_then(|s| item_filter(&*sv.host, &s)).filter(ItemFilter::valid)?;
    if f.needs_inventory() {
        f.inventory = face_inventory(sv, pos, d);
    }
    Some(f)
}

/// The stacks of the inventory beside face `d` of `pos`.
pub(crate) fn face_inventory(sv: &mut Sv<'_>, pos: Pos, d: usize) -> Vec<ItemStack> {
    let Some(cap) = sv.items_cap(step(pos, d), opposite(d)) else { return Vec::new() };
    let n = cap.size(sv.host);
    (0..n)
        .filter_map(|i| {
            let a = cap.amount(sv.host, i);
            if a == 0 {
                return None;
            }
            cap.resource(sv.host, i).and_then(|r| r.to_stack(a))
        })
        .collect()
}

/// checkInventoryConnections and updateInsertOrder: every external connection not DISABLED; for each that extracts,
/// its targets (insert allowed, the source's input colour = the target's output colour; itself only with self feed),
/// sticky first, then priority (high first), then the conduit path length.
fn rebuild_routes(sv: &mut Sv<'_>, id: u32) {
    let members = members(id);
    let mut cons: HashMap<Pos, Conduit> = HashMap::new();
    for p in &members {
        if let Some(b) = sv.bundle_at(*p) {
            if let Some(i) = find(&b, Base::Item) {
                cons.insert(*p, b[i].clone());
            }
        }
    }
    let old: Vec<NetInv> = nets(|n| n.nets.get(&id).and_then(|x| x.item.as_ref()).map(|i| i.invs.clone()).unwrap_or_default());
    let mut invs: Vec<NetInv> = Vec::new();
    for p in &members {
        let Some(c) = cons.get(p) else { continue };
        for d in (0..6).filter(|d| c.has_ext(*d) && c.mode(*d) != DISABLED) {
            let kept = old.iter().find(|o| o.pos == *p && o.d == d);
            invs.push(NetInv { pos: *p, d, deficit: kept.map_or(100, |k| k.deficit), slot: kept.map_or(-1, |k| k.slot), targets: Vec::new(), rr: -1 });
        }
    }
    let sticky_of: Vec<bool> = invs
        .iter()
        .map(|o| {
            let oc = cons[&o.pos].clone();
            valid_filter(sv, &oc, "outputFilterUpgrades", o.pos, o.d).is_some_and(|f| f.sticky)
        })
        .collect();
    let physical = crate::config::bool(crate::config::k::ITEM_USE_PHYSCIAL_DISTANCE);
    for i in 0..invs.len() {
        let src = &cons[&invs[i].pos];
        let sd = invs[i].d;
        if !accepts_input(src.mode(sd)) {
            continue;
        }
        // calculateDistances: the conduit steps from the source's bundle.
        let mut dist: HashMap<Pos, i32> = HashMap::from([(invs[i].pos, 0)]);
        let mut queue = VecDeque::from([invs[i].pos]);
        while let Some(at) = queue.pop_front() {
            let here = dist[&at];
            if let Some(c) = cons.get(&at) {
                for d in (0..6).filter(|d| c.has_conn(*d)) {
                    let n = step(at, d);
                    if cons.contains_key(&n) && !dist.contains_key(&n) {
                        dist.insert(n, here + 1);
                        queue.push_back(n);
                    }
                }
            }
        }
        let mut t: Vec<(usize, bool, i32, i32)> = Vec::new();
        for (j, o) in invs.iter().enumerate() {
            let oc = &cons[&o.pos];
            if (src.self_feed(sd) || j != i) && accepts_output(oc.mode(o.d)) && src.in_color(sd) == oc.out_color(o.d) {
                // `usePhyscialDistance`: the squared distance between the two bundles (distanceTo), else the conduit path.
                let d = if physical {
                    let (dx, dy, dz) = (i64::from(o.pos[0] - invs[i].pos[0]), i64::from(o.pos[1] - invs[i].pos[1]), i64::from(o.pos[2] - invs[i].pos[2]));
                    (dx * dx + dy * dy + dz * dz).min(i64::from(i32::MAX)) as i32
                } else {
                    dist.get(&o.pos).copied().unwrap_or(9_999_999)
                };
                t.push((j, sticky_of[j], oc.priority(o.d), d));
            }
        }
        t.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.3.cmp(&b.3)));
        invs[i].targets = t.into_iter().map(|x| x.0).collect();
    }
    nets(|n| {
        if let Some(x) = n.nets.get_mut(&id).and_then(|x| x.item.as_mut()) {
            x.invs = invs;
            x.cons = cons;
            x.routes_dirty = false;
        }
    });
}

/// ItemConduitNetwork.tickEnd: each inventory's shouldTick, then onTick.
pub(crate) fn tick(sv: &mut Sv<'_>, id: u32) {
    if nets(|n| n.nets.get(&id).and_then(|x| x.item.as_ref()).is_some_and(|i| i.routes_dirty)) {
        rebuild_routes(sv, id);
    }
    let count = nets(|n| n.nets.get(&id).and_then(|x| x.item.as_ref()).map_or(0, |i| i.invs.len()));
    for i in 0..count {
        let Some((mut inv, src, invs, cons)) = nets(|n| {
            let x = n.nets.get(&id)?.item.as_ref()?;
            let inv = x.invs.get(i)?.clone();
            let src = x.cons.get(&inv.pos)?.clone();
            Some((inv, src, x.invs.clone(), x.cons.clone()))
        }) else {
            continue;
        };
        if inv.deficit > 0 {
            inv.deficit -= 1;
        } else if accepts_input(src.mode(inv.d)) && rs_met(sv, inv.pos, src.rs_mode(inv.d), src.rs_color(inv.d)) && !inv.targets.is_empty() {
            if !transfer(sv, &mut inv, &src, &invs, &cons) {
                inv.deficit = config::i32(config::k::ITEM_SLEEP_BETWEEN_FAILED_TRIES);
            } else if inv.deficit <= 0 {
                inv.deficit = config::i32(config::k::ITEM_SLEEP_BETWEEN_TRIES);
            }
        } else {
            inv.deficit = config::i32(config::k::ITEM_SLEEP_BETWEEN_TRIES);
        }
        nets(|n| {
            if let Some(x) = n.nets.get_mut(&id).and_then(|x| x.item.as_mut()) {
                if let Some(v) = x.invs.get_mut(i) {
                    *v = inv;
                }
            }
        });
    }
}

/// The energy of the stack in slot `slot` beside face `d` (the power filter's reading), through ITEM_ENERGY.
fn slot_energy(sv: &mut Sv<'_>, pos: Pos, d: usize, slot: usize) -> Option<(u32, u32)> {
    let place = ItemPlace::BlockEntity { level: sv.level, pos: step(pos, d), side: Some(FACES[opposite(d)]), slot };
    let cap = place.capability(sv.host, &ITEM_ENERGY)?;
    Some((cap.amount(sv.host), cap.capacity(sv.host)))
}

/// How much of `stack` the target face takes by its output filter (a limited one caps it by what the target holds):
/// None when it takes none.
fn target_allows(sv: &mut Sv<'_>, t: &NetInv, filter: Option<&ItemFilter>, stack: &ItemStack, energy: Option<(u32, u32)>) -> Option<u32> {
    let Some(f) = filter else { return Some(stack.count()) };
    if f.limited {
        let count = f.max_count(&*sv.host, stack, energy);
        if count == 0 {
            return None;
        }
        // ItemTools.getInsertLimit: the limit less what the target holds of it.
        let held: u32 = face_inventory(sv, t.pos, t.d).iter().filter(|s| s.item() == stack.item()).map(ItemStack::count).sum();
        if held >= count {
            return None;
        }
        return Some(stack.count().min(count - held));
    }
    f.passes(&*sv.host, stack, energy).then_some(stack.count())
}

/// transferItems: from the slot after the last, up to maxSlotCheckPerTick (ConduitConfig, 27) slots that hold something; the first
/// slot that moves anything ends it.
fn transfer(sv: &mut Sv<'_>, inv: &mut NetInv, src: &Conduit, invs: &[NetInv], cons: &HashMap<Pos, Conduit>) -> bool {
    let there = step(inv.pos, inv.d);
    let Some(source) = sv.items_cap(there, opposite(inv.d)) else { return false };
    let n = source.size(sv.host) as i32;
    if n < 1 {
        return false;
    }
    let max = src.max_extracted(&*sv.host, inv.d).max(1) as u32;
    let filter = valid_filter(sv, src, "inputFilterUpgrades", inv.pos, inv.d);
    let mut checks = config::i32(config::k::ITEM_MAX_SLOT_CHECK_PER_TICK);
    let mut i = 0;
    while i < n && i < checks {
        i += 1;
        inv.slot += 1;
        if inv.slot >= n || inv.slot < 0 {
            inv.slot = 0;
        }
        let at = inv.slot as usize;
        let amount = source.amount(sv.host, at);
        let Some(res) = (amount > 0).then(|| source.resource(sv.host, at)).flatten() else {
            checks += 1;
            continue;
        };
        let Some(stack) = res.to_stack(amount) else { continue };
        let energy = if filter.as_ref().is_some_and(|f| f.kind == Some(super::filters::Kind::Power)) { slot_energy(sv, inv.pos, inv.d, at) } else { None };
        let mut take = amount.min(max);
        if let Some(f) = &filter {
            if f.limited {
                let keep = f.max_count(&*sv.host, &stack, energy);
                if keep == 0 {
                    continue;
                }
                if keep < u32::MAX {
                    if amount <= keep {
                        continue;
                    }
                    if amount - take < keep {
                        take = amount - keep;
                    }
                }
            } else if !f.passes(&*sv.host, &stack, energy) {
                continue;
            }
        }
        if take == 0 {
            continue;
        }
        let Some(moving) = with_count(&stack, take) else { continue };
        // insertIntoTargets: by the send order (or round robin), sticky targets first; a sticky target whose filter
        // matched keeps the rest from the others.
        let len = inv.targets.len() as i32;
        let mut rr = inv.rr;
        let order: Vec<usize> = if src.round_robin(inv.d) {
            (0..len)
                .map(|_| {
                    rr += 1;
                    if rr >= len {
                        rr = 0;
                    }
                    inv.targets[rr as usize]
                })
                .collect()
        } else {
            inv.targets.clone()
        };
        let mut plan: Vec<(Capability<dyn ResourceHandler<ItemResource>>, u32)> = Vec::new();
        let mut matched_sticky = false;
        for j in order {
            let t = &invs[j];
            let Some(tc) = cons.get(&t.pos) else { continue };
            if !accepts_output(tc.mode(t.d)) {
                continue;
            }
            let tf = valid_filter(sv, tc, "outputFilterUpgrades", t.pos, t.d);
            let sticky = tf.as_ref().is_some_and(|f| f.sticky);
            if sticky && !matched_sticky {
                matched_sticky = tf.as_ref().is_some_and(|f| f.passes(&*sv.host, &moving, energy));
            }
            if !sticky && matched_sticky {
                break;
            }
            let Some(allowed) = target_allows(sv, t, tf.as_ref(), &moving, energy) else { continue };
            let Some(cap) = sv.items_cap(step(t.pos, t.d), opposite(t.d)) else { continue };
            plan.push((cap, allowed));
        }
        if plan.is_empty() {
            continue;
        }
        let r = ItemResource::of(&stack);
        let moved = sv
            .host
            .transaction(|host, tx| {
                let got = source.extract_at(host, tx, at, &r, take).unwrap_or(0).min(take);
                if got == 0 {
                    return Err(());
                }
                let mut left = got;
                for (cap, allowed) in &plan {
                    if left == 0 {
                        break;
                    }
                    let want = left.min(*allowed);
                    left -= cap.insert(host, tx, &r, want).unwrap_or(0).min(want);
                }
                if left == got {
                    return Err(());
                }
                if left > 0 {
                    // What no target took goes back where it came from.
                    let back = source.insert_at(host, tx, at, &r, left).unwrap_or(0).min(left);
                    let rest = left - back;
                    if rest > 0 && source.insert(host, tx, &r, rest).unwrap_or(0).min(rest) < rest {
                        return Err(());
                    }
                }
                Ok(got - left)
            })
            .unwrap_or(0);
        if moved > 0 {
            if src.round_robin(inv.d) {
                inv.rr = rr;
            }
            // onItemExtracted: the next try waits round(moved x 10 / maxExtracted) ticks.
            inv.deficit = (moved as f32 * (10.0 / max as f32)).round() as i32;
            let now_empty = source.amount(sv.host, at) == 0;
            inv.slot = if now_empty { at as i32 } else { at as i32 - 1 };
            return true;
        }
    }
    false
}

/// The probe's lines for an item conduit: per external face, where extracted items go and where items come from,
/// for the item in the player's off hand.
pub(crate) fn probe_lines(sv: &mut Sv<'_>, pos: Pos, c: &Conduit, net: Option<u32>, player: u128, lines: &mut Vec<String>) {
    let l = |sv: &Sv<'_>, k: &str, e: &str| super::lang(&*sv.host, k, e);
    if c.ext == 0 {
        lines.push(format!("\u{a7}6{}", l(sv, "enderio.gui.conduit_probe.item.heading.no_connections", "Item Conduit has no external connections")));
    }
    let input = sv.host.player(player).and_then(|p| LivingRef::new(p.entity()).with_hand_item(&*sv.host, Hand::Off, |s| s.project()).flatten());
    let item_name = input.as_ref().map(|s| sid(s).to_owned()).unwrap_or_default();
    let (invs, cons) = net.and_then(|id| nets(|n| n.nets.get(&id).and_then(|x| x.item.as_ref()).map(|i| (i.invs.clone(), i.cons.clone())))).unwrap_or_default();
    let at_name = |sv: &Sv<'_>, q: Pos, d: usize| {
        let n = step(q, d);
        format!("{} ({}, {}, {})", sv.block(n), n[0], n[1], n[2])
    };
    for d in (0..6).filter(|d| c.has_ext(*d)) {
        let facing = l(sv, &format!("enderio.facing.{}", PROP_NAMES[d]), PROP_NAMES[d]);
        lines.push(format!("\u{a7}a{}", l(sv, "enderio.gui.conduit_probe.item.heading", "Item Conduit connection to: %s").replacen("%s", &facing, 1)));
        let me = invs.iter().position(|v| v.pos == pos && v.d == d);
        if net.is_some() && accepts_input(c.mode(d)) {
            let mut targets = Vec::new();
            for j in me.map(|i| invs[i].targets.clone()).unwrap_or_default() {
                let t = &invs[j];
                let ok = match (&input, cons.get(&t.pos)) {
                    (Some(it), Some(tc)) => valid_filter(sv, &tc.clone(), "outputFilterUpgrades", t.pos, t.d).is_none_or(|f| f.passes(&*sv.host, it, None)),
                    _ => true,
                };
                if ok {
                    targets.push(at_name(sv, t.pos, t.d));
                }
            }
            let key = match (input.is_none(), targets.is_empty()) {
                (true, true) => ("enderio.gui.conduit_probe.item.extract.no_item.no_targets", " - Extracted items have no valid outputs"),
                (true, false) => ("enderio.gui.conduit_probe.item.extract.no_item.targets", " - Extracted items will be inserted into:"),
                (false, true) => ("enderio.gui.conduit_probe.item.extract.item.no_targets", " - Item %s has no valid outputs"),
                (false, false) => ("enderio.gui.conduit_probe.item.extract.item.targets", " - Item %s will be inserted into:"),
            };
            lines.push(format!("\u{a7}9{}", l(sv, key.0, key.1).replacen("%s", &item_name, 1)));
            lines.extend(targets.into_iter().map(|t| format!("  -> {t}")));
        }
        if net.is_some() && accepts_output(c.mode(d)) {
            let mut sources = Vec::new();
            if let Some(m) = me {
                for v in invs.iter().filter(|v| v.targets.contains(&m)) {
                    let ok = match (&input, cons.get(&v.pos)) {
                        (Some(it), Some(sc)) => valid_filter(sv, &sc.clone(), "inputFilterUpgrades", v.pos, v.d).is_none_or(|f| f.passes(&*sv.host, it, None)),
                        _ => true,
                    };
                    if ok {
                        sources.push(at_name(sv, v.pos, v.d));
                    }
                }
            }
            let key = match (input.is_none(), sources.is_empty()) {
                (true, true) => ("enderio.gui.conduit_probe.item.receive.no_items", " - Can not receive items"),
                (false, true) => ("enderio.gui.conduit_probe.item.receive.no_item", " - Can not receive item %s"),
                (true, false) => ("enderio.gui.conduit_probe.item.receive.items", " - Can receive items from:"),
                (false, false) => ("enderio.gui.conduit_probe.item.receive.item", " - Can receive item %s from:"),
            };
            lines.push(format!("\u{a7}9{}", l(sv, key.0, key.1).replacen("%s", &item_name, 1)));
            lines.extend(sources.into_iter().map(|t| format!("  -> {t}")));
        }
    }
}
