//! The fluid tank's and the zombie generators' in-world fluid (TankFluidRenderer, ZombieGeneratorRenderer:
//! TankRenderHelper.mkTank), drawn from the block entity's update tag.

use crate::machine::{Kind, mach};
use crate::util::*;
use mod_api::*;
use std::collections::HashSet;
use std::sync::Mutex;

/// The block entities whose shown tank changed this tick: sent to their clients at the end of the server tick, once
/// the tick's fields are written back (as Java's TileTank sends its fluid on a change).
static CHANGED: Mutex<Option<HashSet<(String, Pos)>>> = Mutex::new(None);

/// Whether this machine draws its tank in the world.
fn draws(kind: Kind) -> bool {
    matches!(kind, Kind::Tank | Kind::Zombie | Kind::KillerJoe)
}

/// After a machine's tick: queue a client update if its tank changed.
pub(crate) fn note(dim: &str, pos: Pos, kind: Kind, before: Option<&Tag>, after: Option<&Tag>) {
    if draws(kind) && before != after {
        CHANGED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert((dim.to_owned(), pos));
    }
}

/// The server tick's end: the queued updates.
pub(crate) fn send(host: &mut dyn ServerHost) {
    let changed = CHANGED.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    for (dim, pos) in changed {
        if let Some(level) = host.level(&dim) {
            sync_in(host, level, pos);
        }
    }
}

/// `block_entity_submit` of a machine: the tank's fluid as mkTank lays it out (xz border, bottom and top in pixels).
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(m) = mach(event.block) else { return };
    let (border, min_y, max_y, capacity) = match m.kind {
        Kind::Tank => (0.45, 0.5, 15.5, crate::machines2::tank_size(m.level > 1)),
        // KillerJoeRenderer: mkTank(tank, 2.51, 1, 14), as the zombie generator's jar.
        Kind::Zombie | Kind::KillerJoe => (2.51, 1.0, 14.0, 2000),
        _ => return,
    };
    let Some(t) = gc(event.entity.nbt(), "tank") else { return };
    let amount = gi(t, "Amount", 0);
    let Some(fluid) = gs(t, "FluidName").filter(|f| amount > 0 && !f.is_empty()) else { return };
    let Some(key) = host.fluid_key(&fluid) else { return };
    let ratio = (amount as f32 / capacity as f32).clamp(0.0, 1.0);
    let px = 1.0 / 16.0;
    let (lo, hi) = (border * px, (16.0 - border) * px);
    // A gas (Vapor of Levity, negative density) fills from the top down.
    let gas = fluid == "enderio:vapor_of_levity";
    let (y0, y1) = if gas { (max_y - (max_y - min_y) * ratio, max_y) } else { (min_y, (max_y - min_y) * ratio + min_y) };
    let bounds = [lo, y0 * px, lo, hi, y1 * px, hi];
    event.draw.fluid_box(&FluidStack::new(key, amount as u32), bounds, FluidBoxOptions::new(gas, 0.0));
}
