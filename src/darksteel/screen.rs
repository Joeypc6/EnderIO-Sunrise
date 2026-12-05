//! The Dark Steel upgrade screen (handler/darksteel/gui: DSUContainer, DSUGui, UpgradeCap, SlotSelector,
//! AnvilSubContainer, AnvilSubGui, PacketOpenDSU) and the Dark Steel anvils (base/block/darksteel/anvil:
//! BlockDarkSteelAnvil, BlockBlackPaperAnvil, BlockBrokenAnvil).
//!
//! The screen is a blockless mod menu (`enderio:dsu`, 52 slots, no owned storage): every slot is the server's.
//! - 0..39: one per upgrade (UpgradeRegistry's order) for the tab's item: shown filled while it (or a higher level of
//!   it) is on; a click with that upgrade's enabled item adds it, an empty-handed click takes the installed one off
//!   (UpgradeCap.insertItem / extractItem, with canAddToItem and canOtherBeRemoved).
//! - 39..48: the item's nine upgrade storage slots (NbtValue.DSUINV), any upgrade item, one each.
//! - 48: the "slot item" tab's item (any Dark Steel item, given back on close).
//! - 49..52: the anvil tab's two inputs and its output (the vanilla anvil's rules, then every mod's `anvil_update`,
//!   Dark Steel repairs included; the anvil block wears as Java's: 2.4% a use, a broken Dark Steel anvil becomes the
//!   broken anvil).
//! The client draws Java's layout (dsu.png, the tabs at the right, the slots grouped by upgrade with a gap and a mark
//! at each group's head) from the positions the server worked out (`calcSlots`), sent with the opening; each slot's
//! state (shown, head, locked, blocked) is a live data value. A tab click or the rename text is a payload the server
//! checks. A tab change reopens the menu in place (a menu's slot positions are fixed when it opens).

use super::energy;
use crate::config::{self, k};
use super::*;
use crate::util::*;
use mod_api::*;
use crate::ui::{inside, spr};
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const MENU: &str = "enderio:dsu";
const TEX: &str = "enderio:gui/40/dsu";
const ANVIL_TEX: &str = "minecraft:gui/container/anvil";
const U_SLOTS: usize = 39;
const INV0: usize = 39;
const INV_N: usize = 9;
const ITEM_SLOT: usize = 48;
const A_LEFT: usize = 49;
const A_RIGHT: usize = 50;
const A_OUT: usize = 51;
pub(crate) const SLOTS: usize = 52;
/// Data values: 0..39 each upgrade slot's state, then the anvil's cost, the tabs present, the active tab.
const D_COST: usize = 39;
const D_TABS: usize = 40;
const D_TAB: usize = 41;
pub(crate) const DATA: usize = 42;
const F_SHOWN: i32 = 1;
const F_HEAD: i32 = 2;
const F_LOCKED: i32 = 4;
const F_BLOCKED: i32 = 8;
const F_VISIBLE: i32 = 16;
/// BlockConfig.dsaMaxCost, darkSteelAnvilDamageChance, dsaMaterialWorth, dsaMinDrop, dsaMaxDrop.
fn max_cost() -> i32 {
    config::i32(k::DARK_STEEL_ANVIL_MAX_COST)
}
fn damage_chance() -> f32 {
    config::f32(k::DARK_STEEL_ANVIL_DAMAGE_CHANCE)
}
fn material_worth() -> i32 {
    config::i32(k::DARK_STEEL_ANVIL_MATERIAL_WORTH)
}
fn min_drop() -> f32 {
    config::f32(k::DARK_STEEL_ANVIL_MIN_DROP)
}
fn max_drop() -> f32 {
    config::f32(k::DARK_STEEL_ANVIL_MAX_DROP)
}
const W: f32 = 176.0;
const H: f32 = 206.0;
/// ClickType's ordinals as `menu_clicked` gives them.
const PICKUP: i32 = 0;
const QUICK_MOVE: i32 = 1;

// ---- Tabs (SlotSelector)

/// The tab order: the anvil 0, the main hand 1, head 2, chest 3, legs 4, feet 5, off hand 6, the slot item 7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sel {
    Anvil,
    Slot(EquipmentSlot),
    Item,
}

impl Sel {
    pub(crate) fn order(self) -> u8 {
        match self {
            Sel::Anvil => 0,
            Sel::Slot(EquipmentSlot::MainHand) => 1,
            Sel::Slot(EquipmentSlot::Head) => 2,
            Sel::Slot(EquipmentSlot::Chest) => 3,
            Sel::Slot(EquipmentSlot::Legs) => 4,
            Sel::Slot(EquipmentSlot::Feet) => 5,
            Sel::Slot(_) => 6,
            Sel::Item => 7,
        }
    }
    fn of(order: u8) -> Sel {
        match order {
            0 => Sel::Anvil,
            1 => Sel::Slot(EquipmentSlot::MainHand),
            2 => Sel::Slot(EquipmentSlot::Head),
            3 => Sel::Slot(EquipmentSlot::Chest),
            4 => Sel::Slot(EquipmentSlot::Legs),
            5 => Sel::Slot(EquipmentSlot::Feet),
            6 => Sel::Slot(EquipmentSlot::OffHand),
            _ => Sel::Item,
        }
    }
}

const EQUIP_TABS: [EquipmentSlot; 6] =
    [EquipmentSlot::MainHand, EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet, EquipmentSlot::OffHand];

#[derive(Clone, Copy, Debug)]
struct Cap {
    sel: Sel,
    add_only: bool,
}

// ---- The upgrade slots' layout (UpgradeCap's holders, DSUContainer.calcSlots)

/// Whether an upgrade's slot shows for an item: its static rules (forSlot, callbacks, the item's kind, the levels it
/// can take) all pass (UpgradeCap.isVisible).
pub(crate) fn visible(u: &Upgrade, it: &DsItem) -> bool {
    match u.kind {
        U::Energy => it.max_level() >= u.variant,
        U::Speed => it.slot() == Some(EquipmentSlot::Legs),
        U::Jump | U::StepAssist | U::Swim => it.slot() == Some(EquipmentSlot::Feet),
        U::NightVision | U::Padding | U::Sound | U::Solar => it.slot() == Some(EquipmentSlot::Head),
        U::Glider => it.slot() == Some(EquipmentSlot::Chest),
        U::Elytra => it.slot() == Some(EquipmentSlot::Chest) && it.callbacks(U::Elytra),
        U::Travel => it.slot() == Some(EquipmentSlot::MainHand) && it.callbacks(U::Travel),
        U::Direct => it.slot() == Some(EquipmentSlot::MainHand) && (it.is_block_breaking() || it.is_weapon()),
        U::Spoon => it.callbacks(U::Spoon) && it.is_pickaxe(),
        U::Hoe => it.callbacks(U::Hoe),
        U::Anvil => !it.no_anvil(),
        U::Tnt | U::Carpet | U::Depth => it.callbacks(U::Tnt) && it.is_pickaxe(),
        U::Inv => it.is_armor(),
    }
}

/// UpgradeCap.Holder's head: the first of its id's levels.
fn is_head(i: usize) -> bool {
    i == 0 || upgrades()[i - 1].id != upgrades()[i].id
}

/// showUpgrade: this level or a higher one of the same upgrade is on.
fn shown(i: usize, root: &Compound) -> bool {
    let ups = upgrades();
    let mut j = i;
    loop {
        if ups[j].on(root) {
            return true;
        }
        if j + 1 >= ups.len() || ups[j + 1].id != ups[i].id {
            return false;
        }
        j += 1;
    }
}

/// calcSlots: (x, y, head mark) of each visible upgrade slot; a gap of 6 before each new upgrade, a new row of 24
/// past 144. The storage row is at y 90.
pub(crate) fn layout(it: &DsItem) -> Vec<Option<(f32, f32, bool)>> {
    let mut out = vec![None; U_SLOTS];
    let (mut x, mut y) = (0i32, 0i32);
    let mut first = true;
    for (i, u) in upgrades().iter().enumerate() {
        if !visible(u, it) {
            continue;
        }
        let mut head = false;
        if first {
            first = false;
        } else if is_head(i) {
            x += 6;
            head = true;
        }
        if x > 144 {
            x = 0;
            y += 24;
            head = false;
        }
        out[i] = Some(((8 + x) as f32, (10 + y) as f32, head));
        x += 18;
    }
    out
}

fn inv_pos(k: usize) -> [f32; 2] {
    [8.0 + 18.0 * k as f32, 10.0 + 90.0]
}

// ---- The storage slots on the item (NbtValue.DSUINV)

const DSUINV: &str = "dsuinv";

fn stored(host: &dyn Host, s: &ItemStack, k: usize) -> Option<ItemStack> {
    let c = custom_data(s)?;
    let inv = gc(&c, DSUINV)?;
    let n = gc(inv, &k.to_string())?;
    stack_from_nbt(host, n)
}

fn set_stored(host: &dyn Host, s: &mut ItemStack, k: usize, v: Option<ItemStack>) {
    let mut c = custom_data(s).unwrap_or_default();
    let inv = gc_mut(&mut c, DSUINV);
    match v {
        Some(v) => sc(inv, &k.to_string(), stack_to_nbt(host, &v)),
        None => rm(inv, &k.to_string()),
    }
    if gc(&c, DSUINV).is_some_and(|i| i.is_empty()) {
        rm(&mut c, DSUINV);
    }
    set_custom_data(s, c);
}

fn is_upgrade_item(s: &ItemStack) -> bool {
    sid(s) == BLANK || upgrade_by_item(sid(s)).is_some()
}

// ---- The server's sessions

#[derive(Clone)]
struct Session {
    caps: Vec<Cap>,
    tab: Sel,
    /// The anvil block opened from (dimension, pos, the block's id).
    anvil: Option<(String, Pos, String)>,
    item: Option<ItemStack>,
    left: Option<ItemStack>,
    right: Option<ItemStack>,
    name: Option<String>,
    cost: i32,
    material: i32,
    output: Option<ItemStack>,
    window: Option<i32>,
    reopening: bool,
}

#[derive(Default)]
struct Server {
    sessions: HashMap<u128, Session>,
    /// Tab buttons from the screens (menu_button has no host): applied at the server tick.
    buttons: Vec<(u128, i32)>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn sv<T>(f: impl FnOnce(&mut Server) -> T) -> T {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

fn equip(host: &dyn Host, p: PlayerRef, slot: EquipmentSlot) -> Option<ItemStack> {
    LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten()
}

fn is_upgrade_held(host: &dyn Host, p: PlayerRef, hand: Hand) -> bool {
    LivingRef::new(p.entity()).with_hand_item(host, hand, |s| s.project()).flatten().is_some_and(|s| is_upgrade_item(&s))
}

/// AnvilUpgrade.getHighestEquippedUpgrade.
fn highest_anvil(host: &dyn Host, p: PlayerRef) -> Option<i32> {
    EQUIP_TABS.iter().filter_map(|s| equip(host, p, *s)).filter_map(|s| level_of(&s, U::Anvil)).max()
}

/// DSUContainer.create: which tabs the screen has. At a Dark Steel anvil: all of them. Elsewhere by the best anvil
/// upgrade worn (Pocket: the anvil and the slot item; Mini: every equipped item; Micro: the items that carry one);
/// holding an upgrade item, the other slots' items, add-only unless they carry an anvil upgrade.
fn caps_for(host: &dyn Host, p: PlayerRef, at_anvil: bool) -> Vec<Cap> {
    let mut caps = Vec::new();
    if at_anvil {
        caps.push(Cap { sel: Sel::Anvil, add_only: false });
        caps.extend(EQUIP_TABS.iter().map(|s| Cap { sel: Sel::Slot(*s), add_only: false }));
        caps.push(Cap { sel: Sel::Item, add_only: false });
        return caps;
    }
    let best = highest_anvil(host, p);
    if best.is_some_and(|l| l >= 2) {
        caps.push(Cap { sel: Sel::Anvil, add_only: false });
    }
    if best.is_some_and(|l| l >= 1) {
        caps.extend(EQUIP_TABS.iter().map(|s| Cap { sel: Sel::Slot(*s), add_only: false }));
    } else if is_upgrade_held(host, p, Hand::Main) || is_upgrade_held(host, p, Hand::Off) {
        let skip = if is_upgrade_held(host, p, Hand::Main) { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand };
        for s in EQUIP_TABS.iter().filter(|s| **s != skip) {
            let add_only = equip(host, p, *s).and_then(|x| level_of(&x, U::Anvil)).is_none();
            caps.push(Cap { sel: Sel::Slot(*s), add_only });
        }
    } else {
        for s in EQUIP_TABS {
            if equip(host, p, s).is_some_and(|x| level_of(&x, U::Anvil).is_some()) {
                caps.push(Cap { sel: Sel::Slot(s), add_only: false });
            }
        }
    }
    if best.is_some_and(|l| l >= 2) {
        caps.push(Cap { sel: Sel::Item, add_only: false });
    }
    caps
}

/// UpgradeCap.isAvailable for an equipment tab: a Dark Steel item there with at least one upgrade slot.
fn available(host: &dyn Host, p: PlayerRef, sel: Sel, s: &Session) -> bool {
    match sel {
        Sel::Anvil => true,
        Sel::Slot(slot) => equip(host, p, slot).and_then(|x| upgradeable(&x)).is_some_and(|it| upgrades().iter().any(|u| visible(u, it))),
        Sel::Item => s.item.as_ref().and_then(upgradeable).is_some(),
    }
}

/// The tab's item (getOwner).
fn owner(host: &dyn Host, p: PlayerRef, s: &Session) -> Option<ItemStack> {
    match s.tab {
        Sel::Anvil => None,
        Sel::Slot(slot) => equip(host, p, slot).filter(|x| upgradeable(x).is_some()),
        Sel::Item => s.item.clone().filter(|x| upgradeable(x).is_some()),
    }
}

fn add_only(s: &Session) -> bool {
    s.caps.iter().find(|c| c.sel == s.tab).is_some_and(|c| c.add_only)
}

/// PacketOpenDSU / openUpgradeGui / the anvil's onBlockActivated: the screen opens on the wanted tab (an equipment
/// slot, the chestplate by default, or the anvil), when any tab has something to show; else "No upgradeable Dark
/// Steel items equipped".
pub(crate) fn open(host: &mut dyn ServerHost, p: PlayerRef, hand: Option<Hand>) {
    let tab = match hand {
        Some(Hand::Main) => Sel::Slot(EquipmentSlot::MainHand),
        Some(Hand::Off) => Sel::Slot(EquipmentSlot::OffHand),
        None => Sel::Slot(EquipmentSlot::Chest),
    };
    open_with(host, p, tab, None);
}

pub(crate) fn open_at_anvil(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, pos: Pos, block: &str) {
    open_with(host, p, Sel::Anvil, Some((level.dimension_id().to_owned(), pos, block.to_owned())));
}

fn open_with(host: &mut dyn ServerHost, p: PlayerRef, wanted: Sel, anvil: Option<(String, Pos, String)>) {
    let Some(uuid) = p.entity().uuid(host) else { return };
    let caps = caps_for(&*host, p, anvil.is_some());
    let mut s = Session { caps, tab: wanted, anvil, item: None, left: None, right: None, name: None, cost: 0, material: 0, output: None, window: None, reopening: false };
    if !s.caps.iter().any(|c| !matches!(c.sel, Sel::Slot(_)) || available(&*host, p, c.sel, &s)) {
        let _ = p.action_bar(host, Text::translate("enderio.darksteel.upgrades.gui.no_items", Vec::new()));
        return;
    }
    // setInitialTab: the anvil if wanted, else the wanted equipment slot, else the first tab with something.
    let ok = |s: &Session, sel: Sel| s.caps.iter().any(|c| c.sel == sel) && available(&*host, p, sel, s);
    if !ok(&s, wanted) {
        s.tab = s.caps.iter().map(|c| c.sel).find(|sel| ok(&s, *sel)).unwrap_or(s.caps[0].sel);
    }
    sv(|v| v.sessions.insert(uuid, s));
    show(host, p, uuid, false);
}

/// Opens (or reopens in place) the menu for the session's tab: the positions with the opening, the contents and
/// states after.
fn show(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, in_place: bool) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(key) = host.menu_keys().into_iter().find(|k| k.id(&*host).is_some_and(|n| n.as_str() == MENU)) else { return };
    let it = owner(&*host, p, &s).and_then(|x| upgradeable(&x));
    let mut extra = vec![s.tab.order(), s.caps.len() as u8];
    for c in &s.caps {
        extra.push(c.sel.order());
    }
    let lay = it.map(layout).unwrap_or_else(|| vec![None; U_SLOTS]);
    for l in &lay {
        match l {
            Some((x, y, _)) => {
                extra.push(*x as u8);
                extra.push(*y as u8);
            }
            None => {
                extra.push(255);
                extra.push(255);
            }
        }
    }
    let mut request = ModMenuOpen::new(key, Text::translate("enderio.keybind.dsu", Vec::new()));
    request.extra = extra;
    request.data = vec![0; DATA];
    if in_place {
        request.replace = MenuReplace::InPlace;
        sv(|v| {
            if let Some(x) = v.sessions.get_mut(&uuid) {
                x.reopening = true;
            }
        });
    }
    let window = match p.open_mod_menu(host, request) {
        Ok(Some(m)) => m.container_id(&*host),
        _ => {
            if !in_place {
                sv(|v| v.sessions.remove(&uuid));
            }
            return;
        }
    };
    sv(|v| {
        if let Some(x) = v.sessions.get_mut(&uuid) {
            x.window = window;
            x.reopening = false;
        }
    });
    refresh(host, p, uuid);
}

fn the_menu(host: &dyn Host, p: PlayerRef) -> Option<MenuRef> {
    p.container_menu(host).filter(|m| m.kind(host).flatten().as_deref() == Some(MENU))
}

/// The contents (the upgrades shown, the storage, the slot item, the anvil) and the slots' states sent.
fn refresh(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128) {
    let Some(mut s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(menu) = the_menu(&*host, p) else { return };
    if s.tab == Sel::Anvil {
        anvil_result(host, p, &mut s);
        sv(|v| v.sessions.insert(uuid, s.clone()));
    }
    let item = owner(&*host, p, &s);
    let root = item.as_ref().and_then(custom_data).unwrap_or_default();
    let it = item.as_ref().and_then(upgradeable);
    let locked = add_only(&s);
    let mut items: Vec<Option<ItemStack>> = vec![None; SLOTS];
    let mut data = vec![0i32; DATA];
    if let (Some(item), Some(it)) = (item.as_ref(), it) {
        let lay = layout(it);
        for (i, u) in upgrades().iter().enumerate() {
            let Some((_, _, head)) = lay[i] else { continue };
            let on = shown(i, &root);
            let mut f = F_VISIBLE;
            if on {
                f |= F_SHOWN;
                items[i] = upgrade_item(u, true);
            }
            if head {
                f |= F_HEAD;
            }
            if locked && on {
                f |= F_LOCKED;
            }
            if !on && can_add(u, item) != Check::Pass {
                f |= F_BLOCKED;
            }
            data[i] = f;
        }
        for k in 0..INV_N {
            items[INV0 + k] = stored(&*host, item, k);
        }
    }
    items[ITEM_SLOT] = s.item.clone();
    items[A_LEFT] = s.left.clone();
    items[A_RIGHT] = s.right.clone();
    items[A_OUT] = s.output.clone();
    data[D_COST] = s.cost;
    data[D_TABS] = s.caps.iter().filter(|c| !matches!(c.sel, Sel::Slot(_)) || available(&*host, p, c.sel, &s)).fold(0, |m, c| m | (1 << c.sel.order()));
    data[D_TAB] = i32::from(s.tab.order());
    let _ = menu.set_items(host, items);
    for (i, v) in data.into_iter().enumerate() {
        let _ = menu.set_data_slot(host, i, v);
    }
}

/// Writes the tab's item back where it is (its equipment slot in place, or the slot item).
fn write_owner(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, f: impl FnOnce(&mut ItemStack)) -> bool {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return false };
    match s.tab {
        Sel::Anvil => false,
        Sel::Slot(slot) => {
            let Some(place) = energy::place_of(&*host, p, uuid, slot) else { return false };
            energy::edit_place(host, &place, f)
        }
        Sel::Item => {
            let Some(mut item) = s.item.clone() else { return false };
            f(&mut item);
            sv(|v| {
                if let Some(x) = v.sessions.get_mut(&uuid) {
                    x.item = Some(item);
                }
            });
            true
        }
    }
}

fn cursor_of(host: &dyn Host, menu: MenuRef) -> Option<ItemStack> {
    menu.carried(host).flatten()
}

/// The cursor set to `v` (what was on it taken first).
fn set_cursor(host: &mut dyn ServerHost, menu: MenuRef, v: Option<ItemStack>) -> bool {
    let cur = menu.cursor();
    host.transaction(|host, tx| {
        if let Some(old) = cursor_of(&*host, menu) {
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

fn give(host: &mut dyn ServerHost, p: PlayerRef, s: ItemStack) {
    if let Ok(Some(rest)) = p.give_stack(host, s) {
        let _ = p.drop_stack(host, rest, false);
    }
}

// ---- Clicks (UpgradeCap's insert / extract, the storage, the slot item, the anvil)

pub(crate) struct DsuMenu;

#[mod_api::sunrise_part]
impl MenuPart for DsuMenu {
    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent<'_>) -> Flow {
        ensure_ids(&*host);
        clicked(host, event)
    }

    fn menu_removed(&self, host: &mut dyn ServerHost, event: &mut MenuRemovedEvent<'_>) {
        let uuid = event.uuid;
        let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
        if s.reopening || s.window.is_some_and(|w| w != event.window) {
            return;
        }
        sv(|v| v.sessions.remove(&uuid));
        // onContainerClosed: the slot item and the anvil's inputs go back.
        let Some(p) = event.player else { return };
        for x in [s.item, s.left, s.right].into_iter().flatten() {
            give(host, p, x);
        }
    }

    /// A tab clicked: applied at the server tick (this hook has no host).
    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        let (player, id) = (event.context.player, event.context.id);
        sv(|v| v.buttons.push((player, id)));
    }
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
    let quick = event.mode == QUICK_MOVE;
    if slot >= SLOTS {
        // The player's inventory: ordinary clicks; a shift-click goes into the screen (mapSlotToTargets).
        if !quick {
            return if event.mode == PICKUP || event.mode == 2 || event.mode == 4 { Flow::Continue } else { Flow::Cancel };
        }
        quick_into(host, p, uuid, menu, slot);
        refresh(host, p, uuid);
        return Flow::Cancel;
    }
    if event.mode != PICKUP && !quick {
        return Flow::Cancel;
    }
    match slot {
        s0 if s0 < U_SLOTS => upgrade_click(host, p, uuid, menu, s0, quick),
        s0 if s0 < INV0 + INV_N => storage_click(host, p, uuid, menu, s0 - INV0, quick),
        ITEM_SLOT => item_click(host, p, uuid, menu, quick, &s),
        A_LEFT | A_RIGHT => anvil_input_click(host, p, uuid, menu, slot, event.button == 1, quick),
        _ => anvil_take(host, p, uuid, menu, quick),
    }
    refresh(host, p, uuid);
    Flow::Cancel
}

/// UpgradeCap.insertItem / extractItem on an upgrade slot.
fn upgrade_click(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, menu: MenuRef, i: usize, quick: bool) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(item) = owner(&*host, p, &s) else { return };
    let Some(it) = upgradeable(&item) else { return };
    let u = &upgrades()[i];
    if !visible(u, it) {
        return;
    }
    let root = custom_data(&item).unwrap_or_default();
    let cursor = cursor_of(&*host, menu);
    if let Some(c) = cursor.as_ref() {
        // isUpgradeItem: this upgrade's enabled item, alone.
        if quick || shown(i, &root) || upgrade_from_item(c).map(|x| x.item) != Some(u.item) || can_add(u, &item) != Check::Pass {
            return;
        }
        if write_owner(host, p, uuid, |st| u.add(st)) {
            set_cursor(host, menu, with_count(c, c.count() - 1));
        }
        return;
    }
    // extractItem: only the level on the item, when every other installed upgrade lets it go.
    if add_only(&s) || !u.on(&root) || !can_remove(u, &item) {
        return;
    }
    let Some(out) = upgrade_item(u, true) else { return };
    if !write_owner(host, p, uuid, |st| u.remove(st)) {
        return;
    }
    if quick {
        // mapSlotToTargets: the storage slots first, then the inventory.
        if !store_first_free(host, p, uuid, out.clone()) {
            give(host, p, out);
        }
    } else {
        set_cursor(host, menu, Some(out));
    }
}

fn store_first_free(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, x: ItemStack) -> bool {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return false };
    if add_only(&s) {
        return false;
    }
    let Some(item) = owner(&*host, p, &s) else { return false };
    let Some(k) = (0..INV_N).find(|k| stored(&*host, &item, *k).is_none()) else { return false };
    let hostref: &dyn Host = &*host;
    let mut nbt = None;
    let mut probe = item.clone();
    set_stored(hostref, &mut probe, k, Some(x.clone()));
    if let Some(c) = custom_data(&probe) {
        nbt = gc(&c, DSUINV).cloned();
    }
    write_owner(host, p, uuid, |st| {
        let mut c = custom_data(st).unwrap_or_default();
        if let Some(n) = nbt {
            sc(&mut c, DSUINV, n);
        }
        set_custom_data(st, c);
    })
}

/// The storage slots: any upgrade item, one each; locked while add-only.
fn storage_click(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, menu: MenuRef, k: usize, quick: bool) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    if add_only(&s) {
        return;
    }
    let Some(item) = owner(&*host, p, &s) else { return };
    let here = stored(&*host, &item, k);
    let cursor = cursor_of(&*host, menu);
    let new_inv = |host: &dyn Host, v: Option<ItemStack>| {
        let mut probe = item.clone();
        set_stored(host, &mut probe, k, v);
        custom_data(&probe).and_then(|c| gc(&c, DSUINV).cloned())
    };
    let write_inv = |host: &mut dyn ServerHost, inv: Option<Compound>| {
        write_owner(host, p, uuid, |st| {
            let mut c = custom_data(st).unwrap_or_default();
            match inv {
                Some(n) => sc(&mut c, DSUINV, n),
                None => rm(&mut c, DSUINV),
            }
            set_custom_data(st, c);
        })
    };
    match (here, cursor) {
        (Some(h), None) => {
            let inv = new_inv(&*host, None);
            if write_inv(host, inv) {
                if quick {
                    // To an upgrade slot that takes it, else the inventory.
                    if !install_from(host, p, uuid, &h) {
                        give(host, p, h);
                    }
                } else {
                    set_cursor(host, menu, Some(h));
                }
            }
        }
        (None, Some(c)) if is_upgrade_item(&c) && !quick => {
            let one = with_count(&c, 1);
            let inv = new_inv(&*host, one);
            if write_inv(host, inv) {
                set_cursor(host, menu, with_count(&c, c.count() - 1));
            }
        }
        _ => {}
    }
}

/// An enabled upgrade item put on the tab's item where it fits; true when it went.
fn install_from(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, x: &ItemStack) -> bool {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return false };
    let Some(item) = owner(&*host, p, &s) else { return false };
    let Some(u) = upgrade_from_item(x) else { return false };
    let Some(it) = upgradeable(&item) else { return false };
    if !visible(u, it) || can_add(u, &item) != Check::Pass {
        return false;
    }
    write_owner(host, p, uuid, |st| u.add(st))
}

/// The slot item: any Dark Steel item, one.
fn item_click(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, menu: MenuRef, quick: bool, s: &Session) {
    let cursor = cursor_of(&*host, menu);
    let here = s.item.clone();
    let reopen = s.tab == Sel::Item;
    match (here, cursor) {
        (Some(h), None) => {
            sv(|v| v.sessions.get_mut(&uuid).map(|x| x.item = None));
            if quick {
                give(host, p, h);
            } else {
                set_cursor(host, menu, Some(h));
            }
        }
        (None, Some(c)) if upgradeable(&c).is_some() && !quick => {
            sv(|v| v.sessions.get_mut(&uuid).map(|x| x.item = with_count(&c, 1)));
            set_cursor(host, menu, with_count(&c, c.count() - 1));
        }
        (Some(h), Some(c)) if upgradeable(&c).is_some() && c.count() == 1 && !quick => {
            sv(|v| v.sessions.get_mut(&uuid).map(|x| x.item = Some(c.clone())));
            set_cursor(host, menu, Some(h));
        }
        _ => return,
    }
    if reopen {
        show(host, p, uuid, true);
    }
}

/// Shift-click from the inventory: an enabled upgrade onto the tab's item, else into a storage slot; a Dark Steel
/// item into an empty slot-item slot; anything onto the anvil's inputs on the anvil tab.
fn quick_into(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, menu: MenuRef, slot: usize) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    let Some(x) = menu.slot(&*host, slot).flatten() else { return };
    let place = ItemPlace::MenuSlot { menu, slot };
    let take = |host: &mut dyn ServerHost, n: u32| host.transaction(|host, tx| if place.extract(host, tx, &ItemResource::of(&x), n).unwrap_or(0) == n { Ok(()) } else { Err(()) }).is_ok();
    if s.tab == Sel::Anvil {
        let (target, cur) = if s.left.is_none() { (A_LEFT, None) } else { (A_RIGHT, s.right.clone()) };
        let room = match &cur {
            None => x.count(),
            Some(c) if same(c, &x) => max_stack(&*host, c).saturating_sub(c.count()).min(x.count()),
            Some(_) => 0,
        };
        if room > 0 && take(host, room) {
            let merged = with_count(&x, cur.as_ref().map_or(0, ItemStack::count) + room);
            sv(|v| {
                if let Some(z) = v.sessions.get_mut(&uuid) {
                    if target == A_LEFT { z.left = merged } else { z.right = merged }
                }
            });
        }
        return;
    }
    if x.count() == 1 && upgrade_from_item(&x).is_some() && owner(&*host, p, &s).is_some() {
        let probe = x.clone();
        if take(host, 1) {
            if install_from(host, p, uuid, &probe) || store_first_free(host, p, uuid, probe.clone()) {
                return;
            }
            give(host, p, probe);
        }
        return;
    }
    if is_upgrade_item(&x) && owner(&*host, p, &s).is_some() {
        let one = with_count(&x, 1);
        if let Some(one) = one
            && take(host, 1)
            && !store_first_free(host, p, uuid, one.clone())
        {
            give(host, p, one);
        }
        return;
    }
    if upgradeable(&x).is_some() && s.item.is_none() && s.caps.iter().any(|c| c.sel == Sel::Item) && take(host, 1) {
        sv(|v| v.sessions.get_mut(&uuid).map(|z| z.item = with_count(&x, 1)));
        if s.tab == Sel::Item {
            show(host, p, uuid, true);
        }
    }
}

// ---- The anvil tab (AnvilSubContainer)

fn anvil_input_click(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, menu: MenuRef, slot: usize, right_button: bool, quick: bool) {
    let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    if s.tab != Sel::Anvil {
        return;
    }
    let here = if slot == A_LEFT { s.left.clone() } else { s.right.clone() };
    let cursor = cursor_of(&*host, menu);
    let (new_here, new_cursor): (Option<ItemStack>, Option<ItemStack>) = match (here.clone(), cursor.clone()) {
        (Some(h), _) if quick => {
            give(host, p, h);
            (None, cursor.clone())
        }
        (Some(h), None) => {
            if right_button {
                let take = h.count().div_ceil(2);
                (with_count(&h, h.count() - take), with_count(&h, take))
            } else {
                (None, Some(h))
            }
        }
        (None, Some(c)) => {
            let n = if right_button { 1 } else { c.count() };
            (with_count(&c, n), with_count(&c, c.count() - n))
        }
        (Some(h), Some(c)) if same(&h, &c) => {
            let room = max_stack(&*host, &h).saturating_sub(h.count());
            let n = if right_button { 1.min(c.count()) } else { c.count() }.min(room);
            (with_count(&h, h.count() + n), with_count(&c, c.count() - n))
        }
        (Some(h), Some(c)) => (Some(c), Some(h)),
        (None, None) => return,
    };
    if new_cursor != cursor && !set_cursor(host, menu, new_cursor) {
        return;
    }
    sv(|v| {
        if let Some(x) = v.sessions.get_mut(&uuid) {
            if slot == A_LEFT { x.left = new_here } else { x.right = new_here }
        }
    });
}

/// OutputSlot.canTakeStack / onTake: with the levels (or in creative) and a cost; the inputs used, the levels
/// paid, the anvil worn.
fn anvil_take(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, menu: MenuRef, quick: bool) {
    let Some(mut s) = sv(|v| v.sessions.get(&uuid).cloned()) else { return };
    if s.tab != Sel::Anvil {
        return;
    }
    anvil_result(host, p, &mut s);
    let Some(out) = s.output.clone() else { return };
    let creative = p.is_creative(&*host).unwrap_or(false);
    let levels = p.experience(&*host).map_or(0, |e| e.level);
    if s.cost <= 0 || (!creative && levels < s.cost) {
        return;
    }
    if quick {
        give(host, p, out);
    } else {
        if cursor_of(&*host, menu).is_some() {
            return;
        }
        if !set_cursor(host, menu, Some(out)) {
            return;
        }
    }
    if !creative {
        let _ = p.give_levels(host, -s.cost);
    }
    let sound = wear_anvil(host, p, &s, creative);
    s.left = None;
    s.right = if s.material > 0 { s.right.as_ref().and_then(|r| with_count(r, r.count().saturating_sub(s.material as u32))) } else { None };
    s.cost = 0;
    s.output = None;
    sv(|v| v.sessions.insert(uuid, s.clone()));
    if let Some((snd, at)) = sound
        && let Some(level) = p.entity().level(&*host)
    {
        let _ = level.play_sound(host, snd, at, SoundSource::Blocks, 1.0, 1.0, None);
    }
}

/// handleAnvilDamage: the block the screen opened at wears (the vanilla anvil's 12% chance times its own:
/// 0.024 / 0.12 for Dark Steel, certain for the paper one) a step; past "damaged" a Dark Steel anvil becomes the
/// broken anvil and a paper one goes. The sound (Java's level events 1030 use, 1029 break; the paper anvil none).
fn wear_anvil(host: &mut dyn ServerHost, p: PlayerRef, s: &Session, creative: bool) -> Option<(&'static str, [f64; 3])> {
    let (dim, pos, block) = s.anvil.clone()?;
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let paper = block.contains("paper");
    let use_sound = (!paper).then_some(("minecraft:block.anvil.use", at));
    if creative {
        return use_sound;
    }
    let level = host.level(&dim)?;
    let here = level.block(&*host, pos).and_then(|b| b.id(&*host).map(str::to_owned)).unwrap_or_default();
    if here == "minecraft:air" {
        return use_sound;
    }
    let chance = if paper { 99_999.0 } else { damage_chance() / 0.12 } * 0.12;
    let _ = p;
    if (rand() as f32) >= chance {
        return use_sound;
    }
    let base = if paper { "dark_paper_anvil" } else { "dark_steel_anvil" };
    let step = if here.ends_with(&format!("chipped_{base}")) { 2 } else if here.ends_with(&format!("damaged_{base}")) { 3 } else { 1 };
    let facing = level.block_state(&*host, pos).and_then(|st| host.block_state_string(st)).and_then(|t| crate::travel::prop(&t, "facing")).unwrap_or_else(|| "north".to_owned());
    let next = match (step, paper) {
        (1, _) => format!("enderio:chipped_{base}[facing={facing}]"),
        (2, _) => format!("enderio:damaged_{base}[facing={facing}]"),
        (_, false) => format!("enderio:broken_dark_steel_anvil[facing={facing}]"),
        (_, true) => "minecraft:air".to_owned(),
    };
    let st = host.block_state_id(&next).or_else(|| host.block_state_id(next.split('[').next().unwrap_or("")))?;
    let _ = level.set_block(host, pos, st, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    if step >= 3 {
        return (!paper).then_some(("minecraft:block.anvil.destroy", at));
    }
    use_sound
}

/// updateRepairOutput: vanilla's anvil (rename, repair with the item's material, combining two of an item,
/// enchanted books), then every mod's anvil_update (Dark Steel repairs, the powered spawner), capped at the
/// Dark Steel anvil's 80 levels.
fn anvil_result(host: &mut dyn ServerHost, p: PlayerRef, s: &mut Session) {
    s.output = None;
    s.cost = 0;
    s.material = 0;
    let Some(left) = s.left.clone() else { return };
    let right = s.right.clone();
    let creative = p.is_creative(&*host).unwrap_or(false);
    let (out, cost, material) = vanilla_anvil(&*host, &left, right.as_ref(), s.name.as_deref(), creative).unwrap_or((None, 0, 0));
    let pos = s.anvil.as_ref().map_or([0, -1, 0], |a| a.1);
    let inputs = mod_api::item::menu::AnvilUpdateInputs {
        left: &left,
        right: right.as_ref(),
        name: s.name.as_deref(),
        vanilla_output: out.as_ref(),
        vanilla_xp_cost: cost,
        vanilla_material_cost: material,
    };
    let Some(edits) = p.anvil_update(host, pos, &inputs) else { return };
    let output = match edits.output {
        StackResult::Keep => out,
        StackResult::Set(v) => v,
    };
    let cost = edits.xp_cost.max(0);
    if output.is_none() || (cost >= max_cost() && !creative) {
        return;
    }
    s.output = output;
    s.cost = cost;
    s.material = edits.material_cost.max(0);
}

fn tag_i(t: Option<Tag>) -> i32 {
    match t {
        Some(Tag::Int(v)) => v,
        Some(Tag::Short(v)) => i32::from(v),
        Some(Tag::Byte(v)) => i32::from(v),
        Some(Tag::Long(v)) => v as i32,
        _ => 0,
    }
}

fn enchant_map(s: &ItemStack, book: bool) -> Vec<(String, i32)> {
    let id = if book { "minecraft:stored_enchantments" } else { "minecraft:enchantments" };
    let Some(Tag::Compound(c)) = component(s, id) else { return Vec::new() };
    let levels = match c.get(&js("levels")) {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    levels.iter().map(|(k, v)| (key_str(k), tag_i(Some(v.clone())))).collect()
}

fn set_enchant_map(s: &mut ItemStack, book: bool, map: &[(String, i32)]) {
    let id = if book { "minecraft:stored_enchantments" } else { "minecraft:enchantments" };
    if map.is_empty() {
        set_component(s, id, None);
        return;
    }
    let mut c = Compound::new();
    for (k, v) in map {
        si(&mut c, k, *v);
    }
    set_component(s, id, Some(Tag::Compound(c)));
}

/// AnvilMenu.createResult (26.3's rules, as AnvilSubContainer follows vanilla): (output, level cost, material cost).
fn vanilla_anvil(host: &dyn Host, left: &ItemStack, right: Option<&ItemStack>, name: Option<&str>, creative: bool) -> Option<(Option<ItemStack>, i32, i32)> {
    let mut out = left.clone();
    let mut cost = 0;
    let mut material = 0;
    let base = tag_i(component(left, "minecraft:repair_cost")) + right.map_or(0, |r| tag_i(component(r, "minecraft:repair_cost")));
    let max_damage = |s: &ItemStack| {
        tag_i(component(s, "minecraft:max_damage")).max(host.max_damage(s.item()).map_or(0, |v| v as i32)).max(item_of(s).map_or(0, DsItem::max_damage))
    };
    let mut enchants = enchant_map(left, sid(left) == "minecraft:enchanted_book");
    if let Some(r) = right {
        if left.count() > 1 {
            return None;
        }
        let book = sid(r) == "minecraft:enchanted_book" && !enchant_map(r, true).is_empty();
        let md = max_damage(&out);
        let repairable_with = item_default_repairable(host, left).is_some_and(|m| m == sid(r));
        if md > 0 && repairable_with {
            let mut repair = (out.damage() as i32).min(md / 4);
            if repair <= 0 {
                return None;
            }
            while repair > 0 && material < r.count() as i32 {
                let _ = out.set_damage((out.damage() as i32 - repair).max(0) as u32);
                cost += 1;
                repair = (out.damage() as i32).min(md / 4);
                material += 1;
            }
        } else {
            if !book && (sid(&out) != sid(r) || md <= 0) {
                return None;
            }
            if md > 0 && !book {
                let l = md - left.damage() as i32;
                let rr = max_damage(r) - r.damage() as i32;
                let k = l + rr + md * 12 / 100;
                let left_damage = (md - k).max(0);
                if left_damage < out.damage() as i32 {
                    let _ = out.set_damage(left_damage as u32);
                    cost += 2;
                }
            }
            let infos = host.enchantments();
            let mut any_ok = false;
            let mut any_bad = false;
            for (id, lv) in enchant_map(r, book) {
                let have = enchants.iter().find(|(k, _)| *k == id).map_or(0, |e| e.1);
                let mut new = if have == lv { lv + 1 } else { lv.max(have) };
                let mut ok = creative || sid(left) == "minecraft:enchanted_book" || host.enchantment_supports(&id, left.item());
                for (other, _) in &enchants {
                    if *other != id && !host.enchantments_compatible(&id, other) {
                        ok = false;
                        cost += 1;
                    }
                }
                if !ok {
                    any_bad = true;
                    continue;
                }
                any_ok = true;
                let info = infos.iter().find(|i| i.id == id);
                if let Some(i) = info
                    && new > i.max_level as i32
                {
                    new = i.max_level as i32;
                }
                enchants.retain(|(k, _)| *k != id);
                enchants.push((id.clone(), new));
                let mut fee = info.map_or(1, |i| i.anvil_cost as i32);
                if book {
                    fee = (fee / 2).max(1);
                }
                cost += fee * new;
            }
            if any_bad && !any_ok {
                return None;
            }
        }
    }
    let mut rename = 0;
    let current = component(left, "minecraft:custom_name");
    match name.map(str::trim).filter(|n| !n.is_empty()) {
        None => {
            if current.is_some() {
                rename = 1;
                set_component(&mut out, "minecraft:custom_name", None);
            }
        }
        Some(n) => {
            let differs = match &current {
                Some(Tag::String(s)) => s.to_string_lossy() != n,
                _ => true,
            };
            if differs && (current.is_some() || host.hover_name(left).map(|t| host.text_string(&t) != n).unwrap_or(true)) {
                rename = 1;
                set_component(&mut out, "minecraft:custom_name", Some(Tag::String(js(n))));
            }
        }
    }
    if cost <= 0 && rename <= 0 {
        return None;
    }
    let mut total = base + cost + rename;
    if cost == 0 && rename > 0 && total >= max_cost() {
        total = max_cost() - 1;
    }
    let mut repair_cost = tag_i(component(&out, "minecraft:repair_cost"));
    if let Some(r) = right {
        repair_cost = repair_cost.max(tag_i(component(r, "minecraft:repair_cost")));
    }
    if rename != cost || rename == 0 {
        repair_cost = repair_cost * 2 + 1;
    }
    set_component(&mut out, "minecraft:repair_cost", Some(Tag::Int(repair_cost)));
    let book = sid(&out) == "minecraft:enchanted_book";
    set_enchant_map(&mut out, book, &enchants);
    Some((Some(out), total, material))
}

/// The item's `minecraft:repairable` material (one item id; a tag isn't resolved here).
fn item_default_repairable(host: &dyn Host, s: &ItemStack) -> Option<String> {
    let t = component(s, "minecraft:repairable").or_else(|| host.item_default_component(s.item(), "minecraft:repairable"))?;
    let Tag::Compound(c) = t else { return None };
    match c.get(&js("items")) {
        Some(Tag::String(v)) => Some(v.to_string_lossy().to_string()),
        _ => None,
    }
}

// ---- Payloads and the server tick

/// The rename text (AnvilSubGui.renameItem, DSUContainerProxy.updateItemName), at most 50 characters.
pub(crate) fn name_from_client(host: &mut dyn ServerHost, p: PlayerRef, name: String) {
    let Some(uuid) = p.entity().uuid(host) else { return };
    let clean: String = name.chars().filter(|c| !c.is_control()).take(50).collect();
    let had = sv(|v| v.sessions.get_mut(&uuid).map(|s| s.name = Some(clean)).is_some());
    if had {
        refresh(host, p, uuid);
    }
}

/// The tab buttons (DSUGui.doSwitchTab, DSUContainerProxy.setTab): a tab the session has, then the reopen.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let buttons = sv(|v| std::mem::take(&mut v.buttons));
    for (uuid, id) in buttons {
        let Some(p) = host.player(uuid) else { continue };
        let Ok(order) = u8::try_from(id) else { continue };
        let Some(s) = sv(|v| v.sessions.get(&uuid).cloned()) else { continue };
        let sel = Sel::of(order);
        if s.tab == sel || !s.caps.iter().any(|c| c.sel == sel) || !(available(&*host, p, sel, &s) || sel == Sel::Item) {
            continue;
        }
        sv(|v| v.sessions.get_mut(&uuid).map(|x| x.tab = sel));
        show(host, p, uuid, true);
    }
    // canInteractWith: within 8 blocks of the anvil, the anvil still there.
    let open: Vec<(u128, Session)> = sv(|v| v.sessions.iter().map(|(k, s)| (*k, s.clone())).collect());
    for (uuid, s) in open {
        let Some(p) = host.player(uuid) else { continue };
        let Some(menu) = the_menu(&*host, p) else {
            if !s.reopening {
                sv(|v| v.sessions.remove(&uuid));
            }
            continue;
        };
        if let Some((dim, pos, _)) = &s.anvil {
            let here = host.level(dim).and_then(|l| l.block(&*host, *pos)).and_then(|b| b.id(&*host).map(str::to_owned)).unwrap_or_default();
            let far = p.entity().distance_to_sqr(&*host, [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]).unwrap_or(f64::MAX) > 64.0;
            if far || !(here.contains("dark_steel_anvil") || here.contains("dark_paper_anvil")) {
                let _ = menu.close_container(host);
            }
        }
    }
}

// ---- The anvil blocks

pub(crate) const ANVILS: [&str; 6] = [
    "enderio:dark_steel_anvil",
    "enderio:chipped_dark_steel_anvil",
    "enderio:damaged_dark_steel_anvil",
    "enderio:dark_paper_anvil",
    "enderio:chipped_dark_paper_anvil",
    "enderio:damaged_dark_paper_anvil",
];
pub(crate) const BROKEN: &str = "enderio:broken_dark_steel_anvil";

pub(crate) struct Anvil;

#[mod_api::sunrise_part]
impl BlockPart for Anvil {
    /// onBlockActivated: the upgrade screen on its anvil tab, instead of the vanilla anvil.
    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        anvil_use(side, event.click.player, event.click.pos)
    }

    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        anvil_use(side, event.click.player, event.click.pos)
    }
}

fn anvil_use(side: HostSide<'_>, player: u128, pos: Pos) -> Option<InteractionResult> {
    match side {
        HostSide::Client(_) => Some(InteractionResult::Success),
        HostSide::Server(host) => {
            ensure_ids(&*host);
            let p = host.player(player)?;
            let level = p.entity().level(&*host)?;
            let block = level.block(&*host, pos).and_then(|b| b.id(&*host).map(str::to_owned))?;
            open_at_anvil(host, p, level, pos, &block);
            Some(InteractionResult::SuccessServer)
        }
    }
}

/// BlockBlackPaperAnvil.getDrops (1 to 6 black paper, fewer as it wears; at least one) and BlockBrokenAnvil.getDrops
/// (a random share, 25% to all, of the 279 nuggets of Dark Steel the anvil took, as blocks, ingots and nuggets).
pub(crate) fn block_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(block) = level.state_block(event.state).map(str::to_owned) else { return };
    let at = {
        let p = pa(event.pos);
        [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5]
    };
    if block.contains("dark_paper_anvil") {
        let wear = if block.starts_with("enderio:damaged") { 2 } else if block.starts_with("enderio:chipped") { 1 } else { 0 };
        let n = ((rand() * 6.0) as i32 + 1 - wear).max(1);
        event.drops.clear();
        if let Some(s) = new_stack("enderio:black_paper", n as u32) {
            let _ = event.drops.push(ItemDrop::new(s, at, [0.0; 3], 10));
        }
    } else if block == BROKEN {
        event.drops.clear();
        let (blocks, ingots, nuggets) = broken_drops(&mut rand);
        for (id, n) in [("enderio:dark_steel_block", blocks), ("enderio:dark_steel_ingot", ingots), ("enderio:dark_steel_nugget", nuggets)] {
            let mut left = n;
            while left > 0 {
                let k = left.min(64);
                if let Some(s) = new_stack(id, k as u32) {
                    let _ = event.drops.push(ItemDrop::new(s, at, [0.0; 3], 10));
                }
                left -= k;
            }
        }
    }
}

/// (blocks, ingots, nuggets) of a broken anvil's recycling.
pub(crate) fn broken_drops(rand: &mut dyn FnMut() -> f64) -> (i32, i32, i32) {
    let min = min_drop().min(max_drop()).clamp(0.0, 1.0);
    let max = min_drop().max(max_drop()).clamp(0.0, 1.0);
    let mut total = (material_worth() as f32 * (max - min) * rand() as f32 + material_worth() as f32 * min) as i32;
    let (mut b, mut i, mut n) = (0, 0, 0);
    while total > 0 {
        if rand() < 0.5 {
            n += 1;
            total -= 1;
        } else if total >= 9 && rand() < 0.5 {
            i += 1;
            total -= 9;
        } else if total >= 81 && rand() < 0.5 {
            b += 1;
            total -= 81;
        } else {
            n += 1;
            total -= 1;
        }
    }
    (b, i, n)
}

// ---- The client screen (DSUGui, AnvilSubGui)

#[derive(Default, Clone)]
struct Scr {
    tab: u8,
    tabs: Vec<u8>,
    name: String,
    focus: bool,
    sent: Option<String>,
    /// Payloads for the next client tick.
    outbox: Vec<Vec<u8>>,
}

static SCR: Mutex<Option<Scr>> = Mutex::new(None);

fn scr<T>(f: impl FnOnce(&mut Scr) -> T) -> T {
    let mut g = SCR.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Scr::default))
}

pub(crate) fn register(r: &mut dyn Registrar) {
    r.menu_part(MENU, DsuMenu);
    let _ = r.register_menu_screen(MENU, std::sync::Arc::new(menu_screen));
    for id in ANVILS {
        let k = r.block_key(id);
        r.block_part(k, Anvil);
    }
}

fn tab_rect(order: u8) -> [f32; 4] {
    [W - 3.0, 4.0 + 24.0 * f32::from(order), 24.0, 24.0]
}

pub(crate) fn menu_screen(_host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    let e = open.extra;
    let tab = *e.first()?;
    let n = usize::from(*e.get(1)?);
    let tabs: Vec<u8> = e.get(2..2 + n)?.to_vec();
    let mut slots: Vec<Option<ScreenSlot>> = vec![None; SLOTS];
    let pos0 = 2 + n;
    for i in 0..U_SLOTS {
        let (x, y) = (*e.get(pos0 + 2 * i)?, *e.get(pos0 + 2 * i + 1)?);
        if x != 255 && tab != 0 {
            slots[i] = Some(slot_at([f32::from(x), f32::from(y)]));
        }
    }
    if tab != 0 {
        for k in 0..INV_N {
            slots[INV0 + k] = Some(slot_at(inv_pos(k)));
        }
    } else {
        // AnvilSubContainer.addSlots: 27, 76, 134 at y 57.
        slots[A_LEFT] = Some(slot_at([27.0, 57.0]));
        slots[A_RIGHT] = Some(slot_at([76.0, 57.0]));
        slots[A_OUT] = Some(slot_at([134.0, 57.0]));
    }
    if tabs.contains(&7) {
        // The slot item's slot sits on its tab (DSUGui.drawTabs).
        let r = tab_rect(7);
        slots[ITEM_SLOT] = Some(slot_at([r[0] + r[2] - 5.0 - 16.0, r[1] + 5.0]));
    }
    scr(|s| {
        s.tab = tab;
        s.tabs = tabs.clone();
        if tab != 0 {
            s.focus = false;
        }
    });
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
    let positions: Vec<Option<[f32; 2]>> = (0..U_SLOTS).map(|i| {
        let (x, y) = (e.get(pos0 + 2 * i).copied().unwrap_or(255), e.get(pos0 + 2 * i + 1).copied().unwrap_or(255));
        (x != 255).then(|| [f32::from(x), f32::from(y)])
    }).collect();
    let pos_draw = positions.clone();
    Some(
        MenuScreen::new(layout)
            .with_draw(move |host, frame, d| draw(host, frame.data, d, frame.origin, &pos_draw))
            .with_click(move |_host, frame, _right| click(frame.data, frame.at))
            .with_tooltip(move |host, frame, slot, lines| tooltip(host, frame.data, slot, &positions, lines)),
    )
}

fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], positions: &[Option<[f32; 2]>]) {
    let (tab, tabs, name, focus) = scr(|s| (s.tab, s.tabs.clone(), s.name.clone(), s.focus));
    spr(d, TEX, o, [0.0, 0.0], [0.0, 0.0, W, H]);
    // The separator line (drawModalRectWithCustomSizedTexture at y 5 from v 220, 1 high, stretched).
    d.sprite(TEX, [0.0, 220.0, W, 1.0], [o[0], o[1] + 5.0, W, 111.0], None);
    let get = |i: usize| data.get(i).copied().unwrap_or(0);
    if tab == 0 {
        // AnvilSubGui.drawGuiContainerBackgroundLayer.
        d.sprite(ANVIL_TEX, [5.0, 5.0, W - 10.0, 75.0], [o[0] + 5.0, o[1] + 15.0, W - 10.0, 75.0], None);
        d.sprite(ANVIL_TEX, [0.0, 166.0, 110.0, 16.0], [o[0] + 59.0, o[1] + 30.0, 110.0, 16.0], None);
        let lang_s = |k: &str, e: &str| lang(host, k, e);
        d.text(&lang_s("container.repair", "Repair & Name"), [o[0] + 60.0, o[1] + 16.0], 0xFF40_4040, false);
        let mut shown_name = name.clone();
        if focus && (crate::ui::ticks() / 6) % 2 == 0 {
            shown_name.push('_');
        }
        d.text(&shown_name, [o[0] + 62.0, o[1] + 34.0], 0xFFFF_FFFF, true);
        let cost = get(D_COST);
        if cost > 0 {
            let creative = host.local_player().and_then(|p| p.is_creative(host)).unwrap_or(false);
            let levels = host.local_player().and_then(|p| p.experience(host)).map_or(0, |x| x.level);
            let (s, colour) = if cost >= max_cost() && !creative {
                (lang_s("container.repair.expensive", "Too Expensive!"), 0xFFFF_6060)
            } else {
                let c = lang_s("container.repair.cost", "Enchantment Cost: %1$s").replace("%1$s", &cost.to_string()).replace("%s", &cost.to_string());
                (c, if levels >= cost || creative { 0xFF80_FF20 } else { 0xFFFF_6060 })
            };
            let w = d.text_width(&s);
            d.text(&s, [o[0] + W - 8.0 - w, o[1] + 77.0], colour, true);
        }
    } else {
        let mut any = false;
        for (i, at) in positions.iter().enumerate() {
            let Some(at) = at else { continue };
            let f = get(i);
            if f & F_VISIBLE == 0 {
                continue;
            }
            any = true;
            if f & F_HEAD != 0 {
                spr(d, TEX, o, [at[0] - 7.0, at[1] - 1.0], [200.0, 18.0, 6.0, 18.0]);
            }
            let uv = if f & F_LOCKED != 0 { 236.0 } else if f & F_BLOCKED != 0 { 218.0 } else { 200.0 };
            spr(d, TEX, o, [at[0] - 1.0, at[1] - 1.0], [uv, 0.0, 18.0, 18.0]);
            if f & F_SHOWN == 0
                && let Some(u) = upgrades().get(i)
                && let Some(k) = item_key(u.item)
            {
                // GhostBackgroundItemSlot: the disabled upgrade item, faded.
                d.item(k, [o[0] + at[0], o[1] + at[1]], 16.0);
                d.fill([o[0] + at[0], o[1] + at[1], 16.0, 16.0], 0x80C6_C6C6);
            }
        }
        if any {
            for k in 0..INV_N {
                let p = inv_pos(k);
                spr(d, TEX, o, [p[0] - 1.0, p[1] - 1.0], [200.0, 0.0, 18.0, 18.0]);
            }
            d.text(&lang(host, "enderio.darksteel.upgrades.gui.storage", "Storage"), [o[0] + 7.0, o[1] + 99.0 - 11.0], 0xFF40_4040, false);
        } else {
            let key = if tab == 7 { ("enderio.darksteel.upgrades.gui.not_inserted", "Put an upgradeable item into the slot") } else { ("enderio.darksteel.upgrades.gui.not_installed", "No upgradeable item equipped") };
            let s = lang(host, key.0, key.1);
            let w = d.text_width(&s);
            d.text(&s, [o[0] + W / 2.0 - (w / 2.0).floor(), o[1] + (H - 86.0) / 2.0], 0xFF40_4040, false);
        }
    }
    // The tabs (renderStdTab): each present tab, the active one in full; its item or the empty slot's icon.
    let present = get(D_TABS);
    for t in tabs {
        if t != 7 && present & (1 << t) == 0 && !(1..=6).contains(&t) {
            continue;
        }
        let r = tab_rect(t);
        let on = t == tab;
        let bx = if on { 0.0 } else { 3.0 };
        let w = 24.0 - 3.0 - bx;
        crate::ui::icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 48.0], [w, 24.0], [w, 24.0]);
        crate::ui::icon(d, o, [r[0] + bx, r[1]], [208.0 + bx, 24.0], [w, 24.0], [w, 24.0]);
        crate::ui::icon(d, o, [r[0] + 3.0, r[1]], [208.0 + 48.0 - 21.0, 0.0], [21.0, 24.0], [21.0, 24.0]);
        let icon_at = [o[0] + r[0] + 4.0, o[1] + r[1] + 4.0];
        match Sel::of(t) {
            Sel::Anvil => {
                if let Some(k) = item_key("enderio:dark_steel_anvil") {
                    d.item(k, icon_at, 16.0);
                }
            }
            Sel::Slot(slot) => {
                let stack = host.local_player().and_then(|p| LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten());
                match stack.filter(|_| present & (1 << t) != 0) {
                    Some(s) => {
                        d.item(s.item(), icon_at, 16.0);
                    }
                    None => {
                        d.sprite(empty_slot_icon(slot), [0.0, 0.0, 16.0, 16.0], [icon_at[0], icon_at[1], 16.0, 16.0], None);
                    }
                }
            }
            Sel::Item => {
                spr(d, TEX, o, [r[0] + r[2] - 5.0 - 17.0, r[1] + 4.0], [200.0, 0.0, 18.0, 18.0]);
            }
        }
    }
}

/// The empty armour slots' icons (ItemArmor.EMPTY_SLOT_NAMES, the shield's).
fn empty_slot_icon(slot: EquipmentSlot) -> &'static str {
    match slot {
        EquipmentSlot::Head => "minecraft:gui/sprites/container/slot/helmet",
        EquipmentSlot::Chest => "minecraft:gui/sprites/container/slot/chestplate",
        EquipmentSlot::Legs => "minecraft:gui/sprites/container/slot/leggings",
        EquipmentSlot::Feet => "minecraft:gui/sprites/container/slot/boots",
        EquipmentSlot::OffHand => "minecraft:gui/sprites/container/slot/shield",
        _ => "enderio:gui/40/dsu",
    }
}

/// A press that hit no slot: a tab (its order as the menu button), or the rename box.
fn click(data: &[i32], at: [f32; 2]) -> Option<i32> {
    let (tab, tabs) = scr(|s| (s.tab, s.tabs.clone()));
    let present = data.get(D_TABS).copied().unwrap_or(0);
    for t in tabs {
        let r = tab_rect(t);
        if inside([r[0], r[1] - 1.0, r[2] + 1.0, r[3] + 2.0], at) {
            if t != tab && (present & (1 << t) != 0 || t == 7) {
                return Some(i32::from(t));
            }
            return None;
        }
    }
    if tab == 0 {
        let hit = inside([62.0, 34.0, 103.0, 12.0], at);
        scr(|s| s.focus = hit);
    }
    None
}

fn tooltip(host: &dyn ClientHost, data: &[i32], slot: Option<u32>, positions: &[Option<[f32; 2]>], lines: &mut Vec<(Text, u32)>) {
    let Some(i) = slot.map(|s| s as usize).filter(|s| *s < U_SLOTS) else { return };
    if positions.get(i).copied().flatten().is_none() || !lines.is_empty() {
        return;
    }
    let f = data.get(i).copied().unwrap_or(0);
    let Some(u) = upgrades().get(i) else { return };
    // UpgradeSlot.drawGhostSlotToolTip: the upgrade's name, and why it can't go on.
    lines.push((Text::literal(lang(host, &u.name_key(), u.unloc)), u32::MAX));
    if f & F_BLOCKED != 0 {
        let item = tab_item(host);
        if let Some(item) = item
            && let Check::Reason(k, arg) = can_add(u, &item)
        {
            let args = arg.map(|a| vec![Text::translate(&a, Vec::new())]).unwrap_or_default();
            lines.push((Text::literal(""), u32::MAX));
            lines.push((Text::translate(k, args), 0xFFAA_0000));
        }
    }
}

fn tab_item(host: &dyn ClientHost) -> Option<ItemStack> {
    let tab = scr(|s| s.tab);
    let p = host.local_player()?;
    match Sel::of(tab) {
        Sel::Slot(slot) => LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten(),
        Sel::Item => p.container_menu(host).and_then(|m| m.slot(host, ITEM_SLOT).flatten()),
        Sel::Anvil => None,
    }
}

/// Typing in the rename box (AnvilSubGui.keyTyped): sent to the server at the next tick.
pub(crate) fn char_typed(screen: &ScreenView<'_>, c: char) -> bool {
    if screen.menu != Some(MENU) {
        return false;
    }
    scr(|s| {
        if !s.focus || s.tab != 0 || c.is_control() || s.name.chars().count() >= 50 {
            return false;
        }
        s.name.push(c);
        true
    })
}

/// Backspace in the rename box.
pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    if screen.menu != Some(MENU) {
        return false;
    }
    scr(|s| {
        if !s.focus || s.tab != 0 {
            return false;
        }
        if key == "key.keyboard.backspace" {
            s.name.pop();
            return true;
        }
        false
    })
}

pub(crate) fn closed(screen: &ScreenView<'_>) {
    if screen.menu == Some(MENU) {
        scr(|s| *s = Scr::default());
    }
}

/// The client tick: the rename text, when it changed.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let (name, sent, tab) = scr(|s| (s.name.clone(), s.sent.clone(), s.tab));
    if tab == 0 && sent.as_deref() != Some(name.as_str()) && host.local_player().and_then(|p| p.container_menu(&*host)).is_some() {
        let mut b = vec![C_DSU_NAME];
        put_str(&mut b, &name);
        send(host, b);
        scr(|s| s.sent = Some(name));
    }
    let out = scr(|s| std::mem::take(&mut s.outbox));
    for b in out {
        send(host, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_groups_and_wraps() {
        let boots = item("enderio:dark_steel_boots").unwrap();
        let lay = layout(boots);
        let first = lay.iter().position(Option::is_some).unwrap();
        // The first visible slot sits at the corner with no head mark.
        assert_eq!(lay[first], Some((8.0, 10.0, false)));
        // Only boots' upgrades show.
        for (i, u) in upgrades().iter().enumerate() {
            assert_eq!(lay[i].is_some(), visible(u, boots), "{}", u.item);
        }
        assert!(lay.iter().flatten().all(|(x, _, _)| *x <= 8.0 + 162.0));
    }

    #[test]
    fn visibility_by_item() {
        let sword = item("enderio:dark_steel_sword").unwrap();
        let shield = item("enderio:dark_steel_shield").unwrap();
        let t = find(U::Travel, 0).unwrap();
        assert!(visible(t, sword));
        assert!(!visible(find(U::Anvil, 0).unwrap(), shield));
        assert!(!visible(find(U::Energy, 4).unwrap(), sword));
        assert!(visible(find(U::Energy, 4).unwrap(), item("enderio:end_steel_sword").unwrap()));
    }

    #[test]
    fn broken_anvil_recycles_a_share() {
        let mut half = || 0.5;
        let (b, i, n) = broken_drops(&mut half);
        let worth = b * 81 + i * 9 + n;
        assert!(worth >= (material_worth() as f32 * min_drop()) as i32 && worth <= material_worth());
    }
}
