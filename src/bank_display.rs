//! The capacitor banks' in-world displays (powertools/machine/capbank/render: CapBankRenderer, FillGauge,
//! FillGaugeBakery, IoDisplay; CapBankClientNetwork.computeIODisplayInfo). A face set to LEVEL_BAR (a sneak click with
//! an empty hand, or the wrench on a disabled face: `bank::click_face`) shows the network's fill gauge; IO shows the
//! network's average input and output. As in Java the faces of a bank wall read as one: the gauges of a column of
//! the same tier join into one bar (filled by the network's ratio over the whole height), and a rectangle of IO faces
//! shows one panel across it, drawn by its top left bank.
//!
//! The server puts the network's numbers in each bank's `hz_disp` (sent in the update tag) and sends them again every
//! 20 ticks while a face shows something (CapBankClientNetwork.requestPowerUpdate(cb, 20)).

use crate::bank::{bank, displays, with_net};
use crate::machine::{commas, Fields};
use crate::util::*;
use mod_api::*;

const GAUGE: &str = "enderio:block/capacitor_bank_overlays";
const PANEL: &str = "enderio:block/cap_bank_info_panel";

/// InfoDisplayType.
const LEVEL_BAR: i32 = 1;
const IO: i32 = 2;

// ---- The server

/// After a bank's tick: the network's ratio and averages, sent every 20 ticks while a face shows a display.
pub(crate) fn after_tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields) {
    if displays(&e.nbt).iter().all(|d| *d == 0) {
        if has(&e.nbt, "hz_disp") {
            rm(&mut e.nbt, "hz_disp");
        }
        return;
    }
    let dim = host.dimension().to_owned();
    let Some((ratio, avg_in, avg_out)) = with_net(&dim, pos, |n| {
        let ratio = if n.max > 0 { n.stored() as f64 / n.max as f64 } else { 0.0 };
        (ratio, n.avg_in.average(), n.avg_out.average())
    }) else {
        return;
    };
    let t = gi(&e.nbt, "hz_disp_t", 0) + 1;
    si(&mut e.nbt, "hz_disp_t", t % 20);
    if t < 20 && has(&e.nbt, "hz_disp") {
        return;
    }
    let mut c = Compound::new();
    sd(&mut c, "ratio", ratio);
    sf(&mut c, "in", avg_in);
    sf(&mut c, "out", avg_out);
    if gc(&e.nbt, "hz_disp") != Some(&c) {
        sc(&mut e.nbt, "hz_disp", c);
        crate::machine_render::queue_sync(&dim, pos);
    }
}

pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    if let Some(v) = e.nbt.get(&js("hz_disp")) {
        out.insert(js("hz_disp"), v.clone());
    }
}

// ---- Geometry helpers (EnderCore BoundingBox.getCornersWithUvForFace, HalfBakedQuad)

/// The face's step (x, z) for a horizontal face index (2 north, 3 south, 4 west, 5 east).
fn dir(f: usize) -> (i32, i32) {
    match f {
        2 => (0, -1),
        3 => (0, 1),
        4 => (-1, 0),
        _ => (1, 0),
    }
}

/// EnumFacing.rotateYCCW (Java's `left` of a face) and rotateY (`right`).
fn left_of(f: usize) -> usize {
    match f {
        2 => 4,
        4 => 3,
        3 => 5,
        _ => 2,
    }
}

fn right_of(f: usize) -> usize {
    match f {
        2 => 5,
        5 => 3,
        3 => 4,
        _ => 2,
    }
}

/// A box's face with Java's corners and UVs (fractions of the sprite), as `quad` takes it: the four corners from one
/// whose UV starts the rectangle (each corner keeps its own UV), and the rectangle in texels of 16.
pub(crate) fn face_quad(b: [f32; 6], face: usize, u: [f32; 2], v: [f32; 2]) -> ([[f32; 3]; 4], [f32; 4]) {
    let [a, bb, c, d, e, f] = b;
    let (umin, umax, vmin, vmax) = (u[0], u[1], v[0], v[1]);
    // getCornersWithUvForFace, each list counter-clockwise seen from the front.
    let corners: [([f32; 3], [f32; 2]); 4] = match face {
        0 => [([a, bb, c], [umax, vmax]), ([d, bb, c], [umin, vmax]), ([d, bb, f], [umin, vmin]), ([a, bb, f], [umax, vmin])],
        1 => [([d, e, f], [umin, vmin]), ([d, e, c], [umin, vmax]), ([a, e, c], [umax, vmax]), ([a, e, f], [umax, vmin])],
        2 => [([d, bb, c], [umin, vmin]), ([a, bb, c], [umax, vmin]), ([a, e, c], [umax, vmax]), ([d, e, c], [umin, vmax])],
        3 => [([a, bb, f], [umax, vmin]), ([d, bb, f], [umin, vmin]), ([d, e, f], [umin, vmax]), ([a, e, f], [umax, vmax])],
        4 => [([a, bb, c], [umax, vmin]), ([a, bb, f], [umin, vmin]), ([a, e, f], [umin, vmax]), ([a, e, c], [umax, vmax])],
        _ => [([d, e, c], [umax, vmax]), ([d, e, f], [umin, vmax]), ([d, bb, f], [umin, vmin]), ([d, bb, c], [umax, vmin])],
    };
    // The rotation whose corners 0, 1 share u and 1, 2 share v: then corner i's UV is the rectangle's.
    let k = (0..4).find(|&k| corners[k].1[0] == corners[(k + 1) % 4].1[0] && corners[(k + 1) % 4].1[1] == corners[(k + 2) % 4].1[1]).unwrap_or(0);
    let at = |i: usize| corners[(k + i) % 4];
    let uv = [at(0).1[0] * 16.0, at(0).1[1] * 16.0, at(2).1[0] * 16.0, at(2).1[1] * 16.0];
    ([at(0).0, at(1).0, at(2).0, at(3).0], uv)
}

fn draw_face(d: &mut dyn BlockEntityDrawContext, sprite: &str, b: [f32; 6], face: usize, u: [f32; 2], v: [f32; 2]) {
    let (corners, uv) = face_quad(b, face, u, v);
    let _ = d.quad(sprite, corners, uv, 0xFF_FFFF);
}

// ---- The client

/// The bank's data as the client has it.
fn data_at(host: &dyn ClientHost, level: LevelRef, p: Pos) -> Option<Compound> {
    host.block_entity(level, p)?.data(host)
}

fn block_at(host: &dyn ClientHost, level: LevelRef, p: Pos) -> String {
    level.block(host, p).and_then(|b| b.id(host)).unwrap_or_default().to_owned()
}

/// isSideSolid of the block in front: a full collision cube.
fn covered(host: &dyn ClientHost, level: LevelRef, p: Pos) -> bool {
    let Some(s) = level.block_state(host, p) else { return false };
    let mut full = false;
    level.visit_block_shape(host, s, p, BlockShapeKind::Collision, &mut |b| {
        full |= b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0;
        if full { core::ops::ControlFlow::Break(()) } else { core::ops::ControlFlow::Continue(()) }
    });
    full
}

/// `block_entity_submit` of a bank: each horizontal face's display.
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let block = event.block.to_owned();
    let Some(tier) = bank(&block) else { return };
    let nbt = event.entity.nbt().clone();
    let disp = displays(&nbt);
    if disp.iter().all(|d| *d == 0) {
        return;
    }
    let Some(level) = host.level(host.dimension()) else { return };
    let pos = event.pos;
    let d = &mut *event.draw;
    d.push();
    d.level_light();
    for f in 2..6 {
        match disp[f] {
            LEVEL_BAR => gauge(host, level, pos, &block, tier.creative, f, &nbt, d),
            IO => io_panel(host, level, pos, &block, f, &nbt, d),
            _ => {}
        }
    }
    d.pop();
}

/// The gauge's column: (height, this bank's offset from the bottom, joined above, joined below) (countNeighbors).
pub(crate) fn column(pos: Pos, multiblock: bool, gauge_at: impl Fn(Pos) -> bool) -> (i32, i32, bool, bool) {
    if !multiblock {
        return (1, 0, false, false);
    }
    let (mut height, mut offset, mut up, mut down) = (1, 0, false, false);
    let mut p = pos;
    loop {
        p = [p[0], p[1] + 1, p[2]];
        if !gauge_at(p) {
            break;
        }
        height += 1;
        up = true;
    }
    p = pos;
    loop {
        p = [p[0], p[1] - 1, p[2]];
        if !gauge_at(p) {
            break;
        }
        height += 1;
        offset += 1;
        down = true;
    }
    (height, offset, up, down)
}

/// calculateFillLevel: the part of the network's fill this bank shows, in pixels (3 to 16).
pub(crate) fn fill_level(ratio: f64, height: i32, offset: i32) -> f64 {
    let ratio = ratio.min(1.0);
    ((ratio * f64::from(height * 16 - 6) - f64::from(offset * 16)).min(13.0) + 3.0).max(0.0)
}

/// FillGaugeBakery.mkQuads, built on the north face and turned to `f`.
#[allow(clippy::too_many_arguments)]
fn gauge(host: &dyn ClientHost, level: LevelRef, pos: Pos, block: &str, creative: bool, f: usize, nbt: &Compound, d: &mut dyn BlockEntityDrawContext) {
    if covered(host, level, step(pos, f)) {
        return;
    }
    // CapBankType.isMultiblock: all but the creative bank.
    let (height, offset, up, down) = column(pos, !creative, |p| {
        block_at(host, level, p) == block && !covered(host, level, step(p, f)) && data_at(host, level, p).is_some_and(|n| displays(&n)[f] == LEVEL_BAR)
    });
    let fill = if creative {
        8.0
    } else {
        let ratio = gc(nbt, "hz_disp").map_or(0.0, |c| gd(c, "ratio", 0.0));
        fill_level(ratio, height, offset)
    };
    let px = 0.0625_f32;
    let upper = if up { 16.0 } else { 13.0 } * px;
    let lower = if down { 0.0 } else { 3.0 } * px;
    let (out, bit_in) = (-0.03125_f32, 0.000_625_f32);
    // Turned from north to the face about the block's centre (VertexRotationFacing).
    let turn = match f {
        3 => 180.0,
        4 => 90.0,
        5 => -90.0,
        _ => 0.0,
    };
    d.push();
    d.rotate_about([0.0, 1.0, 0.0], turn, [0.5, 0.5, 0.5]);
    let (n, s, w, e, u, dn) = (2usize, 3usize, 4usize, 5usize, 1usize, 0usize);
    let border1 = [0.375, lower, out, 0.4375, upper, bit_in];
    draw_face(d, GAUGE, border1, n, [0.938_125, 0.999_375], [lower, upper]);
    draw_face(d, GAUGE, border1, e, [0.938_125, 0.968_125], [lower, upper]);
    draw_face(d, GAUGE, border1, w, [0.999_375, 0.969_375], [lower, upper]);
    let border2 = [0.5625, lower, out, 0.625, upper, bit_in];
    draw_face(d, GAUGE, border2, n, [0.750_625, 0.811_875], [lower, upper]);
    draw_face(d, GAUGE, border2, e, [0.750_625, 0.780_625], [lower, upper]);
    draw_face(d, GAUGE, border2, w, [0.811_875, 0.781_875], [lower, upper]);
    let (bl, bu) = (if down { 0.0 } else { 2.0 } * px, if up { 16.0 } else { 14.0 } * px);
    draw_face(d, GAUGE, [0.375, bl, out, 0.625, bu, bit_in], s, [0.250_625, 0.499_375], [bl, bu]);
    if !down {
        let b3 = [0.375, lower - px, out, 0.625, 0.1875, bit_in];
        draw_face(d, GAUGE, b3, n, [0.000_312_5, 0.249_687_5], [0.813_125, 0.874_375]);
        draw_face(d, GAUGE, b3, u, [0.000_312_5, 0.249_687_5], [0.843_75, 0.874_375]);
        draw_face(d, GAUGE, b3, dn, [0.000_312_5, 0.249_687_5], [0.843_75, 0.874_375]);
        draw_face(d, GAUGE, b3, w, [0.188_125, 0.218_125], [0.813_125, 0.874_375]);
        draw_face(d, GAUGE, b3, e, [0.061_875, 0.031_875], [0.813_125, 0.874_375]);
    }
    if !up {
        let b4 = [0.375, 0.8125, out, 0.625, upper + px, bit_in];
        draw_face(d, GAUGE, b4, n, [0.000_312_5, 0.249_687_5], [0.125_625, 0.186_875]);
        draw_face(d, GAUGE, b4, u, [0.000_312_5, 0.249_687_5], [0.125_625, 0.156_25]);
        draw_face(d, GAUGE, b4, dn, [0.000_312_5, 0.249_687_5], [0.125_625, 0.156_25]);
        draw_face(d, GAUGE, b4, w, [0.188_125, 0.218_125], [0.125_625, 0.186_875]);
        draw_face(d, GAUGE, b4, e, [0.061_875, 0.031_875], [0.125_625, 0.186_875]);
    }
    let (gl, gu) = (if down { 0.0 } else { 2.5 } * px, if up { 16.0 } else { 13.5 } * px);
    draw_face(d, GAUGE, [0.40625, gl, -0.007_812_5, 0.59375, gu, bit_in], n, [0.78125, 0.96875], [gl, gu]);
    if fill > 0.001 {
        let fl = if down { 0.0 } else { 2.99 } * px;
        let top = fill as f32 * px;
        draw_face(d, GAUGE, [0.40625, fl, -0.015_625, 0.59375, top, bit_in], n, [0.534_375, 0.715_625], [fl, top]);
    }
    d.pop();
}

/// CapBankClientNetwork.IOInfo: the panel this bank draws: Some((width, height)) for the top left bank of a
/// rectangle of IO faces (or a single one), None inside a rectangle.
pub(crate) fn io_info(pos: Pos, f: usize, is_io: impl Fn(Pos) -> bool) -> Option<(i32, i32)> {
    const SINGLE: Option<(i32, i32)> = Some((1, 1));
    let (lx, lz) = dir(left_of(f));
    let (rx, rz) = dir(right_of(f));
    let at = |x: i32, y: i32, z: i32| is_io([x, y, z]);
    let [mut x, mut y, mut z] = pos;
    let (mut h_off, mut v_off) = (0, 0);
    while at(x + lx, y, z + lz) {
        x += lx;
        z += lz;
        h_off += 1;
    }
    while at(x, y + 1, z) {
        y += 1;
        v_off += 1;
    }
    if at(x + lx, y, z + lz) {
        return SINGLE;
    }
    let (mut width, mut height) = (1, 1);
    let (mut xt, yt0, mut zt) = (x, y, z);
    while at(xt + rx, yt0, zt + rz) {
        if at(xt + rx, yt0 + 1, zt + rz) {
            return SINGLE;
        }
        xt += rx;
        zt += rz;
        width += 1;
    }
    let mut yt = y;
    while at(x, yt - 1, z) {
        yt -= 1;
        let (mut xx, mut zz) = (x, z);
        if at(x + lx, yt, z + lz) {
            return SINGLE;
        }
        for _ in 1..width {
            xx += rx;
            zz += rz;
            if !at(xx, yt, zz) {
                return SINGLE;
            }
        }
        if at(xx + rx, yt, zz + rz) {
            return SINGLE;
        }
        height += 1;
    }
    let (mut xx, mut zz) = (x, z);
    yt -= 1;
    for _ in 0..width {
        if at(xx, yt, zz) {
            return SINGLE;
        }
        xx += rx;
        zz += rz;
    }
    if width == 1 && height == 1 {
        return SINGLE;
    }
    if h_off <= 0 && v_off <= 0 { Some((width, height)) } else { None }
}

/// IoDisplay.getChangeText: the rounded average, in thousands with a K when too wide.
fn change_text(d: &dyn BlockEntityDrawContext, avg: f32) -> String {
    let mut change = avg.abs().round() as i64;
    let txt = commas(change);
    if d.text_width(&legacy_text(&txt)) > 38.0 && change > 1000 {
        change /= 1000;
        return format!("{}K", commas(change));
    }
    txt
}

/// IoDisplay.render: the info panel across the rectangle and its headings and numbers.
fn io_panel(host: &dyn ClientHost, level: LevelRef, pos: Pos, block: &str, f: usize, nbt: &Compound, d: &mut dyn BlockEntityDrawContext) {
    let Some((w, h)) = io_info(pos, f, |p| block_at(host, level, p) == block && data_at(host, level, p).is_some_and(|n| displays(&n)[f] == IO)) else { return };
    let (w, h) = (w as f32, h as f32);
    let off = (1.0 - 0.85) / 2.0;
    let e = 0.002;
    let y0 = off - (h - 1.0);
    let y1 = 1.0 - off;
    let (b, face) = match f {
        2 => ([off, y0, -e, w - off, y1, -e], 2),
        3 => ([off - (w - 1.0), y0, 1.0 + e, 1.0 - off, y1, 1.0 + e], 3),
        5 => ([1.0 + e, y0, off, 1.0 + e, y1, w - off], 5),
        _ => ([-e, y0, off - (w - 1.0), -e, y1, 1.0 - off], 4),
    };
    draw_face(d, PANEL, b, face, [0.0, 1.0], [0.0, 1.0]);
    let disp = gc(nbt, "hz_disp");
    let avg_in = disp.map_or(0.0, |c| gf(c, "in", 0.0));
    let avg_out = disp.map_or(0.0, |c| gf(c, "out", 0.0));
    let size = 0.15 * w.min(h);
    let scale = size / 9.0;
    let heading = |k: &str, en: &str| lang(host, &format!("enderio.capbank.iodisplay.{k}"), en);
    // (heading, value, the value's colour): STABLE black, GAIN / INPUT dark green, LOSS / OUTPUT dark red.
    let (lines, mut offset): (Vec<(String, String, u32)>, f32) = if h * 3.0 >= w * 4.0 {
        (vec![(heading("input", "Input"), change_text(d, avg_in), 0x00_3F00), (heading("output", "Output"), change_text(d, avg_out), 0x3F_0000)], -size * 2.5)
    } else {
        let change = (avg_in - avg_out).round() as i32;
        let (k, en, col) = if change > 0 { ("gain", "In", 0x00_3F00) } else if change < 0 { ("loss", "Out", 0x3F_0000) } else { ("stable", "I/O", 0) };
        (vec![(heading(k, en), change_text(d, change as f32), col)], -size)
    };
    let (dx, dz) = dir(f);
    let (rx, rz) = dir(right_of(f));
    let cx = dx as f32 * 1.02 / 2.0 + 0.5 + rx as f32 * (w - 1.0) * 0.5;
    let cy = 1.0 + size * 0.5 - h * 0.5;
    let cz = dz as f32 * 1.02 / 2.0 + 0.5 + rz as f32 * (w - 1.0) * 0.5;
    // The text's plane faces out of the face: +z turned to the face's normal.
    let turn = match f {
        2 => 180.0,
        4 => -90.0,
        5 => 90.0,
        _ => 0.0,
    };
    d.push();
    d.translate([cx, cy, cz]);
    d.rotate_about([0.0, 1.0, 0.0], turn, [0.0, 0.0, 0.0]);
    for (head, value, col) in lines {
        for (text, colour) in [(head, 0u32), (value, col)] {
            let t = legacy_text(&text);
            let width = d.text_width(&t);
            d.push();
            d.translate([0.0, -offset, 0.0]);
            d.scale([scale, -scale, scale]);
            let _ = d.text(&t, [-(width / 2.0).floor(), 0.0], colour, false, None);
            d.pop();
            offset += size * 1.5;
        }
    }
    d.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn gauge_column_and_fill() {
        let set: HashSet<Pos> = [[0, 0, 0], [0, 1, 0], [0, 2, 0]].into_iter().collect();
        assert_eq!(column([0, 1, 0], true, |p| set.contains(&p)), (3, 1, true, true));
        assert_eq!(column([0, 0, 0], true, |p| set.contains(&p)), (3, 0, true, false));
        assert_eq!(column([0, 0, 0], false, |p| set.contains(&p)), (1, 0, false, false));
        // A full network: each of three shows its whole 16 px... clamped at 13 + 3.
        assert_eq!(fill_level(1.0, 3, 1), 16.0);
        // Half of a 3-high column (42 px of 48 - 6 = 21): the bottom full, the middle 5 px over its 3.
        assert_eq!(fill_level(0.5, 3, 0), 16.0);
        assert_eq!(fill_level(0.5, 3, 1), 8.0);
        assert_eq!(fill_level(0.5, 3, 2), 0.0);
        assert_eq!(fill_level(0.0, 1, 0), 3.0);
    }

    #[test]
    fn io_rectangles() {
        // A 2 wide, 2 high wall on the north face (x 0..1, y 0..1); `right` of north is east (+x).
        let set: HashSet<Pos> = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]].into_iter().collect();
        let is = |p: Pos| set.contains(&p);
        // Java's origin is the bank with nothing to its left (west of a north face is its left? rotateYCCW(north)
        // = west) and nothing above: (0, 1).
        assert_eq!(io_info([0, 1, 0], 2, is), Some((2, 2)));
        assert_eq!(io_info([1, 0, 0], 2, is), None);
        assert_eq!(io_info([0, 0, 0], 2, is), None);
        // A lone face is single.
        let one: HashSet<Pos> = [[5, 5, 5]].into_iter().collect();
        assert_eq!(io_info([5, 5, 5], 2, |p| one.contains(&p)), Some((1, 1)));
        // An L shape isn't a rectangle: single.
        let l: HashSet<Pos> = [[0, 0, 0], [1, 0, 0], [0, 1, 0]].into_iter().collect();
        assert_eq!(io_info([0, 1, 0], 2, |p| l.contains(&p)), Some((1, 1)));
    }

    #[test]
    fn north_face_quad_uvs() {
        // NORTH: Java's (min x, min y) corner has (max u, min v) and its opposite (max x, max y) (min u, max v); the
        // list is turned so each corner keeps its own UV in the rectangle.
        let (c, uv) = face_quad([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], 2, [0.25, 0.5], [0.0, 1.0]);
        assert_eq!(uv, [8.0, 0.0, 4.0, 16.0]);
        assert_eq!(c[0], [0.0, 0.0, 0.0]);
        assert_eq!(c[1], [0.0, 1.0, 0.0]);
        assert_eq!(c[2], [1.0, 1.0, 0.0]);
    }
}
