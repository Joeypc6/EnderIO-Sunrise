//! Capacitors and their scalers (base/capacitor/*), and Ender IO's machine recipes read from the content's
//! `data/enderio/recipe/` (the types the content generator writes), cached until the recipe table changes.

use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

// ---- Scalers (ScalerFactory)

#[derive(Clone, Debug)]
pub(crate) enum Scaler {
    Invalid,
    Identity,
    Linear08,
    Quadratic,
    Quadratic18,
    Cubic,
    Fixed,
    Chemical,
    Cent,
    /// IndexedScaler(scale, data), times a factor (BURNTIME is /100).
    Indexed(f32, Vec<f32>, f32),
}

fn indexed(step: f32, data: &[f32]) -> Scaler {
    Scaler::Indexed(step, data.to_vec(), 1.0)
}

impl Scaler {
    pub(crate) fn parse(v: &serde_json::Value) -> Scaler {
        if let Some(o) = v.get("indexed") {
            let step = o.get("step").and_then(|s| s.as_f64()).unwrap_or(1.0) as f32;
            let data: Vec<f32> = o
                .get("data")
                .and_then(|d| d.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect())
                .unwrap_or_default();
            return if data.is_empty() { Scaler::Invalid } else { indexed(step, &data) };
        }
        let Some(s) = v.as_str() else { return Scaler::Invalid };
        // ScalerFactory.fromString: "idx(step)v0:v1:..."
        if let Some(rest) = s.strip_prefix("idx(")
            && let Some((step, values)) = rest.split_once(')')
        {
            let step = step.trim().parse::<f32>().unwrap_or(1.0);
            let data: Vec<f32> = values.split(':').filter_map(|x| x.trim().parse().ok()).collect();
            return if data.is_empty() { Scaler::Invalid } else { indexed(step, &data) };
        }
        match s {
            "IDENTITY" => Scaler::Identity,
            "LINEAR_0_8" => Scaler::Linear08,
            "QUADRATIC" => Scaler::Quadratic,
            "QUADRATIC_1_8" => Scaler::Quadratic18,
            "CUBIC" => Scaler::Cubic,
            "OCTADIC_1_8" => indexed(0.5, &[0.0, 0.5, 1.0, 3.0, 2.0, 4.0, 8.0, 10.0, 16.0]),
            "POWER" => indexed(1.0, &[0.0, 1.0, 3.0, 5.0, 8.0, 13.0, 18.0]),
            "CHARGE" => indexed(1.0, &[1000.0, 100.0, 60.0, 20.0, 10.0, 1.0]),
            "SPEED" => indexed(1.0, &[100.0, 20.0, 10.0, 2.0, 1.0]),
            "POWER10" => indexed(1.0, &[0.0, 1.0, 2.0, 10.0, 20.0, 40.0]),
            "RANGE" => indexed(1.0, &[0.0, 4.0, 6.0, 10.0, 17.0, 24.0]),
            "FIXED" => Scaler::Fixed,
            "SPAWNER" => indexed(1.0, &[0.0, 1.0, 5.0, 10.0, 20.0, 40.0]),
            "BURNTIME" => Scaler::Indexed(1.0, vec![0.8, 1.0, 1.25, 1.5, 1.5, 2.0, 2.5], 0.01),
            "CHEMICAL" => Scaler::Chemical,
            "DROPOFF" => indexed(1.0, &[1.0, 1.0, 1.333_333_4, 2.0, 2.5, 3.0, 3.25]),
            "CENT" => Scaler::Cent,
            _ => Scaler::Invalid,
        }
    }

    pub(crate) fn scale(&self, l: f32) -> f32 {
        match self {
            Scaler::Invalid => 0.0,
            Scaler::Identity => l.max(0.0),
            Scaler::Linear08 => l.clamp(0.0, 8.0),
            Scaler::Quadratic => 2f32.powf(l - 1.0),
            Scaler::Quadratic18 => 2f32.powf(l - 1.0).clamp(1.0, 8.0),
            Scaler::Cubic => 3f32.powf(l - 1.0),
            Scaler::Fixed => 1.0,
            Scaler::Chemical => 1.0 + (l - 1.0) * 0.25,
            Scaler::Cent => 0.01,
            // IndexedScaler.scaleValue: linear interpolation, clamped at both ends.
            Scaler::Indexed(step, v, factor) => {
                let x = l / *step;
                let i = x as i32;
                let f = x - i as f32;
                let out = if i < 0 {
                    v[0]
                } else if i as usize >= v.len() - 1 {
                    v[v.len() - 1]
                } else {
                    (1.0 - f) * v[i as usize] + f * v[i as usize + 1]
                };
                out * factor
            }
        }
    }
}

/// A capacitor's data: NONE (no capacitor), the regular ones' level, or a loot capacitor's `eiocap`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cap {
    pub none: bool,
    pub level: f32,
    /// eiocap's own values: key registry name or key type name -> unscaled value.
    pub keys: Vec<(String, f32)>,
}

impl Cap {
    pub(crate) fn none() -> Cap {
        Cap { none: true, level: 0.0, keys: Vec::new() }
    }
    pub(crate) fn basic() -> Cap {
        Cap { none: false, level: 1.0, keys: Vec::new() }
    }
    /// getUnscaledValue: the key's own value, then its type's, then the level (NBTCapacitorData's order).
    pub(crate) fn unscaled(&self, key: &str) -> f32 {
        if self.none {
            return 0.0;
        }
        let ty = key_type(key);
        self.keys
            .iter()
            .find(|(k, _)| k == key)
            .or_else(|| self.keys.iter().find(|(k, _)| k == ty))
            .map_or(self.level, |(_, v)| *v)
    }
    /// CapacitorHelper.increaseCapacitorLevel: every non-zero unscaled value plus `by`.
    pub(crate) fn increased(&self, by: f32) -> Cap {
        if self.none {
            return self.clone();
        }
        Cap {
            none: false,
            level: if self.level != 0.0 { self.level + by } else { 0.0 },
            keys: self.keys.iter().map(|(k, v)| (k.clone(), if *v != 0.0 { v + by } else { 0.0 })).collect(),
        }
    }
}

/// CapacitorKeyType of a key, by its short name.
fn key_type(key: &str) -> &'static str {
    // Java's own type for the key (a range is AREA, the Stirling's efficiency SPEED...), then by its short name.
    if let Some(t) = crate::loot_caps::java_key_type(key) {
        return t;
    }
    match key.rsplit('/').next().unwrap_or("") {
        "intake" | "legacy_intake" => "energy_intake",
        "buffer" | "legacy_buffer" => "energy_buffer",
        "use" | "legacy_use" => "energy_use",
        "loss" => "energy_loss",
        "gen" => "energy_gen",
        "efficiency" | "legacy_efficiency" => "energy_efficiency",
        "speed" => "speed",
        "area" => "area",
        _ => "amount",
    }
}

pub(crate) const CAPACITORS: [&str; 5] = [
    "enderio:basic_capacitor",
    "enderio:double_layer_capacitor",
    "enderio:octadic_capacitor",
    "enderio:loot_capacitor",
    "enderio:loot_capacitor_alt",
];

/// CapacitorHelper.getCapacitorDataFromItemStack: `eiocap` first, else the regular capacitors by id.
pub(crate) fn cap_of(stack: &ItemStack) -> Option<Cap> {
    if let Some(eio) = custom_data(stack).and_then(|c| gc(&c, "eiocap").cloned()) {
        let level = gf(&eio, "level", -1.0);
        if (0.0..10.0).contains(&level) {
            let keys = eio
                .iter()
                .filter(|(k, _)| key_str(k) != "level")
                .filter_map(|(k, v)| {
                    let v = match v {
                        Tag::Float(b) => f32::from_bits(*b),
                        Tag::Double(b) => f64::from_bits(*b) as f32,
                        Tag::Int(i) => *i as f32,
                        _ => return None,
                    };
                    Some((key_str(k), v))
                })
                .collect();
            return Some(Cap { none: false, level, keys });
        }
    }
    let level = match sid(stack) {
        "enderio:basic_capacitor" => 1.0,
        "enderio:double_layer_capacitor" => 2.0,
        "enderio:octadic_capacitor" => 3.0,
        // DefaultCapacitorData SPECIAL and SPECIAL2 (the loot capacitors without their NBT): level 1.
        "enderio:loot_capacitor" | "enderio:loot_capacitor_alt" => 1.0,
        _ => return None,
    };
    Some(Cap { none: false, level, keys: Vec::new() })
}

// ---- Ingredients matched in mod memory (resolved once per load, as the API asks)

#[derive(Clone, Debug)]
pub(crate) struct Ing {
    pub json: String,
    /// Exact item keys when the ingredient is component-independent; else matched by the host (`test`).
    pub keys: Option<HashSet<ItemKey>>,
    pub order: Vec<String>,
    pub raw: Option<Ingredient>,
}

impl Ing {
    pub(crate) fn test(&self, host: &dyn Host, s: &ItemStack) -> bool {
        match (&self.keys, &self.raw) {
            (Some(k), _) => k.contains(&s.item()),
            (None, Some(r)) => r.test(host, s),
            _ => false,
        }
    }
    /// The test without a host: exact keys only (component-dependent ingredients match nothing here).
    pub(crate) fn test_keys(&self, s: &ItemStack) -> bool {
        self.keys.as_ref().is_some_and(|k| k.contains(&s.item()))
    }
}

pub(crate) fn ingredient(host: &dyn Host, v: &serde_json::Value) -> Option<Ing> {
    let json = v.to_string();
    let raw = host.recipe_ingredient(&json).ok().flatten()?;
    let keys = raw.item_keys(host).ok().map(|k| k.iter().copied().collect());
    Some(Ing { json, keys, order: raw.order.clone(), raw: Some(raw) })
}

// ---- The recipes

pub(crate) struct AlloyRecipe {
    pub uid: String,
    pub energy: i32,
    pub exp: f32,
    pub inputs: Vec<(Ing, u32)>,
    pub output: ItemStack,
    pub dedupe: bool,
    /// Read by the JEI category (it leaves the synthetic recipes out).
    pub synthetic: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Bonus {
    None,
    Multiply,
    ChanceOnly,
}

impl Bonus {
    pub(crate) fn chances(self) -> bool {
        self != Bonus::None
    }
    pub(crate) fn multiply(self) -> bool {
        self == Bonus::Multiply
    }
}

pub(crate) struct SagRecipe {
    pub uid: String,
    pub energy: i32,
    pub bonus: Bonus,
    pub input: Ing,
    pub count: u32,
    pub outputs: Vec<(ItemStack, f32)>,
}

#[derive(Clone, Debug)]
pub(crate) struct Ball {
    pub item: String,
    pub grinding: f32,
    pub chance: f32,
    pub power: f32,
    pub durability: i32,
}

pub(crate) struct Caches {
    stamp: Vec<(usize, usize)>,
    pub keys: HashMap<String, (f32, Scaler)>,
    pub alloy: Vec<AlloyRecipe>,
    pub sag: Vec<SagRecipe>,
    pub balls: Vec<Ball>,
    /// The phase-2 machines' recipes (machines2.rs).
    pub more: crate::machines2::Recipes,
    /// For the menus' slot rules (no host there): what smelts, what burns, what any alloy / SAG recipe takes.
    pub smeltable: HashSet<ItemKey>,
    pub fuels: HashSet<ItemKey>,
    pub alloy_items: HashSet<ItemKey>,
    pub sag_items: HashSet<ItemKey>,
}

impl Caches {
    /// The key's value at `cap` (`getFloat`): base times the scaler at the unscaled value.
    pub(crate) fn float(&self, key: &str, cap: &Cap) -> f32 {
        match self.keys.get(key) {
            Some((base, scaler)) => {
                if key.ends_with("/loss") && cap.none {
                    // A loss key at NONE is still read (getFloat), with the level 0 scaler value.
                    return base * scaler.scale(0.0);
                }
                base * scaler.scale(cap.unscaled(key))
            }
            None => 0.0,
        }
    }
    /// `get`: the float value truncated.
    pub(crate) fn int(&self, key: &str, cap: &Cap) -> i32 {
        self.float(key, cap) as i32
    }
    /// getDefaultFloat: the value at level 1.
    pub(crate) fn default_float(&self, key: &str) -> f32 {
        self.float(key, &Cap::basic())
    }
    pub(crate) fn ball(&self, item: &str) -> Option<&Ball> {
        self.balls.iter().find(|b| b.item == item)
    }
    /// The alloy recipes in force: the synthetic ones (double and triple inputs) only while
    /// `recipe.createSyntheticRecipes` is on (RecipeConfig; read when used, the cache keeps both).
    pub(crate) fn alloys(&self) -> impl Iterator<Item = &AlloyRecipe> {
        let synthetic = crate::config::bool(crate::config::k::ALLOY_CREATE_SYNTHETIC_RECIPES);
        self.alloy.iter().filter(move |r| synthetic || !r.synthetic)
    }
    pub(crate) fn alloy_by_uid(&self, uid: &str) -> Option<&AlloyRecipe> {
        self.alloys().find(|r| r.uid == uid)
    }
    pub(crate) fn sag_by_uid(&self, uid: &str) -> Option<&SagRecipe> {
        self.sag.iter().find(|r| r.uid == uid)
    }
}

static CACHE: Mutex<Option<Arc<Caches>>> = Mutex::new(None);

const RECIPE_TYPES: [&str; 4] = ["enderio:capacitor", "enderio:alloy_smelting", "enderio:sag_milling", "enderio:grinding_ball"];

static RECIPE_GEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The recipes or tags changed (`tags_updated`, `recipes_received`): the caches are made again.
pub(crate) fn recipes_changed() {
    RECIPE_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The data load the caches are of. The host answers each `recipes_of_type` with a new copy, so a table's address
/// can't tell a reload (it never matched, and every machine tick made all the caches again); the tables are asked
/// only while nothing is kept. While every table is empty (outside a world, data not loaded) nothing is kept.
fn stamp(host: &dyn Host) -> Option<Vec<(usize, usize)>> {
    let empty = RECIPE_TYPES
        .iter()
        .chain(crate::machines2::RECIPE_TYPES.iter())
        .all(|t| host.recipes_of_type(t).is_empty());
    (!empty).then(|| vec![(RECIPE_GEN.load(std::sync::atomic::Ordering::Relaxed), 0)])
}

/// The caches for the recipe table in force (made again when it changes: a reload or new tags).
pub(crate) fn caches(host: &dyn Host) -> Arc<Caches> {
    ensure_ids(host);
    let load = RECIPE_GEN.load(std::sync::atomic::Ordering::Relaxed);
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = g.as_ref().filter(|c| c.stamp == [(load, 0)]) {
        return c.clone();
    }
    let Some(now) = stamp(host) else { return Arc::new(build(host, Vec::new())) };
    let c = Arc::new(build(host, now));
    *g = Some(c.clone());
    c
}

/// The caches if made (for code without a host, the menu's slot rules).
pub(crate) fn cached() -> Option<Arc<Caches>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn result(host: &dyn Host, v: &serde_json::Value) -> Option<ItemStack> {
    host.recipe_result(&v.to_string()).ok().flatten()
}

fn build(host: &dyn Host, stamp: Vec<(usize, usize)>) -> Caches {
    let mut keys = HashMap::new();
    for r in host.recipes_of_type("enderio:capacitor").iter() {
        let Some(key) = r.json.get("key").and_then(|k| k.as_str()) else { continue };
        let base = r.json.get("base").and_then(|b| b.as_f64()).unwrap_or(0.0) as f32;
        keys.insert(key.to_owned(), (base, Scaler::parse(r.json.get("scaler").unwrap_or(&serde_json::Value::Null))));
    }
    // AlloyRecipeManager.addRecipe: deduped, synthetic or plain, in the XML's order.
    let mut alloy = Vec::new();
    for r in host.recipes_of_type("enderio:alloy_smelting").iter() {
        let j = &r.json;
        let Some(output) = j.get("output").and_then(|o| result(host, o)) else { continue };
        let energy = j.get("energy").and_then(|e| e.as_i64()).unwrap_or(0) as i32;
        let exp = j.get("experience").and_then(|e| e.as_f64()).unwrap_or(0.0) as f32;
        let mut inputs = Vec::new();
        let mut ok = true;
        for i in j.get("inputs").and_then(|i| i.as_array()).cloned().unwrap_or_default() {
            let count = i.get("count").and_then(|c| c.as_u64()).unwrap_or(1) as u32;
            match i.get("ingredient").and_then(|v| ingredient(host, v)) {
                Some(ing) => inputs.push((ing, count)),
                None => ok = false,
            }
        }
        if !ok || inputs.is_empty() || inputs.len() > 3 {
            continue;
        }
        let dedupe = (0..inputs.len()).any(|a| (a + 1..inputs.len()).any(|b| inputs[a].0.json == inputs[b].0.json));
        let max_of = |id: &str| max_stack_id(host, id).unwrap_or(64);
        let first_max = inputs[0].0.order.first().map_or(64, |i| max_of(i));
        let synth = !dedupe
            && inputs.len() == 1
            && inputs[0].1 <= first_max / 3
            && output.count() <= max_of(sid(&output)) / 3;
        if synth {
            // addSyntheticRecipe: 1+1+1, 1+2, 2+1, 1+1, 3, 2, then the recipe itself.
            let (ing, c) = (inputs[0].0.clone(), inputs[0].1);
            let shapes = [(vec![c, c, c], 3), (vec![c, 2 * c], 3), (vec![2 * c, c], 3), (vec![c, c], 2), (vec![3 * c], 3), (vec![2 * c], 2)];
            for (k, (shape, mult)) in shapes.into_iter().enumerate() {
                let Some(out) = with_count(&output, output.count() * mult) else { continue };
                alloy.push(AlloyRecipe {
                    uid: format!("{}#{k}", r.id),
                    energy: energy * mult as i32,
                    exp,
                    inputs: shape.into_iter().map(|n| (ing.clone(), n)).collect(),
                    output: out,
                    dedupe: false,
                    synthetic: true,
                });
            }
        }
        alloy.push(AlloyRecipe { uid: r.id.clone(), energy, exp, inputs, output, dedupe, synthetic: false });
    }
    let mut sag = Vec::new();
    for r in host.recipes_of_type("enderio:sag_milling").iter() {
        let j = &r.json;
        let Some(input) = j.get("input").and_then(|v| ingredient(host, v)) else { continue };
        let bonus = match j.get("bonus").and_then(|b| b.as_str()).unwrap_or("multiply_output") {
            "none" => Bonus::None,
            "chance_only" => Bonus::ChanceOnly,
            _ => Bonus::Multiply,
        };
        let mut outputs = Vec::new();
        for o in j.get("outputs").and_then(|o| o.as_array()).cloned().unwrap_or_default() {
            let count = o.get("count").and_then(|c| c.as_u64()).unwrap_or(1) as u32;
            let chance = o.get("chance").and_then(|c| c.as_f64()).unwrap_or(1.0) as f32;
            // A tag output is the tag's first item at load time; an empty tag drops the output.
            let item = if let Some(id) = o.get("item").and_then(|i| i.as_str()) {
                item_key(id).map(|_| id.to_owned())
            } else if let Some(tag) = o.get("tag").and_then(|t| t.as_str()) {
                ingredient(host, &serde_json::Value::String(format!("#{tag}"))).and_then(|i| i.order.first().cloned())
            } else {
                None
            };
            if let Some(s) = item.and_then(|i| new_stack(&i, count.max(1))) {
                outputs.push((s, chance));
            }
        }
        sag.push(SagRecipe {
            uid: r.id.clone(),
            energy: j.get("energy").and_then(|e| e.as_i64()).unwrap_or(0) as i32,
            bonus,
            input,
            count: j.get("count").and_then(|c| c.as_u64()).unwrap_or(1) as u32,
            outputs,
        });
    }
    let mut balls = Vec::new();
    for r in host.recipes_of_type("enderio:grinding_ball").iter() {
        let j = &r.json;
        let Some(item) = j.get("item").and_then(|i| i.as_str()) else { continue };
        if item_key(item).is_none() {
            continue;
        }
        let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
        balls.push(Ball {
            item: item.to_owned(),
            grinding: f("grinding"),
            chance: f("chance"),
            power: f("power"),
            durability: j.get("durability").and_then(|d| d.as_i64()).unwrap_or(1) as i32,
        });
    }
    let more = crate::machines2::build_recipes(host);
    let mut smeltable = HashSet::new();
    for r in host.recipes_of_type("minecraft:smelting").iter() {
        for i in &r.ingredients {
            if let Ok(k) = i.item_keys(host) {
                smeltable.extend(k.iter().copied());
            }
        }
    }
    let fuels = host.item_keys().into_iter().filter(|k| host.item_burn_time(*k).unwrap_or(0) > 0).collect();
    let keys_of = |i: &Ing| i.keys.clone().unwrap_or_default();
    let alloy_items = alloy.iter().flat_map(|r| r.inputs.iter().flat_map(|(i, _)| keys_of(i))).collect();
    let sag_items = sag.iter().flat_map(|r| keys_of(&r.input)).collect();
    Caches { stamp, keys, alloy, sag, balls, more, smeltable, fuels, alloy_items, sag_items }
}

/// Vanilla smelting (`VanillaSmeltingRecipe` / `FurnaceRecipes.getSmeltingResult`): the result and its XP.
pub(crate) fn smelt(host: &dyn Host, stack: &ItemStack) -> Option<(ItemStack, f32)> {
    let level = host.level(host.dimension())?;
    let one = with_count(stack, 1)?;
    let id = Identifier::parse("minecraft:smelting").ok()?;
    let m = level.recipe_for(host, &id, &RecipeInput::Single(one)).ok().flatten()?;
    Some((m.output, m.experience))
}

pub(crate) fn burn_time(host: &dyn Host, stack: &ItemStack) -> i32 {
    host.item_burn_time(stack.item()).unwrap_or(0).max(0)
}

pub(crate) fn remainder(host: &dyn Host, stack: &ItemStack) -> Option<ItemStack> {
    host.item_crafting_remainder(stack)
}
