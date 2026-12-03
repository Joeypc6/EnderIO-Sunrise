//! The experience rod (base/item/xptransfer/ItemXpTransfer): used on a block that holds XP juice (any `FLUIDS`, the
//! XP obelisk's, the soul binder's, a tank's), it moves XP between the block and the player, before the block's own
//! click (onItemUseFirst): sneaking, all of the player's XP into the block; else enough out of it for the player's next
//! level. The swing, the orb sound (0.1, around 0.9) as PacketXpTransferEffects.

use crate::machines2;
use crate::obelisk::{XP, XP_RATIO, exp_for_level, level_for_xp, max_levels};
use crate::util::*;
use mod_api::*;

pub(crate) const ROD: &str = "enderio:experience_rod";

pub(crate) struct Rod;

pub(crate) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(ROD);
    r.item_part(k, Rod);
}

/// The XP a block-to-player use asks for: what the player still needs for the next level, in mB.
pub(crate) fn next_level_mb(player_xp: i64) -> i64 {
    let level = level_for_xp(player_xp);
    (exp_for_level(level + 1) - player_xp).max(0) * XP_RATIO
}

fn transfer(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> bool {
    let Some(p) = host.player(click.player) else { return false };
    let Some(level) = p.entity().level(&*host) else { return false };
    let side = face_of_normal(click.hit.face).map(|f| FACES[f]);
    let Some(cap) = level.capability(host, &FLUIDS, click.pos, side) else { return false };
    let Some(res) = machines2::fluid_res(&*host, XP, 1) else { return false };
    let have = machines2::player_total_xp(&*host, p);
    if level_for_xp(have) > max_levels() {
        let _ = p.action_bar(host, Text::literal("You have more than 21862 levels, that's too much XP"));
        return false;
    }
    if sneaking(&*host, p) {
        // tranferFromPlayerToBlock.
        if have <= 0 {
            return false;
        }
        let want = (have * XP_RATIO).min(i64::from(u32::MAX)) as u32;
        let n = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &res, want).unwrap_or(0))).unwrap_or(0);
        let points = i64::from(n) / XP_RATIO;
        if points <= 0 {
            return false;
        }
        machines2::add_player_xp(host, p, -points);
        true
    } else {
        // tranferFromBlockToPlayer: the block must hold XP juice.
        let holds = (0..cap.size(host)).any(|i| cap.amount(host, i) > 0 && cap.resource(host, i).is_some_and(|r| machines2::fluid_id(&*host, &r).as_deref() == Some(XP)));
        if !holds {
            return false;
        }
        let want = next_level_mb(have).min(i64::from(u32::MAX)) as u32;
        let n = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, &res, want).unwrap_or(0))).unwrap_or(0);
        let points = i64::from(n) / XP_RATIO;
        if points <= 0 {
            return false;
        }
        machines2::add_player_xp(host, p, points);
        true
    }
}

#[mod_api::sunrise_part]
impl ItemPart for Rod {
    fn on_item_use_first(&self, side: HostSide, event: &mut OnItemUseFirstEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        if !transfer(host, event.click) {
            return None;
        }
        if let Some(level) = host.player(event.click.player).and_then(|p| p.entity().level(&*host)) {
            let pitch = 0.5 * ((level_random(host, level, |r| r.next_float() - r.next_float()).unwrap_or(0.0)) * 0.7 + 1.8);
            level.play_sound(host, "minecraft:entity.experience_orb.pickup", centre(event.click.pos), SoundSource::Players, 0.1, pitch, None);
        }
        Some(InteractionResult::Success)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn next_level() {
        // From 0: 7 points (140 mB) to level 1.
        assert_eq!(super::next_level_mb(0), 140);
        assert_eq!(super::next_level_mb(3), 80);
    }
}
