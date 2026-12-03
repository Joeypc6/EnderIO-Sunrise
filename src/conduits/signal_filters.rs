//! Ender IO 5.3.72's redstone signal filters (crazypants.enderio.base.filter.redstone): the insulated redstone
//! conduit's input filter (slot 0, the face's outputFilterUpgrades: timer, sensor) and output filter (slot 1, its
//! inputFilterUpgrades: AND, OR, NAND, NOR, XOR, XNOR, NOT, toggle, counting), their NBT on the filter item (Java's
//! names), what they do to a signal, their screens (RedstoneSignalLogicGui, IncrementingValueFilterGui) and the
//! redstone panel's own buttons (RedstoneSettings: the signal colours and strong).

use super::model::*;
use super::{Sv, ui};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const ITEMS: [&str; 11] = [
    "enderio:redstone_and_filter",
    "enderio:redstone_or_filter",
    "enderio:redstone_nand_filter",
    "enderio:redstone_nor_filter",
    "enderio:redstone_xor_filter",
    "enderio:redstone_xnor_filter",
    "enderio:redstone_not_filter",
    "enderio:redstone_toggle_filter",
    "enderio:redstone_counting_filter",
    "enderio:redstone_timer_filter",
    "enderio:redstone_sensor_filter",
];

/// EnumSignalFilterType's ordinal, by item.
fn logic_type(item: &str) -> Option<i32> {
    ITEMS[..6].iter().position(|i| *i == item).map(|p| [1, 0, 2, 3, 4, 5][p])
}

/// hasGui: the logic filters, counting and timer.
pub(crate) fn has_screen(item: &str) -> bool {
    logic_type(item).is_some() || item == ITEMS[8] || item == ITEMS[9]
}

fn tag(stack: &ItemStack) -> Compound {
    super::filters::filter_tag(stack).unwrap_or_default()
}

fn sub_i(c: &Compound, outer: &str, inner: &str, d: i32) -> i32 {
    gc(c, outer).map_or(d, |t| gi(t, inner, d))
}

fn set_sub(c: &mut Compound, outer: &str, inner: &str, v: Tag) {
    let mut t = gc(c, outer).cloned().unwrap_or_default();
    t.insert(js(inner), v);
    c.insert(js(outer), Tag::Compound(t));
}

/// LogicOutputSignalFilter: two colours (DyeColor.fromIndex(i) by default: black, red).
fn logic_colors(stack: &ItemStack) -> [i32; 2] {
    let c = tag(stack);
    let mut out = [0, 1];
    for (i, t) in glist(&c, "signalColors").iter().enumerate().take(2) {
        if let Tag::Compound(t) = t {
            out[i] = gi(t, "color", i as i32).clamp(0, 15);
        }
    }
    out
}

fn write_logic(stack: &mut ItemStack, ty: i32, colors: [i32; 2]) {
    let mut c = Compound::new();
    set_sub(&mut c, "filterType", "type", Tag::Int(ty));
    let list: Vec<Tag> = colors
        .iter()
        .enumerate()
        .map(|(i, col)| {
            let mut t = Compound::new();
            t.insert(js("index"), Tag::Int(i as i32));
            t.insert(js("color"), Tag::Int(*col));
            Tag::Compound(t)
        })
        .collect();
    c.insert(js("signalColors"), Tag::List(list.into()));
    super::filters::put_tag(stack, c);
}

/// IFilterIncrementingValue: the counting filter's maxCount (1), the timer's time (20).
fn incrementing(stack: &ItemStack) -> i32 {
    let c = tag(stack);
    if sid(stack) == ITEMS[8] { sub_i(&c, "maxCount", "max", 1) } else { sub_i(&c, "maxTime", "max", 20) }
}

/// Actions: 0 / 1 the first colour next / back, 2 / 3 the second; 10 + 2n up, 11 + 2n down by 1, 10, 100, 1000.
pub(crate) fn edit(stack: &ItemStack, action: i32) -> Option<ItemStack> {
    let mut s = stack.clone();
    let id = sid(stack);
    if let Some(ty) = logic_type(id) {
        if !(0..4).contains(&action) {
            return None;
        }
        let mut cols = logic_colors(stack);
        let i = (action / 2) as usize;
        cols[i] = (cols[i] + if action % 2 == 0 { 1 } else { 15 }) % 16;
        write_logic(&mut s, ty, cols);
    } else if id == ITEMS[8] || id == ITEMS[9] {
        if !(10..18).contains(&action) {
            return None;
        }
        let by = [1, 10, 100, 1000][((action - 10) / 2) as usize] * if action % 2 == 0 { 1 } else { -1 };
        let v = incrementing(stack).saturating_add(by);
        let mut c = tag(stack);
        let outer = if id == ITEMS[8] { "maxCount" } else { "maxTime" };
        set_sub(&mut c, outer, "max", Tag::Int(v));
        super::filters::put_tag(&mut s, c);
    } else {
        return None;
    }
    (s != *stack).then_some(s)
}

// ---- What the filters do (the network's update)

/// The stateful filters' state by (dimension, bundle, face), read from the item when first seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum St {
    Timer(i32),
    Toggle(bool, bool),
    Count(i32, bool),
}

static STATE: Mutex<Option<HashMap<(String, Pos, usize), St>>> = Mutex::new(None);

fn with_state<T>(f: impl FnOnce(&mut HashMap<(String, Pos, usize), St>) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn state(dim: &str, pos: Pos, d: usize, stack: &ItemStack) -> St {
    let key = (dim.to_owned(), pos, d);
    let id = sid(stack);
    if let Some(s) = with_state(|m| m.get(&key).copied()) {
        if matches!((s, id), (St::Timer(_), "enderio:redstone_timer_filter") | (St::Toggle(..), "enderio:redstone_toggle_filter") | (St::Count(..), "enderio:redstone_counting_filter")) {
            return s;
        }
    }
    let c = tag(stack);
    let deactivated = |c: &Compound| gc(c, "deactivated").is_none_or(|t| gi(t, "deactivated", 1) != 0);
    match id {
        "enderio:redstone_toggle_filter" => St::Toggle(sub_i(&c, "toggleActive", "active", 0) != 0, deactivated(&c)),
        "enderio:redstone_counting_filter" => St::Count(sub_i(&c, "currentCount", "count", 0), deactivated(&c)),
        _ => St::Timer(sub_i(&c, "currentTime", "time", 0)),
    }
}

fn set_state(dim: &str, pos: Pos, d: usize, s: St) {
    with_state(|m| m.insert((dim.to_owned(), pos, d), s));
}

/// The state written back on the filter item (Java saves it with the conduit), as the conduit's new stack.
fn state_stack(stack: &ItemStack, s: St) -> ItemStack {
    let mut out = stack.clone();
    let mut c = tag(stack);
    match s {
        St::Timer(t) => set_sub(&mut c, "currentTime", "time", Tag::Int(t)),
        St::Toggle(a, de) => {
            set_sub(&mut c, "toggleActive", "active", Tag::Byte(i8::from(a)));
            set_sub(&mut c, "deactivated", "deactivated", Tag::Byte(i8::from(de)));
        }
        St::Count(n, de) => {
            set_sub(&mut c, "currentCount", "count", Tag::Int(n));
            set_sub(&mut c, "deactivated", "deactivated", Tag::Byte(i8::from(de)));
        }
    }
    super::filters::put_tag(&mut out, c);
    out
}

pub(crate) fn input_filter(host: &dyn Host, c: &Conduit, d: usize) -> Option<ItemStack> {
    c.stack(host, "outputFilterUpgrades", d).filter(|s| sid(s) == ITEMS[9] || sid(s) == ITEMS[10])
}

pub(crate) fn output_filter(host: &dyn Host, c: &Conduit, d: usize) -> Option<ItemStack> {
    c.stack(host, "inputFilterUpgrades", d).filter(|s| ITEMS[..9].contains(&sid(s)))
}

/// IInputSignalFilter.apply on the level read from face `d`: the timer gives a pulse when its time comes round with
/// no signal; the sensor reads the neighbour's comparator output.
pub(crate) fn apply_input(sv: &mut Sv<'_>, c: &Conduit, pos: Pos, d: usize, level: i32) -> i32 {
    let Some(f) = input_filter(&*sv.host, c, d) else { return level };
    if sid(&f) == ITEMS[10] {
        return comparator(sv, pos, d);
    }
    let St::Timer(cur) = state(&sv.dim, pos, d, &f) else { return 0 };
    if level == 0 && cur == incrementing(&f) {
        set_state(&sv.dim, pos, d, St::Timer(0));
        15
    } else {
        0
    }
}

/// ComparatorInputSignalFilter: the block's comparator output, as vanilla's AbstractContainerMenu
/// .getRedstoneSignalFromContainer reads a container's slots (through its ITEMS capability); anything else 0.
fn comparator(sv: &mut Sv<'_>, pos: Pos, d: usize) -> i32 {
    let Some(cap) = sv.items_cap(step(pos, d), opposite(d)) else { return 0 };
    let n = cap.size(sv.host);
    if n == 0 {
        return 0;
    }
    let mut any = false;
    let mut sum = 0.0f32;
    for i in 0..n {
        let amount = cap.amount(sv.host, i);
        if amount == 0 {
            continue;
        }
        let Some(r) = cap.resource(sv.host, i) else { continue };
        any = true;
        sum += amount as f32 / max_stack(&*sv.host, r.as_stack()) as f32;
    }
    if !any { 0 } else { (1.0 + sum / n as f32 * 14.0).floor() as i32 }
}

/// IOutputSignalFilter.apply for the face's output colour over the bundled signal; the state's new stack when a
/// stateful filter changed.
pub(crate) fn apply_output(sv: &Sv<'_>, c: &Conduit, pos: Pos, d: usize, color: i32, bundled: &[i32; 16]) -> (i32, Option<ItemStack>) {
    let raw = bundled[color.clamp(0, 15) as usize];
    let Some(f) = output_filter(&*sv.host, c, d) else { return (raw, None) };
    let on = |col: i32| bundled[col.clamp(0, 15) as usize] > 0;
    let max = |b: bool| if b { 15 } else { 0 };
    if let Some(ty) = logic_type(sid(&f)) {
        let cols = logic_colors(&f);
        let or = cols.iter().any(|c| on(*c));
        let and = cols.iter().all(|c| on(*c));
        let xor = cols.iter().filter(|c| on(**c)).count() % 2 == 1;
        return (max(match ty { 0 => or, 1 => and, 2 => !and, 3 => !or, 4 => xor, _ => !xor }), None);
    }
    if sid(&f) == ITEMS[6] {
        return (max(raw == 0), None);
    }
    let before = state(&sv.dim, pos, d, &f);
    let (out, after) = match before {
        St::Toggle(mut active, mut de) => {
            if raw > 0 && de {
                active = !active;
                de = false;
            }
            if raw == 0 {
                de = true;
            }
            (max(active), St::Toggle(active, de))
        }
        St::Count(mut n, mut de) => {
            if raw > 0 && de {
                n += 1;
                de = false;
            }
            if raw == 0 {
                de = true;
            }
            let most = incrementing(&f);
            let v = if n > most {
                n = 1;
                0
            } else {
                max(n == most)
            };
            (v, St::Count(n, de))
        }
        St::Timer(_) => (raw, before),
    };
    if after != before {
        set_state(&sv.dim, pos, d, after);
        return (out, Some(state_stack(&f, after)));
    }
    (out, None)
}

/// TimerInputSignalFilter.shouldUpdate, each tick for the timers of a network (the sensor always): true when the
/// network should read its inputs again.
pub(crate) fn tick(sv: &Sv<'_>, c: &Conduit, pos: Pos, d: usize) -> bool {
    let Some(f) = input_filter(&*sv.host, c, d) else { return false };
    if sid(&f) == ITEMS[10] {
        return true;
    }
    let St::Timer(mut cur) = state(&sv.dim, pos, d, &f) else { return false };
    let time = incrementing(&f);
    cur += 1;
    if cur > time {
        cur = 1;
    }
    set_state(&sv.dim, pos, d, St::Timer(cur));
    cur == time || cur == 1
}

// ---- The redstone panel's own buttons (RedstoneSettings): input colour 22, 31; output colour 112, 31; strong 112, 51.

const IN_COLOR: [f32; 4] = [22.0, 31.0, 16.0, 16.0];
const OUT_COLOR: [f32; 4] = [112.0, 31.0, 16.0, 16.0];
const STRONG: [f32; 4] = [112.0, 51.0, 16.0, 16.0];
/// 194 / 195 input colour next / back, 196 / 197 output, 198 strong.
pub(crate) const B_PANEL: i32 = 194;

/// Data 42..44: the input colour, the output colour, strong.
pub(crate) fn fill_data(data: &mut [i32], c: &Conduit, d: usize) {
    if data.len() < 64 {
        return;
    }
    data[42] = c.rs_input_color(d);
    data[43] = c.rs_output_color(d);
    data[44] = i32::from(c.rs_strong(d));
}

pub(crate) fn panel_button(c: &mut Conduit, d: usize, id: i32) -> bool {
    match id {
        194 | 195 => {
            let v = (c.rs_input_color(d) + if id == 194 { 1 } else { 15 }) % 16;
            c.set_dir_i("inputSignalColor", d, v);
        }
        196 | 197 => {
            let v = (c.rs_output_color(d) + if id == 196 { 1 } else { 15 }) % 16;
            c.set_dir_i("outputSignalColor", d, v);
        }
        198 => {
            let v = !c.rs_strong(d);
            c.set_dir_i("signalStrong", d, i32::from(v));
        }
        _ => return false,
    }
    true
}

pub(crate) fn draw_panel(host: &dyn ClientHost, draw: &mut dyn DrawContext, o: [f32; 2], data: &[i32], mouse: [f32; 2]) {
    // renderCustomOptions (top 29): "Signal Color" at left + 31 and left + 121, top + 6; "Strong Signal" at
    // left + 121, top + 26; dark grey.
    let colour = ui::lang(host, "enderio.gui.signal_color", "Signal Color");
    let strong = ui::lang(host, "enderio.gui.redstone_signal_strength", "Strong Signal");
    ui::text(draw, &colour, o[0] + 41.0, o[1] + 35.0, 0xFF40_4040, false);
    ui::text(draw, &colour, o[0] + 131.0, o[1] + 35.0, 0xFF40_4040, false);
    ui::text(draw, &strong, o[0] + 131.0, o[1] + 55.0, 0xFF40_4040, false);
    ui::color_button(draw, o, IN_COLOR, data[42], mouse);
    ui::color_button(draw, o, OUT_COLOR, data[43], mouse);
    // CheckBox: EnderWidget BUTTON, BUTTON_CHECKED when selected.
    ui::button(draw, o, STRONG, false, mouse);
    if data[44] != 0 {
        ui::ec(draw, o, [STRONG[0], STRONG[1]], [112.0, 208.0, 16.0, 16.0]);
    }
}

/// A press on the redstone panel's own buttons: the menu button to send.
pub(crate) fn panel_press(at: [f32; 2], right: bool) -> Option<i32> {
    if ui::inside(IN_COLOR, at) {
        Some(if right { 195 } else { 194 })
    } else if ui::inside(OUT_COLOR, at) {
        Some(if right { 197 } else { 196 })
    } else if !right && ui::inside(STRONG, at) {
        Some(198)
    } else {
        None
    }
}

fn color_name(host: &dyn ClientHost, c: i32) -> String {
    let n = COLOR_NAMES[c.clamp(0, 15) as usize];
    ui::lang(host, &format!("enderio.color.{n}"), n)
}

pub(crate) fn panel_tooltip(host: &dyn ClientHost, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if ui::inside(IN_COLOR, at) {
        lines.push(ui::lang(host, "enderio.gui.signal_color", "Signal Color"));
        lines.push(color_name(host, data[42]));
    } else if ui::inside(OUT_COLOR, at) {
        lines.push(ui::lang(host, "enderio.gui.signal_color", "Signal Color"));
        lines.push(color_name(host, data[43]));
    } else if ui::inside(STRONG, at) {
        lines.push(ui::lang(host, "enderio.gui.redstone_signal_strength", "Strong Signal"));
    }
}

// ---- The filter screens (AbstractFilterGui on item_filter)

fn heading(host: &dyn ClientHost, item: &str) -> String {
    let (key, english) = match item {
        "enderio:redstone_and_filter" => ("and", "Redstone AND Filter"),
        "enderio:redstone_or_filter" => ("or", "Redstone OR Filter"),
        "enderio:redstone_nand_filter" => ("nand", "Redstone NAND Filter"),
        "enderio:redstone_nor_filter" => ("nor", "Redstone NOR Filter"),
        "enderio:redstone_xor_filter" => ("xor", "Redstone XOR Filter"),
        "enderio:redstone_xnor_filter" => ("xnor", "Redstone XNOR Filter"),
        "enderio:redstone_counting_filter" => ("counting", "Redstone Counting Filter"),
        _ => ("timer", "Redstone Timer Filter"),
    };
    ui::lang(host, &format!("enderio.gui.redstone_filter.{key}"), english)
}

fn value_name(host: &dyn ClientHost, item: &str) -> String {
    if item == ITEMS[8] {
        ui::lang(host, "enderio.gui.redstone_filter.count", "Count")
    } else {
        ui::lang(host, "enderio.gui.redstone_filter.time", "Time")
    }
}

const CLOSE: [f32; 4] = [3.0, 3.0, 16.0, 16.0];

/// RedstoneSignalLogicGui: a colour button each at (13, 34 + 20 i), "Input Signal n" beside it.
fn color_rect(i: usize) -> [f32; 4] {
    [13.0, 34.0 + 20.0 * i as f32, 16.0, 16.0]
}

/// The + / - of IncrementingValueFilterGui (after the label), as the last frame measured them (presses have no font).
static PM: Mutex<([f32; 4], [f32; 4])> = Mutex::new(([0.0; 4], [0.0; 4]));

pub(crate) fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, o: [f32; 2], stack: &ItemStack) {
    ui::read_modifiers(host);
    let mouse = ui::mouse();
    let id = sid(stack);
    ui::spr(draw, "enderio:gui/40/item_filter", o, [0.0, 0.0], [0.0, 0.0, super::filters::W, super::filters::H]);
    ui::text(draw, &heading(host, id), o[0] + 28.0, o[1] + 13.0, 0xFF40_4040, false);
    ui::button(draw, o, CLOSE, false, mouse);
    ui::icon(draw, o, [3.0, 3.0], [0.0, 208.0], [16.0, 16.0], [16.0, 16.0]);
    if logic_type(id).is_some() {
        let cols = logic_colors(stack);
        let label = ui::lang(host, "enderio.gui.redstone_filter.input_signal", "Input Signal");
        for (i, col) in cols.iter().enumerate() {
            ui::color_button(draw, o, color_rect(i), *col, mouse);
            ui::text(draw, &format!("{label} {}", i + 1), o[0] + 33.0, o[1] + 38.0 + 20.0 * i as f32, 0xFF40_4040, false);
        }
    } else {
        let name = value_name(host, id);
        let w = draw.text_width(&name);
        ui::text(draw, &name, o[0] + 13.0, o[1] + 34.0, 0xFF40_4040, false);
        ui::text(draw, &format!(" {}", incrementing(stack)), o[0] + 13.0 + w, o[1] + 34.0, 0xFF40_4040, false);
        // IncrementingValueFilterGui: the + / - after the label (xOffset + width + 24, yOffset - 4 / + 4).
        let x = 13.0 + w.round() + 24.0;
        let (up, down) = ([x, 30.0, 8.0, 8.0], [x, 38.0, 8.0, 8.0]);
        *PM.lock().unwrap_or_else(|e| e.into_inner()) = (up, down);
        for (r, uv) in [(up, [208.0, 32.0]), (down, [208.0, 40.0])] {
            let hover = ui::inside(r, mouse);
            ui::ec(draw, o, [r[0], r[1]], [uv[0], uv[1] + if hover { 16.0 } else { 0.0 }, 8.0, 8.0]);
        }
    }
}

/// The action for a click (A_CLOSE for the arrow), Some(-1) for a used click, None for none.
pub(crate) fn press(stack: &ItemStack, at: [f32; 2], right: bool) -> Option<i32> {
    if ui::inside(CLOSE, at) {
        return Some(if right { -1 } else { super::filters::A_CLOSE });
    }
    if logic_type(sid(stack)).is_some() {
        for i in 0..2 {
            if ui::inside(color_rect(i), at) {
                return Some(i as i32 * 2 + i32::from(right));
            }
        }
        return None;
    }
    let (up, down) = *PM.lock().unwrap_or_else(|e| e.into_inner());
    let hit = if ui::inside(up, at) {
        0
    } else if ui::inside(down, at) {
        1
    } else {
        return None;
    };
    if right {
        return Some(-1);
    }
    // Shift x 10, Control x 100, Alt x 1000: the strongest held wins.
    let (shift, ctrl, alt) = ui::modifiers();
    let step = if alt { 3 } else if ctrl { 2 } else if shift { 1 } else { 0 };
    Some(10 + 2 * step + hit)
}

pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, at: [f32; 2], lines: &mut Vec<String>) {
    if ui::inside(CLOSE, at) {
        lines.push(ui::lang(host, "enderio.gui.item_filter.close", "Close Filter"));
        lines.push(ui::lang(host, "enderio.gui.item_filter.close2", "Go back to previous inventory"));
    } else if logic_type(sid(stack)).is_some() {
        let cols = logic_colors(stack);
        for (i, col) in cols.iter().enumerate() {
            if ui::inside(color_rect(i), at) {
                lines.push(ui::lang(host, "enderio.gui.redstone_filter.signal_color", "Redstone Signal Color"));
                lines.push(color_name(host, *col));
            }
        }
    }
}
