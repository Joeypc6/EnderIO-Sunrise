//! Loot capacitors (base/loot/LootSelector `enderio:set_capacitor`, WeightedUpgrade, CapacitorHelper.addCapData,
//! ItemCapacitor's tooltip and glint, AnvilCapacitorRecipe): the `enderio:loot_capacitor` / `_alt` items a chest
//! rolls get a random base level and 1 to 5 random upgrades (Java's weighted counts), kept per key in `eiocap` on the
//! stack exactly as Java's NBT (`level`, a key's registry name for NAME upgrades, the key type's name for TYPE ones),
//! which `recipes::cap_of` reads for the machines; their name (`capname`), the note number (`capno`), the glint and a
//! random title (the stack's custom name) as LootSelector sets them. Two of the same kind combine in an anvil.
//!
//! Where it runs: Sunrise has no custom loot functions (only global loot modifiers, which see no table entry), so the
//! roll is done on the filled container's list (`container_loot_filled`) for every loot capacitor without `eiocap`:
//! Ender IO's tables give no other way to get one, and Java put `set_capacitor` on each of those entries. The roll uses
//! its own Java random (the hook lends none). The server has no translations: `capname` is written in English as a
//! dedicated 1.12 server wrote it; the chain of lang keys it was built from is kept too (`hz_capname`), so the client's
//! tooltip shows the name in the player's language.

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;

pub(crate) const LOOT_CAPS: [&str; 2] = ["enderio:loot_capacitor", "enderio:loot_capacitor_alt"];
const GLINT: &str = "minecraft:enchantment_glint_override";

// ---- Numbers (RecipeConfig)

// Read when used (`recipe.lootcap.*`; the defaults are 5.5, 1.0, 0.5, 0.1, 5.75, 0.0 and 1.0).

/// RecipeConfig.baseLevelIncrementMax / baseLevelIncrement / baseLevelIncrementChance.
fn base_inc_max() -> f32 {
    config::f32(k::LOOTCAP_BASE_LEVEL_INCREMENT_MAX)
}
fn base_inc() -> f32 {
    config::f32(k::LOOTCAP_BASE_LEVEL_INCREMENT)
}
fn base_inc_chance() -> f32 {
    config::f32(k::LOOTCAP_BASE_LEVEL_INCREMENT_CHANCE)
}
/// RecipeConfig.specialityLevelMin / Max / Bias, levelCostFactor.
fn spec_min() -> f32 {
    config::f32(k::LOOTCAP_SPECIALITY_LEVEL_MIN)
}
fn spec_max() -> f32 {
    config::f32(k::LOOTCAP_SPECIALITY_LEVEL_MAX)
}
fn spec_bias() -> f32 {
    config::f32(k::LOOTCAP_SPECIALITY_LEVEL_BIAS)
}
fn cost_factor() -> f32 {
    config::f32(k::LOOTCAP_LEVEL_COST_FACTOR)
}
/// The English `loot.capacitor.entry.count` and `loot.capacitor.title.count`.
const ENTRY_COUNT: i32 = 9;
const TITLE_COUNT: i32 = 24;

// ---- WeightedUpgrade (registration order: base, then machines' CapacitorKey)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SetType {
    /// The key's registry name.
    Name,
    /// The key type's name (every key of that type).
    Type,
}

#[derive(Debug)]
pub(crate) struct Upgrade {
    pub set: SetType,
    /// The NBT key: a registry name (Name) or a key type name (Type).
    pub key: &'static str,
    /// The legacy name getByRawString also knows (Name only).
    pub legacy: &'static str,
    /// `loot.capacitor.<lang>` and its English.
    pub lang: &'static str,
    pub english: &'static str,
    pub weight: i32,
}

const fn up(set: SetType, key: &'static str, legacy: &'static str, lang: &'static str, english: &'static str, weight: i32) -> Upgrade {
    Upgrade { set, key, legacy, lang, english, weight }
}

pub(crate) static UPGRADES: [Upgrade; 14] = [
    up(SetType::Type, "energy_intake", "", "intake", "Hungry %s", 20),
    up(SetType::Type, "energy_buffer", "", "buffer", "Insatiable %s", 20),
    up(SetType::Name, "enderio:block_alloy_smelter/use", "alloy_smelter_power_use", "smelting", "Smelting %s", 10),
    up(SetType::Type, "area", "", "area", "Big %s", 5),
    up(SetType::Name, "enderio:block_farm_station/bonus_size", "farm_bonus_size", "green", "Planting %s", 10),
    up(SetType::Name, "enderio:block_stirling_generator/gen", "stirling_power_gen", "red", "Hot %s", 10),
    up(SetType::Name, "enderio:block_powered_spawner/speed", "spawner_speedup", "mobby", "Villainous %s", 5),
    up(SetType::Name, "enderio:block_sag_mill/use", "sag_mill_power_use", "crushed", "Crushed %s", 15),
    up(SetType::Name, "enderio:block_slice_and_splice/use", "slice_power_use", "cleancut", "Clean Cut %s", 5),
    up(SetType::Name, "enderio:block_soul_binder/use", "soul_binder_power_use", "tight", "Tight %s", 5),
    up(SetType::Name, "enderio:block_painter/use", "painter_power_use", "aa", "Hiding %s", 10),
    up(SetType::Name, "enderio:block_vat/use", "vat_power_use", "wet", "Cooking %s", 8),
    up(SetType::Name, "enderio:block_combustion_generator/gen", "combustion_power_gen", "kaboom", "Explosive %s", 20),
    up(SetType::Name, "enderio:block_enhanced_combustion_generator/gen", "enhanced_combustion_power_gen", "fatman", "Atomic %s", 10),
];

/// LootSelector.weightedCount: (weight, upgrades).
const COUNTS: [(i32, usize); 5] = [(1, 5), (3, 4), (6, 3), (6, 2), (24, 1)];

/// WeightedRandom.getRandomItem: nextInt(total), then down the list.
fn weighted<T: Copy>(rand: &mut dyn RandomSource, items: &[(i32, T)]) -> T {
    let total: i32 = items.iter().map(|(w, _)| *w).sum();
    let mut i = rand.next_int_bound(total);
    for (w, v) in items {
        i -= w;
        if i < 0 {
            return *v;
        }
    }
    items[items.len() - 1].1
}

/// WeightedUpgrade.getByRawString.
pub(crate) fn by_raw(raw: &str) -> Option<usize> {
    UPGRADES.iter().position(|u| match u.set {
        SetType::Name => u.key == raw || u.legacy == raw,
        SetType::Type => u.key == raw,
    })
}

// ---- The roll (LootSelector.apply)

/// What a roll or an anvil decides: the base level and each upgrade's level, in the order the name is built.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rolled {
    pub base: f32,
    pub keys: Vec<(usize, f32)>,
}

fn base_level(rand: &mut dyn RandomSource) -> f32 {
    if rand.next_float() < 0.3 {
        1.0 + (rand.next_float() - rand.next_float()) * 0.5
    } else {
        1.0 + rand.next_float() + rand.next_float() + rand.next_float() + rand.next_float()
    }
}

fn random_level2(base: f32, rand: &mut dyn RandomSource) -> f32 {
    let mut result = base + rand.next_float() * (4.0 - base) / 3.0;
    // for (i = 1; i < 2; i++): once.
    result += rand.next_float() * 2.0;
    if result >= base + 1.0 {
        result -= rand.next_float() / 2.0;
    }
    result.min(4.75)
}

fn random_level(base: f32, rand: &mut dyn RandomSource) -> f32 {
    let a = random_level2(base - 0.6, rand);
    let b = random_level2(base + 0.5, rand);
    (a + b) / 2.0 - 0.5
}

pub(crate) fn roll(rand: &mut dyn RandomSource) -> Rolled {
    let mut keys: Vec<(usize, f32)> = Vec::new();
    let mut base = base_level(rand);
    let n = weighted(rand, &COUNTS);
    let ups: Vec<(i32, usize)> = UPGRADES.iter().enumerate().map(|(i, u)| (u.weight, i)).collect();
    for _ in 0..n {
        let k = weighted(rand, &ups);
        let mut level = random_level(base, rand);
        base = (base - level / 10.0 * rand.next_float()).max(0.5);
        match keys.iter_mut().find(|(i, _)| *i == k) {
            Some(e) => {
                level = level.max(e.1);
                e.1 = level;
            }
            None => keys.push((k, level)),
        }
    }
    Rolled { base, keys }
}

// ---- Names (buildBaseName, buildName)

fn base_key(level: f32) -> (&'static str, &'static str) {
    if level < 1.0 {
        ("enderio.loot.capacitor.baselevel.10", "%s Dud")
    } else if level < 1.5 {
        ("enderio.loot.capacitor.baselevel.15", "%s")
    } else if level < 2.5 {
        ("enderio.loot.capacitor.baselevel.25", "Enhanced %s")
    } else if level < 3.5 {
        ("enderio.loot.capacitor.baselevel.35", "Wonder %s")
    } else {
        ("enderio.loot.capacitor.baselevel.45", "Impossible %s")
    }
}

fn level_key(level: f32) -> (&'static str, &'static str) {
    if level < 1.0 {
        ("enderio.loot.capacitor.level.10", "Failed %s")
    } else if level < 1.5 {
        ("enderio.loot.capacitor.level.15", "Simple %s")
    } else if level < 2.5 {
        ("enderio.loot.capacitor.level.25", "Nice %s")
    } else if level < 3.0 {
        ("enderio.loot.capacitor.level.30", "Good %s")
    } else if level < 3.5 {
        ("enderio.loot.capacitor.level.35", "Enhanced %s")
    } else if level < 4.0 {
        ("enderio.loot.capacitor.level.40", "Premium %s")
    } else if level < 4.25 {
        ("enderio.loot.capacitor.level.42", "Incredibly %s")
    } else {
        ("enderio.loot.capacitor.level.45", "Unstable %s")
    }
}

const NAME_KEY: (&str, &str) = ("enderio.loot.capacitor.name", "Capacitor");

/// The lang keys the name is made of, each wrapping the one before (with their English).
pub(crate) fn name_chain(r: &Rolled) -> Vec<(String, &'static str)> {
    let mut out = vec![(NAME_KEY.0.to_owned(), NAME_KEY.1)];
    let b = base_key(r.base);
    out.push((b.0.to_owned(), b.1));
    for (k, v) in &r.keys {
        let u = &UPGRADES[*k];
        out.push((format!("enderio.loot.capacitor.{}", u.lang), u.english));
        let l = level_key(*v);
        out.push((l.0.to_owned(), l.1));
    }
    out
}

/// The chain put together, each part from `lookup` (the key's translation) or its English.
pub(crate) fn build_name(chain: &[(String, &str)], lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut name = String::new();
    for (i, (k, e)) in chain.iter().enumerate() {
        let part = lookup(k).unwrap_or_else(|| (*e).to_owned());
        name = if i == 0 { part } else { part.replacen("%s", &name, 1) };
    }
    name
}

/// The chain read back from the stack (`hz_capname`), for the client's own language.
fn stored_chain(d: &Compound) -> Vec<(String, &'static str)> {
    glist(d, "hz_capname").iter().filter_map(|t| if let Tag::String(s) = t { Some((s.to_string_lossy().to_string(), "%s")) } else { None }).collect()
}

// ---- The stack (CapacitorHelper.addCapData, NbtValue CAPNAME / CAPNO / GLINT)

/// The capacitor's data written onto `stack` (levels, name), as LootSelector and the anvil leave it.
fn write_caps(stack: &mut ItemStack, r: &Rolled) {
    let mut d = custom_data(stack).unwrap_or_default();
    let mut cap = gc(&d, "eiocap").cloned().unwrap_or_default();
    sf(&mut cap, "level", r.base);
    for (k, v) in &r.keys {
        sf(&mut cap, UPGRADES[*k].key, *v);
    }
    sc(&mut d, "eiocap", cap);
    let chain = name_chain(r);
    ss(&mut d, "capname", &build_name(&chain, &|_| None));
    d.insert(js("hz_capname"), Tag::List(chain.iter().map(|(k, _)| Tag::String(js(k))).collect()));
    set_custom_data(stack, d);
}

/// LootSelector.apply: the roll, the note number, the title and the glint.
pub(crate) fn make_loot(stack: &mut ItemStack, rand: &mut dyn RandomSource) {
    let r = roll(rand);
    write_caps(stack, &r);
    let mut d = custom_data(stack).unwrap_or_default();
    si(&mut d, "capno", rand.next_int_bound(ENTRY_COUNT));
    si(&mut d, "glinted", 1);
    set_custom_data(stack, d);
    let mut title = Compound::new();
    ss(&mut title, "translate", &format!("enderio.loot.capacitor.title.{}", rand.next_int_bound(TITLE_COUNT)));
    set_component(stack, "minecraft:custom_name", Some(Tag::Compound(title)));
    set_component(stack, GLINT, Some(Tag::Byte(1)));
}

fn has_caps(stack: &ItemStack) -> bool {
    custom_data(stack).is_some_and(|d| gc(&d, "eiocap").is_some())
}

/// A seed of its own for each roll (the container hook lends no random).
fn fresh_seed() -> i64 {
    static N: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64);
    t ^ N.fetch_add(0x5DEE_CE66D, std::sync::atomic::Ordering::Relaxed).rotate_left(17)
}

/// `enderio:set_capacitor` on the loot capacitors a container was filled with.
pub(crate) fn container_filled(event: &mut ContainerLootFilledEvent<'_, '_>) {
    let mut rand = LegacyRandomSource::new(fresh_seed());
    for i in 0..event.drops.len() {
        let Some(mut s) = event.drops.get(i) else { continue };
        if !LOOT_CAPS.contains(&sid(&s)) || has_caps(&s) {
            continue;
        }
        make_loot(&mut s, &mut rand);
        let _ = event.drops.set(i, s);
    }
}

// ---- The anvil (AnvilCapacitorRecipe)

/// CapacitorHelper.getCapDataRaw: every float in `eiocap` but `level`, in the compound's order.
fn raw_data(stack: &ItemStack) -> Option<Vec<(String, f32)>> {
    let d = custom_data(stack)?;
    let cap = gc(&d, "eiocap")?;
    Some(
        cap.iter()
            .filter(|(k, _)| key_str(k) != "level")
            .filter_map(|(k, v)| if let Tag::Float(b) = v { Some((key_str(k), f32::from_bits(*b))) } else { None })
            .collect(),
    )
}

/// getCapLevelRaw.
fn level_raw(stack: &ItemStack) -> f32 {
    custom_data(stack).and_then(|d| gc(&d, "eiocap").map(|c| gf(c, "level", 0.0))).unwrap_or(1.0)
}

fn combine2(rand: &mut dyn RandomSource, a: f32, b: f32) -> f32 {
    let min = if a < b { a } else { b };
    let center = if a < b { b } else { a };
    let offset_low = (center - min).max(spec_min());
    let max = (center + offset_low).min(spec_max());
    let offset_high = max - center;
    let g = rand.next_gaussian() as f32 + spec_bias();
    if g <= 0.0 { min.max(center + g * offset_low) } else { max.min(center + g * offset_high) }
}

/// The anvil's result: the levels combined, the output, the level cost (None when the pair doesn't combine).
pub(crate) fn combine(left: &ItemStack, right: &ItemStack) -> Option<(ItemStack, i32)> {
    // RecipeConfig.enableLootCapCombining; requireSameType: the same kind (id) on both sides, else any two loot capacitors.
    let same = if config::bool(k::LOOTCAP_REQUIRE_SAME_TYPE) { sid(left) == sid(right) } else { LOOT_CAPS.contains(&sid(right)) };
    if !config::bool(k::LOOTCAP_ENABLE_LOOT_CAP_COMBINING) || !LOOT_CAPS.contains(&sid(left)) || !same || left.count() > right.count() {
        return None;
    }
    let dl = raw_data(left)?;
    let dr = raw_data(right)?;
    if dl.is_empty() || dr.is_empty() {
        return None;
    }
    // (value, other value) per upgrade: the right's first when both have it, as Java's map ends up.
    let mut data: Vec<(usize, f32, Option<f32>)> = Vec::new();
    let mut seed = 0.0f32;
    for (k, v) in &dl {
        let u = by_raw(k)?;
        match data.iter_mut().find(|e| e.0 == u) {
            Some(e) => *e = (u, *v, None),
            None => data.push((u, *v, None)),
        }
        seed += v;
    }
    for (k, v) in &dr {
        let u = by_raw(k)?;
        match data.iter_mut().find(|e| e.0 == u) {
            Some(e) => *e = (u, *v, Some(e.1)),
            None => data.push((u, *v, None)),
        }
        seed += v;
    }
    let mut rand = LegacyRandomSource::new((seed * 1000.0) as i64);
    let mut keys = Vec::new();
    for (i, _) in UPGRADES.iter().enumerate() {
        if let Some((_, a, b)) = data.iter().find(|e| e.0 == i) {
            let v = match b {
                None => *a,
                Some(b) => combine2(&mut rand, *a, *b),
            };
            keys.push((i, v));
        }
    }
    let mut base = level_raw(left).max(level_raw(right));
    if base < base_inc_max() - base_inc() && rand.next_float() <= base_inc_chance() {
        base += base_inc();
    }
    let mut out = left.clone();
    write_caps(&mut out, &Rolled { base, keys });
    let cost = (base * base * cost_factor()) as i32 * out.count() as i32;
    Some((out, cost))
}

/// AnvilUpdateEvent: two loot capacitors of the same kind.
pub(crate) fn anvil_update(event: &mut AnvilUpdateEvent<'_>) {
    let Some(right) = event.inputs.right else { return };
    let Some((out, cost)) = combine(event.inputs.left, right) else { return };
    // setMaterialCost(stack size): as many from the right as the left has.
    event.edits.material_cost = out.count() as i32;
    event.edits.xp_cost = cost;
    event.edits.output = StackResult::Set(Some(out));
}

// ---- The tooltip (ItemCapacitor.addInformation)

const CAPACITORS: [&str; 5] = [
    "enderio:basic_capacitor",
    "enderio:double_layer_capacitor",
    "enderio:octadic_capacitor",
    "enderio:loot_capacitor",
    "enderio:loot_capacitor_alt",
];

pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    if !CAPACITORS.contains(&sid(stack)) {
        return;
    }
    lines.push((Text::literal(lang(host, "enderio.machine.tooltip.upgrade", "Machine Upgrade")), u32::MAX));
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    if shift {
        let l = lang(host, "enderio.machine.tooltip.upgrade.tooltip.detailed.line1", "Increases energy storage and speed / range of machines");
        lines.push((Text::literal(l), u32::MAX));
    }
    let Some(d) = custom_data(stack) else { return };
    if !has(&d, "glinted") {
        return;
    }
    let chain = stored_chain(&d);
    let name = if chain.is_empty() { gs(&d, "capname").unwrap_or_else(|| "(!%$&\u{a7}*&%*???".to_owned()) } else { build_name(&chain, &|k| host.translate(k)) };
    let no = gi(&d, "capno", 0);
    let entry = lang(host, &format!("enderio.loot.capacitor.entry.{no}"), "%s").replacen("%s", &name, 1);
    lines.push((Text::literal(entry), u32::MAX));
}

// ---- CapacitorKey value types (CapacitorKeyType of every Java key with a short name), for `recipes::key_type`

/// The key's CapacitorKeyType name, when Java declares the key.
pub(crate) fn java_key_type(key: &str) -> Option<&'static str> {
    KEY_TYPES.binary_search_by(|(k, _)| (*k).cmp(key)).ok().map(|i| KEY_TYPES[i].1)
}

/// (registry name, key type), sorted for the binary search.
const KEY_TYPES: [(&str, &str); 166] = [
    ("enderio:block_alloy_smelter/buffer", "energy_buffer"),
    ("enderio:block_alloy_smelter/intake", "energy_intake"),
    ("enderio:block_alloy_smelter/use", "energy_use"),
    ("enderio:block_attractor_obelisk/buffer", "energy_buffer"),
    ("enderio:block_attractor_obelisk/intake", "energy_intake"),
    ("enderio:block_attractor_obelisk/range", "area"),
    ("enderio:block_attractor_obelisk/use", "energy_use"),
    ("enderio:block_aversion_obelisk/buffer", "energy_buffer"),
    ("enderio:block_aversion_obelisk/intake", "energy_intake"),
    ("enderio:block_aversion_obelisk/range", "area"),
    ("enderio:block_aversion_obelisk/use", "energy_use"),
    ("enderio:block_buffer/buffer", "energy_buffer"),
    ("enderio:block_buffer/buffer_creative", "energy_buffer"),
    ("enderio:block_buffer/intake", "energy_intake"),
    ("enderio:block_buffer/intake_creative", "energy_intake"),
    ("enderio:block_buffer/use", "energy_use"),
    ("enderio:block_buffer/use_creative", "energy_use"),
    ("enderio:block_combustion_generator/buffer", "energy_buffer"),
    ("enderio:block_combustion_generator/efficiency", "amount"),
    ("enderio:block_combustion_generator/gen", "energy_gen"),
    ("enderio:block_combustion_generator/loss", "energy_loss"),
    ("enderio:block_combustion_generator/send", "energy_intake"),
    ("enderio:block_crafter/buffer", "energy_buffer"),
    ("enderio:block_crafter/intake", "energy_intake"),
    ("enderio:block_crafter/speed", "speed"),
    ("enderio:block_crafter/use", "energy_use"),
    ("enderio:block_crafter/use_craft", "energy_use"),
    ("enderio:block_dialing_device/buffer", "energy_buffer"),
    ("enderio:block_dialing_device/intake", "energy_intake"),
    ("enderio:block_dialing_device/use", "energy_use"),
    ("enderio:block_dialing_device/use_paper", "energy_use"),
    ("enderio:block_dialing_device/use_teleport", "energy_use"),
    ("enderio:block_ender_generator/buffer", "energy_buffer"),
    ("enderio:block_ender_generator/gen", "energy_gen"),
    ("enderio:block_ender_generator/loss", "energy_loss"),
    ("enderio:block_enhanced_alloy_smelter/buffer", "energy_buffer"),
    ("enderio:block_enhanced_alloy_smelter/double_op_chance", "amount"),
    ("enderio:block_enhanced_alloy_smelter/efficiency", "energy_buffer"),
    ("enderio:block_enhanced_alloy_smelter/intake", "energy_intake"),
    ("enderio:block_enhanced_alloy_smelter/use", "energy_use"),
    ("enderio:block_enhanced_combustion_generator/buffer", "energy_buffer"),
    ("enderio:block_enhanced_combustion_generator/efficiency", "energy_efficiency"),
    ("enderio:block_enhanced_combustion_generator/gen", "energy_gen"),
    ("enderio:block_enhanced_combustion_generator/loss", "energy_loss"),
    ("enderio:block_enhanced_combustion_generator/send", "energy_intake"),
    ("enderio:block_enhanced_sag_mill/buffer", "energy_buffer"),
    ("enderio:block_enhanced_sag_mill/double_op_chance", "amount"),
    ("enderio:block_enhanced_sag_mill/efficiency", "energy_efficiency"),
    ("enderio:block_enhanced_sag_mill/intake", "energy_intake"),
    ("enderio:block_enhanced_sag_mill/use", "energy_use"),
    ("enderio:block_enhanced_vat/buffer", "energy_buffer"),
    ("enderio:block_enhanced_vat/double_op_chance", "amount"),
    ("enderio:block_enhanced_vat/efficiency", "energy_efficiency"),
    ("enderio:block_enhanced_vat/intake", "energy_intake"),
    ("enderio:block_enhanced_vat/use", "energy_use"),
    ("enderio:block_enhanced_wired_charger/buffer", "energy_buffer"),
    ("enderio:block_enhanced_wired_charger/charge", "energy_use"),
    ("enderio:block_enhanced_wired_charger/intake", "energy_intake"),
    ("enderio:block_farm_station/base_size", "area"),
    ("enderio:block_farm_station/bonus_size", "area"),
    ("enderio:block_farm_station/boost", "amount"),
    ("enderio:block_farm_station/buffer", "energy_buffer"),
    ("enderio:block_farm_station/intake", "energy_intake"),
    ("enderio:block_farm_station/stacksize_limit", "amount"),
    ("enderio:block_farm_station/use", "energy_use"),
    ("enderio:block_franken_zombie_generator/buffer", "energy_buffer"),
    ("enderio:block_franken_zombie_generator/gen", "energy_gen"),
    ("enderio:block_franken_zombie_generator/loss", "energy_loss"),
    ("enderio:block_impulse_hopper/buffer", "energy_buffer"),
    ("enderio:block_impulse_hopper/intake", "energy_intake"),
    ("enderio:block_impulse_hopper/speed", "speed"),
    ("enderio:block_impulse_hopper/use", "energy_use"),
    ("enderio:block_impulse_hopper/use_item", "energy_use"),
    ("enderio:block_inhibitor_obelisk/buffer", "energy_buffer"),
    ("enderio:block_inhibitor_obelisk/intake", "energy_intake"),
    ("enderio:block_inhibitor_obelisk/range", "area"),
    ("enderio:block_inhibitor_obelisk/use", "energy_use"),
    ("enderio:block_inventory_panel_sensor/buffer", "energy_buffer"),
    ("enderio:block_inventory_panel_sensor/intake", "energy_intake"),
    ("enderio:block_inventory_panel_sensor/use", "energy_use"),
    ("enderio:block_lava_generator/buffer", "energy_buffer"),
    ("enderio:block_lava_generator/gen", "energy_gen"),
    ("enderio:block_lava_generator/loss", "energy_loss"),
    ("enderio:block_lava_generator/use", "amount"),
    ("enderio:block_machine_base/legacy_buffer", "energy_buffer"),
    ("enderio:block_machine_base/legacy_efficiency", "energy_efficiency"),
    ("enderio:block_machine_base/legacy_intake", "energy_intake"),
    ("enderio:block_machine_base/legacy_use", "energy_use"),
    ("enderio:block_machine_base/no_power", "energy_intake"),
    ("enderio:block_niard/buffer", "energy_buffer"),
    ("enderio:block_niard/delay", "amount"),
    ("enderio:block_niard/intake", "energy_intake"),
    ("enderio:block_niard/range", "area"),
    ("enderio:block_niard/use", "energy_use"),
    ("enderio:block_niard/work", "amount"),
    ("enderio:block_painter/buffer", "energy_buffer"),
    ("enderio:block_painter/intake", "energy_intake"),
    ("enderio:block_painter/use", "energy_use"),
    ("enderio:block_power_monitor/buffer", "energy_buffer"),
    ("enderio:block_power_monitor/intake", "energy_intake"),
    ("enderio:block_power_monitor/use", "energy_use"),
    ("enderio:block_powered_spawner/buffer", "energy_buffer"),
    ("enderio:block_powered_spawner/intake", "energy_intake"),
    ("enderio:block_powered_spawner/speed", "speed"),
    ("enderio:block_powered_spawner/use", "energy_use"),
    ("enderio:block_relocator_obelisk/buffer", "energy_buffer"),
    ("enderio:block_relocator_obelisk/intake", "energy_intake"),
    ("enderio:block_relocator_obelisk/range", "area"),
    ("enderio:block_relocator_obelisk/use", "energy_use"),
    ("enderio:block_sag_mill/buffer", "energy_buffer"),
    ("enderio:block_sag_mill/intake", "energy_intake"),
    ("enderio:block_sag_mill/use", "energy_use"),
    ("enderio:block_simple_alloy_smelter/buffer", "energy_buffer"),
    ("enderio:block_simple_alloy_smelter/intake", "energy_intake"),
    ("enderio:block_simple_alloy_smelter/loss", "energy_loss"),
    ("enderio:block_simple_alloy_smelter/use", "energy_use"),
    ("enderio:block_simple_crafter/buffer", "energy_buffer"),
    ("enderio:block_simple_crafter/intake", "energy_intake"),
    ("enderio:block_simple_crafter/speed", "speed"),
    ("enderio:block_simple_crafter/use", "energy_use"),
    ("enderio:block_simple_crafter/use_craft", "energy_use"),
    ("enderio:block_simple_sag_mill/buffer", "energy_buffer"),
    ("enderio:block_simple_sag_mill/intake", "energy_intake"),
    ("enderio:block_simple_sag_mill/loss", "energy_loss"),
    ("enderio:block_simple_sag_mill/use", "energy_use"),
    ("enderio:block_simple_stirling_generator/buffer", "energy_buffer"),
    ("enderio:block_simple_stirling_generator/gen", "energy_gen"),
    ("enderio:block_simple_stirling_generator/loss", "energy_loss"),
    ("enderio:block_simple_wired_charger/buffer", "energy_buffer"),
    ("enderio:block_simple_wired_charger/intake", "energy_intake"),
    ("enderio:block_simple_wired_charger/loss", "energy_loss"),
    ("enderio:block_simple_wired_charger/use", "energy_use"),
    ("enderio:block_slice_and_splice/buffer", "energy_buffer"),
    ("enderio:block_slice_and_splice/intake", "energy_intake"),
    ("enderio:block_slice_and_splice/use", "energy_use"),
    ("enderio:block_soul_binder/buffer", "energy_buffer"),
    ("enderio:block_soul_binder/intake", "energy_intake"),
    ("enderio:block_soul_binder/pitch", "amount"),
    ("enderio:block_soul_binder/use", "energy_use"),
    ("enderio:block_stirling_generator/buffer", "energy_buffer"),
    ("enderio:block_stirling_generator/efficiency", "speed"),
    ("enderio:block_stirling_generator/gen", "energy_gen"),
    ("enderio:block_stirling_generator/loss", "energy_loss"),
    ("enderio:block_tele_pad/buffer", "energy_buffer"),
    ("enderio:block_tele_pad/intake", "energy_intake"),
    ("enderio:block_tele_pad/use", "energy_use"),
    ("enderio:block_transceiver/buffer", "energy_buffer"),
    ("enderio:block_transceiver/intake", "energy_intake"),
    ("enderio:block_transceiver/ratio", "energy_efficiency"),
    ("enderio:block_transceiver/use", "energy_use"),
    ("enderio:block_vat/buffer", "energy_buffer"),
    ("enderio:block_vat/intake", "energy_intake"),
    ("enderio:block_vat/use", "energy_use"),
    ("enderio:block_weather_obelisk/buffer", "energy_buffer"),
    ("enderio:block_weather_obelisk/fluid_use", "energy_use"),
    ("enderio:block_weather_obelisk/intake", "energy_intake"),
    ("enderio:block_weather_obelisk/use", "energy_use"),
    ("enderio:block_wired_charger/buffer", "energy_buffer"),
    ("enderio:block_wired_charger/charge", "energy_use"),
    ("enderio:block_wired_charger/intake", "energy_intake"),
    ("enderio:block_wireless_charger/buffer", "energy_buffer"),
    ("enderio:block_wireless_charger/charge", "energy_use"),
    ("enderio:block_wireless_charger/intake", "energy_intake"),
    ("enderio:block_zombie_generator/buffer", "energy_buffer"),
    ("enderio:block_zombie_generator/gen", "energy_gen"),
    ("enderio:block_zombie_generator/loss", "energy_loss"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_are_the_old_constants() {
        assert_eq!((base_inc_max(), base_inc(), base_inc_chance()), (5.5, 1.0, 0.5));
        assert_eq!((spec_min(), spec_max(), spec_bias(), cost_factor()), (0.1, 5.75, 0.0, 1.0));
        assert!(config::bool(k::LOOTCAP_ENABLE_LOOT_CAP_COMBINING) && config::bool(k::LOOTCAP_REQUIRE_SAME_TYPE));
    }

    #[test]
    fn key_types() {
        assert!(KEY_TYPES.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(java_key_type("enderio:block_attractor_obelisk/range"), Some("area"));
        assert_eq!(java_key_type("enderio:block_stirling_generator/efficiency"), Some("speed"));
        assert_eq!(java_key_type("enderio:block_combustion_generator/efficiency"), Some("amount"));
        assert_eq!(java_key_type("enderio:block_alloy_smelter/use"), Some("energy_use"));
        assert_eq!(java_key_type("enderio:nothing/use"), None);
    }

    #[test]
    fn upgrades_resolve() {
        assert_eq!(by_raw("energy_intake"), Some(0));
        assert_eq!(by_raw("enderio:block_sag_mill/use"), Some(7));
        assert_eq!(by_raw("sag_mill_power_use"), Some(7));
        assert_eq!(by_raw("level"), None);
        for u in &UPGRADES {
            if u.set == SetType::Name {
                assert!(java_key_type(u.key).is_some(), "{}", u.key);
            }
        }
    }

    #[test]
    fn rolls_stay_in_range() {
        let mut r = LegacyRandomSource::new(42);
        for _ in 0..2000 {
            let x = roll(&mut r);
            assert!((1..=5).contains(&x.keys.len()) || x.keys.len() < 5);
            assert!(!x.keys.is_empty());
            assert!(x.base >= 0.5 && x.base <= 5.0, "{}", x.base);
            for (k, v) in &x.keys {
                assert!(*k < UPGRADES.len());
                assert!(*v <= 4.75, "{v}");
            }
            let mut seen = x.keys.iter().map(|k| k.0).collect::<Vec<_>>();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), x.keys.len());
        }
    }

    #[test]
    fn rolls_repeat_with_the_seed() {
        assert_eq!(roll(&mut LegacyRandomSource::new(7)), roll(&mut LegacyRandomSource::new(7)));
    }

    #[test]
    fn names() {
        let r = Rolled { base: 2.0, keys: vec![(0, 3.2), (12, 0.5)] };
        let chain = name_chain(&r);
        assert_eq!(build_name(&chain, &|_| None), "Failed Explosive Enhanced Hungry Enhanced Capacitor");
        let r = Rolled { base: 1.2, keys: vec![] };
        assert_eq!(build_name(&name_chain(&r), &|_| None), "Capacitor");
        assert_eq!(level_key(4.1).1, "Incredibly %s");
        assert_eq!(base_key(0.9).1, "%s Dud");
    }

    #[test]
    fn combining_is_bounded() {
        let mut r = LegacyRandomSource::new(3);
        for _ in 0..500 {
            let a = r.next_float() * 5.0;
            let b = r.next_float() * 5.0;
            let c = combine2(&mut r, a, b);
            assert!(c >= a.min(b) - 1e-6 && c <= spec_max() + 1e-6, "{a} {b} {c}");
        }
    }

    #[test]
    fn weighted_counts() {
        let mut r = LegacyRandomSource::new(11);
        let mut n = [0; 6];
        for _ in 0..4000 {
            n[weighted(&mut r, &COUNTS)] += 1;
        }
        // 24 of 40 are one upgrade, 1 of 40 five.
        assert!(n[1] > n[2] && n[2] > n[4] && n[4] > n[5] && n[0] == 0);
    }
}
