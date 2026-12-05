//! The Dimensional Transceiver (machines/machine/transceiver, base/transceiver): channels by name, public or private
//! to a player, along which transceivers send energy, items and fluids to each other across any distance and between
//! dimensions; the four-tab screen (GuiTransceiver: the general tab with the buffers and the two power bars, and a
//! channel tab per type with the channel list, add / delete and the send / receive lists).
//!
//! - **The channel register** (ServerChannelRegister) is the world's: kept in the world folder
//!   (`<world>/enderio/transceiver_channels.txt`, `ServerHost::world_dir`, as a Sunrise server mod keeps its data),
//!   written on each change and read on the first use after the server starts. Every add and delete is checked on the
//!   server: a private channel is always the asking player's, so a player can only make, delete and use their own
//!   private channels (and any public one, as in Java). Each player's client is sent only the public channels and
//!   their own (Java sent every channel to everyone and filtered on the client).
//! - **The transceiver registry** (TransceiverRegistry): every loaded transceiver, refreshed by its own tick, in the
//!   order they first ticked, with Java's round-robin iterator per channel.
//! - **Transfers.** Sunrise writes block entities only in the level being ticked (another level is "parked": its
//!   blocks can be read, not written). So a sender reads its receivers where they are (their slots, energy and
//!   settings, plus what is already on its way to them) and decides exactly as Java does, takes from itself at once,
//!   and what it sent is put into the receiver when the receiver's level ends its tick (the same server tick, or the
//!   next one if that level ticked first). Items a receiver can't take at that moment (it was broken) go back into
//!   the sender's input slots, or drop at the sender: nothing is lost or made twice.
//! - **Fluids** keep Java's synchronous path (the sender's FLUIDS fills the receiver's neighbours in the same
//!   transaction) when the receiver is in the level in place. A receiver in another level is offered what its tick
//!   found its output neighbours take of that fluid; what is sent waits in the receiver (`hz_fin`, saved with it)
//!   until its neighbours take it. (Sunrise: no capability lookups in a parked level.)

use crate::config;
use crate::machine::*;
use crate::recipes::Caches;
use crate::ui::{self, button, frame, icon, inside, power_bar, rft, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub(crate) const ID: &str = "enderio:dimensional_transceiver";
const RATIO_KEY: &str = "enderio:block_transceiver/ratio";
/// TranceiverConfig.energyLoss and bucketEnergyCost (the defaults; this port has no config files).
fn energy_loss() -> f64 { config::f64(config::k::TRANCEIVER_ENERGY_LOSS) }
fn bucket_energy_cost() -> i32 { config::i32(config::k::TRANCEIVER_BUCKET_ENERGY_COST) }
const CHANNEL: &str = "enderio:transceiver";
/// GuiTextField.setMaxStringLength(32) of the channel tab.
const MAX_NAME: usize = 32;
/// The most channels one owner (or the public) may have: a guard for the server's file, not in Java.
const MAX_PER_OWNER: usize = 512;

pub(crate) const IN: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7];
pub(crate) const OUT: &[usize] = &[8, 9, 10, 11, 12, 13, 14, 15];
const CAP_SLOT: usize = 16;

/// ChannelType: POWER, ITEM, FLUID.
pub(crate) const POWER: u8 = 0;
pub(crate) const ITEM: u8 = 1;
pub(crate) const FLUID: u8 = 2;

/// ITransceiverRemoteExec.EXEC_SET_BUFFER as a menu button: + 0 singles, + 1 stacks.
pub(crate) const B_BUFFER: i32 = 400;

// The menu data this machine adds (machine.rs' D_* for the rest).
const T_RATIO: usize = 19; // the internal buffer ratio x 10000
const T_INTAKE: usize = 20; // 2: getMaxEnergyRecieved
const T_BUF: usize = 22; // bufferStacks

type Key = (String, Pos);

pub(crate) fn is(m: &Mach) -> bool {
    m.kind == Kind::Transceiver
}

// ======== Channels

/// A channel: its name, its owner (0 for a public one, UserIdent.NOBODY) and its type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Channel {
    pub name: String,
    pub owner: u128,
    pub ty: u8,
}

impl Channel {
    pub(crate) fn public(&self) -> bool {
        self.owner == 0
    }
    /// Whether `player` may use it: a public channel, or their own.
    pub(crate) fn usable_by(&self, player: u128) -> bool {
        self.owner == 0 || self.owner == player
    }
}

/// Channel's name: trimmed (Channel's constructor), not empty, at most the text field's 32 characters, and only what
/// the text field lets in (ChatAllowedCharacters: no control characters, no section sign).
pub(crate) fn clean_name(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > MAX_NAME || t.chars().any(|c| c.is_control() || c == '§') {
        return None;
    }
    Some(t.to_owned())
}

fn chan_tag(c: &Channel) -> Tag {
    let mut n = Compound::new();
    ss(&mut n, "name", &c.name);
    if c.owner != 0 {
        ss(&mut n, "user", &format!("{:032x}", c.owner));
    }
    si(&mut n, "type", i32::from(c.ty));
    Tag::Compound(n)
}

fn chan_of(n: &Compound) -> Option<Channel> {
    let name = clean_name(&gs(n, "name")?)?;
    let owner = gs(n, "user").and_then(|s| u128::from_str_radix(&s, 16).ok()).unwrap_or(0);
    let ty = gi(n, "type", -1);
    if !(0..3).contains(&ty) {
        return None;
    }
    Some(Channel { name, owner, ty: ty as u8 })
}

/// A ChannelList kept on the block entity (`sendChannels`, `recieveChannels`), in its order, without repeats.
pub(crate) fn read_list(n: &Compound, k: &str) -> Vec<Channel> {
    let mut out: Vec<Channel> = Vec::new();
    for t in glist(n, k) {
        if let Tag::Compound(c) = t
            && let Some(ch) = chan_of(c)
            && !out.contains(&ch)
        {
            out.push(ch);
        }
    }
    out
}

fn write_list(n: &mut Compound, k: &str, v: &[Channel]) {
    if v.is_empty() {
        rm(n, k);
    } else {
        n.insert(js(k), Tag::List(v.iter().map(chan_tag).collect::<Vec<_>>().into()));
    }
}

fn of_type(v: &[Channel], ty: u8) -> Vec<Channel> {
    v.iter().filter(|c| c.ty == ty).cloned().collect()
}

fn buffer_stacks(n: &Compound) -> bool {
    gi(n, "bufferStacks", 1) != 0
}

/// getInventoryStackLimit: 64 with buffered stacks, else 1.
fn stack_limit(n: &Compound) -> u32 {
    if buffer_stacks(n) { 64 } else { 1 }
}

// ---- The register's file: one channel a line, `type<TAB>owner or -<TAB>name`.

pub(crate) fn encode_file(v: &[Channel]) -> String {
    let mut s = String::new();
    for c in v {
        let owner = if c.owner == 0 { "-".to_owned() } else { format!("{:032x}", c.owner) };
        s.push_str(&format!("{}\t{}\t{}\n", c.ty, owner, c.name));
    }
    s
}

pub(crate) fn decode_file(s: &str) -> Vec<Channel> {
    let mut out: Vec<Channel> = Vec::new();
    for line in s.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(ty), Some(owner), Some(name)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let Ok(ty) = ty.parse::<u8>() else { continue };
        if ty > 2 {
            continue;
        }
        let owner = if owner == "-" {
            0
        } else {
            match u128::from_str_radix(owner, 16) {
                Ok(o) => o,
                Err(_) => continue,
            }
        };
        let Some(name) = clean_name(name) else { continue };
        let c = Channel { name, owner, ty };
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

// ---- The wire: what a client is shown and what it asks

/// A channel as a client sees it: its type, whether it is the client's own private one, and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WChan {
    pub ty: u8,
    pub private: bool,
    pub name: String,
}

fn put_wchan(out: &mut Vec<u8>, c: &WChan) {
    let b = c.name.as_bytes();
    out.push(c.ty);
    out.push(u8::from(c.private));
    out.push(b.len().min(255) as u8);
    out.extend_from_slice(&b[..b.len().min(255)]);
}

fn get_wchan(b: &[u8], at: &mut usize) -> Option<WChan> {
    let ty = *b.get(*at)?;
    let private = *b.get(*at + 1)? != 0;
    let len = usize::from(*b.get(*at + 2)?);
    let raw = b.get(*at + 3..*at + 3 + len)?;
    *at += 3 + len;
    let name = clean_name(std::str::from_utf8(raw).ok()?)?;
    (ty < 3 && name.len() == len).then_some(WChan { ty, private, name })
}

fn wire_of(c: &Channel) -> WChan {
    WChan { ty: c.ty, private: !c.public(), name: c.name.clone() }
}

/// The server's state message: the transceiver's position, the channels the player may see, its send and receive
/// lists (public and the player's own, as SendReceivePredicate shows them).
pub(crate) fn encode_state(pos: Pos, avail: &[WChan], send: &[WChan], recv: &[WChan]) -> Vec<u8> {
    let mut out = vec![0u8];
    for v in pos {
        out.extend_from_slice(&v.to_be_bytes());
    }
    for list in [avail, send, recv] {
        out.extend_from_slice(&(list.len().min(u16::MAX as usize) as u16).to_be_bytes());
        for c in list.iter().take(u16::MAX as usize) {
            put_wchan(&mut out, c);
        }
    }
    out
}

pub(crate) fn decode_state(b: &[u8]) -> Option<(Pos, [Vec<WChan>; 3])> {
    if b.first() != Some(&0) || b.len() < 13 {
        return None;
    }
    let p = |i: usize| i32::from_be_bytes([b[1 + i * 4], b[2 + i * 4], b[3 + i * 4], b[4 + i * 4]]);
    let pos = [p(0), p(1), p(2)];
    let mut at = 13;
    let mut lists: [Vec<WChan>; 3] = Default::default();
    for l in lists.iter_mut() {
        let n = u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]);
        at += 2;
        for _ in 0..n {
            l.push(get_wchan(b, &mut at)?);
        }
    }
    Some((pos, lists))
}

/// What a client asks: 0 add a channel, 1 delete one, 2 add or remove one of the open transceiver's send or receive
/// channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Add(WChan),
    Delete(WChan),
    Toggle { send: bool, add: bool, chan: WChan },
}

pub(crate) fn encode_ask(a: &Ask) -> Vec<u8> {
    let mut out = Vec::new();
    match a {
        Ask::Add(c) => {
            out.push(0);
            put_wchan(&mut out, c);
        }
        Ask::Delete(c) => {
            out.push(1);
            put_wchan(&mut out, c);
        }
        Ask::Toggle { send, add, chan } => {
            out.push(2);
            out.push(u8::from(*send));
            out.push(u8::from(*add));
            put_wchan(&mut out, chan);
        }
    }
    out
}

pub(crate) fn decode_ask(b: &[u8]) -> Option<Ask> {
    let mut at = 1;
    let a = match *b.first()? {
        0 => Ask::Add(get_wchan(b, &mut at)?),
        1 => Ask::Delete(get_wchan(b, &mut at)?),
        2 => {
            let send = *b.get(1)? != 0;
            let add = *b.get(2)? != 0;
            at = 3;
            Ask::Toggle { send, add, chan: get_wchan(b, &mut at)? }
        }
        _ => return None,
    };
    (at == b.len()).then_some(a)
}

// ======== Pure transfer rules (unit tested)

/// The stack a slot holds, for [`send_into`]: equality as ItemUtil.areStacksEqual, the count, the item's own limit.
pub(crate) trait Stackish: Clone {
    fn same(&self, o: &Self) -> bool;
    fn n(&self) -> u32;
    fn with_n(&self, n: u32) -> Self;
    fn max(&self) -> u32;
}

/// TransceiverRegistry.sendItem(from, slot, contents, to) on the receiver's output slots: the first equal stack is
/// merged into (to the item's limit, if the stack is under the receiver's stack limit), and only when there is none
/// does the first empty slot take up to the stack limit. Returns what the sender's slot keeps and whether the sender
/// goes on to the next receiver (Java returns empty after filling an empty slot, which ends the send for this tick).
pub(crate) fn send_into<S: Stackish>(outs: &mut [Option<S>], limit: u32, contents: S) -> (Option<S>, bool) {
    let mut contents = contents;
    let mut complete = false;
    for slot in outs.iter_mut() {
        if complete {
            break;
        }
        let Some(existing) = slot.as_ref() else { continue };
        if !existing.same(&contents) {
            continue;
        }
        complete = true;
        if existing.n() < limit {
            let merge = existing.max().saturating_sub(existing.n()).min(contents.n());
            let dest = existing.with_n(existing.n() + merge);
            *slot = Some(dest);
            if merge >= contents.n() {
                return (None, false);
            }
            contents = contents.with_n(contents.n() - merge);
        }
    }
    if !complete {
        for slot in outs.iter_mut() {
            if slot.is_some() {
                continue;
            }
            let n = contents.n().min(limit);
            if n > 0 {
                *slot = Some(contents.with_n(n));
                let rest = contents.n() - n;
                return ((rest > 0).then(|| contents.with_n(rest)), false);
            }
        }
    }
    (Some(contents), true)
}

/// RoundRobinIterator over `len` transceivers from its kept index (-1 at first): the order one pass visits them in.
pub(crate) fn rr_order(index: isize, len: usize) -> Vec<usize> {
    if len == 0 {
        return Vec::new();
    }
    let mut i = index;
    (0..len)
        .map(|_| {
            i += 1;
            if i < 0 || i as usize >= len {
                i = 0;
            }
            i as usize
        })
        .collect()
}

/// TransceiverRegistry.sendPower's arithmetic: what the receiver is offered (the loss taken off) and, for what it
/// took, what the sender pays.
pub(crate) fn with_loss(can_send: i32) -> i32 {
    (f64::from(can_send) * (1.0 - energy_loss())).round() as i32
}

pub(crate) fn plus_loss(received: i32) -> i32 {
    (f64::from(received) / (1.0 - energy_loss())).round() as i32
}

/// The energy a fluid transfer costs: bucketEnergyCost per 1000 mB, at least 1.
pub(crate) fn fluid_cost(mb: u32) -> i32 {
    if bucket_energy_cost() <= 0 {
        return 0;
    }
    (f64::from(bucket_energy_cost()) * f64::from(mb) / 1000.0).max(1.0) as i32
}

/// getMaxSendableEnergy: the energy above the machine's own share of the buffer.
pub(crate) fn sendable(stored: i32, max: i32, ratio: f32) -> i32 {
    stored - (ratio * max as f32) as i32
}

// ======== Server state

#[derive(Default)]
struct Entry {
    key: Key,
    seen: u64,
    send: [Vec<Channel>; 3],
    recv: [Vec<Channel>; 3],
    passed: bool,
}

/// What is on its way to a transceiver, put in when its level ends its tick.
#[derive(Default)]
struct Pending {
    energy: i64,
    /// (output slot 0..8, stack, the sender).
    items: Vec<(usize, ItemStack, Key)>,
    fluids: Vec<(String, u32)>,
}

/// A change a player asked of an open transceiver, applied in its tick.
struct Op {
    player: u128,
    send: bool,
    add: bool,
    chan: Channel,
}

#[derive(Default)]
struct Srv {
    loaded: bool,
    file: Option<std::path::PathBuf>,
    channels: Vec<Channel>,
    list: Vec<Entry>,
    rr: HashMap<Channel, isize>,
    tick: u64,
    pending: HashMap<Key, Pending>,
    returns: HashMap<Key, Vec<ItemStack>>,
    rooms: HashMap<(Key, String), u32>,
    asked: HashMap<(Key, String), u64>,
    ops: Vec<(LevelRef, Pos, Op)>,
    sent: HashMap<u128, Vec<u8>>,
    filling: HashSet<Key>,
}

static SRV: Mutex<Option<Srv>> = Mutex::new(None);

fn srv<T>(f: impl FnOnce(&mut Srv) -> T) -> T {
    let mut g = SRV.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Srv::default))
}

/// ServerChannelRegister's reset (server about to start, stopped), and the registry's.
pub(crate) fn reset() {
    srv(|s| *s = Srv::default());
}

fn ensure_loaded(host: &dyn ServerHost) {
    if srv(|s| s.loaded) {
        return;
    }
    let file = host.world_dir().map(|d| d.join("enderio").join("transceiver_channels.txt"));
    let channels = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| decode_file(&s)).unwrap_or_default();
    srv(|s| {
        if !s.loaded {
            s.loaded = true;
            s.file = file;
            s.channels = channels;
        }
    });
}

fn save() {
    let (file, text) = srv(|s| (s.file.clone(), encode_file(&s.channels)));
    if let Some(f) = file {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = f.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
}

fn registered(c: &Channel) -> bool {
    srv(|s| s.channels.contains(c))
}

/// The pending energy and items for `k` (none if nothing waits).
fn pending_energy(k: &Key) -> i64 {
    srv(|s| s.pending.get(k).map_or(0, |p| p.energy))
}

// ======== The tick

/// TileTransceiver.doUpdate and processTasks, after the framework's redstone check and side IO.
pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    ensure_loaded(&*host);
    let key: Key = (host.dimension().to_owned(), pos);
    // The players' send / receive changes (PacketSendRecieveChannel), checked again here.
    let ops: Vec<Op> = srv(|s| {
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut s.ops).into_iter().partition(|(l, p, _)| *l == level && *p == pos);
        s.ops = rest;
        mine.into_iter().map(|(_, _, o)| o).collect()
    });
    for op in ops {
        apply_op(e, &op);
    }
    // TransceiverRegistry.register on the first tick, and removeUnregsiteredChannels.
    let fresh = srv(|s| !s.list.iter().any(|x| x.key == key));
    if fresh {
        for k in ["sendChannels", "recieveChannels"] {
            let kept: Vec<Channel> = read_list(&e.nbt, k).into_iter().filter(registered).collect();
            write_list(&mut e.nbt, k, &kept);
        }
    }
    refresh(&key, e, passed);
    // Fluid the FLUIDS handler sent to receivers in other levels: on its way.
    let out = glist(&e.nbt, "hz_fout").to_vec();
    if !out.is_empty() {
        rm(&mut e.nbt, "hz_fout");
        srv(|s| {
            for t in out {
                let Tag::Compound(t) = t else { continue };
                let (Some(dim), Some(f)) = (gs(&t, "d"), gs(&t, "f")) else { continue };
                let p = gia(&t, "p");
                let a = gi(&t, "a", 0);
                if p.len() != 3 || a <= 0 {
                    continue;
                }
                s.pending.entry((dim, [p[0], p[1], p[2]])).or_default().fluids.push((f, a as u32));
            }
        });
    }
    // ContinuousTask: the upkeep, each tick the redstone allows (checkProgress).
    if passed && energy(e) > 0 {
        let want = power_use(c, e, m);
        use_power(c, e, m, want);
    }
    if passed {
        process_power(host, c, level, pos, e, m, &key);
        process_items(host, c, e, &key);
    }
    push_fluids(host, level, pos, e);
    find_rooms(host, level, pos, e, &key);
}

fn apply_op(e: &mut Fields, op: &Op) {
    if !op.chan.usable_by(op.player) || (op.add && !registered(&op.chan)) {
        return;
    }
    let k = if op.send { "sendChannels" } else { "recieveChannels" };
    let mut v = read_list(&e.nbt, k);
    if op.add {
        if !v.contains(&op.chan) {
            v.push(op.chan.clone());
        }
    } else {
        v.retain(|c| *c != op.chan);
    }
    write_list(&mut e.nbt, k, &v);
}

fn refresh(key: &Key, e: &Fields, passed: bool) {
    let send = read_list(&e.nbt, "sendChannels");
    let recv = read_list(&e.nbt, "recieveChannels");
    srv(|s| {
        let tick = s.tick;
        let i = match s.list.iter().position(|x| x.key == *key) {
            Some(i) => i,
            None => {
                s.list.push(Entry { key: key.clone(), ..Entry::default() });
                s.list.len() - 1
            }
        };
        let en = &mut s.list[i];
        en.seen = tick;
        en.passed = passed;
        for t in 0..3u8 {
            en.send[t as usize] = of_type(&send, t);
            en.recv[t as usize] = of_type(&recv, t);
        }
    });
}

/// The registry's transceivers in `ch`'s round-robin order from its kept index, and that index.
fn rr_keys(ch: &Channel) -> (Vec<Key>, isize) {
    srv(|s| {
        let idx = s.rr.get(ch).copied().unwrap_or(-1);
        let keys: Vec<Key> = rr_order(idx, s.list.len()).into_iter().map(|i| s.list[i].key.clone()).collect();
        (keys, idx)
    })
}

/// The kept index after visiting `visited` of a pass started at `idx`.
fn rr_store(ch: &Channel, idx: isize, visited: usize) {
    srv(|s| {
        let len = s.list.len().max(1) as isize;
        let mut i = idx;
        for _ in 0..visited {
            i += 1;
            if i < 0 || i >= len {
                i = 0;
            }
        }
        s.rr.insert(ch.clone(), i);
    });
}

fn entry_has(k: &Key, recv_ty: u8, any_of: &[Channel], need_passed: bool) -> bool {
    srv(|s| {
        s.list.iter().find(|x| x.key == *k).is_some_and(|x| {
            (!need_passed || x.passed) && x.recv[recv_ty as usize].iter().any(|c| any_of.contains(c))
        })
    })
}

/// A receiver as it is now (its level may be parked: reads only), with what is already on its way to it.
struct Peek {
    level: LevelRef,
    entity: BlockEntityRef,
    stored: i64,
    max: i32,
    intake: i32,
    limit: u32,
    live: Vec<Option<ItemStack>>,
    outs: Vec<Option<ItemStack>>,
}

fn peek(host: &dyn ServerHost, c: &Caches, k: &Key) -> Option<Peek> {
    let level = host.level(&k.0)?;
    if level.block(host, k.1)?.id(host)? != ID {
        return None;
    }
    let entity = host.block_entity(level, k.1)?;
    let m = mach(ID)?;
    let mut f = Fields::default();
    f.nbt = entity.data(host)?;
    f.items = (0..m.slots as u32).map(|i| entity.item_slot(host, i).ok().flatten()).collect();
    let live: Vec<Option<ItemStack>> = OUT.iter().map(|&s| f.items.get(s).cloned().flatten()).collect();
    let mut outs = live.clone();
    let mut stored = i64::from(energy(&f));
    srv(|s| {
        if let Some(p) = s.pending.get(k) {
            stored += p.energy;
            for (i, st, _) in &p.items {
                let Some(slot) = outs.get_mut(*i) else { continue };
                match slot {
                    Some(h) if h.is_stackable_with(st) => {
                        let _ = h.grow(st.count());
                    }
                    None => *slot = Some(st.clone()),
                    _ => {}
                }
            }
        }
    });
    Some(Peek { level, entity, stored, max: max_energy(c, &f, m), intake: intake(c, &f, m), limit: stack_limit(&f.nbt), live, outs })
}

/// processPower: send above the machine's share along each POWER send channel, then hand what came in to the
/// neighbours (PowerDistributor) if it receives power.
fn process_power(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, key: &Key) {
    let ratio = c.float(RATIO_KEY, &cap_data(e, m));
    let max = max_energy(c, e, m);
    let send = of_type(&read_list(&e.nbt, "sendChannels"), POWER);
    let mut can = sendable(energy(e), max, ratio);
    for ch in &send {
        if can <= 0 {
            break;
        }
        send_power(host, c, e, m, key, can, ch);
        can = sendable(energy(e), max, ratio);
    }
    let can = sendable(energy(e), max, ratio);
    if can > 0 && read_list(&e.nbt, "recieveChannels").iter().any(|c| c.ty == POWER) {
        let used = distribute(host, level, pos, e, can);
        use_power(c, e, m, used);
    }
}

/// TransceiverRegistry.sendPower: every receiver of the channel is offered `can_send` less the loss (the offer is not
/// lowered between receivers, as in Java); the sender pays what each took plus the loss.
fn send_power(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, m: &Mach, key: &Key, can_send: i32, ch: &Channel) {
    let (keys, idx) = rr_keys(ch);
    let n = keys.len();
    for k in keys {
        if k == *key || !entry_has(&k, POWER, std::slice::from_ref(ch), false) {
            continue;
        }
        let Some(p) = peek(&*host, c, &k) else { continue };
        let offer = with_loss(can_send);
        // receiveEnergy(null, ...): no more than the intake, nor the room.
        let room = (i64::from(p.max) - p.stored).max(0);
        let got = i64::from(offer).min(i64::from(p.intake)).min(room).max(0) as i32;
        if got > 0 {
            srv(|s| s.pending.entry(k.clone()).or_default().energy += i64::from(got));
            use_power(c, e, m, plus_loss(got));
        }
    }
    rr_store(ch, idx, n);
}

struct HS<'a> {
    st: ItemStack,
    host: &'a dyn Host,
}

impl Clone for HS<'_> {
    fn clone(&self) -> Self {
        HS { st: self.st.clone(), host: self.host }
    }
}

impl Stackish for HS<'_> {
    fn same(&self, o: &Self) -> bool {
        self.st.is_stackable_with(&o.st)
    }
    fn n(&self) -> u32 {
        self.st.count()
    }
    fn with_n(&self, n: u32) -> Self {
        HS { st: with_count(&self.st, n).unwrap_or_else(|| self.st.clone()), host: self.host }
    }
    fn max(&self) -> u32 {
        max_stack(self.host, &self.st)
    }
}

/// processItems: each input stack along the ITEM send channels (TransceiverRegistry.sendItem).
fn process_items(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, key: &Key) {
    let send = of_type(&read_list(&e.nbt, "sendChannels"), ITEM);
    if send.is_empty() {
        return;
    }
    for slot in 0..IN.len() {
        if energy(e) <= 0 {
            return;
        }
        let Some(st) = e.items.get(slot).cloned().flatten() else { continue };
        send_item(host, c, e, key, &send, slot, st);
    }
}

fn send_item(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, key: &Key, send: &[Channel], slot: usize, st: ItemStack) {
    let mut contents = st;
    for ch in send {
        let (keys, idx) = rr_keys(ch);
        let mut visited = 0;
        let mut stop = false;
        for k in keys {
            visited += 1;
            if k == *key || !entry_has(&k, ITEM, std::slice::from_ref(ch), true) {
                continue;
            }
            let Some(p) = peek(&*host, c, &k) else { continue };
            let mut outs: Vec<Option<HS>> = p.outs.iter().map(|o| o.clone().map(|st| HS { st, host: &*host })).collect();
            let (keep, go) = send_into(&mut outs, p.limit, HS { st: contents.clone(), host: &*host });
            let after: Vec<Option<ItemStack>> = outs.into_iter().map(|o| o.map(|h| h.st)).collect();
            // What each output slot gained goes on its way.
            let mut adds = Vec::new();
            for (i, (now, was)) in after.iter().zip(p.outs.iter()).enumerate() {
                let gained = now.as_ref().map_or(0, ItemStack::count).saturating_sub(was.as_ref().map_or(0, ItemStack::count));
                if gained > 0
                    && let Some(s) = now.as_ref().and_then(|n| with_count(n, gained))
                {
                    adds.push((i, s, key.clone()));
                }
            }
            if !adds.is_empty() {
                srv(|s| s.pending.entry(k.clone()).or_default().items.extend(adds));
            }
            let keep = keep.map(|h| h.st);
            e.items[slot] = keep.clone();
            if !go {
                stop = true;
                break;
            }
            match keep {
                Some(rest) => contents = rest,
                None => {
                    stop = true;
                    break;
                }
            }
        }
        rr_store(ch, idx, visited);
        if stop {
            return;
        }
    }
}

// ---- Fluids

/// `hz_fin`: fluid sent from another level, waiting for the output neighbours; handed to them each tick in Java's
/// order (TileTransceiver.recieveFluid: the faces that may output, the first that takes some).
fn push_fluids(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields) {
    let fin = fluids_in(&e.nbt);
    if fin.is_empty() {
        return;
    }
    let modes = face_modes(&e.nbt);
    let mut left = Vec::new();
    for (f, mut a) in fin {
        for face in 0..6 {
            if a == 0 {
                break;
            }
            if !can_output(modes[face]) {
                continue;
            }
            let Some(cap) = level.capability(host, &FLUIDS, step(pos, face), Some(FACES[opposite(face)])) else { continue };
            let Some(res) = crate::machines2::fluid_res(&*host, &f, a) else { break };
            let moved = host.transaction(|h, tx| Ok::<u32, ()>(cap.insert(h, tx, &res, a).unwrap_or(0).min(a))).unwrap_or(0);
            a -= moved;
        }
        if a > 0 {
            left.push((f, a));
        }
    }
    set_fluids_in(&mut e.nbt, &left);
}

fn fluids_in(n: &Compound) -> Vec<(String, u32)> {
    glist(n, "hz_fin")
        .iter()
        .filter_map(|t| match t {
            Tag::Compound(c) => Some((gs(c, "f")?, gi(c, "a", 0).max(0) as u32)),
            _ => None,
        })
        .filter(|(_, a)| *a > 0)
        .collect()
}

fn set_fluids_in(n: &mut Compound, v: &[(String, u32)]) {
    if v.is_empty() {
        rm(n, "hz_fin");
        return;
    }
    let list: Vec<Tag> = v
        .iter()
        .map(|(f, a)| {
            let mut c = Compound::new();
            ss(&mut c, "f", f);
            si(&mut c, "a", (*a).min(i32::MAX as u32) as i32);
            Tag::Compound(c)
        })
        .collect();
    n.insert(js("hz_fin"), Tag::List(list.into()));
}

const PROBE_MB: u32 = 1_000_000;

/// For each fluid a sender in another level offered this receiver lately: how much the first output neighbour that
/// takes it would take now (an aborted fill), less what already waits.
fn find_rooms(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &Fields, key: &Key) {
    let now = srv(|s| s.tick);
    let fluids: Vec<String> = srv(|s| {
        s.asked.retain(|_, t| now.saturating_sub(*t) <= 40);
        s.asked.keys().filter(|(k, _)| k == key).map(|(_, f)| f.clone()).collect()
    });
    if fluids.is_empty() {
        return;
    }
    let modes = face_modes(&e.nbt);
    let waiting = fluids_in(&e.nbt);
    for f in fluids {
        let mut room = 0u32;
        if let Some(res) = crate::machines2::fluid_res(&*host, &f, PROBE_MB) {
            for face in 0..6 {
                if !can_output(modes[face]) {
                    continue;
                }
                let Some(cap) = level.capability(host, &FLUIDS, step(pos, face), Some(FACES[opposite(face)])) else { continue };
                let probe = host.transaction(|h, tx| -> Result<(), u32> { Err(cap.insert(h, tx, &res, PROBE_MB).unwrap_or(0)) });
                if let Err(TransactionError::Aborted(n)) = probe
                    && n > 0
                {
                    room = n;
                    break;
                }
            }
        }
        let held: u32 = waiting.iter().filter(|(w, _)| *w == f).map(|(_, a)| *a).sum();
        let on_way: u32 = srv(|s| s.pending.get(key).map_or(0, |p| p.fluids.iter().filter(|(w, _)| *w == f).map(|(_, a)| *a).sum()));
        let room = room.saturating_sub(held).saturating_sub(on_way);
        srv(|s| {
            s.rooms.insert((key.clone(), f), room);
        });
    }
}

/// The FLUIDS a transceiver shows (TileTransceiver.FluidCap): it holds nothing and is never drained; a fill goes
/// along its FLUID send channels to the first receiver that takes some (TransceiverRegistry.fill).
pub(crate) struct TransceiverFluids(pub BlockSide);

impl ResourceHandler<FluidResource> for TransceiverFluids {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, _host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        None
    }
    fn amount(&self, _host: &mut dyn ServerHost, _index: usize) -> u32 {
        0
    }
    // TODO(no API): getTankProperties reported the receivers' neighbours' tanks; a handler here has one index, and a
    // fill is what moves fluid.
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&FluidResource>) -> u32 {
        u32::MAX
    }
    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        if index != 0 || amount == 0 {
            return Ok(0);
        }
        let Some((m, entity, e)) = read_at(&*host, &self.0) else { return Ok(0) };
        if !is(m) {
            return Ok(0);
        }
        // fill(from, ...): a face that may receive input, the redstone passed, a send channel, power.
        if let Some(d) = self.0.side
            && !can_receive(face_modes(&e.nbt)[face_index(d)])
        {
            return Ok(0);
        }
        let key: Key = (host.dimension().to_owned(), self.0.pos);
        let send = of_type(&read_list(&e.nbt, "sendChannels"), FLUID);
        if send.is_empty() || gi(&e.nbt, "redstoneCheckPassed", 1) == 0 || energy(&e) <= 0 {
            return Ok(0);
        }
        let Some(fluid) = crate::machines2::fluid_id(&*host, resource) else { return Ok(0) };
        // inFluidFill
        if !srv(|s| s.filling.insert(key.clone())) {
            return Ok(0);
        }
        let mut got = 0;
        let mut away = None;
        'all: for ch in &send {
            let (keys, idx) = rr_keys(ch);
            let mut visited = 0;
            for k in keys {
                visited += 1;
                if k == key {
                    continue;
                }
                let (n, a) = receive_fluid(host, tx, &k, &send, resource, &fluid, amount);
                if n > 0 {
                    got = n;
                    away = a;
                    rr_store(ch, idx, visited);
                    break 'all;
                }
            }
            rr_store(ch, idx, visited);
        }
        srv(|s| s.filling.remove(&key));
        if got == 0 {
            return Ok(0);
        }
        let mut c = Compound::new();
        let stored = energy(&e);
        si(&mut c, "energy", stored - stored.min(fluid_cost(got)));
        if let Some((k, f, a)) = away {
            let mut list = glist(&e.nbt, "hz_fout").to_vec();
            let mut t = Compound::new();
            ss(&mut t, "d", &k.0);
            sia(&mut t, "p", k.1.to_vec());
            ss(&mut t, "f", &f);
            si(&mut t, "a", a as i32);
            list.push(Tag::Compound(t));
            c.insert(js("hz_fout"), Tag::List(list.into()));
        }
        // Inside the caller's transaction: an aborted fill puts the sender back too.
        let _ = entity.merge_keep(host, c);
        Ok(got)
    }
    fn extract_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &FluidResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

/// TileTransceiver.recieveFluid of the receiver at `k`: one of the sender's channels among its FLUID receive
/// channels, its redstone passed, not filling itself; the output neighbours in face order, the first that takes some.
/// A receiver in another level takes up to the room its tick found (and the fluid waits in it).
fn receive_fluid(host: &mut dyn ServerHost, tx: &TransactionContext, k: &Key, send: &[Channel], res: &FluidResource, fluid: &str, amount: u32) -> (u32, Option<(Key, String, u32)>) {
    if !entry_has(k, FLUID, send, true) || srv(|s| s.filling.contains(k)) {
        return (0, None);
    }
    let Some(level) = host.level(&k.0) else { return (0, None) };
    if level.block(&*host, k.1).and_then(|b| b.id(&*host)) != Some(ID) {
        return (0, None);
    }
    if level.in_place(&*host) {
        let Some(nbt) = host.block_entity(level, k.1).and_then(|b| b.data(&*host)) else { return (0, None) };
        let modes = face_modes(&nbt);
        for face in 0..6 {
            if !can_output(modes[face]) {
                continue;
            }
            let Some(cap) = level.capability(host, &FLUIDS, step(k.1, face), Some(FACES[opposite(face)])) else { continue };
            let n = cap.insert(host, tx, res, amount).unwrap_or(0).min(amount);
            if n > 0 {
                return (n, None);
            }
        }
        return (0, None);
    }
    let room = srv(|s| {
        let tick = s.tick;
        s.asked.insert((k.clone(), fluid.to_owned()), tick);
        s.rooms.get(&(k.clone(), fluid.to_owned())).copied().unwrap_or(0)
    });
    let n = room.min(amount);
    if n == 0 {
        return (0, None);
    }
    (n, Some((k.clone(), fluid.to_owned(), n)))
}

// ======== Deliveries (each level's tick end)

/// What waits for the transceivers of `level` goes in; items a receiver no longer takes go back to their sender, and
/// items going back to a sender of this level go into its inputs (or drop at it).
pub(crate) fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef) {
    let keys: Vec<Key> = srv(|s| s.pending.keys().cloned().collect());
    let mine: Vec<Key> = keys.into_iter().filter(|k| host.level(&k.0) == Some(level)).collect();
    for k in mine {
        let Some(p) = srv(|s| s.pending.remove(&k)) else { continue };
        deliver(host, level, &k, p);
    }
    let keys: Vec<Key> = srv(|s| s.returns.keys().cloned().collect());
    let mine: Vec<Key> = keys.into_iter().filter(|k| host.level(&k.0) == Some(level)).collect();
    for k in mine {
        let Some(items) = srv(|s| s.returns.remove(&k)) else { continue };
        give_back(host, level, &k, items);
    }
}

fn deliver(host: &mut dyn ServerHost, level: LevelRef, k: &Key, p: Pending) {
    let c = crate::recipes::caches(&*host);
    let ok = level.block(&*host, k.1).and_then(|b| b.id(&*host)) == Some(ID);
    let Some(entity) = host.block_entity(level, k.1).filter(|_| ok) else {
        // Gone: the items go back (the energy and fluid sent to it are lost with it).
        srv(|s| {
            for (_, st, from) in p.items {
                s.returns.entry(from).or_default().push(st);
            }
        });
        return;
    };
    let Some(m) = mach(ID) else { return };
    let mut f = Fields::default();
    f.nbt = entity.data(&*host).unwrap_or_default();
    f.items = (0..m.slots as u32).map(|i| entity.item_slot(&*host, i).ok().flatten()).collect();
    let mut back: Vec<(Key, ItemStack)> = Vec::new();
    if !p.items.is_empty() {
        let mut slots: Vec<Option<ItemStack>> = OUT.iter().map(|&s| f.items.get(s).cloned().flatten()).collect();
        for (i, st, from) in p.items {
            let Some(slot) = slots.get_mut(i) else {
                back.push((from, st));
                continue;
            };
            let most = max_stack(&*host, &st);
            match slot {
                None => {
                    let n = st.count().min(most);
                    *slot = with_count(&st, n);
                    if st.count() > n
                        && let Some(r) = with_count(&st, st.count() - n)
                    {
                        back.push((from, r));
                    }
                }
                Some(h) if h.is_stackable_with(&st) => {
                    let n = most.saturating_sub(h.count()).min(st.count());
                    let _ = h.grow(n);
                    if st.count() > n
                        && let Some(r) = with_count(&st, st.count() - n)
                    {
                        back.push((from, r));
                    }
                }
                _ => back.push((from, st)),
            }
        }
        let _ = host.transaction(|h, tx| {
            for (i, s) in slots.into_iter().enumerate() {
                let _ = entity.set_item_slot(h, tx, OUT[i] as u32, s);
            }
            Ok::<(), ()>(())
        });
    }
    let mut out = Compound::new();
    if p.energy > 0 {
        let max = max_energy(&c, &f, m);
        let now = (i64::from(energy(&f)) + p.energy).min(i64::from(max)).max(0);
        si(&mut out, "energy", now as i32);
    }
    if !p.fluids.is_empty() {
        let mut fin = fluids_in(&f.nbt);
        for (fl, a) in p.fluids {
            match fin.iter_mut().find(|(w, _)| *w == fl) {
                Some(x) => x.1 = x.1.saturating_add(a),
                None => fin.push((fl, a)),
            }
        }
        set_fluids_in(&mut out, &fin);
    }
    if !out.is_empty() {
        let _ = entity.merge_keep(host, out);
    }
    if !back.is_empty() {
        srv(|s| {
            for (from, st) in back {
                s.returns.entry(from).or_default().push(st);
            }
        });
    }
}

/// Items a receiver could not take, back into the sender's input slots (merged, then empty ones), the rest dropped.
fn give_back(host: &mut dyn ServerHost, level: LevelRef, k: &Key, items: Vec<ItemStack>) {
    let ok = level.block(&*host, k.1).and_then(|b| b.id(&*host)) == Some(ID);
    let entity = host.block_entity(level, k.1).filter(|_| ok);
    let mut drop: Vec<ItemStack> = Vec::new();
    if let Some(entity) = entity {
        let mut slots: Vec<Option<ItemStack>> = IN.iter().map(|&s| entity.item_slot(&*host, s as u32).ok().flatten()).collect();
        for st in items {
            let most = max_stack(&*host, &st);
            let mut left = st.count();
            for s in slots.iter_mut() {
                if left == 0 {
                    break;
                }
                if let Some(h) = s.as_mut().filter(|h| h.is_stackable_with(&st)) {
                    let n = most.saturating_sub(h.count()).min(left);
                    let _ = h.grow(n);
                    left -= n;
                }
            }
            for s in slots.iter_mut() {
                if left == 0 {
                    break;
                }
                if s.is_none() {
                    let n = most.min(left);
                    *s = with_count(&st, n);
                    left -= n;
                }
            }
            if left > 0
                && let Some(r) = with_count(&st, left)
            {
                drop.push(r);
            }
        }
        let _ = host.transaction(|h, tx| {
            for (i, s) in slots.into_iter().enumerate() {
                let _ = entity.set_item_slot(h, tx, IN[i] as u32, s);
            }
            Ok::<(), ()>(())
        });
    } else {
        drop = items;
    }
    let at = centre(k.1);
    for st in drop {
        let _ = level.spawn_item(host, at[0], at[1], at[2], st, 10);
    }
}

// ======== The server tick: the registry's upkeep and the open screens' channel lists

pub(crate) fn server_tick(host: &mut dyn ServerHost, event: &ServerTickEvent<'_>) {
    if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
        return;
    }
    let now = srv(|s| {
        s.tick += 1;
        let t = s.tick;
        // A transceiver that stopped ticking (unloaded, removed) leaves the registry (dergister).
        s.list.retain(|x| x.seen + 2 >= t);
        t
    });
    let _ = now;
    let viewers: Vec<u128> = with_state(|s| s.open.keys().copied().collect());
    for u in viewers {
        let Some(bytes) = state_for(host, u) else {
            srv(|s| s.sent.remove(&u));
            continue;
        };
        if srv(|s| s.sent.get(&u) == Some(&bytes)) {
            continue;
        }
        let Some(p) = host.player(u) else { continue };
        if p.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(bytes.clone())).is_ok() {
            srv(|s| s.sent.insert(u, bytes));
        }
    }
}

/// The open transceiver of player `u`, from their menu (its first slot's block entity): never from the client.
fn open_transceiver(host: &dyn ServerHost, u: u128) -> Option<(LevelRef, Pos)> {
    let p = host.player(u)?;
    let menu = p.container_menu(host)?;
    if menu.kind(host)? != Some(ID.to_owned()) {
        return None;
    }
    match menu.slot_backing(host, 0)? {
        MenuSlotBacking::BlockEntity { level, pos, .. } => Some((level, pos)),
        _ => None,
    }
}

fn state_for(host: &dyn ServerHost, u: u128) -> Option<Vec<u8>> {
    let (level, pos) = open_transceiver(host, u)?;
    let nbt = host.block_entity(level, pos)?.data(host)?;
    let avail: Vec<WChan> = srv(|s| s.channels.iter().filter(|c| c.usable_by(u)).map(wire_of).collect());
    let shown = |k: &str| -> Vec<WChan> { read_list(&nbt, k).iter().filter(|c| c.usable_by(u)).map(wire_of).collect() };
    Some(encode_state(pos, &avail, &shown("sendChannels"), &shown("recieveChannels")))
}

// ---- The serverbound asks (PacketAddRemoveChannel, PacketSendRecieveChannel)

struct Net;

impl IPayloadHandler for Net {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        if cx.flow() == PayloadDirection::ToClient {
            if let Some((pos, lists)) = decode_state(&payload.0) {
                let [avail, send, recv] = lists;
                client(|c| *c = CState { pos: Some(pos), avail, send, recv });
            }
            return Ok(());
        }
        // The sender is the connection's player, never one the bytes name.
        let Ok(player) = cx.player() else { return Ok(()) };
        let uuid = player.uuid();
        let Ok(host) = cx.server_host() else { return Ok(()) };
        let Some(ask) = decode_ask(&payload.0) else { return Ok(()) };
        ensure_loaded(&*host);
        // Every ask comes from a transceiver's screen the player has open.
        let Some((level, pos)) = open_transceiver(&*host, uuid) else { return Ok(()) };
        let owned = |w: &WChan| Channel { name: w.name.clone(), owner: if w.private { uuid } else { 0 }, ty: w.ty };
        match ask {
            Ask::Add(w) => {
                let ch = owned(&w);
                let added = srv(|s| {
                    let mine = s.channels.iter().filter(|c| c.owner == ch.owner).count();
                    if s.channels.contains(&ch) || mine >= MAX_PER_OWNER {
                        return false;
                    }
                    s.channels.push(ch);
                    true
                });
                if added {
                    save();
                }
            }
            Ask::Delete(w) => {
                // A public channel anyone may delete (Java); a private one only its owner, which `owned` makes it.
                let ch = owned(&w);
                let gone = srv(|s| {
                    let before = s.channels.len();
                    s.channels.retain(|c| *c != ch);
                    s.channels.len() != before
                });
                if gone {
                    save();
                }
            }
            Ask::Toggle { send, add, chan } => {
                let ch = owned(&chan);
                srv(|s| s.ops.push((level, pos, Op { player: uuid, send, add, chan: ch })));
            }
        }
        Ok(())
    }
}

// ======== Registration and the framework's calls

pub(crate) fn register(r: &mut dyn Registrar) {
    let machines = r.block_entity_type_key("enderio:machine");
    r.block_entity_capability_before_game(&FLUIDS, &machines, |level, at, state, _, offer| {
        if level.state_block(state) == Some(ID) {
            offer.offer(|| Box::new(TransceiverFluids(at)) as Box<dyn ResourceHandler<FluidResource>>);
        }
    });
    r.payload_handlers().registrar("1").play_bidirectional(PayloadId(CHANNEL.into()), Arc::new(Net), Some(Arc::new(Net)));
}

/// The menu buttons: the buffer toggle (ContainerTransceiver.doSetBufferStacks).
pub(crate) fn menu_button(e: &mut Fields, id: i32) -> bool {
    match id {
        400 | 401 => {
            si(&mut e.nbt, "bufferStacks", id - B_BUFFER);
            true
        }
        _ => false,
    }
}

/// What the dropped item keeps (the @Store fields), and the fluid still waiting.
pub(crate) fn kept(m: &Mach) -> &'static [&'static str] {
    if is(m) { &["sendChannels", "recieveChannels", "bufferStacks", "hz_fin"] } else { &[] }
}

pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    if let Some(v) = e.nbt.get(&js("bufferStacks")) {
        out.insert(js("bufferStacks"), v.clone());
    }
}

pub(crate) fn fill_data(c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    if !is(m) {
        return;
    }
    d[T_RATIO] = (c.float(RATIO_KEY, &cap_data(e, m)) * 10000.0).round() as i32;
    put2(d, T_INTAKE, intake(c, e, m));
    d[T_BUF] = i32::from(buffer_stacks(&e.nbt));
}

/// isMachineItemValidForSlot: any stack into the inputs.
pub(crate) fn valid_for_slot(slot: usize) -> bool {
    IN.contains(&slot)
}

pub(crate) fn slot_rule(slot: usize) -> (bool, Option<u32>) {
    (IN.contains(&slot), None)
}

/// The stack limit of the transceiver's slots (getInventoryStackLimit with "Limit to single items").
pub(crate) fn limit_of(e: &Fields) -> u32 {
    stack_limit(&e.nbt)
}

/// The menu's limit, from the block entity (the update tag carries `bufferStacks` to the client).
pub(crate) fn menu_limit(host: &dyn Host, pos: Option<Pos>) -> Option<u32> {
    let pos = pos?;
    let level = host.level(host.dimension())?;
    let data = host.block_entity(level, pos)?.data(host)?;
    Some(stack_limit(&data))
}

/// isActive: hasPower.
pub(crate) fn is_active(e: &Fields) -> bool {
    energy(e) > 0
}

// ======== The in-world portal (TransceiverRenderer)

/// While active, a cube of the ender fluid's texture breathing between 0.65 and 0.75 of the block every 5 s.
/// (Java also fades it from 0.95 to 0.7 alpha; a block entity's cube has no alpha here.)
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    if event.block != ID {
        return;
    }
    if !host.block_state_string(event.state).is_some_and(|s| s.contains("active=true")) {
        return;
    }
    let t = event.draw.animation_time();
    let time = (50.0 - (t.floor() as i64).rem_euclid(100) as f64).abs() as f32 / 50.0;
    let scale = 0.75 - time * 0.1;
    let lo = 8.0 - 8.0 * scale;
    let hi = 8.0 + 8.0 * scale;
    let face = Some(CubeFace::new("enderio:block/ender_still"));
    let _ = event.draw.cube([lo; 3], [hi; 3], [face, face, face, face, face, face], 0xFF_FFFF);
}

// ======== The screen (GuiTransceiver, GeneralTab, ChannelTab)

const GEN_TEX: &str = "enderio:gui/40/transceiver_general";
const CH_TEX: &str = "enderio:gui/40/transceiver_channel_select";
const W: f32 = 256.0;
pub(crate) const INV: [f32; 2] = [47.0, 86.0];

// IconEIO
const ICON_TABS: [[f32; 2]; 4] = [[16.0, 224.0], [0.0, 112.0], [16.0, 128.0], [0.0, 128.0]];
const ICON_ITEM_STACK: [f32; 2] = [144.0, 208.0];
const ICON_ITEM_SINGLE: [f32; 2] = [160.0, 208.0];
const ICON_MINUS: [f32; 2] = [16.0, 192.0];
const ICON_LOCK_UNLOCKED: [f32; 2] = [32.0, 192.0];
const ICON_LOCK_LOCKED: [f32; 2] = [48.0, 192.0];
const ICON_PLUS: [f32; 2] = [80.0, 192.0];
const ICON_ARROWS: [f32; 2] = [176.0, 192.0];
const BUTTON_DISABLED: [f32; 2] = [32.0, 208.0];

// GeneralTab
const BUF_BUTTON: [f32; 4] = [W - 5.0 - 16.0, 43.0, 16.0, 16.0];
const MAIN_BAR: [f32; 4] = [11.0, 14.0, 9.0, 58.0];
const SEND_BAR: [f32; 4] = [23.0, 14.0, 9.0, 58.0];
const ITEM_INV: [f32; 2] = [54.0, 30.0];
const SPACING: f32 = 5.0;
const CAP_AT: [f32; 2] = [7.0, 76.0];

// ChannelTab
const FIELD: [f32; 4] = [8.0, 12.0, 103.0, 16.0];
const ADD_BUTTON: [f32; 4] = [137.0, 12.0, 16.0, 16.0];
const PRIVATE_BUTTON: [f32; 4] = [118.0, 12.0, 16.0, 16.0];
const LISTS: [[f32; 4]; 3] = [[7.0, 48.0, 104.0, 90.0], [143.0, 48.0, 104.0, 35.0], [143.0, 103.0, 104.0, 35.0]];
const DELETE_BUTTON: [f32; 4] = [7.0 + 104.0 - 20.0, 48.0 + 90.0 + 4.0, 16.0, 16.0];
const SEND_BUTTON: [f32; 4] = [143.0 - 24.0, 48.0 + 17.0 - 9.0, 16.0, 16.0];
const RECV_BUTTON: [f32; 4] = [143.0 - 24.0, 103.0 + 17.0 - 9.0, 16.0, 16.0];
/// GuiScrollableList: rows of the font's height + 4, a margin of 2.
const ROW: f32 = 13.0;
const MARGIN: f32 = 2.0;

/// The slots of the general tab (ContainerTransceiver.setItemSlotLocations): the inputs 4 x 2 at (54, 30), the outputs
/// 4 x 2 after a 5 pixel gap, the capacitor at (7, 76).
pub(crate) fn slots() -> Vec<Option<[f32; 2]>> {
    let mut v = Vec::new();
    for half in 0..2 {
        let x0 = ITEM_INV[0] + half as f32 * (72.0 + SPACING);
        for row in 0..2 {
            for i in 0..4 {
                v.push(Some([x0 + i as f32 * 18.0, ITEM_INV[1] + row as f32 * 18.0]));
            }
        }
    }
    v.push(Some(CAP_AT));
    v
}

/// The channels the server last showed this client, for the open transceiver.
#[derive(Default)]
struct CState {
    pos: Option<Pos>,
    avail: Vec<WChan>,
    send: Vec<WChan>,
    recv: Vec<WChan>,
}

static CLIENT: Mutex<Option<CState>> = Mutex::new(None);

fn client<T>(f: impl FnOnce(&mut CState) -> T) -> T {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(CState::default))
}

/// A channel tab's own state: the text field, the private toggle, the selection (list, channel) and the lists'
/// scroll.
#[derive(Clone)]
struct TabUi {
    text: String,
    private: bool,
    focus: bool,
    sel: Option<(usize, WChan)>,
    scroll: [f32; 3],
}

impl Default for TabUi {
    fn default() -> Self {
        // onGuiInit: the text field focused.
        TabUi { text: String::new(), private: false, focus: true, sel: None, scroll: [0.0; 3] }
    }
}

#[derive(Default)]
struct CUi {
    pos: Option<Pos>,
    tab: usize,
    tabs: [TabUi; 3],
    /// A list being dragged: (list, scroll multiplier).
    drag: Option<(usize, f32)>,
    asks: Vec<Ask>,
}

static CUI: Mutex<Option<CUi>> = Mutex::new(None);

fn cui<T>(f: impl FnOnce(&mut CUi) -> T) -> T {
    let mut g = CUI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(CUi::default))
}

fn csync(host: &dyn ClientHost) {
    let pos = host.screen_pos();
    cui(|u| {
        if u.pos != pos {
            let asks = std::mem::take(&mut u.asks);
            *u = CUi { pos, asks, ..CUi::default() };
        }
    });
}

/// The tab shown (0 the general one), for ui.rs' side buttons and overlay.
pub(crate) fn tab() -> usize {
    cui(|u| u.tab)
}

/// The screen closed: a new opening starts on the general tab (as a new GuiTransceiver does).
pub(crate) fn closed() {
    cui(|u| {
        let asks = std::mem::take(&mut u.asks);
        *u = CUi { asks, ..CUi::default() };
    });
}

/// The asks the screen made (sent on the client tick, which has a mutable host).
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let asks = cui(|u| std::mem::take(&mut u.asks));
    for a in asks {
        let _ = host.send_payload_to_server(&PayloadId(CHANNEL.into()), PayloadBytes(encode_ask(&a)));
    }
}

/// The open screen's lists of one type: none until the server has sent this transceiver's.
fn lists_of(ty: u8) -> [Vec<WChan>; 3] {
    let open = cui(|u| u.pos);
    client(|c| {
        if open.is_none() || c.pos != open {
            return Default::default();
        }
        let f = |v: &Vec<WChan>| v.iter().filter(|w| w.ty == ty).cloned().collect::<Vec<_>>();
        [f(&c.avail), f(&c.send), f(&c.recv)]
    })
}

fn tab_rect(i: usize) -> [f32; 4] {
    [W - 3.0, 4.0 + 24.0 * i as f32, 24.0, 24.0]
}

/// GuiContainerBaseEIO.tabAreas of the transceiver's screen: its four tabs (window-relative).
pub(crate) fn tab_areas() -> Vec<[f32; 4]> {
    (0..4).map(tab_rect).collect()
}

/// GuiContainerBaseEIO.renderTab: the active tab drawn in full, the others 3 pixels in.
fn draw_tab(d: &mut dyn DrawContext, o: [f32; 2], i: usize, on: bool) {
    let r = tab_rect(i);
    let bx = if on { 0.0 } else { 3.0 };
    let w = 24.0 - 3.0 - bx;
    icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 48.0], [w, 24.0], [w, 24.0]);
    icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 24.0], [w, 24.0], [w, 24.0]);
    icon(d, o, [r[0] + 3.0, r[1]], [208.0 + 48.0 - 21.0, 0.0], [21.0, 24.0], [21.0, 24.0]);
    icon(d, o, [r[0] + 12.0 - 8.0, r[1] + 12.0 - 8.0], ICON_TABS[i], [16.0, 16.0], [16.0, 16.0]);
}

fn tab_hit(at: [f32; 2]) -> Option<usize> {
    (0..4).find(|i| {
        let r = tab_rect(*i);
        inside([r[0], r[1] - 1.0, r[2] + 1.0, r[3] + 2.0], at)
    })
}

fn centred(d: &mut dyn DrawContext, o: [f32; 2], s: &str, cx: f32, y: f32) {
    let w = d.text_width(s);
    text(d, s, o[0] + cx - (w / 2.0).floor(), o[1] + y, 0xFFFF_FFFF, true);
}

/// The general tab's two bars (PowerBarDataMain, PowerBarDataSend): (stored, max) of each.
fn bars(data: &[i32]) -> ((i64, i64), (i64, i64)) {
    let stored = i64::from(get2(data, D_ENERGY));
    let max = i64::from(get2(data, D_MAX));
    let ratio = data[T_RATIO] as f32 / 10000.0;
    let main_max = (max as f32 * ratio) as i64;
    let send_max = (max as f32 * (1.0 - ratio)) as i64;
    ((stored.min(main_max), main_max), ((stored - (max - send_max)).max(0), send_max))
}

/// Keeps the screen's slots where the tab wants them: shown on the general tab, hidden on the channel tabs
/// (ContainerTransceiver.setPlayerInventoryVisible, setBufferSlotsVisible).
fn place_slots(host: &dyn ClientHost, general: bool) {
    let pos = slots();
    for (i, p) in pos.iter().enumerate() {
        let _ = host.set_screen_slot(ID, i, if general { *p } else { None });
    }
    for i in 0..36 {
        let at = if i < 27 { [INV[0] + (i % 9) as f32 * 18.0, INV[1] + (i / 9) as f32 * 18.0] } else { [INV[0] + (i - 27) as f32 * 18.0, INV[1] + 58.0] };
        let _ = host.set_screen_slot(ID, pos.len() + i, general.then_some(at));
    }
}

pub(crate) fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    csync(host);
    let tab = tab();
    place_slots(host, tab == 0);
    if tab == 0 {
        spr(d, GEN_TEX, o, [0.0, 0.0], [0.0, 0.0, W, 166.0]);
        // "Send" over the inputs and "Receive" over the outputs.
        let y = ITEM_INV[1] - 9.0 - 3.0;
        centred(d, o, &lang(host, "enderio.gui.trans.channel.send", "Send"), ITEM_INV[0] + 36.0, y);
        centred(d, o, &lang(host, "enderio.gui.trans.channel.receive", "Receive"), ITEM_INV[0] + 72.0 + SPACING + 36.0, y);
        let ((ms, mm), (ss_, sm)) = bars(data);
        power_bar(d, o, MAIN_BAR, ms as f64, mm as f64, data[D_CAP] != 0);
        power_bar(d, o, SEND_BAR, ss_ as f64, sm as f64, true);
        if data[D_CAP] == 0 {
            icon(d, o, CAP_AT, ui::ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
        }
        let stacks = data[T_BUF] != 0;
        button(d, o, BUF_BUTTON, stacks, mouse);
        icon(d, o, [BUF_BUTTON[0], BUF_BUTTON[1]], if stacks { ICON_ITEM_STACK } else { ICON_ITEM_SINGLE }, [16.0, 16.0], [16.0, 16.0]);
    } else {
        draw_channels(host, d, o, mouse, tab);
    }
    for i in 0..4 {
        draw_tab(d, o, i, i == tab);
    }
}

fn draw_channels(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2], tab: usize) {
    spr(d, CH_TEX, o, [0.0, 0.0], [0.0, 0.0, W, 166.0]);
    let ty = (tab - 1) as u8;
    let t = cui(|u| u.tabs[tab - 1].clone());
    // The text field, without its background (setEnableBackgroundDrawing(false)).
    let mut s = t.text.clone();
    if t.focus && (ui::ticks() / 6) % 2 == 0 {
        s.push('_');
    }
    text(d, &s, o[0] + FIELD[0], o[1] + FIELD[1], 0xFFE0_E0E0, true);
    // Private toggle and add.
    button(d, o, PRIVATE_BUTTON, t.private, mouse);
    icon(d, o, [PRIVATE_BUTTON[0], PRIVATE_BUTTON[1]], if t.private { ICON_LOCK_LOCKED } else { ICON_LOCK_UNLOCKED }, [16.0, 16.0], [16.0, 16.0]);
    if t.text.trim().is_empty() {
        frame(d, o, [ADD_BUTTON[0], ADD_BUTTON[1]], BUTTON_DISABLED);
    } else {
        button(d, o, ADD_BUTTON, false, mouse);
    }
    icon(d, o, [ADD_BUTTON[0], ADD_BUTTON[1]], ICON_PLUS, [16.0, 16.0], [16.0, 16.0]);
    for (r, ic) in [(DELETE_BUTTON, ICON_MINUS), (SEND_BUTTON, ICON_ARROWS), (RECV_BUTTON, ICON_ARROWS)] {
        button(d, o, r, false, mouse);
        icon(d, o, [r[0], r[1]], ic, [16.0, 16.0], [16.0, 16.0]);
    }
    let lists = lists_of(ty);
    for (i, r) in LISTS.iter().enumerate() {
        let sel = t.sel.as_ref().filter(|(l, _)| *l == i).and_then(|(_, w)| lists[i].iter().position(|x| x == w));
        draw_list(d, o, *r, &lists[i], sel, t.scroll[i]);
    }
    centred(d, o, &lang(host, "enderio.gui.trans.available", "Available"), 59.0, 36.0);
    centred(d, o, &lang(host, "enderio.gui.trans.send", "Send"), 199.0, 36.0);
    centred(d, o, &lang(host, "enderio.gui.trans.receive", "Receive"), 199.0, 92.0);
}

fn list_rows(d: &mut dyn DrawContext, abs: [f32; 4], items: &[WChan], sel: Option<usize>, scroll: f32) {
    d.fill(abs, 0xFF20_2020);
    let top = abs[1] + MARGIN - scroll.floor();
    let h = ROW - MARGIN;
    for (i, c) in items.iter().enumerate() {
        let y = top + i as f32 * ROW;
        if y > abs[1] + abs[3] || y + h < abs[1] {
            continue;
        }
        if sel == Some(i) {
            d.fill([abs[0], y - 2.0, abs[2], h + 4.0], 0xFF80_8080);
            d.fill([abs[0] + 1.0, y - 1.0, abs[2] - 2.0, h + 2.0], 0xFF00_0000);
        }
        d.text(&c.name, [abs[0] + MARGIN, y + MARGIN / 2.0], 0xFFFF_FFFF, true);
        if c.private {
            icon(d, [0.0, 0.0], [abs[0] + abs[2] - 18.0, y - 3.0], ICON_LOCK_LOCKED, [16.0, 16.0], [16.0, 15.0]);
        }
    }
}

fn overhang(n: usize, r: [f32; 4]) -> f32 {
    n as f32 * ROW - (r[3] - MARGIN)
}

fn clamp_scroll(n: usize, r: [f32; 4], s: f32) -> f32 {
    s.clamp(0.0, overhang(n, r).max(0.0))
}

/// GuiScrollableList.drawScreen (GuiChannelList.drawElement): the dark box, the selected row's frame, each name with
/// a lock on the private ones, the border and the scroll bar.
fn draw_list(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], items: &[WChan], sel: Option<usize>, scroll: f32) {
    let scroll = clamp_scroll(items.len(), r, scroll);
    let abs = [o[0] + r[0], o[1] + r[1], r[2], r[3]];
    if d.with_scissor(abs, &mut |d| list_rows(d, abs, items, sel, scroll)).is_err() {
        list_rows(d, abs, items, sel, scroll);
    }
    // The border: 2 pixels at the top, 1 at the bottom.
    d.fill([abs[0], abs[1], abs[2], MARGIN], 0xFF00_0000);
    d.fill([abs[0], abs[1] + abs[3] - MARGIN + 1.0, abs[2], MARGIN - 1.0], 0xFF00_0000);
    let over = overhang(items.len(), r);
    if over > 0.0 {
        let span = r[3];
        let content = items.len() as f32 * ROW;
        let clear = ((span * span / content) as i32).clamp(32, (span - 8.0) as i32) as f32;
        let y = (scroll as i32 as f32 * (span - clear) / over).floor() + abs[1];
        let x = abs[0] + abs[2] - 6.0;
        d.fill([x, abs[1], 6.0, span], 0xFF00_0000);
        d.fill([x, y, 6.0, clear], 0xFF4C_4C4C);
        d.fill([x, y, 5.0, clear - 1.0], 0xFFB2_B2B2);
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    let tab = tab();
    if tab == 0 {
        let ((ms, mm), (ss_, sm)) = bars(data);
        if inside(MAIN_BAR, at) {
            if data[D_CAP] == 0 {
                lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
                lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
                lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
            } else {
                lines.push(lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1));
                lines.push(format!("{} / {} µI", commas(ms), commas(mm)));
            }
        } else if inside(SEND_BAR, at) {
            lines.push(lang(host, "enderio.gui.trans.buffer.shared", "Send/Receive Buffer"));
            lines.push(lang(host, "enderio.gui.trans.buffer.shared.maxIo", "Max IO: %s").replacen("%s", &rft(i64::from(get2(data, T_INTAKE))), 1));
            lines.push(format!("{} / {} µI", commas(ss_), commas(sm)));
        } else if inside(BUF_BUTTON, at) {
            lines.push(if data[T_BUF] != 0 {
                lang(host, "enderio.gui.trans.buffer.item.stacks", "Accept item stacks")
            } else {
                lang(host, "enderio.gui.trans.buffer.item.single", "Limit to single items")
            });
        }
        return;
    }
    let private = cui(|u| u.tabs[tab - 1].private);
    if inside(ADD_BUTTON, at) {
        lines.push(lang(host, "enderio.gui.trans.addChannel", "Add Channel"));
    } else if inside(PRIVATE_BUTTON, at) {
        lines.push(if private {
            lang(host, "enderio.gui.trans.privateChannel", "Private Channel")
        } else {
            lang(host, "enderio.gui.trans.publicChannel", "Public Channel")
        });
    } else if inside(DELETE_BUTTON, at) {
        lines.push(lang(host, "enderio.gui.trans.deleteChannel", "Delete Channel"));
    }
}

fn click_sound(host: &dyn ClientHost) {
    let _ = host.play_local_sound(&SoundPlay::ui("minecraft:ui.button.click"), 0);
}

/// A click on the screen (screen-local): a menu button to send (the buffer toggle), or the client's own state (tabs,
/// lists, the text field) and asks for the server (`client_tick` sends them).
pub(crate) fn click(host: &dyn ClientHost, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    csync(host);
    if right {
        return None;
    }
    if let Some(t) = tab_hit(at) {
        if t != tab() {
            cui(|u| {
                u.tab = t;
                u.drag = None;
            });
            ui::hide_overlays();
            let _ = host.play_local_sound(&SoundPlay::ui("enderio:tab.switch"), 0);
        }
        return None;
    }
    let tab = tab();
    if tab == 0 {
        if inside(BUF_BUTTON, at) {
            click_sound(host);
            return Some(B_BUFFER + i32::from(data[T_BUF] == 0));
        }
        return None;
    }
    let i = tab - 1;
    let ty = i as u8;
    let lists = lists_of(ty);
    let t = cui(|u| u.tabs[i].clone());
    let selected = |l: usize| t.sel.as_ref().filter(|(x, _)| *x == l).map(|(_, w)| w.clone()).filter(|w| lists[l].contains(w));
    if inside(PRIVATE_BUTTON, at) {
        click_sound(host);
        cui(|u| u.tabs[i].private = !u.tabs[i].private);
    } else if inside(ADD_BUTTON, at) {
        if let Some(name) = clean_name(&t.text) {
            click_sound(host);
            let w = WChan { ty, private: t.private, name };
            cui(|u| {
                u.asks.push(Ask::Add(w.clone()));
                u.tabs[i].sel = Some((0, w));
                u.tabs[i].text.clear();
            });
        }
    } else if inside(DELETE_BUTTON, at) {
        click_sound(host);
        if let Some(w) = selected(0) {
            cui(|u| u.asks.push(Ask::Delete(w)));
        }
    } else if inside(SEND_BUTTON, at) || inside(RECV_BUTTON, at) {
        click_sound(host);
        let send = inside(SEND_BUTTON, at);
        let list = if send { 1 } else { 2 };
        // sendTogglePressed / receiveTogglePressed: the available selection added, else the list's own removed.
        let ask = match selected(0) {
            Some(w) if !lists[list].contains(&w) => Some(Ask::Toggle { send, add: true, chan: w }),
            _ => selected(list).map(|w| Ask::Toggle { send, add: false, chan: w }),
        };
        if let Some(a) = ask {
            cui(|u| u.asks.push(a));
        }
    } else if let Some(l) = (0..3).find(|l| inside(LISTS[*l], at)) {
        let r = LISTS[l];
        let n = lists[l].len();
        let scroll = clamp_scroll(n, r, t.scroll[l]);
        let bar_x = r[0] + r[2] - 6.0;
        if overhang(n, r) > 0.0 && at[0] >= bar_x {
            // The scroll bar: dragging it moves the list by the bar's ratio.
            let span = r[3];
            let clear = ((span * span / (n as f32 * ROW)) as i32).clamp(32, (span - 8.0) as i32) as f32;
            let mult = overhang(n, r).max(1.0) / (span - clear).max(1.0);
            cui(|u| u.drag = Some((l, -mult)));
        } else {
            let y = at[1] - r[1] + scroll - MARGIN;
            let idx = (y / ROW).floor();
            if y >= 0.0 && (idx as usize) < n {
                let w = lists[l][idx as usize].clone();
                cui(|u| u.tabs[i].sel = Some((l, w)));
            }
            cui(|u| u.drag = Some((l, 1.0)));
        }
    }
    // GuiTextField.mouseClicked: focused by a click inside it, unfocused by one outside.
    cui(|u| u.tabs[i].focus = inside(FIELD, at));
    None
}

fn ours(screen: &ScreenView<'_>) -> bool {
    screen.menu == Some(ID)
}

/// The wheel over a channel list: half a row a notch.
pub(crate) fn scrolled(screen: &ScreenView<'_>, at: [f32; 2], wheel: f64) -> bool {
    let tab = tab();
    if !ours(screen) || tab == 0 || wheel == 0.0 {
        return false;
    }
    let Some(l) = (0..3).find(|l| inside(LISTS[*l], at)) else { return false };
    let n = lists_of((tab - 1) as u8)[l].len();
    cui(|u| {
        let s = u.tabs[tab - 1].scroll[l] + if wheel > 0.0 { -6.0 } else { 6.0 };
        u.tabs[tab - 1].scroll[l] = clamp_scroll(n, LISTS[l], s);
    });
    true
}

pub(crate) fn dragged(screen: &ScreenView<'_>, delta: [f32; 2]) -> bool {
    let tab = tab();
    if !ours(screen) || tab == 0 {
        return false;
    }
    let Some((l, mult)) = cui(|u| u.drag) else { return false };
    let n = lists_of((tab - 1) as u8)[l].len();
    cui(|u| {
        let s = u.tabs[tab - 1].scroll[l] - delta[1] * mult;
        u.tabs[tab - 1].scroll[l] = clamp_scroll(n, LISTS[l], s);
    });
    true
}

pub(crate) fn released(screen: &ScreenView<'_>) -> bool {
    ours(screen) && cui(|u| u.drag.take()).is_some()
}

/// ChannelTab.keyTyped: every key goes to the text field (only Escape closes the screen); the general tab's keys are
/// the screen's own.
pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    let tab = tab();
    if !ours(screen) || tab == 0 || key == "key.keyboard.escape" {
        return false;
    }
    cui(|u| {
        let t = &mut u.tabs[tab - 1];
        if t.focus && (key == "key.keyboard.backspace" || key == "key.keyboard.delete") {
            t.text.pop();
        }
    });
    true
}

pub(crate) fn char_typed(screen: &ScreenView<'_>, c: char) -> bool {
    let tab = tab();
    if !ours(screen) || tab == 0 {
        return false;
    }
    cui(|u| {
        let t = &mut u.tabs[tab - 1];
        if t.focus && !c.is_control() && c != '§' && t.text.chars().count() < MAX_NAME {
            t.text.push(c);
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    struct T(u8, u32);
    impl Stackish for T {
        fn same(&self, o: &Self) -> bool {
            self.0 == o.0
        }
        fn n(&self) -> u32 {
            self.1
        }
        fn with_n(&self, n: u32) -> Self {
            T(self.0, n)
        }
        fn max(&self) -> u32 {
            64
        }
    }

    #[test]
    fn send_merges_into_the_first_equal_stack() {
        let mut outs = vec![None, Some(T(1, 60)), Some(T(1, 10)), None];
        let (keep, go) = send_into(&mut outs, 64, T(1, 10));
        // 4 fit in the first equal stack; the rest stays, and no empty slot is used (sendComplete).
        assert_eq!(outs, vec![None, Some(T(1, 64)), Some(T(1, 10)), None]);
        assert_eq!(keep, Some(T(1, 6)));
        assert!(go);
    }

    #[test]
    fn send_into_an_empty_slot_ends_the_send() {
        let mut outs = vec![Some(T(2, 5)), None, None];
        let (keep, go) = send_into(&mut outs, 64, T(1, 10));
        assert_eq!(outs, vec![Some(T(2, 5)), Some(T(1, 10)), None]);
        assert_eq!(keep, None);
        assert!(!go);
    }

    #[test]
    fn single_items_limit() {
        // With "Limit to single items" an empty slot takes one, and a full equal stack blocks the rest.
        let mut outs = vec![None, None];
        let (keep, go) = send_into(&mut outs, 1, T(1, 10));
        assert_eq!(outs, vec![Some(T(1, 1)), None]);
        assert_eq!(keep, Some(T(1, 9)));
        assert!(!go);
        let (keep, go) = send_into(&mut outs, 1, T(1, 9));
        assert_eq!(outs, vec![Some(T(1, 1)), None]);
        assert_eq!(keep, Some(T(1, 9)));
        assert!(go);
    }

    #[test]
    fn full_outputs_keep_everything() {
        let mut outs = vec![Some(T(2, 64)), Some(T(3, 64))];
        let (keep, go) = send_into(&mut outs, 64, T(1, 3));
        assert_eq!(keep, Some(T(1, 3)));
        assert!(go);
    }

    #[test]
    fn round_robin_order() {
        assert_eq!(rr_order(-1, 3), vec![0, 1, 2]);
        assert_eq!(rr_order(1, 3), vec![2, 0, 1]);
        assert_eq!(rr_order(5, 3), vec![0, 1, 2]);
        assert!(rr_order(-1, 0).is_empty());
    }

    #[test]
    fn energy_numbers() {
        // 10 % loss: 1000 offered as 900; 900 taken costs 1000.
        assert_eq!(with_loss(1000), 900);
        assert_eq!(plus_loss(900), 1000);
        assert_eq!(plus_loss(1), 1);
        // 100 µI a bucket, at least 1.
        assert_eq!(fluid_cost(1000), 100);
        assert_eq!(fluid_cost(5), 1);
        assert_eq!(fluid_cost(250), 25);
        // Basic capacitor: ratio 0.5 of 500,000: only above 250,000 is sent.
        assert_eq!(sendable(300_000, 500_000, 0.5), 50_000);
        assert_eq!(sendable(100_000, 500_000, 0.5), -150_000);
    }

    #[test]
    fn names() {
        assert_eq!(clean_name("  base  "), Some("base".to_owned()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(33)), None);
        assert_eq!(clean_name(&"x".repeat(32)), Some("x".repeat(32)));
        assert_eq!(clean_name("a\nb"), None);
        assert_eq!(clean_name("a§b"), None);
    }

    #[test]
    fn file_round_trip() {
        let v = vec![
            Channel { name: "Nether ore".into(), owner: 0, ty: ITEM },
            Channel { name: "mine".into(), owner: 0x1234_5678_9abc_def0_1122_3344_5566_7788, ty: POWER },
            Channel { name: "lava".into(), owner: 0, ty: FLUID },
        ];
        assert_eq!(decode_file(&encode_file(&v)), v);
        assert!(decode_file("9\t-\tx\nbad line\n1\tzz\ty\n").is_empty());
    }

    #[test]
    fn wire_round_trips() {
        let a = WChan { ty: FLUID, private: true, name: "Ünïcode lava".into() };
        let b = WChan { ty: POWER, private: false, name: "grid".into() };
        let bytes = encode_state([1, -64, 300_000], std::slice::from_ref(&a), std::slice::from_ref(&b), &[]);
        let (pos, lists) = decode_state(&bytes).expect("state");
        assert_eq!(pos, [1, -64, 300_000]);
        assert_eq!(lists, [vec![a.clone()], vec![b.clone()], vec![]]);
        for ask in [Ask::Add(a.clone()), Ask::Delete(b.clone()), Ask::Toggle { send: true, add: false, chan: a }] {
            assert_eq!(decode_ask(&encode_ask(&ask)), Some(ask));
        }
        // Junk is refused: a bad type, trailing bytes, a name the text field can't make.
        assert_eq!(decode_ask(&[0, 3, 0, 1, b'x']), None);
        assert_eq!(decode_ask(&[0, 1, 0, 1, b'x', 9]), None);
        assert_eq!(decode_ask(&[0, 1, 0, 2, b' ', b' ']), None);
    }

    #[test]
    fn channel_use() {
        let public = Channel { name: "a".into(), owner: 0, ty: ITEM };
        let private = Channel { name: "a".into(), owner: 7, ty: ITEM };
        assert!(public.usable_by(3));
        assert!(private.usable_by(7));
        assert!(!private.usable_by(3));
        assert_ne!(public, private);
    }
}
