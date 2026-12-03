//! Ender IO's lights (machines/machine/light: BlockElectricLight, TileElectricLight, BlockLightNode, TileLightNode,
//! LightType). Java has one block with a `type` property; this port has the six types as blocks (`light`,
//! `light_inverted`, `electric_light`, `electric_light_inverted`, `wireless_light`, `wireless_light_inverted`), each
//! with `face` (the side it hangs on) and `powered` (Java's `active`). A lit one gives light 15 (`state_light`).
//!
//! - A light is on while `redstone ^ inverted` and, for the electric and wireless ones, while it holds energy (1 per
//!   tick on; 100 stored; 80 taken per call, LEGACY_ENERGY_INTAKE). The wireless ones top up from the wireless chargers
//!   in reach (`wireless.rs`) to half their store, 10 a tick.
//! - A powered light also lights the air round it: it places up to 17 `light_node` blocks (invisible, light 15 while any
//!   parent light is on) and removes them when it goes (TileElectricLight.updateLightNodes).
//! - Blocks and nodes tell each other of changes through a set of positions to re-plan; nodes check their parents on a
//!   few ticks' beat instead of Java's random tick.

use crate::machine::Fields;
use crate::util::*;
use mod_api::*;
use std::collections::{BTreeSet, HashSet};
use std::sync::Mutex;

pub(crate) const NODE: &str = "enderio:light_node";
pub(crate) const STORE: i32 = 100;
/// CapacitorKey.LEGACY_ENERGY_INTAKE at its base value.
pub(crate) const INTAKE: i32 = 80;
const WIRELESS_STEP: i32 = 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct LightType {
    pub inverted: bool,
    /// requiresPower: it uses energy and places light nodes.
    pub powered: bool,
    pub wireless: bool,
}

/// LightType.ELECTRIC, ELECTRIC_INV, BASIC, BASIC_INV, WIRELESS, WIRELESS_INV by block id.
pub(crate) const LIGHTS: [(&str, LightType); 6] = [
    ("enderio:light", LightType { inverted: false, powered: false, wireless: false }),
    ("enderio:light_inverted", LightType { inverted: true, powered: false, wireless: false }),
    ("enderio:electric_light", LightType { inverted: false, powered: true, wireless: false }),
    ("enderio:electric_light_inverted", LightType { inverted: true, powered: true, wireless: false }),
    ("enderio:wireless_light", LightType { inverted: false, powered: true, wireless: true }),
    ("enderio:wireless_light_inverted", LightType { inverted: true, powered: true, wireless: true }),
];

pub(crate) fn light_info(id: &str) -> Option<LightType> {
    LIGHTS.iter().find(|(n, _)| *n == id).map(|(_, t)| *t)
}

pub(crate) struct Light;
pub(crate) struct LightNode;

// ---- Registration

pub(crate) fn register(r: &mut dyn Registrar) {
    let ids: Vec<&str> = LIGHTS.iter().map(|(n, _)| *n).collect();
    let ty = r.block_entity_type("light").blocks(&ids).build();
    r.block_entity_part(&ty, Light).expect("enderio:light is a native block entity type");
    r.block_entity_capability_before_game(&ENERGY, &ty, |level, at, state, _, offer| {
        // canConnectEnergy: only the powered types.
        if level.state_block(state).and_then(light_info).is_some_and(|t| t.powered) {
            offer.offer(|| Box::new(LightEnergy(at)));
        }
    });
    // (block_entity_part attaches the Part to the type's blocks too; a second block_part is refused at load.)
    let nodes = r.block_entity_type("light_node").blocks(&[NODE]).build();
    r.block_entity_part(&nodes, LightNode).expect("enderio:light_node is a native block entity type");
}

// ---- Shared state: what to re-plan

#[derive(Default)]
struct State {
    /// Lights seen by a tick since they were placed or loaded (Java's `init` starts true).
    seen: HashSet<(String, Pos)>,
    /// Lights to re-plan (`init = true`).
    dirty: HashSet<(String, Pos)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

fn mark(dim: &str, pos: Pos) {
    st(|s| s.dirty.insert((dim.to_owned(), pos)));
}

/// Whether the light at `pos` has to plan its nodes this tick (new, or told of a change); it is seen from now on.
fn take_init(dim: &str, pos: Pos) -> bool {
    let key = (dim.to_owned(), pos);
    st(|s| {
        let first = s.seen.insert(key.clone());
        let was = s.dirty.remove(&key);
        first || was
    })
}

// ---- The node plan (TileElectricLight.updateLightNodes)

/// The offsets from a light on `face` (the side it hangs on, a face index) where light nodes go: round it, two away
/// where that is air, else one away where that is air; never in front or behind along the face's axis except straight
/// behind. `air` is Level.isAirBlock and `transparent` getBlockLightOpacity == 0, both of an offset from the light.
pub(crate) fn plan_nodes(face: usize, air: &dyn Fn(Pos) -> bool, transparent: &dyn Fn(Pos) -> bool) -> Vec<Pos> {
    let back = opposite(face);
    let dir = |i: usize| step([0, 0, 0], i);
    let plus = |a: Pos, b: Pos| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    let neg = |a: Pos| [-a[0], -a[1], -a[2]];
    let mut out: BTreeSet<Pos> = BTreeSet::new();
    let add = |offset: Pos, out: &mut BTreeSet<Pos>| {
        let is_air = air(offset);
        let is_transparent = transparent(offset);
        if is_air || is_transparent {
            let far = [offset[0] * 2, offset[1] * 2, offset[2] * 2];
            if air(far) {
                out.insert(far);
            } else if is_air {
                out.insert(offset);
            }
        }
    };
    for d in 0..6 {
        if d != face && d != back {
            let off = dir(d);
            add(off, &mut out);
            add(plus(off, dir(back)), &mut out);
        }
    }
    add(dir(back), &mut out);
    // The two axes across the face's.
    let (d0, d1) = match face {
        4 | 5 => (dir(1), dir(3)),
        0 | 1 => (dir(5), dir(3)),
        _ => (dir(1), dir(5)),
    };
    for trans in [[0, 0, 0], dir(back)] {
        for off in [plus(d0, d1), plus(d0, neg(d1)), plus(neg(d0), d1), plus(neg(d0), neg(d1))] {
            add(plus(off, trans), &mut out);
        }
    }
    out.into_iter().collect()
}

// ---- Parents and nodes

fn pos_list(nbt: &Compound, key: &str) -> Vec<Pos> {
    gia(nbt, key).chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

fn set_pos_list(nbt: &mut Compound, key: &str, list: &[Pos]) {
    if list.is_empty() {
        rm(nbt, key);
    } else {
        sia(nbt, key, list.iter().flatten().copied().collect());
    }
}

fn is_node(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> bool {
    level.block(host, pos).is_some_and(|b| b.id(host) == Some(NODE))
}

/// TileLightNode.addParent.
fn node_add_parent(host: &mut dyn ServerHost, level: LevelRef, node: Pos, parent: Pos) -> bool {
    let Some(entity) = host.block_entity(level, node) else { return false };
    let mut nbt = entity.data(&*host).unwrap_or_default();
    let mut parents = pos_list(&nbt, "parents");
    if !parents.contains(&parent) {
        parents.push(parent);
        set_pos_list(&mut nbt, "parents", &parents);
        let mut c = Compound::new();
        sia(&mut c, "parents", parents.iter().flatten().copied().collect());
        let _ = entity.merge_keep(host, c);
    }
    true
}

/// TileLightNode.removeParent, then checkSelf.
fn node_remove_parent(host: &mut dyn ServerHost, level: LevelRef, node: Pos, parent: Pos) {
    let Some(entity) = host.block_entity(level, node) else { return };
    let nbt = entity.data(&*host).unwrap_or_default();
    let mut parents = pos_list(&nbt, "parents");
    parents.retain(|p| *p != parent);
    let mut c = Compound::new();
    sia(&mut c, "parents", parents.iter().flatten().copied().collect());
    let _ = entity.merge_keep(host, c);
    if parents.is_empty() {
        remove_node(host, level, node);
    }
}

fn remove_node(host: &mut dyn ServerHost, level: LevelRef, node: Pos) {
    if is_node(&*host, level, node)
        && let Some(air) = host.block_state_id("minecraft:air")
    {
        let _ = level.set_block(host, node, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
}

/// A powered light block (the only parents a node keeps: TileLightNode.checkSelf).
fn is_light_block(host: &dyn ServerHost, level: LevelRef, pos: Pos) -> Option<bool> {
    let id = level.block(host, pos)?.id(host)?.to_owned();
    Some(light_info(&id).is_some_and(|t| t.powered))
}

/// The state string with one property's value replaced.
fn with_prop(text: &str, key: &str, value: &str) -> String {
    let Some((block, props)) = text.split_once('[') else { return text.to_owned() };
    let props: Vec<String> = props
        .trim_end_matches(']')
        .split(',')
        .map(|kv| match kv.split_once('=') {
            Some((k, _)) if k == key => format!("{k}={value}"),
            _ => kv.to_owned(),
        })
        .collect();
    format!("{block}[{}]", props.join(","))
}

/// TileLightNode.calculateLight: on while any parent light is on. `known` gives one parent's value (it was just set and
/// its state is not read back).
fn node_calculate(host: &mut dyn ServerHost, level: LevelRef, node: Pos, known: Option<(Pos, bool)>) {
    let Some(entity) = host.block_entity(level, node) else { return };
    let parents = pos_list(&entity.data(&*host).unwrap_or_default(), "parents");
    let lit = parents.iter().any(|p| {
        if let Some((kp, v)) = known
            && kp == *p
        {
            return v;
        }
        level.block_state(&*host, *p).and_then(|s| host.block_state_string(s)).is_some_and(|t| light_info(crate::redstone::block_of(&t)).is_some() && crate::redstone::prop(&t, "powered") == Some("true"))
    });
    let Some(text) = level.block_state(&*host, node).and_then(|s| host.block_state_string(s)) else { return };
    if crate::redstone::block_of(&text) != NODE {
        return;
    }
    if crate::redstone::prop(&text, "active") == Some(if lit { "true" } else { "false" }) {
        return;
    }
    if let Some(next) = host.block_state_id(&with_prop(&text, "active", if lit { "true" } else { "false" })) {
        let _ = level.set_block(host, node, next, BlockUpdateFlags::CLIENTS);
    }
}

/// TileLightNode.checkSelf: parents that are not lights any more go; with none left the node goes.
fn node_check(host: &mut dyn ServerHost, pos: Pos, f: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let parents = pos_list(&f.nbt, "parents");
    let keep: Vec<Pos> = parents.iter().copied().filter(|p| is_light_block(&*host, level, *p).unwrap_or(true)).collect();
    if keep.len() != parents.len() {
        set_pos_list(&mut f.nbt, "parents", &keep);
    }
    if keep.is_empty() {
        remove_node(host, level, pos);
    }
}

// ---- The light block entity

/// updateLightNodes: place the nodes the plan asks for, release the ones it no longer does.
fn update_nodes(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, face: usize, f: &mut Fields) {
    let before: Vec<Pos> = pos_list(&f.nbt, "nodes");
    let is_air = |o: Pos| {
        let p = [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]];
        level.block_state(&*host, p).and_then(|s| host.block_states().is_air(s)).unwrap_or(false)
    };
    let is_transparent = |o: Pos| {
        let p = [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]];
        // getBlockLightOpacity == 0: the block lets all light through (air, glass, torches...).
        level.block_state(&*host, p).and_then(|s| host.block_states().propagates_skylight_down(s)).unwrap_or(false)
    };
    let after: Vec<Pos> = plan_nodes(face, &is_air, &is_transparent).into_iter().map(|o| [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]]).collect();
    // A node a block took the place of is not one any more (Java kept it listed until the plan changed).
    let present: Vec<Pos> = before.iter().copied().filter(|p| is_node(&*host, level, *p)).collect();
    let mut same = present.clone();
    same.sort_unstable();
    let mut want = after.clone();
    want.sort_unstable();
    if same == want && present.len() == before.len() {
        return;
    }
    let mut kept = Vec::new();
    let node_state = host.block_state_id("enderio:light_node[active=false]");
    for entry in &after {
        if present.contains(entry) {
            node_add_parent(host, level, *entry, pos);
            kept.push(*entry);
        } else if let Some(s) = node_state {
            let _ = level.set_block(host, *entry, s, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            if node_add_parent(host, level, *entry, pos) {
                kept.push(*entry);
            }
        }
    }
    for old in &before {
        if !after.contains(old) {
            node_remove_parent(host, level, *old, pos);
        }
    }
    set_pos_list(&mut f.nbt, "nodes", &kept);
}

/// setBlockstateAndNodes: the block's state, then every node recalculated.
fn set_state_and_nodes(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, text: &str, on: bool, powered: bool, f: &Fields) {
    if let Some(next) = host.block_state_id(&with_prop(text, "powered", if on { "true" } else { "false" })) {
        let _ = level.set_block(host, pos, next, BlockUpdateFlags::CLIENTS);
    }
    if powered {
        for n in pos_list(&f.nbt, "nodes") {
            node_calculate(host, level, n, Some((pos, on)));
        }
    }
}

/// TileElectricLight.doUpdate.
fn light_tick(host: &mut dyn ServerHost, pos: Pos, f: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(text) = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)) else { return };
    let Some(t) = light_info(crate::redstone::block_of(&text)) else { return };
    let face = crate::redstone::prop(&text, "face").and_then(|n| FACE_NAMES.iter().position(|x| *x == n)).unwrap_or(0);
    let mut init = take_init(&dim, pos);
    let now = level.game_time(&*host).unwrap_or(0);
    // A node that was taken out from under the light is noticed on a slow beat.
    if t.powered && !init && now.rem_euclid(20) == i64::from(pos[0] ^ pos[1] ^ pos[2]).rem_euclid(20) {
        init = pos_list(&f.nbt, "nodes").iter().any(|n| !is_node(&*host, level, *n));
    }
    let active = crate::redstone::prop(&text, "powered") == Some("true");
    let redstone = level.has_neighbor_signal(&*host, pos);
    let mut energy = gi(&f.nbt, "energy", 0);
    // The power check reads the energy the light had when the tick began.
    let should = (redstone ^ t.inverted) && (!t.powered || energy >= 1);
    if t.powered {
        if init {
            update_nodes(host, level, pos, face, f);
        }
        if t.wireless && energy < STORE / 2 {
            energy += crate::wireless::take_energy(host, &dim, pos, (STORE - energy).min(WIRELESS_STEP));
        }
        if should {
            energy -= 1;
        }
        if energy != gi(&f.nbt, "energy", 0) {
            si(&mut f.nbt, "energy", energy.clamp(0, STORE));
        }
    }
    if init || active != should {
        set_state_and_nodes(host, level, pos, &text, should, t.powered, f);
    }
}

#[mod_api::sunrise_part]
impl BlockPart for Light {
    /// BlockItemElectricLight.placeBlockAt: it hangs on the clicked block.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let face = opposite(face_index(event.context.face));
        level.state_with_property(event.state, "face", FACE_NAMES[face]).map(Some)
    }

    fn on_place(&self, _level: &mut dyn LevelWriteHost, event: &mut OnPlaceEvent) {
        mark(event.dimension.key().id(), pa(event.pos));
    }

    fn neighbor_changed(&self, _level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        mark(event.dimension.key().id(), pa(event.pos));
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Light {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, light_tick);
    }
}

// ---- The node block

#[mod_api::sunrise_part]
impl BlockPart for LightNode {
    /// BlockLightNode.neighborChanged: the parents re-plan (TileElectricLight.nodeNeighbourChanged).
    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        let Some(entity) = level.block_entity(pa(event.pos)) else { return };
        let Some(nbt) = level.block_entity_data(entity) else { return };
        let dim = event.dimension.key().id().to_owned();
        for p in pos_list(&nbt, "parents") {
            mark(&dim, p);
        }
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for LightNode {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    /// TileLightNode.checkSelf, on a short beat in place of Java's random tick.
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, |host, pos, f| {
            let Some(level) = here(&*host) else { return };
            let now = level.game_time(&*host).unwrap_or(0);
            if now.rem_euclid(5) == i64::from(pos[0] ^ pos[1] ^ pos[2]).rem_euclid(5) {
                node_check(host, pos, f);
            }
        });
    }
}

// ---- ENERGY (ILegacyPoweredTile.Receiver)

/// A powered light's ENERGY: up to 80 a call into a store of 100; a light with none left re-plans when it gets some.
pub(crate) struct LightEnergy(pub BlockSide);

impl LightEnergy {
    fn read(&self, host: &dyn ServerHost) -> Option<(BlockEntityRef, i32, bool)> {
        let block = self.0.level.block(host, self.0.pos)?.id(host)?.to_owned();
        let t = light_info(&block)?;
        let entity = host.block_entity(self.0.level, self.0.pos)?;
        let energy = gi(&entity.data(host)?, "energy", 0);
        Some((entity, energy, t.powered))
    }
}

impl EnergyHandler for LightEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(&*host).filter(|(_, _, p)| *p).map_or(0, |(_, e, _)| e.max(0) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(&*host).filter(|(_, _, p)| *p).map_or(0, |_| STORE as u32)
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let took = (|| -> u32 {
            let Some((entity, energy, powered)) = self.read(&*host) else { return 0 };
            if !powered {
                return 0;
            }
            let n = (amount.min(i32::MAX as u32) as i32).min(INTAKE).min(STORE - energy).max(0);
            if n == 0 {
                return 0;
            }
            let mut c = Compound::new();
            si(&mut c, "energy", energy + n);
            if entity.merge_keep(host, c).is_err() {
                return 0;
            }
            if energy == 0 {
                // receiveEnergy: a light that had none re-plans (init = true).
                let dim = host.dimension().to_owned();
                mark(&dim, self.0.pos);
            }
            n as u32
        })();
        Ok(took)
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_types_match_java() {
        assert_eq!(light_info("enderio:light"), Some(LightType { inverted: false, powered: false, wireless: false }));
        assert_eq!(light_info("enderio:electric_light_inverted").map(|t| (t.inverted, t.powered, t.wireless)), Some((true, true, false)));
        assert_eq!(light_info("enderio:wireless_light").map(|t| (t.inverted, t.powered, t.wireless)), Some((false, true, true)));
        assert_eq!(light_info("enderio:stone"), None);
    }

    #[test]
    fn a_light_in_the_open_plans_seventeen_nodes_two_blocks_out() {
        let open = |_: Pos| true;
        for face in 0..6 {
            let nodes = plan_nodes(face, &open, &open);
            assert_eq!(nodes.len(), 17, "face {face}");
            // None right beside the light; each at distance two on some axis.
            assert!(nodes.iter().all(|n| n.iter().any(|c| c.abs() == 2)), "face {face}: {nodes:?}");
        }
    }

    #[test]
    fn nodes_fall_back_to_one_block_and_skip_solid_neighbours() {
        // Air only within one block of the light: every node sits right beside it.
        let near = |o: Pos| o.iter().all(|c| c.abs() <= 1);
        let none = |_: Pos| false;
        for n in plan_nodes(0, &near, &none) {
            assert!(n.iter().all(|c| c.abs() <= 1), "{n:?}");
        }
        // Solid everywhere: no nodes.
        assert!(plan_nodes(0, &none, &none).is_empty());
        // Glass (transparent, not air) beside the light still lets a node stand beyond it, in the air.
        let air_far = |o: Pos| o.iter().any(|c| c.abs() == 2);
        let glass = |o: Pos| o.iter().all(|c| c.abs() <= 1);
        assert!(!plan_nodes(0, &air_far, &glass).is_empty());
    }

    #[test]
    fn state_text_property_replacement() {
        assert_eq!(with_prop("enderio:light[face=down,powered=false]", "powered", "true"), "enderio:light[face=down,powered=true]");
        assert_eq!(with_prop("enderio:light_node[active=false]", "active", "true"), "enderio:light_node[active=true]");
    }

    #[test]
    fn position_lists_round_trip() {
        let mut c = Compound::new();
        set_pos_list(&mut c, "nodes", &[[1, 2, 3], [-4, 5, -6]]);
        assert_eq!(pos_list(&c, "nodes"), vec![[1, 2, 3], [-4, 5, -6]]);
        set_pos_list(&mut c, "nodes", &[]);
        assert!(pos_list(&c, "nodes").is_empty());
    }
}
