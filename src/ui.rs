//! Ender IO's machine and capacitor bank screens (spec-machines 3), drawn from the jar's own GUI textures
//! (gui/40/*, widgetsv2 at 2x, the power bar strip overlay.png) and EnderCore's button frames, at Java's slot
//! positions. A screen only asks: each press is a menu button the server checks and applies (`menu_button`).
//!
//! The fork's block-entity screen hooks: `screen` lays the slots out (both sides), `screen_draw` draws from the menu's
//! data slots, `screen_click` returns the button to send (or keeps a click for the client's own state: the redstone
//! picker, the IO overlay), `screen_tooltip` gives the lines (and the pointer); drags, the wheel and the bank's text
//! fields go through the global `screen_*_pre` hooks.

use crate::bank::{self, *};
use crate::machine::*;
use crate::machines2;
use crate::util::*;
use mod_api::*;
use std::sync::Mutex;

pub(crate) const WIDGETS: &str = "enderio:gui/40/widgetsv2";
const EC_WIDGETS: &str = "enderio:gui/endercore_widgets";
const OVERLAY: &str = "enderio:gui/overlay";

// IconEIO (widgetsv2, 256-space UVs).
pub(crate) const ICON_RS: [[f32; 2]; 4] = [[96.0, 224.0], [80.0, 224.0], [64.0, 224.0], [112.0, 224.0]];
pub(crate) const ICON_IO_UP: [f32; 2] = [16.0, 224.0];
pub(crate) const ICON_IO_DOWN: [f32; 2] = [32.0, 224.0];
pub(crate) const ICON_CAPACITOR: [f32; 2] = [208.0, 160.0];
const ICON_ALLOY: [[f32; 2]; 3] = [[16.0, 144.0], [32.0, 144.0], [0.0, 144.0]];
const ICON_WHATSIT: [f32; 2] = [128.0, 208.0];
// EnderWidget (EnderCore widgets.png).
pub(crate) const BUTTON: [f32; 2] = [0.0, 208.0];
pub(crate) const BUTTON_HIGHLIGHT: [f32; 2] = [16.0, 208.0];
pub(crate) const BUTTON_DOWN: [f32; 2] = [48.0, 208.0];
pub(crate) const BUTTON_DOWN_HIGHLIGHT: [f32; 2] = [64.0, 208.0];

/// LangPower.RFt: "%s µI/t".
pub(crate) fn rft(v: i64) -> String {
    format!("{} µI/t", commas(v))
}

pub(crate) fn ticks() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    (START.get_or_init(std::time::Instant::now).elapsed().as_millis() / 50) as u64
}

pub(crate) fn inside(r: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
}

pub(crate) fn spr(d: &mut dyn DrawContext, tex: &str, o: [f32; 2], at: [f32; 2], uv: [f32; 4]) {
    d.sprite(tex, uv, [o[0] + at[0], o[1] + at[1], uv[2], uv[3]], None);
}

/// Part of a GUI texture drawn at `alpha` (the ghost slots' grey-out).
pub(crate) fn spr_alpha(d: &mut dyn DrawContext, tex: &str, o: [f32; 2], at: [f32; 2], uv: [f32; 4], alpha: f32) {
    let a = ((alpha.clamp(0.0, 1.0) * 255.0).round() as u32) << 24;
    d.sprite(tex, uv, [o[0] + at[0], o[1] + at[1], uv[2], uv[3]], Some(a | 0x00FF_FFFF));
}

/// A widgetsv2 icon (its PNG is 512 for a 256 map), drawn `size` big.
pub(crate) fn icon(d: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], uv: [f32; 2], wh: [f32; 2], size: [f32; 2]) {
    d.sprite(WIDGETS, [uv[0] * 2.0, uv[1] * 2.0, wh[0] * 2.0, wh[1] * 2.0], [o[0] + at[0], o[1] + at[1], size[0], size[1]], None);
}

pub(crate) fn frame(d: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], uv: [f32; 2]) {
    ec(d, o, at, [uv[0], uv[1], 16.0, 16.0]);
}

/// An EnderCore widget (EnderWidget's map is 256 square; its PNG is 512, so the texture's pixels are twice the map's).
pub(crate) fn ec(d: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], uv: [f32; 4]) {
    d.sprite(EC_WIDGETS, [uv[0] * 2.0, uv[1] * 2.0, uv[2] * 2.0, uv[3] * 2.0], [o[0] + at[0], o[1] + at[1], uv[2], uv[3]], None);
}

pub(crate) fn ec_stretch(d: &mut dyn DrawContext, o: [f32; 2], uv: [f32; 4], dst: [f32; 4]) {
    d.sprite(EC_WIDGETS, [uv[0] * 2.0, uv[1] * 2.0, uv[2] * 2.0, uv[3] * 2.0], [o[0] + dst[0], o[1] + dst[1], dst[2], dst[3]], None);
}

pub(crate) fn fill(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], argb: u32) {
    d.fill([o[0] + r[0], o[1] + r[1], r[2], r[3]], argb);
}

pub(crate) fn text(d: &mut dyn DrawContext, s: &str, x: f32, y: f32, argb: u32, shadow: bool) {
    d.text(s, [x, y], argb, shadow);
}

// ---- The client's screen state (one screen open at a time)

#[derive(Default)]
pub(crate) struct Ui {
    pub pos: Option<Pos>,
    pub block: String,
    pub data: Vec<i32>,
    /// The pointer over the open screen, from its origin (screen_tooltip is asked each frame with it).
    pub mouse: [f32; 2],
    /// The redstone picker open: 0 the machine's, 1 the bank's input, 2 its output.
    picker: Option<usize>,
    io_open: bool,
    io_since: Option<std::time::Instant>,
    yaw: f32,
    pitch: f32,
    distance: f32,
    neighbours: bool,
    dragging: bool,
    hover_face: Option<usize>,
    field: Option<usize>,
    texts: [String; 2],
    settings_seen: i32,
    /// Buttons to send on the next client tick (a press from a hook that can't send one).
    pub queued: Vec<i32>,
    /// The GUI's size (the drag turns by a fraction of it).
    size: [f32; 2],
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

pub(crate) fn with_ui<T>(f: impl FnOnce(&mut Ui) -> T) -> T {
    let mut g = UI.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Ui::default))
}

/// The state for the open screen: fresh when another block's screen opened.
fn sync(host: &dyn ClientHost, block: &str) {
    let pos = host.screen_pos();
    with_ui(|u| {
        if u.pos != pos || u.block != block {
            *u = Ui { pos, block: block.to_owned(), distance: 5.0, settings_seen: -1, ..Ui::default() };
        }
    });
}

/// Sends a menu button press to the server (ContainerButtonClick), from a hook that can't return one.
pub(crate) fn send_button(host: &mut dyn ClientHost, id: i32) {
    let Some(menu) = host.local_player().and_then(|p| p.container_menu(&*host)) else { return };
    menu.click_button(host, id);
}

pub(crate) fn ours(block: &str) -> bool {
    mach(block).is_some() || bank(block).is_some()
}

/// GuiContainerBaseEIO.getBlockingAreas of the open machine screen `block` (window-relative), which JEI's item list
/// keeps clear of: the tabs (the transceiver's, the power monitors'), the IO configuration overlay while it is open,
/// and the farming station's tank (GuiFarmStation). The inventory panel reports its own (`invpanel/client.rs`).
pub(crate) fn blocking_areas(block: &str) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    if let Some(m) = mach(block) {
        if crate::invpanel::ours(m) {
            return out;
        }
        if crate::transceiver::is(m) {
            out.extend(crate::transceiver::tab_areas());
        }
        if m.kind == Kind::Monitor {
            out.extend(crate::power::tab_areas(m));
        }
        if m.kind == Kind::Farm {
            out.push([-42.0, 3.0, 42.0, 69.0]);
        }
    }
    if ours(block) && has_io_button(block) && with_ui(|u| u.io_open && u.block == block) {
        out.push(overlay_rect(block));
    }
    out
}

fn has_redstone_button(m: &Mach) -> bool {
    if crate::transceiver::is(m) {
        return crate::transceiver::tab() == 0;
    }
    if crate::invpanel::ours(m) {
        return crate::invpanel::side_buttons(m).0.is_some();
    }
    if crate::power::ours(m) {
        return crate::power::side_buttons(m).0.is_some();
    }
    m.level > 0 && m.kind != Kind::Enchanter
}

// GuiMachineBase: the side buttons at xSize - 5 - 16; GuiWiredCharger.getButtonXPos 195; the enchanter has none.
fn side_x(block: &str) -> f32 {
    if let Some(x) = mach(block).and_then(crate::automation::side_x) {
        return x;
    }
    match mach(block).map(|m| m.kind) {
        Some(Kind::Charger) => 195.0,
        // GuiTransceiver: 256 wide.
        Some(Kind::Transceiver) => 235.0,
        _ => 155.0,
    }
}
pub(crate) fn rs_button(block: &str) -> [f32; 4] {
    // GuiVacuumChest: the redstone button at (xSize - 16 - 7, 104).
    if let Some(r) = mach(block).filter(|m| crate::power::ours(m)).and_then(|m| crate::power::side_buttons(m).0).or_else(|| mach(block).and_then(crate::obelisk::rs_button)) {
        return r;
    }
    [side_x(block), 5.0, 16.0, 16.0]
}
pub(crate) fn io_button_of(block: &str) -> [f32; 4] {
    if let Some(r) = mach(block).filter(|m| crate::invpanel::ours(m)).and_then(|m| crate::invpanel::side_buttons(m).1) {
        return r;
    }
    if let Some(r) = mach(block).filter(|m| crate::power::ours(m)).and_then(|m| crate::power::side_buttons(m).1) {
        return r;
    }
    [side_x(block), 24.0, 16.0, 16.0]
}
fn has_io_button(block: &str) -> bool {
    if mach(block).is_some_and(crate::transceiver::is) {
        return crate::transceiver::tab() == 0;
    }
    if let Some(m) = mach(block).filter(|m| crate::power::ours(m)) {
        return crate::power::side_buttons(m).1.is_some();
    }
    // GuiContainerBaseEIO (the vacuums) has no IO button.
    !mach(block).is_some_and(|m| matches!(m.kind, Kind::Enchanter | Kind::Vacuum | Kind::XpVacuum))
}
/// GuiOverlayIoConfig: (5 + left offset, ySize - 85, xSize - right offset - 10, 80); the charger's offsets are 21 and 42.
pub(crate) fn overlay_rect(block: &str) -> [f32; 4] {
    if let Some(r) = mach(block).and_then(crate::automation::overlay_rect) {
        return r;
    }
    match mach(block).map(|m| m.kind) {
        Some(Kind::Charger) => [26.0, 81.0, 166.0, 80.0],
        // GuiTransceiver: offsets 38 and 78 on a 256 wide screen.
        Some(Kind::Transceiver) => [43.0, 81.0, 168.0, 80.0],
        // GuiExperienceObelisk: ySize 116.
        Some(Kind::XpObelisk) => [5.0, 31.0, 166.0, 80.0],
        _ => OVERLAY_RECT,
    }
}

const RS_BUTTON: [f32; 4] = [155.0, 5.0, 16.0, 16.0];
const IO_BUTTON: [f32; 4] = [155.0, 24.0, 16.0, 16.0];
const MODE_BUTTON: [f32; 4] = [155.0, 62.0, 16.0, 16.0];
const BANK_IN_RS: [f32; 4] = [152.0, 18.0, 16.0, 16.0];
const BANK_OUT_RS: [f32; 4] = [152.0, 36.0, 16.0, 16.0];
const BANK_IO: [f32; 4] = [152.0, 56.0, 16.0, 16.0];
const FIELDS: [[f32; 4]; 2] = [[80.0, 18.0, 68.0, 16.0], [80.0, 36.0, 68.0, 16.0]];
/// GuiOverlayIoConfig on a 176x166 screen: (5, ySize - 85, xSize - 10, 80).
const OVERLAY_RECT: [f32; 4] = [5.0, 81.0, 166.0, 80.0];

// ---- Layout

pub(crate) fn machine_slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    let all: Vec<[f32; 2]> = match m.kind {
        Kind::Alloy => vec![[54.0, 17.0], [79.0, 7.0], [103.0, 17.0], [79.0, 57.0], [12.0, 60.0]],
        Kind::Sag => vec![[80.0, 12.0], [122.0, 23.0], [49.0, 59.0], [70.0, 59.0], [91.0, 59.0], [112.0, 59.0], [12.0, 60.0]],
        Kind::Stirling => vec![[80.0, 34.0], [12.0, 60.0]],
        Kind::Transceiver => return crate::transceiver::slots(),
        k if k.world() => return crate::obelisk::slots(m),
        _ => return machines2::slots(m),
    };
    (0..m.slots).map(|i| if m.kind == Kind::Sag && m.level == 0 && i == 1 { None } else { all.get(i).copied() }).collect()
}

/// The slots the screen has places for: None for one it hides (the server keeps those closed to clicks).
fn screen_slots(block: &str) -> Option<Vec<Option<[f32; 2]>>> {
    if let Some(m) = mach(block) {
        Some(machine_slots(m))
    } else if bank(block).is_some() {
        Some(vec![None])
    } else {
        None
    }
}

/// Whether slot `slot` of `block`'s menu is one its screen hides (`menu_slot_rules`, on both sides).
pub(crate) fn hidden(block: &str, slot: usize) -> bool {
    screen_slots(block).is_some_and(|s| s.get(slot).is_some_and(Option::is_none))
}

/// The client's screen for a machine's or bank's menu (its menu type is the block's id), with its drawing, clicks
/// and tooltips.
pub(crate) fn menu_screen(host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    let block = open.block?.to_owned();
    crate::obelisk::opening(host, &block, open.pos);
    let mut layout = screen(&block)?;
    // The mob machines' layouts follow the server's extra bytes (the spawner's mode, the creative spawner's admin view).
    if let Some(s) = crate::mobs::screen_slots(&block, open.extra) {
        layout.slots = s.into_iter().map(|s| s.map(slot_at)).collect();
    }
    let (draw, click, tip) = (block.clone(), block.clone(), block);
    Some(
        MenuScreen::new(layout)
            .with_draw(move |host, frame, d| screen_draw(host, &draw, frame.data, d, frame.origin))
            .with_click(move |host, frame, right| self::click(host, &click, frame.data, frame.at, right))
            .with_tooltip(move |host, frame, _slot, lines| {
                let mut out = Vec::new();
                screen_tooltip(host, &tip, frame.data, frame.at, &mut out);
                crate::util::push_legacy_lines(lines, out);
            }),
    )
}

/// The screen's layout.
pub(crate) fn screen(block: &str) -> Option<MenuScreenLayout> {
    if let Some(m) = mach(block).filter(|m| m.kind.world()) {
        return Some(crate::obelisk::layout(m));
    }
    let slots = screen_slots(block)?;
    // GuiWiredCharger: 218 wide, the inventory at (29, 84).
    let wide = mach(block).is_some_and(|m| m.kind == Kind::Charger);
    // GuiTransceiver: 256 wide, the inventory at (47, 86); the farming station and the crafters: their own size and
    // inventory place (automation.rs).
    let trans = mach(block).is_some_and(crate::transceiver::is);
    let own = mach(block)
        .and_then(crate::automation::screen_size)
        .or_else(|| trans.then_some([256.0, 166.0, crate::transceiver::INV[0], crate::transceiver::INV[1]]));
    Some(MenuScreenLayout {
        width: own.map_or(if wide { 218.0 } else { 176.0 }, |o| o[0]),
        height: own.map_or(166.0, |o| o[1]),
        slots: slots.into_iter().map(|s| s.map(slot_at)).collect(),
        inventory_y: own.map_or(84.0, |o| o[3]),
        inventory_x: own.map_or(if wide { 29.0 } else { 8.0 }, |o| o[2]),
        armor_x: if wide { 6.0 } else { 0.0 },
        armor_y: if wide { 12.0 } else { 0.0 },
        offhand_x: if wide { 6.0 } else { 0.0 },
        offhand_y: if wide { 84.0 } else { 0.0 },
        own_labels: true,
        own_background: true,
        ..MenuScreenLayout::default()
    })
}

fn texture(m: &Mach, mode: i32) -> &'static str {
    match (m.profile(), m.level) {
        (Profile::SimpleAlloy, _) => "enderio:gui/40/simple_alloy_smelter",
        (Profile::SimpleFurnace, _) => "enderio:gui/40/simple_furnace",
        (Profile::AlloyOnly, _) => "enderio:gui/40/alloy_smelter_alloy",
        (Profile::FurnaceOnly, _) => "enderio:gui/40/alloy_smelter_furnace",
        (Profile::Auto, _) => {
            ["enderio:gui/40/alloy_smelter_auto", "enderio:gui/40/alloy_smelter_alloy", "enderio:gui/40/alloy_smelter_furnace"][mode.clamp(0, 2) as usize]
        }
        (Profile::Sag, 0) => "enderio:gui/40/crusher_light",
        (Profile::Sag, _) => "enderio:gui/40/crusher",
        (Profile::Stirling, 0) => "enderio:gui/40/simple_stirling_generator",
        (Profile::Stirling, _) => "enderio:gui/40/stirling_generator",
        (Profile::Other, _) => machines2::texture(m),
        (Profile::World, _) => crate::obelisk::texture(m),
    }
}

pub(crate) fn progress(data: &[i32]) -> Option<f32> {
    let p = data[D_PROGRESS];
    (p > 0).then(|| (p - 1) as f32 / 10000.0)
}

// ---- Drawing

/// PowerBar: bottom-up, the pulsing strip and two shimmer passes; no capacitor, the error strip and a capacitor.
pub(crate) fn power_bar(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], stored: f64, max: f64, cap: bool) {
    let t = ticks();
    let [x, y, w, hh] = r;
    if !cap {
        let frame = ((t >> 2) % 5) as f32;
        let dy = y + 16.0 - 6.0;
        spr(d, OVERLAY, o, [x, dy + hh - 24.0], [160.0 + frame * 9.0, 128.0, w, 24.0]);
        let bob = ((t as f32) / 10.0).sin() * 4.0;
        if let Some(k) = item_key("enderio:basic_capacitor") {
            d.item(k, [o[0] + x + (w / 2.0).floor() - 8.0, o[1] + dy + hh - 24.0 - 13.0 + bob], 16.0);
        }
        return;
    }
    let h = if max <= 0.0 || stored <= 0.0 { 0.0 } else { (hh * (stored / max) as f32).round().clamp(1.0, hh) };
    if h <= 0.0 {
        return;
    }
    let mut frame = ((t / 3) % 20) as f32;
    if frame > 10.0 {
        frame = 20.0 - frame;
    }
    let top = y + hh - h;
    spr(d, OVERLAY, o, [x, top], [frame * 10.0, 128.0, w, h]);
    let mut dy = top;
    let mut left = h;
    let shimmer = |d: &mut dyn DrawContext, dy: f32, bh: f32, speed: u64| {
        let mut u = 128.0;
        let mut v = 128.0 + ((t / speed) % 128) as f32;
        if v + bh > 255.0 {
            u += 10.0;
            v -= 64.0;
        }
        spr(d, OVERLAY, o, [x, dy], [u, v, w, bh]);
    };
    while left > 64.0 {
        shimmer(d, dy, 64.0, 1);
        shimmer(d, dy, 64.0, 5);
        dy += 64.0;
        left -= 64.0;
    }
    shimmer(d, dy, left, 1);
    shimmer(d, dy, left, 5);
}

pub(crate) fn button(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], down: bool, mouse: [f32; 2]) {
    let hover = inside(r, mouse);
    let uv = match (down, hover) {
        (false, false) => BUTTON,
        (false, true) => BUTTON_HIGHLIGHT,
        (true, false) => BUTTON_DOWN,
        (true, true) => BUTTON_DOWN_HIGHLIGHT,
    };
    frame(d, o, [r[0], r[1]], uv);
}

pub(crate) fn screen_draw(host: &dyn ClientHost, block: &str, data: &[i32], d: &mut dyn DrawContext, origin: [f32; 2]) {
    if !ours(block) || data.len() < DATA_SLOTS {
        return;
    }
    sync(host, block);
    let size = d.size();
    let mouse = with_ui(|u| {
        u.data = data.to_vec();
        u.size = size;
        u.mouse
    });
    let (io_open, picker) = with_ui(|u| (u.io_open, u.picker));
    if std::env::var_os("EIO_DEBUG_DATA").is_some() {
        let s = format!("{:?}", &data[..12.min(data.len())]);
        d.text(&s, [origin[0], origin[1] - 10.0], 0xFFFF_FF00, true);
    }
    if let Some(m) = mach(block) {
        if crate::transceiver::is(m) {
            crate::transceiver::draw(host, data, d, origin, mouse);
        } else if m.profile() == Profile::World {
            crate::obelisk::draw(host, m, data, d, origin, mouse);
            // A filter view (the vacuum chest's) has no side buttons.
            if crate::obelisk::filter_view(m, data) {
                return;
            }
        } else if m.profile() == Profile::Other {
            machines2::draw(host, m, data, d, origin, mouse);
        } else {
            draw_machine(host, m, data, d, origin);
        }
        let rsb = rs_button(block);
        if has_redstone_button(m) {
            button(d, origin, rsb, false, mouse);
            icon(d, origin, [rsb[0], rsb[1]], ICON_RS[data[D_REDSTONE].clamp(0, 3) as usize], [16.0, 16.0], [16.0, 16.0]);
        }
        let iob = io_button_of(block);
        if has_io_button(block) {
            button(d, origin, iob, io_open, mouse);
            icon(d, origin, [iob[0], iob[1]], if io_open { ICON_IO_DOWN } else { ICON_IO_UP }, [16.0, 16.0], [16.0, 16.0]);
        }
        if m.profile() == Profile::Auto {
            button(d, origin, MODE_BUTTON, false, mouse);
            icon(d, origin, [MODE_BUTTON[0] + 2.0, MODE_BUTTON[1] + 2.0], ICON_ALLOY[data[D_MODE].clamp(0, 2) as usize], [16.0, 16.0], [12.0, 12.0]);
        }
        if io_open {
            draw_io_overlay(host, block, data, d, origin, mouse);
            draw_io_tints(m, data, d, origin);
        }
        if picker == Some(0) {
            draw_picker(d, origin, rsb, data[D_REDSTONE]);
        }
    } else {
        draw_bank(host, data, d, origin, mouse);
        if io_open {
            draw_io_overlay(host, block, data, d, origin, mouse);
        }
        match picker {
            Some(1) => draw_picker(d, origin, BANK_IN_RS, data[D_IN_MODE]),
            Some(2) => draw_picker(d, origin, BANK_OUT_RS, data[D_OUT_MODE]),
            _ => {}
        }
    }
}

fn draw_machine(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2]) {
    let tex = texture(m, data[D_MODE]);
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    let p = progress(data);
    match m.kind {
        Kind::Alloy => {
            if let Some(p) = p {
                // Two flames: s = progress(14) + 1, from the bottom.
                let s = ((p * 14.0) as i32 + 1) as f32;
                spr(d, tex, o, [55.0, 49.0 - s], [176.0, 14.0 - s, 14.0, s]);
                spr(d, tex, o, [103.0, 49.0 - s], [176.0, 14.0 - s, 14.0, s]);
            }
        }
        Kind::Sag => {
            if let Some(p) = p {
                let s = ((p * 24.0) as i32 + 1) as f32;
                spr(d, tex, o, [79.0, 31.0], [200.0, 0.0, 18.0, s]);
            }
            if m.level > 0 && data[D_BALL] > 0 {
                let f = (data[D_BALL] - 1) as f32 / 1000.0;
                let h = ((16.0 * f) as i32).clamp(0, 16) as f32;
                if h > 0.0 {
                    spr(d, tex, o, [142.0, 23.0 + (16.0 - h)], [186.0, 31.0, 4.0, h]);
                }
            }
        }
        Kind::Stirling => {
            crate::machine_render::stirling_ghost(host, m, d, o, tex);
            // The fuel tooltips' "Generates" line (ContainerStirlingGenerator is the ISolidFuelHandler in the GUI).
            let default = crate::recipes::caches(host).default_float(&m.use_key());
            crate::tooltips::note_generator_gui(get2(data, D_USE), data[D_EFFICIENCY], default);
            if let Some(p) = p {
                let s = ((p * 12.0) as i32) as f32;
                spr(d, tex, o, [80.0, 64.0 - s], [176.0, 12.0 - s, 14.0, s + 2.0]);
            }
            // "Generating: %s µI/t" and "Efficiency: %s%", centred, white with a shadow.
            let rate = if data[D_ACTIVE] != 0 { i64::from(get2(data, D_USE)) } else { 0 };
            let line = lang(host, "enderio.gui.stirling_generator.output", "Generating: %s").replacen("%s", &rft(rate), 1);
            let w = d.text_width(&line);
            text(d, &line, o[0] + 88.0 - (w / 2.0).floor(), o[1] + 7.0, 0xFFFF_FFFF, true);
            let eff = (data[D_EFFICIENCY] as f32 / 10.0).round() as i32;
            let line = lang(host, "enderio.gui.stirling_generator.efficiency", "Efficiency: %s%%")
                .replacen("%s", &eff.to_string(), 1)
                .replace("%%", "%");
            let w = d.text_width(&line);
            text(d, &line, o[0] + 88.0 - (w / 2.0).floor(), o[1] + 19.0, 0xFFFF_FFFF, true);
        }
        _ => {}
    }
    if m.cap.is_some() && data[D_CAP] == 0 {
        icon(d, o, [12.0, 60.0], ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
    }
    power_bar(d, o, [16.0, 14.0, 9.0, 42.0], f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
}

/// GuiMachineBase.renderSlotHighlights: the hovered face's mode tints the inputs blue and the outputs orange.
fn draw_io_tints(m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2]) {
    let Some(f) = with_ui(|u| u.hover_face) else { return };
    let mode = data[D_FACES + f];
    if m.profile() == Profile::Other && !crate::transceiver::is(m) {
        // The machines' own highlight rectangles (tanks, big output slots).
        for (r, pull) in machines2::tint_rects(m) {
            let on = if pull { mode == IO_PULL || mode == IO_PUSH_PULL } else { mode == IO_PUSH || mode == IO_PUSH_PULL };
            if on {
                fill(d, o, r, if pull { 0x801A_66CC } else { 0x80CC_661A });
            }
        }
        return;
    }
    let slots = machine_slots(m);
    if mode == IO_PULL || mode == IO_PUSH_PULL {
        for &i in m.inputs {
            if let Some(Some(p)) = slots.get(i) {
                fill(d, o, [p[0], p[1], 16.0, 16.0], 0x801A_66CC);
            }
        }
    }
    if mode == IO_PUSH || mode == IO_PUSH_PULL {
        for &i in m.outputs {
            if m.kind == Kind::Alloy {
                fill(d, o, [75.0, 54.0, 24.0, 24.0], 0x80CC_661A);
            } else if let Some(Some(p)) = slots.get(i) {
                fill(d, o, [p[0], p[1], 16.0, 16.0], 0x80CC_661A);
            }
        }
    }
}

/// CycleButton's picker: a 2x2 grid of 17-pixel cells, the current mode's under the button.
pub(crate) fn picker_bounds(btn: [f32; 4], current: i32) -> [f32; 4] {
    let c = current.clamp(0, 3) as f32;
    let (cx, cy) = ((c % 2.0) * 17.0, 3.0 + (c / 2.0).floor() * 17.0);
    [btn[0] - cx, btn[1] - cy, 38.0, 38.0]
}

pub(crate) fn draw_picker(d: &mut dyn DrawContext, o: [f32; 2], btn: [f32; 4], current: i32) {
    let b = picker_bounds(btn, current);
    fill(d, o, [b[0] - 2.0, b[1] + 1.0, b[2] - 1.0, b[3] - 1.0], 0xFF40_4040);
    fill(d, o, [b[0] - 1.0, b[1] + 2.0, b[2] - 3.0, b[3] - 3.0], 0xFF80_8080);
    for i in 0..4 {
        let at = [b[0] + (i % 2) as f32 * 17.0, b[1] + 3.0 + (i / 2) as f32 * 17.0];
        frame(d, o, at, if i == current { BUTTON_DOWN_HIGHLIGHT } else { BUTTON });
        icon(d, o, at, ICON_RS[i as usize], [16.0, 16.0], [16.0, 16.0]);
    }
}

pub(crate) fn picker_cell(btn: [f32; 4], current: i32, at: [f32; 2]) -> Option<i32> {
    let b = picker_bounds(btn, current);
    (0..4).find(|i| inside([b[0] + (i % 2) as f32 * 17.0, b[1] + 3.0 + (i / 2) as f32 * 17.0, 17.0, 17.0], at))
}

fn draw_bank(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let tex = "enderio:gui/40/capacitor_bank";
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    power_bar(d, o, [8.0, 9.0, 9.0, 68.0], get4(data, D_NET_ENERGY) as f64, get4(data, D_NET_MAX) as f64, true);
    // "Max I/O <n> µI/t" centred at 5; the fields' labels right-aligned to 78; white, no shadow.
    let line = format!("{} {}", lang(host, "enderio.gui.cap_bank.max_io", "Max I/O"), rft(i64::from(get2(data, D_MAX_IO))));
    let w = d.text_width(&line);
    text(d, &line, o[0] + 88.0 - (w / 2.0).floor(), o[1] + 5.0, 0xFFFF_FFFF, false);
    for (i, key, english) in [(0usize, "enderio.gui.cap_bank.max_input", "Max Input"), (1, "enderio.gui.cap_bank.max_output", "Max Output")] {
        let label = format!("{}:", lang(host, key, english));
        let w = d.text_width(&label);
        text(d, &label, o[0] + 78.0 - w, o[1] + FIELDS[i][1] + 2.0, 0xFFFF_FFFF, false);
    }
    // The text fields (TextFieldEnder): filled with the network's values once they arrive, and after each change.
    let seen = data[D_SETTINGS_SEEN];
    with_ui(|u| {
        if u.settings_seen != seen && u.field.is_none() {
            u.settings_seen = seen;
            u.texts = [get2(data, D_MAX_IN).to_string(), get2(data, D_MAX_OUT).to_string()];
        }
    });
    let (texts, focus, io_open) = with_ui(|u| (u.texts.clone(), u.field, u.io_open));
    for i in 0..2 {
        let r = FIELDS[i];
        fill(d, o, [r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 0xFFA0_A0A0);
        fill(d, o, r, 0xFF00_0000);
        let mut s = texts[i].clone();
        if focus == Some(i) && (ticks() / 6) % 2 == 0 {
            s.push('_');
        }
        text(d, &s, o[0] + r[0] + 4.0, o[1] + r[1] + (r[3] - 8.0) / 2.0, 0xFFE0_E0E0, true);
    }
    for (r, mode) in [(BANK_IN_RS, data[D_IN_MODE]), (BANK_OUT_RS, data[D_OUT_MODE])] {
        button(d, o, r, false, mouse);
        icon(d, o, [r[0], r[1]], ICON_RS[mode.clamp(0, 3) as usize], [16.0, 16.0], [16.0, 16.0]);
    }
    button(d, o, BANK_IO, io_open, mouse);
    icon(d, o, [BANK_IO[0], BANK_IO[1]], if io_open { ICON_IO_DOWN } else { ICON_IO_UP }, [16.0, 16.0], [16.0, 16.0]);
}

// ---- The IO overlay (GuiOverlayIoConfig, IoConfigRenderer): the block seen from where the player looks

fn overlay_view(yaw: f32, pitch: f32, distance: f32) -> SceneView {
    // Perspective FOV 30 at `distance` shows 2 * d * tan(15) blocks over the overlay's 80 pixels.
    let scale = OVERLAY_RECT[3] / (2.0 * distance * 15f32.to_radians().tan());
    SceneView::new([0.5, 0.5, 0.5], yaw, pitch, scale)
}

pub(crate) type M3 = [[f32; 3]; 3];

fn mul(a: M3, b: M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

fn mulv(a: M3, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}

fn transpose(a: M3) -> M3 {
    std::array::from_fn(|i| std::array::from_fn(|j| a[j][i]))
}

fn rot_x(r: f32) -> M3 {
    let (s, c) = r.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn rot_y(r: f32) -> M3 {
    let (s, c) = r.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

/// The face of the block (0..1 cube) under `at` (overlay-local), the one nearest the viewer.
fn pick_face(view: &SceneView, at: [f32; 2]) -> Option<usize> {
    let r = mul(rot_x(-view.pitch.to_radians()), rot_y(view.yaw.to_radians()));
    let rt = transpose(r);
    let mid = [OVERLAY_RECT[2] / 2.0, OVERLAY_RECT[3] / 2.0];
    let s = -view.scale;
    let off = mulv(rt, [(at[0] - mid[0]) / s, (at[1] - mid[1]) / s, 0.0]);
    let base = [view.center[0] + off[0], view.center[1] + off[1], view.center[2] + off[2]];
    let dir = mulv(rt, [0.0, 0.0, 1.0 / s]);
    let mut best: Option<(f32, usize)> = None;
    for (axis, plane, face) in [(0usize, 0.0f32, 4usize), (0, 1.0, 5), (1, 0.0, 0), (1, 1.0, 1), (2, 0.0, 2), (2, 1.0, 3)] {
        let dv = dir[axis];
        if dv.abs() < 1e-6 {
            continue;
        }
        let z = (plane - base[axis]) / dv;
        let p = [base[0] + dir[0] * z, base[1] + dir[1] * z, base[2] + dir[2] * z];
        let ok = (0..3).filter(|i| *i != axis).all(|i| (-0.0001..=1.0001).contains(&p[i]));
        if ok && best.is_none_or(|(bz, _)| z > bz) {
            best = Some((z, face));
        }
    }
    best.map(|(_, f)| f)
}

fn init_view(host: &dyn ClientHost) {
    let cam = host.camera();
    with_ui(|u| {
        if let Some(c) = cam {
            u.yaw = c.yaw;
            u.pitch = c.pitch.clamp(-80.0, 80.0);
        }
        u.distance = 5.0;
        u.io_since = Some(std::time::Instant::now());
    });
}

fn mode_name(host: &dyn ClientHost, block: &str, mode: i32) -> String {
    let banked = bank(block).is_some();
    match mode {
        IO_PULL if banked => lang(host, "enderio.gui.cap_bank.input_mode", "Input"),
        IO_PUSH if banked => lang(host, "enderio.gui.cap_bank.output_mode", "Output"),
        IO_PULL => lang(host, "enderio.gui.machine.ioMode.pull", "Pull"),
        IO_PUSH => lang(host, "enderio.gui.machine.ioMode.push", "Push"),
        IO_PUSH_PULL => lang(host, "enderio.gui.machine.ioMode.pullPush", "Push / Pull"),
        IO_DISABLED => lang(host, "enderio.gui.machine.ioMode.disabled", "Disabled"),
        _ => lang(host, "enderio.gui.machine.ioMode.none", "None"),
    }
}

fn draw_io_overlay(host: &dyn ClientHost, block: &str, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let r = overlay_rect(block);
    fill(d, o, r, 0xFF00_0000);
    let Some(pos) = host.screen_pos() else { return };
    let Some(level) = host.level(host.dimension()) else { return };
    let (yaw, pitch, distance, neighbours) = with_ui(|u| (u.yaw, u.pitch, u.distance, u.neighbours));
    let view = overlay_view(yaw, pitch, distance);
    let mut blocks = Vec::new();
    if let Some(s) = level.block_state(host, pos) {
        blocks.push(SceneBlock::new([0, 0, 0], s, None));
    }
    if neighbours {
        for f in 0..6 {
            if let Some(s) = level.block_state(host, step(pos, f)) {
                blocks.push(SceneBlock::new(step([0, 0, 0], f), s, None));
            }
        }
    }
    let _ = d.draw_scene([o[0] + r[0], o[1] + r[1], r[2], r[3]], &Scene::new(blocks), view);
    let local = [mouse[0] - r[0], mouse[1] - r[1]];
    let face = if inside([0.0, 0.0, r[2], r[3]], local) { pick_face(&view, local) } else { None };
    with_ui(|u| u.hover_face = face);
    // IO_WHATSIT in the bottom right corner, a hover quad over it.
    let w = [r[0] + r[2] - 17.0, r[1] + r[3] - 18.0];
    if inside([w[0], w[1], 16.0, 16.0], mouse) {
        fill(d, o, [w[0], w[1], 16.0, 16.0], 0x9966_6666);
    }
    icon(d, o, w, ICON_WHATSIT, [16.0, 16.0], [16.0, 16.0]);
    if let Some(f) = face {
        // The selected face's mode, at the bottom left, with its icon above it.
        let mode = data[D_FACES + f];
        let name = mode_name(host, block, mode);
        let y = r[1] + r[3] - 9.0 - 2.0;
        let side = lang(host, &format!("enderio.top.machine.side.{}", FACE_NAMES[f]), FACE_NAMES[f]);
        text(d, &format!("{side}: {name}"), o[0] + r[0] + 4.0, o[1] + y, 0xFFFF_FFFF, false);
        let (uv, wh, raise) = match mode {
            IO_PULL => ([32.0, 176.0], [16.0, 8.0], 0.0),
            IO_PUSH => ([48.0, 176.0], [16.0, 8.0], 0.0),
            IO_PUSH_PULL => ([32.0, 176.0], [32.0, 8.0], 0.0),
            IO_DISABLED => ([64.0, 176.0], [16.0, 16.0], 5.0),
            _ => ([0.0, 0.0], [0.0, 0.0], 0.0),
        };
        if wh[0] > 0.0 {
            icon(d, o, [r[0] + 4.0, y - wh[1] - 1.0 - raise], uv, wh, wh);
        }
    }
}

// ---- Tooltips

pub(crate) fn screen_tooltip(host: &dyn ClientHost, block: &str, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    with_ui(|u| u.mouse = at);
    if !ours(block) || data.len() < DATA_SLOTS || with_ui(|u| u.picker.is_some()) {
        return;
    }
    let io_open = with_ui(|u| u.io_open);
    let rs_line = |mode: i32| -> Vec<String> {
        let key = ["ignore", "on", "off", "never"][mode.clamp(0, 3) as usize];
        let english = ["Always active", "Active with signal", "Active without signal", "Never active"][mode.clamp(0, 3) as usize];
        vec![
            lang(host, "enderio.gui.tooltip.redstoneControlMode", "Redstone Mode"),
            lang(host, &format!("enderio.gui.tooltip.redstoneControlMode.{key}"), english),
        ]
    };
    let io_lines = || -> Vec<String> {
        if io_open {
            vec![
                lang(host, "enderio.gui.generic.ioMode.overlay.tooltip.visible.line1", "Configure IO"),
                lang(host, "enderio.gui.generic.ioMode.overlay.tooltip.visible.line2", "Shift click to reset all sides"),
                lang(host, "enderio.gui.generic.ioMode.overlay.tooltip.visible.line3", "to their default setting"),
            ]
        } else {
            vec![lang(host, "enderio.gui.generic.ioMode.overlay.tooltip", "Configure IO")]
        }
    };
    if io_open && inside(overlay_rect(block), at) {
        return;
    }
    if let Some(m) = mach(block) {
        if matches!(m.profile(), Profile::Other | Profile::World) {
            let filter = crate::obelisk::filter_view(m, data);
            if !filter && has_redstone_button(m) && inside(rs_button(block), at) {
                lines.extend(rs_line(data[D_REDSTONE]));
            } else if !filter && has_io_button(block) && inside(io_button_of(block), at) {
                lines.extend(io_lines());
            } else if crate::transceiver::is(m) {
                crate::transceiver::tooltip_lines(host, data, at, lines);
            } else if m.profile() == Profile::World {
                crate::obelisk::tooltip_lines(host, m, data, at, lines);
            } else {
                machines2::tooltip_lines(host, m, data, at, lines);
            }
            return;
        }
        let progress_line = |p: f32| {
            lang(host, "enderio.gui.generic.progress", "Progress %s%%").replacen("%s", &((p * 100.0) as i32).to_string(), 1).replace("%%", "%")
        };
        if has_redstone_button(m) && inside(RS_BUTTON, at) {
            lines.extend(rs_line(data[D_REDSTONE]));
        } else if inside(IO_BUTTON, at) {
            lines.extend(io_lines());
        } else if m.profile() == Profile::Auto && inside(MODE_BUTTON, at) {
            let key = ["all", "alloy", "furnace"][data[D_MODE].clamp(0, 2) as usize];
            let english = ["All Smelting", "Alloys Only", "Furnace Only"][data[D_MODE].clamp(0, 2) as usize];
            lines.push(lang(host, "enderio.gui.alloy.mode.heading", "Furnace Mode"));
            lines.push(lang(host, &format!("enderio.gui.alloy.mode.{key}"), english));
        } else if inside([16.0, 14.0, 9.0, 42.0], at) {
            if data[D_CAP] == 0 {
                lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
                lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
                lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
            } else {
                lines.push(lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1));
                let loss = get2(data, D_LOSS) as f32 / 10000.0;
                if loss > 0.0 {
                    lines.push(lang(host, "enderio.gui.generic.loss", "Leakage: %s").replacen("%s", &format!("{loss:.2} µI/t"), 1));
                }
                lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
            }
        } else if let Some(p) = progress(data) {
            let rects: &[[f32; 4]] = match m.kind {
                Kind::Alloy => &[[55.0, 35.0, 14.0, 14.0], [103.0, 35.0, 14.0, 14.0]],
                Kind::Sag => &[[79.0, 31.0, 18.0, 24.0]],
                Kind::Stirling => &[[80.0, 52.0, 14.0, 14.0]],
                _ => &[],
            };
            if rects.iter().any(|r| inside(*r, at)) {
                if m.kind == Kind::Stirling {
                    // "Remaining {0,%}|{m}m {s}s|{RF} µI": secs = ticks / 20 + sign(ticks % 20).
                    let left = get2(data, D_BURN);
                    let secs = left / 20 + i32::from(left % 20 > 0);
                    lines.push(format!("Remaining {}%", (p * 100.0).round() as i32));
                    lines.push(if secs / 60 > 0 { format!("{}m {}s", secs / 60, secs % 60) } else { format!("{}s", secs % 60) });
                    lines.push(format!("{} µI", commas(i64::from(get2(data, D_USE)) * i64::from(left))));
                } else {
                    lines.push(progress_line(p));
                }
            }
        }
        if m.kind == Kind::Sag && m.level > 0 && data[D_BALL] > 0 && inside([142.0, 23.0, 5.0, 17.0], at) {
            let left = ((data[D_BALL] - 1) as f32 / 1000.0 * 100.0) as i32;
            lines.push(lang(host, "enderio.grindingball.gui.durability", "Remaining: %s %%").replacen("%s", &left.to_string(), 1).replace("%%", "%"));
            lines.push(lang(host, "enderio.grindingball.tooltip.line1", "%sSAG Mill Grinding Ball").replacen("%s", "§9", 1));
            for (i, k) in [(0usize, "line2"), (1, "line3"), (2, "line4")] {
                let english = ["%sMain Output %s%%", "%sBonus Output %s%%", "%sPower Use %s%%"][i];
                lines.push(
                    lang(host, &format!("enderio.grindingball.tooltip.{k}"), english)
                        .replacen("%s", "§7", 1)
                        .replacen("%s", &data[D_BALL_STATS + i].to_string(), 1)
                        .replace("%%", "%"),
                );
            }
        }
        if m.kind == Kind::Stirling && m.cap.is_some() && data[D_CAP] == 0 && inside([12.0, 60.0, 16.0, 16.0], at) {
            lines.push(lang(host, "enderio.gui.stirling_generator.upgradeslot", "Upgrade slot"));
            // "{cap} gives §f{x.x}x§7 efficiency", x = the capacitor's burn efficiency over the default (0.8).
            for (i, item) in [(0usize, "double_layer_capacitor"), (1, "octadic_capacitor")] {
                let x = data[D_CAP_EFF + i] as f32 / 800.0;
                let name = lang(host, &format!("item.enderio.{item}"), item);
                lines.push(format!("{name} gives §f{x:.1}x§7 efficiency"));
            }
        }
        return;
    }
    if inside(BANK_IN_RS, at) {
        lines.extend(rs_line(data[D_IN_MODE]));
    } else if inside(BANK_OUT_RS, at) {
        lines.extend(rs_line(data[D_OUT_MODE]));
    } else if inside(BANK_IO, at) {
        lines.extend(io_lines());
    } else if inside([8.0, 9.0, 9.0, 68.0], at) {
        // GuiCapBank's power bar: "<stored> of", "§f<max> §7µI", the average change.
        lines.push(format!("{} of", commas(get4(data, D_NET_ENERGY))));
        lines.push(format!("§f{} §7µI", commas(get4(data, D_NET_MAX))));
        let avg = get2(data, D_AVG);
        let line = if avg > 0 {
            format!("§a+{} µI/t", commas(i64::from(avg)))
        } else if avg < 0 {
            format!("§c{} µI/t", commas(i64::from(avg)))
        } else {
            "§f0 µI/t".to_owned()
        };
        lines.push(line);
    }
}

// ---- Clicks: client-side state, and buttons sent to the server

fn shift_down(host: &dyn ClientHost) -> bool {
    host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift")
}

/// `screen_click`: the button to send for a click at `at` (screen-local), None when it isn't a button (or the
/// click was the client's own state: the picker, the IO overlay).
pub(crate) fn click(host: &dyn ClientHost, block: &str, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    if !ours(block) || data.len() < DATA_SLOTS {
        return None;
    }
    sync(host, block);
    let shift = shift_down(host);
    // An open picker takes the click; outside it, it closes.
    if let Some(p) = with_ui(|u| u.picker) {
        let (btn, cur, base) = match p {
            0 => (rs_button(block), data[D_REDSTONE], B_REDSTONE),
            1 => (BANK_IN_RS, data[D_IN_MODE], B_BANK_IN_RS),
            _ => (BANK_OUT_RS, data[D_OUT_MODE], B_BANK_OUT_RS),
        };
        with_ui(|u| u.picker = None);
        if inside(picker_bounds(btn, cur), at) {
            if right {
                return None;
            }
            return picker_cell(btn, cur, at).map(|i| base + i);
        }
    }
    let io_open = with_ui(|u| u.io_open);
    let orect = overlay_rect(block);
    if io_open && inside(orect, at) {
        let w = [orect[0] + orect[2] - 17.0, orect[1] + orect[3] - 18.0, 16.0, 16.0];
        if right {
            let (face, since) = with_ui(|u| (u.hover_face, u.io_since));
            return face.filter(|_| since.is_some_and(|s| s.elapsed().as_millis() > 500)).map(|f| B_FACE + f as i32);
        } else if inside(w, at) {
            with_ui(|u| u.neighbours = !u.neighbours);
        } else {
            with_ui(|u| u.dragging = true);
        }
        return None;
    }
    if let Some(m) = mach(block).filter(|m| crate::obelisk::filter_view(m, data)) {
        return crate::obelisk::click(host, m, data, at, right, shift);
    }
    let io_button = if mach(block).is_some() { io_button_of(block) } else { BANK_IO };
    if has_io_button(block) && inside(io_button, at) {
        if right {
            return None;
        }
        if shift && io_open {
            return Some(B_RESET_IO);
        }
        if !io_open {
            init_view(host);
        }
        with_ui(|u| u.io_open = !u.io_open);
        return None;
    }
    if let Some(m) = mach(block) {
        if has_redstone_button(m) && inside(rs_button(block), at) && !right {
            with_ui(|u| u.picker = Some(0));
        } else if m.profile() == Profile::Auto && inside(MODE_BUTTON, at) {
            return Some(if right { B_MODE_PREV } else { B_MODE_NEXT });
        } else if crate::transceiver::is(m) {
            return crate::transceiver::click(host, data, at, right);
        } else if m.profile() == Profile::Other {
            return machines2::click(host, m, data, at, right, shift);
        } else if m.profile() == Profile::World {
            return crate::obelisk::click(host, m, data, at, right, shift);
        }
        return None;
    }
    if inside(BANK_IN_RS, at) && !right {
        with_ui(|u| u.picker = Some(1));
    } else if inside(BANK_OUT_RS, at) && !right {
        with_ui(|u| u.picker = Some(2));
    } else if let Some(i) = (0..2).find(|i| inside(FIELDS[*i], at)) {
        with_ui(|u| u.field = Some(i));
    } else {
        with_ui(|u| u.field = None);
    }
    None
}

/// The open screen is one of ours (by its menu id, which is the block's).
fn screen_block(screen: &ScreenView<'_>) -> Option<String> {
    screen.menu.filter(|m| ours(m)).map(str::to_owned)
}

pub(crate) fn released(screen: &ScreenView<'_>) -> bool {
    crate::automation::released();
    if crate::invpanel::client::released(screen) || crate::transceiver::released(screen) {
        return true;
    }
    screen_block(screen).is_some() && with_ui(|u| std::mem::take(&mut u.dragging))
}

pub(crate) fn dragged(host: &dyn ClientHost, screen: &ScreenView<'_>, delta: [f32; 2]) -> bool {
    if crate::invpanel::client::dragged(screen) {
        return true;
    }
    let Some(block) = screen_block(screen) else { return false };
    // GuiCrafter.mouseClickMove: a drag over a ghost slot sets it from the cursor.
    let at = [screen.mouse[0] - screen.rect[0], screen.mouse[1] - screen.rect[1]];
    if let Some(id) = crate::automation::dragged(host, &block, at) {
        with_ui(|u| u.queued.push(id));
    }
    if crate::transceiver::dragged(screen, delta) {
        return true;
    }
    with_ui(|u| {
        let size = u.size;
        if u.dragging {
            // yaw -= 4 dx 180, pitch += 2 dy 180, normalised to the window.
            u.yaw += 4.0 * delta[0] / size[0].max(1.0) * 180.0;
            u.pitch = (u.pitch + 2.0 * delta[1] / size[1].max(1.0) * 180.0).clamp(-80.0, 80.0);
            true
        } else {
            false
        }
    })
}

pub(crate) fn scrolled(screen: &ScreenView<'_>, scroll: [f64; 2]) -> bool {
    let Some(block) = screen_block(screen) else { return false };
    if block == crate::invpanel::PANEL {
        return false;
    }
    let at = [screen.mouse[0] - screen.rect[0], screen.mouse[1] - screen.rect[1]];
    if crate::transceiver::scrolled(screen, at, scroll[1]) {
        return true;
    }
    if let Some(id) = crate::power::scrolled(&block, at, scroll[1]) {
        with_ui(|u| u.queued.push(id));
        return true;
    }
    if let Some(id) = crate::automation::scrolled(&block, at, scroll[1]) {
        with_ui(|u| u.queued.push(id));
        return true;
    }
    with_ui(|u| {
        if u.io_open && inside(overlay_rect(&block), at) {
            // distance -= wheel * 0.01, a notch being 120.
            u.distance = (u.distance - scroll[1] as f32 * 1.2).clamp(1.0, 200.0);
            true
        } else {
            false
        }
    })
}

/// The bank's max input / output: valid when empty, or not led by 0 and no more than the network's max I/O.
fn commit_field(i: usize) {
    let (s, data) = with_ui(|u| (u.texts[i].clone(), u.data.clone()));
    if data.len() < DATA_SLOTS {
        return;
    }
    let v: i64 = if s.is_empty() { 0 } else { s.parse().unwrap_or(i64::MAX) };
    if v > i64::from(get2(&data, D_MAX_IO)) {
        return;
    }
    let v = v as i32;
    with_ui(|u| {
        u.queued.push(B_LOW | (v & 0xFFFF));
        u.queued.push(if i == 0 { B_SET_IN } else { B_SET_OUT } | ((v >> 16) & 0xFFFF));
    });
}

pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    if crate::power::key(screen, key) || crate::transceiver::key(screen, key) || crate::invpanel::client::key(screen, key) || crate::invpanel::sensor::key(screen, key) {
        return true;
    }
    if !screen.menu.is_some_and(|m| bank::is_bank(m)) {
        return false;
    }
    let Some(i) = with_ui(|u| u.field) else { return false };
    match key {
        "key.keyboard.backspace" => {
            with_ui(|u| {
                u.texts[i].pop();
            });
            commit_field(i);
            true
        }
        "key.keyboard.escape" => false,
        _ => true,
    }
}

pub(crate) fn char_typed(screen: &ScreenView<'_>, c: char) -> bool {
    if crate::power::char_typed(screen, c) || crate::transceiver::char_typed(screen, c) || crate::invpanel::client::char_typed(screen, c) || crate::invpanel::sensor::char_typed(screen, c) {
        return true;
    }
    if !screen.menu.is_some_and(|m| bank::is_bank(m)) {
        return false;
    }
    let Some(i) = with_ui(|u| u.field) else { return false };
    if !c.is_ascii_digit() {
        return true;
    }
    let data = with_ui(|u| u.data.clone());
    let next = with_ui(|u| format!("{}{c}", u.texts[i]));
    let ok = !next.starts_with('0') && next.parse::<i64>().is_ok_and(|v| data.len() >= DATA_SLOTS && v <= i64::from(get2(&data, D_MAX_IO)));
    if ok {
        with_ui(|u| u.texts[i] = next);
        commit_field(i);
    }
    true
}

/// A screen closed: its client state goes.
/// GuiContainerBaseEIO.hideOverlays (a tab switch): the IO overlay and the redstone picker close.
pub(crate) fn hide_overlays() {
    with_ui(|u| {
        u.io_open = false;
        u.picker = None;
        u.hover_face = None;
    });
}

pub(crate) fn closed() {
    crate::power::closed();
    crate::transceiver::closed();
    crate::mobs::closed();
    crate::automation::closed();
    crate::invpanel::client::closed();
    crate::invpanel::sensor::closed();
    with_ui(|u| *u = Ui::default());
}
