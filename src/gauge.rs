//! The energy gauge (powertools/machine/gauge: BlockGauge, TileGauge, TESRGauge, FillGaugeBakery): an invisible
//! block that shows, on each horizontal neighbour holding energy (not a capacitor bank or a conduit), a fill gauge
//! on the face towards it. The server reads the neighbours' `ENERGY` every 6 ticks (GaugeConfig.updateLimit 5, plus one) and
//! sends the levels in the update tag; the block entity draws the gauges. Its selection box hugs the gauges (no
//! collision), as BlockGauge.getBoundingBox.

use crate::util::*;
use mod_api::*;

pub(crate) const GAUGE: &str = "enderio:energy_gauge";
const SPRITE: &str = "enderio:block/block_gauge_overlay";

type Fields = mod_api::item::containers::ModBlockEntityFields;

pub(crate) struct Gauge;

/// The horizontal faces (index 2..6) in the stored order.
const HORIZONTAL: [usize; 4] = [2, 3, 4, 5];

/// getDisplays: for each horizontal direction to a neighbour with energy, its fill level.
fn displays(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> [Option<f32>; 4] {
    let mut out = [None; 4];
    for (i, f) in HORIZONTAL.iter().enumerate() {
        let n = step(pos, *f);
        let id = level.block(&*host, n).map(|b| b.id(&*host).unwrap_or_default().to_owned()).unwrap_or_default();
        if crate::conduits::energy::is_bank(&id) || crate::conduits::model::is_bundle_id(&id) {
            continue;
        }
        let cap = level.capability(host, &ENERGY, n, Some(FACES[opposite(*f)])).or_else(|| level.capability(host, &ENERGY, n, Some(Direction::Down)));
        if let Some(cap) = cap {
            let (stored, max) = (cap.amount(host), cap.capacity(host));
            out[i] = Some(if max > 0 { stored as f32 / max as f32 } else { 0.0 });
        }
    }
    out
}

/// BlockGauge.getBoundingBox: around the gauges drawn (a full block with none).
pub(crate) fn outline(sides: &[bool; 4]) -> [f64; 6] {
    if !sides.iter().any(|s| *s) {
        return [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    }
    let (mut x0, mut x1, mut z0, mut z1) = (1.0f64, 0.0f64, 1.0f64, 0.0f64);
    let [n, s, w, e] = *sides;
    if n || s {
        x0 = x0.min(0.375);
        x1 = x1.max(0.625);
        if n {
            z0 = z0.min(0.0);
            z1 = z1.max(0.03125);
        }
        if s {
            z0 = z0.min(0.96875);
            z1 = z1.max(1.0);
        }
    }
    if e || w {
        z0 = z0.min(0.375);
        z1 = z1.max(0.625);
        if w {
            x0 = x0.min(0.0);
            x1 = x1.max(0.09375);
        }
        if e {
            x0 = x0.min(0.96875);
            x1 = x1.max(1.0);
        }
    }
    [x0, 0.125, z0, x1, 0.875, z1]
}

fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let t = gi(&e.nbt, "hz_t", 0); // the game time (tick_copy)
    // TileGauge.collectData: a new reading once `lastResponse + updateLimit < now`, so every updateLimit + 1 ticks.
    let every = crate::config::i32(crate::config::k::GAUGE_UPDATE_FREQUENCY_LIMIT).max(0) + 1;
    if t % every != 0 && has(&e.nbt, "gauge") {
        return;
    }
    let d = displays(host, level, pos);
    let v: Vec<i32> = d.iter().map(|x| x.map_or(-1, |r| (r.clamp(0.0, 1.0) * 10000.0).round() as i32)).collect();
    if gia(&e.nbt, "gauge") != v {
        sia(&mut e.nbt, "gauge", v);
        let sides = d.map(|x| x.is_some());
        if let Some(be) = host.block_entity(level, pos) {
            let shapes = BlockEntityShapes { outline: vec![outline(&sides)], collision: Vec::new() };
            let _ = be.set_shapes(host, Some(shapes));
        }
        crate::power::queue_sync(host.dimension(), pos);
    }
}

// ---- Drawing (FillGaugeBakery.mkQuads, built facing north and turned to the face)

/// A box with its faces' UVs (fractions of the sprite): (box, [(face, u0, u1, v0, v1)]).
type Part = ([f32; 6], Vec<(usize, f32, f32, f32, f32)>);

fn parts(fill: f32) -> (Vec<Part>, Option<Part>) {
    let px = 1.0 / 16.0;
    let (lower, upper) = (3.0 * px, 13.0 * px);
    let (out, bit) = (-0.03125, 0.000625);
    let mut v: Vec<Part> = vec![
        ([0.375, lower, out, 0.4375, upper, bit], vec![(2, 0.938125, 0.999375, lower, upper), (5, 0.938125, 0.968125, lower, upper), (4, 0.999375, 0.969375, lower, upper)]),
        ([0.5625, lower, out, 0.625, upper, bit], vec![(2, 0.750625, 0.811875, lower, upper), (5, 0.750625, 0.780625, lower, upper), (4, 0.811875, 0.781875, lower, upper)]),
        ([0.375, 2.0 * px, out, 0.625, 14.0 * px, bit], vec![(3, 0.250625, 0.499375, 2.0 * px, 14.0 * px)]),
    ];
    for (bx, vs) in [([0.375, lower - px, out, 0.625, 0.1875, bit], (0.813125, 0.874375, 0.84375)), ([0.375, 0.8125, out, 0.625, upper + px, bit], (0.125625, 0.186875, 0.15625))] {
        let (v0, v1, vt) = vs;
        let (a, b) = if v0 < 0.5 { (v0, vt) } else { (vt, v1) };
        v.push((
            bx,
            vec![(2, 0.0003125, 0.2496875, v0, v1), (1, 0.0003125, 0.2496875, a, b), (0, 0.0003125, 0.2496875, a, b), (4, 0.188125, 0.218125, v0, v1), (5, 0.061875, 0.031875, v0, v1)],
        ));
    }
    v.push(([0.40625, 2.5 * px, -0.0078125, 0.59375, 13.5 * px, bit], vec![(2, 0.78125, 0.96875, 2.5 * px, 13.5 * px)]));
    let lit = (fill > 0.001).then(|| ([0.40625, 2.99 * px, -0.015625, 0.59375, fill * px, bit], vec![(2, 0.534375, 0.715625, 2.99 * px, fill * px)]));
    (v, lit)
}

fn draw_part(d: &mut dyn BlockEntityDrawContext, p: &Part) {
    for (face, u0, u1, v0, v1) in &p.1 {
        let corners = crate::reservoir::face_corners(p.0, *face);
        let _ = d.quad(SPRITE, corners, [u0 * 16.0, v0 * 16.0, u1 * 16.0, v1 * 16.0], 0xFF_FFFF);
    }
}

/// One gauge on the face `f` of the neighbour (the face towards the gauge): built at the north side, turned to `f`,
/// moved into the neighbour.
fn draw_gauge(d: &mut dyn BlockEntityDrawContext, f: usize, ratio: f32) {
    let deg = match f {
        3 => 180.0,
        4 => 270.0,
        5 => 90.0,
        _ => 0.0,
    };
    let dir = step([0, 0, 0], f);
    let (bg, lit) = parts(ratio * 10.0 + 3.0);
    d.push();
    d.translate([-dir[0] as f32, -dir[1] as f32, -dir[2] as f32]);
    d.rotate_about([0.0, 1.0, 0.0], -deg, [0.5, 0.5, 0.5]);
    for p in &bg {
        draw_part(d, p);
    }
    if let Some(p) = lit {
        draw_part(d, &p);
    }
    d.pop();
}

pub(crate) fn submit(_host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let v = gia(event.entity.nbt(), "gauge");
    if v.len() != 4 {
        return;
    }
    let d = &mut *event.draw;
    let mut any = false;
    for (i, f) in HORIZONTAL.iter().enumerate() {
        if v[i] >= 0 {
            // The data is kept by the face towards the gauge (the direction's opposite).
            draw_gauge(d, opposite(*f), v[i] as f32 / 10000.0);
            any = true;
        }
    }
    if !any {
        // No neighbour with energy: every side's gauge sweeps up and down (100 ticks a cycle).
        let t = (d.game_time().rem_euclid(100)) as f32 + d.partial();
        let w = if t > 50.0 { 100.0 - t } else { t };
        for f in HORIZONTAL {
            draw_gauge(d, f, w / 50.0);
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("gauge").blocks(&[GAUGE]).build();
    r.block_entity_part(&ty, Gauge).expect("enderio:gauge is a native block entity type");
}

#[mod_api::sunrise_part]
impl BlockPart for Gauge {}

#[mod_api::sunrise_part]
impl BlockEntityPart for Gauge {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, tick);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::new();
        if let Some(v) = event.entity.nbt().get(&js("gauge")) {
            out.insert(js("gauge"), v.clone());
        }
        Some(out)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        submit(host, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_hugs_the_gauges() {
        assert_eq!(outline(&[false; 4]), [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
        // A gauge to the north only: a thin plate at the north side.
        assert_eq!(outline(&[true, false, false, false]), [0.375, 0.125, 0.0, 0.625, 0.875, 0.03125]);
        // East and west: across the block in x.
        assert_eq!(outline(&[false, false, true, true]), [0.0, 0.125, 0.375, 1.0, 0.875, 0.625]);
    }
}
