//! The Dark Steel and End Steel armour (ItemDarkSteelArmor, EquipmentData) and the armour upgrades' effects
//! (DarkSteelController, SpeedUpgrade, SpeedController, JumpUpgrade, StepAssistUpgrade, NightVisionUpgrade,
//! PaddingHandler, SwimUpgrade, GliderUpgrade, ElytraUpgrade, SoundDetector, SoundParticle, SolarUpgrade), and the
//! wear every Dark Steel item pays in energy first (absorbDamageWithEnergy in setDamage).
//!
//! Where 1.12 has no 26.3 rule the nearest is taken (each says so where it is): Forge's SWIM_SPEED is 26.3's
//! `water_movement_efficiency`; ISpecialArmor's extra ratio is a reduction of the hit's damage; the client's own
//! night vision is the server's effect; the elytra upgrade is 26.3's `minecraft:glider` on the chestplate.

use super::energy;
use crate::config::{self, k};
use super::*;
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

// ---- EquipmentData: the materials

/// (armour by slot feet, legs, chest, head; toughness) for a tier, plain and Empowered (getMaterial: Empowered while
/// the piece holds energy).
pub(crate) fn material(tier: i32, empowered: bool) -> ([i32; 4], f64) {
    match (tier >= 2, empowered) {
        (false, false) => ([2, 5, 6, 2], 1.0),
        (false, true) => ([3, 6, 8, 3], 2.0),
        (true, false) => ([4, 7, 10, 4], 3.0),
        (true, true) => ([5, 8, 12, 5], 4.0),
    }
}

/// ArmorMaterial.DIAMOND's damage reduction by slot (feet, legs, chest, head).
const DIAMOND: [i32; 4] = [3, 6, 8, 3];

fn slot_index(kind: Kind) -> Option<usize> {
    match kind {
        Kind::Boots => Some(0),
        Kind::Leggings => Some(1),
        Kind::Chestplate => Some(2),
        Kind::Helmet => Some(3),
        _ => None,
    }
}

/// getProperties' extra absorption ratio: 5% for each point the material has over diamond in that slot.
pub(crate) fn special_ratio(tier: i32, empowered: bool, kind: Kind) -> f32 {
    let Some(i) = slot_index(kind) else { return 0.0 };
    let extra = material(tier, empowered).0[i] - DIAMOND[i];
    if extra > 0 { extra as f32 * 0.05 } else { 0.0 }
}

/// The energy a point of wear costs: the armour's and the sword's getPowerPerDamagePoint (the capacity over the
/// durability), the tools' DarkSteelConfig powerUsePerDamagePoint / energyPerDamage.
pub(crate) fn power_per_damage(it: &DsItem, capacity: i32) -> i32 {
    match it.kind {
        Kind::Pickaxe => config::i32(k::PICKAXE_POWER_USE_PER_DAMAGE_POINT),
        Kind::Axe => config::i32(k::AXE_POWER_USE_PER_DAMAGE_POINT),
        Kind::Treetap => config::i32(k::TREETAP_ENERGY_PER_DAMAGE),
        Kind::Shears => config::i32(k::SHEARS_POWER_USE_PER_DAMAGE_POINT),
        Kind::Hand => config::i32(k::BACKHOE_ENERGY_PER_DAMAGE),
        Kind::Crook => config::i32(k::CROOK_ENERGY_PER_DAMAGE),
        Kind::Bow => config::i32(k::BOW_ENERGY_USE_PER_DAMAGE_POINT),
        _ => (capacity / it.max_damage()).max(1),
    }
}

// The player layers (GliderUpgradeLayer, SolarUpgradeLayer, PaintedHelmetLayer, MagnetLayer; ElytraUpgradeLayer and
// CapeFilterLayer through the chestplate's equipment asset below) are in `crate::layers`.

/// NbtValue's legacy helmet paint (`DSPAINT`: an item stack compound) that PaintedHelmetLayer still draws.
pub(crate) const DSPAINT: &str = "DSPAINT";

/// PaintUtil.getPaintSource on a helmet, else its legacy `DSPAINT` stack: the item id of the block it is painted with.
pub(crate) fn helmet_paint(s: &ItemStack) -> Option<String> {
    let root = custom_data(s)?;
    gs(&root, "paintSource").filter(|p| !p.is_empty()).or_else(|| gc(&root, DSPAINT).and_then(|c| gs(c, "id")).filter(|p| !p.is_empty()))
}

// ---- Stack components that follow the upgrades

/// The equipment model of a helmet with night vision or the sound locator is the full one (getArmorTexture: layer
/// 1); a plain helmet draws the second layer's head. A painted helmet draws no armour (getArmorModel's
/// PaintedHelmetLayer.no_render): its equipment has no asset, and the paint is drawn by `crate::layers`. The elytra
/// upgrade makes the chestplate a glider, and its equipment asset adds the `wings` layer (ElytraUpgradeLayer: the
/// wearer's elytra or cape texture, else `textures/models/armor/elytra.png`; vanilla's WingsLayer draws it, with the
/// glint when the chestplate is enchanted, and its CapeLayer leaves the cape out, as CapeFilterLayer did).
pub(crate) fn upgrade_components(s: &mut ItemStack) {
    let Some(it) = item_of(s) else { return };
    let root = custom_data(s).unwrap_or_default();
    match it.kind {
        Kind::Helmet => {
            let goggles = upgrades().iter().any(|u| matches!(u.kind, U::NightVision | U::Sound) && u.on(&root));
            let asset = if it.tier >= 2 { "enderio:end_steel" } else { "enderio:dark_steel" };
            let v = if helmet_paint(s).is_some() {
                Some(equippable("head", None))
            } else {
                goggles.then(|| equippable("head", Some(asset)))
            };
            set_component(s, "minecraft:equippable", v);
        }
        Kind::Chestplate => {
            let elytra = upgrades().iter().any(|u| u.kind == U::Elytra && u.on(&root));
            set_component(s, "minecraft:glider", elytra.then(|| Tag::Compound(Compound::new())));
            let asset = if it.tier >= 2 { "enderio:end_steel_elytra" } else { "enderio:dark_steel_elytra" };
            set_component(s, "minecraft:equippable", elytra.then(|| equippable("chest", Some(asset))));
        }
        _ => {}
    }
}

/// An `equippable` component for `slot` with the armour's equip sound and, if any, its equipment asset.
fn equippable(slot: &str, asset: Option<&str>) -> Tag {
    let mut c = Compound::new();
    ss(&mut c, "slot", slot);
    ss(&mut c, "equip_sound", "minecraft:item.armor.equip_diamond");
    if let Some(a) = asset {
        ss(&mut c, "asset_id", a);
    }
    Tag::Compound(c)
}

// ---- Attribute modifiers (getAttributeModifiers and the upgrades' addAttributeModifiers)

fn ident(s: &str) -> Option<Identifier> {
    Identifier::parse(s).ok()
}

const ARMOR_IDS: [&str; 4] = ["minecraft:armor.boots", "minecraft:armor.leggings", "minecraft:armor.chestplate", "minecraft:armor.helmet"];
const SLOT_GROUPS: [EquipmentSlotGroup; 4] = [EquipmentSlotGroup::Feet, EquipmentSlotGroup::Legs, EquipmentSlotGroup::Chest, EquipmentSlotGroup::Head];

/// DarkSteelConfig.darkSteelSpeedWalkModifier1..3 (by speed level 1..3) times darkSteelSpeedBonusEmpowered1..5 (by
/// Empowered level 0..4), read at each use.
fn walk_amount(level: i32, empowered: i32) -> f64 {
    let walk = [k::SPEED_WALK_MODIFIER1, k::SPEED_WALK_MODIFIER2, k::SPEED_WALK_MODIFIER3][(level - 1).clamp(0, 2) as usize];
    let bonus = [k::SPEED_EMPOWERED_BONUS1, k::SPEED_EMPOWERED_BONUS2, k::SPEED_EMPOWERED_BONUS3, k::SPEED_EMPOWERED_BONUS4, k::SPEED_EMPOWERED_BONUS5]
        [empowered.clamp(0, 4) as usize];
    config::f64(walk) * config::f64(bonus)
}
/// The speed modifier's id (Java's UUID of "Ender IO Speed Bonus").
pub(crate) const SPEED_ID: &str = "enderio:speed_bonus";
/// NbtValue.SPEED_DISABLED: the legs' speed is off (its state, kept on the stack so the modifiers follow it).
pub(crate) const SPEED_DISABLED: &str = "spdst";

/// The armour's modifiers: its material's armour and toughness (Empowered while it holds energy), the speed
/// upgrade's walk bonus (with energy, not disabled), the flippers' swim bonus.
pub(crate) fn attribute_modifiers(s: &ItemStack, m: &mut ItemAttributeModifiers) {
    let Some(it) = item_of(s) else { return };
    let Some(i) = slot_index(it.kind) else { return };
    let h = holder(s);
    let powered = h.is_some_and(|h| h.energy > 0);
    let (armor, toughness) = material(it.tier, powered);
    let group = SLOT_GROUPS[i];
    let (Some(a), Some(t), Some(id)) = (ident("minecraft:armor"), ident("minecraft:armor_toughness"), ident(ARMOR_IDS[i])) else { return };
    m.replace(a, AttributeModifier::new(id.clone(), f64::from(armor[i]), AttributeOperation::AddValue), group);
    m.replace(t, AttributeModifier::new(id, toughness, AttributeOperation::AddValue), group);
    let root = custom_data(s).unwrap_or_default();
    if it.kind == Kind::Leggings
        && let Some(level) = level_of(s, U::Speed)
        && !gb(&root, SPEED_DISABLED)
        && let Some(h) = h.filter(|h| h.energy > 0)
        && let (Some(attr), Some(id)) = (ident("minecraft:movement_speed"), ident(SPEED_ID))
    {
        let amount = walk_amount(level, h.level);
        m.replace(attr, AttributeModifier::new(id, amount, AttributeOperation::AddMultipliedBase), group);
    }
    if it.kind == Kind::Boots
        && has_kind(s, U::Swim)
        && let (Some(attr), Some(id)) = (ident("minecraft:water_movement_efficiency"), ident("enderio:swim"))
    {
        // Forge's SWIM_SPEED (+2.5 on a base of 1) has no 26.3 attribute: water_movement_efficiency (0 to 1, Depth
        // Strider's) is the nearest; the full bonus is 1, and with Depth Strider Java's small +0.05.
        let depth = component(s, "minecraft:enchantments").is_some_and(|t| format!("{t:?}").contains("depth_strider"));
        let amount = if depth { config::f64(k::SWIM_SPEED_DEPTH_STRIDER) } else { (config::f64(k::SWIM_SPEED) / 2.5).min(1.0) };
        m.replace(attr, AttributeModifier::new(id, amount, AttributeOperation::AddValue), group);
    }
}

// ---- Wear paid in energy (setDamage)

/// absorbDamageWithEnergy: a powered item pays the wear in energy (capacity / durability per point) with its
/// absorption ratio's chance; the elytra upgrade's glide takes no wear (IElytraFlyingProvider).
pub(crate) fn damage_item(host: &mut dyn ServerHost, event: &mut DamageItemEvent<'_>) -> Flow {
    ensure_ids(&*host);
    let s = event.stack;
    let Some(it) = item_of(s) else { return Flow::Continue };
    let Some(wearer) = event.entity else { return Flow::Continue };
    if event.amount <= 0 {
        return Flow::Continue;
    }
    if it.kind == Kind::Chestplate && has_kind(s, U::Elytra) && event.amount == 1 && wearer.is_gliding(&*host).unwrap_or(false) {
        return Flow::Cancel;
    }
    let Some(h) = holder(s) else { return Flow::Continue };
    if h.energy <= 0 || rand() >= f64::from(energy::absorption(h.level)) {
        return Flow::Continue;
    }
    let cost = event.amount * power_per_damage(it, h.capacity);
    // The stack is one the wearer holds or wears: found by its components, then its energy paid in place.
    let Some(player) = host.players().server_players().into_iter().find(|p| p.entity() == wearer.entity()) else { return Flow::Continue };
    let Some(uuid) = player.entity().uuid(host) else { return Flow::Continue };
    let slots = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head, EquipmentSlot::MainHand, EquipmentSlot::OffHand];
    for slot in slots {
        let here = wearer.with_equipment(&*host, slot, |v| v.project()).flatten();
        if !here.as_ref().is_some_and(|x| same(x, s)) {
            continue;
        }
        let Some(place) = energy::place_of(&*host, player, uuid, slot) else { continue };
        let paid = energy::edit_place(host, &place, |st| {
            if let Some(mut h) = holder(st) {
                h.energy -= h.extractable(cost);
                energy::write(st, &h);
            }
        });
        if paid {
            return Flow::Cancel;
        }
    }
    Flow::Continue
}

/// Takes `cost` from the item in `slot` (EnergyUpgradeManager.extractEnergy, limited by the max output as Java's
/// holder is). The energy taken.
pub(crate) fn use_energy(host: &mut dyn ServerHost, player: PlayerRef, slot: EquipmentSlot, cost: i32) -> i32 {
    if cost <= 0 {
        return 0;
    }
    let Some(uuid) = player.entity().uuid(host) else { return 0 };
    let Some(place) = energy::place_of(&*host, player, uuid, slot) else { return 0 };
    let mut taken = 0;
    energy::edit_place(host, &place, |st| {
        if let Some(mut h) = holder(st) {
            taken = h.extractable(cost);
            h.energy -= taken;
            energy::write(st, &h);
        }
    });
    taken
}

/// DarkSteelController.usePlayerEnergy: with armorDrainPowerFromInventory the main inventory's energy items pay
/// first, in slot order; the armour piece pays the rest.
pub(crate) fn use_player_energy(host: &mut dyn ServerHost, player: PlayerRef, slot: EquipmentSlot, cost: i32) {
    if cost == 0 {
        return;
    }
    let mut remaining = cost;
    if config::bool(k::ARMOR_DRAIN_POWER_FROM_INVENTORY) {
        let Some(uuid) = player.entity().uuid(host) else { return };
        for i in 0..36 {
            let place = ItemPlace::PlayerSlot { player: uuid, slot: i };
            if let Some(cap) = place.capability(host, &ITEM_ENERGY) {
                let used = host.transaction(|host, tx| cap.extract(host, tx, remaining as u32).map_err(|_| ())).unwrap_or(0);
                remaining -= used as i32;
                if remaining <= 0 {
                    return;
                }
            }
        }
    }
    use_energy(host, player, slot, remaining);
}

/// DarkSteelController.getPlayerEnergy: the piece's energy, plus (armorDrainPowerFromInventory) what the main
/// inventory's energy items could give.
pub(crate) fn player_energy(host: &mut dyn ServerHost, player: PlayerRef, piece: &ItemStack) -> i32 {
    let mut result = energy_of(piece);
    if config::bool(k::ARMOR_DRAIN_POWER_FROM_INVENTORY)
        && let Some(uuid) = player.entity().uuid(host)
    {
        for i in 0..36 {
            let place = ItemPlace::PlayerSlot { player: uuid, slot: i };
            if let Some(cap) = place.capability(host, &ITEM_ENERGY) {
                // extractEnergy(MAX, simulate): an extraction rolled back.
                let can = host.transaction(|host, tx| Err::<(), u32>(cap.extract(host, tx, i32::MAX as u32).unwrap_or(0)));
                if let Err(TransactionError::Aborted(v)) = can {
                    result = result.saturating_add(v.min(i32::MAX as u32) as i32);
                }
            }
        }
    }
    result
}

// ---- The armour's right click

/// onItemRightClick: sneaking opens the upgrade screen (G1 part 2); otherwise vanilla wears it (the template's
/// equip, as Java's swap into an empty slot).
pub(crate) fn use_item(host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
    let it = item_of(event.stack)?;
    if !it.is_armor() {
        return None;
    }
    match host {
        HostSide::Client(h) => h.local_player().filter(|p| sneaking(&*h, *p)).map(|_| InteractionResult::Success),
        HostSide::Server(h) => {
            let p = h.player(event.player)?;
            if !sneaking(&*h, p) {
                return None;
            }
            // openUpgradeGui(player, hand): the upgrade screen on this item's tab.
            super::screen::open(h, p, Some(event.hand));
            Some(InteractionResult::Success)
        }
    }
}

// ---- The creative tab

/// getSubItems: the plain item, then the fully upgraded one (armour: with every upgrade but energy, glider and
/// elytra; with the glider and with the elytra instead when the chestplate takes them).
pub(crate) fn sub_items(it: &DsItem, plain: &ItemStack) -> Vec<ItemStack> {
    if it.is_armor() {
        let base = fully_upgraded(it, plain, &[U::Glider, U::Elytra]);
        let glider = find(U::Glider, 0).filter(|u| can_add(u, &base) == Check::Pass);
        if let Some(g) = glider {
            let mut out = Vec::new();
            let mut with_g = base.clone();
            g.add(&mut with_g);
            out.push(with_g);
            if let Some(e) = find(U::Elytra, 0).filter(|u| can_add(u, &base) == Check::Pass) {
                let mut with_e = base.clone();
                e.add(&mut with_e);
                out.push(with_e);
            }
            return out;
        }
        return vec![base];
    }
    // ItemDarkSteelSword.getSubItems: Empowered IV (V where it fits), full, with travel and direct.
    if it.kind == Kind::Sword {
        let mut s = plain.clone();
        if let Some(u) = find(U::Energy, 3) {
            u.add(&mut s);
        }
        if let Some(u) = find(U::Energy, 4).filter(|u| can_add(u, &s) == Check::Pass) {
            u.add(&mut s);
        }
        set_full(&mut s);
        for k in [U::Travel, U::Direct] {
            if let Some(u) = find(k, 0) {
                u.add(&mut s);
            }
        }
        return vec![s];
    }
    super::tools::sub_items(it, plain)
}

// ---- Per-player server state

#[derive(Default)]
struct Server {
    /// The last position seen (the speed upgrade's walked distance).
    last_pos: HashMap<u128, [f64; 3]>,
    /// Whether step assist's step height is on the player.
    stepping: HashMap<u128, bool>,
    /// Night vision given by the helmet (wasNightvisionActive).
    night_vision: HashMap<u128, bool>,
    /// The boots' energy, for the fall hook that has no host (entity id -> energy).
    boots: HashMap<u32, i32>,
    /// Energy the fall hook spent, paid from the boots at the next player tick (entity id -> energy).
    fall_cost: HashMap<u32, i32>,
    /// ISpecialArmor's extra ratio of the armour worn (entity id -> ratio).
    ratio: HashMap<u32, f32>,
    /// The multi-jumps made since the player left the ground.
    jumps: HashMap<u128, i32>,
    /// The armour slot the solar helmet charges next ("dsarmor:solar").
    solar_next: HashMap<u128, usize>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn sv<T>(f: impl FnOnce(&mut Server) -> T) -> T {
    let mut g = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Server::default))
}

fn worn(host: &dyn Host, p: PlayerRef, slot: EquipmentSlot) -> Option<ItemStack> {
    LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten().filter(|s| item_of(s).is_some())
}

const ARMOR_SLOTS: [EquipmentSlot; 4] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head];

static NIGHT_VISION: std::sync::OnceLock<EffectKey> = std::sync::OnceLock::new();
static DUST: std::sync::OnceLock<ParticleKey> = std::sync::OnceLock::new();

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = NIGHT_VISION.set(r.effect_key("minecraft:night_vision"));
    let _ = DUST.set(r.particle_key("minecraft:dust"));
}

/// DarkSteelController.onPlayerTick (server half) and each worn upgrade's onPlayerTick.
pub(crate) fn server_player_tick(host: &mut dyn ServerHost, p: PlayerRef) {
    if p.is_spectator(&*host).unwrap_or(false) || p.is_fake(&*host).unwrap_or(false) {
        return;
    }
    let Some(uuid) = p.entity().uuid(host) else { return };
    let id = p.entity().id();
    let e = p.entity();
    let on_ground = e.on_ground(&*host).unwrap_or(true);
    let in_water = e.is_in_water(&*host).unwrap_or(false);
    let flying = p.abilities(&*host).is_some_and(|a| a.flying);
    let pos = e.position(&*host).unwrap_or([0.0; 3]);
    let last = sv(|s| s.last_pos.insert(uuid, pos)).unwrap_or(pos);
    let boots = worn(&*host, p, EquipmentSlot::Feet);
    let legs = worn(&*host, p, EquipmentSlot::Legs);
    let chest = worn(&*host, p, EquipmentSlot::Chest);
    let head = worn(&*host, p, EquipmentSlot::Head);

    // The fall's energy, spent by the fall hook.
    if let Some(cost) = sv(|s| s.fall_cost.remove(&id)) {
        use_energy(host, p, EquipmentSlot::Feet, cost);
    }
    let boots_energy = boots.as_ref().map_or(0, energy_of);
    let ratio: f32 = [(&boots, Kind::Boots), (&legs, Kind::Leggings), (&chest, Kind::Chestplate), (&head, Kind::Helmet)]
        .iter()
        .filter_map(|(s, k)| s.as_ref().and_then(|s| item_of(s).map(|it| special_ratio(it.tier, energy_of(s) > 0, *k))))
        .sum();
    sv(|s| {
        s.boots.insert(id, boots_energy);
        s.ratio.insert(id, ratio);
        if on_ground {
            s.jumps.insert(uuid, 0);
        }
    });

    // updateStepHeight: 1.0023 while not sneaking with step assist on and active.
    let step = !sneaking(&*host, p)
        && boots.as_ref().is_some_and(|b| has_kind(b, U::StepAssist))
        && find(U::StepAssist, 0).is_some_and(|u| active(&*host, p, u));
    if sv(|s| s.stepping.get(&uuid).copied().unwrap_or(false) != step) {
        let living = LivingRef::new(e);
        if let Some(sid) = ident("enderio:step_assist") {
            if step {
                // 0.6 + 0.4023 = MAGIC_STEP_HEIGHT.
                let m = AttributeModifier::new(sid, 0.4023, AttributeOperation::AddValue);
                let _ = living.replace_attribute_modifier(host, "minecraft:step_height", m, ModifierLifetime::Transient);
            } else {
                let _ = living.remove_attribute_modifier(host, "minecraft:step_height", &sid);
            }
        }
        sv(|s| s.stepping.insert(uuid, step));
    }

    // SpeedUpgrade.onPlayerTick: the state onto the stack (spdst), and the walked distance paid in energy.
    if let Some(l) = legs.as_ref().filter(|l| has_kind(l, U::Speed))
        && !flying
        && (on_ground || in_water)
        && let Some(u) = find(U::Speed, 1)
    {
        let enabled = active(&*host, p, u);
        let disabled = custom_data(l).is_some_and(|c| gb(&c, SPEED_DISABLED));
        if enabled == disabled
            && let Some(place) = energy::place_of(&*host, p, uuid, EquipmentSlot::Legs)
        {
            energy::edit_place(host, &place, |st| {
                let mut c = custom_data(st).unwrap_or_default();
                sb(&mut c, SPEED_DISABLED, !enabled);
                set_custom_data(st, c);
            });
        }
        if enabled {
            // distanceWalkedModified grows by 0.6 of the horizontal move a tick.
            let horz = ((pos[0] - last[0]).powi(2) + (pos[2] - last[2]).powi(2)).sqrt() * 0.6;
            let sprint = e.is_sprinting(&*host).unwrap_or(false);
            let per = f64::from(config::i32(if sprint { k::SPEED_SPRINT_ENERGY_COST } else { k::SPEED_WALK_ENERGY_COST }));
            let cost = (horz * per) as i32;
            if cost > 0 {
                use_player_energy(host, p, EquipmentSlot::Legs, cost);
            }
        }
    }

    // updateNightvision (Java's client): the effect while active and worn; taken off when it stops. A client can't
    // add an effect in 26.3, so the server does (ambient, as Java's).
    let nv = find(U::NightVision, 0).is_some_and(|u| active(&*host, p, u));
    let nv_worn = head.as_ref().is_some_and(|h| has_kind(h, U::NightVision));
    if let Some(k) = NIGHT_VISION.get().copied() {
        let living = LivingRef::new(e);
        if nv && nv_worn {
            let _ = living.add_effect(host, &ActiveEffect::new(k, 210, 0, true, true, true));
            sv(|s| s.night_vision.insert(uuid, true));
        } else {
            if nv && !nv_worn
                && let Some(u) = find(U::NightVision, 0)
            {
                set_active(host, p, u, false);
            }
            if sv(|s| s.night_vision.remove(&uuid)).unwrap_or(false) {
                let _ = living.remove_effect(host, k);
            }
        }
    }

    // GliderUpgrade.onPlayerTick, server half: no fall damage while gliding (the client moves the player).
    if chest.as_ref().is_some_and(|c| has_kind(c, U::Glider))
        && find(U::Glider, 0).is_some_and(|u| active(&*host, p, u))
        && !on_ground
        && e.delta_movement(&*host).is_some_and(|v| v[1] < 0.0)
        && !sneaking(&*host, p)
        && !in_water
    {
        let _ = e.reset_fall_distance(host);
    }

    // SolarUpgrade.onPlayerTick.
    if let Some(level) = head.as_ref().and_then(|h| level_of(h, U::Solar)) {
        solar_tick(host, p, uuid, level);
    }
}

/// SolarConfig.upgradeGen: energy per second of Simple Solar, Solar I, II, III.
fn solar_gen(level: i32) -> i32 {
    config::i32(
        [k::SOLAR_DARK_STEEL_SOLAR0_GEN, k::SOLAR_DARK_STEEL_SOLAR1_GEN, k::SOLAR_DARK_STEEL_SOLAR2_GEN, k::SOLAR_DARK_STEEL_SOLAR3_GEN][level.clamp(0, 3) as usize],
    )
}

/// SolarUpgrade.onPlayerTick: with the sky above the head, the panel's energy for the light, a 20th each tick, the
/// remainder spread over the second; the armour pieces in turn take it (helmetChargeOthers: any energy item).
fn solar_tick(host: &mut dyn ServerHost, p: PlayerRef, uuid: u128, level: i32) {
    let Some(lv) = p.entity().level(&*host) else { return };
    let Some(pos) = p.entity().position(&*host) else { return };
    let eye = p.entity().eye_height(&*host).unwrap_or(1.62);
    let at = [pos[0].floor() as i32, (pos[1] + eye + 0.25).floor() as i32, pos[2].floor() as i32];
    if !lv.can_see_sky(&*host, at).unwrap_or(false) {
        return;
    }
    let per_second = (solar_gen(level) as f32 * crate::solar::level_ratio(&*host, lv)).round() as i32;
    let leftover = per_second % 20;
    let extra = lv.game_time(&*host).unwrap_or(0) % 20 < i64::from(leftover);
    let mut to_add = per_second / 20 + i32::from(extra);
    if to_add <= 0 {
        return;
    }
    let mut next = sv(|s| s.solar_next.get(&uuid).copied().unwrap_or(0)) % 4;
    for _ in 0..4 {
        if to_add <= 0 {
            break;
        }
        let place = ItemPlace::PlayerSlot { player: uuid, slot: 100 + next as i32 };
        // helmetChargeOthers false: only a piece with an Empowered upgrade (EnergyUpgradeManager.loadFromItem).
        let others = config::bool(k::SOLAR_HELMET_CHARGE_OTHERS)
            || LivingRef::new(p.entity()).with_equipment(&*host, ARMOR_SLOTS[next as usize], |s| s.project()).flatten().is_some_and(|s| has_kind(&s, U::Energy));
        if !others {
            next = (next + 1) % 4;
            continue;
        }
        if let Some(cap) = place.capability(host, &ITEM_ENERGY) {
            let added = host.transaction(|host, tx| cap.insert(host, tx, to_add as u32).map_err(|_| ())).unwrap_or(0);
            to_add -= added as i32;
        }
        next = (next + 1) % 4;
    }
    sv(|s| s.solar_next.insert(uuid, next));
}

// ---- Falls (DarkSteelController.onFall)

/// DarkSteelConfig.fallDistanceCost: energy per block fallen past 3.
fn fall_cost() -> i32 {
    config::i32(k::ARMOR_FALL_DISTANCE_COST)
}

/// onFall: past 3 blocks, powered boots take the fall for energy: the whole fall when they hold enough, else the
/// part they pay for.
pub(crate) fn living_fall(context: &dyn LoopContext, event: &mut LivingFallEvent<'_>) -> Flow {
    if context.side() != LoopSide::Server || event.distance <= 3.0 {
        return Flow::Continue;
    }
    let Some(stored) = sv(|s| s.boots.get(&event.entity).copied()).filter(|e| *e > 0) else { return Flow::Continue };
    let (cost, distance) = fall_mitigation(event.distance, stored);
    sv(|s| {
        *s.fall_cost.entry(event.entity).or_insert(0) += cost;
        s.boots.insert(event.entity, stored - cost);
    });
    match distance {
        Some(d) => {
            event.distance = d;
            Flow::Continue
        }
        None => Flow::Cancel,
    }
}

/// (energy spent, distance left; None when the whole fall is taken).
pub(crate) fn fall_mitigation(distance: f64, stored: i32) -> (i32, Option<f64>) {
    let to_mitigate = distance - 3.0;
    let cost = (f64::from(stored)).min((to_mitigate * f64::from(fall_cost())).ceil()) as i32;
    let mitigated = f64::from(cost) / f64::from(fall_cost());
    if mitigated < to_mitigate { (cost, Some(distance - mitigated)) } else { (cost, None) }
}

/// ISpecialArmor.getProperties' ratio, for hits armour stops (not `bypasses_armor`).
pub(crate) fn incoming_damage(event: &mut LivingIncomingDamageEvent<'_>) {
    let id = event.entity as u32;
    let Some(ratio) = sv(|s| s.ratio.get(&id).copied()).filter(|r| *r > 0.0) else { return };
    if BYPASSES_ARMOR.contains(&event.source.damage_type) {
        return;
    }
    let d = event.container.new_damage();
    let _ = event.container.set_new_damage(d * (1.0 - ratio.min(1.0)));
}

/// 26.3's `#minecraft:bypasses_armor` (DamageSource.isUnblockable in 1.12).
const BYPASSES_ARMOR: [&str; 19] = [
    "minecraft:on_fire", "minecraft:in_wall", "minecraft:cramming", "minecraft:drown", "minecraft:fly_into_wall", "minecraft:generic",
    "minecraft:wither", "minecraft:dragon_breath", "minecraft:starve", "minecraft:fall", "minecraft:ender_pearl", "minecraft:freeze",
    "minecraft:stalagmite", "minecraft:magic", "minecraft:indirect_magic", "minecraft:out_of_world", "minecraft:generic_kill",
    "minecraft:sonic_boom", "minecraft:outside_border",
];

// ---- The client: glider, multi-jump, sound locator, padding, FOV

#[derive(Default)]
pub(crate) struct ClientArmor {
    jump_pre: bool,
    was_jumping: bool,
    jump_count: i32,
    ticks_since_jump: i32,
    /// Velocity to add at the next player tick (the jump's push).
    push_y: f64,
    sounds: Vec<([f64; 3], f32, bool)>,
    particles: Vec<([f64; 3], f32, i32)>,
}

fn local_worn(host: &dyn ClientHost, slot: EquipmentSlot) -> Option<ItemStack> {
    let p = host.local_player()?;
    worn(host, p, slot)
}

/// DarkSteelController.onClientTick: the jump (doJump), the sound locator's queue.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let Some(p) = host.local_player() else { return };
    let e = p.entity();
    let flying = p.abilities(&*host).is_some_and(|a| a.flying);
    let jump = host.vanilla_key_mapping("key.jump").ok().and_then(|k| k.is_down(&*host).ok()).unwrap_or(false);
    let on_ground = e.on_ground(&*host).unwrap_or(true);
    let eid = e.id() as i32;
    if !flying {
        let boots = local_worn(&*host, EquipmentSlot::Feet);
        let jump_level = boots.as_ref().and_then(|b| level_of(b, U::Jump));
        let active = find(U::Jump, 1).is_some_and(|u| client_active(eid, u));
        let energy = boots.as_ref().map_or(0, energy_of);
        let mut jumped = false;
        cl(|c| {
            let a = &mut c.armor;
            if jump && (!a.was_jumping || a.ticks_since_jump > 5)
                && active
                && let Some(level) = jump_level
            {
                // doJump (auto-jump's extra first count is not modelled: 26.3's auto-jump is its own step).
                let required = jump_cost(a.jump_count);
                if energy > 0 && required <= energy && a.jump_count < level {
                    a.jump_count += 1;
                    a.push_y += 0.15 * boots_jump_modifier() * f64::from(a.jump_count);
                    a.ticks_since_jump = 0;
                    jumped = true;
                }
            }
            a.was_jumping = !on_ground;
            if !a.was_jumping {
                a.jump_count = 0;
            }
            a.ticks_since_jump += 1;
            a.jump_pre = jump;
        });
        if jumped {
            send(host, vec![C_JUMP]);
            jump_sfx(host, eid, true);
        }
    }
    sound_tick(host, eid);
}

/// DarkSteelConfig.bootsJumpPowerCost times the jump's number to the 2.5 (`(int) Math.pow`).
pub(crate) fn jump_cost(count: i32) -> i32 {
    config::i32(k::ARMOR_BOOTS_JUMP_POWER_COST) * f64::from(count + 1).powf(2.5) as i32
}

/// DarkSteelConfig.darkSteelBootsJumpModifier.
fn boots_jump_modifier() -> f64 {
    config::f64(k::JUMP_MODIFIER)
}

/// The local player's tick start: the jump's push, the glider (GliderUpgrade.onPlayerTick on the client).
pub(crate) fn client_player_tick(host: &mut dyn ClientHost, p: PlayerRef) {
    if host.local_player() != Some(p) {
        return;
    }
    let e = p.entity();
    let Some(mut v) = e.delta_movement(&*host) else { return };
    let push = cl(|c| std::mem::take(&mut c.armor.push_y));
    let mut changed = false;
    if push != 0.0 {
        v[1] += push;
        changed = true;
    }
    let eid = e.id() as i32;
    let glider = local_worn(&*host, EquipmentSlot::Chest).is_some_and(|c| has_kind(&c, U::Glider));
    if glider
        && find(U::Glider, 0).is_some_and(|u| client_active(eid, u))
        && !e.on_ground(&*host).unwrap_or(true)
        && v[1] < 0.0
        && !sneaking(&*host, p)
        && !e.is_in_water(&*host).unwrap_or(false)
    {
        let sprint = e.is_sprinting(&*host).unwrap_or(false);
        let pos = e.position(&*host).unwrap_or([0.0; 3]);
        let prev = e.previous_position(&*host).unwrap_or(pos);
        let look = e.view_vector(&*host).unwrap_or([0.0, 0.0, 1.0]);
        let yaw = e.head_yaw(&*host).or_else(|| e.rotation(&*host).map(|r| r[0])).unwrap_or(0.0);
        v = glide(v, pos, prev, look, yaw, sprint);
        changed = true;
        let _ = e.reset_fall_distance(host);
    }
    if changed {
        let _ = e.set_delta_movement(host, v);
    }
}

/// DarkSteelConfig.gliderHorizontalSpeed, gliderVerticalSpeed, gliderVerticalSpeedSprinting.
fn glide_h() -> f64 {
    config::f64(k::GLIDER_HORIZONTAL_SPEED)
}
fn glide_v() -> f64 {
    config::f64(k::GLIDER_VERTICAL_SPEED)
}
fn glide_v_sprint() -> f64 {
    config::f64(k::GLIDER_VERTICAL_SPEED_SPRINTING)
}

/// The glide's new velocity: a push along the head's yaw, the fall slowed; slower forward travel drops faster.
pub(crate) fn glide(mut v: [f64; 3], pos: [f64; 3], prev: [f64; 3], look: [f64; 3], yaw: f32, sprint: bool) -> [f64; 3] {
    let mut h = glide_h();
    let mut vert = if sprint { glide_v_sprint() } else { glide_v() };
    // The plane through the last position spanned by up and the look's side: its normal is the look's horizontal
    // part, so the distance is how far the player went forward.
    let n = (look[0] * look[0] + look[2] * look[2]).sqrt();
    let dist = if n > 1e-9 { ((pos[0] - prev[0]) * look[0] + (pos[2] - prev[2]) * look[2]).abs() / n } else { 0.0 };
    let min_dist = 0.15;
    if dist < min_dist {
        let drop = min_dist * 10.0 - dist * 10.0;
        vert += vert * drop * 8.0;
        h -= 0.02 * drop;
    }
    let r = (f64::from(yaw) + 90.0).to_radians();
    v[0] += r.cos() * h;
    v[2] += r.sin() * h;
    v[1] = vert;
    v
}

/// PacketDarkSteelPowerUse + PacketDarkSteelSFX on the server: a multi-jump the client made is checked (the boots,
/// the upgrade's state, the jumps left, the energy) before it is paid; the others hear and see it.
pub(crate) fn jump_from_client(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(uuid) = p.entity().uuid(host) else { return };
    let Some(boots) = worn(&*host, p, EquipmentSlot::Feet) else { return };
    let Some(level) = level_of(&boots, U::Jump) else { return };
    if !find(U::Jump, 1).is_some_and(|u| active(&*host, p, u)) {
        return;
    }
    let count = sv(|s| s.jumps.get(&uuid).copied().unwrap_or(0));
    if count >= level {
        return;
    }
    let cost = jump_cost(count);
    if player_energy(host, p, &boots) < cost {
        return;
    }
    sv(|s| s.jumps.insert(uuid, count + 1));
    use_player_energy(host, p, EquipmentSlot::Feet, cost);
    // doMultiplayerSFX for everyone else (the jumper's client made its own).
    let id = p.entity().id() as i32;
    let mut b = vec![S_JUMP_SFX];
    put_i32(&mut b, id);
    let all = host.players().server_players();
    for other in all {
        if other != p {
            let _ = other.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(b.clone()));
        }
    }
}

/// JumpUpgrade.doMultiplayerSFX: the jump sound and a puff of white dust under the feet.
pub(crate) fn jump_sfx(host: &mut dyn ClientHost, entity: i32, own: bool) {
    let Some(e) = host.entity(entity as u32) else { return };
    let Some(pos) = e.position(&*host) else { return };
    let v = if own { e.delta_movement(&*host).unwrap_or([0.0; 3]) } else { [0.0; 3] };
    let pitch = rand() as f32 * 0.5 + 0.75;
    let sound = SoundPlay::at("enderio:ds.jump", SoundSource::Players, pos).with_pitch(pitch);
    let _ = host.play_local_sound(&sound, 0);
    let Some(k) = DUST.get().copied() else { return };
    let n = (rand() * 10.0) as i32 + 5;
    for _ in 0..=n {
        let at = [pos[0] + (rand() * 0.5 - 0.25), pos[1], pos[2] + (rand() * 0.5 - 0.25)];
        let vel = [v[0] + (rand() * 0.5 - 0.25), v[1] / 2.0 + rand() * -0.5, v[2] + (rand() * 0.5 - 0.25)];
        let _ = host.add_particle(&ParticleOptions::dust(k, [1.0, 1.0, 1.0], 1.0), at, vel);
    }
}

/// The glider/elytra key with the elytra upgrade: on starts the glide in the air (isElytraFlying while active),
/// off ends it.
pub(crate) fn elytra_toggled(host: &mut dyn ServerHost, p: PlayerRef, on: bool) {
    let living = LivingRef::new(p.entity());
    if on {
        if !p.entity().on_ground(&*host).unwrap_or(true) && !living.is_gliding(&*host).unwrap_or(false) {
            let _ = living.start_gliding(host);
        }
    } else if living.is_gliding(&*host).unwrap_or(false) {
        let _ = living.stop_gliding(host);
    }
}

// ---- Sounds: the sound locator (SoundDetector) and padding (PaddingHandler)

/// DarkSteelConfig.soundLocatorRange and soundLocatorLifespan.
fn sound_range() -> f64 {
    f64::from(config::i32(k::SOUND_LOCATOR_RANGE))
}
fn sound_lifespan() -> i32 {
    config::i32(k::SOUND_LOCATOR_LIFESPAN).max(1)
}
/// DarkSteelConfig.cutoffDistance and pitchAdjust.
fn padding_cutoff() -> f64 {
    config::f64(k::PADDING_CUTOFF_DISTANCE)
}
fn padding_pitch() -> f32 {
    config::f32(k::PADDING_PITCH_ADJUST)
}

/// PaddingHandler.onPlaySoundEvent (quieter near sounds, lower pitch) and SoundDetector.onSound (sources queued, up
/// to 64).
pub(crate) fn play_sound(host: &mut dyn ClientHost, event: &mut PlaySoundEvent<'_>) {
    let Some(p) = host.local_player() else { return };
    let head = local_worn(&*host, EquipmentSlot::Head);
    let Some(head) = head else { return };
    if has_kind(&head, U::Padding)
        && let Some(snd) = event.sound.as_mut()
        && !snd.relative
    {
        let me = p.entity().block_position(&*host).unwrap_or([0; 3]);
        let d2 = (0..3).map(|i| (f64::from(me[i]) - snd.position[i]).powi(2)).sum::<f64>();
        let volume = (d2 / (padding_cutoff() * padding_cutoff())).clamp(0.1, 1.0) as f32;
        snd.volume *= volume;
        snd.pitch *= padding_pitch();
    }
    if !event.starting || !has_kind(&head, U::Sound) || !find(U::Sound, 0).is_some_and(|u| client_active(p.entity().id() as i32, u)) {
        return;
    }
    let o = event.original;
    let entity = match o.source {
        SoundSource::Blocks => false,
        SoundSource::Ambient | SoundSource::Hostile | SoundSource::Neutral | SoundSource::Players => true,
        _ => return,
    };
    cl(|c| {
        if c.armor.sounds.len() < 64 {
            c.armor.sounds.push((o.position, o.volume, entity));
        }
    });
}

/// SoundDetector.onClientTick: each queued source within range (and not too near) becomes a marker.
fn sound_tick(host: &mut dyn ClientHost, eid: i32) {
    let enabled = local_worn(&*host, EquipmentSlot::Head).is_some_and(|h| has_kind(&h, U::Sound))
        && find(U::Sound, 0).is_some_and(|u| client_active(eid, u));
    let eye = host.local_player().and_then(|p| p.entity().eye_position(&*host));
    cl(|c| {
        let a = &mut c.armor;
        a.particles.retain_mut(|(_, _, age)| {
            *age += 1;
            *age < sound_lifespan()
        });
        let queued = std::mem::take(&mut a.sounds);
        let (true, Some(eye)) = (enabled, eye) else { return };
        for (pos, volume, entity) in queued {
            let d2 = (0..3).map(|i| (pos[i] - eye[i]).powi(2)).sum::<f64>();
            let min = if entity { 4.0 } else { 49.0 };
            if d2 > min && d2 <= sound_range() * sound_range() {
                a.particles.push((pos, volume, 0));
            }
        }
    });
}

/// SoundParticle: a marker facing the camera at each source, seen through walls, growing and fading over its life.
/// TODO(sunrise: a textured world quad in `submit_custom_geometry`): Java draws IconEIO.SOUND; the quad is white.
pub(crate) fn draw_sounds(host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    let parts = cl(|c| c.armor.particles.clone());
    if parts.is_empty() {
        return;
    }
    let Some(look) = host.local_player().and_then(|p| p.entity().view_vector(host)) else { return };
    let right = norm(cross(look, [0.0, 1.0, 0.0]));
    let up = norm(cross(right, look));
    let mut quads = Vec::new();
    for (pos, volume, age) in parts {
        let mut age_scale = age as f32 / sound_lifespan() as f32;
        age_scale = (1.0 - age_scale * age_scale) * 1.03;
        if age_scale > 1.0 {
            age_scale = 2.0 - age_scale;
            age_scale *= age_scale;
        }
        let volume_scale = (volume / 3.0 + 0.5).clamp(0.5, 1.0);
        let scale = f64::from(0.5 * age_scale * volume_scale);
        // MathHelper.clamp((volume + 1) / 3, 0.6, 0.4): Java's bounds are swapped, so the alpha is 0.4 or 0.6.
        let alpha = ((volume + 1.0) / 3.0).clamp(0.4, 0.6);
        let argb = ((alpha * 255.0) as u32) << 24 | 0x00FF_FFFF;
        let c = |sr: f64, su: f64| [pos[0] + right[0] * sr + up[0] * su, pos[1] + right[1] * sr + up[1] * su, pos[2] + right[2] * sr + up[2] * su];
        quads.push(WorldQuad::new([c(-scale, -scale), c(scale, -scale), c(scale, scale), c(-scale, scale)], argb, WorldDepth::ThroughWalls));
    }
    let _ = event.draw.quads(&quads);
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f64; 3]) -> [f64; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l < 1e-9 { [1.0, 0.0, 0.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

/// SpeedController.handleFovUpdate: the field of view as if the speed upgrade's bonus weren't there.
pub(crate) fn fov(host: &dyn ClientHost, event: &mut ComputeFovModifierEvent) {
    let Some(legs) = local_worn(host, EquipmentSlot::Legs) else { return };
    if level_of(&legs, U::Speed).is_none() || custom_data(&legs).is_some_and(|c| gb(&c, SPEED_DISABLED)) {
        return;
    }
    let Some(h) = holder(&legs).filter(|h| h.energy > 0) else { return };
    let level = level_of(&legs, U::Speed).unwrap_or(1);
    let m = walk_amount(level, h.level);
    let living = LivingRef::new(event.player.entity());
    let (Some(v), Some(base)) = (living.attribute_value(host, "minecraft:movement_speed"), living.attribute_base(host, "minecraft:movement_speed")) else {
        return;
    };
    if base <= 0.0 {
        return;
    }
    // AbstractClientPlayer: the speed's share of the FOV is (speed / walk + 1) / 2; ours is taken out of it.
    let without = (v - base * m * (v / (base * (1.0 + m)))).max(0.0);
    let walk = 0.1;
    let share = |s: f64| (s / walk + 1.0) / 2.0;
    let raw = f64::from(event.raw) * share(without) / share(v);
    let scale = f64::from(event.effect_scale);
    event.modifier = (1.0 + scale * (raw - 1.0)) as f32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials() {
        assert_eq!(material(1, false), ([2, 5, 6, 2], 1.0));
        assert_eq!(material(2, true), ([5, 8, 12, 5], 4.0));
        // Only End Steel goes past diamond: 5% a point.
        assert_eq!(special_ratio(1, true, Kind::Chestplate), 0.0);
        assert!((special_ratio(2, false, Kind::Chestplate) - 0.10).abs() < 1e-6);
        assert!((special_ratio(2, true, Kind::Chestplate) - 0.20).abs() < 1e-6);
    }

    #[test]
    fn energy_per_damage() {
        let chest = item("enderio:dark_steel_chestplate").unwrap();
        // 100,000 / (16 * 35).
        assert_eq!(power_per_damage(chest, 100_000), 178);
        let sword = item("enderio:dark_steel_sword").unwrap();
        assert_eq!(power_per_damage(sword, 100_000), 50);
    }

    /// The config defaults are the constants these numbers were before they were read from the config.
    #[test]
    fn config_defaults_match_the_old_constants() {
        let walk = [0.15, 0.3, 0.45];
        let bonus = [1.0, 1.1, 1.5, 2.0, 2.5];
        for l in 1..=3 {
            for e in 0..5 {
                assert!((walk_amount(l, e) - walk[l as usize - 1] * bonus[e as usize]).abs() < 1e-12);
            }
        }
        assert_eq!((glide_h(), glide_v(), glide_v_sprint()), (0.03, -0.05, -0.15));
        assert_eq!((sound_range(), sound_lifespan(), padding_cutoff(), padding_pitch()), (40.0, 40, 15.0, 0.8));
        assert_eq!((fall_cost(), boots_jump_modifier()), (75, 1.5));
        assert_eq!((0..4).map(solar_gen).collect::<Vec<_>>(), [10, 40, 80, 160]);
        let pick = item("enderio:dark_steel_pickaxe").unwrap();
        assert_eq!(power_per_damage(pick, 100_000), 750);
        let shears = item("enderio:dark_steel_shears").unwrap();
        assert_eq!(power_per_damage(shears, 100_000), 250);
    }

    #[test]
    fn falls() {
        // 10 blocks with plenty: the whole fall taken for ceil(7 * 75).
        assert_eq!(fall_mitigation(10.0, 100_000), (525, None));
        // Only 150 stored: 2 blocks of it.
        assert_eq!(fall_mitigation(10.0, 150), (150, Some(8.0)));
    }

    #[test]
    fn jumps() {
        assert_eq!(jump_cost(0), 150);
        assert_eq!(jump_cost(1), 150 * 5);
        assert_eq!(jump_cost(2), 150 * 15);
    }

    #[test]
    fn glide_slows_the_fall() {
        let v = glide([0.0, -0.5, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0, false);
        assert!((v[1] - glide_v()).abs() < 1e-9);
        // Yaw 0 faces +z: the push goes along +z.
        assert!(v[2] > 0.0 && v[0].abs() < 1e-9);
        // Standing still in the air drops much faster.
        let w = glide([0.0, -0.5, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0, false);
        assert!(w[1] < v[1]);
    }
}
