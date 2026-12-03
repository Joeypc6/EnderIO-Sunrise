//! The screen drawing helpers the conduit screens share (EnderCore's widgets, Ender IO's widgetsv2 icons, the redstone
//! mode picker), on the fork's `DrawContext`. Client side.

use mod_api::*;
use std::sync::Mutex;

pub(crate) const WIDGETS: &str = "enderio:gui/40/widgetsv2";
const EC_WIDGETS: &str = "enderio:gui/endercore_widgets";

/// IconEIO (widgetsv2, 256-space UVs): the redstone modes IGNORE, ON, OFF, NEVER.
pub(crate) const ICON_RS: [[f32; 2]; 4] = [[96.0, 224.0], [80.0, 224.0], [64.0, 224.0], [112.0, 224.0]];
// EnderWidget (EnderCore widgets.png).
pub(crate) const BUTTON: [f32; 2] = [0.0, 208.0];
pub(crate) const BUTTON_HIGHLIGHT: [f32; 2] = [16.0, 208.0];
const BUTTON_DOWN: [f32; 2] = [48.0, 208.0];
const BUTTON_DOWN_HIGHLIGHT: [f32; 2] = [64.0, 208.0];

pub(crate) fn inside(r: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
}

pub(crate) fn lang(host: &dyn ClientHost, key: &str, english: &str) -> String {
    host.translate(key).unwrap_or_else(|| english.to_owned())
}

/// Part `uv` of a GUI texture at `at`, its own size.
pub(crate) fn spr(draw: &mut dyn DrawContext, tex: &str, o: [f32; 2], at: [f32; 2], uv: [f32; 4]) {
    draw.sprite(tex, uv, [o[0] + at[0], o[1] + at[1], uv[2], uv[3]], None);
}

/// Part of a GUI texture drawn at `alpha` (GhostSlotHandler.drawGhostSlotGrayout).
pub(crate) fn spr_alpha(draw: &mut dyn DrawContext, tex: &str, o: [f32; 2], at: [f32; 2], uv: [f32; 4], alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    draw.sprite(tex, uv, [o[0] + at[0], o[1] + at[1], uv[2], uv[3]], Some((a << 24) | 0x00FF_FFFF));
}

/// A widgetsv2 icon (its PNG is 512 for a 256 map), drawn `size` big.
pub(crate) fn icon(draw: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], uv: [f32; 2], wh: [f32; 2], size: [f32; 2]) {
    draw.sprite(WIDGETS, [uv[0] * 2.0, uv[1] * 2.0, wh[0] * 2.0, wh[1] * 2.0], [o[0] + at[0], o[1] + at[1], size[0], size[1]], None);
}

/// An EnderCore widget (EnderWidget's map is 256 square; its PNG is 512).
pub(crate) fn ec(draw: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], uv: [f32; 4]) {
    draw.sprite(EC_WIDGETS, [uv[0] * 2.0, uv[1] * 2.0, uv[2] * 2.0, uv[3] * 2.0], [o[0] + at[0], o[1] + at[1], uv[2], uv[3]], None);
}

/// An EnderCore widget stretched into `dst` (ItemSettings' 32 x 16 priority field from the 16 x 16 BUTTON_DOWN).
pub(crate) fn ec_stretch(draw: &mut dyn DrawContext, o: [f32; 2], uv: [f32; 4], dst: [f32; 4]) {
    draw.sprite(EC_WIDGETS, [uv[0] * 2.0, uv[1] * 2.0, uv[2] * 2.0, uv[3] * 2.0], [o[0] + dst[0], o[1] + dst[1], dst[2], dst[3]], None);
}

pub(crate) fn frame(draw: &mut dyn DrawContext, o: [f32; 2], at: [f32; 2], uv: [f32; 2]) {
    ec(draw, o, at, [uv[0], uv[1], 16.0, 16.0]);
}

pub(crate) fn fill(draw: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], argb: u32) {
    draw.fill([o[0] + r[0], o[1] + r[1], r[2], r[3]], argb);
}

pub(crate) fn text(draw: &mut dyn DrawContext, s: &str, x: f32, y: f32, argb: u32, shadow: bool) {
    draw.text(s, [x, y], argb, shadow);
}

pub(crate) fn button(draw: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], down: bool, mouse: [f32; 2]) {
    let hover = inside(r, mouse);
    let uv = match (down, hover) {
        (false, false) => BUTTON,
        (false, true) => BUTTON_HIGHLIGHT,
        (true, false) => BUTTON_DOWN,
        (true, true) => BUTTON_DOWN_HIGHLIGHT,
    };
    frame(draw, o, [r[0], r[1]], uv);
}

/// A colour button (ColorButton): the frame and the dye's colour inside.
pub(crate) fn color_button(draw: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], col: i32, mouse: [f32; 2]) {
    button(draw, o, r, false, mouse);
    let c = super::model::DYE_COLORS[col.clamp(0, 15) as usize];
    fill(draw, o, [r[0] + 2.0, r[1] + 2.0, r[2] - 4.0, r[3] - 4.0], 0xFF00_0000 | c);
}

/// CycleButton's picker: a 2x2 grid of 17-pixel cells, the current mode's under the button.
pub(crate) fn picker_bounds(btn: [f32; 4], current: i32) -> [f32; 4] {
    let c = current.clamp(0, 3) as f32;
    let (cx, cy) = ((c % 2.0) * 17.0, 3.0 + (c / 2.0).floor() * 17.0);
    [btn[0] - cx, btn[1] - cy, 38.0, 38.0]
}

pub(crate) fn draw_picker(draw: &mut dyn DrawContext, o: [f32; 2], btn: [f32; 4], current: i32) {
    let b = picker_bounds(btn, current);
    fill(draw, o, [b[0] - 2.0, b[1] + 1.0, b[2] - 1.0, b[3] - 1.0], 0xFF40_4040);
    fill(draw, o, [b[0] - 1.0, b[1] + 2.0, b[2] - 3.0, b[3] - 3.0], 0xFF80_8080);
    for i in 0..4 {
        let at = [b[0] + (i % 2) as f32 * 17.0, b[1] + 3.0 + (i / 2) as f32 * 17.0];
        frame(draw, o, at, if i == current { BUTTON_DOWN_HIGHLIGHT } else { BUTTON });
        icon(draw, o, at, ICON_RS[i as usize], [16.0, 16.0], [16.0, 16.0]);
    }
}

pub(crate) fn picker_cell(btn: [f32; 4], current: i32, at: [f32; 2]) -> Option<i32> {
    let b = picker_bounds(btn, current);
    (0..4).find(|i| inside([b[0] + (i % 2) as f32 * 17.0, b[1] + 3.0 + (i / 2) as f32 * 17.0, 17.0, 17.0], at))
}

// ---- Client state shared by the screens: the pointer and the menu buttons to send.

pub(crate) struct Cl {
    mouse: [f32; 2],
    send: Vec<i32>,
    mods: (bool, bool, bool),
}

static CL: Mutex<Cl> = Mutex::new(Cl { mouse: [0.0, 0.0], send: Vec::new(), mods: (false, false, false) });

pub(crate) fn set_mouse(at: [f32; 2]) {
    CL.lock().unwrap_or_else(|e| e.into_inner()).mouse = at;
}

pub(crate) fn mouse() -> [f32; 2] {
    CL.lock().unwrap_or_else(|e| e.into_inner()).mouse
}

/// A menu button press, sent from the next client tick (the hooks that see a press can't always send it).
pub(crate) fn send_button(id: i32) {
    CL.lock().unwrap_or_else(|e| e.into_inner()).send.push(id);
}

/// Shift, Control and Alt as last read.
pub(crate) fn read_modifiers(host: &dyn ClientHost) {
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    let ctrl = host.is_key_down("key.keyboard.left.control") || host.is_key_down("key.keyboard.right.control");
    let alt = host.is_key_down("key.keyboard.left.alt") || host.is_key_down("key.keyboard.right.alt");
    CL.lock().unwrap_or_else(|e| e.into_inner()).mods = (shift, ctrl, alt);
}

pub(crate) fn modifiers() -> (bool, bool, bool) {
    CL.lock().unwrap_or_else(|e| e.into_inner()).mods
}

/// `client_tick_post`: the queued presses go to the open menu.
pub(crate) fn flush(host: &mut dyn ClientHost) {
    let ids: Vec<i32> = std::mem::take(&mut CL.lock().unwrap_or_else(|e| e.into_inner()).send);
    if ids.is_empty() {
        return;
    }
    let Some(menu) = host.local_player().and_then(|p| p.container_menu(&*host)) else { return };
    for id in ids {
        menu.click_button(host, id);
    }
}
