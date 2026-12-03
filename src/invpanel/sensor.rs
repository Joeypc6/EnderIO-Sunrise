//! TileInventoryPanelSensor and GuiSensor on the machine framework (`Kind::InvSensor`): every 10 ticks (after a slow
//! start of 10) it counts its item in the database of the data conduit network beside it; below "start" it emits 15,
//! from "stop" up it stops. It uses its 2 µI a tick whether or not it has them (AbstractPoweredTaskEntity's usePower of
//! a ContinuousTask: whatever is there), as in Java, so it works without power too. Its signal is weak, on every face
//! whose IO mode is not DISABLED.

use super::SENSOR;
use crate::conduits::Sv;
use crate::machine::*;
use crate::ui::{self, inside, power_bar, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

const TEX: &str = "enderio:gui/40/inv_panel_sensor";

// ---- Menu data and buttons

const S_START: usize = 19; // 2
const S_STOP: usize = 21; // 2
const S_SEEN: usize = 23;

const B_LOW: i32 = 0x1_0000; // + the low 16 bits of the value
const B_START: i32 = 0x4_0000; // + the high 16 bits: commit "start when <"
const B_STOP: i32 = 0x5_0000; // + the high 16 bits: commit "stop when >="
const B_GHOST: i32 = 0x6_0000; // the ghost slot clicked with the cursor's stack

/// GuiSensor's ghost slot and fields.
const GHOST: [f32; 4] = [80.0, 9.0, 16.0, 16.0];
const FIELDS: [[f32; 4]; 2] = [[108.0, 34.0, 42.0, 14.0], [108.0, 52.0, 42.0, 14.0]];
const POWER: [f32; 4] = [16.0, 14.0, 9.0, 57.0];

/// The sensors' signals and faces, by level and position (block_signal has no block entity to read).
static SIGNALS: Mutex<Option<HashMap<(String, Pos), (i32, [i32; 6])>>> = Mutex::new(None);

fn signals<T>(f: impl FnOnce(&mut HashMap<(String, Pos), (i32, [i32; 6])>) -> T) -> T {
    f(SIGNALS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// getWeakPower(side): the signal through a face that is not DISABLED; never strong.
pub(crate) fn signal(dim: &str, pos: Pos, face: usize, direct: bool) -> i32 {
    if direct {
        return 0;
    }
    signals(|m| m.get(&(dim.to_owned(), pos)).map_or(0, |(s, modes)| if modes[opposite(face)] != IO_DISABLED { *s } else { 0 }))
}

/// canConnectRedstone.
pub(crate) fn connects(dim: &str, pos: Pos, face: usize) -> bool {
    signals(|m| m.get(&(dim.to_owned(), pos)).is_none_or(|(_, modes)| modes[opposite(face)] != IO_DISABLED))
}

pub(crate) fn is_active(e: &Fields) -> bool {
    gi(&e.nbt, "currentSignal", 0) > 0
}

fn start(n: &Compound) -> i32 {
    gi(n, "startCount", 32)
}

fn stop(n: &Compound) -> i32 {
    gi(n, "stopCount", 64)
}

fn item_to_check(host: &dyn Host, n: &Compound) -> Option<ItemStack> {
    gc(n, "itemToCheck").and_then(|c| stack_from_nbt(host, c))
}

/// getInventoryDB: the first face (DOWN to EAST) with a data conduit's external connection towards the sensor.
fn count_in_network(host: &mut dyn ServerHost, dim: &str, pos: Pos, item: &ItemStack) -> Option<i64> {
    let found = {
        let sv = Sv::here(host)?;
        (0..6).find_map(|d| crate::conduits::data::handler_at(&sv, step(pos, d), opposite(d)))
    };
    let (net, cc, sources) = found?;
    super::db::ensure(dim, net, cc, &sources);
    Some(super::db::with_db(dim, net, |db| db.lookup(item).map_or(0, |id| db.count(id))).unwrap_or(0))
}

/// setCurrentSignal: the neighbours told (broadcastSignal).
fn set_signal(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, v: i32) {
    if gi(&e.nbt, "currentSignal", 0) == v {
        return;
    }
    si(&mut e.nbt, "currentSignal", v);
    let dim = host.dimension().to_owned();
    let modes = face_modes(&e.nbt);
    signals(|m| m.insert((dim, pos), (v, modes)));
    if let Some(state) = level.block_state(&*host, pos) {
        let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::Neighbours);
    }
}

/// checkProgress (each tick the redstone check passes; the sensor has no redstone button: always).
pub(crate) fn tick(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach) {
    let dim = host.dimension().to_owned();
    // usePower: the use per tick, of whatever there is.
    let c = crate::recipes::caches(&*host);
    let used = power_use(&c, e, m).min(energy(e));
    let max = max_energy(&c, e, m);
    set_energy(e, energy(e) - used, max);
    let modes = face_modes(&e.nbt);
    let v = gi(&e.nbt, "currentSignal", 0);
    signals(|s| s.insert((dim.clone(), pos), (v, modes)));
    // slowstart: 10 ticks after loading.
    let slow = gi(&e.nbt, "hz_slow", 10);
    if slow > 0 {
        si(&mut e.nbt, "hz_slow", slow - 1);
        return;
    }
    if !work(e, 10) {
        return;
    }
    match item_to_check(&*host, &e.nbt) {
        Some(item) => match count_in_network(host, &dim, pos, &item) {
            Some(n) => {
                // updateRedstone: emitting stops at "stop" or more; not emitting starts below "start".
                let emitting = gi(&e.nbt, "currentSignal", 0) > 0;
                if emitting && n >= i64::from(stop(&e.nbt)) {
                    set_signal(host, level, pos, e, 0);
                } else if !emitting && n < i64::from(start(&e.nbt)) {
                    set_signal(host, level, pos, e, 15);
                }
            }
            None => set_signal(host, level, pos, e, 0),
        },
        None => set_signal(host, level, pos, e, 0),
    }
}

pub(crate) fn fill_data(_host: &dyn Host, e: &Fields, d: &mut [i32]) {
    put2(d, S_START, start(&e.nbt));
    put2(d, S_STOP, stop(&e.nbt));
    d[S_SEEN] = gi(&e.nbt, "hz_settings", 0) & 0x7FFF;
}

/// The update tag's ghost (the client draws the item to check).
pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    if let Some(v) = e.nbt.get(&js("itemToCheck")) {
        out.insert(js("itemToCheck"), v.clone());
    }
}

/// PacketItemCount (values above 0 only: checkForTextChange), PacketItemToCheck.
pub(crate) fn button(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields, id: i32, carried: &mut Option<ItemStack>) -> bool {
    match id {
        x if (B_LOW..B_LOW + 0x1_0000).contains(&x) => si(&mut e.nbt, "hz_low", x & 0xFFFF),
        x if (B_START..B_STOP + 0x1_0000).contains(&x) => {
            let v = ((x & 0xFFFF) << 16) | (gi(&e.nbt, "hz_low", 0) & 0xFFFF);
            // TextFieldEnder's 6 digits.
            if !(1..=999_999).contains(&v) {
                return true;
            }
            si(&mut e.nbt, if x < B_STOP { "startCount" } else { "stopCount" }, v);
            let k = gi(&e.nbt, "hz_settings", 0) + 1;
            si(&mut e.nbt, "hz_settings", k);
        }
        B_GHOST => {
            // GuiSensor.mouseClickMove: an empty cursor clears the slot; a stack fills an empty slot (one of it).
            let cur = item_to_check(&*host, &e.nbt);
            match carried.as_ref() {
                None => rm(&mut e.nbt, "itemToCheck"),
                Some(s) if cur.is_none() => {
                    if let Some(one) = with_count(s, 1) {
                        sc(&mut e.nbt, "itemToCheck", stack_to_nbt(&*host, &one));
                    }
                }
                _ => return true,
            }
            let dim = host.dimension().to_owned();
            queue_sync(&dim, pos);
        }
        _ => return false,
    }
    true
}

// ---- Syncing the ghost to the client

static SYNC: Mutex<Vec<(String, Pos)>> = Mutex::new(Vec::new());

fn queue_sync(dim: &str, pos: Pos) {
    SYNC.lock().unwrap_or_else(|e| e.into_inner()).push((dim.to_owned(), pos));
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let all = std::mem::take(&mut *SYNC.lock().unwrap_or_else(|e| e.into_inner()));
    for (dim, pos) in all {
        if let Some(level) = host.level(&dim) {
            sync_in(host, level, pos);
        }
    }
}

pub(crate) fn removed(dim: &str, pos: Pos) {
    signals(|m| m.remove(&(dim.to_owned(), pos)));
}

// ---- The screen (GuiSensor)

#[derive(Default)]
struct SUi {
    pos: Option<Pos>,
    field: Option<usize>,
    texts: [String; 2],
    seen: i32,
}

static SUI: Mutex<Option<SUi>> = Mutex::new(None);

fn sui<T>(f: impl FnOnce(&mut SUi) -> T) -> T {
    f(SUI.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(SUi::default))
}

fn ssync(host: &dyn ClientHost) {
    let pos = host.screen_pos();
    sui(|u| {
        if u.pos != pos {
            *u = SUi { pos, seen: -1, ..SUi::default() };
        }
    });
}

fn client_nbt(host: &dyn ClientHost) -> Option<Compound> {
    let pos = host.screen_pos()?;
    let level = host.level(host.dimension())?;
    host.block_entity(level, pos)?.data(host)
}

pub(crate) fn draw(host: &dyn ClientHost, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    ssync(host);
    spr(d, TEX, o, [0.0, 0.0], [0.0, 0.0, 176.0, 166.0]);
    power_bar(d, o, POWER, f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), true);
    if let Some(item) = client_nbt(host).and_then(|n| item_to_check(host, &n)) {
        d.item_stack(&item, [o[0] + GHOST[0], o[1] + GHOST[1]], 16.0);
    }
    if inside(GHOST, mouse) {
        ui::fill(d, o, GHOST, 0x80FF_FFFF);
    }
    let seen = data[S_SEEN];
    let (a, b) = (get2(data, S_START), get2(data, S_STOP));
    sui(|u| {
        if u.seen != seen && u.field.is_none() {
            u.seen = seen;
            u.texts = [a.to_string(), b.to_string()];
        }
    });
    let (texts, focus) = sui(|u| (u.texts.clone(), u.field));
    let labels = [
        lang(host, "enderio.gui.inventorySensor.control1", "Start when < ").trim().to_owned(),
        lang(host, "enderio.gui.inventorySensor.control2", "Stop when >=").trim().to_owned(),
    ];
    for i in 0..2 {
        let r = FIELDS[i];
        let w = d.text_width(&labels[i]);
        text(d, &labels[i], o[0] + r[0] - 3.0 - w, o[1] + r[1] + 3.0, 0xFF00_0000, false);
        ui::fill(d, o, [r[0] - 1.0, r[1] - 1.0, r[2] + 2.0, r[3] + 2.0], 0xFFA0_A0A0);
        ui::fill(d, o, r, 0xFF00_0000);
        let mut s = texts[i].clone();
        if focus == Some(i) && (ui::ticks() / 6) % 2 == 0 {
            s.push('_');
        }
        text(d, &s, o[0] + r[0] + 4.0, o[1] + r[1] + (r[3] - 8.0) / 2.0, 0xFFE0_E0E0, true);
    }

}

pub(crate) fn tooltip(host: &dyn ClientHost, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if inside(POWER, at) {
        lines.push(format!("{} / {}", commas(i64::from(get2(data, D_ENERGY))), lang_power(host, i64::from(get2(data, D_MAX)))));
    }
}

pub(crate) fn click(at: [f32; 2], right: bool) -> Option<i32> {
    if let Some(i) = (0..2).find(|i| inside(FIELDS[*i], at)) {
        sui(|u| u.field = Some(i));
        return None;
    }
    sui(|u| u.field = None);
    if inside(GHOST, at) && !right {
        return Some(B_GHOST);
    }
    None
}

/// TextFieldEnder.getInteger: a value above 0 is sent (16 bits at a time).
fn commit(i: usize) {
    let s = sui(|u| u.texts[i].clone());
    let Ok(v) = s.parse::<i32>() else { return };
    if v <= 0 {
        return;
    }
    ui::with_ui(|u| {
        u.queued.push(B_LOW | (v & 0xFFFF));
        u.queued.push(if i == 0 { B_START } else { B_STOP } | ((v >> 16) & 0xFFFF));
    });
}

fn ours(screen: &ScreenView<'_>) -> bool {
    screen.menu == Some(SENSOR)
}

pub(crate) fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    if !ours(screen) {
        return false;
    }
    let Some(i) = sui(|u| u.field) else { return false };
    match key {
        "key.keyboard.backspace" => {
            sui(|u| {
                u.texts[i].pop();
            });
            commit(i);
            true
        }
        "key.keyboard.escape" => false,
        _ => true,
    }
}

pub(crate) fn char_typed(screen: &ScreenView<'_>, c: char) -> bool {
    if !ours(screen) {
        return false;
    }
    let Some(i) = sui(|u| u.field) else { return false };
    // FILTER_NUMERIC, at most 6 characters.
    if !c.is_ascii_digit() {
        return true;
    }
    let next = sui(|u| format!("{}{c}", u.texts[i]));
    if next.len() <= 6 {
        sui(|u| u.texts[i] = next);
        commit(i);
    }
    true
}

pub(crate) fn closed() {
    sui(|u| *u = SUi::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_buttons_carry_six_digits() {
        let v = 999_999;
        let low = B_LOW | (v & 0xFFFF);
        let high = B_START | ((v >> 16) & 0xFFFF);
        assert!((B_LOW..B_LOW + 0x1_0000).contains(&low));
        assert!((B_START..B_STOP).contains(&high));
        assert_eq!(((high & 0xFFFF) << 16) | (low & 0xFFFF), v);
    }
}
