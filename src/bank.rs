//! The capacitor bank (powertools/machine/capbank, spec 2.14): tiers, face-joined networks of one tier with one
//! store, Java's receive and tickEnd (transmit by round robin to receptors, distribute evenly, 2-second averages),
//! the input and output redstone modes, max input / output, the comparator, display faces and the wrench clicks.
//!
//! On the fork the network is reached through ENERGY (`BankEnergy`: receiveEnergy into the network), and it sends
//! through its receptors' ENERGY handlers. The bank item keeps its energy through ITEM_ENERGY.

use crate::config;
use crate::machine::*;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

pub(crate) struct BankTier {
    pub id: &'static str,
    /// CapBankConfig's `tier*_maxIO` and `tier*_maxStorage` (the config keys).
    max_io_key: &'static str,
    storage_key: &'static str,
    pub creative: bool,
}

impl BankTier {
    pub(crate) fn max_io(&self) -> i32 {
        config::i32(self.max_io_key)
    }

    pub(crate) fn storage(&self) -> i32 {
        config::i32(self.storage_key)
    }
}

pub(crate) static BANK_TIERS: [BankTier; 4] = [
    BankTier { id: "enderio:creative_capacitor_bank", max_io_key: config::k::CAPBANK_TIER_C_MAX_IO, storage_key: config::k::CAPBANK_TIER_C_MAX_STORAGE, creative: true },
    BankTier { id: "enderio:basic_capacitor_bank", max_io_key: config::k::CAPBANK_TIER1_MAX_IO, storage_key: config::k::CAPBANK_TIER1_MAX_STORAGE, creative: false },
    BankTier { id: "enderio:capacitor_bank", max_io_key: config::k::CAPBANK_TIER2_MAX_IO, storage_key: config::k::CAPBANK_TIER2_MAX_STORAGE, creative: false },
    BankTier { id: "enderio:vibrant_capacitor_bank", max_io_key: config::k::CAPBANK_TIER3_MAX_IO, storage_key: config::k::CAPBANK_TIER3_MAX_STORAGE, creative: false },
];

pub(crate) fn bank(id: &str) -> Option<&'static BankTier> {
    BANK_TIERS.iter().find(|t| t.id == id)
}

/// PerTickIntAverageCalculator(2).
#[derive(Default, Clone)]
pub(crate) struct Avg {
    last: f32,
    ticks: i32,
    cache: [f32; 2],
    write: usize,
    size: usize,
}

impl Avg {
    fn tick(&mut self, v: i64) {
        self.last += v as f32;
        self.ticks += 1;
        if self.ticks == 20 {
            self.cache[self.write] = self.last;
            self.write += 1;
            if self.write > self.size {
                self.size = self.write;
            }
            if self.write == self.cache.len() {
                self.write = 0;
            }
            self.last = 0.0;
            self.ticks = 0;
        }
    }
    pub(crate) fn average(&self) -> f32 {
        let n = self.ticks + self.size as i32 * 20;
        if n == 0 {
            return 0.0;
        }
        let mut total = self.last;
        let (mut idx, mut cnt) = (self.write, self.size);
        while cnt > 0 {
            total += self.cache[idx];
            idx = (idx + 1) % self.cache.len();
            cnt -= 1;
        }
        total / n as f32
    }
}

pub(crate) struct Net {
    dim: String,
    block: String,
    pub creative: bool,
    pub members: Vec<Pos>,
    energy: i64,
    pub max: i64,
    pub max_io: i32,
    pub max_input: i32,
    pub max_output: i32,
    pub in_mode: i32,
    pub out_mode: i32,
    powered: HashSet<Pos>,
    receptors: Option<Vec<(Pos, usize)>>,
    rr: usize,
    pub avg_in: Avg,
    pub avg_out: Avg,
    received: i64,
    sent: i64,
    prev: i64,
    shares: HashMap<Pos, i32>,
}

impl Net {
    pub(crate) fn stored(&self) -> i64 {
        if self.creative { self.max / 2 } else { self.energy }
    }
    pub(crate) fn max_input(&self) -> i32 {
        if self.max_input == -1 { self.max_io } else { self.max_input.min(self.max_io) }
    }
    pub(crate) fn max_output(&self) -> i32 {
        if self.max_output == -1 { self.max_io } else { self.max_output.min(self.max_io) }
    }
    fn level(&self) -> i32 {
        if self.powered.is_empty() { 0 } else { 15 }
    }
    pub(crate) fn input_ok(&self) -> bool {
        condition_met(self.in_mode, self.level())
    }
    pub(crate) fn output_ok(&self) -> bool {
        condition_met(self.out_mode, self.level())
    }
    /// addEnergy.
    pub(crate) fn add(&mut self, e: i64) -> i64 {
        if e > 0 {
            self.received += e;
        } else {
            self.sent -= e;
        }
        if self.creative {
            self.energy = self.max / 2;
            return 0;
        }
        self.energy += e;
        if self.energy > self.max {
            let over = self.energy - self.max;
            self.energy = self.max;
            self.received -= over;
            return over;
        }
        if self.energy < 0 {
            self.energy = 0;
        }
        0
    }
    /// receiveEnergy: per call, the room (as an int) and the network's max input; nothing without the redstone.
    fn receive(&mut self, amount: i32, simulate: bool) -> i32 {
        if amount <= 0 || !self.input_ok() {
            return 0;
        }
        let space = (self.max - self.stored()).clamp(0, i64::from(i32::MAX)) as i32;
        let res = amount.min(space).min(self.max_input()).max(0);
        if !simulate {
            self.add(i64::from(res));
        }
        res
    }
}

#[derive(Default)]
pub(crate) struct Banks {
    of: HashMap<(String, Pos), u32>,
    nets: HashMap<u32, Net>,
    next: u32,
    tick: HashMap<String, u64>,
    /// Each bank's comparator output, by dimension and position (analog_output has no host).
    comparator: HashMap<(String, Pos), i32>,
}

static BANKS: Mutex<Option<Banks>> = Mutex::new(None);

fn with_banks<T>(f: impl FnOnce(&mut Banks) -> T) -> T {
    let mut g = BANKS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Banks::default))
}

/// The network of the bank at `pos` in `dim`, read only.
pub(crate) fn with_net<R>(dim: &str, pos: Pos, f: impl FnOnce(&Net) -> R) -> Option<R> {
    with_banks(|b| b.of.get(&(dim.to_owned(), pos)).and_then(|id| b.nets.get(id)).map(f))
}

fn net_id(dim: &str, pos: Pos) -> Option<u32> {
    with_banks(|b| b.of.get(&(dim.to_owned(), pos)).copied())
}

pub(crate) fn comparator_at(dim: &str, pos: Pos) -> i32 {
    with_banks(|b| b.comparator.get(&(dim.to_owned(), pos)).copied().unwrap_or(0))
}

fn block_at(host: &dyn Host, level: LevelRef, p: Pos) -> String {
    level.block(host, p).map(|b| b.id(host).unwrap_or_default().to_owned()).unwrap_or_default()
}

/// NetworkUtil.ensureValidNetwork: the banks of this tier joined to this one (face to face), one network.
fn build_network(host: &dyn Host, level: LevelRef, dim: &str, pos: Pos, e: &Fields, t: &BankTier) -> u32 {
    let mut members = vec![pos];
    if !t.creative {
        let mut seen = HashSet::from([pos]);
        let mut queue = VecDeque::from([pos]);
        while let Some(at) = queue.pop_front() {
            for d in 0..6 {
                let n = step(at, d);
                if !seen.contains(&n) && block_at(host, level, n) == t.id {
                    seen.insert(n);
                    members.push(n);
                    queue.push_back(n);
                }
            }
        }
    }
    let mut total = i64::from(energy(e));
    let mut shares = HashMap::from([(pos, energy(e))]);
    for p in &members[1..] {
        if let Some(o) = host.block_entity(level, *p).and_then(|b| b.data(host)) {
            total += i64::from(energy_of(&o));
            shares.insert(*p, energy_of(&o));
        }
    }
    let n = members.len() as i64;
    let max = i64::from(t.storage()) * n;
    let net = Net {
        dim: dim.to_owned(),
        block: t.id.to_owned(),
        creative: t.creative,
        energy: if t.creative { max / 2 } else { total.min(max) },
        max,
        max_io: (i64::from(t.max_io()) * n).min(2_000_000_000) as i32,
        max_input: gi(&e.nbt, "maxInput", -1),
        max_output: gi(&e.nbt, "maxOutput", -1),
        in_mode: gi(&e.nbt, "inputControlMode", 0),
        out_mode: gi(&e.nbt, "outputControlMode", 0),
        powered: HashSet::new(),
        receptors: None,
        rr: 0,
        avg_in: Avg::default(),
        avg_out: Avg::default(),
        received: 0,
        sent: 0,
        prev: total,
        shares,
        members: members.clone(),
    };
    with_banks(|b| {
        b.next = b.next.wrapping_add(1);
        let id = b.next;
        for p in &members {
            b.of.insert((dim.to_owned(), *p), id);
        }
        b.nets.insert(id, net);
        id
    })
}

/// destroyNetwork: the energy goes back into the banks (but `except`'s, which leaves with its own share).
fn destroy_network(host: &mut dyn ServerHost, level: LevelRef, id: u32, except: Option<Pos>) {
    let Some(net) = with_banks(|b| {
        let net = b.nets.remove(&id)?;
        for p in &net.members {
            b.of.remove(&(net.dim.clone(), *p));
        }
        Some(net)
    }) else {
        return;
    };
    if net.creative {
        return;
    }
    let keep: Vec<Pos> = net.members.iter().copied().filter(|p| Some(*p) != except).collect();
    let total = net.energy - except.and_then(|p| net.shares.get(&p)).map_or(0, |s| i64::from(*s));
    write_shares(host, level, &net.dim, &keep, total.max(0));
}

/// distributeEnergyToBanks: each bank the same share, the first `rest` one more (written to each member's saved
/// compound, its comparator following).
fn write_shares(host: &mut dyn ServerHost, level: LevelRef, dim: &str, members: &[Pos], total: i64) -> HashMap<Pos, i32> {
    let mut out = HashMap::new();
    if members.is_empty() {
        return out;
    }
    let per = total / members.len() as i64;
    let mut rest = total % members.len() as i64;
    for p in members {
        let share = (per + i64::from(rest > 0)) as i32;
        rest -= 1;
        if let Some(entity) = host.block_entity(level, *p) {
            let mut c = Compound::new();
            si(&mut c, "energy", share);
            let _ = entity.merge_keep(host, c);
        }
        let block = block_at(&*host, level, *p);
        if let Some(t) = bank(&block) {
            set_comparator(host, level, dim, *p, share, t);
        }
        out.insert(*p, share);
    }
    out
}

/// getComparatorInputOverride: this block's own energy; comparators beside it re-read when it changes.
fn set_comparator(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos, stored: i32, t: &BankTier) {
    let cmp = if stored == 0 { 0 } else { (1.0 + f64::from(stored) / f64::from(t.storage()) * 14.0) as i32 };
    let changed = with_banks(|b| b.comparator.insert((dim.to_owned(), pos), cmp) != Some(cmp));
    if changed && let Some(state) = level.block_state(&*host, pos) {
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::OutputSignal);
    }
}

pub(crate) fn tick(host: &mut dyn ServerHost, pos: Pos, t: &'static BankTier, e: &mut Fields) {
    let Some(level) = level_of(&*host) else { return };
    let dim = host.dimension().to_owned();
    if e.items.is_empty() {
        e.items.resize(1, None);
    }
    if e.data.len() < DATA_SLOTS {
        e.data.resize(DATA_SLOTS, 0);
    }
    // A bank item placed this tick: its energy and display face (onBlockPlaced).
    if let Some((stack, yaw)) = with_state(|s| s.placing.remove(&(dim.clone(), pos))) {
        sf(&mut e.nbt, "hz_yaw", yaw);
        placed(host, level, &dim, pos, t, e, &stack);
    }
    let id = match net_id(&dim, pos) {
        Some(id) => id,
        None => build_network(&*host, level, &dim, pos, e, t),
    };
    let dirty = with_state(|s| s.dirty.remove(&(dim.clone(), pos))) || !has(&e.nbt, "hz_rs_seen");
    let signal = if dirty { Some(level.best_neighbor_signal(&*host, pos).unwrap_or(0)) } else { None };
    if dirty {
        si(&mut e.nbt, "hz_rs_seen", 1);
        validate_displays(host, level, pos, e, t);
    }
    if t.creative {
        si(&mut e.nbt, "energy", t.storage() / 2);
    }
    with_banks(|b| {
        let Some(net) = b.nets.get_mut(&id) else { return };
        if let Some(s) = signal {
            if s > 0 {
                net.powered.insert(pos);
            } else {
                net.powered.remove(&pos);
            }
        }
        if dirty {
            net.receptors = None;
        }
        // The network's settings are every member's (@Store maxInput, maxOutput, the modes).
        si(&mut e.nbt, "maxInput", net.max_input);
        si(&mut e.nbt, "maxOutput", net.max_output);
        si(&mut e.nbt, "inputControlMode", net.in_mode);
        si(&mut e.nbt, "outputControlMode", net.out_mode);
    });
    let stored = energy(e);
    set_comparator(host, level, &dim, pos, stored, t);
    fill_bank_data(&dim, pos, e);
}

/// The receptors of a network: each member's faces set to PUSH or NONE, by a block with ENERGY there that isn't a
/// bank of the same tier (getReceptorForFace: whether it takes energy now or not, the transfer decides).
fn receptors(host: &mut dyn ServerHost, level: LevelRef, members: &[Pos], block: &str) -> Vec<(Pos, usize)> {
    let mut out = Vec::new();
    for p in members {
        let Some(modes) = host.block_entity(level, *p).and_then(|b| b.data(&*host)).map(|n| face_modes(&n)) else { continue };
        for f in 0..6 {
            if !(modes[f] == IO_PUSH || modes[f] == IO_NONE) {
                continue;
            }
            let there = step(*p, f);
            if block_at(&*host, level, there) == block {
                continue;
            }
            if level.capability(host, &ENERGY, there, Some(FACES[opposite(f)])).is_some() {
                out.push((*p, f));
            }
        }
    }
    out
}

/// level_tick_post: the networks' tickEnd (transmit, distribute, averages).
pub(crate) fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    let Some(dim) = level.dimension().id(&*host).map(str::to_owned) else { return };
    let ids: Vec<u32> = with_banks(|b| b.nets.iter().filter(|(_, n)| n.dim == dim).map(|(id, _)| *id).collect());
    for id in ids {
        // transmitEnergy
        let job = with_banks(|b| {
            let n = b.nets.get(&id)?;
            Some((n.members.clone(), n.block.clone(), n.receptors.is_none(), n.output_ok(), n.stored().min(i64::from(n.max_output())) as i32))
        });
        let Some((members, block, stale, out_ok, available)) = job else { continue };
        if stale {
            let r = receptors(host, level, &members, &block);
            with_banks(|b| {
                if let Some(n) = b.nets.get_mut(&id) {
                    n.receptors = Some(r);
                    n.rr = 0;
                }
            });
        }
        if out_ok && available > 0 {
            let (list, start) =
                with_banks(|b| b.nets.get(&id).map(|n| (n.receptors.clone().unwrap_or_default(), n.rr)).unwrap_or_default());
            let mut left = available;
            let mut sent = 0i64;
            let mut at = if list.is_empty() { 0 } else { start % list.len() };
            for _ in 0..list.len() {
                if left <= 0 {
                    break;
                }
                let (p, f) = list[at];
                at = (at + 1) % list.len();
                // sendPowerTo: a NONE face leaves an energy conduit to the conduit network (it pulls itself).
                let none = host.block_entity(level, p).and_then(|b| b.data(&*host)).is_some_and(|n| face_modes(&n)[f] == IO_NONE);
                if none && crate::conduits::model::is_bundle_id(&block_at(&*host, level, step(p, f))) {
                    continue;
                }
                let used = give_energy(host, level, step(p, f), Some(FACES[opposite(f)]), left);
                left -= used;
                sent += i64::from(used);
            }
            with_banks(|b| {
                if let Some(n) = b.nets.get_mut(&id) {
                    n.add(-sent);
                    n.rr = at;
                }
            });
        }
        // distributeEnergyToBanks, the averages; a member whose chunk unloaded or whose block is no longer this
        // tier's ends the network (a break ends it at once, `destroyed`).
        let gone: Vec<Pos> = members.iter().copied().filter(|p| !level.is_loaded(&*host, *p) || block_at(&*host, level, *p) != block).collect();
        let tick_no = with_banks(|b| b.tick.get(&dim).copied().unwrap_or(0));
        let plan = with_banks(|b| {
            let n = b.nets.get_mut(&id)?;
            n.avg_in.tick(n.received);
            n.avg_out.tick(n.sent);
            n.received = 0;
            n.sent = 0;
            let missing: Vec<Pos> = n.members.iter().copied().filter(|p| gone.contains(p)).collect();
            let changed = n.energy != n.prev;
            n.prev = n.energy;
            let loaded: Vec<Pos> = n.members.iter().copied().filter(|p| !missing.contains(p)).collect();
            let total = n.energy - missing.iter().filter_map(|p| n.shares.get(p)).map(|s| i64::from(*s)).sum::<i64>();
            // The members' NBT follows the network when it changes, and once a second in any case.
            Some(((changed || tick_no % 20 == 0) && !n.creative, loaded, total.max(0), !missing.is_empty()))
        });
        let Some((changed, loaded, total, broken)) = plan else { continue };
        if changed || broken {
            let shares = write_shares(host, level, &dim, &loaded, total);
            with_banks(|b| {
                if let Some(n) = b.nets.get_mut(&id) {
                    n.shares.extend(shares);
                }
            });
        }
        if broken {
            with_banks(|b| {
                if let Some(n) = b.nets.remove(&id) {
                    for p in &n.members {
                        b.of.remove(&(n.dim.clone(), *p));
                    }
                }
            });
        }
    }
    with_banks(|b| {
        *b.tick.entry(dim.clone()).or_insert(0) += 1;
    });
}

/// The bank's display faces (InfoDisplayType NONE, LEVEL_BAR, IO), horizontal faces only.
pub(crate) fn displays(n: &Compound) -> [i32; 6] {
    match n.get(&js("faceDisplayTypes")) {
        Some(Tag::IntArray(a)) if a.len() == 6 => std::array::from_fn(|i| a[i].clamp(0, 2)),
        _ => [0; 6],
    }
}

fn set_displays(n: &mut Compound, d: [i32; 6]) {
    sia(n, "faceDisplayTypes", d.to_vec());
}

/// validateDisplayTypes: a face against a bank (or a solid block, by its collision) loses its display.
fn validate_displays(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, t: &BankTier) {
    let mut d = displays(&e.nbt);
    let mut modes = face_modes(&e.nbt);
    let mut changed = false;
    for f in 2..6 {
        if d[f] == 0 {
            continue;
        }
        let there = step(pos, f);
        let full = level.block_state(&*host, there).is_some_and(|s| {
            let mut full = false;
            level.visit_block_shape(&*host, s, there, BlockShapeKind::Collision, &mut |b| {
                full |= b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0;
                if full { core::ops::ControlFlow::Break(()) } else { core::ops::ControlFlow::Continue(()) }
            });
            full
        });
        if bank(&block_at(&*host, level, there)).is_some() || full {
            d[f] = 0;
            modes[f] = default_bank_mode(host, level, pos, f, t);
            changed = true;
        }
    }
    if changed {
        set_displays(&mut e.nbt, d);
        set_face_modes(&mut e.nbt, modes);
    }
}

/// Whether the ENERGY handler at `pos` (from `side`) takes energy now: a one-µI insert, rolled back.
pub(crate) fn takes_energy(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Option<Direction>) -> Option<bool> {
    let cap = level.capability(host, &ENERGY, pos, side)?;
    let n = match host.transaction(|host, tx| Err::<(), u32>(cap.insert(host, tx, 1).unwrap_or(0))) {
        Err(TransactionError::Aborted(n)) => n,
        _ => 0,
    };
    Some(n > 0)
}

/// A non-bank-of-this-tier neighbour that has energy on that face (getReceptorForFace), and whether it takes some.
fn bank_receptor(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, f: usize, t: &BankTier) -> Option<bool> {
    let there = step(pos, f);
    if block_at(&*host, level, there) == t.id {
        return None;
    }
    takes_energy(host, level, there, Some(FACES[opposite(f)]))
}

fn conduit_there(host: &dyn Host, level: LevelRef, pos: Pos, f: usize) -> bool {
    crate::conduits::model::is_bundle_id(&block_at(host, level, step(pos, f)))
}

/// setDefaultIoMode: nothing there or a conduit → NONE; something that takes energy → PUSH; else PULL.
fn default_bank_mode(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, f: usize, t: &BankTier) -> i32 {
    if conduit_there(&*host, level, pos, f) {
        return IO_NONE;
    }
    match bank_receptor(host, level, pos, f, t) {
        None => IO_NONE,
        Some(true) => IO_PUSH,
        Some(false) => IO_PULL,
    }
}

/// toggleIoModeForFace of a bank: PULL, PUSH, DISABLED, then PULL again (a receptor that is no conduit there), or
/// NONE.
fn bank_next_mode(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, f: usize, t: &BankTier, cur: i32) -> i32 {
    match cur {
        IO_PULL => IO_PUSH,
        IO_PUSH => IO_DISABLED,
        IO_DISABLED => {
            if bank_receptor(host, level, pos, f, t).is_some() && !conduit_there(&*host, level, pos, f) {
                IO_PULL
            } else {
                IO_NONE
            }
        }
        _ => IO_PULL,
    }
}

/// A bank as an energy conduit's network sees it (an IPowerStorage): its network, the face towards the conduit.
pub(crate) struct BankView {
    pub net: u32,
    pub stored: i64,
    pub max: i64,
    pub max_in: i32,
    pub max_out: i32,
    pub creative: bool,
    /// isNetworkControlledIo: the face is NONE or PULL.
    pub network_io: bool,
    /// isInputEnabled / isOutputEnabled of that face, with the network's redstone control.
    pub input_ok: bool,
    pub output_ok: bool,
}

/// For the energy conduits' NetworkPowerManager (CapBankSupply): the bank at `pos` seen through `face`.
pub(crate) fn bank_view(host: &dyn Host, level: LevelRef, pos: Pos, face: usize) -> Option<BankView> {
    let block = block_at(host, level, pos);
    bank(&block)?;
    let mode = host.block_entity(level, pos).and_then(|b| b.data(host)).map_or(IO_NONE, |n| face_modes(&n)[face]);
    let dim = level.dimension().id(host).map(str::to_owned)?;
    with_banks(|b| {
        let id = *b.of.get(&(dim, pos))?;
        let n = b.nets.get(&id)?;
        Some(BankView {
            net: id,
            stored: n.stored(),
            max: n.max,
            max_in: n.max_input(),
            max_out: n.max_output(),
            creative: n.creative,
            network_io: mode == IO_NONE || mode == IO_PULL,
            input_ok: (mode == IO_PULL || mode == IO_NONE) && n.input_ok(),
            output_ok: (mode == IO_PUSH || mode == IO_NONE) && n.output_ok(),
        })
    })
}

/// IPowerStorage.addEnergy of the bank at `pos` (its network's): what didn't fit.
pub(crate) fn bank_add(host: &dyn Host, level: LevelRef, pos: Pos, amount: i64) -> i64 {
    let Some(dim) = level.dimension().id(host).map(str::to_owned) else { return amount };
    with_banks(|b| {
        let Some(id) = b.of.get(&(dim, pos)).copied() else { return amount };
        b.nets.get_mut(&id).map_or(amount, |n| n.add(amount))
    })
}

/// ENERGY of a bank: receiveEnergy into its network through a face that isn't PUSH or DISABLED; out through a
/// network-controlled face (NONE, PULL) for the energy conduits (the network pushes to its receptors itself).
pub(crate) struct BankEnergy(pub BlockSide);

impl BankEnergy {
    fn net(&self, host: &dyn Host) -> Option<(String, u32, i32)> {
        let dim = self.0.level.dimension().id(host).map(str::to_owned)?;
        let id = net_id(&dim, self.0.pos)?;
        let mode = match self.0.side {
            Some(d) => host.block_entity(self.0.level, self.0.pos).and_then(|b| b.data(host)).map_or(IO_NONE, |n| face_modes(&n)[face_index(d)]),
            None => IO_NONE,
        };
        Some((dim, id, mode))
    }
}

impl EnergyHandler for BankEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        let Some((_, id, _)) = self.net(&*host) else { return 0 };
        with_banks(|b| b.nets.get(&id).map_or(0, |n| n.stored().clamp(0, i64::from(u32::MAX)) as u32))
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        let Some((_, id, _)) = self.net(&*host) else { return 0 };
        with_banks(|b| b.nets.get(&id).map_or(0, |n| n.max.clamp(0, i64::from(u32::MAX)) as u32))
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let _ = tx;
        let Some((_, id, mode)) = self.net(&*host) else { return 0 };
        if mode == IO_DISABLED || mode == IO_PUSH {
            return 0;
        }
        // The network's store is the mod's memory, not the world's: a transaction that aborts is undone by the
        // caller's own rule (an over-answer); every caller here commits what it was told.
        with_banks(|b| b.nets.get_mut(&id).map_or(0, |n| n.receive(amount.min(i32::MAX as u32) as i32, false).max(0) as u32))
    })())
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let _ = tx;
        // What a network-controlled face gives the energy conduits (CapBankSupply): NONE or PULL, with the output
        // redstone met, up to the max output per call.
        let Some((_, id, mode)) = self.net(&*host) else { return 0 };
        if self.0.side.is_none() || !(mode == IO_NONE || mode == IO_PULL) {
            return 0;
        }
        with_banks(|b| {
            let Some(n) = b.nets.get_mut(&id) else { return 0 };
            if !n.output_ok() {
                return 0;
            }
            let out = i64::from(amount.min(i32::MAX as u32)).min(i64::from(n.max_output())).min(n.stored()).max(0);
            n.add(-out);
            out as u32
        })
    })())
    }
}

// ---- Menu data and buttons

pub(crate) const B_BANK_IN_RS: i32 = 100; // + mode
pub(crate) const B_BANK_OUT_RS: i32 = 110; // + mode
pub(crate) const B_LOW: i32 = 0x1_0000; // + the value's low 16 bits
pub(crate) const B_SET_IN: i32 = 0x2_0000; // + the high 16 bits: commit max input
pub(crate) const B_SET_OUT: i32 = 0x3_0000; // + the high 16 bits: commit max output

fn fill_bank_data(dim: &str, pos: Pos, e: &mut Fields) {
    let mut d = vec![0; DATA_SLOTS];
    let modes = face_modes(&e.nbt);
    d[D_FACES..D_FACES + 6].copy_from_slice(&modes);
    d[D_CAP] = 1;
    d[D_SETTINGS_SEEN] = gi(&e.nbt, "hz_settings", 0) & 0xFFFF;
    with_net(dim, pos, |n| {
        put4(&mut d, D_NET_ENERGY, n.stored());
        put4(&mut d, D_NET_MAX, n.max);
        put2(&mut d, D_MAX_IO, n.max_io);
        put2(&mut d, D_MAX_IN, n.max_input());
        put2(&mut d, D_MAX_OUT, n.max_output());
        d[D_IN_MODE] = n.in_mode;
        d[D_OUT_MODE] = n.out_mode;
        put2(&mut d, D_AVG, (n.avg_in.average() - n.avg_out.average()).round() as i32);
        d[D_MEMBERS] = n.members.len().min(65535) as i32;
    });
    if e.data != d {
        e.data = d;
    }
}

fn forget_receptors(dim: &str, pos: Pos) {
    with_banks(|b| {
        if let Some(id) = b.of.get(&(dim.to_owned(), pos)).copied()
            && let Some(n) = b.nets.get_mut(&id)
        {
            n.receptors = None;
        }
    });
}

pub(crate) fn button(host: &mut dyn ServerHost, pos: Pos, t: &'static BankTier, e: &mut Fields, id: i32) {
    let Some(level) = level_of(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(net) = net_id(&dim, pos) else { return };
    match id {
        200..=205 => {
            let f = (id - B_FACE) as usize;
            let mut modes = face_modes(&e.nbt);
            modes[f] = bank_next_mode(host, level, pos, f, t, modes[f]);
            set_face_modes(&mut e.nbt, modes);
            mark_around(&dim, pos);
            forget_receptors(&dim, pos);
        }
        B_RESET_IO => {
            // clearAllIoModes: every member to its default.
            let members = with_banks(|b| b.nets.get(&net).map(|n| n.members.clone()).unwrap_or_default());
            for p in members {
                let defaults: [i32; 6] = std::array::from_fn(|f| default_bank_mode(host, level, p, f, t));
                if p == pos {
                    set_face_modes(&mut e.nbt, defaults);
                } else if let Some(entity) = host.block_entity(level, p) {
                    let mut c = Compound::new();
                    set_face_modes(&mut c, defaults);
                    if defaults == [IO_NONE; 6] {
                        // An empty `faceModes` reads as all NONE; write it out so the merge replaces the old one.
                        sia(&mut c, "faceModes", vec![IO_NONE; 6]);
                    }
                    let _ = entity.merge_keep(host, c);
                }
            }
            forget_receptors(&dim, pos);
        }
        100..=103 | 110..=113 => with_banks(|b| {
            if let Some(n) = b.nets.get_mut(&net) {
                if id < B_BANK_OUT_RS {
                    n.in_mode = id - B_BANK_IN_RS
                } else {
                    n.out_mode = id - B_BANK_OUT_RS
                }
            }
        }),
        0x1_0000..=0x1_FFFF => si(&mut e.nbt, "hz_low", id & 0xFFFF),
        0x2_0000..=0x3_FFFF => {
            let v = ((id & 0xFFFF) << 16) | (gi(&e.nbt, "hz_low", 0) & 0xFFFF);
            with_banks(|b| {
                if let Some(n) = b.nets.get_mut(&net) {
                    // setMaxInput / setMaxOutput: at or over the max I/O, unlimited (-1); under 0, 0.
                    let v = if v >= n.max_io { -1 } else { v.max(0) };
                    if id < B_SET_OUT {
                        n.max_input = v
                    } else {
                        n.max_output = v
                    }
                }
            });
            let k = gi(&e.nbt, "hz_settings", 0) + 1;
            si(&mut e.nbt, "hz_settings", k);
        }
        _ => return,
    }
    fill_bank_data(&dim, pos, e);
}

// ---- Placing, breaking, clicking

/// The bank item: its energy (BlockItemCapBank), kept in `custom_data.horizon_energy` as upstream.
pub(crate) fn item_energy(stack: &ItemStack) -> i32 {
    custom_data(stack).map_or(0, |c| gi(&c, "horizon_energy", 0)).max(0)
}

pub(crate) fn bank_drop(e: &Fields, t: &BankTier) -> Option<ItemStack> {
    let mut st = new_stack(t.id, 1)?;
    if !t.creative {
        let mut c = Compound::new();
        si(&mut c, "horizon_energy", energy(e));
        set_custom_data(&mut st, c);
    }
    Some(st)
}

/// onBlockPlaced: the item's energy; no bank of the tier beside it → the face towards the player shows the gauge,
/// otherwise the gauge faces of the banks above and below carry on. A bank between networks ends them (the next
/// tick joins them).
fn placed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos, t: &BankTier, e: &mut Fields, stack: &ItemStack) {
    let stored = item_energy(stack);
    let yaw = gf(&e.nbt, "hz_yaw", f32::NAN);
    rm(&mut e.nbt, "hz_yaw");
    let player_face = if yaw.is_nan() {
        None
    } else {
        let heading = ((yaw * 4.0 / 360.0 + 0.5).floor() as i32) & 3;
        Some([2usize, 5, 3, 4][heading as usize])
    };
    let mut d = [0; 6];
    let neighbours = (0..6).any(|f| block_at(&*host, level, step(pos, f)) == t.id);
    if !neighbours {
        if let Some(f) = player_face {
            d[opposite(f)] = 1;
        }
    } else {
        for f in [0usize, 1] {
            let p = step(pos, f);
            if block_at(&*host, level, p) == t.id
                && let Some(o) = host.block_entity(level, p).and_then(|b| b.data(&*host))
            {
                let od = displays(&o);
                for i in 2..6 {
                    if od[i] == 1 {
                        d[i] = 1;
                    }
                }
            }
        }
    }
    si(&mut e.nbt, "energy", stored.min(t.storage()));
    set_displays(&mut e.nbt, d);
    if d.iter().any(|v| *v != 0) {
        let mut modes = face_modes(&e.nbt);
        for f in 0..6 {
            if d[f] != 0 {
                modes[f] = IO_DISABLED;
            }
        }
        set_face_modes(&mut e.nbt, modes);
    }
    let near: Vec<u32> = with_banks(|b| (0..6).filter_map(|f| b.of.get(&(dim.to_owned(), step(pos, f))).copied()).collect());
    let own = net_id(dim, pos);
    for id in near {
        if Some(id) != own {
            destroy_network(host, level, id, None);
        }
    }
    if let Some(id) = own {
        destroy_network(host, level, id, None);
    }
    mark_around(dim, pos);
}

/// A broken bank ends its network (its own share leaves with it).
pub(crate) fn destroyed(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos) {
    if let Some(id) = net_id(dim, pos) {
        destroy_network(host, level, id, Some(pos));
    }
    with_banks(|b| b.comparator.remove(&(dim.to_owned(), pos)));
    mark_around(dim, pos);
}

/// The wrench and sneak clicks on a bank's face (BlockCapBank.onBlockActivated): the display cycle (NONE,
/// LEVEL_BAR, IO; back to NONE gives the face's default IO, or the wrench's toggle), else the wrench's IO toggle.
/// True when the click was the bank's.
pub(crate) fn click_face(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, t: &'static BankTier, f: usize, wrench: bool, sneak_empty: bool) -> bool {
    let dim = host.dimension().to_owned();
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let Some(n) = entity.data(&*host) else { return false };
    let horizontal = f >= 2;
    let modes = face_modes(&n);
    if horizontal && (sneak_empty || (wrench && modes[f] == IO_DISABLED)) {
        let default = default_bank_mode(host, level, pos, f, t);
        let toggled = bank_next_mode(host, level, pos, f, t, modes[f]);
        let mut d = displays(&n);
        d[f] = (d[f] + 1) % 3;
        let mut modes = modes;
        modes[f] = if d[f] == 0 { if wrench { toggled } else { default } } else { IO_DISABLED };
        let mut c = Compound::new();
        set_displays(&mut c, d);
        sia(&mut c, "faceModes", modes.to_vec());
        let _ = entity.merge_keep(host, c);
        forget_receptors(&dim, pos);
        sync_at(host, pos);
        return true;
    }
    if wrench {
        let mut modes = modes;
        modes[f] = bank_next_mode(host, level, pos, f, t, modes[f]);
        let mut c = Compound::new();
        sia(&mut c, "faceModes", modes.to_vec());
        let _ = entity.merge_keep(host, c);
        mark_around(&dim, pos);
        forget_receptors(&dim, pos);
        sync_at(host, pos);
        return true;
    }
    false
}

// ---- The bank item's energy (BlockItemCapBank: an IEnergyStorage on the stack)

pub(crate) struct BankItemEnergy(pub ItemPlace, pub &'static BankTier);

impl EnergyHandler for BankItemEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.0.with_stack(host, |s| s.project()).flatten().map_or(0, |s| item_energy(&s) as u32)
    }

    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        self.1.storage() as u32
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        self.change(host, tx, amount.min(self.1.max_io() as u32) as i32)
    })())
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        self.change(host, tx, -(amount.min(self.1.max_io() as u32) as i32))
    })())
    }
}

impl BankItemEnergy {
    /// Moves `delta` into (or out of) one item's store; a stack of several holds nothing (as Java's NBT on a stack).
    fn change(&self, host: &mut dyn ServerHost, tx: &TransactionContext, delta: i32) -> u32 {
        let Some(mut s) = self.0.with_stack(host, |s| s.project()).flatten() else { return 0 };
        if delta == 0 {
            return 0;
        }
        let have = item_energy(&s);
        let next = (have + delta).clamp(0, self.1.storage());
        let moved = (next - have).unsigned_abs();
        if moved == 0 {
            return 0;
        }
        let mut c = custom_data(&s).unwrap_or_default();
        si(&mut c, "horizon_energy", next);
        set_custom_data(&mut s, c);
        if s.set_count(1).is_err() {
            return 0;
        }
        // Rewritten by an exchange of one: from a stack of several, the changed one splits off.
        if self.0.exchange(host, tx, &ItemResource::of(&s), 1) == Ok(1) { moved } else { 0 }
    }
}

pub(crate) fn is_bank(id: &str) -> bool {
    bank(id).is_some()
}

