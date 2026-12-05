//! The Niard (machines/machine/niard: TileNiard, EngineNiard, RadiusIterator, GuiNiard, ContainerNiard,
//! NiardFluidRenderer): a fluid placer on the machine framework (`machine.rs`: capacitor, energy, side IO, redstone
//! modes, the item keeping its data). Its 2,000 mB input tank is a `machines2` tank (`inputTank`: FLUIDS, side IO
//! pulls of 100 mB, bucket clicks), filled only, never drained from outside.
//!
//! What it does, as TileNiard.processTasks: with a capacitor and its redstone condition met, every 20 ticks a full
//! container in the input slot is drained into the tank (the empty one goes to the output slot); every tick it uses
//! its `use` energy; every `delay` ticks (capacitor) with at least `work` energy it places one bucket of its fluid in
//! the world: EngineNiard walks the radius (RadiusIterator, the capacitor's `range`) and fills the first column under
//! (or, for a fluid lighter than air, above) a position that has room: a source at the far end, falling fluid on the
//! way. XP juice comes out as experience orbs instead. Nothing found: it sleeps 200 ticks.
//!
//! 26.3 rules instead of 1.12's: a fluid "can be placed in the world" when it has a world form
//! (`FluidDefinition::World`); the source goes in through `LevelRef::place_fluid` (FluidUtil.tryPlaceFluid: it
//! breaks a replaceable block with its drops and hisses water away where water evaporates, the Nether); the falling
//! blocks are the source block's state with `level=8`; "non-solid" (Material.isSolid) is a block with no collision
//! box; the flow direction is the fluid type's density (`FluidTypeProperties::density`, Forge's getDensity).

use crate::machine::*;
use crate::machines2::{self, Tank, gui_tank as gui_tank_rect};
use crate::recipes::Caches;
use crate::ui::{button, icon, inside, spr};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const ID: &str = "enderio:niard";
/// TileNiard.inputTank: SmartTank(2000).
pub(crate) const TANK: i32 = 2000;
/// TileNiard.IO_MB_TICK.
pub(crate) const IO_MB_TICK: i32 = 100;
const ONE_BLOCK: i32 = 1000;
const XP: &str = "enderio:xp_juice";
/// XpUtil.RATIO.
const XP_RATIO: i32 = 20;

pub(crate) fn ours(m: &Mach) -> bool {
    m.kind == Kind::Niard
}

// ---- The radius (RadiusIterator)

/// RadiusIterator.size: the centre and 8 i positions on each ring i.
pub(crate) fn ring_size(radius: i32) -> i32 {
    let r = radius.max(0);
    1 + 4 * r * (r + 1)
}

/// RadiusIterator's `idx`-th position around `(x, z)`: the centre, then ring by ring (i = 1..radius), for j in -i..i
/// the four positions (x - i, z + j), (x + i, z - j), (x + j, z + i), (x - j, z - i).
pub(crate) fn ring_at(c: Pos, radius: i32, idx: i32) -> Pos {
    if idx <= 0 || radius <= 0 {
        return c;
    }
    let mut n = idx - 1;
    let mut i = 1;
    while i <= radius && n >= 8 * i {
        n -= 8 * i;
        i += 1;
    }
    let j = -i + n / 4;
    match n % 4 {
        0 => [c[0] - i, c[1], c[2] + j],
        1 => [c[0] + i, c[1], c[2] - j],
        2 => [c[0] + j, c[1], c[2] + i],
        _ => [c[0] - j, c[1], c[2] - i],
    }
}

/// RadiusIterator.next: the position after the kept index (cycling), and the new index.
fn next_pos(e: &mut Fields, pos: Pos, radius: i32) -> Pos {
    // A new radius starts a new iterator (EngineNiard: `radius != owner.getRange()`).
    if gi(&e.nbt, "hz_nr", -1) != radius {
        si(&mut e.nbt, "hz_nr", radius);
        si(&mut e.nbt, "hz_ni", -1);
    }
    let size = ring_size(radius);
    let mut idx = gi(&e.nbt, "hz_ni", -1) + 1;
    if idx >= size {
        idx = 0;
    }
    si(&mut e.nbt, "hz_ni", idx);
    ring_at(pos, radius, idx)
}

/// EntityXPOrb.getXPSplit (1.12).
pub(crate) fn xp_split(v: i32) -> i32 {
    for s in [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3] {
        if v >= s {
            return s;
        }
    }
    1
}

/// getFilledLevel: 16ths of the tank, at least 1 with any fluid (the comparator's output).
pub(crate) fn filled_level(amount: i32, capacity: i32) -> i32 {
    if capacity <= 0 || amount <= 0 {
        return 0;
    }
    ((16.0 * amount as f32 / capacity as f32).floor() as i32).max(1)
}

// ---- Numbers from the capacitor

fn key_int(c: &Caches, e: &Fields, m: &Mach, short: &str) -> i32 {
    c.int(&m.key(short), &cap_data(e, m))
}

/// getRange: NIARD_RANGE.
pub(crate) fn range(c: &Caches, e: &Fields, m: &Mach) -> i32 {
    key_int(c, e, m, "range").max(0)
}

fn tank(e: &Fields, m: &Mach) -> Tank {
    machines2::tanks(e, m).into_iter().next().unwrap_or(Tank { fluid: None, amount: 0, capacity: TANK })
}

fn set_tank(e: &mut Fields, m: &Mach, t: &Tank) {
    machines2::set_tank(e, m, 0, t);
}

/// isValidFluid: a fluid with a world form, or XP juice.
pub(crate) fn valid_fluid(host: &dyn Host, f: &str) -> bool {
    f == XP || host.fluid_key(f).is_some_and(|k| matches!(host.fluid_states().definition(k), Some(FluidDefinition::World { .. })))
}

// ---- Slots

/// isMachineItemValidForSlot: a filled fluid container in the input (FluidUtil.getFluidTypeFromItem); the output
/// takes nothing.
pub(crate) fn valid_for_slot(slot: usize, stack: &ItemStack) -> bool {
    slot == 0 && machines2::looks_full(stack)
}

pub(crate) fn slot_rule(slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    (valid_for_slot(slot, stack), None)
}

// ---- The tick (TileNiard.processTasks)

pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    // `getEnergy().hasCapacitor() && canTick(redstoneCheck)`: no capacitor, nothing at all.
    if !raw_cap(e, m).none && can_tick(host, c, e, m, passed) {
        do_tick(host, c, level, pos, e, m);
    }
    comparator(host, level, pos, e, m);
}

fn can_tick(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, m: &Mach, passed: bool) -> bool {
    if !passed {
        return false;
    }
    let t = tank(e, m);
    if t.amount < t.capacity && e.items.first().is_some_and(Option::is_some) && work(e, 20) {
        drain_container(host, e, m);
    }
    // The sleep isn't saved: 20 after loading, as a new TileNiard.
    let mut sleep = gi(&e.nbt, "hz_sleep", 20);
    if sleep > 0 {
        sleep -= 1;
        si(&mut e.nbt, "hz_sleep", sleep);
    }
    // getEnergy().useEnergy(): the per-tick use, only when that much is stored; the rest is not asked without it.
    let use_ = power_use(c, e, m);
    let max = max_energy(c, e, m);
    if energy(e) < use_ {
        return false;
    }
    set_energy(e, energy(e) - use_, max);
    sleep == 0 && tank(e, m).amount > 0 && energy(e) >= key_int(c, e, m, "work")
}

/// drainFullContainer: the input's container into the tank, its empty form to the output slot. Java queues the empty
/// container when the output is full; here the container waits in the input until it fits (no fluid is lost or made).
fn drain_container(host: &mut dyn ServerHost, e: &mut Fields, m: &Mach) {
    let Some(st) = e.items[0].clone() else { return };
    let mut t = tank(e, m);
    let Some((Some(f), a, _)) = machines2::item_fluid(host, &st) else { return };
    if a <= 0 || !t.takes(&f) || !valid_fluid(&*host, &f) {
        return;
    }
    if let Some((g, n, rest)) = machines2::item_drain(host, &st, t.room()).filter(|(g, _, _)| *g == f)
        && rest.as_ref().is_none_or(|r| machines2::fits(&*host, &e.items[1], r))
    {
        t.fill(&g, n, true);
        shrink(&mut e.items[0], 1);
        if let Some(r) = rest {
            machines2::put_out(e, 1, r);
        }
        set_tank(e, m, &t);
    }
}

fn do_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let delay = key_int(c, e, m, "delay").max(1);
    if !work(e, delay) {
        return;
    }
    let mut t = tank(e, m);
    let Some(f) = t.fluid.clone() else { return };
    let max = max_energy(c, e, m);
    let work_cost = key_int(c, e, m, "work");
    if f == XP {
        work_xp(host, c, level, pos, e, m);
    } else if t.amount >= ONE_BLOCK && place_one(host, c, level, pos, e, m, &f) {
        t.remove(ONE_BLOCK);
        set_tank(e, m, &t);
        // useEnergy(NIARD_POWER_WORK): taken only when that much is there (canTick checked it).
        if energy(e) >= work_cost {
            set_energy(e, energy(e) - work_cost, max);
        }
    } else {
        si(&mut e.nbt, "hz_sleep", 200);
    }
}

// ---- EngineNiard: fluids

struct Fluid {
    key: FluidKey,
    source: BlockState,
    block: String,
    down: bool,
}

/// EngineNiard.setFluid: the fluid's world form (its source block) and its flow direction; none for a fluid without one.
fn fluid_of(host: &dyn Host, f: &str) -> Option<Fluid> {
    let key = host.fluid_key(f)?;
    let states = host.fluid_states();
    // The world form's default state is its source (FluidState.createLegacyBlock of it: the source block).
    let Some(FluidDefinition::World { default, .. }) = states.definition(key) else { return None };
    let source = states.legacy_block(default)?;
    let text = host.block_state_string(source)?;
    let block = text.split('[').next().unwrap_or_default().to_owned();
    // Fluid.getDensity() > 0: down, else up.
    let down = states.type_properties(key).is_none_or(|p| p.density > 0);
    Some(Fluid { key, source, block, down })
}

fn vertical(p: Pos, down: bool) -> Pos {
    [p[0], p[1] + if down { -1 } else { 1 }, p[2]]
}

/// isInWorld: inside the build height and loaded.
fn in_world(host: &dyn Host, level: LevelRef, p: Pos) -> bool {
    level.in_world_bounds(host, p) == Some(true) && level.is_loaded(host, p)
}

/// canPlace: air, or not a liquid and non-solid or replaceable.
fn can_place(host: &dyn Host, level: LevelRef, p: Pos) -> bool {
    let Some(s) = level.block_state(host, p) else { return false };
    let states = host.block_states();
    if states.is_air(s) == Some(true) {
        return true;
    }
    if level.fluid_state(host, p).is_some_and(|f| !f.is_empty()) {
        return false;
    }
    let non_solid = matches!(states.collision(s), Some(StateCollision::Fixed(b)) if b.is_empty());
    non_solid || states.replaceable(s) == Some(true)
}

/// isSameLiquid: the fluid's own block there.
fn same_liquid(host: &dyn Host, level: LevelRef, p: Pos, f: &Fluid) -> bool {
    level.block(host, p).and_then(|b| b.id(host)).is_some_and(|id| id == f.block)
}

/// isFlowingBlock: not a source.
fn is_flowing(host: &dyn Host, level: LevelRef, p: Pos) -> bool {
    level.fluid_state(host, p).is_some_and(|s| !s.source)
}

/// The falling state: the source block's state with level 8 (BlockLiquid.LEVEL 8, the vanilla type).
fn falling_state(host: &dyn Host, f: &Fluid) -> Option<BlockState> {
    let text = host.block_state_string(f.source)?;
    if !text.contains("level=") {
        return None;
    }
    let (id, props) = text.split_once('[')?;
    let props: Vec<String> = props
        .trim_end_matches(']')
        .split(',')
        .map(|kv| if kv.starts_with("level=") { "level=8".to_owned() } else { kv.to_owned() })
        .collect();
    host.block_state_id(&format!("{id}[{}]", props.join(",")))
}

/// setVerticalBlock: the falling fluid, sent to the clients without block updates (flags 2).
fn set_vertical(host: &mut dyn ServerHost, level: LevelRef, p: Pos, f: &Fluid) {
    if let Some(s) = falling_state(&*host, f) {
        let _ = level.set_block(host, p, s, BlockUpdateFlags::CLIENTS);
    }
}

/// setSourceBlock: the fluid placed as a bucket would (a replaced block's drops; water hisses away where it
/// evaporates, and then Java leaves the falling block there).
fn set_source(host: &mut dyn ServerHost, level: LevelRef, p: Pos, f: &Fluid) {
    let key = f.key;
    let _ = host.transaction(|h, tx| match level.place_fluid(h, p, key, None, false, tx) {
        Ok(true) => Ok(()),
        _ => Err(()),
    });
    if !level.fluid_state(&*host, p).is_some_and(|s| s.source && s.fluid == key) {
        // NiardConfig.allowWaterInHell: water that hissed away (doesVaporize) is set as a source block anyway.
        if f.block == "minecraft:water"
            && crate::config::bool(crate::config::k::NIARD_ALLOW_WATER_IN_HELL)
            && level.set_block(host, p, f.source, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS) == Ok(true)
        {
            return;
        }
        set_vertical(host, level, p, f);
    }
}

/// EngineNiard.work(): one bucket into the first column of the radius with room.
fn place_one(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: &str) -> bool {
    let Some(fl) = fluid_of(&*host, f) else { return false };
    let radius = range(c, e, m);
    for _ in 0..ring_size(radius) {
        let base = next_pos(e, pos, radius);
        let mut seen: Vec<Pos> = Vec::new();
        let mut next = vertical(base, fl.down);
        while in_world(&*host, level, next)
            && if same_liquid(&*host, level, next, &fl) { is_flowing(&*host, level, next) } else { can_place(&*host, level, next) }
        {
            seen.insert(0, next);
            next = vertical(next, fl.down);
        }
        if !seen.is_empty() {
            let deepest = seen.remove(0);
            set_source(host, level, deepest, &fl);
            for p in seen {
                set_vertical(host, level, p, &fl);
            }
            // The first block under the position is told the Niard changed (neighborChanged), so the column flows.
            if let Some(me) = level.block_state(&*host, pos) {
                let _ = level.neighbor_changed(host, vertical(base, fl.down), me);
            }
            return true;
        }
    }
    false
}

// ---- EngineNiard: XP juice as orbs

/// EngineNiard.work(int): the points of `mb` spread as orbs over the radius's free places under it; the mB left.
fn xp_once(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, mb: i32) -> i32 {
    let mut remaining = mb / XP_RATIO;
    let radius = range(c, e, m);
    for _ in 0..ring_size(radius) {
        let next = vertical(next_pos(e, pos, radius), true);
        if !in_world(&*host, level, next) || !can_place(&*host, level, next) {
            continue;
        }
        let div = level_random(host, level, |r| r.next_int_bound(4)).unwrap_or(0) + 1;
        let v = xp_split(remaining / div);
        remaining -= v;
        spawn_orb(host, level, next, v);
        if remaining <= 0 {
            return 0;
        }
    }
    remaining * XP_RATIO
}

/// new EntityXPOrb(x + 0.5, y + 0.7, z + 0.5, v) with its x and z motion a quarter and no y motion.
fn spawn_orb(host: &mut dyn ServerHost, level: LevelRef, p: Pos, v: i32) {
    let mut nbt = Compound::new();
    nbt.insert(js("Value"), Tag::Short(v.clamp(0, i32::from(i16::MAX)) as i16));
    let at = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.7, f64::from(p[2]) + 0.5];
    let (rx, rz) = level_random(host, level, |r| (r.next_double(), r.next_double())).unwrap_or((0.5, 0.5));
    if let Ok(Some(orb)) = level.summon(host, "minecraft:experience_orb", at, nbt) {
        let _ = orb.set_delta_movement(host, [(rx * 0.2 - 0.1) * 2.0 / 4.0, 0.0, (rz * 0.2 - 0.1) * 2.0 / 4.0]);
    }
}

/// doWorkXP: orbs until the radius is full or the tank empty; one `work` of energy for each 1,000 mB begun.
fn work_xp(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let mut t = tank(e, m);
    let mut amount = t.amount;
    loop {
        let remaining = xp_once(host, c, level, pos, e, m, amount);
        let stop = remaining == amount || remaining == 0;
        amount = remaining;
        if stop {
            break;
        }
    }
    if amount != t.amount {
        let mut used = t.amount - amount;
        t.amount = amount;
        if amount <= 0 {
            t.fluid = None;
            t.amount = 0;
        }
        set_tank(e, m, &t);
        let max = max_energy(c, e, m);
        let cost = key_int(c, e, m, "work");
        while used > 0 {
            if energy(e) >= cost {
                set_energy(e, energy(e) - cost, max);
            }
            used -= ONE_BLOCK;
        }
    } else {
        si(&mut e.nbt, "hz_sleep", 200);
    }
}

// ---- The comparator (getComparatorOutput)

static COMPARATOR: Mutex<Option<HashMap<(String, Pos), i32>>> = Mutex::new(None);

pub(crate) fn comparator_at(dim: &str, pos: Pos) -> i32 {
    COMPARATOR.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&(dim.to_owned(), pos)).copied()).unwrap_or(0)
}

fn comparator(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let t = tank(e, m);
    let v = filled_level(t.amount, t.capacity);
    let dim = host.dimension().to_owned();
    let old = {
        let mut g = COMPARATOR.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashMap::new).insert((dim, pos), v)
    };
    if old != Some(v)
        && let Some(state) = level.block_state(&*host, pos)
    {
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::OutputSignal);
    }
}

pub(crate) fn removed(dim: &str, pos: Pos) {
    if let Some(m) = COMPARATOR.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&(dim.to_owned(), pos));
    }
}

// ---- Menu data and the screen (GuiNiard, ContainerNiard)

/// The screen's numbers after the tank (machines2 puts the tank at D_TANK0): the range, and 1 when the fluid flows up.
pub(crate) fn fill_data(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    d[D_X] = range(c, e, m).min(65535);
    let up = tank(e, m).fluid.as_deref().and_then(|f| host.fluid_key(f)).and_then(|k| host.fluid_states().type_properties(k)).is_some_and(|p| p.density <= 0);
    d[D_X + 1] = i32::from(up);
}

pub(crate) const TEXTURE: &str = "enderio:gui/40/niard";
/// ContainerNiard: the input (44, 21), the output (44, 52), the capacitor (12, 60).
pub(crate) const SLOTS: [[f32; 2]; 3] = [[44.0, 21.0], [44.0, 52.0], [12.0, 60.0]];
/// GuiNiard.RECTANGLE_TANK.
const TANK_RECT: [f32; 4] = [80.0, 21.0, 16.0, 47.0];
/// The flowing fluid window at (112, 28), 39 x 56, and its frame at (200, 0) of the texture.
const WINDOW: [f32; 4] = [112.0, 28.0, 39.0, 56.0];
/// The show-range toggle (155, 43).
const RANGE_BUTTON: [f32; 4] = [155.0, 43.0, 16.0, 16.0];

/// ContainerTank.slotItemsFull (Fluids.getAllBuckets) and slotItemsEmpty: the ghosts of the empty input and output.
fn full_buckets() -> Vec<String> {
    machines2::FLUID_IDS.iter().filter_map(|f| machines2::bucket_of(f)).collect()
}

pub(crate) fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let t = machines2::tank_of_data(data, D_TANK0);
    if let Some(f) = &t.fluid {
        gui_tank_rect(d, o, f, t.capacity, t.amount, TANK_RECT);
        // renderFlowingFluid: the window shows the fluid whole while there is any.
        if t.amount > 0 {
            gui_tank_rect(d, o, f, 1, 1, WINDOW);
        }
    }
    spr(d, TEXTURE, o, [WINDOW[0], WINDOW[1]], [200.0, 0.0, WINDOW[2], WINDOW[3]]);
    // GhostBackgroundItemSlot: a new item each second (Java shuffles the list each round).
    let i = (crate::ui::ticks() / 20) as usize;
    let fulls = full_buckets();
    if !fulls.is_empty() {
        crate::obelisk::ghost(host, d, o, TEXTURE, 0, SLOTS[0], &fulls[i % fulls.len()]);
    }
    crate::obelisk::ghost(host, d, o, TEXTURE, 1, SLOTS[1], "minecraft:bucket");
    let on = range_shown(host);
    button(d, o, RANGE_BUTTON, on, mouse);
    icon(d, o, [RANGE_BUTTON[0], RANGE_BUTTON[1]], if on { crate::obelisk::ICON_HIDE_RANGE } else { crate::obelisk::ICON_SHOW_RANGE }, [16.0, 16.0], [16.0, 16.0]);
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if inside(TANK_RECT, at) {
        let t = machines2::tank_of_data(data, D_TANK0);
        lines.push(lang(host, "enderio.gui.tank.tank", "Tank"));
        lines.push(match &t.fluid {
            Some(f) => format!("{} / {} mB of {}", commas(i64::from(t.amount)), commas(i64::from(t.capacity)), host.fluid_name(f)),
            None => format!("{} / {} mB", commas(i64::from(t.amount)), commas(i64::from(t.capacity))),
        });
    } else if inside(RANGE_BUTTON, at) {
        lines.push(if range_shown(host) {
            lang(host, "enderio.gui.ranged.hideRange", "Hide Range")
        } else {
            lang(host, "enderio.gui.ranged.showRange", "Show Range")
        });
    }
}

/// The range toggle is the client's own (setShowRange spawns a RangeParticle there): no button to the server.
pub(crate) fn click(host: &dyn ClientHost, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    if !right && inside(RANGE_BUTTON, at) {
        toggle_range(host, data);
    }
    None
}

pub(crate) fn tint_rects() -> Vec<([f32; 4], bool)> {
    vec![([TANK_RECT[0] - 2.0, TANK_RECT[1] - 2.0, TANK_RECT[2] + 3.0, TANK_RECT[3] + 4.0], true), ([44.0, 21.0, 16.0, 16.0], true), ([44.0, 52.0, 16.0, 16.0], false)]
}

// ---- The range box (TileNiard.getBounds, RangeParticle), the client's own

#[derive(Clone)]
struct Shown {
    range: i32,
    up: bool,
    fluid: Option<String>,
    since: std::time::Instant,
}

static SHOWN: Mutex<Option<HashMap<(String, Pos), Shown>>> = Mutex::new(None);

fn shown<T>(f: impl FnOnce(&mut HashMap<(String, Pos), Shown>) -> T) -> T {
    f(SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

fn range_shown(host: &dyn ClientHost) -> bool {
    let Some(pos) = host.screen_pos() else { return false };
    let dim = host.dimension().to_owned();
    shown(|s| s.contains_key(&(dim, pos)))
}

fn toggle_range(host: &dyn ClientHost, data: &[i32]) {
    let Some(pos) = host.screen_pos() else { return };
    let k = (host.dimension().to_owned(), pos);
    let fluid = machines2::tank_of_data(data, D_TANK0).fluid;
    let entry = Shown { range: data[D_X], up: data[D_X + 1] != 0, fluid, since: std::time::Instant::now() };
    shown(|s| {
        if s.remove(&k).is_none() {
            s.insert(k, entry);
        }
    });
}

/// getBounds: BoundingBox(pos.south().east(), pos at y 0).expand(range, 0, range), down to the level's floor; for a
/// fluid lighter than air from above the Niard up to the top (1.12's 0 and 256 are the build limits here).
pub(crate) fn bounds(pos: Pos, range: i32, up: bool, min_y: i32, top_y: i32) -> [f64; 6] {
    let [x, y, z] = pos.map(f64::from);
    let r = f64::from(range);
    if up {
        [x - r, y + 1.0, z - r, x + 1.0 + r, f64::from(top_y), z + 1.0 + r]
    } else {
        [x - r, f64::from(min_y), z - r, x + 1.0 + r, y, z + 1.0 + r]
    }
}

/// The fluid's colour at 0.4 alpha (TileNiard.setShowRange); Java averages the texture of a fluid without a colour
/// (FluidColorUtil): these are those averages, and the fallback brown for the rest.
fn range_colour(fluid: Option<&str>) -> u32 {
    let rgb = match fluid {
        Some("minecraft:water") => 0x3F76E4,
        Some("minecraft:lava") => 0xD4590F,
        Some("enderio:xp_juice") => 0x6EE21F,
        Some("enderio:nutrient_distillation") => 0x5A3D26,
        Some("enderio:ender_distillation") => 0x1F6E5A,
        Some("enderio:hootch") => 0xD2C9A0,
        Some("enderio:rocket_fuel") => 0xE0D05A,
        Some("enderio:fire_water") => 0xC8361E,
        Some("enderio:vapor_of_levity") => 0x3FB0C8,
        Some("enderio:liquid_sunshine") => 0xF2E64A,
        Some("enderio:cloud_seed") => 0xA0A0C0,
        Some("enderio:cloud_seed_concentrated") => 0x606070,
        _ => 0x91_5215,
    };
    0x6600_0000 | rgb
}

/// `submit_custom_geometry`: each shown box, grown from the block over 20 ticks, gone after 12,000 ticks (the
/// RangeParticle's life) or when the block is no longer a Niard.
pub(crate) fn draw_ranges(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let dim = host.dimension().to_owned();
    let Some(level) = host.level(&dim) else { return };
    let (min_y, top_y) = level.dimension_shape(host).map_or((-64, 320), |s| (s.min_y, s.min_y + s.height));
    let list: Vec<((String, Pos), Shown)> = shown(|s| s.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
    let mut quads = Vec::new();
    for ((d, pos), sh) in list {
        if d != dim {
            continue;
        }
        let ticks = sh.since.elapsed().as_millis() as f64 / 50.0;
        let here = level.block(host, pos).and_then(|b| b.id(host)).is_some_and(|id| id == ID);
        if ticks > 12000.0 || !here {
            shown(|s| s.remove(&(d.clone(), pos)));
            continue;
        }
        let b = bounds(pos, sh.range, sh.up, min_y, top_y);
        let scale = (ticks / 20.0).min(1.0);
        let c = centre(pos);
        let sc = |i: usize| c[i % 3] + (b[i] - c[i % 3]) * scale;
        let bb = [sc(0) - 0.01, sc(1) - 0.01, sc(2) - 0.01, sc(3) + 0.01, sc(4) + 0.01, sc(5) + 0.01];
        let col = range_colour(sh.fluid.as_deref());
        for q in box_faces(bb) {
            quads.push(WorldQuad::new(q, col, WorldDepth::Tested));
        }
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

fn box_faces(b: [f64; 6]) -> [[[f64; 3]; 4]; 6] {
    let [x0, y0, z0, x1, y1, z1] = b;
    [
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_order_is_java_radius_iterator() {
        // Java's list for radius 1 around (0, 0): the centre, then j = -1, 0 four each.
        let want: Vec<Pos> = vec![
            [0, 0, 0],
            [-1, 0, -1], [1, 0, 1], [-1, 0, 1], [1, 0, -1],
            [-1, 0, 0], [1, 0, 0], [0, 0, 1], [0, 0, -1],
        ];
        let got: Vec<Pos> = (0..ring_size(1)).map(|i| ring_at([0, 0, 0], 1, i)).collect();
        assert_eq!(got, want);
        assert_eq!(ring_size(0), 1);
        assert_eq!(ring_size(2), 25);
        // Ring 2 covers the 5 x 5 square once.
        let mut all: Vec<Pos> = (0..ring_size(2)).map(|i| ring_at([10, 64, 10], 2, i)).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 25);
        assert!(all.iter().all(|p| (p[0] - 10).abs() <= 2 && (p[2] - 10).abs() <= 2 && p[1] == 64));
    }

    #[test]
    fn iterator_cycles_and_restarts_on_new_radius() {
        let mut e = Fields::default();
        let p = [0, 0, 0];
        assert_eq!(next_pos(&mut e, p, 1), [0, 0, 0]);
        for _ in 0..8 {
            next_pos(&mut e, p, 1);
        }
        // Ten calls on a list of nine: back to the first.
        assert_eq!(next_pos(&mut e, p, 1), [0, 0, 0]);
        assert_eq!(next_pos(&mut e, p, 1), [-1, 0, -1]);
        // A new radius begins again from the centre.
        assert_eq!(next_pos(&mut e, p, 2), [0, 0, 0]);
    }

    #[test]
    fn xp_split_and_filled_level() {
        assert_eq!(xp_split(0), 1);
        assert_eq!(xp_split(5), 3);
        assert_eq!(xp_split(2500), 2477);
        assert_eq!(filled_level(0, 2000), 0);
        assert_eq!(filled_level(1, 2000), 1);
        assert_eq!(filled_level(2000, 2000), 16);
        assert_eq!(filled_level(1000, 2000), 8);
    }

    #[test]
    fn range_bounds() {
        assert_eq!(bounds([5, 70, 5], 2, false, -64, 320), [3.0, -64.0, 3.0, 8.0, 70.0, 8.0]);
        assert_eq!(bounds([5, 70, 5], 0, true, -64, 320), [5.0, 71.0, 5.0, 6.0, 320.0, 6.0]);
    }
}
