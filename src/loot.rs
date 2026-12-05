//! Loot and small items (base/loot/LootManager, base/item/spawner/BrokenSpawnerHandler, base/material/food
//! ItemEnderFood, base/item/eggs ItemOwlEgg / EntityOwlEgg, base/potion).
//!
//! - **Chest loot** (LootManager.injectTables, `lootGeneration` VANILLA): each of the ten vanilla chest tables gets a
//!   pool of 1 to 3 rolls of Ender IO's own `enderio:chests/<name>` (`loot_table_load`). 1.12's village blacksmith
//!   is 26.3's weaponsmith (`chests/village/village_weaponsmith`). The Fire Water bucket (5%) is in
//!   `enderio:chests/jungle_temple_dispenser`.
//! - **Broken spawner** (BrokenSpawnerHandler): a survival player breaking a vanilla spawner gets a broken spawner of
//!   its mob (`brokenSpawnerDropChance` 1.0), unless the mob is blacklisted for spawning (EntityDataRegistry); the
//!   spawner first works 0 to 6 times more (its delay set to 0, then updateSpawner: up to 4 mobs a time within 4
//!   blocks, at most 6 of them near).
//! - **Enderios** (EnderFood.ENDERIOS): 10 food, 0.8 saturation, the bowl back (the item's `minecraft:food`,
//!   `consumable` and `use_remainder`), and 30% of the time (`enderiosTeleportChance`) a random teleport of up to
//!   16 blocks (`enderiosTeleportRange`, RandomTeleportUtil.teleportEntity) after eating.
//! - **Owl Egg**: thrown as an egg (0.5 volume, the egg's throw sound); a hit does 0 damage; one in 8 would hatch an
//!   owl, which needs Ender IO Zoo, not on Sunrise: the thrower reads "No Owl found" on the action bar, as Java says
//!   when the zoo is missing. The egg breaks with its own item particles (the entity type's item).
//! - **Potions** (PotionConfusion, PotionFloating, PotionWithering): Confusion (nausea 900, long 2400), Rising
//!   (levitation 140, strong III 140, long 560), Decay (wither 900, long 2400), as potions, splash and lingering
//!   potions in the creative tab (no brewing recipes in Java). TODO(sunrise): a mod potion registry entry
//!   (`Registries.POTION`); until then they are vanilla potion items with the effects in `potion_contents` and Ender
//!   IO's names, so `/give` by potion id and tipped arrows of them don't exist.

use crate::config;
use crate::util::*;
use crate::world_fx::{rnd, rnd_gaussian, rnd_int};
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// LootManager.MC_TABLES: the vanilla table and Ender IO's table it injects.
pub(crate) const CHEST_TABLES: [(&str, &str); 10] = [
    ("minecraft:chests/simple_dungeon", "enderio:chests/simple_dungeon"),
    ("minecraft:chests/abandoned_mineshaft", "enderio:chests/abandoned_mineshaft"),
    ("minecraft:chests/nether_bridge", "enderio:chests/nether_bridge"),
    ("minecraft:chests/igloo_chest", "enderio:chests/igloo_chest"),
    ("minecraft:chests/jungle_temple_dispenser", "enderio:chests/jungle_temple_dispenser"),
    ("minecraft:chests/village/village_weaponsmith", "enderio:chests/village_blacksmith"),
    ("minecraft:chests/desert_pyramid", "enderio:chests/desert_pyramid"),
    ("minecraft:chests/jungle_temple", "enderio:chests/jungle_temple"),
    ("minecraft:chests/woodland_mansion", "enderio:chests/woodland_mansion"),
    ("minecraft:chests/end_city_treasure", "enderio:chests/end_city_treasure"),
];

const ENDERIOS: &str = "enderio:enderios";
const OWL_EGG: &str = "enderio:owl_egg";
const BROKEN_SPAWNER: &str = "enderio:broken_spawner";
/// ItemConfig.enderiosTeleportChance (0.3).
pub(crate) fn enderios_chance() -> f32 {
    config::f32(config::k::FOOD_ENDERIOS_TELEPORT_CHANCE)
}
/// ItemConfig.enderiosTeleportRange (16).
pub(crate) fn enderios_range() -> f64 {
    config::f64(config::k::FOOD_ENDERIOS_TELEPORT_RANGE)
}

/// `loot_table_load`: the injected pool (LootManager.injectTables: rolls 1 to 3, one entry, the Ender IO table).
/// PersonalConfig.lootGeneration: VANILLA injects; DISABLED and DEVELOPMENT (Java's test tables, not ported) don't.
pub(crate) fn loot_table_load(event: &mut LootTableLoadEvent<'_>) {
    if crate::config::is(crate::config::k::LOOT_GENERATION, "VANILLA") {
        inject(event.id, event.table);
    }
}

fn inject(id: &str, table: &mut serde_json::Value) {
    let Some((_, ours)) = CHEST_TABLES.iter().find(|(t, _)| *t == id) else { return };
    let pool = serde_json::json!({
        "rolls": {"type": "minecraft:uniform", "min": 1.0, "max": 3.0},
        "bonus_rolls": 0.0,
        "entries": [{"type": "minecraft:loot_table", "value": ours}]
    });
    if !table.is_object() {
        return;
    }
    let pools = table.as_object_mut().and_then(|o| {
        o.entry("pools").or_insert_with(|| serde_json::Value::Array(Vec::new()));
        o.get_mut("pools")
    });
    if let Some(serde_json::Value::Array(list)) = pools {
        list.push(pool);
    }
}

// ---- Broken spawner

#[derive(Default)]
struct State {
    /// BrokenSpawnerHandler.dropCache: (level, pos) -> the broken spawner to add to that break's drops.
    drops: HashMap<(String, Pos), ItemStack>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

/// The mob a vanilla spawner spawns (its `SpawnData.entity.id`).
pub(crate) fn spawner_mob(data: &Compound) -> Option<String> {
    gc(data, "SpawnData").and_then(|d| gc(d, "entity")).and_then(|e| gs(e, "id")).filter(|s| !s.is_empty())
}

/// BrokenSpawnerHandler.onBreakEvent: a survival player's break of a spawner (from `break_block`).
pub(crate) fn spawner_break(host: &mut dyn ServerHost, event: &BreakBlockEvent<'_>) {
    if host.block_state_string(event.state).is_none_or(|t| crate::redstone::block_of(&t) != "minecraft:spawner") {
        return;
    }
    let Some(p) = host.players().acting_player() else { return };
    if p.is_creative(&*host).unwrap_or(false) {
        return;
    }
    let Some(level) = p.entity().level(&*host) else { return };
    let dim = host.dimension().to_owned();
    let pos = event.pos;
    let Some(data) = host.block_entity(level, pos).and_then(|b| b.data(&*host)) else { return };
    // `Math.random() > brokenSpawnerDropChance`: no drop; a tool of `brokenSpawnerToolBlacklist` gives none either.
    if crate::world_fx::rnd_f64() > config::f64(config::k::BROKENSPAWNER_BROKEN_SPAWNER_DROP_CHANCE) {
        return;
    }
    let tool = LivingRef::new(p.entity()).with_equipment(&*host, EquipmentSlot::MainHand, |s| s.project()).flatten().map(|s| sid(&s).to_owned());
    if let Some(tool) = tool
        && crate::magnet::blacklisted(&tool, &config::list(config::k::BROKENSPAWNER_BROKEN_SPAWNER_TOOL_BLACKLIST))
    {
        return;
    }
    let Some(mob) = spawner_mob(&data) else { return };
    if crate::mobs::spawn_blacklisted(&*host, &mob) {
        return;
    }
    let Some(mut stack) = new_stack(BROKEN_SPAWNER, 1) else { return };
    let mut d = Compound::new();
    ss(&mut d, "entityId", &mob);
    set_custom_data(&mut stack, d);
    st(|s| s.drops.insert((dim, pos), stack));
    // `for (i = (int)(Math.random() * 7); i > 0; i--) { spawnDelay = 0; updateSpawner(); }`
    for _ in 0..rnd_int(7) {
        spawner_update(host, level, pos, &mob);
    }
}

/// MobSpawnerBaseLogic.updateSpawner with the delay at 0: `spawnCount` (4) tries within `spawnRange` (4), y -1 to
/// +1, stopping at `maxNearbyEntities` (6) of the mob in the box round the spawner.
fn spawner_update(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, mob: &str) {
    let c = centre(pos);
    for _ in 0..4 {
        let mut near = 0;
        let r = 4.0;
        let _ = level.visit_entities_in(&*host, [c[0] - r - 0.5, c[1] - 4.5, c[2] - r - 0.5], [c[0] + r + 0.5, c[1] + 4.5, c[2] + r + 0.5], &mut |e| {
            if e.kind(&*host).and_then(|k| k.id(&*host).map(|n| n.as_str() == mob)) == Some(true) {
                near += 1;
            }
            std::ops::ControlFlow::Continue(())
        });
        if near >= 6 {
            return;
        }
        let x = f64::from(pos[0]) + (rnd_f64_pair() * 4.0) + 0.5;
        let y = f64::from(pos[1] + rnd_int(3) - 1);
        let z = f64::from(pos[2]) + (rnd_f64_pair() * 4.0) + 0.5;
        // EntityLiving.getCanSpawnHere / isNotColliding: no blocks in the mob's place (a 0.6 x 1.95 standing box).
        if level.has_collisions(&*host, [x - 0.3, y, z - 0.3, x + 0.3, y + 1.95, z + 0.3]) != Some(false) {
            continue;
        }
        let _ = level.spawn_mob(host, mob, [x, y, z], SpawnReason::Spawner);
    }
}

/// `(rand.nextDouble() - rand.nextDouble())`.
fn rnd_f64_pair() -> f64 {
    crate::world_fx::rnd_f64() - crate::world_fx::rnd_f64()
}

/// onHarvestDropsEvent: the cached broken spawner joins the drops (from `block_drops`).
pub(crate) fn spawner_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    if level.state_block(event.state) != Some("minecraft:spawner") {
        return;
    }
    let key = (event.dimension.key().id().to_owned(), pa(event.pos));
    if let Some(stack) = st(|s| s.drops.remove(&key)) {
        let _ = event.drops.push(ItemDrop::new(stack, centre(key.1), [0.0; 3], 10));
    }
}

/// onServerTick: the cache is cleared every tick.
pub(crate) fn server_tick() {
    st(|s| s.drops.clear());
}

// ---- Enderios

/// RandomTeleportUtil.teleportEntity(world, player, true, false, range): 15 tries of a gaussian spot (y half as far,
/// above 1.1), the travel sound at both ends.
pub(crate) fn random_teleport(host: &mut dyn ServerHost, who: LivingRef, range: f64) -> bool {
    let e = who.entity();
    let Some(at) = e.position(&*host) else { return false };
    let Some(level) = e.level(&*host) else { return false };
    let orig_y = at[1].clamp(1.0, 255.0);
    for _ in 0..15 {
        let x = at[0] + rnd_gaussian() * range;
        let mut y = -1.0;
        while y < 1.1 {
            y = orig_y + rnd_gaussian() * (range / 2.0);
        }
        let z = at[2] + rnd_gaussian() * range;
        if y >= 2.0 && who.random_teleport(host, [x, y, z], None) {
            // SoundRegistry.TRAVEL_SOURCE_ITEM (the enderman's teleport in this port).
            level.play_sound(host, "minecraft:entity.enderman.teleport", at, SoundSource::Players, 1.0, 1.0, None);
            level.play_sound(host, "minecraft:entity.enderman.teleport", [x, y, z], SoundSource::Players, 1.0, 1.0, None);
            return true;
        }
    }
    false
}

/// ItemEnderFood.onFoodEaten (from `living_entity_use_item_finish`): the chance of a teleport.
pub(crate) fn eaten(host: &mut dyn ServerHost, entity: Option<i32>, stack: &ItemStack) {
    if sid(stack) != ENDERIOS || rnd() >= enderios_chance() {
        return;
    }
    let Some(e) = entity.and_then(|i| u32::try_from(i).ok()).and_then(|i| host.entity(i)) else { return };
    // Not a fake player (RandomTeleportUtil skips them).
    if let Some(u) = e.uuid(host)
        && host.player(u).and_then(|p| p.is_fake(&*host)).unwrap_or(false)
    {
        return;
    }
    if let Some(l) = host.living(e) {
        let _ = random_teleport(host, l, enderios_range());
    }
}

// ---- Owl egg

pub(crate) struct OwlEgg;

pub(crate) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(OWL_EGG);
    r.item_part(k, OwlEgg);
}

#[mod_api::sunrise_part]
impl ItemPart for OwlEgg {
    /// ItemOwlEgg.onItemRightClick.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Success) };
        let p = host.players().acting_player()?;
        let uuid = p.uuid();
        if !p.is_creative(&*host).unwrap_or(false) {
            let place = ItemPlace::PlayerHand { player: uuid, hand: event.hand };
            let res = ItemResource::of(event.stack);
            let _ = host.transaction(|host, tx| if place.extract(host, tx, &res, 1) == Ok(1) { Ok(()) } else { Err(()) });
        }
        if let (Some(level), Some(at)) = (p.level(&*host), p.entity().position(&*host)) {
            let _ = level.play_sound(host, "minecraft:entity.egg.throw", at, SoundSource::Blocks, 0.5, 0.4 / (rnd() * 0.4 + 0.8), None);
        }
        let kind = Identifier::parse(OWL_EGG).ok()?;
        let living = LivingRef::new(p.entity());
        let _ = host.spawn_projectile_from_rotation(living, &kind, event.stack, 0.0, 1.5, 1.0);
        Some(InteractionResult::Success)
    }
}

/// EntityOwlEgg.onImpact: one in 8 would be an owl; with no Ender IO Zoo the thrower is told.
pub(crate) fn projectile_impact(host: &mut dyn ServerHost, event: &ProjectileImpactEvent<'_>) {
    if event.kind != OWL_EGG || rnd_int(8) != 0 {
        return;
    }
    let Some(owner) = (event.owner != 0).then(|| host.entity(event.owner)).flatten() else { return };
    let Some(uuid) = owner.uuid(host) else { return };
    if let Some(p) = host.player(uuid) {
        let _ = p.action_bar(host, Text::translate("enderio.owlegg.no_owl", Vec::new()));
    }
}

// ---- Potions

/// (name, effect, [(prefix, ticks, amplifier)]) of each PotionType.
pub(crate) const POTIONS: [(&str, &str, &[(&str, i32, i32)]); 3] = [
    ("confusion", "minecraft:nausea", &[("", 900, 0), ("long_", 2400, 0)]),
    ("floating", "minecraft:levitation", &[("", 140, 0), ("strong_", 140, 2), ("long_", 560, 0)]),
    ("withering", "minecraft:wither", &[("", 900, 0), ("long_", 2400, 0)]),
];

fn potion_stack(item: &str, name: &str, effect: &str, ticks: i32, amplifier: i32) -> Option<ItemStack> {
    let mut s = new_stack(item, 1)?;
    let mut e = Compound::new();
    ss(&mut e, "id", effect);
    si(&mut e, "duration", ticks);
    e.insert(js("amplifier"), Tag::Byte(amplifier as i8));
    let mut contents = Compound::new();
    contents.insert(js("custom_effects"), Tag::List(vec![Tag::Compound(e)]));
    set_component(&mut s, "minecraft:potion_contents", Some(Tag::Compound(contents)));
    // PotionType's translation key: `<item>.effect.enderio.<name>` (potion, splash_potion, lingering_potion).
    let kind = item.trim_start_matches("minecraft:");
    let mut text = Compound::new();
    ss(&mut text, "translate", &format!("{kind}.effect.enderio.{name}"));
    set_component(&mut s, "minecraft:item_name", Some(Tag::Compound(text)));
    Some(s)
}

/// The potion types' items for the creative tabs (vanilla lists every PotionType's potion, splash and lingering
/// potion in the food and drinks tab).
pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "minecraft:food_and_drinks" {
        return;
    }
    ensure_ids(host);
    for item in ["minecraft:potion", "minecraft:splash_potion", "minecraft:lingering_potion"] {
        for (name, effect, forms) in POTIONS {
            for (_, ticks, amp) in forms.iter() {
                if let Some(s) = potion_stack(item, name, effect, *ticks, *amp) {
                    let _ = event.output.insert(CreativeTabPlacement::Last, s, CreativeTabVisibility::Both);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enderios_defaults_are_the_old_constants() {
        assert!((enderios_chance() - 0.3).abs() < 1e-6);
        assert!((enderios_range() - 16.0).abs() < 1e-9);
        assert!((config::f64(config::k::BROKENSPAWNER_BROKEN_SPAWNER_DROP_CHANCE) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn injection_pool() {
        let mut table = serde_json::json!({"type": "minecraft:chest", "pools": [{"rolls": 1, "entries": []}]});
        inject("minecraft:chests/simple_dungeon", &mut table);
        let pools = table["pools"].as_array().unwrap();
        assert_eq!(pools.len(), 2);
        assert_eq!(pools[1]["entries"][0]["value"], "enderio:chests/simple_dungeon");
        assert_eq!(pools[1]["rolls"]["max"], 3.0);
        let mut other = serde_json::json!({"pools": []});
        inject("minecraft:chests/stronghold_library", &mut other);
        assert!(other["pools"].as_array().unwrap().is_empty());
    }

    #[test]
    fn potion_numbers() {
        let f = POTIONS.iter().find(|p| p.0 == "floating").unwrap();
        assert_eq!(f.2, &[("", 140, 0), ("strong_", 140, 2), ("long_", 560, 0)]);
        assert_eq!(POTIONS.iter().map(|p| p.2.len()).sum::<usize>(), 7);
    }

    #[test]
    fn spawner_mob_id() {
        let mut e = Compound::new();
        ss(&mut e, "id", "minecraft:zombie");
        let mut sd = Compound::new();
        sc(&mut sd, "entity", e);
        let mut d = Compound::new();
        sc(&mut d, "SpawnData", sd);
        assert_eq!(spawner_mob(&d).as_deref(), Some("minecraft:zombie"));
        assert_eq!(spawner_mob(&Compound::new()), None);
    }
}
