//! Reservoirs (machines/machine/reservoir: TileReservoirBase, BlockReservoirBase, ReservoirTankWrapper,
//! ReservoirRenderer, ReservoirBlockRenderMapper): a 1,000 mB tank each. The water reservoir refills itself by
//! 500 mB every 10 ticks while it and its reservoir neighbours (two steps out) hold 2,000 mB, so a 2x2 pool is
//! infinite water; reservoirs leak down and level out side by side; the yeta wrench turns auto-eject on (500 mB
//! every 5 ticks into every neighbour that isn't a reservoir). The omni reservoir takes any fluid and never refills.
//!
//! One structure: the reservoirs of a kind that touch draw as one glass box (ConnectedBlockRenderMapper: only the
//! outer edges and corners of the frame, from the 26 neighbours, and the fluid merged with the neighbours'), drawn
//! by the block entity (the frame pieces are the content's standalone models); a click on any of them reaches the
//! pool through ReservoirTankWrapper.

use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

pub(crate) const RESERVOIR: &str = "enderio:reservoir";
pub(crate) const OMNI: &str = "enderio:omni_reservoir";
const WATER: &str = "minecraft:water";
const CAPACITY: i32 = 1000;
const WRENCH: &str = "enderio:yeta_wrench";

type Fields = mod_api::item::containers::ModBlockEntityFields;

pub(crate) struct Reservoir;
pub(crate) struct ReservoirItem;

fn is_reservoir(id: &str) -> bool {
    id == RESERVOIR || id == OMNI
}

// ---- The tank ({FluidName, Amount}, as SmartTank)

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tank {
    pub fluid: Option<String>,
    pub amount: i32,
}

impl Tank {
    fn read(n: &Compound) -> Tank {
        let Some(t) = gc(n, "tank") else { return Tank::default() };
        let amount = gi(t, "Amount", 0).clamp(0, CAPACITY);
        let fluid = gs(t, "FluidName").filter(|f| amount > 0 && !f.is_empty());
        Tank { amount: if fluid.is_some() { amount } else { 0 }, fluid }
    }
    fn nbt(&self) -> Compound {
        let mut c = Compound::new();
        ss(&mut c, "FluidName", self.fluid.as_deref().filter(|_| self.amount > 0).unwrap_or(""));
        si(&mut c, "Amount", if self.fluid.is_some() { self.amount } else { 0 });
        si(&mut c, "Capacity", CAPACITY);
        c
    }
    fn room(&self) -> i32 {
        CAPACITY - self.amount
    }
    /// canFillFluidType: the reservoir's own fluid (water), the omni one's any (one at a time).
    fn takes(&self, block: &str, f: &str) -> bool {
        (block == OMNI || f == WATER) && self.fluid.as_deref().is_none_or(|x| x == f)
    }
    fn fill(&mut self, block: &str, f: &str, n: i32) -> i32 {
        if !self.takes(block, f) || n <= 0 {
            return 0;
        }
        let k = n.min(self.room());
        if k > 0 {
            self.fluid = Some(f.to_owned());
            self.amount += k;
        }
        k
    }
    fn drain(&mut self, n: i32) -> i32 {
        let k = n.min(self.amount).max(0);
        self.amount -= k;
        if self.amount == 0 {
            self.fluid = None;
        }
        k
    }
}

fn block_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<String> {
    level.block(host, p).map(|b| b.id(host).unwrap_or_default().to_owned())
}

fn tank_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<Tank> {
    Some(Tank::read(&host.block_entity(level, p)?.data(host)?))
}

fn write_tank(host: &mut dyn ServerHost, level: LevelRef, p: Pos, t: &Tank) -> bool {
    let Some(be) = host.block_entity(level, p) else { return false };
    let mut c = Compound::new();
    sc(&mut c, "tank", t.nbt());
    let ok = matches!(be.merge_keep(host, c), Ok(true));
    crate::power::queue_sync(host.dimension(), p);
    ok
}

/// shouldDoWorkThisTick(interval, offset): the block entity's own phase.
fn work(e: &Fields, interval: i32, offset: i32) -> bool {
    (gi(&e.nbt, "hz_t", 0) + gi(&e.nbt, "hz_off", 0) + offset).rem_euclid(interval) == 0
}

/// allowExtracting: the omni reservoir always; the water one while it can refill.
fn allow_extracting(block: &str, e: &Compound) -> bool {
    block == OMNI || gi(e, "hz_canRefill", 0) != 0
}

/// hasEnoughLiquid: this reservoir and the reservoirs of its kind up to two steps away hold 2,000 mB together.
fn has_enough(host: &dyn Host, level: LevelRef, pos: Pos, block: &str, own: i32) -> bool {
    let mut seen = HashSet::from([pos]);
    let mut got = own;
    for d in 0..6 {
        let p1 = step(pos, d);
        if block_at(host, level, p1).as_deref() != Some(block) || !seen.insert(p1) {
            continue;
        }
        got += tank_at(host, level, p1).map_or(0, |t| t.amount);
        if got >= 2000 {
            return true;
        }
        for d2 in 0..6 {
            let p2 = step(p1, d2);
            if block_at(host, level, p2).as_deref() != Some(block) || !seen.insert(p2) {
                continue;
            }
            got += tank_at(host, level, p2).map_or(0, |t| t.amount);
            if got >= 2000 {
                return true;
            }
        }
    }
    false
}

/// doLeak into `other`: what fits of ours, if it is a reservoir of our kind.
fn leak(host: &mut dyn ServerHost, level: LevelRef, block: &str, tank: &mut Tank, other: Pos) -> bool {
    if block_at(&*host, level, other).as_deref() != Some(block) {
        return false;
    }
    let Some(mut t) = tank_at(&*host, level, other) else { return false };
    if let Some(f) = tank.fluid.clone()
        && t.room() > 0
        && t.takes(block, &f)
    {
        let n = t.fill(block, &f, tank.amount.min(t.room()));
        if n > 0 {
            tank.drain(n);
            write_tank(host, level, other, &t);
        }
    }
    true
}

fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(block) = block_at(&*host, level, pos).filter(|b| is_reservoir(b)) else { return };
    if let Some(stack) = st(|s| s.placing.remove(&(dim.clone(), pos))) {
        placed(&stack, e);
    }
    let t = gi(&e.nbt, "hz_t", 0).wrapping_add(1);
    si(&mut e.nbt, "hz_t", t);
    if !has(&e.nbt, "hz_off") {
        let off = level_random(host, level, |r| r.next_int_bound(20)).unwrap_or(0);
        si(&mut e.nbt, "hz_off", off);
    }
    let before = Tank::read(&e.nbt);
    let mut tank = before.clone();
    // doInfiniteSource (the water reservoir).
    if block == RESERVOIR {
        if work(e, 10, 0) {
            let can = gi(&e.nbt, "hz_canRefill", 0) != 0;
            if gi(&e.nbt, "hz_dirty", 0) != 0 || tank.amount < CAPACITY || !can {
                let ok = has_enough(&*host, level, pos, &block, tank.amount);
                si(&mut e.nbt, "hz_canRefill", i32::from(ok));
            }
        } else if gi(&e.nbt, "hz_canRefill", 0) != 0 && tank.amount < CAPACITY && work(e, 10, -1) && tank.fluid.is_some() {
            tank.amount = (tank.amount + 500).min(CAPACITY);
        }
    }
    if work(e, 15, 1) && tank.amount > 0 {
        // doLeak: down, and when down is one of ours, into the ones beside it too.
        let down = [pos[0], pos[1] - 1, pos[2]];
        if leak(host, level, &block, &mut tank, down) {
            for d in 2..6 {
                if tank.amount <= 0 {
                    break;
                }
                leak(host, level, &block, &mut tank, step(down, d));
            }
        }
        // doEqualize: half the difference with each neighbour beside, at most 25 mB.
        for d in 2..6 {
            if tank.amount <= 0 {
                break;
            }
            let p = step(pos, d);
            if block_at(&*host, level, p).as_deref() != Some(block.as_str()) {
                continue;
            }
            let Some(mut o) = tank_at(&*host, level, p) else { continue };
            let to_move = (tank.amount - o.amount) / 2;
            if to_move > 0
                && let Some(f) = tank.fluid.clone()
            {
                let n = o.fill(&block, &f, to_move.min(25));
                if n > 0 {
                    tank.drain(n);
                    write_tank(host, level, p, &o);
                }
            }
        }
    }
    let mut dirty = gi(&e.nbt, "hz_dirty", 0) != 0 || tank != before;
    if work(e, 5, 0) {
        // doPush: auto-eject into each neighbour that isn't one of ours, 100 mB per tick of work.
        if gi(&e.nbt, "autoEject", 0) != 0 && allow_extracting(&block, &e.nbt) {
            for d in 0..6 {
                let Some(f) = tank.fluid.clone() else { break };
                let p = step(pos, d);
                if block_at(&*host, level, p).as_deref() == Some(block.as_str()) {
                    continue;
                }
                let Some(cap) = level.capability(host, &FLUIDS, p, Some(FACES[opposite(d)])) else { continue };
                let Some(k) = host.fluid_key(&f) else { continue };
                let res = FluidResource::of(&FluidStack::new(k, 1));
                let want = tank.amount.min(500) as u32;
                let n = host.transaction(|h, tx| Ok::<u32, ()>(cap.insert(h, tx, &res, want).unwrap_or(0).min(want))).unwrap_or(0);
                if n > 0 {
                    tank.drain(n as i32);
                    dirty = true;
                }
            }
        }
        if dirty {
            crate::power::queue_sync(&dim, pos);
            dirty = false;
        }
    }
    si(&mut e.nbt, "hz_dirty", i32::from(dirty));
    if tank != before {
        sc(&mut e.nbt, "tank", tank.nbt());
    }
}

// ---- FLUIDS (SmartTankFluidHandler: fill from every side, drain while extracting is allowed)

pub(crate) struct ReservoirFluids(pub BlockSide);

impl ReservoirFluids {
    fn read(&self, host: &dyn Host) -> Option<(String, Compound)> {
        let block = block_at(host, self.0.level, self.0.pos).filter(|b| is_reservoir(b))?;
        Some((block, host.block_entity(self.0.level, self.0.pos)?.data(host)?))
    }
}

impl ResourceHandler<FluidResource> for ReservoirFluids {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        usize::from(self.read(&*host).is_some())
    }

    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let (_, n) = self.read(&*host)?;
        let t = Tank::read(&n);
        let k = host.fluid_key(t.fluid.as_deref()?)?;
        Some(FluidResource::of(&FluidStack::new(k, t.amount.max(1) as u32)))
    }

    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.read(&*host).map_or(0, |(_, n)| Tank::read(&n).amount.max(0) as u32)
    }

    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&FluidResource>) -> u32 {
        CAPACITY as u32
    }

    fn insert_at(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((block, n)) = self.read(&*host) else { return Ok(0) };
        let Some(f) = resource.to_stack(1).key().and_then(|k| k.id(&*host).map(str::to_owned)) else { return Ok(0) };
        if resource.to_stack(1).has_components() {
            return Ok(0);
        }
        let mut t = Tank::read(&n);
        let k = t.fill(&block, &f, amount.min(CAPACITY as u32) as i32);
        if k > 0 && write_tank(host, self.0.level, self.0.pos, &t) { Ok(k as u32) } else { Ok(0) }
    }

    fn extract_at(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((block, n)) = self.read(&*host) else { return Ok(0) };
        if !allow_extracting(&block, &n) {
            return Ok(0);
        }
        let Some(f) = resource.to_stack(1).key().and_then(|k| k.id(&*host).map(str::to_owned)) else { return Ok(0) };
        let mut t = Tank::read(&n);
        if t.fluid.as_deref() != Some(f.as_str()) {
            return Ok(0);
        }
        let k = t.drain(amount.min(CAPACITY as u32) as i32);
        if k > 0 && write_tank(host, self.0.level, self.0.pos, &t) { Ok(k as u32) } else { Ok(0) }
    }
}

// ---- Clicks (BlockReservoirBase.onBlockActivated)

fn click(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let player = host.player(click.player)?;
    let level = player.entity().level(&*host)?;
    let pos = click.pos;
    let block = block_at(&*host, level, pos).filter(|b| is_reservoir(b))?;
    let wrench = click.stack.is_some_and(|s| sid(s) == WRENCH);
    if sneaking(&*host, player) {
        // ToolUtil.breakBlockWithTool: the wrench takes it, with its drop.
        if wrench {
            let _ = level.destroy_block(host, pos, true, None, Some(player.entity()), false);
            return Some(InteractionResult::Success);
        }
        return None;
    }
    let be = host.block_entity(level, pos)?;
    let n = be.data(&*host)?;
    if wrench {
        let mut c = Compound::new();
        si(&mut c, "autoEject", i32::from(gi(&n, "autoEject", 0) == 0));
        let _ = be.merge_keep(host, c);
        crate::power::queue_sync(host.dimension(), pos);
        return Some(InteractionResult::Success);
    }
    let held = click.stack.cloned()?;
    let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
    let creative = player.is_creative(&*host).unwrap_or(false);
    let mut tank = Tank::read(&n);
    let content = crate::machines2::place_fluid(host, &place);
    let empty_bucket = sid(&held) == "minecraft:bucket";
    if content.is_none() && !empty_bucket {
        return None;
    }
    if let Some((Some(f), a, _)) = content.clone().filter(|(_, a, _)| *a > 0)
        && tank.takes(&block, &f)
    {
        // Into this one, with a bucket's room.
        if tank.room() >= 1000 {
            let n = if creative { a.min(tank.room()) } else { crate::machines2::place_drain(host, &place, tank.room()).map_or(0, |(_, n)| n) };
            if n > 0 {
                tank.fill(&block, &f, n);
                write_tank(host, level, pos, &tank);
                return Some(InteractionResult::Success);
            }
        }
        // ReservoirTankWrapper: this one and the reservoirs beside it share the bucket; the water reservoir takes a
        // whole bucket even when less fits (the rest is voided).
        if tank.room() > 0 {
            let mut parts: Vec<(Pos, Tank)> = vec![(pos, tank.clone())];
            for d in 0..6 {
                let p = step(pos, d);
                if block_at(&*host, level, p).is_some_and(|b| is_reservoir(&b))
                    && let Some(t) = tank_at(&*host, level, p)
                    && t.room() > 0
                    && t.takes(block_at(&*host, level, p).as_deref().unwrap_or(""), &f)
                {
                    parts.push((p, t));
                }
            }
            let mut free: i32 = parts.iter().map(|(_, t)| t.room()).sum();
            if block == RESERVOIR && free < 1000 {
                free = 1000;
            }
            let n = if creative { a.min(free) } else { crate::machines2::place_drain(host, &place, free).map_or(0, |(_, n)| n) };
            if n > 0 {
                let mut left = n;
                for (p, mut t) in parts {
                    if left <= 0 {
                        break;
                    }
                    let kind = block_at(&*host, level, p).unwrap_or_default();
                    let k = t.fill(&kind, &f, left);
                    left -= k;
                    if k > 0 {
                        write_tank(host, level, p, &t);
                    }
                }
                return Some(InteractionResult::Success);
            }
        }
    }
    // fillPlayerHandItemFromInternalTank.
    let (Some(f), amount) = (tank.fluid.clone(), tank.amount) else { return None };
    if amount <= 0 {
        return None;
    }
    let n = if empty_bucket && (creative || f.starts_with("enderio:")) {
        let (n, full) = crate::machines2::item_fill(host, &held, &f, amount)?;
        if !creative {
            let full = full?;
            let ok = host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(&full), 1) == Ok(1) { Ok(()) } else { Err(()) }).is_ok();
            if !ok {
                return None;
            }
        }
        n
    } else {
        let n = crate::machines2::place_fill(host, &place, &f, amount);
        if n <= 0 {
            return None;
        }
        n
    };
    tank.drain(n);
    write_tank(host, level, pos, &tank);
    Some(InteractionResult::Success)
}

// ---- The omni reservoir's item keeps its fluid (its @Store fields ride on the item); the water one drops plain

#[derive(Default)]
struct State {
    /// Omni reservoirs leaving: their tank and auto-eject, by position, for `block_drops`.
    leaving: HashMap<Pos, Compound>,
    placing_item: HashMap<u128, ItemStack>,
    placing: HashMap<(String, Pos), ItemStack>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

pub(crate) fn block_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    if level.state_block(event.state) != Some(OMNI) {
        return;
    }
    let Some(kept) = st(|s| s.leaving.remove(&pa(event.pos))) else { return };
    let Some(key) = item_key(OMNI) else { return };
    for i in 0..event.drops.len() {
        let Some(mut d) = event.drops.get(i).filter(|d| d.stack().is_some_and(|s| s.item() == key)).and_then(|d| d.to_item_drop()) else { continue };
        let mut c = custom_data(&d.stack).unwrap_or_default();
        for (k, v) in kept.iter() {
            c.insert(k.clone(), v.clone());
        }
        set_custom_data(&mut d.stack, c);
        let _ = event.drops.replace(i, d);
        return;
    }
}

pub(crate) fn entity_place(host: &mut dyn ServerHost, event: &EntityPlaceEvent) {
    let Some(state) = host.block_state_string(event.state) else { return };
    if !state.starts_with(OMNI) {
        return;
    }
    let Some(p) = event.placer.and_then(|e| e.uuid(host)) else { return };
    let dim = host.dimension().to_owned();
    st(|s| {
        if let Some(stack) = s.placing_item.remove(&p) {
            s.placing.insert((dim, pa(event.pos)), stack);
        }
    });
}

fn placed(stack: &ItemStack, e: &mut Fields) {
    let Some(c) = custom_data(stack) else { return };
    for k in ["tank", "autoEject"] {
        if let Some(v) = c.get(&js(k)) {
            e.nbt.insert(js(k), v.clone());
        }
    }
}

// ---- Drawing (ReservoirRenderer, ReservoirBlockRenderMapper)

const PIECES: [&str; 5] = [
    "enderio:block/reservoir_3",  // merging_block_2px_north_west_up
    "enderio:block/reservoir_7",  // merging_block_2px_north_west_down
    "enderio:block/reservoir_11", // merging_block_2px_north_west
    "enderio:block/reservoir_15", // merging_block_2px_north_up
    "enderio:block/reservoir_19", // merging_block_2px_north_down
];

static MODELS: Mutex<Option<HashMap<&'static str, ModelRef>>> = Mutex::new(None);

pub(crate) fn standalone_models(event: &mut StandaloneModelsEvent<'_>) {
    for id in PIECES {
        event.register_model(id.to_owned());
    }
}

pub(crate) fn resolve_models(host: &mut dyn ClientHost) {
    let assets = host.render_assets();
    let table: HashMap<&'static str, ModelRef> =
        PIECES.iter().filter_map(|id| Some((*id, assets.model(&Identifier::parse(id).ok()?).ok()?))).collect();
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = Some(table);
}

/// The horizontal facings in NNList.FACING_HORIZONTAL order with their blockstate y turn: north, south, west, east.
const HORIZONTAL: [(usize, f32); 4] = [(2, 0.0), (3, 180.0), (4, 270.0), (5, 90.0)];

/// EnumFacing.rotateY (clockwise from above): north east, east south, south west, west north.
fn right_of(f: usize) -> usize {
    match f {
        2 => 5,
        5 => 3,
        3 => 4,
        _ => 2,
    }
}

fn y_of(f: usize) -> f32 {
    HORIZONTAL.iter().find(|(d, _)| *d == f).map_or(0.0, |(_, a)| *a)
}

fn off(p: [i32; 3], d: usize) -> [i32; 3] {
    step(p, d)
}

/// ConnectedBlockRenderMapper.mapBlockRender: which frame pieces a reservoir draws, as (piece, y turn), from whether
/// each of the 26 blocks around (relative position) is one of its kind.
pub(crate) fn frame_pieces(same: impl Fn([i32; 3]) -> bool) -> Vec<(usize, f32)> {
    let o = [0, 0, 0];
    let up = off(o, 1);
    let down = off(o, 0);
    let has2 = |a: bool, b: bool| !a && !b;
    let has3 = |base: bool, a: bool, b: bool| base && !a && !b;
    let mut out = Vec::new();
    let (block_up, block_down) = (same(up), same(down));
    for (f, _) in HORIZONTAL {
        let r = right_of(f);
        let facing = same(off(o, f));
        let right = same(off(o, r));
        let up_facing = same(off(up, f));
        let up_right = same(off(up, r));
        let right_facing = same(off(off(o, f), r));
        let down_facing = same(off(down, f));
        let down_right = same(off(down, r));
        let up_right_facing = same(off(off(up, r), f));
        let down_right_facing = same(off(off(down, r), f));
        let upper_edge = has2(block_up, facing);
        let lower_edge = has2(block_down, facing);
        let right_edge = has2(right, facing);
        let a = y_of(f);
        let b = (a + 90.0) % 360.0;
        if upper_edge {
            out.push((3, a));
        }
        if lower_edge {
            out.push((4, a));
        }
        if right_edge {
            out.push((2, b));
        }
        let upper_around = has2(block_up, right);
        let lower_around = has2(block_down, right);
        let right_above = has3(block_up, up_right, up_facing);
        let right_below = has3(block_down, down_right, down_facing);
        let top_facing_right = has3(right, up_right, right_facing);
        let bottom_facing_right = has3(right, down_right, right_facing);
        let facing_top_right = has3(facing, right_facing, up_facing);
        let facing_bottom_right = has3(facing, right_facing, down_facing);
        let ct_a = has3(up_facing, facing, up_right_facing) && has3(right_facing, facing, up_right_facing);
        let ct_b = has3(up_right, right, up_right_facing) && has3(right_facing, right, up_right_facing);
        let ct_c = has3(up_facing, block_up, up_right_facing) && has3(up_right, block_up, up_right_facing);
        let cb_a = has3(down_facing, facing, down_right_facing) && has3(right_facing, facing, down_right_facing);
        let cb_b = has3(down_right, right, down_right_facing) && has3(right_facing, right, down_right_facing);
        let cb_c = has3(down_facing, block_down, down_right_facing) && has3(down_right, block_down, down_right_facing);
        if upper_edge || right_edge || upper_around || right_above || top_facing_right || facing_top_right || ct_a || ct_b || ct_c {
            out.push((0, b));
        }
        if lower_edge || right_edge || lower_around || right_below || bottom_facing_right || facing_bottom_right || cb_a || cb_b || cb_c {
            out.push((1, b));
        }
    }
    out
}

/// A face of `bx` (`[x0, y0, z0, x1, y1, z1]`) in a model face's corner order (top left, bottom left, bottom right,
/// top right, seen from outside).
pub(crate) fn face_corners(bx: [f32; 6], face: usize) -> [[f32; 3]; 4] {
    let [x0, y0, z0, x1, y1, z1] = bx;
    match face {
        0 => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
        1 => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        2 => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        3 => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
        4 => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        _ => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
    }
}

pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let block = event.block.to_owned();
    if !is_reservoir(&block) {
        return;
    }
    let pos = event.pos;
    let Some(level) = host.level(host.dimension()) else { return };
    let same = |rel: [i32; 3]| block_at(host, level, [pos[0] + rel[0], pos[1] + rel[1], pos[2] + rel[2]]).as_deref() == Some(block.as_str());
    let pieces = frame_pieces(same);
    let models = MODELS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    let d = &mut *event.draw;
    for (i, deg) in pieces {
        let Some(m) = models.get(PIECES[i]).copied() else { continue };
        d.push();
        d.rotate_about([0.0, 1.0, 0.0], -deg, [0.5, 0.5, 0.5]);
        let _ = d.terrain_model(m, TerrainModelOptions::default().with_material(TerrainMaterial::Cutout));
        d.pop();
    }
    let nbt = event.entity.nbt().clone();
    // The auto-eject overlay (IOMode RESERVOIR) on each face that isn't against one of ours.
    if gi(&nbt, "autoEject", 0) != 0 {
        for f in 0..6 {
            if !same(step([0, 0, 0], f)) {
                let e = 0.001;
                let bx = [-e, -e, -e, 1.0 + e, 1.0 + e, 1.0 + e];
                let _ = d.quad("enderio:block/overlays/reservoir", face_corners(bx, f), [0.0, 0.0, 16.0, 16.0], 0xFF_FFFF);
            }
        }
    }
    // The fluid, merged with the neighbours of the same fluid (computeGeometry / mkFace's bounds).
    let t = Tank::read(&nbt);
    let Some(fluid) = t.fluid.clone().filter(|_| t.amount > 0) else { return };
    let Some(key) = host.fluid_key(&fluid) else { return };
    let merged = |rel: [i32; 3]| {
        same(rel)
            && host
                .block_entity(level, [pos[0] + rel[0], pos[1] + rel[1], pos[2] + rel[2]])
                .and_then(|b| b.data(host))
                .is_some_and(|n| Tank::read(&n).fluid.as_deref() == Some(fluid.as_str()))
    };
    let full = t.amount as f32 / CAPACITY as f32;
    let lo = |d: usize| if merged(step([0, 0, 0], d)) { 0.0 } else { 0.001 };
    let x0 = lo(4);
    let x1 = 1.0 - lo(5);
    let z0 = lo(2);
    let z1 = 1.0 - lo(3);
    let below = merged([0, -1, 0]);
    let y0 = if below { 0.0 } else { 0.001 };
    let top = if merged([0, 1, 0]) && full >= 1.0 { 1.0 } else { 0.999 };
    let y1 = (top * full).max(y0 + 0.001);
    d.fluid_box(&FluidStack::new(key, t.amount as u32), [x0, y0, z0, x1, y1, z1], FluidBoxOptions::new(!below, 0.0));
}

// ---- Parts

pub(crate) fn register(r: &mut dyn Registrar) {
    let ids = [RESERVOIR, OMNI];
    let ty = r.block_entity_type("reservoir").blocks(&ids).build();
    r.block_entity_part(&ty, Reservoir).expect("enderio:reservoir is a native block entity type");
    r.block_entity_capability_before_game(&FLUIDS, &ty, |_, at, _, _, offer| {
        offer.offer(|| Box::new(ReservoirFluids(at)) as Box<dyn ResourceHandler<FluidResource>>);
    });
    let k = r.item_key(OMNI);
    r.item_part(k, ReservoirItem);
}

#[mod_api::sunrise_part]
impl BlockPart for Reservoir {
    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        click(host, event.click)
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Reservoir {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, tick);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::new();
        for k in ["tank", "autoEject"] {
            if let Some(v) = event.entity.nbt().get(&js(k)) {
                out.insert(js(k), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        submit(host, event);
    }

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        if level.state_block(event.state) != Some(OMNI) {
            return;
        }
        let mut kept = Compound::new();
        for k in ["tank", "autoEject"] {
            if let Some(v) = event.entity.nbt().get(&js(k)) {
                kept.insert(js(k), v.clone());
            }
        }
        if Tank::read(&kept).amount > 0 || gi(&kept, "autoEject", 0) != 0 {
            st(|s| s.leaving.insert(pa(event.pos), kept));
        }
    }
}

#[mod_api::sunrise_part]
impl ItemPart for ReservoirItem {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        server_use_on(host, |_| {
            let (stack, player) = (event.stack.clone(), event.player);
            st(|s| s.placing_item.insert(player, stack));
            Flow::Continue
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(set: &[[i32; 3]]) -> usize {
        frame_pieces(|r| r == [0, 0, 0] || set.contains(&r)).len()
    }

    #[test]
    fn a_lone_reservoir_has_its_whole_frame() {
        // 12 edges and 8 corners: each facing draws an upper, lower and side edge and two corners.
        assert_eq!(count(&[]), 20);
    }

    #[test]
    fn a_2x2_pool_shows_only_its_outer_frame() {
        // In a 2x2 floor, each block keeps its outer edges: the inner edges between them are gone.
        let pool = [[1, 0, 0], [0, 0, 1], [1, 0, 1]];
        let n = count(&pool);
        assert!(n < 20, "{n}");
        // The edge towards a neighbour (east, the upper one) is merged away.
        let pieces = frame_pieces(|r| r == [0, 0, 0] || pool.contains(&r));
        assert!(!pieces.contains(&(3, 90.0)), "{pieces:?}");
        assert!(pieces.contains(&(3, 0.0)), "{pieces:?}");
    }

    #[test]
    fn tank_rules() {
        let mut t = Tank::default();
        assert_eq!(t.fill(RESERVOIR, "minecraft:lava", 1000), 0);
        assert_eq!(t.fill(RESERVOIR, WATER, 1500), 1000);
        assert_eq!(t.drain(300), 300);
        let mut o = Tank::default();
        assert_eq!(o.fill(OMNI, "minecraft:lava", 400), 400);
        assert_eq!(o.fill(OMNI, WATER, 100), 0);
    }
}
