//! Every call from the ME conduit into AE2, in one place: AE2-Sunrise's `ae2::api` (an optional dependency, the `ae2`
//! feature). The bundle is one external grid node (MEConduitGrid: idle 0, colour TRANSPARENT, CABLE or DENSE_CABLE,
//! connectable on its conduit connections and its external sides that aren't DISABLED). Without AE2 (the feature off,
//! or the mod not installed) nothing joins: no cable is accepted, no channels are carried.

use mod_api::{Host, LevelRef, ServerHost};

#[cfg(feature = "ae2")]
pub(crate) use ::ae2::api::ExternalNode;

/// A grid node of another mod's block (`ae2::api::ExternalNode`, its stand-in without AE2): a transparent cable that
/// joins every colour.
#[cfg(not(feature = "ae2"))]
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub(crate) struct ExternalNode {
    /// false: a CABLE node (8 channels); true: DENSE_CABLE (32) (MEConduitGrid.getFlags: DENSE_CAPACITY).
    pub dense: bool,
    /// The sides it may connect on: bit i for side i, in Direction's 3D order down, up, north, south, west, east.
    pub sides: u8,
    /// AE per tick it draws (MEConduitGrid.getIdlePowerUsage: 0).
    pub idle_power: f64,
    /// The player who placed it (IGridNode.setPlayerID).
    pub owner: Option<u128>,
}

#[cfg(not(feature = "ae2"))]
impl ExternalNode {
    /// A cable node on `sides` that draws nothing and has no owner.
    pub(crate) fn cable(dense: bool, sides: u8) -> Self {
        Self { dense, sides, idle_power: 0.0, owner: None }
    }
}

/// The bundle's node at `pos` in the host's level (`host.dimension()`) is there this tick (MEConduit.updateEntity:
/// the node made and kept up). Called every server tick of the bundle with the same node while nothing changed (a
/// changed report rebuilds the grid); AE2 lets a node go 40 ticks after its last report.
pub(crate) fn report_external_node(host: &mut dyn ServerHost, pos: [i32; 3], node: ExternalNode) {
    #[cfg(not(feature = "ae2"))]
    let _ = (pos, node);
    mod_api::if_installed!(host, ae2, {
        ::ae2::api::report_external_node(host, pos, node);
    });
}

/// The node at `pos` in the host's level is gone (onAfterRemovedFromBundle / onChunkUnload: node.destroy()).
pub(crate) fn remove_external_node(host: &mut dyn ServerHost, pos: [i32; 3]) {
    #[cfg(not(feature = "ae2"))]
    let _ = pos;
    mod_api::if_installed!(host, ae2, {
        ::ae2::api::remove_external_node(host, pos);
    });
}

/// Whether the AE2 block at `pos` takes a cable on its side `side` (the neighbour's own side facing the bundle):
/// MEConduit.canConnectToExternal (a cable bus side with no part or with a toggle bus, quartz fiber or ME P2P; a
/// device whose node connects on that side). False without AE2.
pub(crate) fn accepts_cable(host: &dyn Host, level: LevelRef, pos: [i32; 3], side: usize) -> bool {
    #[cfg(not(feature = "ae2"))]
    let _ = (level, pos, side);
    #[allow(unused_mut)]
    let mut out = false;
    mod_api::if_installed!(host, ae2, {
        out = ::ae2::api::accepts_cable(host, level, pos, side);
    });
    out
}

/// The channels the bundle's node at `pos` carries: the most over its connections (MEConduit.getChannelsInUse).
/// None while it isn't on a grid, or without AE2.
pub(crate) fn channels_in_use(host: &dyn Host, pos: [i32; 3]) -> Option<u32> {
    #[cfg(not(feature = "ae2"))]
    let _ = pos;
    #[allow(unused_mut)]
    let mut out = None;
    mod_api::if_installed!(host, ae2, {
        out = ::ae2::api::channels_in_use(host, pos);
    });
    out
}
