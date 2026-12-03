//! Energy conduits (PowerConduit, PowerConduitNetwork, NetworkPowerManager): each conduit buffers its maxIO; the
//! network offers what it holds to its receptors in a persistent round robin, then balances with the capacitor banks
//! it touches (CapBankSupply), then shares the rest out over the conduits. Every receptor and bank is reached through
//! its `ENERGY` capability, so any fork mod's machine, cable or battery block takes energy from a conduit. Energy
//! comes in through the bundle's own `ENERGY` handler (caps.rs), staged in the block entity (`hz_ein`) so a move that
//! is rolled back leaves nothing behind, and folded into the network by the bundle's tick.

use super::Sv;
use super::model::*;
use super::nets::{members, nets, rs_met};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};

/// PowerTracker: what the network sent and received, averaged over 5 seconds.
#[derive(Default, Clone)]
pub(crate) struct Tracker {
    sent: Vec<i64>,
    recv: Vec<i64>,
}

impl Tracker {
    fn tick(&mut self, sent: i64, recv: i64) {
        for (v, x) in [(&mut self.sent, sent), (&mut self.recv, recv)] {
            v.push(x);
            if v.len() > 100 {
                v.remove(0);
            }
        }
    }
    fn avg(v: &[i64]) -> f32 {
        if v.is_empty() { 0.0 } else { v.iter().sum::<i64>() as f32 / v.len() as f32 }
    }
    /// getAverageRfTickSent, getAverageRfTickRecieved (the power monitor reads them).
    pub(crate) fn averages(&self) -> (f32, f32) {
        (Self::avg(&self.sent), Self::avg(&self.recv))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Receptor {
    pub pos: Pos,
    pub d: usize,
    pub mode: u8,
    pub rs: i32,
    pub color: i32,
}

#[derive(Default)]
pub(crate) struct EnergyNet {
    pub max_io: i32,
    /// Each conduit's stored energy while the network lives (written into its block entity by its tick).
    pub stored: HashMap<Pos, i32>,
    pub receptors_dirty: bool,
    pub receptors: Vec<Receptor>,
    pub storage: Vec<Receptor>,
    pub at: usize,
    pub energy: i64,
    pub max: i64,
    pub in_banks: i64,
    pub max_banks: i64,
    pub tracker: Tracker,
}

pub(crate) fn is_bank(block: &str) -> bool {
    block.starts_with("enderio:") && block.ends_with("capacitor_bank")
}

/// An energy interface on the neighbour's side that is no bundle (PowerConduit.getExternalPowerReceptor).
pub(crate) fn external(sv: &mut Sv<'_>, pos: Pos, d: usize) -> bool {
    let n = step(pos, d);
    !sv.is_bundle(n) && sv.energy_cap(n, opposite(d)).is_some()
}

fn rebuild_receptors(sv: &mut Sv<'_>, id: u32) {
    let mut rec = Vec::new();
    let mut storage = Vec::new();
    for p in members(id) {
        let Some(b) = sv.bundle_at(p) else { continue };
        let Some(i) = find(&b, Base::Energy) else { continue };
        let c = &b[i];
        for d in (0..6).filter(|d| c.has_ext(*d)) {
            let n = step(p, d);
            let r = Receptor { pos: p, d, mode: c.mode(d), rs: c.rs_mode(d), color: c.rs_color(d) };
            if is_bank(&sv.block(n)) {
                storage.push(r);
            } else if sv.energy_cap(n, opposite(d)).is_some() {
                rec.push(r);
            }
        }
    }
    nets(|n| {
        if let Some(en) = n.nets.get_mut(&id).and_then(|x| x.energy.as_mut()) {
            en.receptors = rec;
            en.storage = storage;
            en.at = 0;
            en.receptors_dirty = false;
        }
    });
}

/// getMaxEnergyExtracted / getMaxEnergyRecieved of a receptor's face.
fn max_extracted(sv: &mut Sv<'_>, r: &Receptor, max_io: i32) -> i32 {
    if r.mode != INPUT && r.mode != DISABLED && rs_met(sv, r.pos, r.rs, r.color) { max_io } else { 0 }
}

fn max_received(sv: &mut Sv<'_>, r: &Receptor, max_io: i32) -> i32 {
    if r.mode != OUTPUT && r.mode != DISABLED && rs_met(sv, r.pos, r.rs, r.color) { max_io } else { 0 }
}

/// Moves into `to` up to `amount` of the network's energy: what it took.
fn give(sv: &mut Sv<'_>, at: Pos, d: usize, amount: i64) -> i64 {
    if amount <= 0 {
        return 0;
    }
    let Some(cap) = sv.energy_cap(step(at, d), opposite(d)) else { return 0 };
    let want = amount.min(i64::from(u32::MAX)) as u32;
    i64::from(sv.host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, want).unwrap_or(0).min(want))).unwrap_or(0))
}

/// Takes up to `amount` from a bank's face: what came out.
fn take(sv: &mut Sv<'_>, at: Pos, d: usize, amount: i64) -> i64 {
    if amount <= 0 {
        return 0;
    }
    let Some(cap) = sv.energy_cap(step(at, d), opposite(d)) else { return 0 };
    let want = amount.min(i64::from(u32::MAX)) as u32;
    i64::from(sv.host.transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, want).unwrap_or(0).min(want))).unwrap_or(0))
}

pub(crate) struct BankEntry {
    r: Receptor,
    can_extract: i64,
    can_fill: i64,
    to_balance: i64,
    in_out: bool,
    creative: bool,
    stored: i64,
    max: i64,
}

/// PowerConduitNetwork.tickEnd -> NetworkPowerManager.doApplyRecievedPower.
pub(crate) fn tick(sv: &mut Sv<'_>, id: u32) {
    if nets(|n| n.nets.get(&id).and_then(|x| x.energy.as_ref()).is_some_and(|e| e.receptors_dirty)) {
        rebuild_receptors(sv, id);
    }
    let Some((max_io, members, receptors, storage)) = nets(|n| {
        let x = n.nets.get(&id)?;
        let en = x.energy.as_ref()?;
        Some((en.max_io, x.members.clone(), en.receptors.clone(), en.storage.clone()))
    }) else {
        return;
    };
    let max = i64::from(max_io) * members.len() as i64;
    let mut stored: i64 = nets(|n| n.nets.get(&id).and_then(|x| x.energy.as_ref()).map_or(0, |en| en.stored.values().map(|v| i64::from(*v)).sum()));
    stored = stored.clamp(0, max);
    let tick_start = stored;
    // capSupply.init: each bank face the network reaches, what it can give and take.
    let mut banks: Vec<BankEntry> = Vec::new();
    let mut seen_banks: HashSet<Pos> = HashSet::new();
    let (mut bank_stored, mut bank_max) = (0i64, 0i64);
    let (mut can_extract, mut can_fill) = (0i64, 0i64);
    let (mut to_balance, mut max_to_balance) = (0f64, 0f64);
    for r in &storage {
        let there = step(r.pos, r.d);
        let Some(cap) = sv.energy_cap(there, opposite(r.d)) else { continue };
        let (amount, capacity) = (i64::from(cap.amount(sv.host)), i64::from(cap.capacity(sv.host)));
        if seen_banks.insert(there) {
            bank_stored += amount;
            bank_max += capacity;
        }
        let in_out = r.mode == IN_OUT;
        if in_out {
            to_balance += amount as f64;
            max_to_balance += capacity as f64;
        }
        let get = amount.min(i64::from(max_received(sv, r, max_io)));
        let fill = (capacity - amount).max(0).min(i64::from(max_extracted(sv, r, max_io)));
        can_extract += get;
        can_fill += fill;
        let creative = sv.block(there) == "enderio:creative_capacitor_bank";
        banks.push(BankEntry { r: *r, can_extract: get, can_fill: fill, to_balance: 0, in_out, creative, stored: amount, max: capacity });
    }
    let filled_ratio = if max_to_balance > 0.0 { to_balance / max_to_balance } else { 0.0 };
    let n = receptors.len();
    let mut available = stored + can_extract;
    let was = available;
    let mut sent_total = 0i64;
    if available > 0 && (!receptors.is_empty() || !storage.is_empty()) {
        let mut at = nets(|x| x.nets.get(&id).and_then(|x| x.energy.as_ref()).map_or(0, |e| e.at));
        for _ in 0..n {
            if at >= n {
                at = 0;
            }
            let r = receptors[at];
            at += 1;
            let offer = i64::from(max_extracted(sv, &r, max_io)).min(available);
            let used = give(sv, r.pos, r.d, offer);
            sent_total += used;
            available -= used;
            if available <= 0 {
                break;
            }
        }
        nets(|x| {
            if let Some(en) = x.nets.get_mut(&id).and_then(|x| x.energy.as_mut()) {
                en.at = at;
            }
        });
        let used = was - available;
        stored -= used;
        if !banks.is_empty() {
            let mut change = 0i64;
            if stored < 0 {
                change = stored;
                stored = 0;
            } else if stored > 0 {
                change = stored.min(can_fill);
                stored -= change;
            }
            if change < 0 {
                // capSupply.remove: from each bank by its share, rounded up.
                let mut amount = -change;
                if can_extract > 0 {
                    let ratio = amount as f64 / can_extract as f64;
                    for b in &banks {
                        let want = ((ratio * b.can_extract as f64).ceil() as i64).min(amount).min(b.can_extract);
                        let got = take(sv, b.r.pos, b.r.d, want);
                        amount -= got;
                        if amount <= 0 {
                            break;
                        }
                    }
                }
                // What the banks didn't give after all comes out of the conduits.
                stored -= amount.max(0);
            } else if change > 0 {
                // capSupply.add: into each bank by its share; what they don't take stays in the conduits.
                let mut amount = change;
                if can_fill > 0 {
                    let ratio = amount as f64 / can_fill as f64;
                    for b in &banks {
                        let add = ((ratio * b.can_fill as f64).ceil() as i64).min(b.can_fill).min(amount);
                        amount -= give(sv, b.r.pos, b.r.d, add);
                        if amount <= 0 {
                            break;
                        }
                    }
                }
                stored += amount;
            }
            // capSupply.balance, with two entries or more: from the fuller IN_OUT banks to the emptier.
            if banks.len() >= 2 {
                for b in banks.iter_mut() {
                    if let Some(cap) = sv.energy_cap(step(b.r.pos, b.r.d), opposite(b.r.d)) {
                        b.stored = i64::from(cap.amount(sv.host));
                        b.max = i64::from(cap.capacity(sv.host));
                    }
                }
                let (mut remove, mut add) = (0i64, 0i64);
                for e in banks.iter_mut().filter(|e| e.in_out) {
                    e.to_balance = if e.creative {
                        0
                    } else if (e.max as f64 * filled_ratio).floor() as i64 - e.stored < 0 {
                        -e.can_extract
                    } else {
                        e.can_fill
                    };
                    if e.to_balance < 0 { remove += -e.to_balance } else { add += e.to_balance }
                }
                // Moved through the conduits: taken from the fuller first, then given to the emptier.
                let total = add.min(remove);
                let mut pool = 0i64;
                let mut left = total;
                for e in banks.iter().filter(|e| e.in_out && e.to_balance < 0) {
                    if left <= 0 {
                        break;
                    }
                    let got = take(sv, e.r.pos, e.r.d, (-e.to_balance).min(left));
                    pool += got;
                    left -= got;
                }
                for e in banks.iter().filter(|e| e.in_out && e.to_balance > 0) {
                    if pool <= 0 {
                        break;
                    }
                    pool -= give(sv, e.r.pos, e.r.d, e.to_balance.min(pool));
                }
                stored += pool;
            }
        }
        // distributeStorageToConduits: each conduit ceil(maxIO x ratio), in network order, until it's gone.
        stored = stored.clamp(0, max);
        let ratio = if max > 0 { stored as f32 / max as f32 } else { 0.0 };
        let mut left = stored;
        let shares: Vec<(Pos, i32)> = members
            .iter()
            .map(|p| {
                if left > 0 {
                    let g = ((max_io as f32 * ratio).ceil() as i64).min(i64::from(max_io)).min(left) as i32;
                    left -= i64::from(g);
                    (*p, g)
                } else {
                    (*p, 0)
                }
            })
            .collect();
        nets(|x| {
            if let Some(en) = x.nets.get_mut(&id).and_then(|x| x.energy.as_mut()) {
                en.stored = shares.into_iter().collect();
            }
        });
    }
    nets(|x| {
        if let Some(en) = x.nets.get_mut(&id).and_then(|x| x.energy.as_mut()) {
            // networkPowerTracker: sent to receptors; received = the conduits' gain since the last tick end.
            let recv = (tick_start - en.energy).max(0);
            en.tracker.tick(sent_total, recv);
            en.energy = stored;
            en.max = max;
            en.in_banks = bank_stored;
            en.max_banks = bank_max;
        }
    });
}

/// The conduit's stored energy: its network's share, else its own field.
pub(crate) fn stored_at(dim: &str, pos: Pos, c: &Conduit) -> i32 {
    super::nets::net_of(dim, pos, Base::Energy)
        .and_then(|id| nets(|n| n.nets.get(&id).and_then(|x| x.energy.as_ref()).and_then(|en| en.stored.get(&pos).copied())))
        .unwrap_or(c.energy())
}

/// Energy staged by the bundle's handler (`hz_ein`) goes into the conduit's share. True when the conduit changed.
pub(crate) fn fold_in(dim: &str, pos: Pos, nbt: &mut Compound, b: &mut [Conduit]) -> bool {
    let pending = gi(nbt, "hz_ein", 0);
    if pending <= 0 {
        return false;
    }
    rm(nbt, "hz_ein");
    let Some(i) = find(b, Base::Energy) else { return false };
    let max = energy_max_io(b[i].def.tier.min(2));
    let added = super::nets::net_of(dim, pos, Base::Energy).and_then(|id| {
        nets(|n| {
            let en = n.nets.get_mut(&id)?.energy.as_mut()?;
            let have = en.stored.entry(pos).or_insert(0);
            *have = (*have + pending).min(max);
            Some(())
        })
    });
    if added.is_none() {
        let v = (b[i].energy() + pending).min(max);
        si(&mut b[i].nbt, "energyStoredRF", v);
        return true;
    }
    false
}

/// The probe's lines for an energy conduit (getConduitProbeInformation).
pub(crate) fn probe_lines(sv: &mut Sv<'_>, pos: Pos, c: &Conduit, net: Option<u32>, lines: &mut Vec<String>) {
    let l = |sv: &Sv<'_>, k: &str, e: &str| super::lang(&*sv.host, k, e);
    let max = energy_max_io(c.def.tier.min(2));
    let info = net.and_then(|id| {
        nets(|n| {
            n.nets.get(&id).and_then(|x| x.energy.as_ref()).map(|e| {
                (
                    e.stored.get(&pos).copied().unwrap_or(0),
                    e.energy,
                    e.max,
                    e.in_banks,
                    e.max_banks,
                    e.receptors.iter().map(|r| (r.pos, r.d)).collect::<Vec<_>>(),
                    Tracker::avg(&e.tracker.sent),
                    Tracker::avg(&e.tracker.recv),
                )
            })
        })
    });
    let stored = info.as_ref().map_or(c.energy(), |i| i.0);
    lines.push(format!("\u{a7}a{}", l(sv, "enderio.gui.conduit_probe.power.tracked_conduit.line1", "Energy Conduit")));
    lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.power.tracked_conduit.line2", " - Internal Buffer: %s").replacen("%s", &rf(i64::from(stored), i64::from(max)), 1)));
    if let Some((_, energy, emax, banks, bmax, receptors, sent, recv)) = info {
        // getPowerInReceptors: each receptor's buffer once.
        let mut seen = HashSet::new();
        let (mut r, mut rmax) = (0i64, 0i64);
        for (p, d) in receptors {
            let n = step(p, d);
            if seen.insert(n) {
                if let Some(cap) = sv.energy_cap(n, opposite(d)) {
                    r += i64::from(cap.amount(sv.host));
                    rmax += i64::from(cap.capacity(sv.host));
                }
            }
        }
        lines.push(format!("\u{a7}a{}", l(sv, "enderio.gui.conduit_probe.power.tracked_network.line1", "Energy Network")));
        lines.push(format!("\u{a7}1{}", l(sv, "enderio.gui.conduit_probe.power.tracked_network.line2", " - Conduit Storage: %s").replacen("%s", &rf(energy, emax), 1)));
        lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.power.tracked_network.line3", " - Capacitor Bank Storage: %s").replacen("%s", &rf(banks, bmax), 1)));
        lines.push(format!("\u{a7}b{}", l(sv, "enderio.gui.conduit_probe.power.tracked_network.line4", " - Machine Buffers: %s").replacen("%s", &rf(r, rmax), 1)));
        lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.power.tracked_network.line5", " - Average output over 5 seconds: %s").replacen("%s", &rft(sent.round() as i64), 1)));
        lines.push(format!("\u{a7}9{}", l(sv, "enderio.gui.conduit_probe.power.tracked_network.line6", " - Average input over 5 seconds: %s").replacen("%s", &rft(recv.round() as i64), 1)));
    }
}

pub(crate) fn commas(v: i64) -> String {
    let s = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0 { format!("-{out}") } else { out }
}

/// LangPower.RFt: "%s µI/t".
pub(crate) fn rft(v: i64) -> String {
    format!("{} \u{b5}I/t", commas(v))
}

fn rf(a: i64, b: i64) -> String {
    format!("{} / {} \u{b5}I", commas(a), commas(b))
}
