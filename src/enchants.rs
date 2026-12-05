//! Ender IO's enchantments (base/enchantment): their definitions are data (`data/enderio/enchantment/*.json`, with
//! the vanilla tags that put them in the enchanting table, trades and loot); what the fork's data-driven effects
//! don't run is done here:
//! - Repellent (EnchantmentRepellent.onUserHurt): a player hurt by a living attacker, per worn chest, legs and feet
//!   piece, has `0.35 + 0.1 x level` chance to teleport the attacker up to `8 + 8 x level` blocks away.
//! - Withering (EnchantmentWitherArrow.onEntityDamaged): an arrow whose shooter holds a Withering bow gives Wither
//!   for 10 s. The fork runs a weapon's `post_attack` for melee only, not for arrows.
//! - Decay (EnchantmentWitherWeapon): the JSON's `post_attack` runs for a player's melee; a mob's melee is done here.
//! - Soulbound (HandlerSoulBound.onPlayerDeath): a dying player's soulbound stacks leave the drops and come back to
//!   the inventory once the player has respawned (unless keepInventory, where nothing drops).
//!
//! The damage hook can't write the world, so what it hears is queued and done on the next server tick.

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) const REPELLENT: &str = "enderio:repellent";
pub(crate) const SOULBOUND: &str = "enderio:soulbound";
pub(crate) const WITHER_ARROW: &str = "enderio:witherarrow";
pub(crate) const WITHER_WEAPON: &str = "enderio:witherweapon";

pub(crate) struct Hit {
    victim: u32,
    victim_kind: String,
    damage_type: String,
    causing: u32,
}

#[derive(Default)]
pub(crate) struct Queue {
    hits: Vec<Hit>,
    /// Soulbound stacks of dead players, by UUID; `ready` once they have respawned.
    /// The ticks since they respawned, -1 before.
    kept: HashMap<u128, (Vec<ItemStack>, i32)>,
    /// Soulbound stacks past the hotbar, inserted on later ticks (a just-respawned player takes no insert), and the
    /// ticks tried.
    overflow: HashMap<u128, (Vec<ItemStack>, i32)>,
}

static Q: Mutex<Option<Queue>> = Mutex::new(None);

/// `minecraft:wither`, requested while registering.
static WITHER: std::sync::OnceLock<EffectKey> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = WITHER.set(r.effect_key("minecraft:wither"));
}

fn q<T>(f: impl FnOnce(&mut Queue) -> T) -> T {
    let mut g = Q.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Queue::default))
}

/// A stack's level of `ench` (the `minecraft:enchantments` component, as a map or under `levels`).
pub(crate) fn level_of(stack: &ItemStack, ench: &str) -> i32 {
    let Some(Tag::Compound(c)) = component(stack, "minecraft:enchantments") else { return 0 };
    let map = match c.get(&js("levels")) {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    match map.get(&js(ench)) {
        Some(Tag::Int(n)) => *n,
        Some(Tag::Short(n)) => i32::from(*n),
        Some(Tag::Byte(n)) => i32::from(*n),
        _ => 0,
    }
}

/// EnchantmentRepellent.getChance: `chanceBase + chancePerLevel x level` (read when used).
pub(crate) fn repellent_chance(level: i32) -> f64 {
    config::f64(k::REPELLENT_CHANCE_BASE) + config::f64(k::REPELLENT_CHANCE_PER_LEVEL) * f64::from(level)
}

/// EnchantmentRepellent.getRange: `rangeBase + rangePerLevel x level`.
pub(crate) fn repellent_range(level: i32) -> f64 {
    config::f64(k::REPELLENT_RANGE_BASE) + config::f64(k::REPELLENT_RANGE_PER_LEVEL) * f64::from(level)
}

pub(crate) fn damage_post(event: &LivingDamagePostEvent<'_>) {
    let (Ok(victim), Ok(causing)) = (u32::try_from(event.entity), u32::try_from(event.source.causing)) else { return };
    // A mob's melee on a player comes with no causing entity: its last attacker is read on the tick.
    if causing == victim || (causing == 0 && event.kind != "minecraft:player") {
        return;
    }
    let hit = Hit { victim, victim_kind: event.kind.to_owned(), damage_type: event.source.damage_type.to_owned(), causing };
    q(|q| q.hits.push(hit));
}

fn wither(host: &mut dyn ServerHost, victim: LivingRef) {
    if let Some(key) = WITHER.get().copied() {
        let _ = victim.add_effect(host, &ActiveEffect::new(key, 200, 0, false, true, true));
    }
}

fn held(host: &dyn Host, who: LivingRef) -> Option<ItemStack> {
    who.with_equipment(host, EquipmentSlot::MainHand, |s| s.project()).flatten()
}

/// RandomTeleportUtil.teleportEntity: a random spot within `range` of the entity, tried a few times.
/// `safe` is Java's `dropToGround`: a safe teleport keeps the target at most 4 blocks below the start, an unsafe one
/// (a mob that lost the `repellent.safeMobsChanc` roll) may land anywhere in the vertical spread.
fn repel(host: &mut dyn ServerHost, attacker: LivingRef, range: f64, safe: bool) -> bool {
    let Some(at) = attacker.entity().position(&*host) else { return false };
    let Some(level) = attacker.entity().level(&*host) else { return false };
    for _ in 0..20 {
        let d = level_random(host, level, |r| [r.next_double() * 2.0 - 1.0, r.next_double() * 2.0 - 1.0, r.next_double() * 2.0 - 1.0]);
        let Some(d) = d else { return false };
        let y = at[1] + d[1] * range / 2.0;
        let to = [at[0] + d[0] * range, if safe { y.max(at[1] - 4.0) } else { y }, at[2] + d[2] * range];
        if attacker.random_teleport(host, to, None) {
            return true;
        }
    }
    false
}

fn handle_hit(host: &mut dyn ServerHost, h: Hit) {
    let Some(victim) = host.entity(h.victim).and_then(|e| host.living(e)) else { return };
    let attacker = match h.causing {
        0 => victim.last_attacker(&*host),
        id => host.entity(id),
    };
    let Some(attacker) = attacker.and_then(|e| host.living(e)) else { return };
    // Withering bows and Decay weapons of mobs.
    let wields = |host: &dyn Host, ench: &str| held(host, attacker).is_some_and(|s| level_of(&s, ench) > 0);
    let arrow = h.damage_type == "minecraft:arrow";
    let attacker_is_player = attacker.entity().kind(&*host).is_some_and(|k| k.id(&*host).is_some_and(|n| n.as_str() == "minecraft:player"));
    let arrow_on = arrow && config::bool(k::WITHERARROW_ENABLED) && wields(&*host, WITHER_ARROW);
    let weapon_on = h.damage_type == "minecraft:mob_attack" && !attacker_is_player && config::bool(k::WITHERWEAPON_ENABLED) && wields(&*host, WITHER_WEAPON);
    if arrow_on || weapon_on {
        wither(host, victim);
    }
    // Repellent on a player's armour.
    let debug = std::env::var_os("EIO_DEBUG_DATA").is_some();
    if debug {
        eprintln!("[eio] hit {} ({}) by {} via {}", h.victim, h.victim_kind, h.causing, h.damage_type);
    }
    if config::bool(k::REPELLENT_ENABLED) && h.victim_kind.trim_start_matches("minecraft:") == "player" {
        for slot in [EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet] {
            let Some(piece) = victim.with_equipment(&*host, slot, |s| s.project()).flatten() else { continue };
            let level = level_of(&piece, REPELLENT);
            if debug {
                eprintln!("[eio] repellent {slot:?} {} level {level} {:?}", sid(&piece), component(&piece, "minecraft:enchantments"));
            }
            if level <= 0 {
                continue;
            }
            let chance = repellent_chance(level);
            // server_tick runs in no level: the player's own level's random.
            let Some(level_ref) = victim.entity().level(&*host) else { return };
            let roll = level_random(host, level_ref, |r| r.next_float()).unwrap_or(1.0);
            if f64::from(roll) < chance {
                // Players are always teleported safely; mobs with `safeMobsChanc`.
                let safe = attacker_is_player || level_random(host, level_ref, |r| r.next_float()).unwrap_or(0.0) < config::f32(k::REPELLENT_SAFE_MOBS_CHANC);
                let moved = repel(host, attacker, repellent_range(level), safe);
                if debug {
                    eprintln!("[eio] repellent roll {roll} moved {moved}");
                }
                break;
            }
        }
    }
}

pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let hits = q(|q| std::mem::take(&mut q.hits));
    for h in hits {
        handle_hit(host, h);
    }
    overflow_tick(host);
    // A second after the respawn (the respawn event comes before the new player is in the level); a player seen
    // alive again counts as respawned too.
    let waiting: Vec<u128> = q(|q| q.kept.iter().filter(|(_, (_, t))| *t < 0).map(|(u, _)| *u).collect());
    for u in waiting {
        if host.player(u).is_some_and(|p| LivingRef::new(p.entity()).alive(&*host).unwrap_or(false)) {
            respawned(u);
        }
    }
    let ready: Vec<(u128, Vec<ItemStack>)> = q(|q| {
        for e in q.kept.values_mut().filter(|e| e.1 >= 0) {
            e.1 += 1;
        }
        let ids: Vec<u128> = q.kept.iter().filter(|(_, (_, t))| *t >= 20).map(|(u, _)| *u).collect();
        ids.into_iter().filter_map(|u| q.kept.remove(&u).map(|(s, _)| (u, s))).collect()
    });
    for (uuid, stacks) in ready {
        let alive = host.player(uuid).is_some_and(|p| LivingRef::new(p.entity()).alive(&*host).unwrap_or(false));
        if !alive {
            q(|q| q.kept.insert(uuid, (stacks, 0)));
            continue;
        }
        give_all(host, uuid, stacks);
    }
}

/// Inventory.add for a just-respawned player (whose inventory is empty: the rest dropped): stack `k` of the batch goes
/// into hotbar slot `k` as the held stack of that slot (the one write that takes then; an `ItemPlace` insert moves
/// nothing and slot reads lag), from the tenth into a main-inventory slot through `ItemPlace`, else dropped.
fn give_all(host: &mut dyn ServerHost, player: u128, stacks: Vec<ItemStack>) {
    let Some(p) = host.player(player) else { return };
    let living = LivingRef::new(p.entity());
    let before = p.selected_slot(&*host);
    for (k, stack) in stacks.into_iter().enumerate() {
        if k < 9 && p.set_selected_slot(host, k) {
            let _ = living.set_hand_item(host, Hand::Main, Some(stack));
            continue;
        }
        q(|q| q.overflow.entry(player).or_insert_with(|| (Vec::new(), 0)).0.push(stack));
    }
    if let Some(b) = before {
        let _ = p.set_selected_slot(host, b);
    }
}

/// The overflow, each tick: inserted into the player's inventory (ItemAccess.insert, hand first, then the slots);
/// after 40 ticks what still doesn't fit drops at the player. A player who left keeps theirs until they're back.
fn overflow_tick(host: &mut dyn ServerHost) {
    let all: Vec<(u128, (Vec<ItemStack>, i32))> = q(|q| q.overflow.drain().collect());
    for (player, (stacks, tries)) in all {
        let Some(p) = host.player(player) else {
            q(|q| q.overflow.insert(player, (stacks, tries)));
            continue;
        };
        let mut left = Vec::new();
        // The main inventory through the player's ENTITY_ITEMS (Capabilities.Item.ENTITY: vanilla's Inventory numbers,
        // 0..36): an `ItemPlace::PlayerSlot` insert into a just-respawned player moves nothing, this one does.
        let inv = p.entity().capability(&mut *host, &ENTITY_ITEMS, ());
        for stack in stacks {
            let r = ItemResource::of(&stack);
            let n = stack.count();
            let mut went = 0;
            for slot in std::iter::once(-1).chain(9..36) {
                if went >= n {
                    break;
                }
                if slot >= 0 && let Some(h) = inv.as_ref() {
                    went += host.transaction(|host, tx| Ok::<u32, ()>(h.insert_at(host, tx, slot as usize, &r, n - went).unwrap_or(0))).unwrap_or(0);
                    continue;
                }
                let place = if slot < 0 { ItemPlace::PlayerHand { player, hand: Hand::Main } } else { ItemPlace::PlayerSlot { player, slot } };
                went += host.transaction(|host, tx| Ok::<u32, ()>(place.insert(host, tx, &r, n - went).unwrap_or(0))).unwrap_or(0);
            }
            if let Some(rest) = with_count(&stack, n - went) {
                left.push(rest);
            }
        }
        if left.is_empty() {
            continue;
        }
        if tries >= 40 {
            for rest in left {
                let _ = p.drop_stack(host, rest, false);
            }
        } else {
            q(|q| q.overflow.insert(player, (left, tries + 1)));
        }
    }
}

pub(crate) fn drops(event: &mut LivingDropsEvent<'_>) {
    let Some(player) = event.player else { return };
    if !config::bool(k::SOULBOUND_ENABLED) {
        return;
    }
    let mut kept = Vec::new();
    event.drops.retain(|d| {
        if level_of(&d.stack, SOULBOUND) > 0 {
            kept.push(d.stack.clone());
            false
        } else {
            true
        }
    });
    if !kept.is_empty() {
        q(|q| q.kept.entry(player).or_insert_with(|| (Vec::new(), -1)).0.extend(kept));
    }
}

pub(crate) fn respawned(player: u128) {
    q(|q| {
        if let Some(e) = q.kept.get_mut(&player) {
            e.1 = 0;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repellent_defaults_match_java() {
        // The old constants: 0.35 + 0.1 x level, 8 + 8 x level blocks.
        assert!((repellent_chance(2) - 0.55).abs() < 1e-6);
        assert!((repellent_range(3) - 32.0).abs() < 1e-9);
        assert!(config::bool(k::SOULBOUND_ENABLED) && config::bool(k::WITHERARROW_ENABLED) && config::bool(k::WITHERWEAPON_ENABLED));
    }
}
