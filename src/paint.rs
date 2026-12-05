//! Ender IO's painted blocks (base/paint: IPaintable, PaintTintedModel, PaintUtil): fences, gates, slabs, stairs,
//! walls, doors, trapdoors, pressure plates, carpet, the full painted blocks and fused glass / quartz. A painted block
//! keeps the block it was painted with (`paintSource`, and `originalItem` for unpainting) on a block entity of its
//! own, from the item it was placed from, and drops it again on its item.
//!
//! Drawing: the fork has no baked-model / ModelData API (docs/modding/src/concepts/baked-models.md is a design), so,
//! as copycat blocks and Elevator's camouflage do, the template's own model is left out of the chunk mesh
//! (`render_shape: ENTITYBLOCK_ANIMATED`, set by tools/make_fork_content.py) and the block entity draws the block:
//! a full-cube block as the paint block's own model, a shaped one (stairs, fence, plate...) as the boxes of its
//! state's outline, each face textured with the paint's texture on that side (PaintTintedModel's retexturing). An
//! unpainted one draws its own model.

use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// The painted blocks' Part.
pub(crate) struct Painted;
/// Their items: what they carry onto the block they place.
pub(crate) struct PaintedItem;

/// Every painted block of the content: `painted_*` and `silent_painted_*`.
pub(crate) fn is_painted(id: &str) -> bool {
    let Some(p) = id.strip_prefix("enderio:") else { return false };
    // The block detectors are painted themselves (BlockDetector is an ISolidBlockPaintableBlock).
    p.starts_with("painted_") || p.starts_with("silent_painted_") || matches!(p, "block_detector" | "silent_block_detector")
}

const PAINTED: &[&str] = &[
    "enderio:painted_carpet", "enderio:painted_cobblestone", "enderio:painted_crafting_table",
    "enderio:painted_dark_steel_door", "enderio:painted_dark_steel_pressure_plate", "enderio:painted_dark_steel_trapdoor",
    "enderio:painted_fence", "enderio:painted_fence_gate", "enderio:painted_glowstone", "enderio:painted_glowstone_solid",
    "enderio:painted_heavy_weighted_pressure_plate", "enderio:painted_iron_door", "enderio:painted_iron_trapdoor",
    "enderio:painted_light_weighted_pressure_plate", "enderio:painted_packed_ice", "enderio:painted_packed_ice_solid",
    "enderio:painted_redstone_block", "enderio:painted_redstone_block_solid", "enderio:painted_reinforced_obsidian",
    "enderio:painted_reinforced_obsidian_nonsolid", "enderio:painted_sand", "enderio:painted_slab",
    "enderio:painted_soularium_pressure_plate", "enderio:painted_stairs", "enderio:painted_stone_fence",
    "enderio:painted_stone_pressure_plate", "enderio:painted_stone_slab", "enderio:painted_stone_stairs",
    "enderio:painted_tuned_soularium_pressure_plate", "enderio:painted_wall", "enderio:painted_wooden_door",
    "enderio:painted_wooden_pressure_plate", "enderio:painted_wooden_trapdoor",
    "enderio:silent_painted_dark_steel_pressure_plate", "enderio:silent_painted_heavy_weighted_pressure_plate",
    "enderio:silent_painted_light_weighted_pressure_plate", "enderio:silent_painted_soularium_pressure_plate",
];
const SILENT_MORE: &[&str] = &[
    "enderio:silent_painted_stone_pressure_plate",
    "enderio:silent_painted_tuned_soularium_pressure_plate",
    "enderio:silent_painted_wooden_pressure_plate",
];
/// The painted fused glass / quartz families (each with its holy, unholy, pasture variants and their negations).
const GLASS: [&str; 6] =
    ["fused_glass", "fused_quartz", "enlightened_fused_glass", "enlightened_fused_quartz", "dark_fused_glass", "dark_fused_quartz"];
const GLASS_KINDS: [&str; 7] = ["", "holy_", "unholy_", "pasture_", "not_holy_", "not_unholy_", "not_pasture_"];

fn glass_ids(g: &str) -> Vec<String> {
    GLASS_KINDS.iter().map(|k| format!("enderio:painted_{k}{g}")).collect()
}

/// Every painted block id.
pub(crate) fn all_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        PAINTED
            .iter()
            .chain(SILENT_MORE.iter())
            .chain(crate::redstone::DETECTORS.iter())
            .map(|s| (*s).to_owned())
            .chain(GLASS.iter().flat_map(|g| glass_ids(g)))
            .collect()
    })
}

#[derive(Default)]
pub(crate) struct State {
    /// The painted item a player is placing (use_on), then where it went (entity_place).
    pub placing: HashMap<u128, ItemStack>,
    /// The paint of a painted block leaving the world (pre_remove_side_effects), for its drop.
    pub leaving: HashMap<Pos, Compound>,
}

pub(crate) static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(crate) fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ids: Vec<&str> = all_ids().iter().map(String::as_str).collect();
    let ty = r.block_entity_type("painted").blocks(&ids).build();
    r.block_entity_part(&ty, Painted).expect("enderio:painted is a native block entity type");
    for id in &ids {
        let k = r.item_key(id);
        r.item_part(k, PaintedItem);
    }
}

/// The paint fields a stack carries (`paintSource`, `originalItem`).
fn paint_fields(stack: &ItemStack) -> Compound {
    let mut out = Compound::new();
    if let Some(c) = custom_data(stack) {
        for k in ["paintSource", "originalItem"] {
            if let Some(v) = gs(&c, k) {
                ss(&mut out, k, &v);
            }
        }
    }
    out
}

/// `entity_place`: the placed painted block takes its item's paint (IPaintable.setPaintSource from the stack).
pub(crate) fn entity_place(host: &mut dyn ServerHost, event: &EntityPlaceEvent) {
    let Some(state) = host.block_state_string(event.state) else { return };
    let block = state.split('[').next().unwrap_or("").to_owned();
    if !is_painted(&block) {
        return;
    }
    let Some(placer) = event.placer.and_then(|e| e.uuid(host)) else { return };
    let Some(stack) = st(|s| s.placing.remove(&placer)) else { return };
    let fields = paint_fields(&stack);
    if fields.is_empty() {
        return;
    }
    let pos = pa(event.pos);
    let Some(level) = host.level(host.dimension()) else { return };
    if let Some(entity) = host.block_entity(level, pos) {
        let _ = entity.merge_keep(host, fields);
        sync_at(host, pos);
    }
}

/// BlockPaintedGlowstone with BlockConfig.paintedGlowstoneRequireSilkTouch: broken without Silk Touch it drops as
/// glowstone does (Block.getDrops: 2 to 4 dust, Fortune adding 0 to its level, at most 4); with Silk Touch, itself.
fn glowstone_without_silk(block: &str, event: &mut BlockDropsEvent<'_>) -> bool {
    if !matches!(block, "enderio:painted_glowstone" | "enderio:painted_glowstone_solid")
        || !crate::config::bool(crate::config::k::GLASS_PAINTED_GLOWSTONE_REQUIRE_SILK_TOUCH)
    {
        return false;
    }
    let tool = event.tool.as_ref().and_then(|t| t.project());
    let level_of = |id: &str| tool.as_ref().map_or(0, |t| crate::darksteel::tools::enchant_level(t, id));
    if level_of("minecraft:silk_touch") > 0 {
        return false;
    }
    let fortune = level_of("minecraft:fortune").max(0) as u64;
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x2545_F491, |d| d.as_nanos() as u64) | 1;
    let mut next = |bound: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x % bound.max(1)
    };
    let count = (2 + next(3) + next(fortune + 1)).clamp(1, 4) as u32;
    // The block's own drop (from its loot table) becomes the dust, keeping where it falls.
    let first = event.drops.get(0).and_then(|d| d.to_item_drop());
    event.drops.clear();
    if let Some(mut d) = first
        && let Some(dust) = new_stack("minecraft:glowstone_dust", count)
    {
        d.stack = dust;
        let _ = event.drops.push(d);
    }
    true
}

/// `block_drops`: the painted block's own item keeps its paint (PaintUtil.setSourceBlock on the drop).
pub(crate) fn block_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(block) = level.state_block(event.state).map(str::to_owned) else { return };
    if !is_painted(&block) {
        return;
    }
    if glowstone_without_silk(&block, event) {
        let _ = st(|s| s.leaving.remove(&pa(event.pos)));
        return;
    }
    let Some(paint) = st(|s| s.leaving.remove(&pa(event.pos))) else { return };
    let Some(key) = item_key(&block) else { return };
    for i in 0..event.drops.len() {
        let Some(mut d) = event.drops.get(i).filter(|d| d.stack().is_some_and(|s| s.item() == key)).and_then(|d| d.to_item_drop()) else { continue };
        let mut c = custom_data(&d.stack).unwrap_or_default();
        for (k, v) in paint.iter() {
            c.insert(k.clone(), v.clone());
        }
        set_custom_data(&mut d.stack, c);
        let _ = event.drops.replace(i, d);
    }
}

/// The paint a painted block shows: its own, or (a door's upper half) the lower half's.
fn paint_of(host: &dyn ClientHost, pos: Pos, state: BlockState, nbt: &Compound) -> Option<String> {
    if let Some(p) = gs(nbt, "paintSource").filter(|p| !p.is_empty()) {
        return Some(p);
    }
    let text = host.block_state_string(state)?;
    if text.contains("half=upper") {
        let level = host.level(host.dimension())?;
        let below = host.block_entity(level, [pos[0], pos[1] - 1, pos[2]])?.data(host)?;
        return gs(&below, "paintSource").filter(|p| !p.is_empty());
    }
    None
}

fn props_of(text: &str) -> Vec<(String, String)> {
    let Some(i) = text.find('[') else { return Vec::new() };
    text[i + 1..text.len().saturating_sub(1)]
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn draw_block(_host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, state: BlockState) {
    draw.block(state);
}

pub(crate) fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    ensure_ids(host);
    let state = event.state;
    let Some(paint) = paint_of(host, event.pos, state, event.entity.nbt()) else {
        // Unpainted: its own model (the chunk mesh leaves it out).
        draw_block(host, event.draw, state);
        return;
    };
    let Some(paint_state) = host.block_state_id(&paint) else {
        draw_block(host, event.draw, state);
        return;
    };
    let boxes = state.outline(&host.block_states()).unwrap_or_default();
    let full = boxes.len() == 1 && boxes[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    if full {
        draw_block(host, event.draw, paint_state);
        return;
    }
    // PaintTintedModel: the template's shape, each face of the paint's texture on that side.
    // The face at the side's own plane (where the old `block_face_sprite` took the face culled against that side),
    // else the first one facing it; `sides` is in `FACES`' order.
    let sprites = host.block_sprites(&[paint_state]).into_iter().next().flatten();
    let faces: Vec<Option<FaceSprite>> = (0..FACES.len())
        .map(|i| {
            let side = &sprites.as_ref()?.sides[i];
            side.iter().find(|f| f.inset == 0.0).or_else(|| side.first()).cloned()
        })
        .collect();
    if faces.iter().all(Option::is_none) {
        draw_block(host, event.draw, state);
        return;
    }
    for b in boxes {
        let from = [b[0] as f32 * 16.0, b[1] as f32 * 16.0, b[2] as f32 * 16.0];
        let to = [b[3] as f32 * 16.0, b[4] as f32 * 16.0, b[5] as f32 * 16.0];
        let cube: [Option<CubeFace<'_>>; 6] = std::array::from_fn(|i| faces[i].as_ref().map(|t| CubeFace::new(&t.texture)));
        event.draw.cube(from, to, cube, 0xFF_FFFF);
    }
}

#[mod_api::sunrise_part]
impl BlockPart for Painted {
    /// MobilityFlagForPaintedBlocksMixin: every painted block (texture-, block-, solid- and non-solid-paintable) answers
    /// getPushReaction with BLOCK, whatever its paint: pistons do not move it.
    fn piston_push_reaction(&self, _event: &mut PistonPushReactionEvent) -> Option<PushReaction> {
        Some(PushReaction::Immoveable)
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Painted {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::new();
        for k in ["paintSource", "originalItem"] {
            if let Some(v) = event.entity.nbt().get(&js(k)) {
                out.insert(js(k), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        submit(host, event);
    }

    fn pre_remove_side_effects(&self, _level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let mut paint = Compound::new();
        for k in ["paintSource", "originalItem"] {
            if let Some(v) = event.entity.nbt().get(&js(k)) {
                paint.insert(js(k), v.clone());
            }
        }
        if !paint.is_empty() {
            let pos = pa(event.pos);
            st(|s| s.leaving.insert(pos, paint));
        }
    }
}

#[mod_api::sunrise_part]
impl ItemPart for PaintedItem {
    /// Server only, as before (the client's prediction must not record a placement).
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        server_use_on(host, |_| {
            let stack = event.stack.clone();
            let player = event.player;
            st(|s| s.placing.insert(player, stack));
            Flow::Continue
        })
    }
}
