//! Drawing the bundle (ConduitBundleRenderer.addConduitQuads, DefaultConduitRenderer, ConduitInOutRenderer) from its
//! block entity renderer, and the Yeta wrench's display-mode overlay (YetaWrenchOverlayRenderer). Client side.

use super::model::*;
use super::ui;
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy)]
pub(crate) struct Vtx {
    p: [f32; 3],
    uv: [f32; 2],
}

#[derive(Clone)]
pub(crate) struct Quad {
    sprite: &'static str,
    corners: [[f32; 3]; 4],
    uv: [f32; 4],
    tint: u32,
}

/// A fluid drawn inside an arm: its id and the box.
#[derive(Clone)]
pub(crate) struct FluidBox {
    fluid: String,
    bb: Bb,
}

/// A quad of four corners with their own UVs (0..1 of the sprite), in the order the fork's quads take (the two first
/// corners share their u); the winding is kept.
fn push_quad(out: &mut Vec<Quad>, sprite: &'static str, v: [Vtx; 4], tint: u32) {
    let same_u = |a: Vtx, b: Vtx| (a.uv[0] - b.uv[0]).abs() < 1e-6;
    let c = if same_u(v[0], v[1]) { v } else { [v[1], v[2], v[3], v[0]] };
    out.push(Quad { sprite, corners: [c[0].p, c[1].p, c[2].p, c[3].p], uv: [c[0].uv[0] * 16.0, c[0].uv[1] * 16.0, c[2].uv[0] * 16.0, c[1].uv[1] * 16.0], tint });
}

/// BoundingBox.getCornersWithUvForFace.
fn face_corners(b: Bb, face: usize, min_u: f32, max_u: f32, min_v: f32, max_v: f32) -> [Vtx; 4] {
    let (x0, y0, z0, x1, y1, z1) = (b[0], b[1], b[2], b[3], b[4], b[5]);
    let v = |p: [f32; 3], u: f32, vv: f32| Vtx { p, uv: [u, vv] };
    match face {
        2 => [v([x1, y0, z0], min_u, min_v), v([x0, y0, z0], max_u, min_v), v([x0, y1, z0], max_u, max_v), v([x1, y1, z0], min_u, max_v)],
        3 => [v([x0, y0, z1], max_u, min_v), v([x1, y0, z1], min_u, min_v), v([x1, y1, z1], min_u, max_v), v([x0, y1, z1], max_u, max_v)],
        5 => [v([x1, y1, z0], max_u, max_v), v([x1, y1, z1], min_u, max_v), v([x1, y0, z1], min_u, min_v), v([x1, y0, z0], max_u, min_v)],
        4 => [v([x0, y0, z0], max_u, min_v), v([x0, y0, z1], min_u, min_v), v([x0, y1, z1], min_u, max_v), v([x0, y1, z0], max_u, max_v)],
        1 => [v([x1, y1, z1], min_u, min_v), v([x1, y1, z0], min_u, max_v), v([x0, y1, z0], max_u, max_v), v([x0, y1, z1], max_u, min_v)],
        _ => [v([x0, y0, z0], max_u, max_v), v([x1, y0, z0], min_u, max_v), v([x1, y0, z1], min_u, min_v), v([x0, y0, z1], max_u, min_v)],
    }
}

/// RenderUtil.addBakedQuadForFace with uvs (minU, minV, maxU, maxV), rotateUV and flipU.
#[allow(clippy::too_many_arguments)]
fn face_quad(out: &mut Vec<Quad>, b: Bb, sprite: &'static str, face: usize, uvs: [f32; 4], rotate: bool, flip: bool, tint: u32) {
    let mut c = face_corners(b, face, uvs[0], uvs[2], uvs[1], uvs[3]);
    if rotate {
        let first = c[0].uv;
        c[0].uv = c[1].uv;
        c[1].uv = c[2].uv;
        c[2].uv = c[3].uv;
        c[3].uv = first;
    }
    if flip {
        for v in c.iter_mut() {
            v.uv[0] = uvs[2] - v.uv[0];
        }
    }
    push_quad(out, sprite, c, tint);
}

fn cube(out: &mut Vec<Quad>, b: Bb, sprite: &'static str, uvs: [f32; 4], tint: u32) {
    for f in 0..6 {
        face_quad(out, b, sprite, f, uvs, false, false, tint);
    }
}

const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// ConduitTexture.arm(i) and core(i).
fn arm_uv(i: usize) -> [f32; 4] {
    [0.0, 4.0 * i as f32 / 16.0, 0.8125, 4.0 * (i + 1) as f32 / 16.0]
}

fn core_uv(i: Option<usize>) -> [f32; 4] {
    match i {
        Some(0) => [0.0, 0.5, 0.5, 0.0],
        Some(1) => [0.5, 0.5, 1.0, 0.0],
        Some(2) => [0.0, 1.0, 0.5, 0.5],
        Some(3) => [0.5, 1.0, 1.0, 0.5],
        _ => [0.125, 0.875, 0.875, 0.125],
    }
}

/// getTextureForState: the core, the arm and the band of each type.
fn core_texture(c: &Conduit) -> (&'static str, [f32; 4]) {
    match c.def.base {
        Base::Energy => ("enderio:block/conduit_core_0", core_uv(Some(c.def.tier))),
        Base::Item => ("enderio:block/item_conduit_core", core_uv(None)),
        Base::Fluid => ("enderio:block/conduit_core_1", core_uv(Some(c.def.tier))),
        Base::Redstone => ("enderio:block/conduit_core_1", core_uv(Some(3))),
        // DataConduit: ConduitTexture.core() of data_conduit_core.
        Base::Data => ("enderio:block/data_conduit_core", core_uv(None)),
        // MEConduit: ConduitTexture.core() of me_conduit_core, or me_conduit_core_dense when dense.
        Base::Me if c.def.tier == 1 => ("enderio:block/me_conduit_core_dense", core_uv(None)),
        Base::Me => ("enderio:block/me_conduit_core", core_uv(None)),
    }
}

fn arm_texture_dir(c: &Conduit, d: usize) -> (&'static str, [f32; 4]) {
    if c.def.base == Base::Fluid {
        let has = c.tank().0.is_some();
        match c.def.tier {
            0 => {
                return match c.mode(d) {
                    INPUT => (if has { "enderio:block/liquid_conduit_extract" } else { "enderio:block/empty_liquid_conduit_extract" }, FULL),
                    OUTPUT => (if has { "enderio:block/liquid_conduit_insert" } else { "enderio:block/empty_liquid_conduit_insert" }, FULL),
                    _ if c.fluid_locked() => ("enderio:block/liquid_conduit_locked", FULL),
                    _ => ("enderio:block/liquid_conduit", arm_uv(0)),
                };
            }
            1 if c.fluid_locked() => return ("enderio:block/liquid_conduit", arm_uv(2)),
            _ => {}
        }
    }
    arm_texture(c)
}

fn arm_texture(c: &Conduit) -> (&'static str, [f32; 4]) {
    match c.def.base {
        Base::Energy => ("enderio:block/power_conduit", arm_uv(c.def.tier)),
        Base::Item => ("enderio:block/conduit", arm_uv(0)),
        Base::Fluid => ("enderio:block/liquid_conduit", arm_uv([0, 1, 3][c.def.tier.min(2)])),
        Base::Redstone => ("enderio:block/conduit", arm_uv(1)),
        // DataConduit: ConduitTexture.arm(0) of data_conduit.
        Base::Data => ("enderio:block/data_conduit", arm_uv(0)),
        // MEConduit: ConduitTexture.arm(0) of me_conduit, arm(1) when dense.
        Base::Me => ("enderio:block/me_conduit", arm_uv(c.def.tier.min(1))),
    }
}

/// The transmission inside the arm: the item conduit's ender, the redstone conduit's signal line.
fn transmission_texture(c: &Conduit) -> Option<(&'static str, [f32; 4])> {
    match c.def.base {
        Base::Item => Some(("enderio:block/ender_still", [0.09375, 0.375, 0.90625, 0.625])),
        Base::Redstone => Some(("enderio:block/conduit", arm_uv(3))),
        _ => None,
    }
}

/// DefaultConduitRenderer.addQuadsForSection: the four sides of an arm, turned as Java turns them.
fn section(out: &mut Vec<Quad>, b: Bb, sprite: &'static str, uvs: [f32; 4], dir: usize, tint: u32) {
    let rotate_sides = dir == 1 || dir == 0;
    let rotate_tb = dir == 0 || dir == 5 || dir == 3;
    for face in 0..6 {
        if face == dir || face == opposite(dir) {
            continue;
        }
        let mut rs = rotate_sides;
        let mut rt = rotate_tb;
        if face == 1 || face == 0 {
            rs = dir == 3 || dir == 2;
        }
        if dir >= 2 && (face == 2 || face == 5) {
            rt = !rotate_tb;
        }
        if (dir == 2 || dir == 3) && face == 0 {
            rt = !rt;
        }
        face_quad(out, b, sprite, face, uvs, rs, rt, tint);
    }
}

fn shrunk(comp: &Comp) -> Bb {
    let v = dir_vec(comp.dir.unwrap_or(0));
    let s = 0.031_25;
    expand(comp.bb, [if v[0] != 0.0 { 0.0 } else { -s }, if v[1] != 0.0 { 0.0 } else { -s }, if v[2] != 0.0 { 0.0 } else { -s }])
}

/// Quaternion rotation as EnderCore's Quat4d.makeRotate / rotate.
fn rotate(p: [f32; 3], angle: f64, axis: [f64; 3]) -> [f32; 3] {
    let (s, c) = ((0.5 * angle).sin(), (0.5 * angle).cos());
    let (qx, qy, qz, qw) = (axis[0] * s, axis[1] * s, axis[2] * s, c);
    let v = [f64::from(p[0]) - 0.5, f64::from(p[1]) - 0.5, f64::from(p[2]) - 0.5];
    let d = -qx * v[0] - qy * v[1] - qz * v[2];
    let d1 = qw * v[0] + qy * v[2] - qz * v[1];
    let d2 = qw * v[1] - qx * v[2] + qz * v[0];
    let d3 = qw * v[2] + qx * v[1] - qy * v[0];
    let x = d1 * qw - d * qx - d2 * qz + d3 * qy;
    let y = d2 * qw - d * qy + d1 * qz - d3 * qx;
    let z = d3 * qw - d * qz - d1 * qy + d2 * qx;
    [(x + 0.5) as f32, (y + 0.5) as f32, (z + 0.5) as f32]
}

/// ConduitGeometryUtil.IO_RING_VERTS for `dir`, moved by `off`; `grow` lifts an icon over its background.
fn io_ring(out: &mut Vec<Quad>, dir: usize, off: [f32; 3], sprite: &'static str, tint: u32, grow: f32) {
    let r = scale(scale(core_bb(), [0.9; 3]), [0.9, 1.0, 1.0]);
    let r = scale(r, [grow; 3]);
    let (angle, axis): (f64, [f64; 3]) = match dir {
        3 => (std::f64::consts::FRAC_PI_2, [0.0, 1.0, 0.0]),
        2 => (std::f64::consts::PI * 3.0 / 2.0, [0.0, 1.0, 0.0]),
        5 => (std::f64::consts::PI, [0.0, 1.0, 0.0]),
        4 => (0.0, [0.0, 1.0, 0.0]),
        1 => (-std::f64::consts::FRAC_PI_2, [0.0, 0.0, 1.0]),
        _ => (std::f64::consts::FRAC_PI_2, [0.0, 0.0, 1.0]),
    };
    let o = f64::from(hwidth()) * 0.9 * 0.9 + 0.05;
    let v = dir_vec(dir);
    let m = (0.5 - o) as f32;
    let t = [v[0] * m + off[0], v[1] * m + off[1], v[2] * m + off[2]];
    for face in 0..6 {
        let mut c = face_corners(r, face, 0.0, 1.0, 0.0, 1.0);
        for x in c.iter_mut() {
            let p = rotate(x.p, angle, axis);
            x.p = [p[0] + t[0], p[1] + t[1], p[2] + t[2]];
        }
        push_quad(out, sprite, c, tint);
    }
}

/// ConduitInOutRenderer.renderIO: the band when extraction waits on redstone, the ring by the connection's mode.
fn render_io(out: &mut Vec<Quad>, b: &[Conduit], c: &Conduit, d: usize, in_col: i32, out_col: i32) {
    if !c.has_ext(d) {
        return;
    }
    let mode = c.mode(d);
    if !(accepts_input(mode) || accepts_output(mode)) {
        return;
    }
    let off = offset(b, c.def.base, Some(d));
    let rs = c.rs_mode(d);
    if has_controller(c) && rs != RS_IGNORE && rs != RS_NEVER && accepts_input(mode) {
        let v = dir_vec(d);
        let bb = translate(controller_bb(d, off), [v[0] * -0.12, v[1] * -0.12, v[2] * -0.12]);
        for f in (0..6).filter(|f| *f != d) {
            face_quad(out, bb, "enderio:block/white", f, FULL, false, false, DYE_COLORS[c.rs_color(d) as usize]);
        }
    }
    let mut m = mode;
    if c.def.base == Base::Redstone {
        m = match m {
            INPUT => OUTPUT,
            OUTPUT => INPUT,
            x => x,
        };
    }
    io_ring(out, d, off, "enderio:block/item_conduit_io_connector", 0xFF_FFFF, 1.0);
    if accepts_input(m) {
        if accepts_output(m) {
            io_ring(out, d, off, "enderio:block/item_conduit_in_out_in", DYE_COLORS[in_col as usize], 1.002);
            io_ring(out, d, off, "enderio:block/item_conduit_in_out_out", DYE_COLORS[out_col as usize], 1.004);
        } else {
            io_ring(out, d, off, "enderio:block/item_conduit_input", DYE_COLORS[in_col as usize], 1.002);
        }
    } else if accepts_output(m) {
        io_ring(out, d, off, "enderio:block/item_conduit_output", DYE_COLORS[out_col as usize], 1.002);
    }
}

/// The wire frame of a hidden component (addWireBounds).
fn wire(comp: &Comp) -> Bb {
    match comp.dir.filter(|_| comp.kind != Ck::Core) {
        Some(d) => {
            let v = dir_vec(d);
            scale(comp.bb, [if v[0] != 0.0 { 1.0 } else { 0.7 }, if v[1] != 0.0 { 1.0 } else { 0.7 }, if v[2] != 0.0 { 1.0 } else { 0.7 }])
        }
        None => comp.bb,
    }
}

fn bundle_quads(b: &[Conduit], mode: Mode) -> (Vec<Quad>, Vec<FluidBox>) {
    let mut out = Vec::new();
    let mut fluids = Vec::new();
    let mut externals = [false; 6];
    let mut wires: Vec<Bb> = Vec::new();
    for c in b {
        let comps = conduit_comps(b, c);
        if mode.renders(c.def.base) {
            for comp in comps.iter().filter(|x| x.kind == Ck::Arm) {
                let d = comp.dir.unwrap_or(0);
                let (arm_sprite, arm) = arm_texture_dir(c, d);
                let bb = shrunk(comp);
                // The fluid inside a normal or pressurized conduit, its width by how full it is.
                if let (Base::Fluid, 0 | 1) = (c.def.base, c.def.tier) {
                    let (f, a) = c.tank();
                    if let Some(f) = f.filter(|_| a > 0) {
                        let cap = if c.def.tier == 1 { 1000 } else { c.tank_capacity().max(1) };
                        let r = (a as f32 / cap as f32).clamp(0.05, 1.0) * 0.6;
                        let v = dir_vec(d);
                        let inner = scale(bb, [if v[0] != 0.0 { 0.998 } else { r }, if v[1] != 0.0 { 0.998 } else { r }, if v[2] != 0.0 { 0.998 } else { r }]);
                        fluids.push(FluidBox { fluid: f, bb: inner });
                    }
                }
                if let Some((t, uv)) = transmission_texture(c) {
                    // Drawn first, a hair inside the arm (Java draws both on one box).
                    section(&mut out, scale(bb, [0.998; 3]), t, uv, d, 0xFF_FFFF);
                }
                section(&mut out, bb, arm_sprite, arm, d, 0xFF_FFFF);
                if c.def.base == Base::Redstone {
                    render_io(&mut out, b, c, d, c.rs_input_color(d), c.rs_output_color(d));
                }
                if matches!(c.def.base, Base::Energy | Base::Item) {
                    let (i, o) = if c.def.base == Base::Item { (c.dir_i("inSC", d, 2), c.dir_i("outSC", d, 2)) } else { (RED, RED) };
                    render_io(&mut out, b, c, d, i.clamp(0, 15), o.clamp(0, 15));
                }
            }
            for d in 0..6 {
                if c.has_ext(d) && c.mode(d) != DISABLED && c.mode(d) != NOT_SET {
                    externals[d] = true;
                }
            }
        } else {
            wires.extend(comps.iter().map(wire));
        }
    }
    let conns = connectors(b);
    let hub = if mode.is_all() { conns.iter().find(|x| x.kind == Ck::Internal).copied() } else { None };
    for comp in &conns {
        if let Some(h) = hub {
            if comp.kind != Ck::Internal && contains(h.bb, comp.bb) {
                continue;
            }
        }
        match comp.base {
            Some(t) => {
                let Some(c) = b.iter().find(|c| c.def.base == t) else { continue };
                if mode.renders(t) {
                    let (s, uv) = core_texture(c);
                    cube(&mut out, comp.bb, s, uv, 0xFF_FFFF);
                } else {
                    wires.push(wire(comp));
                }
            }
            None => {
                if mode.is_all() {
                    cube(&mut out, comp.bb, "enderio:block/conduit_connector", FULL, 0xFF_FFFF);
                }
            }
        }
    }
    for w in wires {
        cube(&mut out, w, "enderio:block/wire_frame", FULL, 0xFF_FFFF);
    }
    for d in (0..6).filter(|d| externals[*d]) {
        for bb in external_bbs(d) {
            cube(&mut out, bb, "enderio:block/conduit_connector", FULL, 0xFF_FFFF);
        }
    }
    if b.is_empty() {
        let unit = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        for s in [0.1, 0.15, 0.2, 0.25] {
            cube(&mut out, scale(unit, [s; 3]), "enderio:block/wire_frame", FULL, 0xFF_FFFF);
        }
    }
    (out, fluids)
}

/// FacadeRenderState.WIRE_FRAME: the block's outline in the wire frame texture.
fn facade_wire() -> Vec<Quad> {
    let mut out = Vec::new();
    let e = 1.0 / 64.0;
    for a in 0..3 {
        for (u, v) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
            let mut lo = [0.0f32; 3];
            let mut hi = [0.0f32; 3];
            let (b, c) = ((a + 1) % 3, (a + 2) % 3);
            lo[a] = 0.0;
            hi[a] = 1.0;
            lo[b] = if u == 0.0 { 0.0 } else { 1.0 - e };
            hi[b] = lo[b] + e;
            lo[c] = if v == 0.0 { 0.0 } else { 1.0 - e };
            hi[c] = lo[c] + e;
            cube(&mut out, [lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]], "enderio:block/wire_frame", FULL, 0xFF_FFFF);
        }
    }
    out
}

/// What each bundle drew, by its block entity's revision and the display mode it was drawn in.
pub(crate) type Drawn = HashMap<Pos, (Compound, Mode, Vec<Quad>, Vec<FluidBox>)>;
static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);

/// The client's main-hand stack.
pub(crate) fn held(host: &dyn ClientHost) -> Option<ItemStack> {
    let p = host.local_player()?;
    LivingRef::new(p.entity()).with_hand_item(host, Hand::Main, |s| s.project()).flatten()
}

/// `block_entity_submit`.
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    ensure_ids(host);
    let pos = event.pos;
    let held = held(host);
    let mode = display_mode(held.as_ref());
    let entity = event.entity;
    let draw = &mut *event.draw;
    // The facade renderer: the paint's own model; an opaque paint or a transparent facade hides the conduits. A held
    // tool that hides facades (YetaUtil) shows a wire frame instead.
    if let Some((t, paint)) = super::facades::bundle_facade(entity.nbt()) {
        if super::facades::hides_facades(held.as_ref()) {
            for q in facade_wire() {
                draw.quad(q.sprite, q.corners, q.uv, q.tint);
            }
        } else {
            if let Some(state) = host.block_state_id(&paint) {
                draw.block(state);
            }
            if super::facades::is_transparent(t) || super::facades::paint_opaque(host, &paint) {
                return;
            }
        }
    }
    // The block entity's saved compound stands for its revision (the view has none): quads are remade when it changes.
    let rev = entity.nbt().clone();
    let mut g = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    let cache = g.get_or_insert_with(HashMap::new);
    let fresh = cache.get(&pos).is_some_and(|(r, m, _, _)| *r == rev && *m == mode);
    if !fresh {
        if cache.len() > 4096 {
            cache.clear();
        }
        let (q, f) = bundle_quads(&load(entity.nbt()), mode);
        cache.insert(pos, (rev, mode, q, f));
    }
    if let Some((_, _, quads, fluids)) = cache.get(&pos) {
        for q in quads {
            draw.quad(q.sprite, q.corners, q.uv, q.tint);
        }
        for f in fluids {
            if let Some(key) = host.fluid_key(&f.fluid) {
                let options = FluidBoxOptions::new(true, 0.0);
                let _ = draw.fluid_box(&FluidStack::new(key, 1000), f.bb, options);
            }
        }
    }
}

// ---- The Yeta wrench's overlay (overlay mode 0: after a change the mode in the middle, the previous and next beside
// it, for 20 ticks; then in the bottom right corner)

/// IconEIO by MODES: neutral, none, all, item, fluid, energy, redstone, data (WRENCH_OVERLAY_DATA), ME
/// (WRENCH_OVERLAY_ME).
const MODE_ICONS: [[f32; 2]; 9] = [[48.0, 224.0], [64.0, 192.0], [0.0, 192.0], [16.0, 128.0], [0.0, 128.0], [0.0, 112.0], [16.0, 112.0], [128.0, 112.0], [32.0, 128.0]];

static OVERLAY: Mutex<(Option<Mode>, i32)> = Mutex::new((None, 0));

/// `client_tick_post`: the overlay's countdown.
pub(crate) fn hud_tick() {
    let mut o = OVERLAY.lock().unwrap_or_else(|e| e.into_inner());
    if o.1 > 0 {
        o.1 -= 1;
    }
}

pub(crate) fn hud(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let Some(held) = held(host).filter(|h| sid(h) == WRENCH) else { return };
    let mode = display_mode(Some(&held));
    let show = {
        let mut o = OVERLAY.lock().unwrap_or_else(|e| e.into_inner());
        if o.0 != Some(mode) {
            *o = (Some(mode), 20);
        }
        o.1
    };
    let modes = modes(super::me::ae2_installed(host));
    let i = modes.iter().position(|m| *m == mode).unwrap_or(2);
    let [w, h] = draw.size();
    // The icon of the mode at `k` of the cycle shown (MODE_ICONS follows MODES).
    let at_of = |k: usize| MODES.iter().position(|m| *m == modes[k]).unwrap_or(2);
    let mut icon = |k: usize, at: [f32; 2], size: f32| ui::icon(draw, [0.0, 0.0], at, MODE_ICONS[at_of(k)], [16.0, 16.0], [size, size]);
    if show > 0 {
        let (x, y) = ((w / 2.0).floor() - 8.0, (h / 2.0).floor() - 24.0);
        icon(i, [x, y], 16.0);
        icon((i + modes.len() - 1) % modes.len(), [x - 18.0 + 4.0, y + 4.0], 12.0);
        icon((i + 1) % modes.len(), [x + 18.0, y + 4.0], 12.0);
    } else {
        icon(i, [w - 20.0, h - 20.0], 16.0);
    }
}
