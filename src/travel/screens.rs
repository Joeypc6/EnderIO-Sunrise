//! The travel screens at Java's layouts and textures (gui/40): GuiTravelAccessable (and the telepad's
//! GuiAugmentedTravelAccessible, six pixels in), GuiTravelAuth, GuiTelePad, GuiDialingDevice (and its no-telepad
//! form), and GuiLocationPrintout (no menu: the mod's own screen). A screen only asks: each press is a menu button or
//! a payload the server checks.
//!
//! Live numbers come in the menu's data slots; what the block keeps (label, access mode, codes, item shown, target,
//! the dialer's list) is read from the client's copy of the block entity, which the server sends after each change.

use super::target::{self, Target};
use super::*;
use crate::machine::{commas, get2};
use crate::ui::{BUTTON, BUTTON_HIGHLIGHT, ec, fill, icon, inside, power_bar, rft, spr, spr_alpha, text, ticks};
use crate::util::*;

pub(crate) const DATA_SLOTS: usize = 16;
pub(crate) const D_ENERGY: usize = 0; // 2
pub(crate) const D_FLUID: usize = 2;
pub(crate) const D_PROGRESS: usize = 3; // x 1000
pub(crate) const D_BLOCKED: usize = 4;
pub(crate) const D_ACTIVE: usize = 5;
pub(crate) const D_FAILED: usize = 6;
pub(crate) const D_TELEPAD: usize = 7;
pub(crate) const D_TP_POWERED: usize = 8;

const BUTTON_CHECKED: [f32; 2] = [112.0, 208.0];
const ICON_VISIBLE_NO: [f32; 2] = [224.0, 160.0];
const ICON_VISIBLE_YES: [f32; 2] = [240.0, 160.0];
const ICON_GEAR: [f32; 2] = [16.0, 224.0];
const ICON_ARROW_LEFT: [f32; 2] = [0.0, 208.0];
const ICON_LOCK: [f32; 2] = [48.0, 192.0];
const ICON_SHOW_RANGE: [f32; 2] = [144.0, 176.0];
const ICON_HIDE_RANGE: [f32; 2] = [160.0, 176.0];
/// EnderWidget.X_BUT.
const X_BUT: [f32; 4] = [200.0, 32.0, 8.0, 8.0];

// ---- The open screen's client state

struct Scr {
    pos: Pos,
    block: String,
    mode: Mode,
    /// The dialer's telepad (master), as the server found it at the opening.
    telepad: Option<Pos>,
    label: String,
    focus: bool,
    /// GuiTravelAuth's ghost slots, as typed here (the server keeps its own copy).
    codes: [Option<ItemStack>; 5],
    scroll: f32,
    selected: Option<usize>,
    picked: bool,
}

static SCR: Mutex<Option<Scr>> = Mutex::new(None);

fn scr<T>(f: impl FnOnce(&mut Scr) -> T) -> Option<T> {
    SCR.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f)
}

/// The dialers whose search box is shown (TileDialingDevice.setShowRange, client side).
static RANGES: Mutex<Option<HashSet<Pos>>> = Mutex::new(None);

pub(crate) fn ranges() -> Vec<Pos> {
    RANGES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.iter().copied().collect()).unwrap_or_default()
}

fn toggle_range(p: Pos) {
    let mut g = RANGES.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(HashSet::new);
    if !s.remove(&p) {
        s.insert(p);
    }
}

fn showing_range(p: Pos) -> bool {
    RANGES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains(&p))
}

pub(crate) fn client_nbt(host: &dyn ClientHost, pos: Pos) -> Compound {
    host.local_player()
        .and_then(|p| p.entity().level(host))
        .and_then(|l| host.block_entity(l, pos))
        .and_then(|e| e.data(host))
        .unwrap_or_default()
}

fn carried(host: &dyn ClientHost) -> Option<ItemStack> {
    host.local_player()?.container_menu(host)?.carried(host)?
}

fn centred(d: &mut dyn DrawContext, o: [f32; 2], s: &str, cx: f32, y: f32, argb: u32, shadow: bool) {
    let w = d.text_width(s);
    text(d, s, o[0] + cx - (w / 2.0).floor(), o[1] + y, argb, shadow);
}

/// An EnderCore button frame (IconButton / ToggleButton / CheckBox), pressed-looking when `down`.
fn frame_button(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], down: bool, mouse: [f32; 2]) {
    let uv = if down { BUTTON_CHECKED } else if inside(r, mouse) { BUTTON_HIGHLIGHT } else { BUTTON };
    ec(d, o, [r[0], r[1]], [uv[0], uv[1], 16.0, 16.0]);
}

/// A vanilla GuiButton with its label.
fn vanilla_button(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], label: &str, mouse: [f32; 2]) {
    let sprite = if inside(r, mouse) { "widget/button_highlighted" } else { "widget/button" };
    d.gui_nine_slice(sprite, [o[0] + r[0], o[1] + r[1], r[2], r[3]], 0xFFFF_FFFF);
    centred(d, o, label, r[0] + r[2] / 2.0, r[1] + (r[3] - 8.0) / 2.0, 0xFFE0_E0E0, true);
}

/// TextFieldEnder: the grey-bordered black box and its text (a cursor while focused).
fn field(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], s: &str, focus: bool) {
    fill(d, o, [r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 0xFFA0_A0A0);
    fill(d, o, r, 0xFF00_0000);
    let mut s = s.to_owned();
    if focus && (ticks() / 6) % 2 == 0 {
        s.push('_');
    }
    text(d, &s, o[0] + r[0] + 4.0, o[1] + r[1] + (r[3] - 8.0) / 2.0, 0xFFE0_E0E0, true);
}

/// A GhostSlot: the stack, greyed (setGrayOut).
fn ghost_slot(d: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], s: Option<&ItemStack>) {
    if let Some(s) = s {
        d.item_stack(s, [o[0] + at[0], o[1] + at[1]], 16.0);
        fill(d, o, [at[0], at[1], 16.0, 16.0], 0x808B_8B8B);
    }
}

fn tw(host: &dyn ClientHost, s: &str) -> f32 {
    host.text_width(&Text::literal(s)) as f32
}

fn button_text(host: &dyn ClientHost, key: &str, english: &str) -> String {
    lang(host, key, english)
}

// ---- The menu screens

/// The screen factory for the anchor's, the telepad's and the dialer's menus.
pub(crate) fn menu_screen(host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    let block = open.block?.to_owned();
    let pos = open.pos?;
    let mut extra = Rd(open.extra);
    let mode = extra.u8().map(Mode::of).unwrap_or(match block.as_str() {
        TELEPAD => Mode::Telepad,
        DIALER => Mode::Dialer,
        _ => Mode::Settings,
    });
    let telepad = (extra.u8() == Some(1)).then(|| extra.pos()).flatten();
    let n = client_nbt(host, pos);
    *SCR.lock().unwrap_or_else(|e| e.into_inner()) = Some(Scr {
        pos,
        block: block.clone(),
        mode,
        telepad,
        label: access::label(&n),
        focus: mode == Mode::Settings,
        codes: Default::default(),
        scroll: 0.0,
        selected: None,
        picked: false,
    });
    let slot = |x: f32, y: f32| Some(slot_at([x, y]));
    let augmented = block == TELEPAD;
    let (w, h, inv, slots) = match mode {
        Mode::Settings if augmented => (184.0, 200.0, [14.0, 109.0], vec![None, None]),
        Mode::Settings => (176.0, 185.0, [8.0, 103.0], vec![None]),
        Mode::Auth => (176.0, 166.0, [8.0, 83.0], if augmented { vec![None, None] } else { vec![None] }),
        Mode::Telepad | Mode::Dialer => (176.0, 220.0, [8.0, 138.0], vec![slot(153.0, 47.0), slot(153.0, 84.0)]),
    };
    let layout = MenuScreenLayout {
        width: w,
        height: h,
        slots,
        inventory_x: inv[0],
        inventory_y: inv[1],
        own_labels: true,
        own_background: true,
        ..MenuScreenLayout::default()
    };
    Some(
        MenuScreen::new(layout)
            .with_draw(move |host, frame, d| draw(host, frame.data, d, frame.origin, frame.at))
            .with_click(move |host, frame, right| click(host, frame.data, frame.at, right))
            .with_tooltip(move |host, frame, _slot, lines| {
                let mut out = Vec::new();
                tooltip(host, frame.data, frame.at, &mut out);
                crate::util::push_legacy_lines(lines, out);
            }),
    )
}

fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    let Some((pos, block, mode)) = scr(|s| (s.pos, s.block.clone(), s.mode)) else { return };
    let n = client_nbt(host, pos);
    match mode {
        Mode::Settings => draw_settings(host, d, o, mouse, &n, if block == TELEPAD { 6.0 } else { 0.0 }),
        Mode::Auth => draw_auth(host, data, d, o, mouse),
        Mode::Telepad => draw_telepad(host, data, d, o, mouse, &n),
        Mode::Dialer => draw_dialer(host, data, d, o, mouse, &n),
    }
}

fn click(host: &dyn ClientHost, data: &[i32], at: [f32; 2], right: bool) -> Option<i32> {
    let (pos, block, mode) = scr(|s| (s.pos, s.block.clone(), s.mode))?;
    let n = client_nbt(host, pos);
    match mode {
        Mode::Settings => click_settings(host, at, &n, if block == TELEPAD { 6.0 } else { 0.0 }),
        Mode::Auth => click_auth(host, at),
        Mode::Telepad => click_telepad(host, at),
        Mode::Dialer => click_dialer(host, data, at, right, &n),
    }
}

fn tooltip(host: &dyn ClientHost, data: &[i32], at: [f32; 2], out: &mut Vec<String>) {
    let Some((pos, mode, block)) = scr(|s| (s.pos, s.mode, s.block.clone())) else { return };
    match mode {
        Mode::Settings => {
            let off = if block == TELEPAD { 6.0 } else { 0.0 };
            let w = if block == TELEPAD { 184.0 } else { 176.0 };
            if inside([w - 26.0, 10.0 + off, 16.0, 16.0], at) {
                out.push(lang(host, "enderio.gui.travel_accessable.visible.line1", "Visibility"));
                out.push(lang(host, "enderio.gui.travel_accessable.visible.line2", ""));
            }
            if off > 0.0 && inside([3.0, 3.0, 16.0, 16.0], at) {
                out.push(lang(host, "enderio.gui.telepad_travel_settings.close", "Close Travel Settings"));
                out.push(lang(host, "enderio.gui.telepad_travel_settings.close2", "Go back to previous inventory"));
            }
        }
        Mode::Telepad => {
            if inside([26.0, 110.0, 124.0, 10.0], at) {
                out.push(format!("{}%", (data.get(D_PROGRESS).copied().unwrap_or(0) as f32 / 10.0).round() as i32));
            }
            if telepad_fluid_use() > 0 && inside([8.0, 71.0, 10.0, 58.0], at) {
                out.push(lang(host, "enderio.gui.telepad.tank", "Reagent Tank"));
                out.push(format!("{} / {} mB", commas(i64::from(data.get(D_FLUID).copied().unwrap_or(0))), commas(i64::from(telepad_tank()))));
            }
            if inside([8.0, 9.0, 10.0, power_scale()], at) {
                power_lines(host, data, TELEPAD_USE, TELEPAD_BUFFER, out);
            }
            if inside([153.0, 10.0, 16.0, 16.0], at) {
                out.push(lang(host, "enderio.gui.telepad.configure.travel", "Travel Settings"));
            }
        }
        Mode::Dialer => {
            if scr(|s| s.telepad.is_none()).unwrap_or(true) {
                if inside([153.0, 8.0, 16.0, 16.0], at) {
                    let k = if showing_range(pos) { ("enderio.gui.ranged.hideRange", "Hide Range") } else { ("enderio.gui.ranged.showRange", "Show Range") };
                    out.push(lang(host, k.0, k.1));
                }
                return;
            }
            if inside([8.0, 9.0, 10.0, 120.0], at) {
                power_lines(host, data, DIALER_USE, DIALER_BUFFER, out);
            }
            if inside([26.0, 110.0, 124.0, 10.0], at) {
                out.push(format!("{}%", (data.get(D_PROGRESS).copied().unwrap_or(0) as f32 / 10.0).round() as i32));
            }
            let n = client_nbt(host, pos);
            let list = dialing::targets(&n);
            if let Some((i, on_x)) = list_hit(at, list.len()) {
                let t = &list[i];
                if on_x && scr(|s| s.selected == Some(i)).unwrap_or(false) {
                    out.push("\u{a7}cDelete".to_owned());
                } else {
                    let name = if t.name.trim().is_empty() { lang(host, "enderio.gui.telepad.unnamed_location", "Unnamed") } else { t.name.clone() };
                    out.push(format!("\u{a7}f{name}"));
                    out.push(format!("\u{a7}f{} {} {}", t.pos[0], t.pos[1], t.pos[2]));
                    out.push(target::dim_name(&t.dim));
                }
            }
        }
        Mode::Auth => {}
    }
}

fn power_lines(host: &dyn ClientHost, data: &[i32], max_use: i32, max: i32, out: &mut Vec<String>) {
    let line = lang(host, "enderio.gui.telepad.max", "Max: %s").replace("%s", &rft(i64::from(max_use)));
    out.push(line);
    out.push(format!("{} / {}", commas(i64::from(get2(data, D_ENERGY))), crate::machine::lang_power(host, i64::from(max))));
}

// ---- GuiTravelAccessable

fn columns(d: &dyn DrawContext, host: &dyn ClientHost, off: f32) -> [f32; 3] {
    let prot = button_text(host, "enderio.gui.travel_accessable.protected", "Protected");
    let half = (d.text_width(&prot) / 2.0).floor();
    let col1 = 82.0 + off;
    let col0 = ((col1 - half) / 2.0).floor();
    let tmp = col1 + half;
    let col2 = tmp + ((176.0 - tmp) / 2.0).floor();
    [col0, col1, col2]
}

/// The access mode each column's box sets: private, protected, public.
const COLUMN_MODES: [i32; 3] = [access::PRIVATE, access::PROTECTED, access::PUBLIC];

fn draw_settings(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2], n: &Compound, off: f32) {
    let (tex, w, h) = if off > 0.0 { ("enderio:gui/40/augmented_travel_accessable", 184.0, 200.0) } else { ("enderio:gui/40/travel_accessable", 176.0, 185.0) };
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, w, h]);
    let cols = columns(d, host, off);
    let names = [
        button_text(host, "enderio.gui.travel_accessable.private", "Private"),
        button_text(host, "enderio.gui.travel_accessable.protected", "Protected"),
        button_text(host, "enderio.gui.travel_accessable.public", "Public"),
    ];
    let mode = access::mode(n);
    for i in 0..3 {
        centred(d, o, &names[i], cols[i], 32.0 + off, 0xFFFF_FFFF, true);
        let r = [cols[i] - 8.0, 44.0 + off, 16.0, 16.0];
        frame_button(d, o, r, mode == COLUMN_MODES[i], mouse);
    }
    let vis = [w - 26.0, 10.0 + off, 16.0, 16.0];
    frame_button(d, o, vis, false, mouse);
    icon(d, o, [vis[0], vis[1]], if access::visible(n) { ICON_VISIBLE_YES } else { ICON_VISIBLE_NO }, [16.0, 16.0], [16.0, 16.0]);
    let (label, focus) = scr(|s| (s.label.clone(), s.focus)).unwrap_or_default();
    field(d, o, [28.0 + off, 10.0 + off, 90.0, 16.0], &label, focus);
    let code = access::password(host, n);
    for (i, s) in code.iter().enumerate() {
        ghost_slot(d, o, [44.0 + off + 18.0 * i as f32, 73.0 + off], s.as_ref());
    }
    ghost_slot(d, o, [125.0 + off, 10.0 + off], access::item_label(host, n).as_ref());
    if mode != access::PROTECTED {
        spr_alpha(d, tex, o, [42.0 + off, 72.0 + off], [9.0, 25.0, 90.0, 18.0], 0.75);
    }
    if off > 0.0 {
        let r = [3.0, 3.0, 16.0, 16.0];
        frame_button(d, o, r, false, mouse);
        icon(d, o, [3.0, 3.0], ICON_ARROW_LEFT, [16.0, 16.0], [16.0, 16.0]);
    }
}

fn click_settings(host: &dyn ClientHost, at: [f32; 2], n: &Compound, off: f32) -> Option<i32> {
    let w = if off > 0.0 { 184.0 } else { 176.0 };
    // The columns' widths need the font: measured as the draw does.
    let prot = button_text(host, "enderio.gui.travel_accessable.protected", "Protected");
    let half = (tw(host, &prot) / 2.0).floor();
    let col1 = 82.0 + off;
    let cols = [((col1 - half) / 2.0).floor(), col1, col1 + half + ((176.0 - (col1 + half)) / 2.0).floor()];
    for i in 0..3 {
        if inside([cols[i] - 8.0, 44.0 + off, 16.0, 16.0], at) {
            return Some(access::B_MODE + COLUMN_MODES[i]);
        }
    }
    if inside([w - 26.0, 10.0 + off, 16.0, 16.0], at) {
        return Some(access::B_VISIBLE + i32::from(!access::visible(n)));
    }
    if off > 0.0 && inside([3.0, 3.0, 16.0, 16.0], at) {
        return Some(access::B_BACK);
    }
    let in_field = inside([28.0 + off, 10.0 + off, 90.0, 16.0], at);
    scr(|s| s.focus = in_field);
    if in_field {
        return None;
    }
    for i in 0..5 {
        if inside([44.0 + off + 18.0 * i as f32, 73.0 + off, 16.0, 16.0], at) {
            // IHaveGhostTargets.isSlotTarget: the code's slots only while protected.
            return (access::mode(n) == access::PROTECTED).then_some(access::B_PASSWORD + i);
        }
    }
    if inside([125.0 + off, 10.0 + off, 16.0, 16.0], at) {
        return Some(access::B_ITEM_LABEL);
    }
    None
}

// ---- GuiTravelAuth

fn draw_auth(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    spr(d, "enderio:gui/40/travel_auth", o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    let title = lang(host, "enderio.gui.travel_accessable.prompt", "Access Code Required");
    centred(d, o, &title, 88.0, 12.0, 0xFFFF_0000, false);
    if data.get(D_FAILED).copied().unwrap_or(0) != 0 {
        fill(d, o, [43.0, 27.0, 90.0, 18.0], 0x80FF_0000);
    }
    let codes = scr(|s| s.codes.clone()).unwrap_or_default();
    for (i, s) in codes.iter().enumerate() {
        ghost_slot(d, o, [44.0 + 18.0 * i as f32, 28.0], s.as_ref());
    }
    let ok = lang(host, "enderio.gui.travel_accessable.promp.login", "Authorise");
    let w = d.text_width(&ok);
    vanilla_button(d, o, [88.0 - (w / 2.0).floor() - 5.0, 50.0, w + 10.0, 20.0], &ok, mouse);
}

fn click_auth(host: &dyn ClientHost, at: [f32; 2]) -> Option<i32> {
    for i in 0..5 {
        if inside([44.0 + 18.0 * i as f32, 28.0, 16.0, 16.0], at) {
            let g = carried(host).and_then(|c| with_count(&c, 1));
            scr(|s| s.codes[i as usize] = g);
            return Some(access::B_CODE + i);
        }
    }
    let ok = lang(host, "enderio.gui.travel_accessable.promp.login", "Authorise");
    let w = tw(host, &ok);
    inside([88.0 - (w / 2.0).floor() - 5.0, 50.0, w + 10.0, 20.0], at).then_some(access::B_AUTHORISE)
}

// ---- GuiTelePad

/// getPowerScale: the bar shares its column with the tank when fluid is used.
fn power_scale() -> f32 {
    if telepad_fluid_use() > 0 { 57.0 } else { 120.0 }
}

fn teleport_button(host: &dyn ClientHost, y: f32) -> ([f32; 4], String) {
    let s = lang(host, "enderio.gui.telepad.teleport", "Teleport!");
    let w = tw(host, &s) + 10.0;
    ([88.0 - (w / 2.0).floor(), y, w, 20.0], s)
}

fn draw_telepad(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2], n: &Compound) {
    let tex = "enderio:gui/40/tele_pad";
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 220.0]);
    let u = if telepad_fluid_use() > 0 { 200.0 } else { 187.0 };
    spr(d, tex, o, [7.0, 8.0], [u, 0.0, 12.0, 122.0]);
    power_bar(d, o, [8.0, 9.0, 10.0, power_scale()], f64::from(get2(data, D_ENERGY)), f64::from(TELEPAD_BUFFER), true);
    let fluid = data.get(D_FLUID).copied().unwrap_or(0);
    if telepad_fluid_use() > 0 && fluid > 0 {
        crate::machines2::gui_tank(d, o, &telepad_fluid(), telepad_tank(), fluid, [8.0, 71.0, 10.0, 58.0]);
        spr(d, tex, o, [8.0, 71.0], [213.0, 0.0, 10.0, 58.0]);
    }
    let progress = data.get(D_PROGRESS).copied().unwrap_or(0) as f32 / 1000.0;
    let ps = (124.0 * progress).floor();
    if ps > 0.0 {
        spr(d, tex, o, [26.0, 110.0], [0.0, 220.0, ps, 10.0]);
    }
    // The X, Y, Z and DIM fields (locked: the coordinates come from a printout).
    let here = host.local_player().and_then(|p| p.entity().level(host)).map(|l| l.dimension_id().to_owned()).unwrap_or_default();
    let t = telepad::target_of(n);
    let values = match &t {
        Some(t) => [t.pos[0].to_string(), t.pos[1].to_string(), t.pos[2].to_string(), t.dim.clone()],
        None => ["0".to_owned(), "-1".to_owned(), "0".to_owned(), here],
    };
    for (i, label) in ["X", "Y", "Z", "DIM"].iter().enumerate() {
        let r = [48.0, 24.0 + 14.0 * i as f32, 80.0, 12.0];
        field(d, o, r, &values[i], false);
        let w = d.text_width(label);
        text(d, label, o[0] + r[0] - (w / 2.0).floor() - 10.0, o[1] + r[1] + 2.0, 0xFF00_0000, false);
        let locked = if i == 3 { telepad_lock_dim() } else { telepad_lock_coords() };
        if locked {
            icon(d, o, [r[0] + r[2] - 2.0, r[1] - 2.0], ICON_LOCK, [16.0, 16.0], [16.0, 16.0]);
        }
    }
    let (b, s) = teleport_button(host, 83.0);
    vanilla_button(d, o, b, &s, mouse);
    let gear = [153.0, 10.0, 16.0, 16.0];
    frame_button(d, o, gear, false, mouse);
    icon(d, o, [gear[0], gear[1]], ICON_GEAR, [16.0, 16.0], [16.0, 16.0]);
    let current = gs(n, "current").unwrap_or_default();
    if data.get(D_ACTIVE).copied().unwrap_or(0) != 0 && !current.is_empty() {
        centred(d, o, &current, 88.0, 125.0, 0xFF00_0000, false);
    } else if data.get(D_BLOCKED).copied().unwrap_or(0) != 0 {
        centred(d, o, &lang(host, "enderio.gui.telepad.blocked", "Teleport Blocked!"), 88.0, 125.0, 0xFFAA_0000, false);
    }
    let name = t.map(|t| t.name).unwrap_or_default();
    centred(d, o, &name, 88.0, 10.0, 0xFFFF_FFFF, true);
}

fn click_telepad(host: &dyn ClientHost, at: [f32; 2]) -> Option<i32> {
    if inside(teleport_button(host, 83.0).0, at) {
        return Some(telepad::B_TELEPORT);
    }
    inside([153.0, 10.0, 16.0, 16.0], at).then_some(telepad::B_SETTINGS)
}

// ---- GuiDialingDevice

const LIST: [f32; 4] = [30.0, 10.0, 115.0, 71.0];
const ROW: f32 = 13.0;
const MARGIN: f32 = 2.0;

fn overhang(n: usize) -> f32 {
    n as f32 * ROW - (LIST[3] - MARGIN)
}

/// The row under `at` and whether it is on the row's delete cross (getIconBounds).
fn list_hit(at: [f32; 2], n: usize) -> Option<(usize, bool)> {
    if !inside(LIST, at) {
        return None;
    }
    let scroll = scr(|s| s.scroll).unwrap_or(0.0);
    let y = at[1] - LIST[1] + scroll - MARGIN;
    if y < 0.0 {
        return None;
    }
    let i = (y / ROW) as usize;
    if i >= n {
        return None;
    }
    let mut x = LIST[0] + LIST[2] - X_BUT[2] - 2.0;
    if overhang(n) > 0.0 {
        x -= 6.0;
    }
    let in_row = y - i as f32 * ROW;
    Some((i, at[0] >= x && at[0] < x + X_BUT[2] && in_row >= 1.0 && in_row < 1.0 + X_BUT[3]))
}

fn draw_dialer(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2], n: &Compound) {
    let tex = "enderio:gui/40/dialing_device";
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, 176.0, 220.0]);
    let (pos, tp) = scr(|s| (s.pos, s.telepad)).unwrap_or(([0; 3], None));
    let msg = |d: &mut dyn DrawContext, s: &str, argb: u32| centred(d, o, s, 88.0, 125.0, argb, false);
    let Some(tp) = tp else {
        // GuiDialingDeviceNoTelepad.
        let r = [153.0, 8.0, 16.0, 16.0];
        let on = showing_range(pos);
        frame_button(d, o, r, on, mouse);
        icon(d, o, [r[0], r[1]], if on { ICON_HIDE_RANGE } else { ICON_SHOW_RANGE }, [16.0, 16.0], [16.0, 16.0]);
        msg(d, "No Telepad", 0xFFAA_0000);
        return;
    };
    let list = dialing::targets(n);
    // The list starts on the telepad's own target.
    let tn = client_nbt(host, tp);
    scr(|s| {
        if !s.picked {
            s.picked = true;
            s.selected = telepad::target_of(&tn).and_then(|t| list.iter().position(|x| *x == t));
        }
        if s.selected.is_some_and(|i| i >= list.len()) {
            s.selected = list.len().checked_sub(1);
        }
    });
    let (scroll, selected) = scr(|s| (s.scroll, s.selected)).unwrap_or((0.0, None));
    let unnamed = lang(host, "enderio.gui.telepad.unnamed_location", "Unnamed");
    let over = overhang(list.len());
    let _ = d.with_scissor([o[0] + LIST[0], o[1] + LIST[1], LIST[2], LIST[3]], &mut |d| {
        for (i, t) in list.iter().enumerate() {
            let y = LIST[1] + MARGIN - scroll + i as f32 * ROW;
            if y > LIST[1] + LIST[3] || y + ROW - MARGIN < LIST[1] {
                continue;
            }
            let (x0, x1) = (LIST[0], LIST[0] + LIST[2]);
            if selected == Some(i) {
                fill(d, o, [x0, y - 2.0, x1 - x0, ROW - MARGIN + 4.0], 0xFF80_8080);
                fill(d, o, [x0 + 1.0, y - 1.0, x1 - x0 - 2.0, ROW - MARGIN + 2.0], 0xFF00_0000);
                let mut xb = x1 - X_BUT[2] - 2.0;
                if over > 0.0 {
                    xb -= 6.0;
                }
                ec(d, o, [xb, y + 1.0], X_BUT);
            }
            let name = if t.name.trim().is_empty() { unnamed.clone() } else { t.name.clone() };
            text(d, &name, o[0] + x0 + 4.0, o[1] + y + 2.0, 0xFFFF_FFFF, true);
        }
    });
    // The scroll bar (renderScrollBar) when the list is longer than its box.
    if over > 0.0 {
        let (min_y, max_y) = (LIST[1], LIST[1] + LIST[3]);
        let x = LIST[0] + LIST[2] - 6.0;
        let span = max_y - min_y;
        let clear = (span * span / (list.len() as f32 * ROW)).clamp(32.0, span - 8.0);
        let y = min_y + (scroll / over) * (span - clear);
        fill(d, o, [x, min_y, 6.0, span], 0xFF00_0000);
        fill(d, o, [x, y, 6.0, clear], 0xFF4C_4C4C);
        fill(d, o, [x, y, 5.0, clear - 1.0], 0xFFB2_B2B2);
    }
    power_bar(d, o, [8.0, 9.0, 10.0, 120.0], f64::from(get2(data, D_ENERGY)), f64::from(DIALER_BUFFER), true);
    let (b, s) = teleport_button(host, 85.0);
    vanilla_button(d, o, b, &s, mouse);
    if get2(data, D_ENERGY) < DIALER_USE_TELEPORT {
        msg(d, "No Power", 0xFFAA_0000);
    } else if data.get(D_TP_POWERED).copied().unwrap_or(0) == 0 {
        msg(d, "Telepad not powered", 0xFFAA_0000);
    } else if selected.is_none() {
        msg(d, "Enter Target", 0xFFAA_0000);
    } else {
        let progress = data.get(D_PROGRESS).copied().unwrap_or(0) as f32 / 1000.0;
        let ps = (124.0 * progress).floor();
        if ps > 0.0 {
            spr(d, tex, o, [26.0, 110.0], [0.0, 220.0, ps, 10.0]);
        }
        let current = gs(&tn, "current").unwrap_or_default();
        if data.get(D_ACTIVE).copied().unwrap_or(0) != 0 && !current.is_empty() {
            msg(d, &current, 0xFF00_0000);
        } else if data.get(D_BLOCKED).copied().unwrap_or(0) != 0 {
            msg(d, &lang(host, "enderio.gui.telepad.blocked", "Teleport Blocked!"), 0xFFAA_0000);
        }
    }
}

fn click_dialer(host: &dyn ClientHost, _data: &[i32], at: [f32; 2], right: bool, n: &Compound) -> Option<i32> {
    let (pos, tp) = scr(|s| (s.pos, s.telepad))?;
    if tp.is_none() {
        if inside([153.0, 8.0, 16.0, 16.0], at) && !right {
            toggle_range(pos);
        }
        return None;
    }
    let list = dialing::targets(n);
    if let Some((i, on_x)) = list_hit(at, list.len()) {
        let selected = scr(|s| s.selected).flatten();
        if on_x && selected == Some(i) {
            // GuiTargetList.elementClicked on the cross: the target goes; the selection stays in the list.
            scr(|s| {
                if s.selected.is_some_and(|x| x + 1 >= list.len()) {
                    s.selected = list.len().checked_sub(2);
                }
            });
            return Some(dialing::B_DELETE + i as i32);
        }
        scr(|s| s.selected = Some(i));
        return None;
    }
    if inside(teleport_button(host, 85.0).0, at) {
        let i = scr(|s| s.selected).flatten()?;
        return Some(dialing::B_TELEPORT + i as i32);
    }
    None
}

/// The wheel over the dialer's list (GuiScrollableList: half a row a notch).
pub(crate) fn scrolled(screen: &ScreenView<'_>, scroll: [f64; 2], host: &dyn ClientHost) -> bool {
    if screen.menu != Some(DIALER) {
        return false;
    }
    let at = [screen.mouse[0] - screen.rect[0], screen.mouse[1] - screen.rect[1]];
    if !inside(LIST, at) {
        return false;
    }
    let Some(pos) = scr(|s| s.pos) else { return false };
    let n = dialing::targets(&client_nbt(host, pos)).len();
    let over = overhang(n).max(0.0);
    scr(|s| s.scroll = (s.scroll - scroll[1] as f32 * ROW / 2.0).clamp(0.0, over));
    true
}

// ---- Keys and typing (the label field, the printout's name)

pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    if is_printout(screen) {
        return printout_key(key);
    }
    if !matches!(screen.menu, Some(ANCHOR | TELEPAD)) {
        return false;
    }
    if scr(|s| s.focus && s.mode == Mode::Settings) != Some(true) {
        return false;
    }
    match key {
        "key.keyboard.backspace" => {
            scr(|s| {
                s.label.pop();
            });
            send_label();
            true
        }
        "key.keyboard.escape" => false,
        _ => true,
    }
}

pub(crate) fn char_typed(screen: &ScreenView<'_>, c: char) -> bool {
    if is_printout(screen) {
        return printout_char(c);
    }
    if !matches!(screen.menu, Some(ANCHOR | TELEPAD)) {
        return false;
    }
    if scr(|s| s.focus && s.mode == Mode::Settings) != Some(true) {
        return false;
    }
    if c.is_control() || c == '\u{a7}' {
        return true;
    }
    scr(|s| {
        if s.label.chars().count() < 32 {
            s.label.push(c);
        }
    });
    send_label();
    true
}

/// checkLabelForChange: each change goes to the server.
fn send_label() {
    let Some((pos, label)) = scr(|s| (s.pos, s.label.clone())) else { return };
    let mut b = vec![P_LABEL];
    for v in pos {
        put_i32(&mut b, v);
    }
    put_str(&mut b, &label);
    controller::queue_send(b);
}

pub(crate) fn closed(screen: &ScreenView<'_>) {
    if is_printout(screen) {
        printout_closed();
        return;
    }
    if screen.menu.is_some_and(|m| matches!(m, ANCHOR | TELEPAD | DIALER)) {
        *SCR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

// ---- GuiLocationPrintout (the mod's own screen)

struct Pr {
    target: Target,
    /// The hand of the printout being renamed; None for a new one (from the coordinate selector).
    hand: Option<Hand>,
    text: String,
    cancelled: bool,
    close: bool,
}

static PR: Mutex<Option<Pr>> = Mutex::new(None);

fn pr<T>(f: impl FnOnce(&mut Pr) -> T) -> Option<T> {
    PR.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f)
}

const PR_W: f32 = 176.0;
const PR_H: f32 = 116.0;
const PR_FIELD: [f32; 4] = [PR_W / 2.0 - 45.0, 20.0, 90.0, 16.0];
const PR_OK: [f32; 4] = [PR_W - 30.0, PR_H - 30.0, 20.0, 20.0];

pub(crate) fn open_printout(host: &mut dyn ClientHost, target: Target, hand: Option<Hand>) {
    let text = target.name.clone();
    *PR.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pr { target, hand, text, cancelled: false, close: false });
    if !host.mod_screen_open("enderio") {
        *PR.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn is_printout(screen: &ScreenView<'_>) -> bool {
    screen.mod_screen == Some("enderio") && PR.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

fn pr_origin(screen: &ScreenView<'_>) -> [f32; 2] {
    let r = screen.rect;
    [r[0] + ((r[2] - PR_W) / 2.0).floor(), r[1] + ((r[3] - PR_H) / 2.0).floor()]
}

pub(crate) fn render_post(host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
    if !is_printout(event.screen) {
        return;
    }
    let o = pr_origin(event.screen);
    let mouse = [event.screen.mouse[0] - o[0], event.screen.mouse[1] - o[1]];
    let Some((t, s)) = pr(|p| (p.target.clone(), p.text.clone())) else { return };
    let d = &mut *event.draw;
    spr(d, "enderio:gui/40/location_printout", o, [0.0, 0.0], [0.0, 0.0, PR_W, PR_H]);
    field(d, o, PR_FIELD, &s, true);
    let line = format!("{} {} {}", t.pos[0], t.pos[1], t.pos[2]);
    centred(d, o, &line, PR_W / 2.0, 48.0, 0xFFFF_FFFF, true);
    centred(d, o, &target::dim_name(&t.dim), PR_W / 2.0, 48.0 + 9.0 + 4.0, 0xFFFF_FFFF, true);
    vanilla_button(d, o, PR_OK, "Ok", mouse);
    let _ = host;
}

pub(crate) fn mouse_pressed(event: &ScreenMouseButtonPressedPreEvent<'_>) -> bool {
    if !is_printout(event.screen) {
        return false;
    }
    let o = pr_origin(event.screen);
    let at = [event.screen.mouse[0] - o[0], event.screen.mouse[1] - o[1]];
    if inside(PR_OK, at) {
        pr(|p| p.close = true);
    }
    true
}

fn printout_key(key: &str) -> bool {
    match key {
        "key.keyboard.backspace" => {
            pr(|p| {
                p.text.pop();
            });
            printout_changed();
            true
        }
        "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
            pr(|p| p.close = true);
            true
        }
        "key.keyboard.escape" => {
            pr(|p| p.cancelled = true);
            false
        }
        _ => true,
    }
}

fn printout_char(c: char) -> bool {
    if c.is_control() || c == '\u{a7}' {
        return true;
    }
    pr(|p| {
        if p.text.chars().count() < 32 {
            p.text.push(c);
        }
    });
    printout_changed();
    true
}

/// checkLabelForChange: a printout in a hand is renamed as it is typed.
fn printout_changed() {
    let Some((hand, text)) = pr(|p| (p.hand, p.text.clone())) else { return };
    let Some(hand) = hand else { return };
    let mut b = vec![P_PRINTOUT_NAME, u8::from(hand == Hand::Off)];
    put_str(&mut b, text.trim());
    controller::queue_send(b);
}

/// onGuiClosed: a new printout is asked for unless the screen was cancelled (Escape).
fn printout_closed() {
    let Some(p) = PR.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    if p.hand.is_some() || p.cancelled {
        return;
    }
    let mut b = vec![P_PRINTOUT_NEW];
    for v in p.target.pos {
        put_i32(&mut b, v);
    }
    put_str(&mut b, p.text.trim());
    controller::queue_send(b);
}

/// The client tick: the printout screen's Ok or Enter closes it (the hooks that see them can't).
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    if pr(|p| std::mem::take(&mut p.close)) == Some(true) {
        host.mod_screen_close("enderio");
    }
}
