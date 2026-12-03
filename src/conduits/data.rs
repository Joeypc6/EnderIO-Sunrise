//! Data conduits (invpanel's DataConduit, DataConduitNetwork): each external connection that is not DISABLED to a
//! block with an item handler (that is no inventory panel) is one inventory of the network's database; the inventory
//! panel and the inventory sensor read the database of the network whose conduit has an external connection towards
//! them (CapabilityDatabaseHandler on that face). The database itself is `invpanel::db`, one per network.

use super::Sv;
use super::model::*;
use super::nets::{members, net_of, nets};
use crate::util::*;

/// DataConduitNetwork: its sources (the inventory's position and the face it is reached through) and its change
/// count (getChangeCount: a source added or removed).
#[derive(Default)]
pub(crate) struct DataNet {
    pub dirty: bool,
    pub sources: Vec<(Pos, usize)>,
    pub change_count: u32,
}

/// canConnectToExternal: a block entity with an item handler on the face (not a bundle).
pub(crate) fn external(sv: &mut Sv<'_>, pos: Pos, d: usize) -> bool {
    let n = step(pos, d);
    !sv.is_bundle(n) && sv.items_cap(n, opposite(d)).is_some()
}

/// getExternalInventory: the item handler beside the face, unless it is an inventory panel (its return area is never a
/// source of its own database).
fn source_at(sv: &mut Sv<'_>, pos: Pos, d: usize) -> bool {
    let n = step(pos, d);
    !crate::invpanel::is_panel(&sv.block(n)) && sv.items_cap(n, opposite(d)).is_some()
}

/// checkConnections of every member: the sources again; a different list counts as a change.
pub(crate) fn tick(sv: &mut Sv<'_>, id: u32) {
    if !nets(|n| n.nets.get(&id).and_then(|x| x.data.as_ref()).is_some_and(|d| d.dirty)) {
        return;
    }
    let mut sources = Vec::new();
    for p in members(id) {
        let Some(b) = sv.bundle_at(p) else { continue };
        let Some(i) = find(&b, Base::Data) else { continue };
        for d in 0..6 {
            // ConnectionMode.isActive: anything but DISABLED.
            if b[i].has_ext(d) && b[i].mode(d) != DISABLED && source_at(sv, p, d) {
                sources.push((step(p, d), opposite(d)));
            }
        }
    }
    nets(|n| {
        if let Some(x) = n.nets.get_mut(&id).and_then(|x| x.data.as_mut()) {
            if x.sources != sources {
                x.sources = sources;
                x.change_count = x.change_count.wrapping_add(1);
            }
            x.dirty = false;
        }
    });
}

/// DataConduit.hasCapability(DATABASE_HANDLER, facing): the data network of the conduit in the bundle at `pos` whose
/// external connection on face `d` (towards the asking block) is not DISABLED, with its change count and sources.
pub(crate) fn handler_at(sv: &Sv<'_>, pos: Pos, d: usize) -> Option<(u32, u32, Vec<(Pos, usize)>)> {
    let b = sv.bundle_at(pos)?;
    let i = find(&b, Base::Data)?;
    if !b[i].has_ext(d) || b[i].mode(d) == DISABLED {
        return None;
    }
    let id = net_of(&sv.dim, pos, Base::Data)?;
    nets(|n| n.nets.get(&id).and_then(|x| x.data.as_ref()).map(|x| (id, x.change_count, x.sources.clone())))
}

/// Network `id`'s change count and sources, while it exists.
pub(crate) fn state(id: u32) -> Option<(u32, Vec<(Pos, usize)>)> {
    nets(|n| n.nets.get(&id).and_then(|x| x.data.as_ref()).map(|x| (x.change_count, x.sources.clone())))
}

/// Whether network `id` still exists (its database goes with it: destroyNetwork resets it).
pub(crate) fn alive(id: u32) -> bool {
    nets(|n| n.nets.get(&id).is_some_and(|x| x.base == Base::Data))
}
