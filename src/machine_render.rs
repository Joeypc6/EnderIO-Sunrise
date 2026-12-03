//! What some machines draw in the world from their block entity (Java's TESRs): the enchanter's book
//! (EnchanterModelRenderer, EnchanterModel), the item on a wired charger (TESRWiredCharger), the soul binder's frame
//! turning with its progress while it works (SoulBinderTESR; the blockstate leaves the still frame out while it is
//! active, SoulBinderBlockRenderMapper) and the Niard's tank (NiardFluidRenderer).
//!
//! The client's copy of a block entity has no slots and no task: after each server tick, what it draws is put in
//! the block entity's `hz_vis` (sent in the update tag), and the block entity is sent again when that changed
//! (the soul binder's progress every tick it changes, as TileSoulBinder sends its progress packet each active tick;
//! the charger's item when its input changes; the Niard's tank every 5 ticks, PacketNiardTank).

use crate::machine::*;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

// ---- The server: what the client draws, and when it is sent again

static QUEUE: Mutex<Option<HashSet<(String, Pos)>>> = Mutex::new(None);

/// Sends the block entity at `pos` to its clients at the end of this server tick (after its fields are written back).
pub(crate) fn queue_sync(dim: &str, pos: Pos) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert((dim.to_owned(), pos));
}

/// The server tick's end: the queued block entities to their clients.
pub(crate) fn send(host: &mut dyn ServerHost) {
    let queued = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    for (dim, pos) in queued {
        if let Some(level) = host.level(&dim) {
            sync_in(host, level, pos);
        }
    }
}

/// After a machine's tick: its `hz_vis` (what the client draws) and a sync when it changed.
pub(crate) fn after_tick(host: &mut dyn ServerHost, pos: Pos, m: &Mach, e: &mut Fields) {
    let vis = match m.kind {
        Kind::Soul => {
            // isWorking: a task under way; the frame turns by 360 x its progress.
            let mut c = Compound::new();
            if let Some(t) = task(e) {
                si(&mut c, "p", (t.progress() * 3600.0).round() as i32);
            }
            c
        }
        Kind::Charger => {
            // TileWiredCharger.itemForClient: the input slot's item.
            let mut c = Compound::new();
            if let Some(s) = e.items.first().cloned().flatten() {
                sc(&mut c, "item", stack_to_nbt(&*host, &s));
            }
            c
        }
        Kind::Niard => {
            // PacketNiardTank: the tank, looked at every 5 ticks.
            if !work(e, 5) {
                return;
            }
            let mut c = Compound::new();
            if let Some(t) = gc(&e.nbt, "inputTank") {
                sc(&mut c, "tank", t.clone());
            }
            c
        }
        _ => return,
    };
    if gc(&e.nbt, "hz_vis") != Some(&vis) {
        sc(&mut e.nbt, "hz_vis", vis);
        queue_sync(host.dimension(), pos);
    }
}

/// The update tag's share: `hz_vis`.
pub(crate) fn update_tag(e: &Fields, out: &mut Compound) {
    if let Some(v) = e.nbt.get(&js("hz_vis")) {
        out.insert(js("hz_vis"), v.clone());
    }
}

// ---- Standalone models (the soul binder's frame)

const SOUL_FRAME: &str = "enderio:block/soul_binder_1";

static MODELS: Mutex<Option<HashMap<&'static str, ModelRef>>> = Mutex::new(None);

pub(crate) fn standalone_models(event: &mut StandaloneModelsEvent<'_>) {
    event.register_model(SOUL_FRAME.to_owned());
}

pub(crate) fn resolve_models(host: &mut dyn ClientHost) {
    let assets = host.render_assets();
    let table: HashMap<&'static str, ModelRef> =
        [SOUL_FRAME].iter().filter_map(|id| Some((*id, assets.model(&Identifier::parse(id).ok()?).ok()?))).collect();
    *MODELS.lock().unwrap_or_else(|e| e.into_inner()) = Some(table);
}

fn model(id: &str) -> Option<ModelRef> {
    MODELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(id).copied())
}

// ---- The client

/// The state's `facing` and `active`.
fn props(host: &dyn ClientHost, state: BlockState) -> (String, bool) {
    let s = host.block_state_string(state).unwrap_or_default();
    let props = s.split_once('[').map_or("", |(_, p)| p).trim_end_matches(']');
    let get = |k: &str| props.split(',').find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| v.to_owned()));
    (get("facing").unwrap_or_else(|| "north".to_owned()), get("active").as_deref() == Some("true"))
}

/// EnumFacing.getHorizontalIndex: south 0, west 1, north 2, east 3.
pub(crate) fn horizontal_index(facing: &str) -> i32 {
    match facing {
        "south" => 0,
        "west" => 1,
        "east" => 3,
        _ => 2,
    }
}

/// The facing's x and z (EnumFacing.getFrontOffsetX / Z).
pub(crate) fn offsets(facing: &str) -> (f32, f32) {
    match facing {
        "south" => (0.0, 1.0),
        "west" => (-1.0, 0.0),
        "east" => (1.0, 0.0),
        _ => (0.0, -1.0),
    }
}

/// EnumFacing.rotateY: clockwise seen from above.
pub(crate) fn rotate_y(facing: &str) -> &'static str {
    match facing {
        "north" => "east",
        "east" => "south",
        "south" => "west",
        _ => "north",
    }
}

/// `block_entity_submit` of a machine.
pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(m) = mach(event.block) else { return };
    match m.kind {
        Kind::Enchanter => enchanter_book(host, event),
        Kind::Charger => charger_item(host, event),
        Kind::Soul => soul_frame(host, event),
        Kind::Niard => niard_tank(host, event),
        _ => {}
    }
}

/// EnchanterModel: the open book's six boxes (texOffs, box origin, size, rotation point, rotation), 64 x 64.
const BOOK: [([i32; 2], [f32; 3], [f32; 3], [f32; 3], [f32; 3]); 6] = [
    ([0, 32], [-0.1, 0.0, -4.0], [5.0, 1.0, 8.0], [1.0, 11.0, 0.0], [0.381_892_8, 0.0, -0.052_359_9]),
    ([26, 32], [-1.0, 0.0, -4.0], [2.0, 1.0, 8.0], [0.0, 11.0, 0.0], [0.381_892_8, 0.0, 0.0]),
    ([0, 32], [-5.0, 0.0, -4.0], [5.0, 1.0, 8.0], [-0.9, 11.0, 0.0], [0.381_892_8, 0.0, 0.052_359_9]),
    ([0, 41], [-5.0, -1.0, -3.5], [5.0, 1.0, 7.0], [0.0, 11.0, 0.0], [0.381_892_8, 0.0, 0.052_359_9]),
    ([0, 41], [-0.1, -0.8, -3.5], [5.0, 0.0, 7.0], [0.0, 11.0, 0.0], [0.381_892_8, 0.034_906_6, -0.034_906_6]),
    ([24, 41], [-0.1, -1.0, -3.5], [5.0, 1.0, 7.0], [0.0, 11.0, 0.0], [0.381_892_8, 0.0, -0.052_359_9]),
];

fn book_model() -> &'static ModelPart {
    static BOOK_MODEL: std::sync::OnceLock<ModelPart> = std::sync::OnceLock::new();
    BOOK_MODEL.get_or_init(|| {
        let mut mesh = MeshDefinition::new();
        let root = mesh.root();
        for (i, (tex, origin, size, pivot, rot)) in BOOK.iter().enumerate() {
            mesh.add_or_replace_child(
                root,
                &format!("part{i}"),
                CubeListBuilder::create().tex_offs(tex[0], tex[1]).add_box(*origin, *size),
                PartPose::offset_and_rotation(pivot[0], pivot[1], pivot[2], rot[0], rot[1], rot[2]),
            );
        }
        LayerDefinition::create(mesh, 64, 64).bake_root()
    })
}

/// EnchanterModelRenderer.renderModel: at (0.5, 1.5, 0.5), turned over (180 about x), turned to the facing
/// (horizontal index x 90 about y), the model at 0.0565 a texel.
fn enchanter_book(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let (facing, _) = props(host, event.state);
    let d = &mut *event.draw;
    d.push();
    d.level_light();
    d.translate([0.5, 1.5, 0.5]);
    d.rotate_about([1.0, 0.0, 0.0], 180.0, [0.0, 0.0, 0.0]);
    d.rotate_about([0.0, 1.0, 0.0], horizontal_index(&facing) as f32 * 90.0, [0.0, 0.0, 0.0]);
    let s = 0.0565 / 0.0625;
    d.scale([s, s, s]);
    d.model_part(book_model(), "enderio:block/book_stand", 0xFF_FFFF);
    d.pop();
}

/// java.util.Random, for the renderers that seed one by position.
pub(crate) struct JavaRandom(i64);

impl JavaRandom {
    pub(crate) fn new(seed: i64) -> JavaRandom {
        JavaRandom((seed ^ 0x5DEE_CE66D) & ((1 << 48) - 1))
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i32
    }
    pub(crate) fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }
    pub(crate) fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
    pub(crate) fn next_double(&mut self) -> f64 {
        let hi = i64::from(self.next(26));
        let lo = i64::from(self.next(27));
        ((hi << 27) + lo) as f64 * (1.0 / (1i64 << 53) as f64)
    }
}

/// TESRWiredCharger: the input's item floating 2.5 px to the right of the centre and 3 px towards the front, 5 px up,
/// 0.9 big, turning at 0.05 rad a tick from a phase seeded by the position (and a random turn, fancy graphics).
fn charger_item(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(c) = gc(event.entity.nbt(), "hz_vis").and_then(|v| gc(v, "item")).cloned() else { return };
    let Some(stack) = stack_from_nbt(host, &c) else { return };
    let (facing, _) = props(host, event.state);
    let (fx, fz) = offsets(&facing);
    let (rx, rz) = offsets(rotate_y(&facing));
    let pos = event.pos;
    let mut rand = JavaRandom::new(i64::from(pos[0]) + i64::from(pos[1]) + i64::from(pos[2]));
    rand.next_boolean();
    let _light_phase = rand.next_double();
    let yaw = rand.next_float() * 360.0;
    let phase = rand.next_double().to_degrees() as f32;
    let x = 0.5 + rx * 2.5 / 16.0 + fx * 3.0 / 16.0;
    let z = 0.5 + rz * 2.5 / 16.0 + fz * 3.0 / 16.0;
    let d = &mut *event.draw;
    d.push();
    d.level_light();
    d.spin([0.0, 1.0, 0.0], [x, 0.0, z], 0.05_f32.to_degrees(), yaw + phase);
    d.translate([x, 0.3125, z]);
    d.scale([0.9, 0.9, 0.9]);
    // doRender: up a quarter of the ground transform's scale (0.5 for a plain item).
    d.translate([0.0, 0.125, 0.0]);
    let _ = d.item(&stack, ItemDisplayContext::Ground, None, 0);
    d.still();
    d.pop();
}

/// SoulBinderTESR: while it works, the frame (the blockstate's `soul_binder_1`, left out while active) turned by
/// 360 x its progress about the block's vertical centre line.
fn soul_frame(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let (facing, active) = props(host, event.state);
    if !active {
        return;
    }
    let Some(p) = gc(event.entity.nbt(), "hz_vis").filter(|v| has(v, "p")).map(|v| gi(v, "p", 0) as f32 / 3600.0) else { return };
    let Some(frame) = model(SOUL_FRAME) else { return };
    // The blockstate's turn of the frame by facing.
    let y = match facing.as_str() {
        "north" => 180.0,
        "west" => 90.0,
        "east" => 270.0,
        _ => 0.0,
    };
    let d = &mut *event.draw;
    d.push();
    d.level_light();
    d.rotate_about([0.0, 1.0, 0.0], 360.0 * p, [0.5, 0.0, 0.5]);
    d.rotate_about([0.0, 1.0, 0.0], -y, [0.5, 0.5, 0.5]);
    let _ = d.terrain_model(frame, TerrainModelOptions::default().with_material(TerrainMaterial::Cutout));
    d.pop();
}

/// NiardFluidRenderer: TankRenderHelper.mkTank(tank, 0.55, 0.55, 15.45, true): the fluid in the glass, a gas from
/// the top down.
fn niard_tank(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let Some(t) = gc(event.entity.nbt(), "hz_vis").and_then(|v| gc(v, "tank")) else { return };
    let amount = gi(t, "Amount", 0);
    let Some(fluid) = gs(t, "FluidName").filter(|f| amount > 0 && !f.is_empty()) else { return };
    let Some(key) = host.fluid_key(&fluid) else { return };
    let ratio = (amount as f32 / crate::niard::TANK as f32).clamp(0.0, 1.0);
    let px = 1.0 / 16.0;
    let (border, min_y, max_y) = (0.55, 0.55, 15.45);
    let (lo, hi) = (border * px, (16.0 - border) * px);
    let gas = host.fluid_states().type_properties(key).is_some_and(|p| p.density < 0) || fluid == "enderio:vapor_of_levity";
    let (y0, y1) = if gas { (max_y - (max_y - min_y) * ratio, max_y) } else { (min_y, (max_y - min_y) * ratio + min_y) };
    event.draw.fluid_box(&FluidStack::new(key, amount as u32), [lo, y0 * px, lo, hi, y1 * px, hi], FluidBoxOptions::new(gas, 0.0));
}

// ---- The Stirling generator's ghost fuel (ContainerStirlingGenerator.addGhostslots)

static FUELS: Mutex<Option<(u8, Vec<ItemKey>)>> = Mutex::new(None);

/// FuelCache.getFuels filtered by isMachineItemValidForSlot(0): every item that burns (the simple generator: none
/// that leaves a container), with coal and the lava bucket 31 times each so they come up most; in registry order.
fn fuels(host: &dyn ClientHost, level: u8) -> Vec<ItemKey> {
    if let Some((l, v)) = FUELS.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        && *l == level
        && !v.is_empty()
    {
        return v.clone();
    }
    let mut out = Vec::new();
    for k in host.item_keys() {
        if host.item_burn_time(k).unwrap_or(0) <= 0 {
            continue;
        }
        let Some(stack) = new_stack(key_id(k), 1) else { continue };
        if level == 0 && crate::recipes::remainder(host, &stack).is_some() {
            continue;
        }
        let id = key_id(k);
        let n = if id == "minecraft:lava_bucket" || id == "minecraft:coal" { 31 } else { 1 };
        out.extend(std::iter::repeat_n(k, n));
    }
    *FUELS.lock().unwrap_or_else(|e| e.into_inner()) = Some((level, out.clone()));
    out
}

/// GhostBackgroundItemSlot in the empty fuel slot (80, 34): a new fuel each second (Java shuffles its list each
/// round; here a fixed walk through it by a large step).
pub(crate) fn stirling_ghost(host: &dyn ClientHost, m: &Mach, d: &mut dyn DrawContext, o: [f32; 2], tex: &str) {
    let list = fuels(host, m.level);
    if list.is_empty() {
        return;
    }
    let i = ((crate::ui::ticks() / 20) as usize).wrapping_mul(7919) % list.len();
    let id = key_id(list[i]);
    crate::obelisk::ghost(host, d, o, tex, 0, [80.0, 34.0], id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches() {
        // Java: new Random(0).nextBoolean() true, new Random(0).nextFloat() 0.73096776,
        // new Random(42).nextDouble() 0.7275636800328681.
        let mut r = JavaRandom::new(0);
        assert!(r.next_boolean());
        let mut r = JavaRandom::new(0);
        assert!((r.next_float() - 0.730_967_76).abs() < 1e-6);
        let mut r = JavaRandom::new(42);
        assert!((r.next_double() - 0.727_563_680_032_868_1).abs() < 1e-12);
    }

    #[test]
    fn facings() {
        assert_eq!(horizontal_index("north"), 2);
        assert_eq!(rotate_y("north"), "east");
        assert_eq!(offsets("west"), (-1.0, 0.0));
    }
}
