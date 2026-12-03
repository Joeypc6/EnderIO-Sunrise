//! The Yeta wrench on blocks (ItemYetaWrench.onItemUseFirst, onBlockStartBreak): a right click without sneaking
//! turns a block (Forge's Block.rotateBlock) or, on a painted block that can't turn, its paint (PaintUtil.rotate);
//! a sneaking left click in creative on a conduit bundle (the one IYetaAwareBlock) opens its settings instead of
//! breaking it. The wrench's face IO, dismantling, bank display and conduit clicks stay with the blocks themselves.
//!
//! Ender IO's machines, banks and bundles keep their facing in the tile in 1.12 (their raw state has no `facing`), so
//! rotateBlock never turns them and the click goes on to the block (the IO toggle): they are left to their parts here
//! too, although their 26.3 states carry `facing`.

use crate::util::*;
use mod_api::*;

pub(crate) struct Wrench;

pub(crate) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(crate::conduits::model::WRENCH);
    r.item_part(k, Wrench);
}

#[mod_api::sunrise_part]
impl ItemPart for Wrench {
    fn on_item_use_first(&self, host: HostSide, event: &mut OnItemUseFirstEvent<'_>) -> Option<InteractionResult> {
        let click = event.click;
        match host {
            // The client predicts the same answer (the door doesn't open, the hand swings).
            HostSide::Client(h) => plan(&*h, click).map(|_| InteractionResult::Success),
            HostSide::Server(h) => {
                let (pos, act) = plan(&*h, click)?;
                apply(h, pos, act);
                if let Some(p) = h.player(click.player) {
                    let _ = LivingRef::new(p.entity()).swing(h, click.hand, false);
                }
                Some(InteractionResult::Success)
            }
        }
    }
}

enum Act {
    /// The block's new state.
    State(String),
    /// The painted block's new paint.
    Paint(String),
    /// BlockPaintedPressurePlate.rotateBlock: the plate's own rotation (the tile's), turned about Y.
    PlateRotation(String),
}

fn props_of(text: &str) -> Vec<(String, String)> {
    let Some(i) = text.find('[') else { return Vec::new() };
    text[i + 1..text.len().saturating_sub(1)]
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn state_text(id: &str, props: &[(String, String)]) -> String {
    if props.is_empty() {
        return id.to_owned();
    }
    let inner: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{id}[{}]", inner.join(","))
}

fn defs_of(host: &dyn Host, id: &str) -> Vec<(String, Vec<String>)> {
    let Some(k) = host.block_key(id) else { return Vec::new() };
    host.block_states().definition(k).map(|d| d.iter().map(|p| (p.name.to_owned(), p.values.to_vec())).collect()).unwrap_or_default()
}

/// The blocks whose wrench clicks are their own (BlockEio with the facing in the tile).
fn ours(id: &str) -> bool {
    crate::machine::mach(id).is_some()
        || crate::machine::bottom_of(id).is_some()
        || crate::bank::bank(id).is_some()
        || crate::conduits::model::is_bundle_id(id)
}

/// What the click would do, and where (a door's upper half turns its lower half).
fn plan(host: &dyn Host, click: &BlockClick<'_>) -> Option<(Pos, Act)> {
    let player = host.player(click.player)?;
    if sneaking(host, player) {
        return None;
    }
    let level = here(host)?;
    let mut pos = click.pos;
    let mut text = host.block_state_string(level.block_state(host, pos)?)?;
    if text.split('[').next().is_some_and(|id| id.ends_with("_door")) && props_of(&text).iter().any(|(k, v)| k == "half" && v == "upper") {
        pos = [pos[0], pos[1] - 1, pos[2]];
        text = host.block_state_string(level.block_state(host, pos)?)?;
    }
    let id = text.split('[').next().unwrap_or("").to_owned();
    if ours(&id) {
        return None;
    }
    let painted = crate::paint::is_painted(&id);
    let axis = axis_of(click.hit.face);
    if painted && id.contains("pressure_plate") {
        let nbt = host.block_entity(level, pos).and_then(|e| e.data(host)).unwrap_or_default();
        let now = gs(&nbt, "rotation").unwrap_or_else(|| "north".to_owned());
        return Some((pos, Act::PlateRotation(around(&now, Axis::Y).to_owned())));
    }
    if let Some(props) = rotate_block(&id, &props_of(&text), &defs_of(host, &id), axis) {
        return Some((pos, Act::State(state_text(&id, &props))));
    }
    let held = click.stack;
    if painted && !crate::conduits::facades::hides_facades(held) {
        let nbt = host.block_entity(level, pos).and_then(|e| e.data(host))?;
        let paint = gs(&nbt, "paintSource").filter(|p| !p.is_empty())?;
        let pid = paint.split('[').next().unwrap_or("").to_owned();
        let turned = rotate_paint(&pid, &props_of(&paint), &defs_of(host, &pid));
        return Some((pos, Act::Paint(state_text(&pid, &turned))));
    }
    None
}

fn apply(host: &mut dyn ServerHost, pos: Pos, act: Act) {
    let Some(level) = here(&*host) else { return };
    match act {
        Act::State(text) => {
            if let Some(s) = host.block_state_id(&text) {
                // world.setBlockState(pos, newState): flags 3.
                let _ = level.set_block(host, pos, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            }
        }
        Act::Paint(p) => set_be(host, level, pos, "paintSource", &p),
        Act::PlateRotation(r) => set_be(host, level, pos, "rotation", &r),
    }
}

fn set_be(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, key: &str, value: &str) {
    let Some(e) = host.block_entity(level, pos) else { return };
    let mut c = Compound::new();
    ss(&mut c, key, value);
    let _ = e.merge_keep(host, c);
    sync_in(host, level, pos);
}

// ---- Rotation (pure)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    X,
    Y,
    Z,
}

fn axis_of(normal: [i32; 3]) -> Axis {
    if normal[0] != 0 {
        Axis::X
    } else if normal[2] != 0 {
        Axis::Z
    } else {
        Axis::Y
    }
}

const DIRS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// EnumFacing.rotateAround(axis): rotateX / rotateY / rotateZ, a facing along the axis unchanged.
fn around(f: &str, axis: Axis) -> &'static str {
    let cycle: [&str; 4] = match axis {
        Axis::Y => ["north", "east", "south", "west"],
        Axis::X => ["north", "down", "south", "up"],
        Axis::Z => ["east", "down", "west", "up"],
    };
    match cycle.iter().position(|d| *d == f) {
        Some(i) => cycle[(i + 1) % 4],
        None => DIRS.iter().copied().find(|d| *d == f).unwrap_or("north"),
    }
}

fn cycle(values: &[String], now: &str) -> String {
    let i = values.iter().position(|v| v == now).map_or(0, |i| (i + 1) % values.len().max(1));
    values.get(i).cloned().unwrap_or_else(|| now.to_owned())
}

/// Forge's Block.rotateBlock: a `facing` property of directions turns; four horizontal ones clockwise (rotateY),
/// others about the clicked face's axis, or to the next value when that facing isn't allowed. Beds and piston heads
/// never turn (the Forge check), nor an extended piston (BlockPistonBase.rotateBlock). 26.3's double chest half turns
/// alone (1.12 had no `type`): it becomes a single chest, as its partner does on the shape update.
fn rotate_block(id: &str, props: &[(String, String)], defs: &[(String, Vec<String>)], axis: Axis) -> Option<Vec<(String, String)>> {
    if id.ends_with("_bed") || matches!(id, "minecraft:piston_head" | "minecraft:moving_piston") {
        return None;
    }
    if matches!(id, "minecraft:piston" | "minecraft:sticky_piston") && props.iter().any(|(k, v)| k == "extended" && v == "true") {
        return None;
    }
    let (_, values) = defs.iter().find(|(k, v)| k == "facing" && !v.is_empty() && v.iter().all(|x| DIRS.contains(&x.as_str())))?;
    let now = props.iter().find(|(k, _)| k == "facing").map(|(_, v)| v.clone())?;
    let horizontal = values.len() == 4 && !values.iter().any(|v| v == "up" || v == "down");
    let next = if horizontal {
        around(&now, Axis::Y).to_owned()
    } else {
        let r = around(&now, axis);
        if values.iter().any(|v| v == r) { r.to_owned() } else { cycle(values, &now) }
    };
    let mut out: Vec<(String, String)> = props.to_vec();
    for (k, v) in out.iter_mut() {
        if k == "facing" {
            *v = next.clone();
        }
        if k == "type" && matches!(id, "minecraft:chest" | "minecraft:trapped_chest") {
            *v = "single".to_owned();
        }
    }
    Some(out)
}

/// PaintUtil.rotate: the paint's first direction property (1.12 sorts properties by name) to its next value, else a
/// slab's half (26.3's `type`: bottom and top swap, a double slab stays), else a log's axis; else unchanged.
fn rotate_paint(id: &str, props: &[(String, String)], defs: &[(String, Vec<String>)]) -> Vec<(String, String)> {
    let mut sorted: Vec<&(String, Vec<String>)> = defs.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let set = |k: &str, v: String| -> Vec<(String, String)> {
        props.iter().map(|(pk, pv)| if pk == k { (pk.clone(), v.clone()) } else { (pk.clone(), pv.clone()) }).collect()
    };
    let now = |k: &str| props.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.clone());
    for (k, values) in &sorted {
        if !values.is_empty() && values.iter().all(|x| DIRS.contains(&x.as_str())) {
            if let Some(n) = now(k) {
                return set(k, cycle(values, &n));
            }
        }
    }
    if id.ends_with("_slab") {
        match now("type").as_deref() {
            Some("bottom") => return set("type", "top".into()),
            Some("top") => return set("type", "bottom".into()),
            _ => {}
        }
    }
    let log = ["_log", "_wood", "_stem", "_hyphae"].iter().any(|s| id.ends_with(s));
    if log && let (Some((_, values)), Some(n)) = (defs.iter().find(|(k, _)| k == "axis"), now("axis")) {
        return set("axis", cycle(values, &n));
    }
    props.to_vec()
}

// ---- The creative break (onBlockStartBreak)

/// `break_block`: a sneaking creative player with the wrench in the main hand doesn't break a conduit bundle; its
/// settings open (BlockConduitBundle.onBlockClicked, ConduitUtil.openConduitGui). With several connected faces Java
/// offers a face picker (GuiExternalConnectionSelector), not ported: the first face opens.
pub(crate) fn creative_break(host: &mut dyn ServerHost, pos: Pos) -> Flow {
    let Some(player) = host.players().acting_player().and_then(|p| p.entity().uuid(host)) else { return Flow::Continue };
    let Some(mut sv) = crate::conduits::Sv::here(host) else { return Flow::Continue };
    if !sv.is_bundle(pos) || !sv.creative(player) || !sv.sneaking(player) {
        return Flow::Continue;
    }
    if !sv.held(player).is_some_and(|h| sid(&h) == crate::conduits::model::WRENCH) {
        return Flow::Continue;
    }
    let b = sv.bundle_at(pos).unwrap_or_default();
    if let Some(d) = (0..6).find(|d| b.iter().any(|c| c.has_ext(*d))) {
        crate::conduits::screen::open_face(&mut sv, pos, player, d);
    }
    Flow::Cancel
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }
    fn d(v: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        v.iter().map(|(a, b)| ((*a).to_owned(), b.iter().map(|x| (*x).to_owned()).collect())).collect()
    }
    const HORIZ: &[&str] = &["north", "south", "west", "east"];
    const ALL: &[&str] = &["north", "east", "south", "west", "up", "down"];

    #[test]
    fn turns_blocks() {
        let furnace = d(&[("facing", HORIZ), ("lit", &["false", "true"])]);
        let r = rotate_block("minecraft:furnace", &p(&[("facing", "north"), ("lit", "false")]), &furnace, Axis::X).unwrap();
        assert_eq!(r, p(&[("facing", "east"), ("lit", "false")]));
        let r = rotate_block("minecraft:furnace", &p(&[("facing", "west"), ("lit", "true")]), &furnace, Axis::Y).unwrap();
        assert_eq!(r[0].1, "north");
        // Six facings turn about the clicked face's axis.
        let dispenser = d(&[("facing", ALL), ("triggered", &["false", "true"])]);
        let r = rotate_block("minecraft:dispenser", &p(&[("facing", "north"), ("triggered", "false")]), &dispenser, Axis::X).unwrap();
        assert_eq!(r[0].1, "down");
        let r = rotate_block("minecraft:dispenser", &p(&[("facing", "east"), ("triggered", "false")]), &dispenser, Axis::X).unwrap();
        assert_eq!(r[0].1, "east");
        let r = rotate_block("minecraft:dispenser", &p(&[("facing", "up"), ("triggered", "false")]), &dispenser, Axis::Z).unwrap();
        assert_eq!(r[0].1, "east");
        // A hopper can't face up: the next value instead.
        let hopper = d(&[("enabled", &["true", "false"]), ("facing", &["down", "north", "south", "west", "east"])]);
        let r = rotate_block("minecraft:hopper", &p(&[("enabled", "true"), ("facing", "south")]), &hopper, Axis::X).unwrap();
        assert_eq!(r[1].1, "west");
        // Not turned: beds, extended pistons, blocks without a facing.
        assert!(rotate_block("minecraft:red_bed", &p(&[("facing", "north")]), &d(&[("facing", HORIZ)]), Axis::Y).is_none());
        assert!(rotate_block("minecraft:piston", &p(&[("extended", "true"), ("facing", "up")]), &d(&[("extended", &["true", "false"]), ("facing", ALL)]), Axis::Y).is_none());
        assert!(rotate_block("minecraft:stone", &[], &[], Axis::Y).is_none());
        // A double chest half becomes single.
        let chest = d(&[("facing", HORIZ), ("type", &["single", "left", "right"]), ("waterlogged", &["true", "false"])]);
        let r = rotate_block("minecraft:chest", &p(&[("facing", "north"), ("type", "left"), ("waterlogged", "false")]), &chest, Axis::Y).unwrap();
        assert_eq!(r, p(&[("facing", "east"), ("type", "single"), ("waterlogged", "false")]));
    }

    #[test]
    fn turns_paint() {
        let log = d(&[("axis", &["x", "y", "z"])]);
        assert_eq!(rotate_paint("minecraft:oak_log", &p(&[("axis", "y")]), &log), p(&[("axis", "z")]));
        assert_eq!(rotate_paint("minecraft:quartz_pillar", &p(&[("axis", "y")]), &log), p(&[("axis", "y")]));
        let slab = d(&[("type", &["top", "bottom", "double"]), ("waterlogged", &["true", "false"])]);
        assert_eq!(rotate_paint("minecraft:oak_slab", &p(&[("type", "bottom"), ("waterlogged", "false")]), &slab)[0].1, "top");
        assert_eq!(rotate_paint("minecraft:oak_slab", &p(&[("type", "double"), ("waterlogged", "false")]), &slab)[0].1, "double");
        let furnace = d(&[("facing", HORIZ), ("lit", &["false", "true"])]);
        assert_eq!(rotate_paint("minecraft:furnace", &p(&[("facing", "east"), ("lit", "false")]), &furnace)[0].1, "north");
        assert_eq!(rotate_paint("minecraft:stone", &[], &[]), Vec::<(String, String)>::new());
    }

    #[test]
    fn state_text_round_trip() {
        let t = "minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]";
        assert_eq!(state_text("minecraft:oak_stairs", &props_of(t)), t);
        assert_eq!(state_text("minecraft:stone", &props_of("minecraft:stone")), "minecraft:stone");
        assert_eq!(around("north", Axis::Y), "east");
        assert_eq!(around("up", Axis::Y), "up");
    }
}
