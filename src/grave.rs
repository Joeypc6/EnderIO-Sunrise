//! The death urn (base/block/grave: BlockGrave, TileGrave, HandlerSoulBound.onPlayerDeathLate) and its unfired
//! form (a material, fired in the alloy smelter: data/enderio/recipe).
//!
//! A player who dies carrying a death urn (and without keepInventory) leaves a grave: the urn is placed at the first
//! free spot (the feet, then 5 up or down, then within 5 each way, then up or down to air, then down to the ground)
//! and the drops go into its 45 slots (what doesn't fit drops as usual; a stack of urns loses one). Its owner, a
//! creative player, or anyone when graves aren't protected (ItemConfig.dpPrivate, true) takes it all with a right
//! click and the urn goes; others are told "This is not your stuff!". The grave can't be broken by hand nor placed
//! from its item; it shows its owner's head and name (TESRGrave).

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;

pub(crate) const URN: &str = "enderio:death_urn";
const SLOTS: usize = 45;
/// ItemConfig.dpPrivate (protectedGraves): only the owner or a creative player opens a grave.
fn protected() -> bool {
    config::bool(k::DEATHPOUCH_PROTECTED_GRAVES)
}

pub(crate) struct Grave;
pub(crate) struct UrnItem;

pub(crate) fn register(r: &mut dyn Registrar) {
    let t = r.block_entity_type("death_urn").blocks(&[URN]).build();
    r.block_entity_part(&t, Grave).expect("enderio:death_urn is a native block entity type");
    // (block_entity_part attaches the Part to the type's blocks too; a second block_part is refused at load.)
    let k = r.block_key(URN);
    r.block_container(&k, ModContainer { slots: SLOTS, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), insert_rules: Vec::new(), menu: None });
    let i = r.item_key(URN);
    r.item_part(i, UrnItem);
}

fn is_air(host: &dyn Host, level: LevelRef, p: Pos) -> bool {
    level.block(host, p).and_then(|b| b.id(host)).is_some_and(|id| matches!(id, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"))
}

/// The grave's place, as onPlayerDeathLate looks for it; None when there is no air.
pub(crate) fn grave_spot(air: impl Fn(Pos) -> bool, start: Pos, min_y: i32, max_y: i32) -> Option<Pos> {
    let mut pos = start;
    if !air(pos) {
        // BlockPos.getAllInBox(pos - 5 y, pos + 5 y): from the bottom up.
        if let Some(p) = (-5..=5).map(|dy| [pos[0], pos[1] + dy, pos[2]]).find(|p| air(*p)) {
            pos = p;
        }
    }
    if !air(pos) {
        // getAllInBox(pos - 5, pos + 5): x fastest, then y, then z.
        let found = (-5..=5)
            .flat_map(|z| (-5..=5).flat_map(move |y| (-5..=5).map(move |x| [x, y, z])))
            .map(|[x, y, z]| [pos[0] + x, pos[1] + y, pos[2] + z])
            .find(|p| air(*p));
        if let Some(p) = found {
            pos = p;
        }
    }
    while !air(pos) && pos[1] <= max_y {
        pos[1] += 1;
    }
    while !air(pos) && pos[1] > min_y {
        pos[1] -= 1;
    }
    if !air(pos) {
        return None;
    }
    while air([pos[0], pos[1] - 1, pos[2]]) && pos[1] > min_y {
        pos[1] -= 1;
    }
    Some(pos)
}

/// `living_drops` of a player (after the soulbound items were kept): the grave, when an urn is among the drops.
pub(crate) fn drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    let Some(player) = event.player else { return };
    let Some(e) = host.entity(event.entity) else { return };
    let Some(level) = e.level(&*host) else { return };
    if level.game_rule(&*host, "minecraft:keep_inventory").ok().flatten() == Some(GameRuleValue::Bool(true)) {
        return;
    }
    // ItemConfig.dpDisabled: no graves; dpFree: a grave without an urn (the urns carried stay drops).
    if config::bool(k::DEATHPOUCH_DISABLE_DEATH_URN) {
        return;
    }
    let urn_at = if config::bool(k::DEATHPOUCH_FREE_GRAVES) {
        None
    } else {
        let Some(i) = event.drops.iter().position(|d| sid(&d.stack) == URN) else { return };
        Some(i)
    };
    let Some(at) = e.position(&*host) else { return };
    let start = [at[0].floor() as i32, at[1].floor() as i32, at[2].floor() as i32];
    let (min_y, max_y) = level.dimension_shape(&*host).map_or((-64, 319), |s| (s.min_y, s.min_y + s.height - 1));
    let Some(pos) = grave_spot(|p| is_air(&*host, level, p), start, min_y, max_y) else { return };
    let Some(state) = host.block_state_id(URN) else { return };
    if level.set_block(host, pos, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS) != Ok(true) {
        return;
    }
    let Some(entity) = host.block_entity(level, pos) else { return };
    // A stack of urns: one is used, the rest go back first (into the grave with the rest).
    if let Some(urn) = urn_at.map(|i| event.drops.remove(i))
        && urn.stack.count() > 1
    {
        let mut rest = urn.clone();
        if let Some(s) = with_count(&urn.stack, urn.stack.count() - 1) {
            rest.stack = s;
            event.drops.insert(0, rest);
        }
    }
    let name = host.player(player).and_then(|p| p.entity().name(&*host)).unwrap_or_default();
    let rot = (level_random(host, level, |r| r.next_int_bound(16)).unwrap_or(0)) as i32;
    let mut items: Vec<Option<ItemStack>> = vec![None; SLOTS];
    // mergeOutput: a drop goes in whole or stays a drop.
    event.drops.retain(|d| {
        let mut trial = items.clone();
        if merge(&*host, &mut trial, &d.stack) {
            items = trial;
            false
        } else {
            true
        }
    });
    let _ = host.transaction(|host, tx| {
        for (i, s) in items.into_iter().enumerate() {
            if s.is_some() {
                let _ = entity.set_item_slot(host, tx, i as u32, s);
            }
        }
        Ok::<(), ()>(())
    });
    let mut c = Compound::new();
    sia(&mut c, "owner", uuid_ints(player).to_vec());
    ss(&mut c, "ownerName", &name);
    si(&mut c, "rot", rot);
    let _ = entity.merge_keep(host, c);
    sync_in(host, level, pos);
}

fn merge(host: &dyn Host, items: &mut [Option<ItemStack>], stack: &ItemStack) -> bool {
    let mut left = stack.count();
    let most = max_stack(host, stack);
    for s in items.iter_mut() {
        if left == 0 {
            break;
        }
        match s {
            Some(h) if h.is_stackable_with(stack) => {
                let n = most.saturating_sub(h.count()).min(left);
                if n > 0 {
                    let _ = h.grow(n);
                    left -= n;
                }
            }
            None => {
                *s = with_count(stack, most.min(left));
                left -= most.min(left);
            }
            _ => {}
        }
    }
    left == 0
}

pub(crate) fn uuid_ints(u: u128) -> [i32; 4] {
    [(u >> 96) as u32 as i32, (u >> 64) as u32 as i32, (u >> 32) as u32 as i32, u as u32 as i32]
}

pub(crate) fn ints_uuid(v: &[i32]) -> Option<u128> {
    (v.len() == 4).then(|| v.iter().fold(0u128, |a, x| (a << 32) | u128::from(*x as u32)))
}

/// onBlockActivated: the owner (or a creative player) takes everything; the urn goes.
fn activate(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let p = host.player(click.player)?;
    if sneaking(&*host, p) {
        return None;
    }
    let level = p.entity().level(&*host)?;
    let entity = host.block_entity(level, click.pos)?;
    let nbt = entity.data(&*host)?;
    let owner = ints_uuid(&gia(&nbt, "owner"));
    let creative = p.is_creative(&*host).unwrap_or(false);
    if !(owner == Some(click.player) || creative || !protected()) {
        let _ = p.action_bar(host, Text::literal("This is not your stuff!"));
        return Some(InteractionResult::Success);
    }
    let stacks: Vec<ItemStack> = (0..SLOTS as u32).filter_map(|i| entity.item_slot(&*host, i).ok().flatten()).collect();
    let _ = host.transaction(|host, tx| {
        for i in 0..SLOTS as u32 {
            let _ = entity.set_item_slot(host, tx, i, None);
        }
        Ok::<(), ()>(())
    });
    let c = centre(click.pos);
    for s in stacks {
        if let Ok(Some(rest)) = p.give_stack(host, s) {
            let _ = level.spawn_item(host, c[0], c[1], c[2], rest, 10);
        }
    }
    if let Some(air) = host.block_state_id("minecraft:air") {
        let _ = level.set_block(host, click.pos, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
    Some(InteractionResult::Success)
}

#[mod_api::sunrise_part]
impl BlockPart for Grave {
    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        activate(host, event.click)
    }

    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        activate(host, event.click)
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Grave {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let n = event.entity.nbt();
        let mut out = Compound::new();
        ss(&mut out, "ownerName", &gs(n, "ownerName").unwrap_or_default());
        si(&mut out, "rot", gi(n, "rot", 0));
        Some(out)
    }

    /// TESRGrave: the owner's head on the floor (its rotation drawn when the grave was made) and the name above.
    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let n = event.entity.nbt();
        let name = gs(n, "ownerName").unwrap_or_default();
        let rot = gi(n, "rot", 0) as f32 * 22.5;
        let Some(mut head) = new_stack("minecraft:player_head", 1) else { return };
        if !name.is_empty() {
            let mut profile = Compound::new();
            ss(&mut profile, "name", &name.chars().take(16).collect::<String>());
            set_component(&mut head, "minecraft:profile", Some(Tag::Compound(profile)));
        }
        let (yaw, pitch) = (event.draw.view().camera.yaw, event.draw.view().camera.pitch);
        let d = &mut *event.draw;
        d.push();
        d.rotate_about([0.0, 1.0, 0.0], -rot, [0.5, 0.0, 0.5]);
        d.translate([0.5, 0.25, 0.5]);
        let _ = d.item(&head, ItemDisplayContext::Fixed, None, 0);
        d.pop();
        if !name.is_empty() {
            // RenderUtil.drawBillboardedText at (0.5, 0.75, 0.5), 0.25 high, facing the camera.
            let t = Text::literal(&name);
            d.push();
            d.translate([0.5, 0.75, 0.5]);
            d.rotate_about([0.0, 1.0, 0.0], 180.0 - yaw, [0.0; 3]);
            d.rotate_about([1.0, 0.0, 0.0], -pitch, [0.0; 3]);
            let s = 0.25 / 8.0;
            d.scale([s, -s, s]);
            let w = d.text_width(&t);
            let _ = d.text(&t, [-w / 2.0, -4.0], 0xFF_FFFF, true, None);
            d.pop();
        }
        let _ = host;
    }
}

#[mod_api::sunrise_part]
impl ItemPart for UrnItem {
    /// The urn's item places nothing (onItemUse: FAIL).
    fn use_on(&self, _host: HostSide, _event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        Some(InteractionResult::Fail)
    }
}

/// `break_block`: a grave can't be broken by a player (removedByPlayer false, canHarvestBlock false).
pub(crate) fn unbreakable(host: &dyn Host, pos: Pos) -> bool {
    host.level(host.dimension()).and_then(|l| l.block(host, pos)).and_then(|b| b.id(host)) == Some(URN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_round_trip() {
        let u = 0x0123_4567_89AB_CDEF_FEDC_BA98_7654_3210u128;
        assert_eq!(ints_uuid(&uuid_ints(u)), Some(u));
    }

    #[test]
    fn spot_in_air_drops_to_ground() {
        // Ground at y <= 63: from y 70 the urn lands at 64.
        let air = |p: Pos| p[1] >= 64;
        assert_eq!(grave_spot(air, [0, 70, 0], -64, 319), Some([0, 64, 0]));
    }

    #[test]
    fn spot_in_stone_goes_up() {
        let air = |p: Pos| p[1] >= 64;
        assert_eq!(grave_spot(air, [0, 60, 0], -64, 319), Some([0, 64, 0]));
    }
}
