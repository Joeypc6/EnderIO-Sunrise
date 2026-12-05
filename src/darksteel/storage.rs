//! The armour inventory (base/item/darksteel/upgrade/storage: StorageUpgrade, StorageCap, StorageContainer,
//! StorageGui, PacketOpenInventory, SlotEncoder): each worn piece with an inventory upgrade holds a chest of its own,
//! columns by slot (boots 3, leggings 5, chestplate 9, helmet 1) and rows by level (2, 4, 6), opened with the
//! `inventory` key.
//!
//! The screen is a blockless mod menu (`enderio:armor_inventory`, 54 slots, no owned storage) showing the active
//! piece's slots at Java's places on inventory_<cols>x<rows>.png; every click is the server's, which reads and writes
//! the piece's own `inv` (ItemStackHandler's `Items` / `Size`) in place. Containers (shulker boxes, bundles: items
//! that hold items) and stacks over 1337 bytes are refused, as StorageCap.insertItem refuses them. A tab is a menu
//! button; the menu reopens on the new piece. The menu closes when a piece it shows is taken off.

use super::energy;
use crate::config::{self, k};
use super::*;
use crate::util::*;
use mod_api::*;
use crate::ui::{inside, spr};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const MENU: &str = "enderio:armor_inventory";
pub(crate) const SLOTS: usize = 54;
const INV: &str = "inv";
/// DarkSteelConfig.slotLimitBytes.
/// DarkSteelConfig.inventoryUpgradeSlotLimitBytes, read at each use.
fn slot_limit_bytes() -> usize {
    config::i32(k::INVENTORY_SLOT_LIMIT_BYTES).max(0) as usize
}
const PICKUP: i32 = 0;
const QUICK_MOVE: i32 = 1;
const W: f32 = 176.0;
const H: f32 = 206.0;
/// StorageUpgrade.ARMOR: the tabs' order.
const ARMOR: [EquipmentSlot; 4] = [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet];

/// StorageUpgrade.cols.
pub(crate) fn cols(slot: EquipmentSlot) -> usize {
    let key = match slot {
        EquipmentSlot::Feet => k::INVENTORY_COLUMNS_FEET,
        EquipmentSlot::Legs => k::INVENTORY_COLUMNS_LEGS,
        EquipmentSlot::Chest => k::INVENTORY_COLUMNS_BODY,
        _ => k::INVENTORY_COLUMNS_HEAD,
    };
    parse_cols(&config::text(key))
}

/// DarkSteelConfig's `ColumnsEnum` (COL1, COL3, COL5, COL7, COL9) as the number of columns; anything else is 1.
fn parse_cols(name: &str) -> usize {
    match name.trim().to_ascii_uppercase().as_str() {
        "COL3" => 3,
        "COL5" => 5,
        "COL7" => 7,
        "COL9" => 9,
        _ => 1,
    }
}

/// DarkSteelConfig.inventoryUpgradeRows1..3 by level.
fn rows(level: i32) -> usize {
    let key = [k::INVENTORY_ROWS1, k::INVENTORY_ROWS2, k::INVENTORY_ROWS3][level.clamp(0, 2) as usize];
    config::i32(key).max(1) as usize
}

/// StorageUpgrade.slots: columns x DarkSteelConfig.inventoryUpgradeRows (2, 4, 6) by level; none without the upgrade.
pub(crate) fn size(slot: EquipmentSlot, level: Option<i32>) -> usize {
    match level {
        Some(l) => (cols(slot) * rows(l)).min(SLOTS),
        None => 0,
    }
}

/// StorageContainer.addSlots: slot `i` of a piece with `cols` columns, centred.
pub(crate) fn slot_pos(i: usize, cols: usize) -> [f32; 2] {
    let xoff = (9 - cols) / 2;
    [8.0 + 18.0 * (i % cols + xoff) as f32, 10.0 + 18.0 * (i / cols) as f32]
}

fn worn(host: &dyn Host, p: PlayerRef, slot: EquipmentSlot) -> Option<ItemStack> {
    LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten().filter(|s| item_of(s).is_some())
}

fn piece_size(host: &dyn Host, p: PlayerRef, slot: EquipmentSlot) -> usize {
    size(slot, worn(host, p, slot).and_then(|s| level_of(&s, U::Inv)))
}

/// The piece's contents (`inv`: `Items` with `Slot`), `n` long.
fn contents(host: &dyn Host, s: &ItemStack, n: usize) -> Vec<Option<ItemStack>> {
    let mut out = vec![None; n];
    let Some(c) = custom_data(s) else { return out };
    let Some(inv) = gc(&c, INV) else { return out };
    for t in glist(inv, "Items") {
        let Tag::Compound(e) = t else { continue };
        let i = gi(e, "Slot", -1);
        if i >= 0 && (i as usize) < n {
            out[i as usize] = stack_from_nbt(host, e);
        }
    }
    out
}

fn write_contents(host: &dyn Host, s: &mut ItemStack, items: &[Option<ItemStack>]) {
    let mut c = custom_data(s).unwrap_or_default();
    let mut list = Vec::new();
    for (i, x) in items.iter().enumerate() {
        if let Some(x) = x {
            let mut e = stack_to_nbt(host, x);
            si(&mut e, "Slot", i as i32);
            list.push(Tag::Compound(e));
        }
    }
    let mut inv = Compound::new();
    inv.insert(js("Items"), Tag::List(list));
    si(&mut inv, "Size", items.len() as i32);
    sc(&mut c, INV, inv);
    set_custom_data(s, c);
}

/// StorageCap.insertItem's refusals: an item that holds items, or one too big to send.
fn refused(host: &dyn Host, x: &ItemStack) -> Option<&'static str> {
    if component(x, "minecraft:container").is_some() || component(x, "minecraft:bundle_contents").is_some() || item_of(x).is_some_and(|_| has_kind(x, U::Inv)) {
        return Some("enderio.darksteel.upgrade.inv.container");
    }
    if format!("{:?}", stack_to_nbt(host, x)).len() > slot_limit_bytes() {
        return Some("enderio.darksteel.upgrade.inv.big");
    }
    None
}

// ---- Sessions

#[derive(Clone)]
struct Session {
    tab: EquipmentSlot,
    /// The pieces as they were when it opened (isStillConnectedToPlayer: the same item in the slot).
    pieces: Vec<(EquipmentSlot, ItemKey)>,
    reopening: bool,
}

#[derive(Default)]
struct Server {
    sessions: HashMap<u128, Session>,
    buttons: Vec<(u128, i32)>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn sv<T>(f: impl FnOnce(&mut Server) -> T) -> T {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

/// PacketOpenInventory: the worn pieces with storage, the chestplate's tab first; else "No armor with inventory
/// equipped".
pub(crate) fn open(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(uuid) = p.entity().uuid(host) else { return };
    let pieces: Vec<(EquipmentSlot, ItemKey)> =
        ARMOR.iter().filter(|s| piece_size(&*host, p, **s) > 0).filter_map(|s| worn(&*host, p, *s).map(|x| (*s, x.item()))).collect();
    if pieces.is_empty() {
        let _ = p.action_bar(host, Text::translate("enderio.keybind.inventory.none_equipped", Vec::new()));
        return;
    }
    // setInitialTab: the chest's if it has slots, else the last one found.
    let tab = if pieces.iter().any(|(s, _)| *s == EquipmentSlot::Chest) { EquipmentSlot::Chest } else { pieces[pieces.len() - 1].0 };
    sv(|v| v.sessions.insert(uuid, Session { tab, pieces, reopening: false }));
    show(host, p, uuid, false);
}

fn tab_order(s: EquipmentSlot) -> u8 {
    ARMOR.iter().position(|x| *x == s).unwrap_or(0) as u8
}

fn show(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, in_place: bool) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(key) = host.menu_keys().into_iter().find(|k| k.id(&*host).is_some_and(|n| n.as_str() == MENU)) else { return };
    let n = piece_size(&*host, p, s.tab);
    let mut request = ModMenuOpen::new(key, Text::translate("enderio.darksteel.upgrades.gui.storage", Vec::new()));
    let mut extra = vec![tab_order(s.tab), cols(s.tab) as u8, n as u8, s.pieces.len() as u8];
    extra.extend(s.pieces.iter().map(|(sl, _)| tab_order(*sl)));
    request.extra = extra;
    request.data = Vec::new();
    if in_place {
        request.replace = MenuReplace::InPlace;
        sv(|v| v.sessions.get_mut(&uuid).map(|x| x.reopening = true));
    }
    let opened = matches!(p.open_mod_menu(host, request), Ok(Some(_)));
    sv(|v| {
        if opened {
            if let Some(x) = v.sessions.get_mut(&uuid) {
                x.reopening = false;
            }
        } else if !in_place {
            v.sessions.remove(&uuid);
        }
    });
    refresh(host, p, uuid);
}

fn the_menu(host: &dyn Host, p: PlayerRef) -> Option<MenuRef> {
    p.container_menu(host).filter(|m| m.kind(host).flatten().as_deref() == Some(MENU))
}

fn refresh(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(menu) = the_menu(&*host, p) else { return };
    let n = piece_size(&*host, p, s.tab);
    let mut items = worn(&*host, p, s.tab).map(|x| contents(&*host, &x, n)).unwrap_or_default();
    items.resize(SLOTS, None);
    let _ = menu.set_items(host, items);
}

fn edit_piece(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, slot: EquipmentSlot, f: impl FnOnce(&dyn Host, &mut Vec<Option<ItemStack>>)) -> bool {
    let n = piece_size(&*host, p, slot);
    let Some(piece) = worn(&*host, p, slot) else { return false };
    let mut items = contents(&*host, &piece, n);
    f(&*host, &mut items);
    let mut probe = piece.clone();
    write_contents(&*host, &mut probe, &items);
    let inv = custom_data(&probe).and_then(|c| gc(&c, INV).cloned());
    let Some(place) = energy::place_of(&*host, p, uuid, slot) else { return false };
    energy::edit_place(host, &place, |st| {
        let mut c = custom_data(st).unwrap_or_default();
        if let Some(i) = inv {
            sc(&mut c, INV, i);
        }
        set_custom_data(st, c);
    })
}

pub(crate) struct StorageMenu;

#[mod_api::sunrise_part]
impl MenuPart for StorageMenu {
    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent<'_>) -> Flow {
        ensure_ids(&*host);
        clicked(host, event)
    }

    fn menu_removed(&self, _host: &mut dyn ServerHost, event: &mut MenuRemovedEvent<'_>) {
        let uuid = event.uuid;
        sv(|v| {
            if v.sessions.get(&uuid).is_some_and(|s| !s.reopening) {
                v.sessions.remove(&uuid);
            }
        });
    }

    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        let (player, id) = (event.context.player, event.context.id);
        sv(|v| v.buttons.push((player, id)));
    }
}

fn set_cursor(host: &mut dyn ServerHost, menu: MenuRef, v: Option<ItemStack>) -> bool {
    let cur = menu.cursor();
    host.transaction(|host, tx| {
        if let Some(old) = menu.carried(&*host).flatten() {
            let n = old.count();
            if cur.extract(host, tx, &ItemResource::of(&old), n).unwrap_or(0) != n {
                return Err(());
            }
        }
        if let Some(new) = v.as_ref() {
            let n = new.count();
            if cur.insert(host, tx, &ItemResource::of(new), n).unwrap_or(0) != n {
                return Err(());
            }
        }
        Ok(())
    })
    .is_ok()
}

fn clicked(host: &mut dyn ServerHost, event: &MenuClickedEvent<'_>) -> Flow {
    let uuid = event.uuid;
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return Flow::Cancel };
    let Some(p) = host.player(uuid) else { return Flow::Cancel };
    let Some(menu) = the_menu(&*host, p) else { return Flow::Cancel };
    if event.slot < 0 {
        return Flow::Continue;
    }
    let slot = event.slot as usize;
    let n = piece_size(&*host, p, s.tab);
    let quick = event.mode == QUICK_MOVE;
    if slot >= SLOTS {
        if !quick {
            return if matches!(event.mode, 0 | 2 | 4) { Flow::Continue } else { Flow::Cancel };
        }
        // Shift-click from the inventory: into the piece's slots, stacking first.
        let Some(x) = menu.slot(&*host, slot).flatten() else { return Flow::Cancel };
        if let Some(why) = refused(&*host, &x) {
            let _ = p.action_bar(host, Text::translate(why, Vec::new()));
            return Flow::Cancel;
        }
        let mut moved = 0;
        let max = max_stack(&*host, &x);
        edit_piece(host, p, uuid, s.tab, |_, items| {
            let mut left = x.count();
            for it in items.iter_mut().take(n) {
                if left == 0 {
                    break;
                }
                if let Some(h) = it.as_mut().filter(|h| same(h, &x)) {
                    let k = max.saturating_sub(h.count()).min(left);
                    if k > 0 {
                        let _ = h.set_count(h.count() + k);
                        left -= k;
                    }
                }
            }
            for it in items.iter_mut().take(n) {
                if left == 0 {
                    break;
                }
                if it.is_none() {
                    let k = left.min(max);
                    *it = with_count(&x, k);
                    left -= k;
                }
            }
            moved = x.count() - left;
        });
        if moved > 0 {
            let place = ItemPlace::MenuSlot { menu, slot };
            let _ = host.transaction(|host, tx| if place.extract(host, tx, &ItemResource::of(&x), moved).unwrap_or(0) == moved { Ok(()) } else { Err(()) });
        }
        refresh(host, p, uuid);
        return Flow::Cancel;
    }
    if slot >= n || (event.mode != PICKUP && !quick) {
        return Flow::Cancel;
    }
    let cursor = menu.carried(&*host).flatten();
    if let Some(c) = cursor.as_ref()
        && let Some(why) = refused(&*host, c)
    {
        let _ = p.action_bar(host, Text::translate(why, Vec::new()));
        return Flow::Cancel;
    }
    let right = event.button == 1;
    let mut new_cursor = cursor.clone();
    let mut give_back = None;
    let ok = edit_piece(host, p, uuid, s.tab, |host, items| {
        let here = items[slot].clone();
        match (here, cursor.clone()) {
            (Some(h), _) if quick => {
                items[slot] = None;
                give_back = Some(h);
            }
            (Some(h), None) => {
                let take = if right { h.count().div_ceil(2) } else { h.count() };
                items[slot] = with_count(&h, h.count() - take);
                new_cursor = with_count(&h, take);
            }
            (None, Some(c)) => {
                let k = if right { 1 } else { c.count().min(max_stack(host, &c)) };
                items[slot] = with_count(&c, k);
                new_cursor = with_count(&c, c.count() - k);
            }
            (Some(h), Some(c)) if same(&h, &c) => {
                let room = max_stack(host, &h).saturating_sub(h.count());
                let k = if right { 1 } else { c.count() }.min(room);
                items[slot] = with_count(&h, h.count() + k);
                new_cursor = with_count(&c, c.count() - k);
            }
            (Some(h), Some(c)) => {
                items[slot] = Some(c);
                new_cursor = Some(h);
            }
            (None, None) => {}
        }
    });
    if ok {
        if new_cursor != cursor {
            set_cursor(host, menu, new_cursor);
        }
        if let Some(g) = give_back
            && let Ok(Some(rest)) = p.give_stack(host, g)
        {
            let _ = p.drop_stack(host, rest, false);
        }
    }
    refresh(host, p, uuid);
    Flow::Cancel
}

pub(crate) fn tab_from_client(host: &mut dyn ServerHost, p: PlayerRef, tab: u8) {
    let Some(uuid) = p.entity().uuid(host) else { return };
    switch(host, p, uuid, tab);
}

fn switch(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, tab: u8) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(slot) = ARMOR.get(usize::from(tab)).copied() else { return };
    if s.tab == slot || !s.pieces.iter().any(|(x, _)| *x == slot) {
        return;
    }
    sv(|v| v.sessions.get_mut(&uuid).map(|x| x.tab = slot));
    show(host, p, uuid, true);
}

/// The tab buttons, and isStillConnectedToPlayer: a piece taken off (or swapped) closes the screen.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    for (uuid, id) in sv(|v| std::mem::take(&mut v.buttons)) {
        if let Some(p) = host.player(uuid)
            && let Ok(t) = u8::try_from(id)
        {
            switch(host, p, uuid, t);
        }
    }
    let open: Vec<(u128, Session)> = sv(|v| v.sessions.iter().map(|(k, s)| (*k, s.clone())).collect());
    for (uuid, s) in open {
        let Some(p) = host.player(uuid) else { continue };
        let Some(menu) = the_menu(&*host, p) else {
            if !s.reopening {
                sv(|v| v.sessions.remove(&uuid));
            }
            continue;
        };
        let gone = s.pieces.iter().any(|(slot, k)| worn(&*host, p, *slot).map(|x| x.item()) != Some(*k) || piece_size(&*host, p, *slot) == 0);
        if gone {
            let _ = menu.close_container(host);
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    r.menu_part(MENU, StorageMenu);
    let _ = r.register_menu_screen(MENU, std::sync::Arc::new(menu_screen));
}

pub(crate) fn client_tick(_host: &mut dyn ClientHost) {}

// ---- The client screen (StorageGui)

fn tab_rect(i: u8) -> [f32; 4] {
    [W - 3.0, 4.0 + 24.0 * f32::from(i), 24.0, 24.0]
}

pub(crate) fn menu_screen(_host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    let e = open.extra;
    let tab = *e.first()?;
    let cols = usize::from(*e.get(1)?).max(1);
    let n = usize::from(*e.get(2)?);
    let k = usize::from(*e.get(3)?);
    let tabs: Vec<u8> = e.get(4..4 + k)?.to_vec();
    let rows = n / cols;
    let mut slots: Vec<Option<ScreenSlot>> = vec![None; SLOTS];
    for (i, s) in slots.iter_mut().enumerate().take(n) {
        *s = Some(slot_at(slot_pos(i, cols)));
    }
    let tex = format!("enderio:gui/40/inventory_{cols}x{rows}");
    let layout = MenuScreenLayout {
        width: W,
        height: H,
        slots,
        inventory_x: 8.0,
        inventory_y: 124.0,
        own_labels: true,
        own_background: true,
        ..MenuScreenLayout::default()
    };
    let tabs_draw = tabs.clone();
    Some(
        MenuScreen::new(layout)
            .with_draw(move |host, frame, d| {
                let o = frame.origin;
                spr(d, &tex, o, [0.0, 0.0], [0.0, 0.0, W, H]);
                for t in &tabs_draw {
                    let r = tab_rect(*t);
                    let on = *t == tab;
                    let bx = if on { 0.0 } else { 3.0 };
                    let w = 24.0 - 3.0 - bx;
                    crate::ui::icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 48.0], [w, 24.0], [w, 24.0]);
                    crate::ui::icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 24.0], [w, 24.0], [w, 24.0]);
                    crate::ui::icon(d, o, [r[0] + 3.0, r[1]], [208.0 + 48.0 - 21.0, 0.0], [21.0, 24.0], [21.0, 24.0]);
                    let slot = ARMOR[usize::from(*t).min(3)];
                    if let Some(s) = host.local_player().and_then(|p| LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten()) {
                        d.item(s.item(), [o[0] + r[0] + 4.0, o[1] + r[1] + 4.0], 16.0);
                    }
                }
            })
            .with_click(move |_host, frame, _right| {
                for t in &tabs {
                    let r = tab_rect(*t);
                    if inside([r[0], r[1] - 1.0, r[2] + 1.0, r[3] + 2.0], frame.at) {
                        return (*t != tab).then_some(i32::from(*t)).or(Some(255));
                    }
                }
                None
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_places() {
        assert_eq!(size(EquipmentSlot::Chest, Some(2)), 54);
        assert_eq!(size(EquipmentSlot::Feet, Some(0)), 6);
        assert_eq!(size(EquipmentSlot::Head, Some(1)), 4);
        assert_eq!(size(EquipmentSlot::Legs, None), 0);
        // Three columns centred: they start at the fourth.
        assert_eq!(slot_pos(0, 3), [8.0 + 18.0 * 3.0, 10.0]);
        assert_eq!(slot_pos(4, 3), [8.0 + 18.0 * 4.0, 28.0]);
        assert_eq!(slot_pos(0, 9), [8.0, 10.0]);
    }

    #[test]
    fn config_defaults_match_java() {
        assert_eq!([EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head].map(cols), [3, 5, 9, 1]);
        assert_eq!((rows(0), rows(1), rows(2)), (2, 4, 6));
        assert_eq!(slot_limit_bytes(), 1337);
        assert_eq!(parse_cols("COL7"), 7);
        assert_eq!(parse_cols("nonsense"), 1);
    }
}
