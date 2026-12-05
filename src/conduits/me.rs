//! The ME conduit (Ender IO's conduit.me module: MEConduit, MEConduitGrid, MEMixin, ItemMEConduit, MESettings), normal
//! and dense. It joins only other ME conduits (normal and dense alike); externally it joins AE2's cables, parts and
//! devices whose facing side takes a cable, never a neighbouring bundle. Its connection modes are IN_OUT and DISABLED
//! only. Each bundle with one is one AE2 grid node (CABLE, 8 channels, or DENSE_CABLE, 32), reported every tick through
//! `me_ae2` with the sides it connects on. The items exist only with AE2 installed (ItemMEConduit.create): without it
//! they are left out of the creative tab (and so JEI's list) and their recipes don't load.

use super::DPos;
use super::Sv;
use super::me_ae2::{self, ExternalNode};
use super::model::*;
use crate::util::*;
use mod_api::*;
use std::collections::HashSet;
use std::sync::Mutex;

pub(crate) const ME_CONDUIT: &str = "enderio:me_conduit";
pub(crate) const DENSE_ME_CONDUIT: &str = "enderio:dense_me_conduit";

/// Either ME conduit item.
pub(crate) fn is_me_item(id: &str) -> bool {
    id == ME_CONDUIT || id == DENSE_ME_CONDUIT
}

/// MEUtil.isMEEnabled: AE2 (`ae2` in its `sunrise-mod.toml`) is installed.
pub(crate) fn ae2_installed(host: &dyn Host) -> bool {
    mod_api::prelude::LevelsHost::is_loaded(host, "ae2")
}

/// MEConduit.getNextConnectionMode (and getPreviousConnectionMode): IN_OUT and DISABLED in turn.
pub(crate) fn next_mode(m: u8) -> u8 {
    if m == IN_OUT { DISABLED } else { IN_OUT }
}

/// isDense: item meta 1.
pub(crate) fn dense(c: &Conduit) -> bool {
    c.def.tier == 1
}

/// The channels a node carries (GridFlags.DENSE_CAPACITY: 32, else 8).
pub(crate) fn channel_capacity(dense: bool) -> u32 {
    if dense { 32 } else { 8 }
}

/// MEConduit.getConnections (MEConduitGrid.getConnectableSides): the conduit connections and the external ones not
/// DISABLED, a bit per side in Direction's order.
pub(crate) fn sides(c: &Conduit) -> u8 {
    (0..6).filter(|d| c.has_ext(*d) && c.mode(*d) != DISABLED).fold(c.conns & 0x3F, |m, d| m | (1 << d))
}

/// The placing player (ItemMEConduit.createConduit: setPlayerID), kept as a UUID's four ints under `owner`.
pub(crate) fn set_owner(c: &mut Conduit, player: u128) {
    sia(&mut c.nbt, "owner", uuid_ints(player).to_vec());
}

pub(crate) fn owner(c: &Conduit) -> Option<u128> {
    let a = gia(&c.nbt, "owner");
    (a.len() == 4).then(|| ints_uuid([a[0], a[1], a[2], a[3]]))
}

fn uuid_ints(u: u128) -> [i32; 4] {
    std::array::from_fn(|i| (u >> (96 - 32 * i)) as u32 as i32)
}

fn ints_uuid(a: [i32; 4]) -> u128 {
    a.iter().fold(0u128, |u, x| (u << 32) | u128::from(*x as u32))
}

/// canConnectToExternal: never another bundle; an AE2 block whose side facing the bundle takes a cable.
pub(crate) fn external(sv: &mut Sv<'_>, pos: Pos, d: usize) -> bool {
    let n = step(pos, d);
    !sv.is_bundle(n) && me_ae2::accepts_cable(&*sv.host, sv.level, n, opposite(d))
}

/// The bundles whose node was reported, until they are gone.
static REPORTED: Mutex<Option<HashSet<DPos>>> = Mutex::new(None);

fn reported<T>(f: impl FnOnce(&mut HashSet<DPos>) -> T) -> T {
    let mut g = REPORTED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashSet::new))
}

/// MEConduit.updateEntity / connectionsChanged: the bundle's node, with the sides it connects on now.
pub(crate) fn tick(sv: &mut Sv<'_>, pos: Pos, c: &Conduit) {
    let node = ExternalNode { owner: owner(c), ..ExternalNode::cable(dense(c), sides(c)) };
    me_ae2::report_external_node(sv.host, pos, node);
    let k = sv.dp(pos);
    reported(|r| r.insert(k));
}

/// onAfterRemovedFromBundle: the node goes at once.
pub(crate) fn removed(sv: &mut Sv<'_>, pos: Pos) {
    me_ae2::remove_external_node(sv.host, pos);
    let k = sv.dp(pos);
    reported(|r| r.remove(&k));
}

/// `level_tick_post`: a bundle broken, swapped or unloaded with its ME conduit (onChunkUnload, the block gone) takes
/// its node away.
pub(crate) fn level_tick(sv: &mut Sv<'_>) {
    let dim = sv.dim.clone();
    let mine: Vec<Pos> = reported(|r| r.iter().filter(|(d, _)| *d == dim).map(|(_, p)| *p).collect());
    for p in mine {
        let kept = sv.loaded(p) && sv.bundle_at(p).is_some_and(|b| find(&b, Base::Me).is_some());
        if !kept {
            removed(sv, p);
        }
    }
}

/// The channels in use against the conduit's capacity, while its node is on a grid (getChannelsInUse).
pub(crate) fn channels_line(host: &dyn Host, pos: Pos, c: &Conduit) -> Option<String> {
    let used = me_ae2::channels_in_use(host, pos)?;
    Some(format!("{used} / {}", channel_capacity(dense(c))))
}

/// The conduits creative tab: the ME conduits after the data conduit, only with AE2 installed (JEI lists what the
/// creative tabs show, so they leave its list too).
pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "enderio:conduits" || !ae2_installed(host) {
        return;
    }
    ensure_ids(host);
    let mut after = new_stack("enderio:data_conduit", 1);
    for id in [ME_CONDUIT, DENSE_ME_CONDUIT] {
        let Some(s) = new_stack(id, 1) else { continue };
        let place = after.take().map_or(CreativeTabPlacement::Last, CreativeTabPlacement::After);
        let _ = event.output.insert(place, s.clone(), CreativeTabVisibility::Both);
        after = Some(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conduit(item: &str) -> Conduit {
        Conduit::new(def_of(item).unwrap())
    }

    #[test]
    fn mode_toggles_between_in_out_and_disabled() {
        assert_eq!(next_mode(IN_OUT), DISABLED);
        assert_eq!(next_mode(DISABLED), IN_OUT);
        // Any other mode (an old save, a pasted setting) comes back to IN_OUT.
        assert_eq!(next_mode(INPUT), IN_OUT);
        assert_eq!(next_mode(OUTPUT), IN_OUT);
        assert_eq!(next_mode(NOT_SET), IN_OUT);
        assert_eq!(default_mode(Base::Me), IN_OUT);
    }

    #[test]
    fn sides_are_conduit_and_enabled_external_connections() {
        let mut c = conduit(ME_CONDUIT);
        assert_eq!(sides(&c), 0);
        c.conns = 0b00_0011; // down, up: other ME conduits
        c.ext = 0b11_0000; // west, east: AE2 blocks
        assert_eq!(sides(&c), 0b11_0011);
        c.set_mode(4, DISABLED);
        assert_eq!(sides(&c), 0b10_0011);
        // DISABLED toward a conduit connection doesn't hide it (getConnections adds every conduit connection).
        c.set_mode(0, DISABLED);
        assert_eq!(sides(&c), 0b10_0011);
        c.set_mode(4, IN_OUT);
        assert_eq!(sides(&c), 0b11_0011);
    }

    #[test]
    fn channel_capacity_by_tier() {
        assert!(!dense(&conduit(ME_CONDUIT)));
        assert!(dense(&conduit(DENSE_ME_CONDUIT)));
        assert_eq!(channel_capacity(false), 8);
        assert_eq!(channel_capacity(true), 32);
    }

    #[test]
    fn owner_round_trips() {
        let mut c = conduit(ME_CONDUIT);
        assert_eq!(owner(&c), None);
        let u = 0x0123_4567_89ab_cdef_fedc_ba98_7654_3210u128;
        set_owner(&mut c, u);
        assert_eq!(owner(&c), Some(u));
    }

    #[test]
    fn offsets_and_display_modes() {
        // EAST_UP with every conduit on the core, SOUTH_UP on an east-west arm, NORTH_EAST up-down, EAST_UP north-south.
        let me = conduit(ME_CONDUIT);
        let other = conduit("enderio:item_conduit");
        let b = vec![other, me];
        let w = width();
        assert_eq!(offset(&b, Base::Me, None), [w, w, 0.0]);
        let mut both = b.clone();
        for c in both.iter_mut() {
            c.conns = 0b11_1111;
        }
        assert_eq!(offset(&both, Base::Me, Some(5)), [0.0, w, w]);
        assert_eq!(offset(&both, Base::Me, Some(1)), [w, 0.0, -w]);
        assert_eq!(offset(&both, Base::Me, Some(2)), [w, w, 0.0]);
        assert!(modes(true).contains(&Mode::Type(Base::Me)));
        assert!(!modes(false).contains(&Mode::Type(Base::Me)));
        assert_eq!(modes(false).len(), MODES.len() - 1);
    }
}
