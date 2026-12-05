//! The Electromagnet (base/item/magnet: ItemMagnet, MagnetController; ItemConfig `magnet*`).
//!
//! - A powered item: 100,000 µI (`energyCapacity`), takes 1,000 a call (capacity / 100) through `ITEM_ENERGY` (the
//!   chargers fill it), gives none back. Energy and the on/off state are on the stack (`minecraft:custom_data`:
//!   `energy`, `magnetActive`); an active one has the glint (hasEffect).
//! - Sneak + use turns it on or off (onItemRightClick).
//! - Each player tick, the first active magnet with power in the hotbar (`allowInMainInventory` false), else the off
//!   hand, pulls the items and experience orbs within 5 blocks (`range`) of the player, 20 of them (`itemLimit`,
//!   Java's post-decrement lets one more through), skipping the ones a vacuum chest has reserved (MagnetUtil) and the
//!   blacklist; every 20 game ticks it uses 1 µI (`energyUsePerSecond`).
//! - The creative tab has it empty and full.
//!
//! The toggle key is `keys.rs`; the server finds the magnet itself (`toggle_from_client`).
//!
//! Not ported: the Baubles slot (no accessory slots in 26.3). The magnet drawn on the player (MagnetLayer) is in
//! `layers.rs`, for the magnet that works in the Baubles slot's stead.
//! The pull runs on the server only (Java moved the items on the client too, for smoothness); an item that reaches
//! the player within 1.25 blocks is picked up by vanilla's own touch (Java called onCollideWithPlayer at once).

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;

pub(crate) const MAGNET: &str = "enderio:electromagnet";
/// ItemConfig.magnetPowerCapacity (`items.magnet.energyCapacity`).
pub(crate) fn capacity() -> i32 {
    config::i32(k::MAGNET_ENERGY_CAPACITY)
}
/// AbstractPoweredItem's maxInput: capacity / 100.
pub(crate) fn max_input() -> i32 {
    capacity() / 100
}
/// ItemConfig.magnetPowerUsePerSecond.
pub(crate) fn use_per_second() -> i32 {
    config::i32(k::MAGNET_ENERGY_USE_PER_SECOND)
}
/// ItemConfig.magnetRange.
pub(crate) fn range() -> f64 {
    f64::from(config::i32(k::MAGNET_RANGE))
}
/// ItemConfig.magnetMaxItems (-1: unlimited).
pub(crate) fn max_items() -> i32 {
    config::i32(k::MAGNET_ITEM_LIMIT)
}
/// MagnetController.collisionDistanceSq.
const COLLISION_SQ: f64 = 1.5625;
const SPEED: f64 = 0.035;
const SPEED4: f64 = 0.14;
/// ItemConfig.magnetBlacklist: Java's entries (`modid:name`, an optional `item:` prefix and `:meta` suffix). Applied
/// Energistics' `crystal_seed` and Botania's items don't exist on Sunrise under those ids; the AE2 port's seeds stand
/// in for the crystal seed.
pub(crate) fn blacklisted(id: &str, list: &[String]) -> bool {
    list.iter().any(|entry| {
        let e = entry.strip_prefix("item:").unwrap_or(entry);
        let mut parts = e.split(':');
        let name = match (parts.next(), parts.next()) {
            (Some(m), Some(n)) => format!("{m}:{n}"),
            _ => return false,
        };
        name == id || (name == "appliedenergistics2:crystal_seed" && matches!(id, "ae2:certus_crystal_seed" | "ae2:fluix_crystal_seed" | "ae2:nether_quartz_seed"))
    })
}

const ENERGY: &str = "energy";
const ACTIVE: &str = "magnetActive";
const GLINT: &str = "minecraft:enchantment_glint_override";

pub(crate) struct Magnet;

pub(crate) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(MAGNET);
    r.item_part(k, Magnet);
    r.item_capability(&ITEM_ENERGY, MAGNET, move |_, place: &ItemPlace| Some(Box::new(MagnetEnergy(place.clone()))));
}

pub(crate) fn energy_of(s: &ItemStack) -> i32 {
    custom_data(s).map_or(0, |c| gi(&c, ENERGY, 0)).clamp(0, capacity())
}

fn set_energy(s: &mut ItemStack, v: i32) {
    let mut c = custom_data(s).unwrap_or_default();
    si(&mut c, ENERGY, v.clamp(0, capacity()));
    set_custom_data(s, c);
}

pub(crate) fn is_active(s: &ItemStack) -> bool {
    sid(s) == MAGNET && custom_data(s).is_some_and(|c| gb(&c, ACTIVE))
}

fn set_active(s: &mut ItemStack, on: bool) {
    let mut c = custom_data(s).unwrap_or_default();
    sb(&mut c, ACTIVE, on);
    set_custom_data(s, c);
    set_component(s, GLINT, on.then_some(Tag::Byte(1)));
}

/// ItemMagnet.hasPower: at least a second's use stored.
pub(crate) fn has_power(s: &ItemStack) -> bool {
    let e = energy_of(s);
    e > 0 && e >= use_per_second()
}

/// How a magnet moves one entity this tick: `None` when it is close enough to be picked up, else its new velocity
/// (MagnetController.doHoover). `d` is the player's position (y at 0.75 of the eyes) less the entity's.
pub(crate) fn pull(d: [f64; 3], v: [f64; 3]) -> Option<[f64; 3]> {
    let distance = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if distance < COLLISION_SQ {
        return None;
    }
    let ds = SPEED4 / distance;
    let vy = if d[1] > 0.0 { 0.12 } else { v[1] + d[1] * SPEED };
    Some([v[0] + d[0] * ds, vy, v[2] + d[2] * ds])
}

pub(crate) struct MagnetEnergy(pub ItemPlace);

impl MagnetEnergy {
    fn read(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        self.0.with_stack(host, |s| s.project()).flatten().filter(|s| sid(s) == MAGNET)
    }
}

impl EnergyHandler for MagnetEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |s| energy_of(&s) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |_| capacity() as u32)
    }

    /// AbstractPoweredItem.receiveEnergy: min(room, maxInput, offered).
    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.read(host) else { return Ok(0) };
        let have = energy_of(&s);
        let k = (amount.min(i32::MAX as u32) as i32).min(max_input()).min(capacity() - have).max(0);
        if k == 0 {
            return Ok(0);
        }
        let Some(mut one) = with_count(&s, 1) else { return Ok(0) };
        set_energy(&mut one, have + k);
        Ok(if self.0.exchange(host, tx, &ItemResource::of(&one), 1) == Ok(1) { k as u32 } else { 0 })
    }

    /// maxOutput 0: nothing comes out.
    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

/// MagnetController.getMagnet(player, true): the hotbar's first active, powered magnet, else the off hand's.
pub(crate) fn active_magnet(host: &mut dyn ServerHost, player: u128) -> Option<(ItemPlace, ItemStack)> {
    let end = if config::bool(k::MAGNET_ALLOW_IN_MAIN_INVENTORY) { 36 } else { 9 };
    for slot in (0..end).chain([-106]) {
        let place = ItemPlace::PlayerSlot { player, slot };
        if let Some(s) = place.with_stack(host, |s| s.project()).flatten()
            && is_active(&s)
            && has_power(&s)
        {
            return Some((place, s));
        }
    }
    None
}

/// PacketMagnetState from KeyTracker.MagnetAction: the first magnet in the hotbar (else the off hand) is switched on or
/// off. Java sent the slot and the state; the server finds the magnet itself here, so a client cannot name a slot.
pub(crate) fn toggle_from_client(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(uuid) = p.entity().uuid(host) else { return };
    for slot in (0..9).chain([-106]) {
        let place = ItemPlace::PlayerSlot { player: uuid, slot };
        let Some(mut s) = place.with_stack(host, |s| s.project()).flatten() else { continue };
        if sid(&s) != MAGNET {
            continue;
        }
        let on = !is_active(&s);
        set_active(&mut s, on);
        let _ = host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(&s), 1) == Ok(1) { Ok(()) } else { Err(()) });
        return;
    }
}

/// MagnetController.onPlayerTick (server side).
pub(crate) fn player_tick(host: &mut dyn ServerHost, p: PlayerRef) {
    let e = p.entity();
    if e.is_alive(&*host) != Some(true) || p.is_spectator(&*host).unwrap_or(false) {
        return;
    }
    let Some(uuid) = e.uuid(host) else { return };
    let Some((place, stack)) = active_magnet(host, uuid) else { return };
    let Some(level) = e.level(&*host) else { return };
    let Some(at) = e.position(&*host) else { return };
    hoover(host, level, at);
    if level.game_time(&*host).unwrap_or(1) % 20 == 0 {
        let mut s = stack;
        let left = energy_of(&s) - use_per_second();
        set_energy(&mut s, left);
        let _ = host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(&s), 1) == Ok(1) { Ok(()) } else { Err(()) });
    }
}

/// MagnetController.doHoover: the items and orbs in the box round the player, pulled to it.
fn hoover(host: &mut dyn ServerHost, level: LevelRef, at: [f64; 3]) {
    let mut found = Vec::new();
    let r = range();
    let blacklist = config::list(k::MAGNET_BLACKLIST);
    let _ = level.visit_entities_in(&*host, [at[0] - r, at[1] - r, at[2] - r], [at[0] + r, at[1] + r, at[2] + r], &mut |en| {
        found.push(en);
        std::ops::ControlFlow::Continue(())
    });
    let mut remaining = max_items();
    let mut picked = Vec::new();
    for en in found {
        if en.is_alive(&*host) != Some(true) || crate::vacuum::is_reserved(en.id()) {
            continue;
        }
        let valid = if let Some(item) = host.item_entity(en) {
            item.with_stack(&*host, |v| v.project()).flatten().is_some_and(|s| !blacklisted(sid(&s), &blacklist))
        } else {
            en.kind(&*host).and_then(|k| k.id(&*host).map(|n| n.as_str() == "minecraft:experience_orb")).unwrap_or(false)
        };
        if !valid {
            continue;
        }
        picked.push(en);
        // `if (itemsRemaining-- <= 0) return`.
        if max_items() >= 0 {
            if remaining <= 0 {
                break;
            }
            remaining -= 1;
        }
    }
    // EntityPlayer.eyeHeight (1.62) x 0.75.
    let target = [at[0], at[1] + 1.62 * 0.75, at[2]];
    for en in picked {
        let Some(p) = en.position(&*host) else { continue };
        let v = en.delta_movement(&*host).unwrap_or([0.0; 3]);
        if let Some(nv) = pull([target[0] - p[0], target[1] - p[1], target[2] - p[2]], v) {
            let _ = en.set_delta_movement(host, nv);
        }
    }
}

#[mod_api::sunrise_part]
impl ItemPart for Magnet {
    /// onItemRightClick: sneaking switches it on or off.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(h) => {
                let sneak = h.local_player().is_some_and(|p| sneaking(&*h, p));
                sneak.then_some(InteractionResult::Success)
            }
            HostSide::Server(h) => {
                ensure_ids(&*h);
                let p = h.player(event.player)?;
                if !sneaking(&*h, p) {
                    return None;
                }
                let mut s = event.stack.clone();
                let on = !is_active(&s);
                set_active(&mut s, on);
                let _ = LivingRef::new(p.entity()).set_hand_item(h, event.hand, Some(s));
                Some(InteractionResult::Success)
            }
        }
    }

    /// PowerBarOverlayRenderHelper: the energy bar.
    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        let e = energy_of(event.stack);
        let f = (e as f32 / capacity() as f32).clamp(0.0, 1.0);
        let r = ((1.0 - f) * 255.0) as u32;
        let g = (f * 255.0) as u32;
        *event.bar = Some((((13.0 * f64::from(e) / f64::from(capacity())).round() as i32).clamp(0, 13), 0xFF00_0000 | (r << 16) | (g << 8)));
    }
}

/// addInformation: LangPower.RF(stored, capacity).
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    if sid(stack) != MAGNET {
        return;
    }
    let line = format!("{} / {}", crate::machine::commas(i64::from(energy_of(stack))), crate::machine::lang_power(host, i64::from(capacity())));
    lines.push((Text::literal(&line), u32::MAX));
}

/// getSubItems: empty and full, in the items tab.
pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "enderio:items" {
        return;
    }
    ensure_ids(host);
    let (Some(plain), Some(mut full)) = (new_stack(MAGNET, 1), new_stack(MAGNET, 1)) else { return };
    set_energy(&mut full, capacity());
    let _ = event.output.insert(CreativeTabPlacement::After(plain), full, CreativeTabVisibility::Both);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pull_numbers() {
        // Close enough: picked up.
        assert_eq!(pull([1.0, 0.0, 0.0], [0.0; 3]), None);
        // Two blocks east, level: 0.14 / 4 x 2 = 0.07 east; below the eyes, so up at 0.12.
        let v = pull([2.0, 0.5, 0.0], [0.0; 3]).unwrap();
        assert!((v[0] - 0.14 / 4.25 * 2.0).abs() < 1e-9);
        assert!((v[1] - 0.12).abs() < 1e-9);
        // Above the player: falls toward it by 3.5% of the height difference.
        let v = pull([0.0, -2.0, 0.0], [0.0, 0.1, 0.0]).unwrap();
        assert!((v[1] - (0.1 - 0.07)).abs() < 1e-9);
        assert_eq!(max_input(), 1_000);
        // The old constants.
        assert_eq!((capacity(), use_per_second(), max_items()), (100_000, 1, 20));
        assert!((range() - 5.0).abs() < 1e-9);
        let list = config::list(k::MAGNET_BLACKLIST);
        assert!(blacklisted("ae2:fluix_crystal_seed", &list) && blacklisted("botania:livingrock", &list) && !blacklisted("minecraft:stone", &list));
    }
}
