//! Enderman heads and the heads mobs drop (base/block/skull: BlockEndermanSkull, TileEndermanSkull,
//! EndermanSkullRenderer, SkullType; base/handler/darksteel/SwordHandler's head drops).
//!
//! - **The four Enderman heads** (`enderman_head`, `reanimated_`, `tormented_`, `reanimated_tormented_`; Java's
//!   VARIANT): placed facing the placer in 22.5 degree steps (`rotation`, onBlockPlaced's `yaw = -22.5 x inc`). As
//!   EndermanSkullRenderer, the head then turns to look at the player on each client: 2.5 degrees a tick within 3
//!   blocks, 1.5 within 6, 0.5 within 10, and further away it spins a degree a tick; while the player's crosshair is
//!   on it, it shakes. The block model is drawn by its block entity (`render_shape` INVISIBLE, as Java's
//!   getRenderType).
//! - **Head drops** (SwordHandler.onEntityDrop, getSkullDropChance, dropSkull): a mob killed by a player (or a fake
//!   player) drops its head with the chance (`head_vanilla_chance*` x looting scaler) x fakeplayer scaler / 1000,
//!   unless it already drops one: skeleton, wither skeleton (0: vanilla drops its own), zombie (not its husk, drowned,
//!   villager or piglin kin, whose getSkullDrop is empty), creeper, enderman (`enderio:enderman_head`). The dark steel
//!   sword's own terms (`head_chance*`, Empowered, tier, ender pearls) belong to the Dark Steel port:
//!   [`dark_steel_terms`] is the hook it fills.

use crate::util::*;
use crate::world_fx::rnd_f64;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const HEADS: [&str; 4] =
    ["enderio:enderman_head", "enderio:reanimated_enderman_head", "enderio:tormented_enderman_head", "enderio:reanimated_tormented_enderman_head"];

pub(crate) struct Skull;

pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("enderman_skull").blocks(&HEADS).build();
    r.block_entity_part(&ty, Skull).expect("enderio:enderman_skull is a native block entity type");
    // (block_entity_part attaches the Part to the type's blocks too; a second block_part is refused at load.)
}

/// onBlockPlaced: `inc = floor(yaw x 16 / 360 + 0.5) & 15`, the block's `rotation`.
pub(crate) fn rotation_of(yaw: f32) -> i32 {
    ((f64::from(yaw) * 16.0 / 360.0 + 0.5).floor() as i64 & 15) as i32
}

// ---- The renderer's turning (EndermanSkullRenderer.getYaw)

/// EndermanSkullRenderer.Angle: `a` kept in `[offset - 360, offset)`.
pub(crate) fn wrap(offset: f64, mut a: f64) -> f64 {
    while a >= offset {
        a -= 360.0;
    }
    while a < offset - 360.0 {
        a += 360.0;
    }
    a
}

/// One tick of the head's turn: from `yaw` toward the player `d2` (squared distance to the block's corner) away at
/// `(dx, dz)` from its centre. Returns (the new yaw, Java's partialYaw per partial tick, added to the drawn angle).
pub(crate) fn turn(yaw: f64, d2: f64, dx: f64, dz: f64) -> (f64, f64) {
    let speed = if d2 < 9.0 { 2.5 } else if d2 < 36.0 { 1.5 } else { 0.5 };
    let mut y = wrap(360.0, yaw);
    if d2 < 100.0 {
        let target = wrap(360.0, dz.atan2(dx).to_degrees() + 90.0);
        let diff = wrap(180.0, y - target);
        if diff <= 1.0 && diff >= -1.0 {
            return (y, 0.0);
        }
        if diff > 0.0 {
            y = wrap(360.0, y - diff.min(speed));
            (y, speed)
        } else {
            y = wrap(360.0, y + (-diff).min(speed));
            (y, -speed)
        }
    } else {
        y = wrap(360.0, y + 1.0);
        (y, 1.0)
    }
}

#[derive(Clone, Copy)]
struct Head {
    yaw: f64,
    last_tick: i64,
    looking_at: i32,
    partial_yaw: f64,
}

/// The heads' turning on this client, by position (TileEndermanSkull's yaw, lastTick, lookingAt).
static HEADS_SEEN: Mutex<Option<HashMap<Pos, Head>>> = Mutex::new(None);

fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let pos = event.pos;
    let Some(text) = host.block_state_string(event.state) else { return };
    let rotation = crate::redstone::prop(&text, "rotation").and_then(|r| r.parse::<i32>().ok()).unwrap_or(0);
    let player = host.local_player().map(|p| p.entity());
    let eye = player.and_then(|e| e.position(host));
    let tick = event.draw.game_time();
    let partial = f64::from(event.draw.partial());
    let looked_at = player.and_then(|e| e.pick(host, 5.0, false)).is_some_and(|h| !h.miss && h.block == pos);
    let mut g = HEADS_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    let head = map.entry(pos).or_insert(Head { yaw: -22.5 * f64::from(rotation), last_tick: tick, looking_at: 0, partial_yaw: 0.0 });
    if looked_at {
        // getSelectedBoundingBox: lookingAt = 20.
        head.looking_at = 20;
    }
    if head.last_tick != tick {
        head.last_tick = tick;
        if head.looking_at > 0 {
            head.looking_at -= 1;
        }
        if let Some(p) = eye {
            let d2 = (p[0] - f64::from(pos[0])).powi(2) + (p[1] - f64::from(pos[1])).powi(2) + (p[2] - f64::from(pos[2])).powi(2);
            let (y, py) = turn(head.yaw, d2, p[0] - (f64::from(pos[0]) + 0.5), p[2] - (f64::from(pos[2]) + 0.5));
            head.yaw = y;
            head.partial_yaw = py;
        }
    }
    let mut ret = -head.yaw + head.partial_yaw * partial;
    if head.looking_at > 0 {
        let intensity = (f64::from(head.looking_at) / 3.0).min(3.0);
        ret += (if tick & 1 == 0 { intensity } else { -intensity }) * (partial * 2.0);
    }
    if map.len() > 4096 {
        map.clear();
    }
    drop(g);
    // The model as placed facing north (rotation 0), turned about the block's bottom centre.
    let Some(base) = host.block_state_id(event.block) else { return };
    let d = &mut *event.draw;
    d.push();
    d.rotate_about([0.0, 1.0, 0.0], ret as f32, [0.5, 0.0, 0.5]);
    let _ = d.block(base);
    d.pop();
}

#[mod_api::sunrise_part]
impl BlockPart for Skull {
    /// onBlockPlaced: the yaw step that faces the placer.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let PlacementSource::Player { yaw, .. } = event.context.source else { return None };
        level.state_with_property(event.state, "rotation", &rotation_of(yaw).to_string()).map(Some)
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Skull {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        submit(host, event);
    }
}

// ---- Head drops

/// What kind of head chance a mob uses (SwordHandler.iee: wither skeleton, enderman, the rest).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum HeadKind {
    Other,
    Wither,
    Enderman,
}

/// getSkullForEntity: the head item a mob drops, and its chance kind.
pub(crate) fn head_of(kind: &str) -> Option<(&'static str, HeadKind)> {
    match kind {
        "minecraft:skeleton" => Some(("minecraft:skeleton_skull", HeadKind::Other)),
        "minecraft:wither_skeleton" => Some(("minecraft:wither_skeleton_skull", HeadKind::Wither)),
        "minecraft:zombie" => Some(("minecraft:zombie_head", HeadKind::Other)),
        "minecraft:creeper" => Some(("minecraft:creeper_head", HeadKind::Other)),
        "minecraft:enderman" => Some(("enderio:enderman_head", HeadKind::Enderman)),
        _ => None,
    }
}

/// The `idx(1)1:2:3:4:5:6` scaler (IndexedScaler) at a looting level.
pub(crate) fn looting_scale(looting: i32) -> f64 {
    const KEYS: [f64; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    KEYS[(looting.max(0) as usize).min(KEYS.len() - 1)]
}

/// capacitor.xml's `head_vanilla_chance*` base values.
fn vanilla_base(k: HeadKind) -> f64 {
    match k {
        HeadKind::Other => 50.0,
        HeadKind::Wither => 0.0,
        HeadKind::Enderman => 50.0,
    }
}

/// The dark steel sword's terms of getSkullDropChance, `(looting, empowered, tier)`, when the killer holds one: the
/// Dark Steel port fills this (`head_chance*`, `head_empowered_chance*`, `head_tier_chance`); `None` uses the vanilla
/// terms here.
pub(crate) fn dark_steel_terms(_host: &dyn Host, _weapon: &ItemStack, _kind: HeadKind, _looting: i32) -> Option<(f64, f64, f64)> {
    None
}

/// getSkullDropChance without a dark steel sword: `(beheading 0 + vanilla x looting scaler + 0) x 1 x fakeplayer / 1000`
/// (the fake-player scaler `idx(1)1:0.5` is read at 0 for a fake player and 1 for a real one, as Java's code does).
pub(crate) fn drop_chance(kind: HeadKind, looting: i32, fake: bool, ds: Option<(f64, f64, f64)>) -> f64 {
    let fakeplayer = if fake { 1.0 } else { 0.5 };
    let (looting_term, empowered, tier) = ds.unwrap_or((vanilla_base(kind) * looting_scale(looting), 0.0, 1.0));
    (looting_term + empowered) * tier * fakeplayer / 1000.0
}

/// SwordHandler.onEntityDrop's head part.
pub(crate) fn drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    let Some((head, kind)) = head_of(event.kind) else { return };
    let causing = event.source.causing;
    let Some(attacker) = u32::try_from(causing).ok().filter(|c| *c != 0).and_then(|c| host.entity(c)) else { return };
    if attacker.kind(&*host).and_then(|k| k.id(&*host).map(|n| n.as_str() == "minecraft:player")) != Some(true) {
        return;
    }
    let Some(uuid) = attacker.uuid(host) else { return };
    let fake = host.player(uuid).and_then(|p| p.is_fake(&*host)).unwrap_or(false);
    let weapon = LivingRef::new(attacker).with_equipment(&*host, EquipmentSlot::MainHand, |s| s.project()).flatten();
    // A Dark Steel sword's kill is rolled once, with the sword's terms, by `darksteel::tools::living_drops` (Java's one
    // SwordHandler.onEntityDrop): no second roll here.
    if weapon.as_ref().and_then(|w| crate::darksteel::item(sid(w))).is_some_and(|i| i.kind == crate::darksteel::Kind::Sword) {
        return;
    }
    let looting = weapon.as_ref().map_or(0, |w| crate::enchants::level_of(w, "minecraft:looting"));
    let ds = weapon.as_ref().and_then(|w| dark_steel_terms(&*host, w, kind, looting));
    let chance = drop_chance(kind, looting, fake, ds);
    let amount = chance as u32 + u32::from(rnd_f64() < chance % 1.0);
    if amount == 0 {
        return;
    }
    let Some(key) = item_key(head) else { return };
    // containsDrop: none if it already drops one.
    if event.drops.iter().any(|d| d.stack.item() == key) {
        return;
    }
    let Some(stack) = new_stack(head, amount) else { return };
    let at = host.entity(event.entity).and_then(|e| e.position(&*host)).unwrap_or([0.0; 3]);
    event.drops.push(ItemDrop::new(stack, at, [0.0; 3], 10));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_steps() {
        assert_eq!(rotation_of(0.0), 0);
        assert_eq!(rotation_of(11.0), 0);
        assert_eq!(rotation_of(12.0), 1);
        assert_eq!(rotation_of(180.0), 8);
        assert_eq!(rotation_of(-90.0), 12);
        assert_eq!(rotation_of(359.0), 0);
    }

    #[test]
    fn head_turns_toward_player() {
        // A player straight north (dz < 0) is the target yaw 0; from 10 degrees the head turns 2.5 back.
        let (y, p) = turn(10.0, 4.0, 0.0, -2.0);
        assert!((y - 7.5).abs() < 1e-9 && p == 2.5);
        // Within a degree it holds still.
        assert_eq!(turn(0.5, 4.0, 0.0, -2.0), (0.5, 0.0));
        // Far away it spins.
        let (y, p) = turn(359.5, 400.0, 0.0, -20.0);
        assert!((y - 0.5).abs() < 1e-9 && p == 1.0);
        assert_eq!(wrap(180.0, 270.0), -90.0);
    }

    #[test]
    fn head_chances() {
        // A player with no looting: 50 x 1 x 0.5 / 1000 = 2.5%.
        assert!((drop_chance(HeadKind::Other, 0, false, None) - 0.025).abs() < 1e-12);
        // Looting III: 50 x 4.
        assert!((drop_chance(HeadKind::Enderman, 3, false, None) - 0.1).abs() < 1e-12);
        // Wither skeletons: none (vanilla drops theirs).
        assert_eq!(drop_chance(HeadKind::Wither, 3, false, None), 0.0);
        // A fake player (Killer Joe): twice.
        assert!((drop_chance(HeadKind::Other, 0, true, None) - 0.05).abs() < 1e-12);
        assert_eq!(head_of("minecraft:husk"), None);
        assert_eq!(head_of("minecraft:enderman").map(|h| h.0), Some("enderio:enderman_head"));
    }
}
