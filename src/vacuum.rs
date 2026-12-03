//! The vacuum chest (TileVacuumChest, machines/machine/vacuum/chest) and the XP vacuum (TileXPVacuum), on the machine
//! framework (their item keeps the inventory, range and XP; the chest's redstone mode). The chest pulls the item
//! entities in its range (its filter's, at most 40 at once) and takes them in; the XP vacuum, once primed with XP
//! juice, pulls XP orbs in, takes their XP and pushes it out as XP juice on every side.
//!
//! The chest's item filter is edited in the filter screen of `conduits::filters`, as on a conduit: the gear reopens
//! the menu with the filter's layout (a screen's slot layout is fixed when it opens), its arrow back.

use crate::config;
use crate::conduits::filters;
use crate::machine::*;
use crate::obelisk::{self, XP_RATIO, client_slot, ghost, icon_button, range_tip, range_toggle, toggle_range, xp_of, xp_nbt};
use crate::ui::{BUTTON_DOWN, ec, inside, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// The chest's filter slot (Type.UPGRADE "filter").
pub(crate) const FILTER_SLOT: usize = 27;
/// VacuumConfig: vacuumChestRange, vacuumXPRange, vacuumChestMaxItems, vacuumXPVelocity.
pub(crate) fn chest_range() -> i32 { config::i32(config::k::VACUUM_VACUUM_CHEST_RANGE) }
pub(crate) fn xp_range() -> i32 { config::i32(config::k::VACUUM_VACUUM_XPRANGE) }
fn max_items() -> usize { config::int(config::k::VACUUM_VACUUM_CHEST_MAX_ITEMS) as usize }
fn xp_speed() -> f64 { config::f64(config::k::VACUUM_VACUUM_XPVELOCITY) }
/// TileXPVacuum.IO_MB_TICK.
const XP_IO: i64 = 10000;

pub(crate) const B_OPEN_FILTER: i32 = 530;
pub(crate) const B_CLOSE_FILTER: i32 = 531;
/// + the filter screen's action (0..199).
pub(crate) const B_FILTER: i32 = 600;

// ---- State: the pullers' reservations (MagnetUtil's ECpuller) and the menus to open again

#[derive(Default)]
struct State {
    /// Entity id -> (level, the vacuum that pulls it).
    reserved: HashMap<u32, (String, Pos)>,
    /// (player, level, position, ticks to go): a sync at 1, the menu at 0.
    reopen: Vec<(u128, String, Pos, i32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// MagnetUtil.shouldAttract(pos, entity, true): an entity no other puller holds, or one this one is more than a block
/// nearer to, is reserved for this one. (Java keeps the reservation in the entity's data; it is kept here, so it ends
/// with the session.)
fn should_attract(host: &dyn Host, dim: &str, pos: Pos, e: EntityRef) -> bool {
    let Some(at) = e.position(host) else { return false };
    let dist = |p: Pos| {
        let c = centre(p);
        (c[0] - 0.5 - at[0]).powi(2) + (c[1] - 0.5 - at[1]).powi(2) + (c[2] - 0.5 - at[2]).powi(2)
    };
    st(|s| match s.reserved.get(&e.id()) {
        Some((d, p)) if d == dim && *p == pos => true,
        Some((d, p)) if d == dim && dist(pos) + 1.0 >= dist(*p) => false,
        _ => {
            s.reserved.insert(e.id(), (dim.to_owned(), pos));
            true
        }
    })
}

/// MagnetUtil.isReserved(entity, false): a vacuum is pulling it (the electromagnet leaves it alone).
pub(crate) fn is_reserved(id: u32) -> bool {
    st(|s| s.reserved.contains_key(&id))
}

pub(crate) fn range_of(e: &Fields, m: &Mach) -> i32 {
    let max = if m.kind == Kind::Vacuum { chest_range() } else { xp_range() };
    gi(&e.nbt, "range", max).clamp(0, max)
}

/// getBounds: the block grown by the range (a hair at 0).
pub(crate) fn bounds(pos: Pos, range: i32) -> [f64; 6] {
    obelisk::bounds(pos, f64::from(range) + if range == 0 { 0.03125 } else { 0.0 })
}

// ---- isActive, slots

pub(crate) fn is_active(e: &Fields, m: &Mach) -> bool {
    match m.kind {
        // `hz_full`: isFull, worked out by the tick (a stack's limit needs the host).
        Kind::Vacuum => gi(&e.nbt, "redstoneCheckPassed", 1) != 0 && gi(&e.nbt, "hz_full", 0) == 0,
        // The formed look.
        _ => gi(&e.nbt, "formed", 0) != 0,
    }
}

/// isFull: every chest slot holds a full stack.
fn full(host: &dyn Host, e: &Fields) -> bool {
    (0..27).all(|i| e.items.get(i).cloned().flatten().is_some_and(|s| s.count() >= max_stack(host, &s)))
}

fn is_filter(stack: &ItemStack) -> bool {
    filters::ITEM_FILTER_ITEMS.contains(&sid(stack))
}

pub(crate) fn valid_for_slot(_host: &dyn Host, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    match m.kind {
        Kind::Vacuum if slot == FILTER_SLOT => is_filter(stack),
        Kind::Vacuum => slot < 27,
        _ => false,
    }
}

pub(crate) fn slot_rule(m: &Mach, slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    match m.kind {
        Kind::Vacuum if slot == FILTER_SLOT => (is_filter(stack), Some(1)),
        Kind::Vacuum => (slot < 27, None),
        _ => (false, None),
    }
}

// ---- The tick

pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    let _ = passed;
    match m.kind {
        Kind::Vacuum => {
            let f = full(&*host, e);
            si(&mut e.nbt, "hz_full", i32::from(f));
            if is_active(e, m) {
                hoover_items(host, level, pos, e, m);
            }
        }
        _ => xp_tick(host, level, pos, e, m),
    }
}

/// ItemTools.doInsertItem into the chest's 27 slots: equal stacks first, then empty ones. What is left.
pub(crate) fn insert(host: &dyn Host, e: &mut Fields, stack: &ItemStack) -> u32 {
    let mut left = stack.count();
    let most = max_stack(host, stack);
    for i in 0..27 {
        if left == 0 {
            break;
        }
        if let Some(h) = e.items[i].as_mut().filter(|h| h.is_stackable_with(stack)) {
            let n = most.saturating_sub(h.count()).min(left);
            if n > 0 {
                let _ = h.grow(n);
                left -= n;
            }
        }
    }
    for i in 0..27 {
        if left == 0 {
            break;
        }
        if e.items[i].is_none() {
            let n = most.min(left);
            e.items[i] = with_count(stack, n);
            left -= n;
        }
    }
    left
}

/// doHoover: each item entity in range (and through the filter) is pulled toward the chest, and taken in within 1.25.
fn hoover_items(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    if e.items.len() < 28 {
        e.items.resize(28, None);
    }
    let range = range_of(e, m);
    let b = bounds(pos, range);
    let filter = e.items[FILTER_SLOT].clone().and_then(|s| filters::item_filter(&*host, &s));
    let dim = host.dimension().to_owned();
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, [b[0], b[1], b[2]], [b[3], b[4], b[5]], &mut |en| {
        found.push(en);
        std::ops::ControlFlow::Continue(())
    });
    let mut picked = Vec::new();
    for en in found {
        let Some(item) = host.item_entity(en) else { continue };
        if en.is_alive(&*host) != Some(true) {
            continue;
        }
        let Some(stack) = item.with_stack(&*host, |v| v.project()).flatten() else { continue };
        if filter.as_ref().is_some_and(|f| !f.passes(&*host, &stack, None)) || !should_attract(&*host, &dim, pos, en) {
            continue;
        }
        picked.push((en, item, stack));
        if picked.len() >= max_items() {
            break;
        }
    }
    let c = centre(pos);
    let range_sqr = f64::from(range * range);
    for (en, item, stack) in picked {
        let Some(at) = en.position(&*host) else { continue };
        let (x, y, z) = (c[0] - at[0], c[1] - at[1], c[2] - at[2]);
        let distance = (x * x + y * y + z * z).sqrt();
        if distance >= 1.25 && range != 0 {
            let speed = 0.06;
            let mut scale = 1.0 - (0.9f64).min((distance - 1.0) / range_sqr);
            scale *= scale;
            let v = en.delta_movement(&*host).unwrap_or([0.0; 3]);
            let _ = en.set_delta_movement(host, [v[0] + x / distance * scale * speed, v[1] + y / distance * scale * 0.4, v[2] + z / distance * scale * speed]);
        } else {
            // hooverEntity.
            let left = insert(&*host, e, &stack);
            if left == 0 {
                en.discard(host);
                st(|s| s.reserved.remove(&en.id()));
            } else if left < stack.count() {
                let _ = item.set_stack(host, with_count(&stack, left));
            }
        }
    }
}

/// TileXPVacuum.doUpdate: formed, it pulls orbs and pushes its XP out; else any XP forms it.
fn xp_tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let formed = gi(&e.nbt, "formed", 0) != 0;
    if !formed {
        if xp_of(&e.nbt) > 0 {
            si(&mut e.nbt, "formed", 1);
            sync_in(host, level, pos);
        }
        return;
    }
    hoover_orbs(host, level, pos, e, m);
    for f in 0..6 {
        let have = xp_of(&e.nbt);
        if have <= 0 {
            break;
        }
        let moved = obelisk::push_xp(host, level, pos, f, have, XP_IO);
        if moved > 0 {
            sc(&mut e.nbt, "xpCont", xp_nbt(have - moved));
        }
    }
}

/// doHoover of the XP vacuum: the orbs within 1.25 are taken (only while it holds none, pickUpThisTick), the others
/// pulled at vacuumXPVelocity, a little up when below the block.
fn hoover_orbs(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let range = range_of(e, m);
    let b = bounds(pos, range);
    let pick = xp_of(&e.nbt) == 0;
    let dim = host.dimension().to_owned();
    let mut orbs = Vec::new();
    let _ = level.visit_experience_orbs(&*host, [b[0], b[1], b[2]], [b[3], b[4], b[5]], &mut |o| {
        orbs.push(o);
        std::ops::ControlFlow::Continue(())
    });
    let c = centre(pos);
    for o in orbs {
        let en = o.entity();
        if !should_attract(&*host, &dim, pos, en) {
            continue;
        }
        let Some(at) = en.position(&*host) else { continue };
        let (x, y, z) = (c[0] - at[0], c[1] - at[1], c[2] - at[2]);
        let distance = (x * x + y * y + z * z).sqrt();
        if distance < 1.25 {
            if pick {
                let value = i64::from(o.value(&*host).unwrap_or(0).max(0)) * i64::from(o.count(&*host).unwrap_or(1).max(1));
                let have = xp_of(&e.nbt);
                let add = value.min(i64::from(i32::MAX) - have);
                sc(&mut e.nbt, "xpCont", xp_nbt(have + add));
                if add >= value {
                    en.discard(host);
                    st(|s| s.reserved.remove(&en.id()));
                } else {
                    let _ = o.set_count(host, 1);
                    let _ = o.set_value(host, (value - add) as i32);
                }
            }
        } else {
            let mut scale = (1.0 - distance / f64::from(xp_range())).clamp(0.25, 1.0);
            scale *= scale;
            let v = en.delta_movement(&*host).unwrap_or([0.0; 3]);
            let lift = if at[1] < f64::from(pos[1]) { 0.03 } else { 0.0 };
            let _ = en.set_delta_movement(host, [v[0] + x / distance * scale * xp_speed(), v[1] + y / distance * scale * xp_speed() + lift, v[2] + z / distance * scale * xp_speed()]);
        }
    }
}

// ---- Buttons

pub(crate) fn menu_button(host: &mut dyn ServerHost, player: u128, pos: Pos, e: &mut Fields, m: &Mach, id: i32, carried: Option<&ItemStack>) -> bool {
    let max = if m.kind == Kind::Vacuum { chest_range() } else { xp_range() };
    match id {
        // PacketVaccumChest.setRange / doSetVacuumRange: limitRange.
        obelisk::B_RANGE_UP | obelisk::B_RANGE_DOWN => {
            let r = range_of(e, m) + if id == obelisk::B_RANGE_UP { 1 } else { -1 };
            si(&mut e.nbt, "range", r.clamp(0, max));
            true
        }
        B_OPEN_FILTER if m.kind == Kind::Vacuum => {
            if e.items.get(FILTER_SLOT).cloned().flatten().is_some() && gi(&e.nbt, "hz_layout", 0) == 0 {
                si(&mut e.nbt, "hz_layout", 1);
                relayout(host, player, pos);
            }
            true
        }
        B_CLOSE_FILTER if m.kind == Kind::Vacuum => {
            if gi(&e.nbt, "hz_layout", 0) != 0 {
                si(&mut e.nbt, "hz_layout", 0);
                relayout(host, player, pos);
            }
            true
        }
        _ if m.kind == Kind::Vacuum && (B_FILTER..B_FILTER + 200).contains(&id) => {
            if gi(&e.nbt, "hz_layout", 0) == 0 {
                return true;
            }
            let action = id - B_FILTER;
            if action == filters::A_CLOSE {
                si(&mut e.nbt, "hz_layout", 0);
                relayout(host, player, pos);
                return true;
            }
            let Some(stack) = e.items.get(FILTER_SLOT).cloned().flatten() else { return true };
            // getInventoryForSnapshot: the chest's own slots.
            let inventory: Vec<ItemStack> = e.items.iter().take(27).flatten().cloned().collect();
            let cx = filters::Ctx { carried, sticky_ok: false, carried_fluid: None, inventory };
            if let Some(next) = filters::edit(&*host, &stack, action, &cx) {
                e.items[FILTER_SLOT] = Some(next);
            }
            true
        }
        _ => false,
    }
}

/// The menu opens again in two ticks with the layout now in the block's data (a sync first).
fn relayout(host: &mut dyn ServerHost, player: u128, pos: Pos) {
    let dim = host.dimension().to_owned();
    st(|s| s.reopen.push((player, dim, pos, 2)));
}

/// The server tick's end: the syncs and menus due.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let due = st(|s| {
        for r in s.reopen.iter_mut() {
            r.3 -= 1;
        }
        let due: Vec<(u128, String, Pos, i32)> = s.reopen.iter().filter(|r| r.3 <= 1).cloned().collect();
        s.reopen.retain(|r| r.3 > 0);
        due
    });
    for (player, dim, pos, left) in due {
        let Some(level) = host.level(&dim) else { continue };
        if left == 1 {
            sync_in(host, level, pos);
            continue;
        }
        let Some(entity) = host.block_entity(level, pos) else { continue };
        if let Some(p) = host.player(player) {
            let _ = p.open_menu(host, entity);
        }
    }
}

/// A vacuum's removal: its reservations go.
pub(crate) fn removed(dim: &str, pos: Pos) {
    st(|s| s.reserved.retain(|_, v| !(v.0 == dim && v.1 == pos)));
}

// ---- Menu data

pub(crate) fn fill_data(e: &Fields, m: &Mach, d: &mut [i32]) {
    d[D_X] = range_of(e, m);
    match m.kind {
        Kind::Vacuum => {
            d[D_X + 1] = gi(&e.nbt, "hz_layout", 0);
            d[D_X + 2] = i32::from(e.items.get(FILTER_SLOT).is_some_and(Option::is_some));
        }
        _ => d[D_X + 1] = gi(&e.nbt, "formed", 0),
    }
}

pub(crate) fn filter_open(data: &[i32]) -> bool {
    data.get(D_X + 1).is_some_and(|v| *v != 0)
}

// ---- Screens

/// The client's layout of the open chest: the filter view or the chest (from the block's data at the opening).
static CLIENT_FILTER: Mutex<bool> = Mutex::new(false);

pub(crate) fn opening(host: &dyn ClientHost, pos: Option<Pos>) {
    let open = pos
        .and_then(|p| host.level(host.dimension()).and_then(|l| host.block_entity(l, p)).and_then(|e| e.data(host)))
        .is_some_and(|d| gi(&d, "hz_layout", 0) != 0);
    *CLIENT_FILTER.lock().unwrap_or_else(|e| e.into_inner()) = open;
    filters::reset_client();
}

/// ContainerVacuumChest: the 27 slots from (8, 18), the filter at (8, 86).
pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    match m.kind {
        Kind::Vacuum => {
            let mut v: Vec<Option<[f32; 2]>> = (0..27).map(|i| Some([8.0 + 18.0 * (i % 9) as f32, 18.0 + 18.0 * (i / 9) as f32])).collect();
            v.push(Some([8.0, 86.0]));
            v
        }
        _ => vec![None],
    }
}

pub(crate) fn layout(m: &Mach) -> MenuScreenLayout {
    let filter = m.kind == Kind::Vacuum && *CLIENT_FILTER.lock().unwrap_or_else(|e| e.into_inner());
    let (w, h, inv, slots) = if filter {
        (filters::W, filters::H, filters::INV, vec![None; 28])
    } else if m.kind == Kind::Vacuum {
        // GuiVacuumChest: 206 high; the inventory at (0, 54) + (8, 70).
        (176.0, 206.0, [8.0, 124.0], slots(m))
    } else {
        // GuiXPVacuum: 152 high, the inventory at (8, 70).
        (176.0, 152.0, [8.0, 70.0], slots(m))
    };
    MenuScreenLayout {
        width: w,
        height: h,
        slots: slots.into_iter().map(|s| s.map(slot_at)).collect(),
        inventory_y: inv[1],
        inventory_x: inv[0],
        own_labels: true,
        own_background: true,
        ..MenuScreenLayout::default()
    }
}

// Chest: the range box (145, 86), its + and - (161, 86 / 94), show range (135, 104), the filter gear (29, 85).
const CHEST_RANGE_BOX: [f32; 4] = [145.0, 86.0, 16.0, 16.0];
const CHEST_UP: [f32; 4] = [161.0, 86.0, 8.0, 8.0];
const CHEST_DOWN: [f32; 4] = [161.0, 94.0, 8.0, 8.0];
const CHEST_SHOW: [f32; 4] = [135.0, 104.0, 16.0, 16.0];
const GEAR: [f32; 4] = [29.0, 85.0, 16.0, 16.0];
const ICON_GEAR_LIGHT: [f32; 2] = [16.0, 224.0];
// XP vacuum: the range box (123, 32), + and - (139, 32 / 40), show range (149, 32), the prime area (27, 22).
const XP_RANGE_BOX: [f32; 4] = [123.0, 32.0, 16.0, 16.0];
const XP_UP: [f32; 4] = [139.0, 32.0, 8.0, 8.0];
const XP_DOWN: [f32; 4] = [139.0, 40.0, 8.0, 8.0];
const XP_SHOW: [f32; 4] = [149.0, 32.0, 16.0, 16.0];
const XP_PRIME: [f32; 4] = [27.0, 22.0, 32.0, 32.0];
const DARK: u32 = 0xFF40_4040;

/// MultiIconButton.createAddButton / createMinusButton: EnderWidget ADD_BUT / MINUS_BUT, their hover look.
fn small_button(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], add: bool, mouse: [f32; 2]) {
    let hover = inside(r, mouse);
    let v = match (add, hover) {
        (true, false) => 32.0,
        (true, true) => 48.0,
        (false, false) => 40.0,
        (false, true) => 56.0,
    };
    ec(d, o, [r[0], r[1]], [208.0, v, 8.0, 8.0]);
}

fn range_box(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], range: i32) {
    ec(d, o, [r[0], r[1]], [BUTTON_DOWN[0], BUTTON_DOWN[1], 16.0, 16.0]);
    let s = range.to_string();
    let w = d.text_width(&s);
    text(d, &s, o[0] + r[0] + 16.0 - w - 5.0, o[1] + r[1] + 5.0, 0xFF00_0000, false);
}

pub(crate) fn draw(host: &dyn ClientHost, m: &'static Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let tex = obelisk::texture(m);
    if m.kind == Kind::Vacuum {
        if filter_open(data) {
            if let Some(stack) = client_slot(host, FILTER_SLOT) {
                filters::draw(host, d, o, &stack, false);
            }
            return;
        }
        spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 206.0]);
        text(d, &lang(host, "enderio.gui.vacuum.header.chest", "Vacuum Chest"), o[0] + 7.0, o[1] + 6.0, DARK, false);
        text(d, &lang(host, "enderio.gui.vacuum.header.filter", "Item Filter"), o[0] + 7.0, o[1] + 74.0, DARK, false);
        let hr = lang(host, "enderio.gui.vacuum.header.range", "Range");
        let w = d.text_width(&hr);
        text(d, &hr, o[0] + 176.0 - 7.0 - w, o[1] + 74.0, DARK, false);
        text(d, &lang(host, "container.inventory", "Inventory"), o[0] + 7.0, o[1] + 111.0, DARK, false);
        ghost(host, d, o, tex, FILTER_SLOT, [8.0, 86.0], "enderio:basic_item_filter");
        range_box(d, o, CHEST_RANGE_BOX, data[D_X]);
        small_button(d, o, CHEST_UP, true, mouse);
        small_button(d, o, CHEST_DOWN, false, mouse);
        range_toggle(d, o, CHEST_SHOW, obelisk::range_shown(host), mouse);
        if data[D_X + 2] != 0 {
            icon_button(d, o, GEAR, ICON_GEAR_LIGHT, true, mouse, 0.0);
        }
        return;
    }
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 152.0]);
    let hr = lang(host, "enderio.gui.vacuum.header.range", "Range");
    let w = d.text_width(&hr);
    text(d, &hr, o[0] + 176.0 - 11.0 - w, o[1] + 19.0, DARK, false);
    text(d, &lang(host, "enderio.gui.vacuum.xp.header", "XP Vacuum"), o[0] + 20.0, o[1] + 6.0, DARK, false);
    range_box(d, o, XP_RANGE_BOX, data[D_X]);
    small_button(d, o, XP_UP, true, mouse);
    small_button(d, o, XP_DOWN, false, mouse);
    range_toggle(d, o, XP_SHOW, obelisk::range_shown(host), mouse);
    if data[D_X + 1] != 0 {
        crate::machines2::gui_tank(d, o, obelisk::XP, 1000, 1000, XP_PRIME);
    }
}

pub(crate) fn click(host: &dyn ClientHost, m: &'static Mach, data: &[i32], at: [f32; 2], right: bool, _shift: bool) -> Option<i32> {
    if m.kind == Kind::Vacuum && filter_open(data) {
        let stack = client_slot(host, FILTER_SLOT)?;
        return match filters::press(host, &stack, false, at, right)? {
            -1 => None,
            filters::A_CLOSE => Some(B_CLOSE_FILTER),
            a => Some(B_FILTER + a),
        };
    }
    if right {
        return None;
    }
    let (up, down, show) = if m.kind == Kind::Vacuum { (CHEST_UP, CHEST_DOWN, CHEST_SHOW) } else { (XP_UP, XP_DOWN, XP_SHOW) };
    if inside(up, at) {
        Some(obelisk::B_RANGE_UP)
    } else if inside(down, at) {
        Some(obelisk::B_RANGE_DOWN)
    } else if inside(show, at) {
        toggle_range(host, m, data);
        None
    } else if m.kind == Kind::Vacuum && data[D_X + 2] != 0 && inside(GEAR, at) {
        Some(B_OPEN_FILTER)
    } else {
        None
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &'static Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if m.kind == Kind::Vacuum && filter_open(data) {
        if let Some(stack) = client_slot(host, FILTER_SLOT) {
            filters::tooltip(host, &stack, false, at, lines);
        }
        return;
    }
    let (rbox, show) = if m.kind == Kind::Vacuum { (CHEST_RANGE_BOX, CHEST_SHOW) } else { (XP_RANGE_BOX, XP_SHOW) };
    if inside(rbox, at) {
        lines.push(lang(host, "enderio.gui.vacuum.range", "Suction Strength"));
    } else if inside(show, at) {
        lines.push(range_tip(host));
    } else if m.kind == Kind::Vacuum && data[D_X + 2] != 0 && inside(GEAR, at) {
        lines.push(lang(host, "enderio.gui.edit_item_filter", "Edit Item Filter"));
    } else if m.kind == Kind::XpVacuum && data[D_X + 1] == 0 && inside(XP_PRIME, at) {
        lines.push(lang(host, "enderio.gui.vacuum.prime", "To activate, right click the XP Vacuum with a bucket of Liquid XP."));
    }
}

/// The XP vacuum's bucket click (BlockXPVacuum): a bucket of XP juice primes it (its XP goes in while unformed).
pub(crate) fn bucket_click(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, m: &Mach, click: &BlockClick<'_>) -> bool {
    if m.kind != Kind::XpVacuum {
        return false;
    }
    let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let Some(nbt) = entity.data(&*host) else { return false };
    if gi(&nbt, "formed", 0) != 0 {
        return false;
    }
    let Some((Some(f), a, _)) = crate::machines2::place_fluid(host, &place).filter(|(_, a, _)| *a > 0) else { return false };
    if f != obelisk::XP {
        return false;
    }
    let creative = host.player(click.player).and_then(|p| p.is_creative(&*host)).unwrap_or(false);
    let n = if creative { a } else { crate::machines2::place_drain(host, &place, a).map_or(0, |(_, n)| n) };
    if n <= 0 {
        return false;
    }
    let mut c = Compound::new();
    sc(&mut c, "xpCont", xp_nbt(xp_of(&nbt) + i64::from(n) / XP_RATIO));
    let _ = entity.merge_keep(host, c);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_bounds() {
        let b = bounds([0, 0, 0], 6);
        assert_eq!(b, [-6.0, -6.0, -6.0, 7.0, 7.0, 7.0]);
        let z = bounds([0, 0, 0], 0);
        assert!(z[0] < 0.0 && z[3] > 1.0);
    }
}
