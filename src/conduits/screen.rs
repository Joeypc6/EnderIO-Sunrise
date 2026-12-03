//! The per-side settings screen (ExternalConnectionContainer, GuiExternalConnection and its settings panels: 206 x
//! 194, the inventory at 23, 113), decided on the server for the face the screen shows; the filter screens open over
//! it from the gear buttons. A layout change (a tab whose conduit has other slots, a filter screen) reopens the menu
//! laid out for it: the server writes the layout into the bundle (`hz_layout`, sent to the client) and opens again.

use super::filters::{self, A_CLOSE};
use super::model::*;
use super::nets::receptors_changed;
use super::{Sv, st, ui};
use crate::util::*;
use mod_api::*;
use std::sync::Mutex;

/// The slots: the insert filter (23, 71, the face's outputFilterUpgrades), the extract filter (113, 71, its
/// inputFilterUpgrades) and the function upgrade (131, 71).
const SLOT_KEYS: [&str; 3] = ["outputFilterUpgrades", "inputFilterUpgrades", "functionUpgrades"];
const SLOTS: [[f32; 2]; 3] = [[23.0, 71.0], [113.0, 71.0], [131.0, 71.0]];
const GUI_W: f32 = 206.0;
const GUI_H: f32 = 194.0;
const TAB_BASES: [Base; 4] = [Base::Item, Base::Fluid, Base::Energy, Base::Redstone];
/// The data conduit's tab (DataSettings, a simple settings panel: enabled or not) is type index 4; its data is at 54
/// (shown) and 55 (connection mode), its buttons 181 (the tab) and 182 (the enabled check box).
const DATA_TAB: usize = 4;
const D_DATA: usize = 54;
const B_DATA_TAB: i32 = 181;
const B_DATA_ENABLE: i32 = 182;
/// The ME conduit's tab (MESettings, the same simple settings panel) is type index 5; its data is at 56 (shown) and
/// 57 (connection mode), its buttons 183 (the tab) and 184 (the enabled check box).
const ME_TAB: usize = 5;
const D_ME: usize = 56;
const B_ME_TAB: i32 = 183;
const B_ME_ENABLE: i32 = 184;

/// The tab's type index (TAB_BASES, then the data conduit's and the ME conduit's).
fn base_index(b: Base) -> usize {
    match b {
        Base::Data => DATA_TAB,
        Base::Me => ME_TAB,
        _ => TAB_BASES.iter().position(|x| *x == b).unwrap_or(0),
    }
}

fn index_base(i: usize) -> Base {
    match i {
        DATA_TAB => Base::Data,
        ME_TAB => Base::Me,
        _ => TAB_BASES[i.min(3)],
    }
}

/// The simple settings panels (BaseSettingsPanel without in / out modes): their tab, data index, tab and enable
/// buttons.
const SIMPLE: [(Base, usize, usize, i32, i32); 2] =
    [(Base::Data, DATA_TAB, D_DATA, B_DATA_TAB, B_DATA_ENABLE), (Base::Me, ME_TAB, D_ME, B_ME_TAB, B_ME_ENABLE)];

fn simple_of_tab(t: usize) -> Option<(Base, usize, usize, i32, i32)> {
    SIMPLE.into_iter().find(|x| x.1 == t)
}
/// A press the screen used itself (a tab picked on the client, the picker): the server ignores it.
const B_NOOP: i32 = 999;

/// Which of the three slots a tab's conduit has, as a mask.
fn slot_mask(c: Option<&Conduit>) -> u8 {
    match c {
        Some(c) if c.def.base == Base::Item => 0b111,
        Some(c) if c.def.base == Base::Fluid && c.def.tier == 2 => 0b111,
        Some(c) if c.def.base == Base::Redstone => 0b011,
        _ => 0,
    }
}

/// A conduit's tab shows when it has an external connection there (the redstone conduit's always: a disabled face
/// can be set back).
fn face_shown(c: &Conduit, d: usize) -> bool {
    c.has_ext(d) || c.def.base == Base::Redstone
}

fn face_stacks(host: &dyn Host, b: &[Conduit], base: Base, d: usize) -> [Option<ItemStack>; 3] {
    let Some(i) = find(b, base) else { return [None, None, None] };
    let mask = slot_mask(Some(&b[i]));
    std::array::from_fn(|k| if mask & (1 << k) != 0 { b[i].stack(host, SLOT_KEYS[k], d) } else { None })
}

/// The layout a bundle's screen has now: a filter screen (8 x (slot + 1)) or the tab's slot mask.
fn layout_of(b: &[Conduit], view: (Base, Option<usize>)) -> i32 {
    match view.1 {
        Some(k) => 8 * (k as i32 + 1),
        None => i32::from(slot_mask(find(b, view.0).map(|i| &b[i]))),
    }
}

fn screen_for(layout: i32) -> MenuScreenLayout {
    if layout >= 8 {
        MenuScreenLayout {
            width: filters::W,
            height: filters::H,
            slots: vec![None, None, None],
            inventory_y: filters::INV[1],
            inventory_x: filters::INV[0],
            own_labels: true,
            own_background: true,
            ..MenuScreenLayout::default()
        }
    } else {
        MenuScreenLayout {
            width: GUI_W,
            height: GUI_H,
            slots: (0..3).map(|k| (layout & (1 << k) != 0).then_some(slot_at(SLOTS[k]))).collect(),
            inventory_y: 113.0,
            inventory_x: 23.0,
            own_labels: true,
            own_background: true,
            ..MenuScreenLayout::default()
        }
    }
}

/// The bundle slots `screen_for(layout)` hides, a bit each: all three on a filter screen.
fn hidden_mask(layout: i32) -> u8 {
    if layout >= 8 { 0b111 } else { !(layout as u8) & 0b111 }
}

/// The client's open bundle (from its right click), for the screen's layout.
static CPOS: Mutex<Option<Pos>> = Mutex::new(None);

pub(crate) fn client_clicked(pos: Pos) {
    *CPOS.lock().unwrap_or_else(|e| e.into_inner()) = Some(pos);
}

/// The server's layout for the bundle `player` is being shown (`k`), kept as the slots it hides: the server holds
/// them closed to that player's clicks (`slot_rules`) while the client's screen leaves them out.
fn opening(sv: &Sv<'_>, k: &super::DPos, player: u128) {
    let b = sv.host.level(&k.0).and_then(|l| sv.host.block_entity(l, k.1)).and_then(|e| e.data(&*sv.host)).map(|d| load(&d)).unwrap_or_default();
    let view = st(|s| s.view.get(k).copied()).unwrap_or((Base::Item, None));
    let mask = hidden_mask(layout_of(&b, view));
    st(|s| s.hidden.insert(player, mask));
}

/// The client's screen for the bundle's menu, laid out from the bundle's data, with its drawing, clicks and tooltips.
pub(crate) fn menu_screen(host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    if let Some(pos) = open.pos {
        client_clicked(pos);
    }
    Some(
        MenuScreen::new(layout(host))
            .with_draw(|host, frame, d| draw(host, frame.data, d, frame.origin))
            .with_click(|host, frame, right| click(host, frame.data, frame.at, right))
            .with_tooltip(|host, frame, _slot, lines| {
                let mut out = Vec::new();
                tooltip(host, frame.data, frame.at, &mut out);
                crate::util::push_legacy_lines(lines, out);
            }),
    )
}

/// The client's layout, from the open bundle's data.
fn layout(host: &dyn Host) -> MenuScreenLayout {
    let pos = *CPOS.lock().unwrap_or_else(|e| e.into_inner());
    let layout = pos
        .and_then(|p| host.level(host.dimension()).and_then(|l| host.block_entity(l, p)).and_then(|e| e.data(host)))
        .map_or(0b111, |d| gi(&d, "hz_layout", 0b111));
    screen_for(layout)
}

/// The menu's slot rules: a filter each in 0 and 1 (the item filters, the fluid filter, the redstone signal
/// filters: the tab's conduit decides which it uses), the speed upgrades (15) and downgrades (3, kept by the tick) in 2.
pub(crate) fn slot_rules(event: &mut MenuSlotRulesEvent<'_>) {
    // The bundle's own three slots only (the player's inventory slots are asked too, by their own numbers).
    if event.container != MenuContainer::Main {
        return;
    }
    // A slot the player's screen was opened without stays closed to them (the server's layout hid it).
    let hidden = event.context.player.and_then(|p| st(|s| s.hidden.get(&p).copied())).unwrap_or(0);
    if event.slot < 3 && hidden & (1 << event.slot) != 0 {
        event.may_place = false;
        event.may_pickup = false;
        return;
    }
    let id = sid(event.stack);
    match event.slot {
        0 | 1 => {
            event.may_place = filters::ITEM_FILTER_ITEMS.contains(&id) || id == filters::FLUID_FILTER || super::signal_filters::ITEMS.contains(&id);
            event.max_stack = 1;
        }
        2 => {
            event.may_place = id == SPEED_UPGRADE || id == SPEED_DOWNGRADE;
            event.max_stack = 15;
        }
        _ => {}
    }
}

/// A plate clicked: the menu opens on face `d`, on the first tab (getGuiPanelTabOrder: item, fluid, redstone, energy,
/// of the conduits connected there).
pub(crate) fn open_face(sv: &mut Sv<'_>, pos: Pos, player: u128, d: usize) {
    let Some(b) = sv.bundle_at(pos) else { return };
    let k = sv.dp(pos);
    let base = [Base::Item, Base::Fluid, Base::Redstone, Base::Energy, Base::Me, Base::Data].into_iter().find(|t| find(&b, *t).is_some_and(|i| face_shown(&b[i], d))).unwrap_or(Base::Item);
    let stacks = face_stacks(&*sv.host, &b, base, d);
    st(|s| {
        s.view.insert(k.clone(), (base, None));
        s.open.insert(k.clone(), (d, stacks.clone()));
    });
    let Some(entity) = sv.host.block_entity(sv.level, pos) else { return };
    let _ = sv.host.transaction(|host, tx| {
        for (i, s) in stacks.iter().enumerate() {
            let _ = entity.set_item_slot(host, tx, i as u32, s.clone());
        }
        Ok::<(), ()>(())
    });
    let mut data = vec![0i32; 64];
    fill_data(&*sv.host, &mut data, &b, d, (base, None));
    let _ = entity.set_data_slots(sv.host, data);
    let mut c = Compound::new();
    si(&mut c, "hz_layout", layout_of(&b, (base, None)));
    sv.merge(pos, c);
    sv.sync(pos);
    opening(sv, &k, player);
    // (sunrise-org/sunrise#4463: the three slots held before the menu opens, even when all of them are empty.)
    if let Some(p) = sv.host.player(player) {
        let _ = p.open_menu(sv.host, entity);
    }
}

/// The three slots and the open face's conduit kept equal: a player's change goes into the tab's conduit, the
/// conduit's into the slots. A stack put into a slot the tab's conduit doesn't have goes to `drops`. True when the
/// conduit changed.
fn sync_slots(host: &dyn Host, k: &super::DPos, e: &mut mod_api::item::containers::ModBlockEntityFields, b: &mut [Conduit], drops: &mut Vec<ItemStack>) -> bool {
    let Some((d, seen)) = st(|s| s.open.get(k).cloned()) else { return false };
    if e.items.len() < 3 {
        e.items.resize(3, None);
    }
    let base = st(|s| s.view.get(k).map_or(Base::Item, |v| v.0));
    let now: [Option<ItemStack>; 3] = std::array::from_fn(|i| e.items[i].clone());
    let held = face_stacks(host, b, base, d);
    let mut changed = false;
    if now != seen {
        let i = find(b, base);
        let mask = slot_mask(i.map(|i| &b[i]));
        for s in 0..3 {
            if now[s] == seen[s] {
                continue;
            }
            match i.filter(|_| mask & (1 << s) != 0) {
                Some(i) => {
                    b[i].set_stack(host, SLOT_KEYS[s], d, now[s].as_ref());
                    changed = true;
                }
                None => {
                    drops.extend(now[s].clone());
                    e.items[s] = None;
                }
            }
        }
    } else if held != seen {
        e.items = held.to_vec();
    }
    let kept: [Option<ItemStack>; 3] = std::array::from_fn(|i| e.items[i].clone());
    st(|s| s.open.insert(k.clone(), (d, kept)));
    changed
}

/// Data slots: 0 the face + 1; per base type (item, fluid, energy, redstone) from 2 + 10 x type: shown, connection
/// mode, extraction redstone mode, signal colour, extract channel, insert channel, priority, round robin, self feed,
/// items extracted per operation. 42..44 the redstone panel's; 50 the filter screen open (slot + 1), 51 the tab's
/// type, 52 the tab's slot mask, 53 the fluid conduit's tier.
fn fill_data(host: &dyn Host, data: &mut Vec<i32>, b: &[Conduit], d: usize, view: (Base, Option<usize>)) {
    if data.len() < 64 {
        data.resize(64, 0);
    }
    data[0] = d as i32 + 1;
    for (t, base) in TAB_BASES.into_iter().enumerate() {
        let at = 2 + t * 10;
        let Some(i) = find(b, base) else {
            data[at] = 0;
            continue;
        };
        let c = &b[i];
        data[at] = i32::from(face_shown(c, d));
        data[at + 1] = i32::from(c.mode(d));
        data[at + 2] = c.rs_mode(d);
        data[at + 3] = c.rs_color(d);
        data[at + 4] = c.in_color(d);
        data[at + 5] = c.out_color(d);
        // Data slots travel as signed 16 bits.
        data[at + 6] = c.priority(d).clamp(-32768, 32767);
        data[at + 7] = i32::from(c.round_robin(d));
        data[at + 8] = i32::from(c.self_feed(d));
        data[at + 9] = if base == Base::Fluid { (100.0 * c.fluid_speed(host, d)) as i32 } else { c.max_extracted(host, d) };
    }
    data[53] = find(b, Base::Fluid).map_or(0, |i| b[i].def.tier as i32);
    for (base, _, at, _, _) in SIMPLE {
        match find(b, base) {
            Some(i) => {
                data[at] = i32::from(face_shown(&b[i], d));
                data[at + 1] = i32::from(b[i].mode(d));
            }
            None => data[at] = 0,
        }
    }
    data[50] = view.1.map_or(0, |k| k as i32 + 1);
    data[51] = base_index(view.0) as i32;
    data[52] = i32::from(slot_mask(find(b, view.0).map(|i| &b[i])));
    if let Some(i) = find(b, Base::Redstone) {
        super::signal_filters::fill_data(data, &b[i], d);
    }
}

/// The bundle's tick: the open face's slots and data. True when a conduit changed.
pub(crate) fn tick(sv: &mut Sv<'_>, pos: Pos, e: &mut mod_api::item::containers::ModBlockEntityFields, b: &mut [Conduit]) -> bool {
    let k = sv.dp(pos);
    let Some((d, _)) = st(|s| s.open.get(&k).cloned()) else { return false };
    let mut drops = Vec::new();
    let mut changed = sync_slots(&*sv.host, &k, e, b, &mut drops);
    // ItemFunctionUpgrade: a downgrade stack holds 3 at most.
    let view = st(|s| s.view.get(&k).copied()).unwrap_or((Base::Item, None));
    if let Some(i) = find(b, view.0).filter(|i| slot_mask(Some(&b[*i])) & 0b100 != 0) {
        if let Some(s) = b[i].stack(&*sv.host, "functionUpgrades", d).filter(|s| sid(s) == SPEED_DOWNGRADE && s.count() > 3) {
            drops.extend(with_count(&s, s.count() - 3));
            let three = with_count(&s, 3);
            b[i].set_stack(&*sv.host, "functionUpgrades", d, three.as_ref());
            e.items[2] = three.clone();
            st(|st| {
                if let Some(x) = st.open.get_mut(&k) {
                    x.1[2] = three;
                }
            });
            changed = true;
        }
    }
    if !drops.is_empty() {
        sv.spawn(pos, drops);
    }
    if changed {
        receptors_changed(&sv.dim, pos);
    }
    fill_data(&*sv.host, &mut e.data, b, d, view);
    changed
}

/// The bundle's shift-click (ExternalConnectionContainer.transferStackInSlot): from the inventory into the first
/// slot the tab's conduit has that takes it; nothing while a filter screen is open.
pub(crate) fn quick_move(e: &mut mod_api::item::containers::ModBlockEntityFields, container_slots: usize, slot: usize, moving: &mut ItemStack) {
    if slot < container_slots || e.data.get(50).copied().unwrap_or(0) != 0 || e.items.len() < 3 {
        return;
    }
    let mask = e.data.get(52).copied().unwrap_or(0);
    let id = sid(moving);
    for k in 0..3 {
        let takes = match k {
            0 | 1 => filters::ITEM_FILTER_ITEMS.contains(&id) || id == filters::FLUID_FILTER || super::signal_filters::ITEMS.contains(&id),
            _ => id == SPEED_UPGRADE || id == SPEED_DOWNGRADE,
        };
        if mask & (1 << k) == 0 || !takes {
            continue;
        }
        let most = if k == 2 { 15 } else { 1 };
        let n = match e.items[k].as_ref() {
            Some(have) if same(have, moving) => (most as u32).saturating_sub(have.count()).min(moving.count()),
            None => (most as u32).min(moving.count()),
            _ => 0,
        };
        if n == 0 {
            continue;
        }
        let have = e.items[k].as_ref().map_or(0, ItemStack::count);
        e.items[k] = with_count(moving, have + n);
        let rest = moving.count() - n;
        if let Some(r) = with_count(moving, rest.max(1)) {
            *moving = r;
        }
        if rest == 0 {
            let _ = moving.set_count(0);
            break;
        }
    }
}

// Button ids: 100 + 20 x type + action (the type's index as in the data).
const B_INSERT: i32 = 0;
const B_EXTRACT: i32 = 1;
const B_RS: i32 = 3; // 3..6: the redstone mode chosen
const B_COLOR_NEXT: i32 = 7;
const B_COLOR_PREV: i32 = 8;
const B_EXTRACT_CH_NEXT: i32 = 9;
const B_EXTRACT_CH_PREV: i32 = 10;
const B_INSERT_CH_NEXT: i32 = 11;
const B_INSERT_CH_PREV: i32 = 12;
const B_ROUND_ROBIN: i32 = 13;
const B_SELF_FEED: i32 = 14;
const B_PRIORITY_UP: i32 = 15;
const B_PRIORITY_DOWN: i32 = 16;
// 186 / 187 open the filter screen of slot 0 / 1, 188 closes it, 190 + type selects a tab, 1000 + 200 x slot +
// action edits that filter.
const B_GEAR: i32 = 186;
const B_FILTER_CLOSE: i32 = 188;
const B_TAB: i32 = 190;
const B_FILTER: i32 = 1000;

/// Whether the tab's conduit edits this filter in a screen (hasFilterGui).
fn has_filter_screen(base: Base, s: &ItemStack) -> bool {
    let id = sid(s);
    match base {
        Base::Item => filters::kind(id).is_some_and(|k| k != filters::Kind::Fluid),
        Base::Fluid => id == filters::FLUID_FILTER,
        Base::Redstone => super::signal_filters::has_screen(id),
        Base::Energy | Base::Data | Base::Me => false,
    }
}

/// Opens the screen again two ticks on, laid out for what it now shows (the layout, in the bundle's data, reaches the
/// client first). The bundle is the one a menu button lent out of the world: its own compound is written.
fn relayout(sv: &mut Sv<'_>, pos: Pos, player: u128, e: &mut mod_api::item::containers::ModBlockEntityFields, b: &[Conduit]) {
    let k = sv.dp(pos);
    let view = st(|s| s.view.get(&k).copied()).unwrap_or((Base::Item, None));
    si(&mut e.nbt, "hz_layout", layout_of(b, view));
    sv.sync(pos);
    let dim = sv.dim.clone();
    st(|s| s.reopen.push((player, dim, pos, 2)));
}

/// `level_tick_post`: the screens due to open again.
pub(crate) fn reopen_due(sv: &mut Sv<'_>) {
    let dim = sv.dim.clone();
    let due: Vec<(u128, Pos)> = st(|s| {
        for r in s.reopen.iter_mut().filter(|r| r.1 == dim) {
            r.3 -= 1;
        }
        let due = s.reopen.iter().filter(|r| r.1 == dim && r.3 <= 0).map(|r| (r.0, r.2)).collect();
        s.reopen.retain(|r| r.1 != dim || r.3 > 0);
        due
    });
    for (player, pos) in due {
        let Some(entity) = sv.host.block_entity(sv.level, pos) else { continue };
        let k = sv.dp(pos);
        opening(sv, &k, player);
        if let Some(p) = sv.host.player(player) {
            let _ = p.open_menu(sv.host, entity);
        }
    }
}

/// The tabs, gears, filter screens and the redstone panel's buttons. True when `id` was one of these.
#[allow(clippy::too_many_arguments)]
fn view_button(sv: &mut Sv<'_>, pos: Pos, player: u128, e: &mut mod_api::item::containers::ModBlockEntityFields, d: usize, id: i32, carried: Option<&ItemStack>) -> bool {
    let panel = (super::signal_filters::B_PANEL..super::signal_filters::B_PANEL + 5).contains(&id);
    let is_view = panel || id == B_DATA_TAB || id == B_ME_TAB || (B_GEAR..=B_FILTER_CLOSE).contains(&id) || (B_TAB..B_TAB + 4).contains(&id) || (B_FILTER..B_FILTER + 400).contains(&id);
    if !is_view {
        return false;
    }
    let k = sv.dp(pos);
    let mut b = load(&e.nbt);
    let mut drops = Vec::new();
    let mut changed = sync_slots(&*sv.host, &k, e, &mut b, &mut drops);
    let (base, view) = st(|s| s.view.get(&k).copied()).unwrap_or((Base::Item, None));
    let mut relay = false;
    if panel {
        if let Some(i) = find(&b, Base::Redstone).filter(|i| face_shown(&b[*i], d)) {
            changed |= super::signal_filters::panel_button(&mut b[i], d, id);
            sv.mark_dirty(pos);
        }
    } else if (B_TAB..B_TAB + 4).contains(&id) || id == B_DATA_TAB || id == B_ME_TAB {
        let t = match id {
            B_DATA_TAB => Base::Data,
            B_ME_TAB => Base::Me,
            _ => TAB_BASES[(id - B_TAB) as usize],
        };
        if find(&b, t).is_some_and(|i| face_shown(&b[i], d)) && t != base {
            let stacks = face_stacks(&*sv.host, &b, t, d);
            e.items = stacks.to_vec();
            st(|s| {
                s.view.insert(k.clone(), (t, None));
                s.open.insert(k.clone(), (d, stacks));
            });
            relay = true;
        }
    } else if id == B_FILTER_CLOSE {
        if view.is_some() {
            st(|s| s.view.insert(k.clone(), (base, None)));
            relay = true;
        }
    } else if id < B_FILTER {
        let slot = (id - B_GEAR) as usize;
        let ok = find(&b, base)
            .filter(|i| slot_mask(Some(&b[*i])) & (1 << slot) != 0)
            .and_then(|i| b[i].stack(&*sv.host, SLOT_KEYS[slot], d))
            .is_some_and(|s| has_filter_screen(base, &s));
        if ok && view.is_none() {
            st(|s| s.view.insert(k.clone(), (base, Some(slot))));
            relay = true;
        }
    } else {
        let slot = ((id - B_FILTER) / 200) as usize;
        let action = (id - B_FILTER) % 200;
        if let (Some(i), Some(open)) = (find(&b, base), view) {
            if open == slot {
                if let Some(s) = b[i].stack(&*sv.host, SLOT_KEYS[slot], d).filter(|s| has_filter_screen(base, s)) {
                    let next = if base == Base::Redstone {
                        super::signal_filters::edit(&s, action)
                    } else {
                        let snapshot = matches!(action, filters::A_SNAP_SET | filters::A_SNAP_MERGE);
                        let inventory = if snapshot { super::items::face_inventory(sv, pos, d) } else { Vec::new() };
                        let carried_fluid = carried.and_then(|_| {
                            let place = ItemPlace::PlayerCursor { menu: sv.host.player(player)?.container_menu(&*sv.host)? };
                            let cap = place.capability(sv.host, &ITEM_FLUIDS)?;
                            let r = (0..cap.size(sv.host)).find_map(|j| (cap.amount(sv.host, j) > 0).then(|| cap.resource(sv.host, j)).flatten())?;
                            super::fluids::id_of(&*sv.host, &r)
                        });
                        let cx = filters::Ctx { carried, sticky_ok: base == Base::Item && slot == 0, carried_fluid, inventory };
                        filters::edit(&*sv.host, &s, action, &cx)
                    };
                    if let Some(n) = next {
                        b[i].set_stack(&*sv.host, SLOT_KEYS[slot], d, Some(&n));
                        e.items[slot] = Some(n.clone());
                        st(|st| {
                            if let Some(x) = st.open.get_mut(&k) {
                                x.1[slot] = Some(n);
                            }
                        });
                        changed = true;
                    }
                }
            }
        }
    }
    save(&b, &mut e.nbt);
    if !drops.is_empty() {
        sv.spawn(pos, drops);
    }
    if changed {
        receptors_changed(&sv.dim, pos);
        super::redstone::rs_dirty(&sv.dim, pos);
        sv.sync(pos);
    }
    let view = st(|s| s.view.get(&k).copied()).unwrap_or((Base::Item, None));
    fill_data(&*sv.host, &mut e.data, &b, d, view);
    if relay {
        relayout(sv, pos, player, e, &b);
    }
    true
}

/// `menu_button`: a settings panel's button, decided on the server for the face the screen shows.
pub(crate) fn menu_button(host: &mut dyn ServerHost, player: u128, pos: Pos, e: &mut mod_api::item::containers::ModBlockEntityFields, id: i32, carried: Option<&ItemStack>) {
    let Some(mut sv) = Sv::here(host) else { return };
    let k = sv.dp(pos);
    let Some((d, _)) = st(|s| s.open.get(&k).cloned()) else { return };
    if view_button(&mut sv, pos, player, e, d, id, carried) {
        return;
    }
    if let Some((base, ..)) = SIMPLE.into_iter().find(|x| x.4 == id) {
        // DataSettings and MESettings (hasInOutModes false): the check box sets IN_OUT or DISABLED.
        let mut b = load(&e.nbt);
        let Some(i) = find(&b, base) else { return };
        if !face_shown(&b[i], d) {
            return;
        }
        let next = if b[i].mode(d) == IN_OUT { DISABLED } else { IN_OUT };
        b[i].set_mode(d, next);
        save(&b, &mut e.nbt);
        receptors_changed(&sv.dim, pos);
        sv.mark_dirty(pos);
        if let Some(state) = sv.level.block_state(&*sv.host, pos) {
            let _ = sv.level.neighbor_changed(sv.host, step(pos, d), state);
        }
        let view = st(|s| s.view.get(&k).copied()).unwrap_or((Base::Item, None));
        fill_data(&*sv.host, &mut e.data, &b, d, view);
        sv.sync(pos);
        return;
    }
    if !(100..180).contains(&id) {
        return;
    }
    let base = TAB_BASES[((id - 100) / 20) as usize];
    let act = (id - 100) % 20;
    let mut b = load(&e.nbt);
    let Some(i) = find(&b, base) else { return };
    let c = &mut b[i];
    // Only what the face's panel has (a modified client sends anything).
    let ender = base == Base::Item || (base == Base::Fluid && c.def.tier == 2);
    let allowed = match act {
        B_INSERT | B_EXTRACT => true,
        B_COLOR_NEXT | B_COLOR_PREV => base != Base::Redstone,
        x if (B_RS..B_RS + 4).contains(&x) => base != Base::Redstone,
        _ => ender,
    };
    if !allowed || !face_shown(c, d) {
        return;
    }
    let cycle = |v: i32, by: i32| (v + by).rem_euclid(16);
    match act {
        B_INSERT | B_EXTRACT => {
            // updateConnectionMode: both IN_OUT, insert alone OUTPUT, extract alone INPUT, neither DISABLED.
            let m = c.mode(d);
            let (mut ins, mut ext) = (accepts_output(m), accepts_input(m));
            if act == B_INSERT {
                ins = !ins
            } else {
                ext = !ext
            }
            let next = match (ins, ext) {
                (true, true) => IN_OUT,
                (true, false) => OUTPUT,
                (false, true) => INPUT,
                _ => DISABLED,
            };
            if base == Base::Redstone {
                // PacketConnectionMode forces the redstone conduit's mode; the external connection follows it.
                c.force(d, next);
                if next == DISABLED {
                    c.ext &= !(1 << d);
                } else if !c.has_conn(d) {
                    c.ext |= 1 << d;
                }
            } else {
                c.set_mode(d, next);
            }
        }
        x if (B_RS..B_RS + 4).contains(&x) => {
            let key = if base == Base::Energy { "pRsMode" } else { "extRM" };
            c.set_short(&format!("{key}.{}", DIR_NAMES[d]), x - B_RS);
        }
        B_COLOR_NEXT | B_COLOR_PREV => {
            let v = cycle(c.rs_color(d), if act == B_COLOR_NEXT { 1 } else { -1 });
            c.set_rs_color(d, v);
        }
        B_EXTRACT_CH_NEXT | B_EXTRACT_CH_PREV => {
            let v = cycle(c.in_color(d), if act == B_EXTRACT_CH_NEXT { 1 } else { -1 });
            c.set_short(&format!("inSC.{}", DIR_NAMES[d]), v);
        }
        B_INSERT_CH_NEXT | B_INSERT_CH_PREV => {
            let v = cycle(c.out_color(d), if act == B_INSERT_CH_NEXT { 1 } else { -1 });
            c.set_short(&format!("outSC.{}", DIR_NAMES[d]), v);
        }
        B_ROUND_ROBIN => {
            let v = !c.round_robin(d);
            c.set_dir_i("roundRobin", d, i32::from(v));
        }
        B_SELF_FEED => {
            let v = !c.self_feed(d);
            c.set_dir_i("selfFeed", d, i32::from(v));
        }
        B_PRIORITY_UP | B_PRIORITY_DOWN => {
            let v = c.priority(d) + if act == B_PRIORITY_UP { 1 } else { -1 };
            c.set_dir_i("priority", d, v);
        }
        _ => return,
    }
    save(&b, &mut e.nbt);
    receptors_changed(&sv.dim, pos);
    super::redstone::rs_dirty(&sv.dim, pos);
    sv.mark_dirty(pos);
    // The block beside the face hears of the change (a bank looks at its receptors again).
    if let Some(state) = sv.level.block_state(&*sv.host, pos) {
        let _ = sv.level.neighbor_changed(sv.host, step(pos, d), state);
    }
    let view = st(|s| s.view.get(&k).copied()).unwrap_or((Base::Item, None));
    fill_data(&*sv.host, &mut e.data, &b, d, view);
    sv.sync(pos);
}

// ---- The screen on the client

#[derive(Default)]
pub(crate) struct Cui {
    pos: Option<Pos>,
    tab: usize,
    /// The redstone picker open (the base type's index).
    picker: Option<usize>,
    /// The data slots as last drawn.
    data: Vec<i32>,
    /// The filter screen as last drawn: (slot, its stack, sticky mode available).
    view: Option<(usize, ItemStack, bool)>,
    gears: [bool; 2],
    empty: [bool; 3],
}

static CUI: Mutex<Option<Cui>> = Mutex::new(None);

fn cui<T>(f: impl FnOnce(&mut Cui) -> T) -> T {
    let mut g = CUI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Cui::default))
}

/// The stack in the open bundle menu's slot `k`, as the client has it.
fn client_slot(host: &dyn ClientHost, k: usize) -> Option<ItemStack> {
    host.local_player()?.container_menu(host)?.slot(host, k)?
}

fn data_base(data: &[i32]) -> Base {
    index_base(data.get(51).copied().unwrap_or(0).clamp(0, ME_TAB as i32) as usize)
}

/// The filter screen open on the client, from the data: (slot, its stack, sticky mode available).
fn filter_view(host: &dyn ClientHost, data: &[i32]) -> Option<(usize, ItemStack, bool)> {
    let v = data.get(50).copied().unwrap_or(0);
    if !(1..=2).contains(&v) {
        return None;
    }
    let k = (v - 1) as usize;
    let s = client_slot(host, k)?;
    Some((k, s, data_base(data) == Base::Item && k == 0))
}

const GEARS: [[f32; 4]; 2] = [[22.0, 92.0, 16.0, 16.0], [112.0, 92.0, 16.0, 16.0]];
const ICON_GEAR_LIGHT: [f32; 2] = [16.0, 224.0];

/// updateFilterButtons: a gear beside each filter slot that holds a filter with a screen.
fn gear_shown(host: &dyn ClientHost, data: &[i32], k: usize) -> bool {
    data.get(52).copied().unwrap_or(0) & (1 << k) != 0 && client_slot(host, k).is_some_and(|s| has_filter_screen(data_base(data), &s))
}

/// The tabs shown, by getGuiPanelTabOrder (item 0, fluid 1, redstone 2, energy 3): the types' data indices.
fn tabs(data: &[i32]) -> Vec<usize> {
    let mut t: Vec<usize> = [0usize, 1, 3, 2].into_iter().filter(|t| data.get(2 + t * 10).copied().unwrap_or(0) != 0).collect();
    // MEConduit.getGuiPanelTabOrder: 6, DataConduit's 8, after the others.
    for (tab, at) in [(ME_TAB, D_ME), (DATA_TAB, D_DATA)] {
        if data.get(at).copied().unwrap_or(0) != 0 {
            t.push(tab);
        }
    }
    t
}

/// The tab shown: the server's (data 51), kept in step with the client's choice.
fn active(host: &dyn ClientHost, data: &[i32]) -> Option<usize> {
    let pos = host.screen_pos();
    let t = tabs(data);
    let server = data.get(51).copied().unwrap_or(0).clamp(0, ME_TAB as i32) as usize;
    cui(|u| {
        if u.pos != pos {
            *u = Cui { pos, ..Cui::default() };
        }
        if let Some(i) = t.iter().position(|x| *x == server) {
            u.tab = i;
        }
        if u.tab >= t.len() {
            u.tab = 0;
        }
        t.get(u.tab).copied()
    })
}

/// IconEIO, on widgetsv2.
const TAB_ICONS: [[f32; 2]; 6] = [[16.0, 128.0], [0.0, 128.0], [0.0, 112.0], [16.0, 112.0], [128.0, 112.0], [32.0, 128.0]];
const ICON_ROUND_ROBIN: [f32; 2] = [64.0, 240.0];
const ICON_ROUND_ROBIN_OFF: [f32; 2] = [80.0, 240.0];
const ICON_LOOP: [f32; 2] = [80.0, 176.0];
const ICON_LOOP_OFF: [f32; 2] = [96.0, 176.0];
/// EnderWidget, on EnderCore's widgets.
const BUTTON_CHECKED: [f32; 2] = [112.0, 208.0];

// Where each panel puts its buttons (BaseSettingsPanel: leftColumn 22, rightColumn 112, customTop 27).
const CHECK_INSERT: [f32; 4] = [22.0, 6.0, 16.0, 16.0];
const CHECK_EXTRACT: [f32; 4] = [112.0, 6.0, 16.0, 16.0];
const ITEM_INSERT_CH: [f32; 4] = [22.0, 27.0, 16.0, 16.0];
const ITEM_EXTRACT_CH: [f32; 4] = [112.0, 27.0, 16.0, 16.0];
const ITEM_RR: [f32; 4] = [132.0, 27.0, 16.0, 16.0];
const ITEM_LOOP: [f32; 4] = [152.0, 27.0, 16.0, 16.0];
const ITEM_RS: [f32; 4] = [112.0, 49.0, 16.0, 16.0];
const ITEM_COLOR: [f32; 4] = [132.0, 49.0, 16.0, 16.0];
const ITEM_PRI_UP: [f32; 4] = [87.0, 49.0, 8.0, 8.0];
const ITEM_PRI_DOWN: [f32; 4] = [87.0, 57.0, 8.0, 8.0];
/// PowerSettings, and LiquidSettings of the normal and pressurized conduits: the redstone mode at (rightColumn,
/// customTop), its colour 20 right of it.
const RS_TOP: [f32; 4] = [112.0, 27.0, 16.0, 16.0];
const COLOR_TOP: [f32; 4] = [132.0, 27.0, 16.0, 16.0];
/// renderCustomOptions: the priority field (BUTTON_DOWN stretched to 32 x 16), "Priority" and the value at y 54.
const PRI_FIELD: [f32; 4] = [56.0, 24.0, 32.0, 16.0];
const PRI_TEXT_Y: f32 = 54.0;
/// BaseSettingsPanel's tooltips over the empty slots and the function upgrade's INFO FakeButton.
const TIP_SLOTS: [[f32; 4]; 3] = [[22.0, 70.0, 18.0, 18.0], [112.0, 70.0, 18.0, 18.0], [130.0, 70.0, 18.0, 18.0]];
const INFO: [f32; 4] = [131.0, 92.0, 16.0, 16.0];
const ICON_INFO: [f32; 2] = [64.0, 144.0];

/// One tab's panel: which settings class draws it and what that class has.
#[derive(Clone, Copy)]
pub(crate) struct Panel {
    rs: Option<([f32; 4], [f32; 4])>,
    ender: bool,
    filters: bool,
    upgrades: bool,
    texture: &'static str,
}

fn panel(t: usize, fluid_tier: i32) -> Panel {
    let full = Panel { rs: Some((ITEM_RS, ITEM_COLOR)), ender: true, filters: true, upgrades: true, texture: "enderio:gui/40/filter_upgrade_settings" };
    match t {
        0 => full,
        1 if fluid_tier == 2 => full,
        1 | 2 => Panel { rs: Some((RS_TOP, COLOR_TOP)), ender: false, filters: false, upgrades: false, texture: "enderio:gui/40/in_out_settings" },
        _ => Panel { rs: None, ender: false, filters: true, upgrades: false, texture: "enderio:gui/40/filter_settings" },
    }
}

/// The signal colour button shows only for ON and OFF.
fn color_shown(data: &[i32], t: usize) -> bool {
    matches!(data.get(2 + t * 10 + 2).copied(), Some(1 | 2))
}

fn panel_of(data: &[i32], t: usize) -> Panel {
    panel(t, data.get(53).copied().unwrap_or(0))
}

fn tab_rect(i: usize) -> [f32; 4] {
    [GUI_W - 3.0, 4.0 + 24.0 * i as f32, 24.0, 24.0]
}

/// createGhostSlots: the items drawn greyed in an empty slot, one a second (GhostBackgroundItemSlot).
fn ghost_items(t: usize, fluid_tier: i32, k: usize) -> &'static [&'static str] {
    use super::signal_filters::ITEMS as RS;
    const ITEM: [&str; 1] = ["enderio:basic_item_filter"];
    const FLUID: [&str; 1] = [filters::FLUID_FILTER];
    const UPGRADES: [&str; 2] = [SPEED_UPGRADE, SPEED_DOWNGRADE];
    const RS_IN: [&str; 2] = [RS[10], RS[9]];
    const RS_OUT: [&str; 8] = [RS[0], RS[2], RS[3], RS[6], RS[1], RS[7], RS[5], RS[4]];
    match (t, k) {
        (0, 0 | 1) => &ITEM,
        (1, 0 | 1) if fluid_tier == 2 => &FLUID,
        (0, 2) => &UPGRADES,
        (1, 2) if fluid_tier == 2 => &UPGRADES,
        (3, 0) => &RS_IN,
        (3, 1) => &RS_OUT,
        _ => &[],
    }
}

fn check(draw: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], on: bool, mouse: [f32; 2]) {
    ui::button(draw, o, r, false, mouse);
    if on {
        ui::ec(draw, o, [r[0], r[1]], [BUTTON_CHECKED[0], BUTTON_CHECKED[1], 16.0, 16.0]);
    }
}

pub(crate) fn draw(host: &dyn ClientHost, data: &[i32], draw: &mut dyn DrawContext, o: [f32; 2]) {
    if data.len() < 64 {
        return;
    }
    let mouse = ui::mouse();
    let Some(t) = active(host, data) else { return };
    let view = filter_view(host, data);
    cui(|u| {
        u.data = data.to_vec();
        u.view = view.clone();
    });
    if let Some((_, stack, sticky_ok)) = view {
        if data_base(data) == Base::Redstone {
            super::signal_filters::draw(host, draw, o, &stack);
        } else {
            filters::draw(host, draw, o, &stack, sticky_ok);
        }
        return;
    }
    if let Some((_, _, at, _, _)) = simple_of_tab(t) {
        draw_simple_tab(host, data, at, draw, o, mouse);
        return;
    }
    let at = 2 + t * 10;
    let p = panel_of(data, t);
    ui::spr(draw, p.texture, o, [0.0, 0.0], [0.0, 0.0, GUI_W, GUI_H]);
    // The ghost backgrounds of the empty slots the tab shows, greyed by the background at 0.75.
    let second = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as usize;
    for k in 0..3 {
        let items = ghost_items(t, data[53], k);
        if items.is_empty() || data[52] & (1 << k) == 0 || client_slot(host, k).is_some() {
            continue;
        }
        let s = SLOTS[k];
        if let Some(st) = new_stack(items[second % items.len()], 1) {
            draw.item_stack(&st, [o[0] + s[0], o[1] + s[1]], 16.0);
        }
        ui::spr_alpha(draw, p.texture, o, s, [s[0], s[1], 16.0, 16.0], 0.75);
    }
    let gears = [gear_shown(host, data, 0), gear_shown(host, data, 1)];
    let empty: [bool; 3] = std::array::from_fn(|k| client_slot(host, k).is_none());
    cui(|u| {
        u.gears = gears;
        u.empty = empty;
    });
    for k in 0..2 {
        if gears[k] {
            ui::button(draw, o, GEARS[k], false, mouse);
            ui::icon(draw, o, [GEARS[k][0], GEARS[k][1]], ICON_GEAR_LIGHT, [16.0, 16.0], [16.0, 16.0]);
        }
    }
    if t == 3 {
        super::signal_filters::draw_panel(host, draw, o, data, mouse);
    }
    draw_tabs(data, draw, o);
    let gray = 0xFF40_4040;
    let m = data[at + 1].clamp(0, 4) as u8;
    let (insert, extract) = if t == 3 {
        (ui::lang(host, "enderio.gui.redstone_conduit_input_mode", "Input"), ui::lang(host, "enderio.gui.redstone_conduit_output_mode", "Output"))
    } else {
        (ui::lang(host, "enderio.gui.conduit_insert_mode", "Insert"), ui::lang(host, "enderio.gui.conduit_extract_mode", "Extract"))
    };
    ui::text(draw, &insert, o[0] + 42.0, o[1] + 10.0, gray, false);
    ui::text(draw, &extract, o[0] + 134.0, o[1] + 10.0, gray, false);
    check(draw, o, CHECK_INSERT, accepts_output(m), mouse);
    check(draw, o, CHECK_EXTRACT, accepts_input(m), mouse);
    if p.upgrades {
        ui::icon(draw, o, [INFO[0], INFO[1]], ICON_INFO, [16.0, 16.0], [16.0, 16.0]);
    }
    if let Some((rs, col)) = p.rs {
        ui::button(draw, o, rs, false, mouse);
        ui::icon(draw, o, [rs[0], rs[1]], ui::ICON_RS[data[at + 2].clamp(0, 3) as usize], [16.0, 16.0], [16.0, 16.0]);
        if color_shown(data, t) {
            ui::color_button(draw, o, col, data[at + 3], mouse);
        }
    }
    if p.ender {
        ui::color_button(draw, o, ITEM_INSERT_CH, data[at + 5], mouse);
        ui::color_button(draw, o, ITEM_EXTRACT_CH, data[at + 4], mouse);
        for (r, on, a, b) in [(ITEM_RR, data[at + 7] != 0, ICON_ROUND_ROBIN, ICON_ROUND_ROBIN_OFF), (ITEM_LOOP, data[at + 8] != 0, ICON_LOOP, ICON_LOOP_OFF)] {
            ui::button(draw, o, r, false, mouse);
            ui::icon(draw, o, [r[0], r[1]], if on { a } else { b }, [16.0, 16.0], [16.0, 16.0]);
        }
        ui::ec_stretch(draw, o, [48.0, 208.0, 16.0, 16.0], PRI_FIELD);
        for (r, uv) in [(ITEM_PRI_UP, [208.0, 32.0]), (ITEM_PRI_DOWN, [208.0, 40.0])] {
            let hover = ui::inside(r, mouse);
            ui::ec(draw, o, [r[0], r[1]], [uv[0], uv[1] + if hover { 16.0 } else { 0.0 }, 8.0, 8.0]);
        }
        let pri = i32::from(data[at + 6] as i16).to_string();
        let label = ui::lang(host, "enderio.gui.priority", "Priority");
        ui::text(draw, &label, o[0] + 22.0, o[1] + PRI_TEXT_Y, 0xFF00_0000, false);
        let w = draw.text_width(&pri);
        ui::text(draw, &pri, o[0] + PRI_FIELD[0] + PRI_FIELD[2] - w - 5.0, o[1] + PRI_TEXT_Y, 0xFF00_0000, false);
    }
    if let Some(pk) = cui(|u| u.picker) {
        if let (true, Some((rs, _))) = (pk == t, p.rs) {
            ui::draw_picker(draw, o, rs, data[at + 2]);
        }
    }
}

/// renderStdTab: each tab at (xSize - 3, 4 + 24 x n).
fn draw_tabs(data: &[i32], draw: &mut dyn DrawContext, o: [f32; 2]) {
    let cur = cui(|u| u.tab);
    for (i, tt) in tabs(data).into_iter().enumerate() {
        let r = tab_rect(i);
        let on = i == cur;
        let bx = if on { 0.0 } else { 3.0 };
        let w = 24.0 - 3.0 - bx;
        ui::icon(draw, o, [r[0] + bx, r[1]], [208.0 + bx, 48.0], [w, 24.0], [w, 24.0]);
        ui::icon(draw, o, [r[0] + bx, r[1]], [208.0 + bx, 24.0], [w, 24.0], [w, 24.0]);
        ui::icon(draw, o, [r[0] + 3.0, r[1]], [208.0 + 48.0 - 21.0, 0.0], [21.0, 24.0], [21.0, 24.0]);
        ui::icon(draw, o, [r[0] + 4.0, r[1] + 4.0], TAB_ICONS[tt], [16.0, 16.0], [16.0, 16.0]);
    }
}

/// DataSettings and MESettings: BaseSettingsPanel without in / out modes (simple_settings): the enabled check box and
/// its heading (Java reads both headings from the enabled key; the disabled one here says "Disabled"). `at`: the
/// conduit's data index.
fn draw_simple_tab(host: &dyn ClientHost, data: &[i32], at: usize, draw: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    ui::spr(draw, "enderio:gui/40/simple_settings", o, [0.0, 0.0], [0.0, 0.0, GUI_W, GUI_H]);
    draw_tabs(data, draw, o);
    let on = data[at + 1].clamp(0, 4) as u8 == IN_OUT;
    let heading = if on {
        ui::lang(host, "enderio.gui.conduit_enabled_mode", "Enabled")
    } else {
        ui::lang(host, "enderio.gui.conduit_disabled_mode", "Disabled")
    };
    ui::text(draw, &heading, o[0] + 42.0, o[1] + 10.0, 0xFF40_4040, false);
    check(draw, o, CHECK_INSERT, on, mouse);
}

pub(crate) fn tooltip(host: &dyn ClientHost, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    ui::set_mouse(at);
    if data.len() < 64 || cui(|u| u.picker.is_some()) {
        return;
    }
    if let Some((_, stack, sticky_ok)) = cui(|u| u.view.clone()).filter(|_| data[50] != 0) {
        if data_base(data) == Base::Redstone {
            super::signal_filters::tooltip(host, &stack, at, lines);
        } else {
            filters::tooltip(host, &stack, sticky_ok, at, lines);
        }
        return;
    }
    let gears = cui(|u| u.gears);
    if GEARS.iter().enumerate().any(|(k, r)| gears[k] && ui::inside(*r, at)) {
        lines.push(ui::lang(host, "enderio.gui.edit_item_filter", "Edit Filter Settings"));
        return;
    }
    if data_base(data) == Base::Redstone {
        super::signal_filters::panel_tooltip(host, data, at, lines);
    }
    let Some(t) = cui(|u| tabs(data).get(u.tab).copied()) else { return };
    if simple_of_tab(t).is_some() {
        return;
    }
    let i = 2 + t * 10;
    let l = |k: &str, e: &str| ui::lang(host, k, e);
    let color_name = |c: i32| {
        let n = COLOR_NAMES[c.clamp(0, 15) as usize];
        l(&format!("enderio.color.{n}"), n)
    };
    let p = panel_of(data, t);
    let rs = p.rs.filter(|(r, _)| ui::inside(*r, at)).is_some();
    let col = color_shown(data, t) && p.rs.filter(|(_, c)| ui::inside(*c, at)).is_some();
    let empty_tip = |k: usize| ui::inside(TIP_SLOTS[k], at) && data[52] & (1 << k) != 0 && cui(|u| u.empty[k]);
    if rs {
        let m = data[i + 2].clamp(0, 3) as usize;
        let key = ["ignore", "on", "off", "never"][m];
        let english = ["Always active", "Active with signal", "Active without signal", "Never active"][m];
        lines.push(l("enderio.gui.tooltip.redstoneControlMode", "Redstone Mode"));
        lines.push(l(&format!("enderio.gui.tooltip.redstoneControlMode.{key}"), english));
    } else if col {
        lines.push(l("enderio.gui.signal_color", "Signal Color"));
        lines.push(color_name(data[i + 3]));
    } else if p.ender && ui::inside(ITEM_INSERT_CH, at) {
        lines.push(l("enderio.gui.conduit_channel", "Channel"));
        lines.push(color_name(data[i + 5]));
    } else if p.ender && ui::inside(ITEM_EXTRACT_CH, at) {
        lines.push(l("enderio.gui.conduit_channel", "Channel"));
        lines.push(color_name(data[i + 4]));
    } else if p.ender && ui::inside(ITEM_RR, at) {
        lines.push(if data[i + 7] != 0 { l("enderio.gui.round_robin_enabled", "Round Robin Enabled") } else { l("enderio.gui.round_robin_disabled", "Round Robin Disabled") });
    } else if p.ender && ui::inside(ITEM_LOOP, at) {
        lines.push(if data[i + 8] != 0 { l("enderio.gui.self_feed_enabled", "Self Feed Enabled") } else { l("enderio.gui.self_feed_disabled", "Self Feed Disabled") });
    } else if p.upgrades && ui::inside(INFO, at) {
        if t == 0 {
            lines.push(l("enderio.gui.item_function_upgrade.details", "Effective speed:"));
            lines.push(l("enderio.gui.item_function_upgrade.details2", "%s item(s) per operation").replacen("%s", &data[i + 9].to_string(), 1));
        } else {
            let pct = data[i + 9];
            let mb = l("enderio.fluid.millibucket.format", "%s mB").replacen("%s", &(2 * pct).to_string(), 1);
            lines.push(l("enderio.gui.liquid_function_upgrade.details", "Effective speed:"));
            lines.push(l("enderio.gui.liquid_function_upgrade.details2", "%s %% / %s per operation").replacen("%s", &pct.to_string(), 1).replacen("%s", &mb, 1).replace("%%", "%"));
        }
    } else if p.filters && (empty_tip(0) || empty_tip(1)) {
        lines.push(l("enderio.gui.item_filter_upgrade", "Filter Upgrade"));
    } else if p.upgrades && empty_tip(2) {
        lines.push(l("enderio.gui.item_function_upgrade", "Function Upgrade"));
        lines.push(l("enderio.gui.item_function_upgrade2", "Max Speed Upgrades is 15"));
        lines.push(l("enderio.gui.item_function_upgrade3", "Max Speed Downgrades is 3"));
    }
}

/// The wheel on the settings screen: over an open filter screen's ghost slot (GuiContainerBase.mouseWheel), a request
/// the server checks like a click. True when the wheel was used.
pub(crate) fn scrolled(by: f64) -> bool {
    if by == 0.0 {
        return false;
    }
    let Some((k, stack)) = cui(|u| (u.data.len() >= 64 && u.data[50] != 0 && data_base(&u.data) != Base::Redstone).then(|| u.view.clone()).flatten()).map(|(k, s, _)| (k, s)) else {
        return false;
    };
    match filters::wheel_press(&stack, ui::mouse(), by > 0.0) {
        Some(a) if a >= 0 => ui::send_button(B_FILTER + 200 * k as i32 + a),
        Some(_) => {}
        None => return false,
    }
    true
}

/// `screen_click`: a tab, the check boxes, the panel's buttons; each change goes to the server as a menu button.
pub(crate) fn click(host: &dyn ClientHost, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    ui::read_modifiers(host);
    if data.len() < 64 {
        return None;
    }
    let ts = tabs(data);
    let t = active(host, data)?;
    if let Some((k, stack, sticky_ok)) = cui(|u| u.view.clone()).filter(|_| data[50] != 0) {
        let hit = if data_base(data) == Base::Redstone { super::signal_filters::press(&stack, at, right) } else { filters::press(host, &stack, sticky_ok, at, right) };
        return match hit {
            Some(A_CLOSE) => Some(B_FILTER_CLOSE),
            Some(a) if a >= 0 => Some(B_FILTER + 200 * k as i32 + a),
            Some(_) => Some(B_NOOP),
            None => None,
        };
    }
    for k in 0..2 {
        if !right && ui::inside(GEARS[k], at) && gear_shown(host, data, k) {
            return Some(B_GEAR + k as i32);
        }
    }
    if t == 3 {
        if let Some(id) = super::signal_filters::panel_press(at, right) {
            return Some(id);
        }
    }
    let id = |k: i32| Some(100 + 20 * t as i32 + k);
    let pan = panel_of(data, t);
    if let Some(p) = cui(|u| u.picker) {
        cui(|u| u.picker = None);
        if let Some((btn, _)) = panel_of(data, p).rs {
            let cur = data[2 + p * 10 + 2];
            if ui::inside(ui::picker_bounds(btn, cur), at) {
                if !right {
                    if let Some(i) = ui::picker_cell(btn, cur, at) {
                        return Some(100 + 20 * p as i32 + B_RS + i);
                    }
                }
                return Some(B_NOOP);
            }
        }
    }
    for i in 0..ts.len() {
        if ui::inside(tab_rect(i), at) && !right {
            cui(|u| u.tab = i);
            // The server's slots follow the tab (setInOutSlotsVisible).
            return Some(simple_of_tab(ts[i]).map_or(B_TAB + ts[i] as i32, |x| x.3));
        }
    }
    if let Some((_, _, _, _, enable)) = simple_of_tab(t) {
        return (!right && ui::inside(CHECK_INSERT, at)).then_some(enable);
    }
    let step_by = |next: i32, prev: i32| if right { prev } else { next };
    if !right && ui::inside(CHECK_INSERT, at) {
        id(B_INSERT)
    } else if !right && ui::inside(CHECK_EXTRACT, at) {
        id(B_EXTRACT)
    } else if pan.rs.is_some_and(|(r, _)| ui::inside(r, at)) {
        cui(|u| u.picker = Some(t));
        Some(B_NOOP)
    } else if color_shown(data, t) && pan.rs.is_some_and(|(_, c)| ui::inside(c, at)) {
        id(step_by(B_COLOR_NEXT, B_COLOR_PREV))
    } else if pan.ender && ui::inside(ITEM_INSERT_CH, at) {
        id(step_by(B_INSERT_CH_NEXT, B_INSERT_CH_PREV))
    } else if pan.ender && ui::inside(ITEM_EXTRACT_CH, at) {
        id(step_by(B_EXTRACT_CH_NEXT, B_EXTRACT_CH_PREV))
    } else if pan.ender && !right && ui::inside(ITEM_RR, at) {
        id(B_ROUND_ROBIN)
    } else if pan.ender && !right && ui::inside(ITEM_LOOP, at) {
        id(B_SELF_FEED)
    } else if pan.ender && !right && ui::inside(ITEM_PRI_UP, at) {
        id(B_PRIORITY_UP)
    } else if pan.ender && !right && ui::inside(ITEM_PRI_DOWN, at) {
        id(B_PRIORITY_DOWN)
    } else {
        None
    }
}

/// The screen closed: the client's state goes, so the next one starts fresh.
pub(crate) fn closed() {
    *CUI.lock().unwrap_or_else(|e| e.into_inner()) = None;
    filters::reset_client();
}
