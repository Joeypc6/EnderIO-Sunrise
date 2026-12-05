//! Ender IO 5.3.72's conduit facades (crazypants.enderio.base.conduit.facade): the four facade items (EnumFacadeType
//! BASIC, HARDENED, TRANSPARENT, TRANSPARENT_HARDENED), painted in the painter (the paint on the item's custom_data
//! `paintSource`), placed on a bundle or as a new one (ItemConduitFacade.onItemUse, TileConduitBundle.handleFacadeClick),
//! kept on the bundle's block entity as `facadeType` and `paintSource`, drawn as the paint block's own model, and taken
//! first when a player breaks the bundle. A hardened facade resists explosions 10 x and digs 10 x slower.

use super::model::*;
use super::{Sv, st};
use crate::util::*;
use mod_api::*;

pub(crate) const FACADES: [&str; 4] = [
    "enderio:conduit_facade",
    "enderio:hardened_conduit_facade",
    "enderio:transparent_conduit_facade",
    "enderio:transparent_hardened_conduit_facade",
];

/// EnumFacadeType's ordinal by item.
pub(crate) fn facade_type(item: &str) -> Option<i32> {
    FACADES.iter().position(|f| *f == item).map(|p| p as i32)
}

pub(crate) fn is_hardened(t: i32) -> bool {
    t == 1 || t == 3
}

pub(crate) fn is_transparent(t: i32) -> bool {
    t == 2 || t == 3
}

/// PaintUtil.getSourceBlock of a stack.
pub(crate) fn paint_of(stack: &ItemStack) -> Option<String> {
    custom_data(stack).and_then(|c| gs(&c, "paintSource")).filter(|s| !s.is_empty())
}

/// The bundle's facade: (type, paint block).
pub(crate) fn bundle_facade(nbt: &Compound) -> Option<(i32, String)> {
    let paint = gs(nbt, "paintSource").filter(|s| !s.is_empty())?;
    Some((gi(nbt, "facadeType", 0).clamp(0, 3), paint))
}

/// The facade fields to merge into a bundle's data (empty strings take a facade away).
pub(crate) fn facade_fields(f: Option<(i32, &str)>) -> Compound {
    let mut c = Compound::new();
    match f {
        Some((t, paint)) => {
            si(&mut c, "facadeType", t);
            ss(&mut c, "paintSource", paint);
        }
        None => {
            si(&mut c, "facadeType", 0);
            ss(&mut c, "paintSource", "");
        }
    }
    c
}

/// The facade item a bundle's facade drops as.
pub(crate) fn facade_stack(t: i32, paint: &str) -> Option<ItemStack> {
    let mut s = new_stack(FACADES[t.clamp(0, 3) as usize], 1)?;
    let mut c = Compound::new();
    ss(&mut c, "paintSource", paint);
    set_custom_data(&mut s, c);
    Some(s)
}

/// YetaUtil.shouldHeldItemHideFacades: the Yeta wrench in a display mode other than NONE and NEUTRAL, the probe.
pub(crate) fn hides_facades(held: Option<&ItemStack>) -> bool {
    let Some(h) = held else { return false };
    // ItemConduitProbe and ItemMEConduit (shouldHideFacades: true).
    if sid(h) == PROBE || super::me::is_me_item(sid(h)) {
        return true;
    }
    if sid(h) == WRENCH {
        let m = display_mode(Some(h));
        return m != Mode::None && m != Mode::Neutral;
    }
    false
}

/// Block.isOpaqueCube of the paint (an opaque paint or a transparent facade hides the conduits): a full-cube outline.
pub(crate) fn paint_opaque(host: &dyn Host, paint: &str) -> bool {
    host.block_state_id(paint)
        .and_then(|s| s.outline(&host.block_states()))
        .is_some_and(|o| o.len() == 1 && o[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
}

/// PaintUtil.isValid(paint, null): a block item that isn't painted itself (and isn't a facade).
pub(crate) fn paint_valid(host: &dyn Host, paint: &ItemStack) -> bool {
    let id = sid(paint);
    if paint_of(paint).is_some() || id.starts_with("enderio:painted_") || facade_type(id).is_some() || is_bundle_id(id) {
        return false;
    }
    let Some(block) = host.item_block(paint.item()) else { return false };
    // RecipeConfig.allowTileEntitiesAsPaintSource: false refuses a block with a block entity (ITileEntityProvider).
    crate::config::bool(crate::config::k::PAINTER_ALLOW_TILE_ENTITIES_AS_PAINT_SOURCE)
        || !host.block_state_default(block).and_then(|s| host.block_states().has_block_entity(s)).unwrap_or(false)
}

/// FacadePainterRecipe (for the painter): a facade item with any valid paint becomes a copy with that paint. None for
/// a target that isn't a facade; Some(None) for an invalid paint.
pub(crate) fn paint_facade(host: &dyn Host, target: &ItemStack, paint: &ItemStack) -> Option<Option<ItemStack>> {
    facade_type(sid(target))?;
    if !paint_valid(host, paint) {
        return Some(None);
    }
    let block = host.item_block(paint.item())?.id(host).unwrap_or_default().to_owned();
    let mut out = with_count(target, 1)?;
    let mut c = custom_data(target).unwrap_or_default();
    ss(&mut c, "paintSource", &block);
    set_custom_data(&mut out, c);
    Some(Some(out))
}

/// The click outcome for a facade in hand on `at` (a bundle or air): TileConduitBundle.handleFacadeClick, or a new
/// bundle holding only the facade (ItemConduitFacade.onItemUse). Some(drop of the facade it replaced) when placed.
pub(crate) fn place(sv: &mut Sv<'_>, at: Pos, held: &ItemStack, player: u128) -> Option<Option<ItemStack>> {
    let t = facade_type(sid(held))?;
    let paint = paint_of(held)?;
    if sv.sneaking(player) {
        return None;
    }
    let block = sv.block(at);
    if is_bundle_id(&block) {
        let current = sv.data(at).and_then(|d| bundle_facade(&d));
        let mut drop = None;
        if let Some((ct, cp)) = current {
            // A facade not drawn solid (the wrench shows through it), or the same one, stays.
            if hides_facades(sv.held(player).as_ref()) || (ct == t && cp == paint) {
                return None;
            }
            drop = facade_stack(ct, &cp);
        }
        sv.merge(at, facade_fields(Some((t, &paint))));
        return Some(drop);
    }
    if !matches!(block.as_str(), "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") {
        return None;
    }
    let state = sv.host.block_state_id(BUNDLE)?;
    sv.level.set_block(sv.host, at, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS).ok()?;
    sv.merge(at, facade_fields(Some((t, &paint))));
    Some(None)
}

// ---- The hardened facade's resistance (BlockConduitBundle.getExplosionResistance: 6 x 10 = 60) and hardness (x 10)

/// Whether the bundle at `pos` wears a hardened facade.
fn hardened_at(sv: &Sv<'_>, pos: Pos) -> bool {
    sv.is_bundle(pos) && sv.data(pos).and_then(|d| bundle_facade(&d)).is_some_and(|(t, _)| is_hardened(t))
}

/// BlockConduitBundle.getExplosionResistance: the block's own resistance, 10 x while a hardened facade is on it. Read
/// from the block entity on each ray of the blast (`explosion_resistance`); vanilla still applies the cell's fluid
/// (`max` with 100 for water) and a dangerous wither skull's 0.8 cap.
pub(crate) fn explosion_resistance(level: &dyn LevelHost, event: &ExplosionResistanceEvent<'_>) -> Option<f32> {
    let be = level.block_entity(pa(event.pos))?;
    let nbt = level.block_entity_data(be)?;
    if !bundle_facade(&nbt).is_some_and(|(t, _)| is_hardened(t)) {
        return None;
    }
    let own = level.block_states().explosion_resistance(event.state)?;
    Some(own * 10.0)
}

/// The bundle block every bundle is. `conduit_bundle_hardened` was the swap the port used before Sunrise read a block
/// entity during an explosion; a bundle still on it moves back to `conduit_bundle` (the resistance is now
/// [`explosion_resistance`]'s).
pub(crate) fn wanted_block(_nbt: &Compound) -> &'static str {
    BUNDLE
}

/// A facade put on or taken off: the bundle's block follows on the next level tick (not from inside a click or a
/// break, which the game is still applying).
pub(crate) fn queue_swap(sv: &Sv<'_>, pos: Pos) {
    let k = sv.dp(pos);
    st(|s| s.harden.insert(k));
}

/// Swaps the bundle at `pos` to the block its facade wants, keeping its block entity: its saved data and slots are
/// read, the slots emptied, the block set without the block entity's removal side effects (no drops), and the new
/// block entity given the same data and slots back.
pub(crate) fn sync_block(sv: &mut Sv<'_>, pos: Pos) {
    let cur = sv.block(pos);
    if !is_bundle_id(&cur) {
        return;
    }
    let Some(data) = sv.data(pos) else { return };
    let want = wanted_block(&data);
    if cur == want {
        return;
    }
    let Some(old) = sv.host.block_entity(sv.level, pos) else { return };
    let items: Vec<Option<ItemStack>> = (0..3u32).map(|i| old.item_slot(&*sv.host, i).ok().flatten()).collect();
    let _ = sv.host.transaction(|host, tx| {
        for i in 0..3u32 {
            let _ = old.set_item_slot(host, tx, i, None);
        }
        Ok::<(), ()>(())
    });
    // The same properties (arms, opaque) on the other block.
    let props = sv
        .level
        .block_state(&*sv.host, pos)
        .and_then(|s| sv.host.block_state_string(s))
        .and_then(|s| s.find('[').map(|i| s[i..].to_owned()))
        .unwrap_or_default();
    let Some(state) = sv.host.block_state_id(&format!("{want}{props}")).or_else(|| sv.host.block_state_id(want)) else {
        return;
    };
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    if sv.level.set_block(sv.host, pos, state, flags).ok() != Some(true) {
        return;
    }
    let Some(new) = sv.host.block_entity(sv.level, pos) else { return };
    let _ = new.replace_data(sv.host, data);
    let _ = sv.host.transaction(|host, tx| {
        for (i, s) in items.into_iter().enumerate() {
            if s.is_some() {
                let _ = new.set_item_slot(host, tx, i as u32, s);
            }
        }
        Ok::<(), ()>(())
    });
    sync_in(sv.host, sv.level, pos);
}

/// `player_break_speed`: BlockConduitBundle.getBlockHardness is 10 x for a hardened facade.
pub(crate) fn break_speed(sv: &Sv<'_>, pos: Pos, speed: &mut f32) {
    if hardened_at(sv, pos) {
        *speed /= 10.0;
    }
}
