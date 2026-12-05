//! GuiInventoryPanel, InventoryDatabaseClient and DatabaseView on the client: the 232 x 232 screen (crafting grid,
//! return area, the 6 x 6 item list with its search field, sort and sync buttons and scroll bar, the stored recipe
//! column on the left, the fuel tank), the client's copy of the database the server sends (entries by id with their
//! counts), and the view: filtered by the search words (`@mod`, names) and the filter card, sorted by name, mod or count.
//!
//! Every press is a menu button the server checks (`panel::button`); the filter text goes on the panel's channel.

use super::panel::*;
use super::{CHANNEL, PANEL};
use crate::machine::{D_TANK0, commas};
use crate::machines2;
use crate::ui::{self, button, ec, fill, icon, inside, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

const TEX: &str = "enderio:gui/40/inv_panel";
const TEX2: &str = "enderio:gui/40/inv_panel_extended";

pub(crate) const W: f32 = 230.0;
pub(crate) const H: f32 = 232.0;
const FUEL_TANK: [f32; 4] = [12.0, 149.0, 16.0, 47.0];
const INV_AREA: [f32; 4] = [107.0, 27.0, 108.0, 90.0];
const REFILL: [f32; 4] = [85.0, 32.0, 20.0, 20.0];
const RETURN_BTN: [f32; 4] = [6.0, 72.0, 90.0, 8.0];
const CLEAR: [f32; 4] = [65.0, 60.0, 8.0, 8.0];
const SORT: [f32; 4] = [233.0, 27.0, 16.0, 16.0];
const SYNC: [f32; 4] = [233.0, 46.0, 16.0, 16.0];
const FILTER_SLOT: [f32; 4] = [233.0, 7.0, 16.0, 16.0];
const FIELD: [f32; 4] = [108.0, 11.0, 106.0, 10.0];
const RESULT: [f32; 4] = [66.0, 34.0, 16.0, 16.0];
/// VScrollbar(215, 27, 108): the arrows 11 x 8, the thumb 11 x 8 between.
const SCROLL: [f32; 4] = [215.0, 27.0, 11.0, 108.0];
const COLS: usize = 6;
const ROWS: usize = 6;
/// The stored recipe column (inv_panel_extended's 42 x 208, centred on the screen's height).
const LEFT: [f32; 4] = [-42.0, 12.0, 42.0, 208.0];

fn recipe_button(i: usize) -> [f32; 4] {
    [-35.0, 18.0 + i as f32 * 20.0, 16.0, 16.0]
}

fn ghost_at(i: usize) -> [f32; 4] {
    [108.0 + (i % COLS) as f32 * 18.0, 28.0 + (i / COLS) as f32 * 18.0, 16.0, 16.0]
}

// IconEIO on widgetsv2.
const ICON_TICK: [f32; 2] = [0.0, 192.0];
const ICON_CROSS: [f32; 2] = [64.0, 192.0];
const ICON_QUESTION: [f32; 2] = [16.0, 208.0];
const ICON_SORT_DOWN: [f32; 2] = [0.0, 176.0];
const ICON_SORT_UP: [f32; 2] = [16.0, 176.0];
/// SortOrder NAME, MOD, COUNT: SORT_NAME, SORT_MOD, SORT_SIZE.
const ICON_SORTS: [[f32; 2]; 3] = [[208.0, 240.0], [240.0, 240.0], [224.0, 240.0]];

// ---- The client's database and view

struct CEntry {
    stack: ItemStack,
    count: u32,
    /// The display name (getUnlocName's localised name), its lower case, and the mod id.
    name: Option<(String, String)>,
    modid: String,
}

#[derive(Default)]
struct C {
    pos: Option<Pos>,
    seen_gen: u32,
    entries: HashMap<u32, CEntry>,
    view: Vec<u32>,
    view_key: Option<(String, i32, Option<ItemStack>, u64)>,
    changes: u64,
    scroll: usize,
    dragging: bool,
    filter: String,
    focus: bool,
    /// The settings arrived (the text field takes the panel's filter once, as the screen's constructor did).
    settled: bool,
    sent_filter: Option<String>,
    sort: i32,
    sync: bool,
    /// tfFilterExternalValue: the text last taken from JEI's search box.
    external: Option<String>,
    to_jei: Option<String>,
    recipes: Vec<(Vec<Option<ItemStack>>, Option<ItemStack>)>,
    /// The CraftingHelper is set (the refill button shows while it is, as long as the screen is open).
    helper: bool,
    data: Vec<i32>,
    mouse: [f32; 2],
}

static CS: Mutex<Option<C>> = Mutex::new(None);

fn cs<T>(f: impl FnOnce(&mut C) -> T) -> T {
    f(CS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(C::default))
}

/// A panel screen opens: the client's copy starts empty, before the server's list and settings arrive.
fn fresh(pos: Option<Pos>) {
    cs(|c| *c = C { pos, seen_gen: u32::MAX, ..C::default() });
}

/// PacketItemList / PacketDatabaseReset, and the settings (the filter text and the stored recipes).
pub(crate) struct FromServer;

impl IPayloadHandler for FromServer {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(host) = cx.client_host() else { return Ok(()) };
        apply(&*host, &payload.0);
        Ok(())
    }
}

fn u32_at(b: &[u8], at: &mut usize) -> Option<u32> {
    let v = u32::from_be_bytes(b.get(*at..*at + 4)?.try_into().ok()?);
    *at += 4;
    Some(v)
}

fn stack_of_bytes(host: &dyn Host, b: &[u8]) -> Option<ItemStack> {
    let (t, _) = Tag::from_network_bytes(b, Some(1 << 20)).ok()?;
    let Tag::Compound(c) = t else { return None };
    ItemStack::from_nbt(host, &c)
}

fn apply(host: &dyn ClientHost, b: &[u8]) {
    match b.first() {
        Some(1) => {
            let mut at = 1;
            let Some(generation) = u32_at(b, &mut at) else { return };
            let reset = b.get(at).copied() == Some(1);
            at += 1;
            let Some(n) = u32_at(b, &mut at) else { return };
            let mut recs = Vec::new();
            for _ in 0..n {
                let (Some(id), Some(count)) = (u32_at(b, &mut at), u32_at(b, &mut at)) else { return };
                let has = b.get(at).copied() == Some(1);
                at += 1;
                let def = if has {
                    let Some(len) = u32_at(b, &mut at) else { return };
                    let Some(bytes) = b.get(at..at + len as usize) else { return };
                    at += len as usize;
                    stack_of_bytes(host, bytes)
                } else {
                    None
                };
                recs.push((id, count, def));
            }
            cs(|c| {
                if reset || c.seen_gen != generation {
                    c.entries.clear();
                    c.seen_gen = generation;
                }
                for (id, count, def) in recs {
                    match (c.entries.get_mut(&id), def) {
                        (_, Some(stack)) => {
                            let modid = sid(&stack).split_once(':').map_or("minecraft", |(n, _)| n).to_owned();
                            c.entries.insert(id, CEntry { stack, count, name: None, modid });
                        }
                        (Some(e), None) => e.count = count,
                        (None, None) => {}
                    }
                }
                c.changes += 1;
            });
        }
        Some(2) => {
            let Ok((Tag::Compound(s), _)) = Tag::from_network_bytes(&b[1..], Some(1 << 20)) else { return };
            let recipes: Vec<(Vec<Option<ItemStack>>, Option<ItemStack>)> = glist(&s, "recipes")
                .iter()
                .filter_map(|t| if let Tag::Compound(r) = t { Some(r) } else { None })
                .map(|r| (recipe_slots(host, r), gc(r, "result").and_then(|x| stack_from_nbt(host, x))))
                .collect();
            let filter = gs(&s, "filter").unwrap_or_default();
            let (sort, sync) = (gi(&s, "sort", 0).clamp(0, 5), gi(&s, "sync", 0) != 0);
            cs(|c| {
                c.recipes = recipes;
                if !c.settled {
                    // The screen's constructor: the panel's filter text, sort order and sync; with sync on, a filter
                    // text goes into JEI's box (updateToJEI), else JEI's comes in (updateFromJEI, each frame).
                    c.settled = true;
                    c.filter = filter.clone();
                    c.sent_filter = Some(filter.clone());
                    c.sort = sort;
                    c.sync = sync;
                    if sync && !filter.is_empty() {
                        c.to_jei = Some(filter);
                    }
                    c.changes += 1;
                }
            });
        }
        _ => {}
    }
}

/// ItemEntry.getUnlocName and its lower case (the client language's).
fn ensure_names(host: &dyn ClientHost, c: &mut C) {
    for e in c.entries.values_mut() {
        if e.name.is_none() {
            let name = host.hover_name(&e.stack).map(|t| host.text_string(&t)).unwrap_or_default();
            let name = if name.is_empty() { sid(&e.stack).to_owned() } else { name };
            let lower = name.to_lowercase();
            e.name = Some((name, lower));
        }
    }
}

/// AbstractItemEntryFilter.parse: whitespace-separated words, `@mod` by the mod id, others by the name; all must match.
pub(crate) fn matches(filter: &str, name_lower: &str, modid: &str) -> bool {
    filter.split_whitespace().all(|w| match w.strip_prefix('@') {
        Some("") => true,
        Some(m) => modid.to_lowercase().contains(&m.to_lowercase()),
        None => name_lower.contains(&w.to_lowercase()),
    })
}

/// NameComparator, ModComparator, CountComparator (the collator by lower case), inverted for the "up" orders.
fn sort_view(c: &mut C) {
    let order = c.sort >> 1;
    let invert = c.sort & 1 != 0;
    let entries = &c.entries;
    let name = |id: &u32| entries.get(id).and_then(|e| e.name.as_ref()).map_or(String::new(), |n| n.1.clone());
    c.view.sort_by(|a, b| {
        let (ea, eb) = (&entries[a], &entries[b]);
        let by_name = || name(a).cmp(&name(b));
        let o = match order {
            1 => ea.modid.cmp(&eb.modid).then_with(by_name),
            2 => eb.count.cmp(&ea.count).then_with(by_name),
            _ => by_name(),
        };
        if invert { o.reverse() } else { o }
    });
}

fn update_view(host: &dyn ClientHost, card: Option<ItemStack>) {
    let filter_card = card.as_ref().and_then(|s| crate::conduits::filters::item_filter(host, s)).filter(|f| f.valid());
    cs(|c| {
        let key = (c.filter.trim().to_owned(), c.sort, card.clone(), c.changes);
        if c.view_key.as_ref() == Some(&key) {
            return;
        }
        ensure_names(host, c);
        let f = key.0.clone();
        let mut ids: Vec<u32> = c
            .entries
            .iter()
            .filter(|(_, e)| e.count > 0)
            .filter(|(_, e)| matches(&f, e.name.as_ref().map_or("", |n| n.1.as_str()), &e.modid))
            .filter(|(_, e)| filter_card.as_ref().is_none_or(|fc| fc.passes(host, &e.stack, None)))
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        c.view = ids;
        sort_view(c);
        c.view_key = Some(key);
    });
}

/// drawFakeItemStack's count: from 1,000 "1k", "1.5k", "2m" (one decimal, inventoryPanelScaleText); 2 to 999 as they
/// are; 1 none.
pub(crate) fn count_text(n: u32) -> Option<String> {
    count_text_scaled(n, true)
}

/// drawFakeItemStack's count with inventoryPanelScaleText given: without it only whole thousands ("12k", "2000k").
fn count_text_scaled(n: u32, small: bool) -> Option<String> {
    if n >= 1000 && !small {
        Some(format!("{}k", n / 1000))
    } else if n >= 1000 {
        let mut unit = "k";
        let mut units = 1000u32;
        let mut value = n / units;
        if value >= units {
            units *= 1000;
            value /= 1000;
            unit = "m";
        }
        let bit = ((f64::from(n % units) / f64::from(units)) * 10.0).floor() as u32;
        Some(if bit > 0 { format!("{value}.{bit}{unit}") } else { format!("{value}{unit}") })
    } else if n > 1 {
        Some(n.to_string())
    } else {
        None
    }
}

/// setScrollMax: max(0, rows - 6).
fn scroll_max(c: &C) -> usize {
    c.view.len().div_ceil(COLS).saturating_sub(ROWS)
}

fn client_slot(host: &dyn ClientHost, k: usize) -> Option<ItemStack> {
    host.local_player()?.container_menu(host)?.slot(host, k)?
}

fn carried(host: &dyn ClientHost) -> Option<ItemStack> {
    host.local_player()?.container_menu(host)?.carried(host)?
}

fn lines_of(host: &dyn ClientHost, prefix: &str) -> Vec<String> {
    (1..20).map_while(|i| host.translate(&format!("{prefix}{i}"))).collect()
}

// ---- The screen

pub(crate) fn menu_screen(_host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    if open.menu != PANEL {
        return None;
    }
    fresh(open.pos);
    let mut slots: Vec<Option<ScreenSlot>> = Vec::new();
    for i in 0..9 {
        slots.push(Some(slot_at([7.0 + (i % 3) as f32 * 18.0, 16.0 + (i / 3) as f32 * 18.0])));
    }
    // The result is drawn by the screen and taken by a button (SlotCraftingWrapper).
    slots.push(None);
    slots.push(Some(slot_at([233.0, 7.0])));
    for i in 0..15 {
        slots.push(Some(slot_at([7.0 + (i % 5) as f32 * 18.0, 82.0 + (i / 5) as f32 * 18.0])));
    }
    let layout = MenuScreenLayout { width: W, height: H, slots, inventory_y: 148.0, inventory_x: 39.0, own_labels: true, own_background: true, ..MenuScreenLayout::default() };
    Some(
        MenuScreen::new(layout)
            .with_draw(|host, frame, d| draw(host, frame.data, d, frame.origin))
            .with_click(|host, frame, right| click(host, frame.data, frame.at, right))
            .with_tooltip(|host, frame, _slot, lines| tooltip(host, frame.data, frame.at, lines)),
    )
}

fn shift(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

fn ctrl(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.control") || host.is_key_down("key.keyboard.right.control")
}

fn jei_text(host: &dyn ClientHost) -> Option<String> {
    let mut out = None;
    mod_api::if_installed!(host, jei, {
        out = ::jei::gui::client_state().lock().ok().map(|state| state.search_text.clone());
    });
    out
}

fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2]) {
    if data.len() < 64 {
        return;
    }
    let mouse = cs(|c| {
        c.data = data.to_vec();
        c.mouse
    });
    // GuiInventoryPanel.drawGuiContainerBackgroundLayer.
    spr(d, TEX, o, [0.0, 0.0], [0.0, 0.0, 232.0, 232.0]);
    spr(d, TEX, o, [232.0, 0.0], [232.0, 0.0, 24.0, 68.0]);
    let has_recipe = data[P_CRAFT] & 1 != 0;
    let new_recipe = data[P_CRAFT] & 2 != 0;
    if cs(|c| c.helper) || has_recipe {
        let hover = inside(REFILL, mouse);
        let u = if hover { if shift(host) { 48.0 } else { 24.0 } } else { 0.0 };
        spr(d, TEX2, o, [REFILL[0] - 2.0, REFILL[1] - 2.0], [u, 232.0, 24.0, 24.0]);
    }
    spr(d, TEX2, o, [LEFT[0], LEFT[1]], [0.0, 0.0, 42.0, 208.0]);
    let n_recipes = data[P_RECIPES].clamp(0, MAX_RECIPES as i32) as usize;
    let recipes = cs(|c| c.recipes.clone());
    for i in 0..MAX_RECIPES {
        let r = recipe_button(i);
        let enabled = i < n_recipes || (i == n_recipes && new_recipe);
        if !enabled {
            continue;
        }
        button(d, o, r, false, mouse);
        match recipes.get(i).and_then(|(_, res)| res.clone()) {
            Some(res) if i < n_recipes => {
                // ItemStackButton: the result at 0.7 scale, 3 pixels in.
                d.item_stack(&res, [o[0] + r[0] + 3.0 * 0.7, o[1] + r[1] + 3.0 * 0.7], 16.0 * 0.7);
            }
            _ => icon(d, o, [r[0], r[1]], ICON_QUESTION, [16.0, 16.0], [16.0, 16.0]),
        }
    }
    // The fuel tank (not drawn when `inventoryPanelFree`).
    if !super::db::free() {
        spr(d, TEX, o, [11.0, 147.0], [232.0, 163.0, 18.0, 49.0]);
        let tank = machines2::tank_data(data, D_TANK0);
        if let Some(f) = &tank.fluid {
            machines2::gui_tank(d, o, f, tank.capacity, tank.amount, [12.0, 148.0, 16.0, 47.0]);
        }
    }
    // The return / storage area's button and header.
    let exdis = data[P_EXDIS] != 0;
    let over = inside(RETURN_BTN, mouse);
    let w = match (exdis, over) {
        (true, true) => [200.0, 80.0],
        (true, false) => [200.0, 64.0],
        (false, true) => [200.0, 88.0],
        (false, false) => [200.0, 72.0],
    };
    ec(d, o, [7.0, 72.0], [w[0], w[1], 8.0, 8.0]);
    let header = 0xFF40_4040;
    let focused = 0xFF64_8494;
    text(d, &lang(host, "enderio.gui.inventorypanel.header.crafting", "Crafting grid"), o[0] + 7.0, o[1] + 6.0, header, false);
    let area = if exdis {
        lang(host, "enderio.gui.inventorypanel.header.storage", "Storage area")
    } else {
        lang(host, "enderio.gui.inventorypanel.header.return", "Return area")
    };
    text(d, &area, o[0] + 17.0, o[1] + 72.0, if over { focused } else { header }, false);
    text(d, &lang(host, "container.inventory", "Inventory"), o[0] + 38.0, o[1] + 138.0, header, false);
    // The clear button (MultiIconButton X_BUT).
    let cu = if inside(CLEAR, mouse) { [200.0, 48.0] } else { [200.0, 32.0] };
    ec(d, o, [CLEAR[0], CLEAR[1]], [cu[0], cu[1], 8.0, 8.0]);
    // The result.
    if let Some(res) = client_slot(host, SLOT_RESULT) {
        let n = res.count();
        let label = (n > 1).then(|| n.to_string());
        d.gui_draw_item_with(&res, [o[0] + RESULT[0], o[1] + RESULT[1]], label.as_deref());
    }
    // The sort and sync buttons, the filter card's ghost.
    let (sort, sync) = cs(|c| (c.sort, c.sync));
    button(d, o, SORT, false, mouse);
    icon(d, o, [SORT[0], SORT[1]], ICON_SORTS[(sort >> 1).clamp(0, 2) as usize], [16.0, 16.0], [16.0, 16.0]);
    icon(d, o, [SORT[0], SORT[1]], if sort & 1 != 0 { ICON_SORT_UP } else { ICON_SORT_DOWN }, [16.0, 16.0], [16.0, 16.0]);
    let jei = jei_text(host).is_some();
    button(d, o, SYNC, sync, mouse);
    icon(d, o, [SYNC[0], SYNC[1]], if sync { ICON_TICK } else { ICON_CROSS }, [16.0, 16.0], [16.0, 16.0]);
    if !jei {
        fill(d, o, SYNC, 0x80A0_A0A0);
    }
    let card = client_slot(host, SLOT_FILTER);
    if card.is_none() {
        // GhostBackgroundItemSlot: the basic item filter, greyed.
        if let Some(st) = new_stack("enderio:basic_item_filter", 1) {
            d.item_stack(&st, [o[0] + FILTER_SLOT[0], o[1] + FILTER_SLOT[1]], 16.0);
            ui::spr_alpha(d, TEX, o, [FILTER_SLOT[0], FILTER_SLOT[1]], [FILTER_SLOT[0], FILTER_SLOT[1], 16.0, 16.0], 0.75);
        }
    }
    // JEI sync in: updateFromJEI.
    if sync && let Some(t) = jei_text(host) {
        cs(|c| {
            if !t.is_empty() && t != c.filter {
                c.filter = t.clone();
                c.external = Some(t);
            }
        });
    }
    // The text field: enabled while active; offline or without a connection it is emptied and says so.
    let active = data[P_ACTIVE] != 0;
    let conn = data[P_CONN] != 0;
    let info = 0xFF70_7070;
    let (filter, focus) = cs(|c| {
        if !active && c.settled {
            c.filter.clear();
            c.focus = false;
        }
        (c.filter.clone(), c.focus)
    });
    if active {
        if !focus && filter.is_empty() {
            text(d, &lang(host, "enderio.gui.inventorypanel.info.filter", "<filter by name>"), o[0] + FIELD[0], o[1] + FIELD[1], info, false);
        } else {
            let mut s = filter.clone();
            if focus && (ui::ticks() / 6) % 2 == 0 {
                s.push('_');
            }
            text(d, &s, o[0] + FIELD[0], o[1] + FIELD[1], 0xFFE0_E0E0, true);
        }
    } else if conn {
        text(d, &lang(host, "enderio.gui.inventorypanel.info.offline", "<Out of Fuel>"), o[0] + FIELD[0], o[1] + FIELD[1], info, false);
    } else {
        text(d, &lang(host, "enderio.gui.inventorypanel.info.noconnection", "<No Connection>"), o[0] + FIELD[0], o[1] + FIELD[1], info, false);
    }
    // The list (only with a connection: getDatabaseClient).
    if conn {
        update_view(host, card.clone());
    } else {
        cs(|c| {
            c.view.clear();
            c.view_key = None;
        });
    }
    let (shown, scroll, most) = cs(|c| {
        let most = scroll_max(c);
        c.scroll = c.scroll.min(most);
        let start = c.scroll * COLS;
        let shown: Vec<(ItemStack, u32)> =
            c.view.iter().skip(start).take(COLS * ROWS).filter_map(|id| c.entries.get(id).map(|e| (e.stack.clone(), e.count))).collect();
        (shown, c.scroll, most)
    });
    for (i, (stack, n)) in shown.iter().enumerate() {
        let r = ghost_at(i);
        let at = [o[0] + r[0], o[1] + r[1]];
        d.item_stack(stack, at, 16.0);
        let small = crate::config::bool(crate::config::k::INVPANEL_INVENTORY_PANEL_SCALE_TEXT);
        if let Some(s) = count_text_scaled(*n, small) {
            // inventoryPanelScaleText: at 2/3 scale, right-aligned in the slot's corner; else full size.
            let scale = if small { 0.666_666 } else { 1.0 };
            let pad = if small { 1.0 } else { 0.0 };
            let w = d.text_width(&s);
            d.text_scaled(&s, [at[0] + 16.0 - (w + pad) * scale, at[1] + 16.0 - 8.0 * scale], scale, 0xFFFF_FFFF, true);
        }
        if inside(r, mouse) {
            d.fill([at[0], at[1], 16.0, 16.0], 0x80FF_FFFF);
        }
    }
    draw_scrollbar(d, o, scroll, most, mouse);
    // The enderman head: reanimated while the panel is active and connected.
    let head = if active && conn { "enderio:reanimated_tormented_enderman_head" } else { "enderio:tormented_enderman_head" };
    if let Some(st) = new_stack(head, 1) {
        d.item_stack(&st, [o[0] + 4.0, o[1] + 189.0], 32.0);
    }
    // A stored recipe's ingredients beside its button (the RecipeTooltipFontRenderer's grid in Java's tooltip).
    if let Some(i) = (0..n_recipes).find(|i| inside(recipe_button(*i), mouse)) {
        if let Some((slots, _)) = recipes.get(i) {
            let r = recipe_button(i);
            let (x, y) = (r[0] + 20.0, r[1]);
            fill(d, o, [x - 1.0, y - 1.0, 56.0, 56.0], 0xF010_0010);
            for (k, s) in slots.iter().enumerate() {
                if let Some(s) = s {
                    d.item_stack(s, [o[0] + x + (k % 3) as f32 * 18.0, o[1] + y + (k / 3) as f32 * 18.0], 16.0);
                }
            }
        }
    }
}

/// VScrollbar.drawScrollbar: the arrows, and the thumb while there is something to scroll.
fn draw_scrollbar(d: &mut dyn DrawContext, o: [f32; 2], scroll: usize, most: usize, mouse: [f32; 2]) {
    let [x, y, w, h] = SCROLL;
    let up = [x, y, 11.0, 8.0];
    let down = [x, y + h - 8.0, 11.0, 8.0];
    ec(d, o, [up[0], up[1]], [if inside(up, mouse) { 234.0 } else { 212.0 }, 64.0, 11.0, 8.0]);
    ec(d, o, [down[0], down[1]], [if inside(down, mouse) { 234.0 } else { 212.0 }, 72.0, 11.0, 8.0]);
    if most > 0 {
        let area = h - 16.0;
        let ty = y + 8.0 + (area - 8.0) * scroll as f32 / most as f32;
        let hover = inside([x, ty, w, 8.0], mouse);
        let dragging = cs(|c| c.dragging);
        let v = if dragging { [245.0, 88.0] } else if hover { [234.0, 88.0] } else { [234.0, 80.0] };
        ec(d, o, [x, ty], [v[0], v[1], 11.0, 8.0]);
    }
}

fn scroll_to(c: &mut C, mouse_y: f32) {
    let most = scroll_max(c);
    let len = SCROLL[3] - 16.0 - 8.0;
    if len > 0.0 {
        let pos = mouse_y - (SCROLL[1] + 8.0 + 4.0);
        c.scroll = ((pos * most as f32 / len).round().max(0.0) as usize).min(most);
    }
}

/// The entry under the pointer: its id and stack.
fn entry_at(at: [f32; 2]) -> Option<(u32, ItemStack, u32)> {
    let i = (0..COLS * ROWS).find(|i| inside(ghost_at(*i), at))?;
    cs(|c| {
        let id = *c.view.get(c.scroll * COLS + i)?;
        let e = c.entries.get(&id)?;
        Some((id, e.stack.clone(), e.count))
    })
}

/// A fetch: the generation first (the server checks the list is the one it has), the fetch on the next tick.
fn fetch(id: u32, action: i32) -> Option<i32> {
    let b = fetch_button(id, action)?;
    let generation = cs(|c| c.seen_gen);
    ui::with_ui(|u| u.queued.push(b));
    Some(B_GEN | (generation & 0x03FF_FFFF) as i32)
}

fn click(host: &dyn ClientHost, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    if data.len() < 64 {
        return None;
    }
    let sh = shift(host);
    cs(|c| c.focus = inside(FIELD, at) && data[P_ACTIVE] != 0);
    if inside(FIELD, at) {
        return None;
    }
    // The scroll bar: the arrows step, the track jumps and drags.
    let [x, y, w, h] = SCROLL;
    if inside([x, y, w, 8.0], at) {
        cs(|c| c.scroll = c.scroll.saturating_sub(1));
        return None;
    }
    if inside([x, y + h - 8.0, w, 8.0], at) {
        cs(|c| c.scroll = (c.scroll + 1).min(scroll_max(c)));
        return None;
    }
    if inside(SCROLL, at) {
        cs(|c| {
            if scroll_max(c) > 0 {
                c.dragging = true;
                scroll_to(c, at[1]);
            }
        });
        return None;
    }
    // ghostSlotClicked.
    if let Some((id, _, _)) = entry_at(at) {
        let action = if right {
            if ctrl(host) { A_CTRL_RIGHT } else { A_RIGHT }
        } else if sh {
            A_SHIFT_LEFT
        } else {
            A_LEFT
        };
        return fetch(id, action);
    }
    if inside(RESULT, at) {
        return Some(if sh { B_CRAFT + 1 } else { B_CRAFT });
    }
    if inside(REFILL, at) && data[P_CRAFT] & 1 != 0 && !right {
        cs(|c| c.helper = true);
        return Some(if sh { B_REFILL + 1 } else { B_REFILL });
    }
    if inside(RETURN_BTN, at) && !right {
        return Some(B_EXTRACTION);
    }
    if inside(CLEAR, at) && !right {
        cs(|c| c.helper = false);
        return Some(B_CLEAR);
    }
    if inside(SORT, at) {
        // toggleSortOrder(next): forwards on left, back on right; each press flips the direction.
        let next = cs(|c| {
            let order = c.sort >> 1;
            let invert = c.sort & 1 != 0;
            let order = if !right && invert {
                (order + 1) % 3
            } else if right && !invert {
                (order + 2) % 3
            } else {
                order
            };
            c.sort = (order << 1) | i32::from(!invert);
            c.view_key = None;
            c.sort
        });
        return Some(B_SORT + next);
    }
    if inside(SYNC, at) && !right {
        if jei_text(host).is_none() {
            return None;
        }
        let v = cs(|c| {
            c.sync = !c.sync;
            c.sync
        });
        return Some(B_SYNC + i32::from(v));
    }
    let n = data[P_RECIPES].clamp(0, MAX_RECIPES as i32) as usize;
    for i in 0..MAX_RECIPES {
        if !inside(recipe_button(i), at) {
            continue;
        }
        if i < n {
            if right && ctrl(host) {
                return Some(B_DELETE + i as i32);
            }
            if !right {
                cs(|c| c.helper = true);
                return Some(if sh { B_LOAD_STACKS } else { B_LOAD } + i as i32);
            }
        } else if i == n && !ctrl(host) && data[P_CRAFT] & 2 != 0 {
            return Some(B_STORE);
        }
        return None;
    }
    None
}

fn push_lines(out: &mut Vec<(Text, u32)>, lines: Vec<String>) {
    push_legacy_lines(out, lines);
}

fn tooltip(host: &dyn ClientHost, data: &[i32], at: [f32; 2], out: &mut Vec<(Text, u32)>) {
    cs(|c| c.mouse = at);
    if data.len() < 64 {
        return;
    }
    if let Some((_, stack, n)) = entry_at(at) {
        let lines = ItemResource::of(&stack).tooltip(host, false, false).unwrap_or_default();
        for l in lines {
            if let TooltipElement::Text(t, colour) = l {
                out.push((t, colour));
            }
        }
        if out.is_empty() {
            out.push((host.hover_name(&stack).unwrap_or_else(|_| Text::literal(sid(&stack))), u32::MAX));
        }
        if n >= 1000 {
            let line = lang(host, "enderio.gui.inventorypanel.tooltip.itemsstored", "Items Stored: %s").replacen("%s", &n.to_string(), 1);
            out.push((legacy_text(&format!("§f{line}")), u32::MAX));
        }
        return;
    }
    let mut lines: Vec<String> = Vec::new();
    let p = "enderio.gui.inventorypanel.tooltip.";
    if inside(RETURN_BTN, at) {
        lines = lines_of(host, &format!("{p}{}.line", if data[P_EXDIS] != 0 { "storage" } else { "return" }));
    } else if inside(FILTER_SLOT, at) && client_slot(host, SLOT_FILTER).is_none() {
        lines = lines_of(host, &format!("{p}filterslot.line"));
    } else if inside(REFILL, at) && (cs(|c| c.helper) || data[P_CRAFT] & 1 != 0) {
        lines = lines_of(host, &format!("{p}refill.line"));
    } else if inside(CLEAR, at) {
        lines = lines_of(host, &format!("{p}clear.line"));
    } else if !super::db::free() && inside(FUEL_TANK, at) {
        let t = machines2::tank_data(data, D_TANK0);
        lines.push(lang(host, &format!("{p}fuelTank"), "Nutrient Tank"));
        let fluid = t.fluid.as_deref().map(|f| host.fluid_name(f)).unwrap_or_default();
        lines.push(format!("{} / {} mB {fluid}", commas(i64::from(t.amount)), commas(i64::from(t.capacity))).trim_end().to_owned());
    } else if inside(SORT, at) {
        let sort = cs(|c| c.sort).max(0);
        let name = ["name", "mod", "count"][(sort >> 1).clamp(0, 2) as usize];
        lines = lines_of(host, &format!("{p}sort.{name}_{}.line", if sort & 1 != 0 { "up" } else { "down" }));
    } else if inside(SYNC, at) {
        let sync = cs(|c| c.sync);
        let enabled = lang(host, "enderio.gui.enabled", "Enabled");
        let disabled = lang(host, "enderio.gui.disabled", "Disabled");
        if jei_text(host).is_some() {
            lines.push(lang(host, &format!("{p}sync.jei"), "JEI Sync"));
            if sync {
                lines.push(enabled);
                lines.push(lang(host, &format!("{p}sync.jei.line1"), ""));
                lines.push(lang(host, &format!("{p}sync.jei.line2"), ""));
            } else {
                lines.push(disabled);
            }
        } else {
            lines.push(lang(host, &format!("{p}sync"), "NEI/JEI Sync"));
            lines.push(if sync { enabled } else { disabled });
        }
    } else {
        let n = data[P_RECIPES].clamp(0, MAX_RECIPES as i32) as usize;
        if let Some(i) = (0..MAX_RECIPES).find(|i| inside(recipe_button(*i), at)) {
            if i < n {
                let name = cs(|c| c.recipes.get(i).and_then(|r| r.1.clone()))
                    .and_then(|s| host.hover_name(&s).ok().map(|t| host.text_string(&t)))
                    .unwrap_or_default();
                lines.push(format!("§e{name}"));
                lines.push(format!("§7{}", lang(host, &format!("{p}recipe.load"), "CLICK to load recipe")));
                lines.push(format!("§7{}", lang(host, &format!("{p}recipe.loadstacks"), "SHIFT-CLICK to load recipe with stacks")));
                lines.push(format!("§7{}", lang(host, &format!("{p}recipe.delete"), "CTRL-RIGHT-CLICK to delete recipe")));
            } else if i == n && data[P_CRAFT] & 2 != 0 {
                lines.push(lang(host, &format!("{p}recipe.store"), "CLICK to store recipe"));
            }
        }
    }
    lines.retain(|l| !l.is_empty());
    push_lines(out, lines);
}

// ---- Input through the global screen hooks

fn ours(screen: &ScreenView<'_>) -> bool {
    screen.menu == Some(PANEL)
}

/// mouseWheel: over the list, the list scrolls; with shift over an entry, one of it into the cursor.
pub(crate) fn scrolled(host: &dyn ClientHost, screen: &ScreenView<'_>, by: f64) -> bool {
    if !ours(screen) || by == 0.0 {
        return false;
    }
    let at = [screen.mouse[0] - screen.rect[0], screen.mouse[1] - screen.rect[1]];
    if !inside(INV_AREA, at) || cs(|c| c.dragging) {
        return false;
    }
    if shift(host) {
        if let Some((id, stack, _)) = entry_at(at) {
            let cur = carried(host);
            if cur.is_none_or(|c| c.is_stackable_with(&stack)) {
                if let Some(g) = fetch(id, A_WHEEL) {
                    ui::with_ui(|u| u.queued.insert(0, g));
                }
            }
        }
        return true;
    }
    cs(|c| {
        let most = scroll_max(c);
        c.scroll = if by > 0.0 { c.scroll.saturating_sub(1) } else { (c.scroll + 1).min(most) };
    });
    true
}

pub(crate) fn dragged(screen: &ScreenView<'_>) -> bool {
    if !ours(screen) || !cs(|c| c.dragging) {
        return false;
    }
    let y = screen.mouse[1] - screen.rect[1];
    cs(|c| scroll_to(c, y));
    true
}

pub(crate) fn released(screen: &ScreenView<'_>) -> bool {
    ours(screen) && cs(|c| std::mem::take(&mut c.dragging))
}

fn typed(c: &mut C) {
    c.view_key = None;
    // onTextFieldChanged: with sync on, typing goes into JEI's box.
    if c.sync && c.focus {
        c.to_jei = Some(c.filter.clone());
    }
}

pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    if !ours(screen) || !cs(|c| c.focus) {
        return false;
    }
    match key {
        "key.keyboard.backspace" => {
            cs(|c| {
                c.filter.pop();
                typed(c);
            });
            true
        }
        "key.keyboard.escape" => false,
        _ => true,
    }
}

pub(crate) fn char_typed(screen: &ScreenView<'_>, ch: char) -> bool {
    if !ours(screen) || !cs(|c| c.focus) {
        return false;
    }
    if !ch.is_control() {
        cs(|c| {
            // GuiTextField's default limit, 32 characters.
            if c.filter.chars().count() < 32 {
                c.filter.push(ch);
                typed(c);
            }
        });
    }
    true
}

pub(crate) fn closed() {
    cs(|c| *c = C::default());
}

/// `client_tick_post`: syncSettingsChange's filter text to the server (none while it is JEI's own text), JEI's box.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let open = host.local_player().and_then(|p| p.container_menu(&*host)).and_then(|m| m.kind(&*host).flatten());
    if open.as_deref() != Some(PANEL) {
        return;
    }
    let (send, to_jei) = cs(|c| {
        if !c.settled {
            return (None, None);
        }
        let text = if c.sync && c.external.as_deref() == Some(c.filter.as_str()) { String::new() } else { c.filter.clone() };
        let send = (c.sent_filter.as_deref() != Some(text.as_str())).then(|| {
            c.sent_filter = Some(text.clone());
            text
        });
        (send, c.to_jei.take())
    });
    if let Some(text) = send {
        let mut bytes = vec![1u8];
        bytes.extend_from_slice(text.as_bytes());
        let _ = host.send_payload_to_server(&PayloadId(CHANNEL.to_owned()), PayloadBytes(bytes));
    }
    if let Some(t) = to_jei {
        mod_api::if_installed!(host, jei, {
            if let Ok(mut state) = ::jei::gui::client_state().lock() {
                // TODO(814d486): ScreenWidgets cannot set the value of the mounted JEI EditBox.
                state.set_search_text(&t);
            }
        });
        let _ = t;
    }
}

/// getBlockingAreas: the stored recipe column and the right-hand tab, which JEI's list keeps clear of.
#[cfg(feature = "jei")]
pub(crate) fn extra_areas(screen: &ScreenView<'_>) -> Vec<[f32; 4]> {
    if !ours(screen) {
        return Vec::new();
    }
    let [x, y, _, _] = screen.rect;
    vec![[x + LEFT[0], y + LEFT[1], LEFT[2], LEFT[3]], [x + 232.0, y, 24.0, 68.0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_as_drawn() {
        assert_eq!(count_text(1), None);
        assert_eq!(count_text(64).as_deref(), Some("64"));
        assert_eq!(count_text(999).as_deref(), Some("999"));
        assert_eq!(count_text(1000).as_deref(), Some("1k"));
        assert_eq!(count_text(1500).as_deref(), Some("1.5k"));
        assert_eq!(count_text(12_345).as_deref(), Some("12.3k"));
        assert_eq!(count_text(2_000_000).as_deref(), Some("2m"));
        assert_eq!(count_text(2_750_000).as_deref(), Some("2.7m"));
    }

    #[test]
    fn search_words() {
        assert!(matches("", "iron ingot", "minecraft"));
        assert!(matches("iron", "iron ingot", "minecraft"));
        assert!(matches("ingot iron", "iron ingot", "minecraft"));
        assert!(!matches("gold", "iron ingot", "minecraft"));
        assert!(matches("@mine", "iron ingot", "minecraft"));
        assert!(!matches("@enderio", "iron ingot", "minecraft"));
        assert!(matches("@ iron", "iron ingot", "minecraft"));
        assert!(matches("IRON", "iron ingot", "minecraft"));
    }
}
