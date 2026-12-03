//! The dialing device (TileDialingDevice, BlockDialingDevice, ContainerDialingDevice): a list of targets read from
//! location printouts, and a screen that sets one on the telepad in front of it and starts the teleport.
//!
//! Its block state is DialerFacing as two properties: `face` (getSide, the face it sits on) and `facing`
//! (getInputSide, where it looks for its telepad: an 8x8x8 box in front, getBounds).

use super::target::{self, Target};
use super::*;
use crate::util::*;

pub(crate) fn targets(n: &Compound) -> Vec<Target> {
    glist(n, "targets").iter().filter_map(|t| if let Tag::Compound(c) = t { Target::read(c) } else { None }).collect()
}

fn set_targets(n: &mut Compound, t: &[Target]) {
    n.insert(js("targets"), Tag::List(t.iter().map(|t| Tag::Compound(t.to_nbt())).collect::<Vec<_>>().into()));
}

/// findTelepad: the first telepad block in the box in front, as its master (None when it isn't formed).
pub(crate) fn find_telepad(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Pos> {
    let facing = state_prop(host, level, pos, "facing").unwrap_or_else(|| "north".to_owned());
    let (a, b) = target::dialer_bounds(pos, &facing);
    for x in a[0]..=b[0] {
        for y in a[1]..=b[1] {
            for z in a[2]..=b[2] {
                let p = [x, y, z];
                if block_at(host, level, p) == TELEPAD {
                    return telepad::master(host, level, p);
                }
            }
        }
    }
    None
}

/// BlockItemDialingDevice.placeBlockAt: the face it sits on and the side it reads, from the click.
pub(crate) fn state_for_placement(level: &dyn LevelHost, event: &StateForPlacementEvent<'_>) -> Option<BlockState> {
    let c = event.context;
    let clicked = target::dir(&format!("{:?}", c.face).to_lowercase());
    let rel = [c.hit[0] - f64::from(c.hit_pos.x), c.hit[1] - f64::from(c.hit_pos.y), c.hit[2] - f64::from(c.hit_pos.z)];
    // Util.getFacingFromEntity: the horizontal heading (yaw 0 is south).
    let looking = match c.source {
        PlacementSource::Player { yaw, .. } => {
            let y = yaw.rem_euclid(360.0);
            if !(45.0..315.0).contains(&y) {
                "south"
            } else if y < 135.0 {
                "west"
            } else if y < 225.0 {
                "north"
            } else {
                "east"
            }
        }
        _ => "north",
    };
    let (side, input) = target::dialer_placement(clicked, rel, looking);
    let s = level.state_with_property(event.state, "face", side)?;
    level.state_with_property(s, "facing", input)
}

/// processTasks: the device's upkeep, and a printout in the input adds its target (once) and moves to the output.
pub(crate) fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = dim_of(level);
    if e.items.len() < 2 {
        e.items.resize(2, None);
    }
    if e.data.len() < screens::DATA_SLOTS {
        e.data.resize(screens::DATA_SLOTS, 0);
    }
    let mut energy = gi(&e.nbt, "energy", 0).max(0);
    // getEnergy().useEnergy(): the device's use each tick.
    energy = (energy - DIALER_USE).max(0);
    if e.items[1].is_none()
        && e.items[0].is_some()
        && energy >= DIALER_USE_PAPER
    {
        energy -= DIALER_USE_PAPER;
        if let Some(t) = e.items[0].as_ref().and_then(Target::of_stack) {
            let mut list = targets(&e.nbt);
            if !list.contains(&t) {
                list.push(t);
                set_targets(&mut e.nbt, &list);
                queue_sync(&dim, pos);
            }
        }
        e.items[1] = e.items[0].take();
    }
    si(&mut e.nbt, "energy", energy);
    crate::machine::put2(&mut e.data, screens::D_ENERGY, energy);
    // The telepad's state, as GuiDialingDevice reads it from its telepad.
    let tp = find_telepad(&*host, level, pos);
    let tn = tp.and_then(|p| data_of(&*host, level, p)).map(|(_, n)| n);
    let active = tp.is_some_and(|p| st(|s| s.queues.get(&(dim.clone(), p)).is_some_and(|q| !q.is_empty())));
    e.data[screens::D_TELEPAD] = i32::from(tp.is_some());
    e.data[screens::D_TP_POWERED] = i32::from(tn.as_ref().is_some_and(|n| gi(n, "energy", 0) > 0));
    let required = tn.as_ref().map_or(0, |n| gi(n, "requiredPower", 0));
    let used = tn.as_ref().map_or(0, |n| gi(n, "powerUsed", 0));
    e.data[screens::D_PROGRESS] = if active && required > 0 { ((used as f64 / required as f64) * 1000.0).clamp(0.0, 1000.0) as i32 } else { 0 };
    e.data[screens::D_BLOCKED] = i32::from(tn.as_ref().is_some_and(|n| gb(n, "wasBlocked")));
    e.data[screens::D_ACTIVE] = i32::from(active);
}

pub(crate) const B_TELEPORT: i32 = 1000;
pub(crate) const B_DELETE: i32 = 2000;

/// The dialer's buttons: Teleport! with the selected target (ContainerDialingDevice.doTeleport) and the list's delete
/// cross (PacketTargetList remove). The telepad is the one in front of the dialer, and one the player may use.
pub(crate) fn button(host: &mut dyn ServerHost, player: u128, dim: &str, pos: Pos, e: &mut Fields, id: i32) {
    let Some(level) = host.level(dim) else { return };
    let mut list = targets(&e.nbt);
    if (B_DELETE..B_DELETE + 1000).contains(&id) {
        let i = (id - B_DELETE) as usize;
        if i < list.len() {
            list.remove(i);
            set_targets(&mut e.nbt, &list);
            queue_sync(dim, pos);
        }
        return;
    }
    if !(B_TELEPORT..B_TELEPORT + 1000).contains(&id) {
        return;
    }
    let Some(t) = list.get((id - B_TELEPORT) as usize).cloned() else { return };
    let Some(tp) = find_telepad(&*host, level, pos) else { return };
    let Some((_, tn)) = data_of(&*host, level, tp) else { return };
    if !access::can_access(&tn, player) {
        return;
    }
    let mut c = Compound::new();
    sc(&mut c, "target", t.to_nbt());
    let _ = write(host, level, tp, c);
    let energy = gi(&e.nbt, "energy", 0);
    if energy >= DIALER_USE_TELEPORT {
        telepad::teleport_all(host, level, dim, tp);
        si(&mut e.nbt, "energy", energy - DIALER_USE_TELEPORT);
    }
}
