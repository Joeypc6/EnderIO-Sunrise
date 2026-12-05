//! The Dark Steel and End Steel tools (ItemDarkSteelSword, SwordHandler, ItemDarkSteelPickaxe, ItemDarkSteelAxe,
//! ItemDarkSteelShears, ItemDarkSteelCrook, ItemDarkSteelHand, ItemDarkSteelTreetap, ItemDarkSteelBow,
//! ItemDarkSteelShield) and the tool upgrades' effects (ExplosiveUpgrade with PlayerAOEAttributeHandler and
//! ExplosiveTargets, DirectUpgrade, SpoonUpgrade, HoeUpgrade).
//!
//! Every block break is the server's: the tree, leaf crown and shears area harvests and the explosive area are worked
//! out at the break (`break_block`), each extra block destroyed with the tool for its drops and paid in energy.

use super::energy;
use super::*;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

// ---- Numbers (DarkSteelConfig): read from the config at each use, so a reload or a server sync is followed.

use crate::config::{self, k};

/// darkSteelSwordPowerUsePerHit.
pub(crate) fn sword_power_per_hit() -> i32 {
    config::i32(k::SWORD_POWER_USE_PER_HIT)
}
/// darkSteelSwordDamageBonusEmpowered1..5 (by Empowered level 0..4).
fn sword_damage(l: usize) -> f64 {
    config::f64(
        [k::SWORD_DAMAGE_BONUS_EMPOWERED1, k::SWORD_DAMAGE_BONUS_EMPOWERED2, k::SWORD_DAMAGE_BONUS_EMPOWERED3, k::SWORD_DAMAGE_BONUS_EMPOWERED4, k::SWORD_DAMAGE_BONUS_EMPOWERED5][l.min(4)],
    )
}
/// darkSteelSwordSpeedBonusEmpowered1..5.
fn sword_speed(l: usize) -> f64 {
    config::f64([k::SWORD_SPEED_BONUS_EMPOWERED1, k::SWORD_SPEED_BONUS_EMPOWERED2, k::SWORD_SPEED_BONUS_EMPOWERED3, k::SWORD_SPEED_BONUS_EMPOWERED4, k::SWORD_SPEED_BONUS_EMPOWERED5][l.min(4)])
}
/// darkSteelSwordEnderPearlDropChance and ...PerLooting.
fn pearl_chance() -> f64 {
    config::f64(k::SWORD_ENDER_PEARL_DROP_CHANCE)
}
fn pearl_chance_per_looting() -> f64 {
    config::f64(k::SWORD_ENDER_PEARL_DROP_CHANCE_PER_LOOTING)
}
/// pickPowerUseObsidian, pickEfficiencyObsidian, pickApplyObsidianEfficiencyAtHardness, pickEfficiencyBoostWhenPowered.
fn pick_obsidian_power() -> i32 {
    config::i32(k::PICKAXE_POWER_USE_OBSIDIAN)
}
fn pick_obsidian_efficiency() -> f32 {
    config::f32(k::PICKAXE_EFFICIENCY_OBSIDIAN)
}
fn pick_obsidian_hardness() -> f32 {
    config::f32(k::PICKAXE_OBSIDIAN_EFFICIENCY_AT_HARDNESS)
}
fn pick_efficiency_boost() -> f32 {
    config::f32(k::PICKAXE_EFFICIENCY_BOOST_WHEN_POWERED)
}
/// axePowerUsePerDamagePointMultiHarvest, axeSpeedPenaltyMultiHarvest, axeEfficiencyBoostWhenPowered, axeHarvestRadius,
/// axeHarvestHeight.
fn axe_multi_power() -> i32 {
    config::i32(k::AXE_POWER_USE_PER_DAMAGE_POINT_MULTI_HARVEST)
}
fn axe_speed_penalty() -> f32 {
    config::f32(k::AXE_SPEED_PENALTY_MULTI_HARVEST)
}
fn axe_efficiency_boost() -> f32 {
    config::f32(k::AXE_EFFICIENCY_BOOST_WHEN_POWERED)
}
fn harvest_radius() -> i32 {
    config::i32(k::AXE_HARVEST_RADIUS)
}
fn harvest_height() -> i32 {
    config::i32(k::AXE_HARVEST_HEIGHT)
}
/// crookEnergyPerDamageMulti, crookExtraDropsUnpowered, crookExtraDropsPowered.
fn crook_multi_power() -> i32 {
    config::i32(k::CROOK_ENERGY_PER_DAMAGE_MULTI)
}
fn crook_extra_unpowered() -> i32 {
    config::i32(k::CROOK_EXTRA_DROPS_UNPOWERED)
}
fn crook_extra_powered() -> i32 {
    config::i32(k::CROOK_EXTRA_DROPS_POWERED)
}
/// shearsPowerUsePerDamagePoint, shearsEfficiencyBoostWhenPowered, shearsBlockAreaBoostWhenPowered,
/// shearsEntityAreaBoostWhenPowered.
fn shears_power() -> i32 {
    config::i32(k::SHEARS_POWER_USE_PER_DAMAGE_POINT)
}
fn shears_efficiency() -> f32 {
    config::f32(k::SHEARS_EFFICIENCY_BOOST_WHEN_POWERED)
}
fn shears_block_area() -> i32 {
    config::i32(k::SHEARS_BLOCK_AREA_BOOST_WHEN_POWERED)
}
fn shears_entity_area() -> f64 {
    config::f64(k::SHEARS_ENTITY_AREA_BOOST_WHEN_POWERED)
}
/// explosiveUpgradeEnergyPerBlock, explosiveUpgradeDurabilityChance.
fn tnt_power() -> i32 {
    config::i32(k::EXPLOSIVE_ENERGY_PER_BLOCK)
}
fn tnt_wear_chance() -> f64 {
    config::f64(k::EXPLOSIVE_DURABILITY_CHANCE)
}
/// directEnergyCost.
fn direct_power() -> i32 {
    config::i32(k::DIRECT_ENERGY_COST)
}
/// bowPowerUsePerDraw, bowPowerUsePerHoldTick.
fn bow_power_per_draw() -> i32 {
    config::i32(k::BOW_ENERGY_USE_PER_DRAW)
}
fn bow_power_per_hold_tick() -> i32 {
    config::i32(k::BOW_ENERGY_USE_PER_HOLD_TICK)
}

/// One bow's draw times, forces, FOV multipliers and damage bonuses, by Empowered level + 1 (0 = unpowered).
struct BowKeys {
    draw: [&'static str; 6],
    force: [&'static str; 6],
    fov: [&'static str; 6],
    damage: [&'static str; 6],
}
const DARK_BOW: BowKeys = BowKeys {
    draw: [k::DARK_BOW_DRAW_SPEED_UNPOWERED, k::DARK_BOW_DRAW_SPEED1, k::DARK_BOW_DRAW_SPEED2, k::DARK_BOW_DRAW_SPEED3, k::DARK_BOW_DRAW_SPEED4, k::DARK_BOW_DRAW_SPEED5],
    force: [k::DARK_BOW_FORCE_UNPOWERED, k::DARK_BOW_FORCE1, k::DARK_BOW_FORCE2, k::DARK_BOW_FORCE3, k::DARK_BOW_FORCE4, k::DARK_BOW_FORCE5],
    fov: [k::DARK_BOW_FOV_UNPOWERED, k::DARK_BOW_FOV1, k::DARK_BOW_FOV2, k::DARK_BOW_FOV3, k::DARK_BOW_FOV4, k::DARK_BOW_FOV5],
    damage: [k::DARK_BOW_DAMAGE_UNPOWERED, k::DARK_BOW_DAMAGE1, k::DARK_BOW_DAMAGE2, k::DARK_BOW_DAMAGE3, k::DARK_BOW_DAMAGE4, k::DARK_BOW_DAMAGE5],
};
const END_BOW: BowKeys = BowKeys {
    draw: [k::END_BOW_DRAW_SPEED_UNPOWERED, k::END_BOW_DRAW_SPEED1, k::END_BOW_DRAW_SPEED2, k::END_BOW_DRAW_SPEED3, k::END_BOW_DRAW_SPEED4, k::END_BOW_DRAW_SPEED5],
    force: [k::END_BOW_FORCE_UNPOWERED, k::END_BOW_FORCE1, k::END_BOW_FORCE2, k::END_BOW_FORCE3, k::END_BOW_FORCE4, k::END_BOW_FORCE5],
    fov: [k::END_BOW_FOV_UNPOWERED, k::END_BOW_FOV1, k::END_BOW_FOV2, k::END_BOW_FOV3, k::END_BOW_FOV4, k::END_BOW_FOV5],
    damage: [k::END_BOW_DAMAGE_UNPOWERED, k::END_BOW_DAMAGE1, k::END_BOW_DAMAGE2, k::END_BOW_DAMAGE3, k::END_BOW_DAMAGE4, k::END_BOW_DAMAGE5],
};

/// The tool material's efficiency (EquipmentData: 8 for Dark Steel, 12 for End Steel).
fn efficiency(it: &DsItem) -> f32 {
    if it.tier >= 2 { 12.0 } else { 8.0 }
}

// ---- Server state

#[derive(Default)]
struct Server {
    /// hitByDarkSteelSword: the entities a powered sword hit can't teleport.
    hit: HashSet<u32>,
    /// A shot's force multiplier for the arrow the shooter's bow is about to spawn.
    shots: HashMap<u32, (f32, f64, i64)>,
    /// Direct: drops to put into a player's inventory at the next tick (player, stacks, where they fall otherwise).
    /// (player, stacks, where they fall otherwise, whether the main hand pays 100 energy a stack)
    direct: Vec<(u128, Vec<ItemStack>, [f64; 3], bool)>,
    /// The break that started the area work (the extra breaks don't start their own).
    busy: bool,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn sv<T>(f: impl FnOnce(&mut Server) -> T) -> T {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

fn main_hand(host: &dyn Host, p: PlayerRef) -> Option<ItemStack> {
    LivingRef::new(p.entity()).with_hand_item(host, Hand::Main, |s| s.project()).flatten()
}

fn held_ds(host: &dyn Host, p: PlayerRef) -> Option<(ItemStack, &'static DsItem)> {
    let s = main_hand(host, p)?;
    let it = item_of(&s)?;
    Some((s, it))
}

fn ident(s: &str) -> Option<Identifier> {
    Identifier::parse(s).ok()
}

fn block_id(host: &dyn Host, level: LevelRef, pos: Pos) -> String {
    level.block(host, pos).and_then(|b| b.id(host).map(str::to_owned)).unwrap_or_default()
}

fn in_block_tag(host: &dyn Host, level: LevelRef, pos: Pos, tag: &str) -> bool {
    let Some(b) = level.block(host, pos) else { return false };
    let tags = host.tags();
    ident(tag).and_then(|id| tags.key(&id)).is_some_and(|t| b.is_in_tag(tags, t.typed::<BlockKey>()) == Some(true))
}

fn hardness(host: &dyn Host, level: LevelRef, pos: Pos) -> f32 {
    level.block_state(host, pos).and_then(|s| host.block_states().destroy_speed(s)).unwrap_or(0.0)
}

pub(crate) fn enchant_level(s: &ItemStack, id: &str) -> i32 {
    let Some(Tag::Compound(c)) = component(s, "minecraft:enchantments") else { return 0 };
    let levels = match c.get(&js("levels")) {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    match levels.get(&js(id)) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Byte(v)) => i32::from(*v),
        Some(Tag::Short(v)) => i32::from(*v),
        _ => 0,
    }
}

// ---- Attribute modifiers (the sword's and the tools' base values, the Empowered attack bonus)

/// getAttributeModifiers: the sword's Empowered attack and speed bonus while it holds a hit's energy
/// (DarkSteelAttributeModifiers.getAttackDamage / getAttackSpeed).
pub(crate) fn attribute_modifiers(s: &ItemStack, m: &mut ItemAttributeModifiers) {
    let Some(it) = item_of(s) else { return };
    if it.kind == Kind::Shield {
        // The shield's toughness in either hand (its material's, Empowered while it holds energy). Its swim
        // penalty (SWIM_SPEED -50%) has no 26.3 attribute.
        let powered = energy_of(s) > 0;
        let toughness = armor::material(it.tier, powered).1;
        if let (Some(a), Some(id)) = (ident("minecraft:armor_toughness"), ident("enderio:shield_toughness")) {
            m.replace(a, AttributeModifier::new(id, toughness, AttributeOperation::AddValue), EquipmentSlotGroup::Hand);
        }
        return;
    }
    if it.kind != Kind::Sword {
        return;
    }
    let Some(h) = holder(s) else { return };
    if h.energy < sword_power_per_hit() {
        return;
    }
    let l = h.level.clamp(0, 4) as usize;
    if let (Some(a), Some(id)) = (ident("minecraft:attack_damage"), ident("enderio:empowered_attack")) {
        m.replace(a, AttributeModifier::new(id, sword_damage(l), AttributeOperation::AddValue), EquipmentSlotGroup::MainHand);
    }
    if let (Some(a), Some(id)) = (ident("minecraft:attack_speed"), ident("enderio:empowered_attack_speed")) {
        m.replace(a, AttributeModifier::new(id, sword_speed(l), AttributeOperation::AddValue), EquipmentSlotGroup::MainHand);
    }
}

/// The tool's `minecraft:tool` rules that follow its upgrades: the spoon makes the pickaxe a shovel as well
/// (getToolClasses with the spoon; canHarvestBlock snow).
pub(crate) fn upgrade_components(s: &mut ItemStack) {
    let Some(it) = item_of(s) else { return };
    if it.kind != Kind::Pickaxe {
        return;
    }
    let spoon = has_kind(s, U::Spoon);
    let v = spoon.then(|| {
        let rule = |blocks: &str, correct: Option<bool>, speed: Option<f32>| {
            let mut r = Compound::new();
            ss(&mut r, "blocks", blocks);
            if let Some(c) = correct {
                sb(&mut r, "correct_for_drops", c);
            }
            if let Some(sp) = speed {
                sf(&mut r, "speed", sp);
            }
            Tag::Compound(r)
        };
        let mut c = Compound::new();
        let rules = vec![
            rule("#minecraft:incorrect_for_netherite_tool", Some(false), None),
            rule("#minecraft:mineable/pickaxe", Some(true), Some(efficiency(it))),
            rule("#minecraft:mineable/shovel", Some(true), Some(efficiency(it))),
        ];
        c.insert(js("rules"), Tag::List(rules));
        sf(&mut c, "default_mining_speed", 1.0);
        si(&mut c, "damage_per_block", 1);
        Tag::Compound(c)
    });
    set_component(s, "minecraft:tool", v);
}

// ---- The sword (ItemDarkSteelSword.hitEntity, SwordHandler)

/// hitEntity: a sword holding a hit's energy spends it, and the mob can't teleport away (hitByDarkSteelSword).
pub(crate) fn hurt_enemy(host: &mut dyn ServerHost, event: &mut HurtEnemyEvent<'_>) {
    let Some(s) = event.stack.project() else { return };
    let Some(it) = item_of(&s) else { return };
    if it.kind != Kind::Sword {
        return;
    }
    let Some(p) = host.players().acting_player() else { return };
    if energy_of(&s) >= sword_power_per_hit() {
        armor::use_energy(host, p, EquipmentSlot::MainHand, sword_power_per_hit());
        sv(|st| st.hit.insert(event.entity));
    }
}

/// SwordHandler.onEnderTeleport.
pub(crate) fn ender_teleport(event: &EnderEntityTeleportEvent<'_>) -> bool {
    sv(|s| s.hit.contains(&event.entity))
}

/// The capacitor keys of SwordHandler.getSkullDropChance (capacitor.xml: base, then idx(1) keys).
pub(crate) mod skulls {
    /// (other, wither skeleton, enderman) bases of head_vanilla_chance*, head_chance*, head_empowered_chance*.
    pub const VANILLA: [f32; 3] = [50.0, 0.0, 50.0];
    pub const LOOTING: [f32; 3] = [50.0, 10.0, 50.0];
    pub const EMPOWERED: [f32; 3] = [20.0, 5.0, 30.0];
    /// idx(1)1:2:3:4:5:6.
    pub const LEVELS: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    /// head_tier_chance: idx(1)0:1:1.1:1.2:1.3:1.4.
    pub const TIER: [f32; 6] = [0.0, 1.0, 1.1, 1.2, 1.3, 1.4];
    /// head_fakeplayer_chance*: idx(1)1:0.5, read at 0 for a fake player and 1 for a player (as the code does;
    /// capacitor.xml's comment says the other way round).
    pub const FAKE: [f32; 2] = [1.0, 0.5];

    pub fn at(keys: &[f32], level: i32) -> f32 {
        keys[(level.max(0) as usize).min(keys.len() - 1)]
    }

    /// getSkullDropChance: (beheading + looting + empowered) x tier x fakeplayer / 1000. `sword` is the held Dark
    /// Steel sword's (tier, Empowered level when it holds a hit's energy); `kind` 0 other, 1 wither skeleton, 2
    /// enderman. (Tinkers' Beheading has no 26.3 port here: 0.)
    pub fn chance(kind: usize, looting: i32, sword: Option<(i32, Option<i32>)>, fake: bool) -> f64 {
        let fakeplayer = at(&FAKE, if fake { 0 } else { 1 });
        let (looting_v, empowered, tier) = match sword {
            Some((tier, powered)) => (
                LOOTING[kind] * at(&LEVELS, looting),
                EMPOWERED[kind] * powered.map_or(at(&LEVELS, 0), |l| at(&LEVELS, l + 1)),
                at(&TIER, tier),
            ),
            None => (VANILLA[kind] * at(&LEVELS, looting), 0.0, 1.0),
        };
        f64::from((looting_v + empowered) * tier * fakeplayer) / 1000.0
    }
}

/// The head a mob drops (getSkullForEntity): skeletons, wither skeletons, zombies (and their kinds that drop the
/// zombie's head), creepers, endermen (Ender IO's enderman skull).
fn skull_for(kind: &str) -> Option<&'static str> {
    match kind {
        "minecraft:skeleton" | "minecraft:stray" | "minecraft:bogged" => Some("minecraft:skeleton_skull"),
        "minecraft:wither_skeleton" => Some("minecraft:wither_skeleton_skull"),
        "minecraft:zombie" | "minecraft:husk" | "minecraft:zombie_villager" | "minecraft:drowned" => Some("minecraft:zombie_head"),
        "minecraft:creeper" => Some("minecraft:creeper_head"),
        "minecraft:enderman" => Some("enderio:enderman_head"),
        _ => None,
    }
}

/// SwordHandler.onEntityDrop: a head by the chance (with a Dark Steel sword in hand; the vanilla-chance case for any
/// other weapon is G2's skull work), and with the sword, ender pearls from endermen (1.05 and 0.5 a Looting level,
/// less those already dropped). DirectUpgrade.livingDropsEvent then takes the drops into the inventory.
pub(crate) fn living_drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    let killer = host.entity(event.source.causing.max(0) as u32).and_then(|e| e.uuid(host)).and_then(|u| host.player(u));
    let Some(p) = killer else { return };
    let Some((sword, it)) = held_ds(&*host, p).filter(|(_, it)| it.kind == Kind::Sword) else {
        direct_drops(host, p, event);
        return;
    };
    let at = host.entity(event.entity).and_then(|e| e.position(&*host)).unwrap_or([0.0; 3]);
    let looting = enchant_level(&sword, "minecraft:looting");
    let kind = match event.kind {
        "minecraft:wither_skeleton" => 1,
        "minecraft:enderman" => 2,
        _ => 0,
    };
    let fake = p.is_fake(&*host).unwrap_or(false);
    let powered = holder(&sword).filter(|h| h.energy >= sword_power_per_hit()).map(|h| h.level);
    let chance = skulls::chance(kind, looting, Some((it.tier, powered)), fake);
    let n = chance as i32 + i32::from(rand() < chance.fract());
    if n > 0
        && let Some(id) = skull_for(event.kind)
        && let Some(skull) = new_stack(id, n as u32)
        && !event.drops.iter().any(|d| sid(&d.stack) == id)
    {
        event.drops.push(ItemDrop::new(skull, at, [0.0; 3], 10));
    }
    if event.kind == "minecraft:enderman" {
        let pearls = pearl_count(looting, &mut rand);
        let existing: u32 = event.drops.iter().filter(|d| sid(&d.stack) == "minecraft:ender_pearl").map(|d| d.stack.count()).sum();
        let to_drop = pearls - existing as i32;
        if to_drop > 0
            && let Some(s) = new_stack("minecraft:ender_pearl", to_drop as u32)
        {
            event.drops.push(ItemDrop::new(s, at, [0.0; 3], 10));
        }
    }
    direct_drops(host, p, event);
}

/// The pearls an enderman drops for a Dark Steel sword: 1.05 (the whole ones, then the rest's chance), and as much
/// again for each Looting level at 0.5.
pub(crate) fn pearl_count(looting: i32, rand: &mut dyn FnMut() -> f64) -> i32 {
    let mut n = 0;
    let mut roll = |mut chance: f64| {
        while chance >= 1.0 {
            n += 1;
            chance -= 1.0;
        }
        if chance > 0.0 && rand() <= chance {
            n += 1;
        }
    };
    roll(pearl_chance());
    for _ in 0..looting {
        roll(pearl_chance_per_looting());
    }
    n
}

// ---- The Direct upgrade (DirectUpgrade)

fn direct_on(s: &ItemStack) -> bool {
    has_kind(s, U::Direct) && energy_of(s) > 0
}

/// livingDropsEvent: a mob killed with a Direct weapon in hand drops into the inventory, 100 energy a stack.
fn direct_drops(host: &mut dyn ServerHost, p: PlayerRef, event: &mut LivingDropsEvent<'_>) {
    if p.is_fake(&*host).unwrap_or(false) || !main_hand(&*host, p).is_some_and(|s| direct_on(&s)) {
        return;
    }
    let Some(uuid) = p.entity().uuid(host) else { return };
    let stacks: Vec<ItemStack> = event.drops.iter().map(|d| d.stack.clone()).collect();
    if stacks.is_empty() {
        return;
    }
    let at = host.entity(event.entity).and_then(|e| e.position(&*host)).unwrap_or([0.0; 3]);
    event.drops.clear();
    sv(|s| s.direct.push((uuid, stacks, at, true)));
}

/// blockDropEvent: a block broken with a Direct tool drops into the inventory, 100 energy a stack.
pub(crate) fn block_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(uuid) = event.breaker else { return };
    let Some(tool) = event.tool.as_ref().and_then(|t| t.project()) else { return };
    if !direct_on(&tool) {
        return;
    }
    let _ = level;
    let mut stacks = Vec::new();
    for d in event.drops.iter() {
        if let Some(s) = d.stack().and_then(|v| v.project()) {
            stacks.push(s);
        }
    }
    if stacks.is_empty() {
        return;
    }
    event.drops.clear();
    let p = pa(event.pos);
    sv(|s| s.direct.push((uuid, stacks, [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5], true)));
}

/// fakeItemPickup for the queued drops: what the inventory takes is paid for (a stack each); the rest falls where
/// it would have.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let queued = sv(|s| std::mem::take(&mut s.direct));
    for (uuid, stacks, at, charge) in queued {
        let Some(p) = host.player(uuid) else { continue };
        let mut picked = 0;
        for s in stacks {
            let before = s.count();
            let rest = p.give_stack(host, s.clone()).ok().flatten();
            if rest.as_ref().map_or(0, ItemStack::count) < before {
                picked += 1;
            }
            if let Some(r) = rest
                && let Some(level) = p.entity().level(&*host)
            {
                let _ = level.spawn_item(host, at[0], at[1], at[2], r, 10);
            }
        }
        if charge && picked > 0 {
            armor::use_energy(host, p, EquipmentSlot::MainHand, picked * direct_power());
        }
    }
    sv(|s| {
        s.hit.retain(|_| true);
        if s.hit.len() > 4096 {
            s.hit.clear();
        }
    });
}

/// DirectUpgrade.doDirect without the energy: Tinkers' enderpickup trait (TraitPickup) queues block drops here.
pub(crate) fn queue_direct(uuid: u128, stacks: Vec<ItemStack>, at: [f64; 3]) {
    sv(|s| s.direct.push((uuid, stacks, at, false)));
}

// ---- Break speed (getDestroySpeed and the tools' BreakSpeed handlers)

/// The materials' `miningLevel` (Dark Steel 4, End Steel 5: getHarvestLevel of the pickaxe and axe). 26.x tools end
/// at netherite (Java level 4), so a level of 4 or more is the item's own rules; a lower one takes away the blocks of
/// that level's `incorrect_for_*_tool` tag (0 wood, 1 stone, 2 iron, 3 diamond).
pub(crate) fn harvest_check(side: HostSide, event: &mut PlayerHarvestCheckEvent) {
    if !event.can_harvest {
        return;
    }
    let (host, p): (&dyn Host, Option<PlayerRef>) = match &side {
        HostSide::Server(h) => (&**h as &dyn Host, h.players().server_players().into_iter().find(|p| p.entity().id() == event.player)),
        HostSide::Client(h) => (&**h as &dyn Host, h.local_player().filter(|p| p.entity().id() == event.player)),
    };
    let Some(p) = p else { return };
    let Some((_, it)) = held_ds(host, p) else { return };
    if !matches!(it.kind, Kind::Pickaxe | Kind::Axe) {
        return;
    }
    let mining = config::int(if it.tier >= 2 { k::END_STEEL_MINING_LEVEL } else { k::DARK_STEEL_MINING_LEVEL });
    let tag = match mining {
        i64::MIN..=0 => "minecraft:incorrect_for_wooden_tool",
        1 => "minecraft:incorrect_for_stone_tool",
        2 => "minecraft:incorrect_for_iron_tool",
        3 => "minecraft:incorrect_for_diamond_tool",
        _ => return,
    };
    let Some(level) = p.entity().level(host) else { return };
    if in_block_tag(host, level, event.pos, tag) {
        event.can_harvest = false;
    }
}

pub(crate) fn break_speed(side: HostSide, event: &mut PlayerBreakSpeedEvent) {
    let (host, p): (&dyn Host, Option<PlayerRef>) = match &side {
        HostSide::Server(h) => (&**h as &dyn Host, h.players().server_players().into_iter().find(|p| p.entity().id() == event.player)),
        HostSide::Client(h) => (&**h as &dyn Host, h.local_player().filter(|p| p.entity().id() == event.player)),
    };
    let Some(p) = p else { return };
    let e = p.entity();
    let Some((s, it)) = held_ds(host, p) else { return };
    let Some(level) = e.level(host) else { return };
    let pos = event.pos;
    let energy = energy_of(&s);
    let powered = energy > 0;
    let eff = efficiency(it);
    match it.kind {
        Kind::Pickaxe => {
            let obsidian = energy > pick_obsidian_power()
                && (block_id(host, level, pos) == "minecraft:obsidian" || hardness(host, level, pos) >= pick_obsidian_hardness());
            if obsidian {
                event.new_speed = event.original_speed / eff.max(1.0) * (eff + pick_efficiency_boost() + pick_obsidian_efficiency());
            } else if powered && event.original_speed >= eff {
                event.new_speed = event.original_speed * (eff + pick_efficiency_boost()) / eff;
            } else if in_block_tag(host, level, pos, "c:glass_blocks") && event.original_speed < eff {
                // Material.GLASS: the pickaxe's full efficiency.
                event.new_speed = eff;
            }
        }
        Kind::Axe => {
            if !sneaking(host, p) && energy > axe_multi_power() && in_block_tag(host, level, pos, "minecraft:logs") {
                event.new_speed = event.original_speed / axe_speed_penalty();
            } else if in_block_tag(host, level, pos, "minecraft:leaves") {
                event.new_speed = 6.0;
            } else if powered && event.original_speed >= eff {
                event.new_speed = event.original_speed * (eff + axe_efficiency_boost()) / eff;
            }
        }
        Kind::Shears => {
            if event.original_speed > 2.0 && energy > shears_power() {
                event.new_speed = event.original_speed * shears_efficiency();
            }
        }
        Kind::Crook => {
            // getDestroySpeed: the material's efficiency on leaves, 1 on the rest.
            event.new_speed = if in_block_tag(host, level, pos, "minecraft:leaves") { eff } else { 1.0 };
        }
        _ => {}
    }
}

// ---- Breaks: obsidian, explosive area, trees, crowns, shears area

/// onBlockDestroyed / onBlockStartBreak of the tools, before the block goes.
pub(crate) fn break_block(host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) {
    if sv(|s| s.busy) {
        return;
    }
    let Some(p) = host.players().acting_player() else { return };
    let Some((s, it)) = held_ds(&*host, p) else { return };
    let Some(level) = p.entity().level(&*host) else { return };
    let pos = event.pos;
    sv(|st| st.busy = true);
    match it.kind {
        Kind::Pickaxe => {
            let energy = energy_of(&s);
            if hardness(&*host, level, pos) != 0.0
                && energy > pick_obsidian_power()
                && (block_id(&*host, level, pos) == "minecraft:obsidian" || hardness(&*host, level, pos) >= pick_obsidian_hardness())
            {
                armor::use_energy(host, p, EquipmentSlot::MainHand, pick_obsidian_power());
            }
            if !sneaking(&*host, p) && has_kind(&s, U::Tnt) && find(U::Tnt, 0).is_some_and(|u| active(&*host, p, u)) {
                explode(host, p, level, pos, &s);
            }
        }
        Kind::Axe => {
            if !sneaking(&*host, p) && energy::empowered_level(&s).is_some() && in_block_tag(&*host, level, pos, "minecraft:logs") {
                let wood = block_id(&*host, level, pos);
                let targets = tree(&*host, level, pos, &|h: &dyn Host, q: Pos| block_id(h, level, q) == wood || in_block_tag(h, level, q, "minecraft:leaves"));
                multi_harvest(host, p, level, pos, targets, axe_multi_power(), |h, q| in_block_tag(h, level, q, "minecraft:logs"));
            }
        }
        Kind::Crook => {
            if !sneaking(&*host, p) && energy::empowered_level(&s).is_some() && in_block_tag(&*host, level, pos, "minecraft:leaves") {
                let targets = tree(&*host, level, pos, &|h: &dyn Host, q: Pos| in_block_tag(h, level, q, "minecraft:leaves"));
                multi_harvest(host, p, level, pos, targets, crook_multi_power(), |_, _| true);
            }
            if in_block_tag(&*host, level, pos, "minecraft:leaves") && enchant_level(&s, "minecraft:silk_touch") == 0 {
                crook_extra(host, p, level, pos, &s);
            }
        }
        Kind::Shears => shear_area(host, p, level, pos, &s),
        _ => {}
    }
    sv(|st| st.busy = false);
}

/// TreeHarvester with Axe/CrookHarvestingTarget: the blocks joined to `start` (the 26 around each), within 12 to
/// the side and 30 up.
fn tree(host: &dyn Host, level: LevelRef, start: Pos, target: &dyn Fn(&dyn Host, Pos) -> bool) -> Vec<Pos> {
    let mut out = vec![start];
    let mut seen: HashSet<Pos> = HashSet::from([start]);
    let mut next: VecDeque<Pos> = VecDeque::from([start]);
    let inside = |q: Pos| (q[0] - start[0]).abs() <= harvest_radius() && (q[2] - start[2]).abs() <= harvest_radius() && q[1] >= start[1] && q[1] <= start[1] + harvest_height();
    while let Some(c) = next.pop_front() {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let q = [c[0] + dx, c[1] + dy, c[2] + dz];
                    if !inside(q) || !seen.insert(q) {
                        continue;
                    }
                    if target(host, q) {
                        out.push(q);
                        next.push_back(q);
                    }
                }
            }
        }
        if out.len() > 4096 {
            break;
        }
    }
    out
}

fn dist2(a: Pos, b: Pos) -> i64 {
    (0..3).map(|i| i64::from(a[i] - b[i]).pow(2)).sum()
}

/// doMultiHarvest over the found blocks, nearest first, while the energy pays for `counts` blocks (logs, or every
/// leaf): each destroyed with its drops (no tool wear: Java's removal is no tool use).
fn multi_harvest(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, origin: Pos, mut targets: Vec<Pos>, cost: i32, counts: impl Fn(&dyn Host, Pos) -> bool) {
    targets.sort_by_key(|q| dist2(*q, origin));
    let stored = main_hand(&*host, p).map_or(0, |s| energy_of(&s));
    let max = if cost > 0 { stored / cost } else { i32::MAX };
    let mut used = 0;
    for q in targets {
        if used >= max {
            break;
        }
        if q == origin {
            // The broken block itself goes the vanilla way.
            if counts(&*host, q) {
                used += 1;
                armor::use_energy(host, p, EquipmentSlot::MainHand, cost);
            }
            continue;
        }
        let pays = counts(&*host, q);
        let tool = main_hand(&*host, p);
        if level.destroy_block(host, q, true, tool.as_ref(), Some(p.entity()), false).ok().flatten().is_some() && pays {
            used += 1;
            armor::use_energy(host, p, EquipmentSlot::MainHand, cost);
        }
    }
}

/// ItemDarkSteelCrook.onHarvest: leaves broken with the crook drop again, 3 more rolls (5 powered).
fn crook_extra(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, pos: Pos, s: &ItemStack) {
    let loops = if energy_of(s) > 1 { crook_extra_powered() } else { crook_extra_unpowered() };
    let id = block_id(&*host, level, pos);
    let Some((ns, path)) = id.split_once(':') else { return };
    let table = format!("{ns}:blocks/{path}");
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    for _ in 0..loops {
        let Ok(Some(drops)) = level.roll_loot(host, &table, at, Some(s), Some(p.entity())) else { break };
        for d in drops {
            let _ = level.spawn_item(host, at[0], at[1], at[2], d, 10);
        }
    }
}

/// ItemDarkSteelShears.onBlockStartBreak: with power, every shearable block within 4 (leaves, vines, grass, webs,
/// tripwire...: what the shears' tool rules or the `minecraft:leaves` tag name), nearest first, while the energy
/// pays 250 a block; each is sheared with the shears (their drops, their wear).
fn shear_area(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, pos: Pos, s: &ItemStack) {
    let stored = energy_of(s);
    if stored < shears_power() {
        return;
    }
    let mut targets = Vec::new();
    let r = shears_block_area();
    for dx in -r..=r {
        for dy in -r..=r {
            for dz in -r..=r {
                let q = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                if q != pos && shearable(&*host, level, q) {
                    targets.push(q);
                }
            }
        }
    }
    targets.sort_by_key(|q| dist2(*q, pos));
    let max = (stored / shears_power()) as usize;
    for q in targets.into_iter().take(max.saturating_sub(1)) {
        let tool = main_hand(&*host, p);
        if level.destroy_block(host, q, true, tool.as_ref(), Some(p.entity()), false).ok().flatten().is_some() {
            let _ = LivingRef::new(p.entity()).hurt_and_break(host, EquipmentSlot::MainHand, 1);
        }
    }
}

/// IShearable blocks and the tripwire.
fn shearable(host: &dyn Host, level: LevelRef, q: Pos) -> bool {
    let id = block_id(host, level, q);
    in_block_tag(host, level, q, "minecraft:leaves")
        || in_block_tag(host, level, q, "minecraft:wool")
        || matches!(
            id.as_str(),
            "minecraft:short_grass" | "minecraft:tall_grass" | "minecraft:fern" | "minecraft:large_fern" | "minecraft:dead_bush"
                | "minecraft:vine" | "minecraft:cobweb" | "minecraft:tripwire" | "minecraft:seagrass" | "minecraft:tall_seagrass"
                | "minecraft:glow_lichen" | "minecraft:hanging_roots" | "minecraft:nether_sprouts" | "minecraft:twisting_vines"
                | "minecraft:weeping_vines" | "minecraft:short_dry_grass" | "minecraft:tall_dry_grass" | "minecraft:bush"
        )
}

/// ItemDarkSteelShears.itemInteractionForEntity: with power, every shearable mob within 5 of the one clicked is
/// sheared too, nearest first, 250 energy each (Sunrise's fake player shears them with a copy of the shears; the
/// real shears take the wear).
pub(crate) fn shear_mobs(host: &mut dyn ServerHost, p: PlayerRef, target: u32, s: &ItemStack) {
    let stored = energy_of(s);
    if stored < shears_power() {
        return;
    }
    let Some(t) = host.entity(target) else { return };
    let Some(level) = t.level(&*host) else { return };
    let Some(c) = t.position(&*host) else { return };
    let r = shears_entity_area();
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, [c[0] - r, c[1] - r, c[2] - r], [c[0] + r, c[1] + r, c[2] + r], &mut |e| {
        if e != t {
            found.push(e);
        }
        std::ops::ControlFlow::Continue(())
    });
    let sheep_like = |host: &dyn Host, e: EntityRef| {
        let k = e.kind(host).and_then(|k| k.id(host).map(|n| n.as_str().to_owned())).unwrap_or_default();
        matches!(k.as_str(), "minecraft:sheep" | "minecraft:mooshroom" | "minecraft:snow_golem" | "minecraft:bogged")
    };
    found.retain(|e| sheep_like(&*host, *e));
    found.sort_by(|a, b| {
        let da = a.distance_to_sqr(&*host, c).unwrap_or(f64::MAX);
        let db = b.distance_to_sqr(&*host, c).unwrap_or(f64::MAX);
        da.total_cmp(&db)
    });
    let max = (stored / shears_power()) as usize;
    let Some(fake) = host.fake_player(level, SHEARS_FAKE_UUID, "[Dark Shears]") else { return };
    let eye = p.entity().eye_position(&*host).unwrap_or(c);
    for e in found.into_iter().take(max.saturating_sub(1)) {
        let setup = PlayerActionSetup::new(Some(s.clone()), eye, 0.0, 0.0, false);
        let done = fake.perform_action_scoped(host, PlayerAction::InteractOn { hand: Hand::Main, target: e, location: [0.0, 0.5, 0.0] }, setup);
        if done.is_ok() {
            let _ = LivingRef::new(p.entity()).hurt_and_break(host, EquipmentSlot::MainHand, 1);
        }
    }
}

const SHEARS_FAKE_UUID: u128 = 0x6e6f_7468_6572_5f64_6172_6b5f_7368_7273;

// ---- The explosive upgrade (ExplosiveUpgrade, PlayerAOEAttributeHandler, ExplosiveTargets)

/// (xz, y, xyz): addAttributeModifiers' sizes for the variant and carpet / depth.
pub(crate) fn aoe(variant: i32, carpet: bool, depth: bool) -> (i32, i32, i32) {
    match (carpet, depth) {
        (true, true) => (variant, variant + 2, 0),
        (true, false) => (variant + 2, 0, 0),
        (false, true) => (1, variant + 3, 0),
        (false, false) => (0, 0, variant + 1),
    }
}

/// expandBBbyAOE: the box (min, max inclusive) around `pos` for the face hit, raised so its bottom is the
/// player's feet' block when it would start at them ("shift").
pub(crate) fn aoe_box(pos: Pos, face: Direction, (xz, y, xyz): (i32, i32, i32), feet_y: i32) -> (Pos, Pos) {
    let mut min = pos;
    let mut max = pos;
    let grow = |min: &mut Pos, max: &mut Pos, d: [i32; 3]| {
        for i in 0..3 {
            min[i] -= d[i];
            max[i] += d[i];
        }
    };
    let expand_dir = |min: &mut Pos, max: &mut Pos, axis: usize, by: i32| {
        if by < 0 { min[axis] += by } else { max[axis] += by }
    };
    match face {
        Direction::Down => {
            grow(&mut min, &mut max, [xz, 0, xz]);
            expand_dir(&mut min, &mut max, 1, y);
        }
        Direction::Up => {
            grow(&mut min, &mut max, [xz, 0, xz]);
            expand_dir(&mut min, &mut max, 1, -y);
        }
        _ => {
            match face {
                Direction::East => {
                    grow(&mut min, &mut max, [0, xz, xz]);
                    expand_dir(&mut min, &mut max, 0, -y);
                }
                Direction::West => {
                    grow(&mut min, &mut max, [0, xz, xz]);
                    expand_dir(&mut min, &mut max, 0, y);
                }
                Direction::North => {
                    grow(&mut min, &mut max, [xz, xz, 0]);
                    expand_dir(&mut min, &mut max, 2, y);
                }
                _ => {
                    grow(&mut min, &mut max, [xz, xz, 0]);
                    expand_dir(&mut min, &mut max, 2, -y);
                }
            }
            grow(&mut min, &mut max, [xyz, xyz, xyz]);
            // BlockCoord.get(player).up().getY() == bb.minY: the box would start at the player's head height.
            if feet_y + 1 == min[1] {
                let shift = xz + xyz - 1;
                min[1] += shift;
                max[1] += shift;
            }
            return (min, max);
        }
    }
    grow(&mut min, &mut max, [xyz, xyz, xyz]);
    (min, max)
}

/// ExplosiveTargets (explosiveUpgradeTargets: DEFAULT, NO_INVENTORY, CUSTOM, DEFAULT_AND_CUSTOM, ALL), with the
/// explosiveUpgradeCustomStone / ...CustomDirt lists (block ids; a Things entry), read at each use. `has_entity` is
/// whether the block has a block entity (NO_INVENTORY: `!hasTileEntity`).
fn explosive_matches(id: &str, spoon: bool, has_entity: impl FnOnce() -> bool) -> bool {
    let mode = config::text(k::EXPLOSIVE_TARGETS);
    let custom = |id: &str, spoon: bool| {
        let has = |key: &str| config::list(key).iter().any(|e| e.trim() == id);
        has(k::EXPLOSIVE_CUSTOM_STONE) || (spoon && has(k::EXPLOSIVE_CUSTOM_DIRT))
    };
    match mode.trim().to_ascii_uppercase().as_str() {
        "NO_INVENTORY" => !has_entity(),
        "CUSTOM" => custom(id, spoon),
        "DEFAULT_AND_CUSTOM" => explosive_target(id, spoon) || custom(id, spoon),
        "ALL" => true,
        _ => explosive_target(id, spoon),
    }
}

/// ExplosiveTargets.DEFAULT: the stones, and with the spoon the dirts.
fn explosive_target(id: &str, spoon: bool) -> bool {
    const STONES: [&str; 24] = [
        "minecraft:stone", "minecraft:cobblestone", "minecraft:netherrack", "minecraft:sandstone", "minecraft:mossy_cobblestone",
        "minecraft:stone_bricks", "minecraft:red_sandstone", "minecraft:end_stone_bricks", "minecraft:end_stone", "minecraft:obsidian",
        "minecraft:infested_stone", "minecraft:packed_ice", "minecraft:nether_bricks", "minecraft:red_nether_bricks", "minecraft:prismarine",
        "minecraft:terracotta", "minecraft:diorite", "minecraft:andesite", "minecraft:granite", "minecraft:deepslate",
        "minecraft:cobbled_deepslate", "minecraft:tuff", "minecraft:blackstone", "minecraft:basalt",
    ];
    const DIRTS: [&str; 10] = [
        "minecraft:dirt", "minecraft:gravel", "minecraft:grass_block", "minecraft:soul_sand", "minecraft:mycelium",
        "minecraft:dirt_path", "minecraft:farmland", "minecraft:clay", "minecraft:sand", "minecraft:coarse_dirt",
    ];
    STONES.contains(&id) || (spoon && DIRTS.contains(&id))
}

/// doExplosiveAction: the area's blocks that are targets, no harder than the one mined and harvestable, broken with
/// the pickaxe's drops while the energy lasts (20 a block), with a 30% chance of a wear each; smoke where they were.
fn explode(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, pos: Pos, s: &ItemStack) {
    let Some(variant) = level_of(s, U::Tnt) else { return };
    let sizes = aoe(variant, has_kind(s, U::Carpet), has_kind(s, U::Depth));
    let Some(hit) = p.entity().pick(&*host, 6.0, false).filter(|h| !h.miss && h.block == pos) else { return };
    let face = face_dir(hit.face);
    let feet_y = p.entity().block_position(&*host).map_or(pos[1], |b| b[1]);
    let (min, max) = aoe_box(pos, face, sizes, feet_y);
    let reference = hardness(&*host, level, pos);
    let spoon = has_kind(s, U::Spoon);
    let mut done = false;
    let mut smoke = Vec::new();
    'all: for x in min[0]..=max[0] {
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                let q = [x, y, z];
                if q == pos {
                    continue;
                }
                let Some(tool) = main_hand(&*host, p) else { break 'all };
                if energy_of(&tool) < tnt_power() {
                    break 'all;
                }
                let id = block_id(&*host, level, q);
                let h = hardness(&*host, level, q);
                let h = if h >= 0.0 { h } else { f32::MAX };
                if !explosive_matches(&id, spoon, || host.block_entity(level, q).is_some()) || reference < h {
                    continue;
                }
                let Some(state) = level.block_state(&*host, q) else { continue };
                if !p.has_correct_tool_for_drops(host, level, q, state).unwrap_or(false) {
                    continue;
                }
                if level.destroy_block(host, q, true, Some(&tool), Some(p.entity()), false).ok().flatten().is_none() {
                    continue;
                }
                armor::use_energy(host, p, EquipmentSlot::MainHand, tnt_power());
                if rand() < tnt_wear_chance() {
                    let _ = LivingRef::new(p.entity()).hurt_and_break(host, EquipmentSlot::MainHand, 1);
                }
                done = true;
                if rand() < 0.3 {
                    smoke.push((q, true));
                } else if rand() < 0.5 {
                    smoke.push((q, false));
                }
            }
        }
    }
    if done {
        particles(host, level, pos, &smoke);
    }
}

static PARTICLES: std::sync::OnceLock<(ParticleKey, ParticleKey, ParticleKey)> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = PARTICLES.set((r.particle_key("minecraft:poof"), r.particle_key("minecraft:smoke"), r.particle_key("minecraft:explosion")));
}

/// PacketSpawnParticles: EXPLOSION_NORMAL (poof) and SMOKE_NORMAL at the broken blocks, EXPLOSION_LARGE at the mined one.
fn particles(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, at: &[(Pos, bool)]) {
    let Some((poof, smoke, big)) = PARTICLES.get().copied() else { return };
    for (q, explosion) in at {
        let c = [f64::from(q[0]) + 0.5, f64::from(q[1]) + 0.5, f64::from(q[2]) + 0.5];
        if *explosion {
            let _ = level.send_particles(host, &ParticleOptions::simple(poof), None, c, [0.3; 3], 0.0, 1);
        }
        let _ = level.send_particles(host, &ParticleOptions::simple(smoke), None, c, [0.3; 3], 0.0, 1);
    }
    let c = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let _ = level.send_particles(host, &ParticleOptions::simple(big), None, c, [0.0; 3], 0.0, 1);
}

fn face_dir(f: BlockFace) -> Direction {
    match f {
        BlockFace::Down => Direction::Down,
        BlockFace::Up => Direction::Up,
        BlockFace::North => Direction::North,
        BlockFace::South => Direction::South,
        BlockFace::West => Direction::West,
        _ => Direction::East,
    }
}

/// PlayerAOEAttributeHandler.onHighlight: the area the explosive will take, outlined around the looked-at block
/// (a translucent red box; Java draws its edges).
pub(crate) fn draw_aoe(host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    let Some(p) = host.local_player() else { return };
    if sneaking(host, p) {
        return;
    }
    let Some((s, _)) = held_ds(host, p) else { return };
    let Some(variant) = level_of(&s, U::Tnt) else { return };
    if !find(U::Tnt, 0).is_some_and(|u| client_active(p.entity().id() as i32, u)) {
        return;
    }
    let Some(hit) = p.entity().pick(host, 5.0, false).filter(|h| !h.miss) else { return };
    let feet_y = p.entity().block_position(host).map_or(hit.block[1], |b| b[1]);
    let (min, max) = aoe_box(hit.block, face_dir(hit.face), aoe(variant, has_kind(&s, U::Carpet), has_kind(&s, U::Depth)), feet_y);
    let e = 0.002;
    let (x0, y0, z0) = (f64::from(min[0]) - e, f64::from(min[1]) - e, f64::from(min[2]) - e);
    let (x1, y1, z1) = (f64::from(max[0] + 1) + e, f64::from(max[1] + 1) + e, f64::from(max[2] + 1) + e);
    let argb = 0x1A40_0000;
    let faces = [
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ];
    let quads: Vec<WorldQuad> = faces.into_iter().map(|f| WorldQuad::new(f, argb, WorldDepth::Tested)).collect();
    let _ = event.draw.quads(&quads);
}

// ---- Use on a block: the spoon's paths, the fork's (hoe) tilling

/// ItemDarkSteelPickaxe.onItemUse (the spoon makes a path of grass) and ItemDarkSteelAxe / Crook.onItemUse (the fork
/// tills grass, paths and dirt; coarse dirt becomes dirt).
pub(crate) fn use_on(host: &mut dyn ServerHost, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
    let it = item_of(event.stack)?;
    let p = host.player(event.player)?;
    let level = p.entity().level(&*host)?;
    let pos = event.pos;
    if event.face == [0, -1, 0] {
        return None;
    }
    let above = [pos[0], pos[1] + 1, pos[2]];
    let air_above = block_id(&*host, level, above) == "minecraft:air";
    let id = block_id(&*host, level, pos);
    let (to, sound) = match it.kind {
        Kind::Pickaxe if has_kind(event.stack, U::Spoon) && config::bool(k::SPOON_ENABLE_PATH_MAKING) && air_above && id == "minecraft:grass_block" => ("minecraft:dirt_path", "minecraft:item.shovel.flatten"),
        Kind::Axe | Kind::Crook if has_kind(event.stack, U::Hoe) && air_above => match id.as_str() {
            "minecraft:grass_block" | "minecraft:dirt_path" | "minecraft:dirt" => ("minecraft:farmland", "minecraft:item.hoe.till"),
            "minecraft:coarse_dirt" => ("minecraft:dirt", "minecraft:item.hoe.till"),
            _ => return None,
        },
        _ => return None,
    };
    if !p.may_use_item_at(&*host, pos, face_of(event.face), event.stack).unwrap_or(true) {
        return None;
    }
    let state = host.block_state_id(to)?;
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    let _ = level.play_sound(host, sound, at, SoundSource::Blocks, 1.0, 1.0, None);
    let _ = level.set_block(host, pos, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    let _ = LivingRef::new(p.entity()).hurt_and_break(host, if event.hand == Hand::Main { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand }, 1);
    Some(InteractionResult::SuccessServer)
}

fn face_of(n: [i32; 3]) -> BlockFace {
    match n {
        [0, -1, 0] => BlockFace::Down,
        [0, 1, 0] => BlockFace::Up,
        [0, 0, -1] => BlockFace::North,
        [0, 0, 1] => BlockFace::South,
        [-1, 0, 0] => BlockFace::West,
        _ => BlockFace::East,
    }
}

// ---- The bow (ItemDarkSteelBow)

fn bow_keys(it: &DsItem) -> &'static BowKeys {
    if it.tier >= 2 { &END_BOW } else { &DARK_BOW }
}
impl BowKeys {
    fn draw_time(&self, i: usize) -> i32 {
        config::i32(self.draw[i]).max(1)
    }
    fn force(&self, i: usize) -> f32 {
        config::f32(self.force[i])
    }
    fn fov(&self, i: usize) -> f32 {
        config::f32(self.fov[i])
    }
    fn damage(&self, i: usize) -> f64 {
        config::f64(self.damage[i])
    }
}

/// The index into the bow's tables: the Empowered level + 1 while it holds a draw's energy, else 0 (getDrawTime).
fn bow_index(s: &ItemStack) -> usize {
    holder(s).filter(|h| h.energy >= bow_power_per_draw()).map_or(0, |h| (h.level + 1).clamp(0, 5) as usize)
}

/// getRequiredPower: 750 for a full draw (its share for less), 5 a tick held past it.
pub(crate) fn bow_power(draw: i32, draw_time: i32) -> i32 {
    if draw <= 0 {
        return 0;
    }
    let ratio = (draw as f32 / draw_time as f32).min(1.0);
    let mut p = (bow_power_per_draw() as f32 * ratio).ceil() as i32;
    if draw > draw_time {
        p += (draw - draw_time) * bow_power_per_hold_tick();
    }
    p
}

/// onPlayerStoppedUsing's draw: the charge on the bow's own draw time (vanilla's power is charge / 20), the force
/// kept for the arrow it spawns, the energy paid.
pub(crate) fn arrow_loose(host: &mut dyn ServerHost, event: &mut ArrowLooseEvent<'_>) {
    let Some(it) = item_of(event.stack).filter(|i| i.kind == Kind::Bow) else { return };
    let keys = bow_keys(it);
    let i = bow_index(event.stack);
    let draw_time = keys.draw_time(i);
    let held = event.charge;
    event.charge = ((held as f32) * 20.0 / draw_time as f32).round() as i32;
    let Some(p) = host.players().acting_player() else { return };
    let now = p.entity().level(&*host).and_then(|l| l.game_time(&*host)).unwrap_or(0);
    sv(|s| s.shots.insert(p.entity().id(), (keys.force(i), keys.damage(i), now)));
    if holder(event.stack).is_some() && !p.is_creative(&*host).unwrap_or(false) {
        let hand = LivingRef::new(p.entity()).used_item_hand(&*host).unwrap_or(Hand::Main);
        let slot = if hand == Hand::Main { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand };
        let cost = bow_power(held, draw_time);
        if let Some(uuid) = p.entity().uuid(host)
            && let Some(place) = energy::place_of(&*host, p, uuid, slot)
        {
            energy::edit_place(host, &place, |st| {
                if let Some(mut h) = holder(st) {
                    h.energy = (h.energy - cost).max(0);
                    energy::write(st, &h);
                }
            });
        }
    }
}

/// setAim(..., drawRatio * 3 * force): the arrow the Dark bow just loosed flies `force` times as fast.
pub(crate) fn arrow_joined(host: &mut dyn ServerHost, event: &EntityJoinLevelEvent<'_>) {
    if event.loaded_from_disk || !matches!(event.kind, "minecraft:arrow" | "minecraft:spectral_arrow") {
        return;
    }
    let e = event.subject;
    let Some(owner) = e.owner(&*host) else { return };
    let now = e.level(&*host).and_then(|l| l.game_time(&*host)).unwrap_or(0);
    let Some((force, damage, at)) = sv(|s| s.shots.remove(&owner.id())) else { return };
    if now - at > 1 {
        return;
    }
    if let Some(v) = e.delta_movement(&*host) {
        let f = f64::from(force);
        let _ = e.set_delta_movement(host, [v[0] * f, v[1] * f, v[2] * f]);
    }
    // getDamageBonus: the bow's damage bonus for its Empowered level is added to the arrow's base damage.
    if damage != 0.0
        && let Some(proj) = host.projectile(e)
        && let Some(base) = proj.base_damage(&*host)
    {
        let _ = proj.set_base_damage(host, base + damage);
    }
}

/// The `pull` item property (updatePullProperty): the draw so far over the bow's own draw time (the models'
/// `enderio:bow_pull`, in place of vanilla's use_duration / 20).
pub(crate) fn bow_pull(input: &ItemModelPropertyInput<'_>) -> f32 {
    let Some(owner) = input.context.owner.as_ref() else { return 0.0 };
    let Some(it) = item_of(input.stack).filter(|i| i.kind == Kind::Bow) else { return 0.0 };
    if !owner.using_this_item {
        return 0.0;
    }
    let draw_time = bow_keys(it).draw_time(bow_index(input.stack));
    (owner.use_duration - owner.use_item_remaining_ticks) as f32 / draw_time as f32
}

/// onFovUpdateEvent: drawing the bow zooms in by its FOV multiplier.
pub(crate) fn bow_fov(host: &dyn ClientHost, event: &mut ComputeFovModifierEvent) {
    let living = LivingRef::new(event.player.entity());
    let Some(s) = living.with_hand_item(host, Hand::Main, |s| s.project()).flatten() else { return };
    let Some(it) = item_of(&s).filter(|i| i.kind == Kind::Bow) else { return };
    let Some(left) = living.item_use_remaining(host).filter(|r| *r > 0) else { return };
    let keys = bow_keys(it);
    let i = bow_index(&s);
    let duration = 72_000 - left;
    let mut ratio = duration as f32 / keys.draw_time(i) as f32;
    if ratio > 1.0 {
        ratio = 1.0;
    } else {
        ratio *= ratio;
    }
    event.modifier = 1.0 - ratio * keys.fov(i);
}

// ---- The tools' right click (onItemRightClick: sneaking opens the upgrade screen)

pub(crate) fn sneak_use(host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
    let it = item_of(event.stack)?;
    if it.is_armor() {
        return None;
    }
    match host {
        HostSide::Client(h) => h.local_player().filter(|p| sneaking(&*h, *p)).map(|_| InteractionResult::Success),
        HostSide::Server(h) => {
            let p = h.player(event.player)?;
            if !sneaking(&*h, p) {
                return None;
            }
            super::screen::open(h, p, Some(event.hand));
            Some(InteractionResult::Success)
        }
    }
}

// ---- The creative tab (each tool's getSubItems)

pub(crate) fn sub_items(it: &DsItem, plain: &ItemStack) -> Vec<ItemStack> {
    let base = |top: bool| {
        let mut s = plain.clone();
        if let Some(u) = find(U::Energy, 3) {
            u.add(&mut s);
        }
        if top && let Some(u) = find(U::Energy, 4).filter(|u| can_add(u, &s) == Check::Pass) {
            u.add(&mut s);
        }
        set_full(&mut s);
        s
    };
    let with = |mut s: ItemStack, ups: &[(U, i32)]| {
        for (k, v) in ups {
            if let Some(u) = find(*k, *v) {
                u.add(&mut s);
            }
        }
        s
    };
    match it.kind {
        Kind::Pickaxe => vec![
            with(base(true), &[(U::Travel, 0), (U::Spoon, 0), (U::Tnt, 0), (U::Direct, 0)]),
            with(base(true), &[(U::Travel, 0), (U::Spoon, 0), (U::Tnt, 4), (U::Depth, 0), (U::Carpet, 0), (U::Direct, 0)]),
        ],
        Kind::Axe => vec![with(base(true), &[(U::Hoe, 0), (U::Direct, 0)])],
        Kind::Crook => vec![with(base(false), &[(U::Hoe, 0), (U::Direct, 0)])],
        Kind::Shears => vec![with(base(false), &[(U::Direct, 0)])],
        Kind::Bow => vec![base(true)],
        Kind::Shield => vec![base(false)],
        Kind::Hand | Kind::Treetap => vec![base(false)],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skull_chances() {
        // Dark Steel sword, no Looting, unpowered (the Empowered key read at 0: 20 x 1): (50 + 20) / 1000 x 0.5.
        assert!((skulls::chance(0, 0, Some((1, None)), false) - 0.035).abs() < 1e-9);
        // Powered Empowered I: + 20 x 2.
        assert!((skulls::chance(0, 0, Some((1, Some(0))), false) - 0.045).abs() < 1e-9);
        // End Steel: x 1.1.
        assert!((skulls::chance(2, 0, Some((2, Some(0))), false) - (50.0 + 60.0) * 1.1 * 0.5 / 1000.0).abs() < 1e-6);
        // Another weapon: the vanilla keys (wither skeletons 0).
        assert_eq!(skulls::chance(1, 3, None, false), 0.0);
    }

    #[test]
    fn pearls() {
        let mut never = || 1.0;
        assert_eq!(pearl_count(0, &mut never), 1);
        let mut always = || 0.0;
        assert_eq!(pearl_count(0, &mut always), 2);
        assert_eq!(pearl_count(3, &mut always), 5);
    }

    #[test]
    fn explosive_sizes() {
        assert_eq!(aoe(0, false, false), (0, 0, 1));
        assert_eq!(aoe(4, true, false), (6, 0, 0));
        assert_eq!(aoe(2, false, true), (1, 5, 0));
        assert_eq!(aoe(1, true, true), (1, 3, 0));
        // Mining down with Explosive I: a 3x3x3 cube around the block.
        let (min, max) = aoe_box([0, 10, 0], Direction::Up, aoe(0, false, false), 20);
        assert_eq!((min, max), ([-1, 9, -1], [1, 11, 1]));
        // Carpet from the top: a flat 5x5 (variant 0 + 2).
        let (min, max) = aoe_box([0, 10, 0], Direction::Up, aoe(0, true, false), 20);
        assert_eq!((min, max), ([-2, 10, -2], [2, 10, 2]));
        // Depth into the north face goes south (away from the player) 3 more.
        let (min, max) = aoe_box([0, 10, 0], Direction::North, aoe(0, false, true), 0);
        assert_eq!((min, max), ([-1, 9, 0], [1, 11, 3]));
    }

    #[test]
    fn bow_energy() {
        assert_eq!(bow_power(0, 20), 0);
        assert_eq!(bow_power(10, 20), 375);
        assert_eq!(bow_power(20, 20), 750);
        assert_eq!(bow_power(30, 20), 800);
    }

    /// The config defaults are the constants these numbers were before they were read from the config.
    #[test]
    fn config_defaults_match_the_old_constants() {
        assert_eq!(sword_power_per_hit(), 750);
        let damage: Vec<f64> = (0..5).map(sword_damage).collect();
        assert_eq!(damage, [1.0, 2.0, 3.0, 4.0, 5.0]);
        let speed: Vec<f64> = (0..5).map(sword_speed).collect();
        assert_eq!(speed, [0.4, 0.45, 0.5, 0.55, 0.6]);
        assert_eq!((pearl_chance(), pearl_chance_per_looting()), (1.05, 0.5));
        assert_eq!((pick_obsidian_power(), pick_obsidian_efficiency(), pick_obsidian_hardness(), pick_efficiency_boost()), (10_000, 50.0, 40.0, 2.0));
        assert_eq!((axe_multi_power(), axe_speed_penalty(), axe_efficiency_boost(), harvest_radius(), harvest_height()), (1_500, 4.0, 2.0, 12, 30));
        assert_eq!((crook_multi_power(), crook_extra_unpowered(), crook_extra_powered()), (150, 3, 5));
        assert_eq!((shears_power(), shears_efficiency(), shears_block_area(), shears_entity_area()), (250, 2.0, 4, 5.0));
        assert_eq!((tnt_power(), tnt_wear_chance(), direct_power()), (20, 0.3, 100));
        assert_eq!((bow_power_per_draw(), bow_power_per_hold_tick()), (750, 5));
        let dark = &DARK_BOW;
        assert_eq!((0..6).map(|i| dark.draw_time(i)).collect::<Vec<_>>(), [30, 20, 18, 16, 14, 12]);
        assert_eq!((0..6).map(|i| dark.force(i)).collect::<Vec<_>>(), [1.1, 1.2, 1.3, 1.4, 1.5, 1.6]);
        assert_eq!((0..6).map(|i| dark.fov(i)).collect::<Vec<_>>(), [0.25, 0.3, 0.35, 0.4, 0.45, 0.5]);
        let end = &END_BOW;
        assert_eq!((0..6).map(|i| end.draw_time(i)).collect::<Vec<_>>(), [20, 15, 12, 11, 10, 9]);
        assert_eq!((0..6).map(|i| end.force(i)).collect::<Vec<_>>(), [1.25, 1.35, 1.45, 1.55, 1.65, 1.75]);
        assert_eq!((0..6).map(|i| end.fov(i)).collect::<Vec<_>>(), [0.3, 0.35, 0.4, 0.45, 0.5, 0.55]);
        assert!((0..6).all(|i| dark.damage(i) == 0.0 && end.damage(i) == 0.0));
    }

    #[test]
    fn explosive_target_modes_default() {
        // explosiveUpgradeTargets defaults to DEFAULT: the stones, the dirts with the spoon, no entity check.
        assert!(explosive_matches("minecraft:stone", false, || panic!("not asked")));
        assert!(!explosive_matches("minecraft:dirt", false, || panic!("not asked")));
        assert!(explosive_matches("minecraft:dirt", true, || panic!("not asked")));
    }

    #[test]
    fn targets() {
        assert!(explosive_target("minecraft:stone", false));
        assert!(!explosive_target("minecraft:dirt", false));
        assert!(explosive_target("minecraft:dirt", true));
        assert!(!explosive_target("minecraft:diamond_ore", true));
    }
}

// ---- Right-click place (ItemDarkSteelPickaxe / Axe / Crook onItemUse, client side)

/// Ticks left of a right-click place in progress: 2 when started, the original hotbar slot to go back to.
static PLACING: std::sync::Mutex<Option<(u8, usize)>> = std::sync::Mutex::new(None);

fn click_mapping(host: &mut dyn ClientHost, name: &str) -> bool {
    match host.vanilla_key_mapping(name) {
        Ok(m) => m.click(host).is_ok(),
        Err(_) => false,
    }
}

/// onItemUse on a block with the main hand: the item in the next hotbar slot (slot 8 from slot 0 with
/// slotZeroPlacesEight) is used on that block instead, as Java did by switching the selected slot, sending the
/// client's own right click and switching back. Here the hotbar and use mappings are clicked (they work whatever
/// keys are bound); the keybind step selects the slot then uses it on the next tick, and the slot goes back the
/// tick after. While that use runs, a Dark Steel tool in the next slot answers as itself (Java skipped such slots).
pub(crate) fn right_click_place(host: &mut dyn ClientHost, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
    if event.hand != Hand::Main || PLACING.lock().ok()?.is_some() {
        return None;
    }
    let key = match item_of(event.stack)?.kind {
        Kind::Pickaxe => crate::config::k::PICKAXE_RIGHT_CLICK_PLACE_ENABLED,
        Kind::Axe => crate::config::k::AXE_RIGHT_CLICK_PLACE_ENABLED,
        Kind::Crook => crate::config::k::CROOK_RIGHT_CLICK_PLACE_ENABLED,
        _ => return None,
    };
    if !crate::config::bool(key) {
        return None;
    }
    let current = host.local_player()?.selected_slot(&*host)?;
    let slot = if current == 0 && crate::config::bool(crate::config::k::DARKSTEEL_SLOT_ZERO_PLACES_EIGHT) { 8 } else { current + 1 };
    if slot >= 9 {
        return None;
    }
    if !click_mapping(host, &format!("key.hotbar.{}", slot + 1)) || !click_mapping(host, "key.use") {
        return None;
    }
    *PLACING.lock().ok()? = Some((2, current));
    Some(InteractionResult::Success)
}

/// client_tick_post: after the placing use has run, the original hotbar slot is selected again.
pub(crate) fn right_click_place_tick(host: &mut dyn ClientHost) {
    let Ok(mut g) = PLACING.lock() else { return };
    match *g {
        Some((2, s)) => *g = Some((1, s)),
        Some((_, s)) => {
            *g = None;
            drop(g);
            let _ = click_mapping(host, &format!("key.hotbar.{}", s + 1));
        }
        None => {}
    }
}
