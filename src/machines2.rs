//! The phase-2 machines (spec-machines 2.5-2.13, 3.2.4-3.2.12): the combustion and zombie generator families, the
//! vat, the soul binder with the soul vial, the slice'n'splice, the enchanter, the fluid tanks, the wired chargers and
//! the painting machine. The framework (capacitors, energy, tasks, side IO, redstone, the item keeping its NBT) is
//! machine.rs's; this module adds each machine's own rules, their fluids (to the mB, under Java's field names), their
//! screens and slot rules.
//!
//! On the fork the tanks meet the world through its capabilities:
//! - other blocks reach the tanks through `FLUIDS` (`MachineFluids`, SmartTankFluidMachineHandler's per-face rules);
//! - side fluid IO goes through the neighbours' `FLUIDS` in transactions;
//! - fluid containers (in a hand, in a tank's slots) through `ITEM_FLUIDS`, and the chargers charge through
//!   `ITEM_ENERGY`, both asked of the stack at an `ItemPlace`; a stack in the machine's own slots (the block entity is
//!   out of the world during its tick) is lent to a scratch place (`Scratch`) for the call;
//! - Ender IO's buckets and its fluid tank item answer `ITEM_FLUIDS` themselves.

use crate::config;
use crate::machine::*;
use crate::recipes::{Caches, Ing, ingredient, result};
use crate::ui::{ICON_CAPACITOR, button, fill, icon, inside, power_bar, progress, rft, spr, text};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

// ---- Fluids (base/fluid/Fluids.java): ids, temperatures, buckets

/// The fluids a screen names by number (data slots carry the number + 1).
pub(crate) const FLUID_IDS: [&str; 12] = [
    "minecraft:water", "minecraft:lava", "enderio:nutrient_distillation", "enderio:ender_distillation",
    "enderio:vapor_of_levity", "enderio:hootch", "enderio:rocket_fuel", "enderio:fire_water", "enderio:xp_juice",
    "enderio:liquid_sunshine", "enderio:cloud_seed", "enderio:cloud_seed_concentrated",
];
const XP: &str = "enderio:xp_juice";
const NUTRIENT: &str = "enderio:nutrient_distillation";
const ENDER: &str = "enderio:ender_distillation";

fn fluid_no(f: Option<&str>) -> i32 {
    f.and_then(|f| FLUID_IDS.iter().position(|x| *x == f)).map_or(0, |i| i as i32 + 1)
}

pub(crate) fn fluid_of_no(n: i32) -> Option<&'static str> {
    (n >= 1).then(|| FLUID_IDS.get(n as usize - 1).copied()).flatten()
}

/// Fluid.getTemperature in kelvin: Forge's 300, lava 1300, Ender IO's own.
pub(crate) fn temperature(f: &str) -> f64 {
    match f {
        "minecraft:lava" => 1300.0,
        "enderio:fire_water" => 2000.0,
        ENDER => 175.0,
        "enderio:vapor_of_levity" => 5.0,
        _ => 300.0,
    }
}

/// Ender IO's buckets (the fork's world fluids' buckets) and vanilla's, by the fluid.
pub(crate) fn bucket_of(f: &str) -> Option<String> {
    match f {
        "minecraft:water" => Some("minecraft:water_bucket".into()),
        "minecraft:lava" => Some("minecraft:lava_bucket".into()),
        _ if f.starts_with("enderio:") && FLUID_IDS.contains(&f) => Some(format!("{f}_bucket")),
        _ => None,
    }
}

pub(crate) fn fluid_id(host: &dyn Host, r: &FluidResource) -> Option<String> {
    r.fluid().key().map(|k| k.id(host).unwrap_or_default().to_owned())
}

pub(crate) fn fluid_res(host: &dyn Host, f: &str, n: u32) -> Option<FluidResource> {
    let k = host.fluid_key(f)?;
    Some(FluidResource::of(&FluidStack::new(k, n.max(1))))
}

// ---- Tanks (EC SmartTank), kept as Java's: {FluidName, Amount}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tank {
    pub fluid: Option<String>,
    pub amount: i32,
    pub capacity: i32,
}

impl Tank {
    pub(crate) fn room(&self) -> i32 {
        (self.capacity - self.amount).max(0)
    }
    pub(crate) fn takes(&self, f: &str) -> bool {
        self.fluid.as_deref().is_none_or(|x| x == f)
    }
    /// fillInternal: what fits of `f`.
    pub(crate) fn fill(&mut self, f: &str, n: i32, execute: bool) -> i32 {
        if !self.takes(f) || n <= 0 {
            return 0;
        }
        let k = n.min(self.room());
        if execute && k > 0 {
            self.fluid = Some(f.to_owned());
            self.amount += k;
        }
        k
    }
    /// removeFluidAmount.
    pub(crate) fn remove(&mut self, n: i32) -> i32 {
        let k = n.min(self.amount).max(0);
        self.amount -= k;
        if self.amount <= 0 {
            self.amount = 0;
            self.fluid = None;
        }
        k
    }
}

fn read_tank(n: &Compound, key: &str, capacity: i32) -> Tank {
    let Some(t) = gc(n, key) else { return Tank { fluid: None, amount: 0, capacity } };
    let amount = gi(t, "Amount", 0).max(0);
    let fluid = gs(t, "FluidName").filter(|f| amount > 0 && !f.is_empty());
    Tank { amount: if fluid.is_some() { amount } else { 0 }, fluid, capacity }
}

fn tank_nbt(t: &Tank) -> Compound {
    let mut c = Compound::new();
    // Every key is written either way: the handlers' `merge_data` merges compounds deeply, so a key left out would
    // keep its old value (an emptied tank kept its fluid).
    match &t.fluid {
        Some(f) if t.amount > 0 => {
            ss(&mut c, "FluidName", f);
            si(&mut c, "Amount", t.amount);
        }
        _ => {
            ss(&mut c, "FluidName", "");
            si(&mut c, "Amount", 0);
        }
    }
    si(&mut c, "Capacity", t.capacity);
    c
}

fn write_tank(n: &mut Compound, key: &str, t: &Tank) {
    sc(n, key, tank_nbt(t));
}

/// TankConfig.tankSizeNormal / tankSizeAdvanced (mB).
pub(crate) fn tank_size(advanced: bool) -> i32 {
    config::i32(if advanced { config::k::TANK_TANK_SIZE_ADVANCED } else { config::k::TANK_TANK_SIZE_NORMAL })
}

/// A machine's tanks in its SmartTankFluidMachineHandler order: (key, capacity, others may fill it, may drain it).
fn tank_defs(m: &Mach) -> Vec<(&'static str, i32, bool, bool)> {
    match m.kind {
        // combGenTankSize x the efficiency read before Enhanced sets it: 5000 for both.
        Kind::Combustion => {
            let size = config::i32(config::k::COMBUSTION_COMB_GEN_TANK_SIZE);
            vec![("coolantTank", size, true, false), ("fuelTank", size, true, false)]
        }
        Kind::Zombie => vec![("tank", 2000, true, false)],
        Kind::Vat => vec![
            ("inputTank", config::i32(config::k::VAT_VAT_INPUT_TANK_SIZE), true, false),
            ("outputTank", config::i32(config::k::VAT_VAT_OUTPUT_TANK_SIZE), false, true),
        ],
        Kind::Tank => vec![("tank", tank_size(m.level > 1), true, true)],
        // TileLavaGenerator: LavaGenConfig.tankSize, lava only, filled from outside, never drained.
        Kind::LavaGen => vec![("tank", config::i32(config::k::LAVAGEN_TANK_SIZE), true, false)],
        // TileKillerJoe: SmartTank(nutrient distillation, 2000), setCanDrain(false).
        Kind::KillerJoe => vec![("tank", crate::mobs::JOE_TANK, true, false)],
        // TileWeatherObelisk's inputTank: WeatherConfig.tankSize, never drained from outside.
        Kind::Weather => vec![("inputTank", config::i32(config::k::WEATHER_TANK_SIZE), true, false)],
        // TileFarmStation: FarmConfig.waterTankSize, water only (SmartTank(WATER)), filled from outside.
        Kind::Farm => vec![("tank", config::i32(config::k::FARM_WATER_TANK_SIZE), true, false)],
        // TileInventoryPanel: a 2,000 mB Nutrient Distillation tank, filled from outside, never drained (setCanDrain false).
        Kind::InvPanel => vec![("fuelTank", if config::bool(config::k::INVPANEL_INVENTORY_PANEL_FREE) { 0 } else { 2000 }, true, false)],
        // TileNiard's inputTank: 2000 mB, setCanDrain(false).
        Kind::Niard => vec![("inputTank", crate::niard::TANK, true, false)],
        _ => Vec::new(),
    }
}

fn tanks_of(n: &Compound, m: &Mach) -> Vec<Tank> {
    tank_defs(m).iter().map(|(k, c, _, _)| read_tank(n, k, *c)).collect()
}

pub(crate) fn tanks(e: &Fields, m: &Mach) -> Vec<Tank> {
    tanks_of(&e.nbt, m)
}

pub(crate) fn set_tank(e: &mut Fields, m: &Mach, i: usize, t: &Tank) {
    if let Some((k, ..)) = tank_defs(m).get(i) {
        write_tank(&mut e.nbt, k, t);
    }
}

fn has_fluids(m: &Mach) -> bool {
    matches!(m.kind, Kind::Combustion | Kind::Zombie | Kind::Vat | Kind::Soul | Kind::Tank | Kind::LavaGen | Kind::KillerJoe | Kind::Weather | Kind::Farm | Kind::InvPanel | Kind::Niard)
}

// ---- XP (base/xp/XpUtil, ExperienceContainer): 20 mB a point

const XP_RATIO: i64 = 20;

/// XpUtil.getExperienceForLevel: vanilla's total for a level.
pub(crate) fn exp_for_level(n: i32) -> i64 {
    let n = i64::from(n.max(0));
    if n <= 16 {
        n * n + 6 * n
    } else if n <= 31 {
        ((2.5 * (n * n) as f64) - 40.5 * n as f64 + 360.0) as i64
    } else {
        ((4.5 * (n * n) as f64) - 162.5 * n as f64 + 2220.0) as i64
    }
}

/// Vanilla's points from one level to the next (Player.getXpNeededForNextLevel).
pub(crate) fn xp_bar_cap(level: i32) -> i64 {
    if level >= 30 {
        112 + i64::from(level - 30) * 9
    } else if level >= 15 {
        37 + i64::from(level - 15) * 5
    } else {
        7 + i64::from(level) * 2
    }
}

fn level_for_xp(xp: i64) -> i32 {
    let mut l = 0;
    while exp_for_level(l + 1) <= xp && l < 21862 {
        l += 1;
    }
    l
}

fn xp_of_nbt(n: &Compound) -> i64 {
    gc(n, "xpCont").map_or(0, |c| gl(c, "xp").max(i64::from(gi(c, "experienceTotal", 0)))).max(0)
}

fn xp_of(e: &Fields) -> i64 {
    xp_of_nbt(&e.nbt)
}

fn xp_nbt(xp: i64) -> Compound {
    let mut c = Compound::new();
    sl(&mut c, "xp", xp.max(0));
    si(&mut c, "experienceTotal", xp.clamp(0, i64::from(i32::MAX)) as i32);
    c
}

fn set_xp(e: &mut Fields, xp: i64) {
    sc(&mut e.nbt, "xpCont", xp_nbt(xp));
}

/// XpUtil.getPlayerXP: the points of the level reached and of the bar.
pub(crate) fn player_total_xp(host: &dyn Host, p: PlayerRef) -> i64 {
    let Some(x) = p.experience(host) else { return 0 };
    exp_for_level(x.level) + (x.progress * xp_bar_cap(x.level) as f32).round() as i64
}

/// XpUtil.addPlayerXP: the player's level and bar from the new total.
pub(crate) fn add_player_xp(host: &mut dyn ServerHost, p: PlayerRef, delta: i64) {
    let total = (player_total_xp(&*host, p) + delta).max(0);
    let level = level_for_xp(total);
    let points = (total - exp_for_level(level)).clamp(0, i64::from(i32::MAX)) as i32;
    p.set_experience_levels(host, level);
    p.set_experience_points(host, points);
}

// ---- The recipe data of the phase-2 machines (part of the caches, made when the recipe tables change)

pub(crate) const RECIPE_TYPES: [&str; 7] = [
    "enderio:combustion_fuel", "enderio:combustion_coolant", "enderio:fermenting", "enderio:soul_binding",
    "enderio:slicing", "enderio:enchanting", "enderio:tanking",
];

pub(crate) struct Fuel {
    pub fluid: String,
    pub per_tick: i32,
    pub ticks: i32,
}

pub(crate) struct Coolant {
    pub fluid: String,
    pub degrees: f64,
}

pub(crate) struct VatRecipe {
    pub uid: String,
    pub energy: i32,
    pub groups: Vec<Vec<(Ing, f32)>>,
    pub fluid_in: String,
    pub fluid_mult: f32,
    pub fluid_out: String,
}

pub(crate) struct SoulRecipe {
    pub uid: String,
    pub energy: i32,
    pub levels: i32,
    pub logic: String,
    pub mode: String,
    pub souls: Vec<String>,
    pub input: Ing,
    pub output: ItemStack,
}

pub(crate) struct SliceRecipe {
    pub uid: String,
    pub energy: i32,
    pub inputs: Vec<Option<Ing>>,
    pub output: ItemStack,
}

pub(crate) struct EnchRecipe {
    /// The recipe's id (what a recipe viewer's "+" names).
    pub id: String,
    pub input: Ing,
    pub per_level: u32,
    pub enchantment: String,
    pub max_level: u32,
    pub cost_mult: f64,
}

pub(crate) struct TankRecipe {
    /// The recipe's id (JEI's card id).
    pub uid: String,
    pub fill: bool,
    pub logic: String,
    pub input: Ing,
    pub fluid: String,
    pub amount: i32,
    pub output: Option<ItemStack>,
}

#[derive(Default)]
pub(crate) struct Recipes {
    pub fuels: Vec<Fuel>,
    pub coolants: Vec<Coolant>,
    pub vat: Vec<VatRecipe>,
    pub soul: Vec<SoulRecipe>,
    pub slice: Vec<SliceRecipe>,
    pub ench: Vec<EnchRecipe>,
    pub tank: Vec<TankRecipe>,
    pub axes: Option<Ing>,
    pub shears: Option<Ing>,
    pub lapis: Option<Ing>,
}

impl Recipes {
    fn fuel(&self, f: &str) -> Option<&Fuel> {
        self.fuels.iter().find(|x| x.fluid == f)
    }
    fn coolant(&self, f: &str) -> Option<&Coolant> {
        self.coolants.iter().find(|x| x.fluid == f)
    }
}

pub(crate) fn build_recipes(host: &dyn Host) -> Recipes {
    let int = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0) as i32;
    let flt = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(1.0);
    let st = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
    let mut c = Recipes::default();
    for r in host.recipes_of_type("enderio:combustion_fuel").iter() {
        c.fuels.push(Fuel { fluid: st(&r.json, "fluid"), per_tick: int(&r.json, "power_per_tick"), ticks: int(&r.json, "ticks") });
    }
    for r in host.recipes_of_type("enderio:combustion_coolant").iter() {
        c.coolants.push(Coolant { fluid: st(&r.json, "fluid"), degrees: flt(&r.json, "degrees_per_mb") });
    }
    for r in host.recipes_of_type("enderio:fermenting").iter() {
        let j = &r.json;
        let mut groups = Vec::new();
        for g in j.get("input_groups").and_then(|g| g.as_array()).cloned().unwrap_or_default() {
            let list: Vec<(Ing, f32)> = g
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|i| Some((ingredient(host, i.get("ingredient")?)?, flt(i, "multiplier") as f32)))
                .collect();
            if !list.is_empty() {
                groups.push(list);
            }
        }
        let fin = j.get("input_fluid").cloned().unwrap_or_default();
        if groups.is_empty() || groups.len() > 2 {
            continue;
        }
        c.vat.push(VatRecipe {
            uid: r.id.clone(),
            energy: int(j, "energy"),
            groups,
            fluid_in: st(&fin, "fluid"),
            fluid_mult: flt(&fin, "multiplier") as f32,
            fluid_out: st(j, "output_fluid"),
        });
    }
    for r in host.recipes_of_type("enderio:soul_binding").iter() {
        let j = &r.json;
        let Some(input) = j.get("input").and_then(|i| i.get("ingredient")).and_then(|v| ingredient(host, v)) else { continue };
        let Some(output) = j.get("output").and_then(|o| result(host, o)) else { continue };
        let souls = j
            .get("souls")
            .and_then(|s| s.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        c.soul.push(SoulRecipe {
            uid: r.id.clone(),
            energy: int(j, "energy"),
            levels: int(j, "levels"),
            logic: st(j, "logic"),
            mode: st(j, "souls_mode"),
            souls,
            input,
            output,
        });
    }
    for r in host.recipes_of_type("enderio:slicing").iter() {
        let j = &r.json;
        let Some(output) = j.get("output").and_then(|o| result(host, o)) else { continue };
        let raw = j.get("inputs").and_then(|i| i.as_array()).cloned().unwrap_or_default();
        if raw.len() != 6 {
            continue;
        }
        let inputs: Vec<Option<Ing>> = raw.iter().map(|v| if v.is_null() { None } else { ingredient(host, v) }).collect();
        if inputs.iter().zip(raw.iter()).any(|(i, v)| i.is_none() && !v.is_null()) {
            continue;
        }
        c.slice.push(SliceRecipe { uid: r.id.clone(), energy: int(j, "energy"), inputs, output });
    }
    learn_enchantments(host);
    for r in host.recipes_of_type("enderio:enchanting").iter() {
        let j = &r.json;
        let Some(input) = j.get("input").and_then(|v| ingredient(host, v)) else { continue };
        let ench = st(j, "enchantment");
        // Only enchantments the world has (Ender IO's own come from data/enderio/enchantment).
        let Some(max_level) = ench_max_level(&ench) else { continue };
        c.ench.push(EnchRecipe {
            id: r.id.clone(),
            input,
            per_level: int(j, "count").max(1) as u32,
            enchantment: ench,
            max_level,
            cost_mult: flt(j, "cost_multiplier"),
        });
    }
    for r in host.recipes_of_type("enderio:tanking").iter() {
        let j = &r.json;
        let logic = st(j, "logic");
        // The dark steel upgrades' DSU logic needs the upgrades (not ported).
        if logic == "dsu" {
            continue;
        }
        let Some(input) = j.get("input").and_then(|v| ingredient(host, v)) else { continue };
        let f = j.get("fluid").cloned().unwrap_or_default();
        let output = j.get("output").and_then(|o| result(host, o));
        c.tank.push(TankRecipe {
            uid: r.id.clone(),
            fill: st(j, "mode") == "fill",
            logic,
            input,
            fluid: st(&f, "fluid"),
            amount: f.get("amount").and_then(|a| a.as_i64()).unwrap_or(1000) as i32,
            output,
        });
    }
    c.axes = ingredient(host, &serde_json::Value::String("#minecraft:axes".into()));
    c.shears = ingredient(host, &serde_json::json!(["minecraft:shears", "#c:tools/shears"]));
    c.lapis = ingredient(host, &serde_json::Value::String("#c:gems/lapis".into()))
        .or_else(|| ingredient(host, &serde_json::Value::String("minecraft:lapis_lazuli".into())));
    c
}

// ---- A scratch item place: a stack held for a capability call (ITEM_FLUIDS, ITEM_ENERGY)

const SCRATCH: &str = "enderio:scratch";

#[derive(Default)]
pub(crate) struct Scratch {
    slots: Mutex<HashMap<u64, ItemStack>>,
}

static SCRATCH_SLOTS: std::sync::OnceLock<Arc<Scratch>> = std::sync::OnceLock::new();
static SCRATCH_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn scratch() -> &'static Arc<Scratch> {
    SCRATCH_SLOTS.get_or_init(|| Arc::new(Scratch::default()))
}

impl PlaceProvider for Scratch {
    fn stack(&self, _host: &mut dyn ServerHost, key: u64) -> Option<ItemStack> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).get(&key).cloned()
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, key: u64, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let mut g = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        match g.get_mut(&key) {
            None => {
                let Some(s) = resource.to_stack(amount) else { return 0 };
                g.insert(key, s);
                amount
            }
            Some(h) if resource.matches(h) => {
                let room = max_stack(&*host, h).saturating_sub(h.count()).min(amount);
                if room > 0 && h.grow(room).is_ok() { room } else { 0 }
            }
            _ => 0,
        }
    })())
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, key: u64, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let mut g = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let Some(h) = g.get(&key) else { return 0 };
        if !resource.matches(h) {
            return 0;
        }
        let n = h.count().min(amount);
        match h.clone().shrink(n) {
            Some(rest) => {
                g.insert(key, rest);
            }
            None => {
                g.remove(&key);
            }
        }
        n
    })())
    }
}

/// Lends `stack` to a scratch place for `f`, and gives back what is there after it.
pub(crate) fn with_scratch<R>(host: &mut dyn ServerHost, stack: ItemStack, f: impl FnOnce(&mut dyn ServerHost, &ItemPlace) -> R) -> (R, Option<ItemStack>) {
    let key = SCRATCH_NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    scratch().slots.lock().unwrap_or_else(|e| e.into_inner()).insert(key, stack);
    let place = ItemPlace::Mod { provider: SCRATCH, key };
    let out = f(host, &place);
    let left = scratch().slots.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
    (out, left)
}

// ---- Item fluids: what a container holds, drained and filled (ITEM_FLUIDS, Ender IO's buckets by id)

/// What one item at `place` holds: (fluid, amount, capacity).
pub(crate) fn place_fluid(host: &mut dyn ServerHost, place: &ItemPlace) -> Option<(Option<String>, i32, i32)> {
    let cap = place.capability(host, &ITEM_FLUIDS)?;
    if cap.size(host) == 0 {
        return None;
    }
    let res = cap.resource(host, 0);
    let amount = cap.amount(host, 0) as i32;
    let fluid = res.as_ref().and_then(|r| fluid_id(&*host, r));
    let capacity = match &res {
        Some(r) => cap.capacity(host, 0, Some(r)) as i32,
        None => fluid_res(&*host, "minecraft:water", 1).map_or(1000, |w| cap.capacity(host, 0, Some(&w)) as i32),
    };
    Some((fluid, amount, capacity.max(amount)))
}

/// Drains up to `max` from the item at `place` (committed): (fluid, amount).
pub(crate) fn place_drain(host: &mut dyn ServerHost, place: &ItemPlace, max: i32) -> Option<(String, i32)> {
    if max <= 0 {
        return None;
    }
    let cap = place.capability(host, &ITEM_FLUIDS)?;
    let res = cap.resource(host, 0)?;
    let f = fluid_id(&*host, &res)?;
    let n = host.transaction(|host, tx| Ok::<u32, ()>(cap.extract_at(host, tx, 0, &res, max as u32).unwrap_or(0).min(max as u32))).unwrap_or(0);
    (n > 0).then_some((f, n as i32))
}

/// Fills the item at `place` with up to `amount` of `f` (committed): what it took.
pub(crate) fn place_fill(host: &mut dyn ServerHost, place: &ItemPlace, f: &str, amount: i32) -> i32 {
    if amount <= 0 {
        return 0;
    }
    let Some(cap) = place.capability(host, &ITEM_FLUIDS) else { return 0 };
    let Some(res) = fluid_res(&*host, f, 1) else { return 0 };
    host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &res, amount as u32).unwrap_or(0).min(amount as u32))).unwrap_or(0) as i32
}

/// What one item of `stack` holds (without changing it).
pub(crate) fn item_fluid(host: &mut dyn ServerHost, stack: &ItemStack) -> Option<(Option<String>, i32, i32)> {
    let one = with_count(stack, 1)?;
    with_scratch(host, one, |host, place| place_fluid(host, place)).0
}

/// IFluidHandlerItem.drain of one item, up to `max`: (fluid, amount, the item it becomes).
pub(crate) fn item_drain(host: &mut dyn ServerHost, stack: &ItemStack, max: i32) -> Option<(String, i32, Option<ItemStack>)> {
    let one = with_count(stack, 1)?;
    let (r, left) = with_scratch(host, one, |host, place| place_drain(host, place, max));
    let (f, n) = r?;
    Some((f, n, left))
}

/// IFluidHandlerItem.fill of one item: (amount taken, the item it becomes).
pub(crate) fn item_fill(host: &mut dyn ServerHost, stack: &ItemStack, f: &str, amount: i32) -> Option<(i32, Option<ItemStack>)> {
    let one = with_count(stack, 1)?;
    // An empty bucket and an Ender IO fluid: its own bucket (vanilla's bucket handler takes water and lava only).
    if sid(&one) == "minecraft:bucket" && f.starts_with("enderio:") {
        let b = bucket_of(f)?;
        return (amount >= 1000).then(|| (1000, new_stack(&b, 1))).filter(|(_, s)| s.is_some());
    }
    let (n, left) = with_scratch(host, one, |host, place| place_fill(host, place, f, amount));
    (n > 0).then_some((n, left))
}

/// An Ender IO bucket's ITEM_FLUIDS: 1000 mB, drained whole into an empty bucket.
pub(crate) struct EioBucket {
    place: ItemPlace,
    fluid: &'static str,
}

impl ResourceHandler<FluidResource> for EioBucket {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        self.place.with_stack(host, |_| ())?;
        fluid_res(&*host, self.fluid, 1000)
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        if self.place.with_stack(host, |_| ()).is_some() { 1000 } else { 0 }
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&FluidResource>) -> u32 {
        1000
    }
    fn insert_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &FluidResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        0
    })())
    }
    fn extract_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        if amount < 1000 || fluid_id(&*host, resource).as_deref() != Some(self.fluid) {
            return 0;
        }
        let Some(empty) = new_stack("minecraft:bucket", 1) else { return 0 };
        if self.place.exchange(host, tx, &ItemResource::of(&empty), 1) == Ok(1) { 1000 } else { 0 }
    })())
    }
}

/// The fluid tank item's ITEM_FLUIDS (TankItemFluidCapability): its fluid in `custom_data.horizon_fluid`
/// {Fluid, Amount}, as the block keeps it when broken.
pub(crate) struct TankItem {
    place: ItemPlace,
    capacity: i32,
}

impl TankItem {
    fn read(&self, host: &mut dyn ServerHost) -> Option<(ItemStack, Option<String>, i32)> {
        let s = self.place.with_stack(host, |s| s.project()).flatten()?;
        let c = custom_data(&s).and_then(|d| gc(&d, "horizon_fluid").cloned());
        let amount = c.as_ref().map_or(0, |c| gi(c, "Amount", 0)).clamp(0, self.capacity);
        let f = c.as_ref().and_then(|c| gs(c, "Fluid")).filter(|_| amount > 0);
        Some((s, f, amount))
    }
    fn write(&self, host: &mut dyn ServerHost, tx: &TransactionContext, s: &ItemStack, f: Option<&str>, amount: i32) -> bool {
        let Some(mut one) = with_count(s, 1) else { return false };
        let mut d = custom_data(&one).unwrap_or_default();
        match f.filter(|_| amount > 0) {
            Some(f) => {
                let mut c = Compound::new();
                ss(&mut c, "Fluid", f);
                si(&mut c, "Amount", amount);
                sc(&mut d, "horizon_fluid", c);
            }
            None => rm(&mut d, "horizon_fluid"),
        }
        set_custom_data(&mut one, d);
        self.place.exchange(host, tx, &ItemResource::of(&one), 1) == Ok(1)
    }
}

impl ResourceHandler<FluidResource> for TankItem {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let (_, f, n) = self.read(host)?;
        fluid_res(&*host, &f?, n as u32)
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.read(host).map_or(0, |(_, _, n)| n as u32)
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&FluidResource>) -> u32 {
        self.capacity as u32
    }
    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((s, f, n)) = self.read(host) else { return 0 };
        let Some(id) = fluid_id(&*host, resource) else { return 0 };
        if f.as_deref().is_some_and(|f| f != id) {
            return 0;
        }
        let k = (amount.min(i32::MAX as u32) as i32).min(self.capacity - n);
        if k <= 0 {
            return 0;
        }
        if self.write(host, tx, &s, Some(&id), n + k) { k as u32 } else { 0 }
    })())
    }
    fn extract_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let Some((s, Some(f), n)) = self.read(host) else { return 0 };
        if fluid_id(&*host, resource).as_deref() != Some(f.as_str()) {
            return 0;
        }
        let k = (amount.min(i32::MAX as u32) as i32).min(n);
        if k <= 0 {
            return 0;
        }
        if self.write(host, tx, &s, Some(&f), n - k) { k as u32 } else { 0 }
    })())
    }
}

// ---- Registration

/// The phase-2 machines' capability providers and parts: the tanks' FLUIDS, the scratch place, the buckets' and
/// the tank item's ITEM_FLUIDS, the soul vials.
pub(crate) fn register(r: &mut dyn Registrar) {
    r.place_provider(SCRATCH, scratch().clone());
    let machines = r.block_entity_type_key("enderio:machine");
    r.block_entity_capability_before_game(&FLUIDS, &machines, |level, at, state, _, offer| {
        // The machines with tanks (or the soul binder's XP) answer; the rest decline.
        if level.state_block(state).and_then(mach).is_some_and(has_fluids) {
            offer.offer(|| Box::new(MachineFluids(at)) as Box<dyn ResourceHandler<FluidResource>>);
        }
    });
    for f in FLUID_IDS.iter().filter(|f| f.starts_with("enderio:")) {
        let fluid: &'static str = f;
        r.item_capability_before_game(&ITEM_FLUIDS, &format!("{f}_bucket"), move |_, place: &ItemPlace| {
            Some(Box::new(EioBucket { place: place.clone(), fluid }) as Box<dyn ResourceHandler<FluidResource>>)
        });
    }
    for (item, advanced) in [("enderio:fluid_tank", false), ("enderio:pressurized_fluid_tank", true)] {
        r.item_capability_before_game(&ITEM_FLUIDS, item, move |_, place: &ItemPlace| {
            // TankConfig.tankSizeNormal / tankSizeAdvanced, read when the capability is asked for (the files are not
            // readable while mods register).
            let capacity = tank_size(advanced);
            Some(Box::new(TankItem { place: place.clone(), capacity }) as Box<dyn ResourceHandler<FluidResource>>)
        });
    }
    for v in ["enderio:soul_vial", "enderio:filled_soul_vial"] {
        let k = r.item_key(v);
        r.item_part(k, SoulVial);
    }
}

// ---- Slot rules (Slot.isItemValid / getSlotStackLimit)

/// getInventoryStackLimit per slot: the binder's inputs, the slice'n'splice but its output, the charger's input, the
/// enchanter's book and output hold one.
pub(crate) fn slot_limit(m: &Mach, slot: usize) -> Option<u32> {
    match m.kind {
        Kind::Soul if slot < 2 => Some(1),
        Kind::Slice if slot < 8 => Some(1),
        Kind::Charger if slot == 0 => Some(1),
        Kind::Enchanter if slot == 0 || slot == 3 => Some(1),
        _ if crate::mobs::ours(m) => crate::mobs::slot_limit(m, slot),
        _ => None,
    }
}

/// The menu's rule (no host): from the recipes' item sets.
pub(crate) fn slot_rule(c: &Caches, m: &Mach, slot: usize, stack: &ItemStack) -> (bool, Option<u32>) {
    let k = &c.more;
    let lim = slot_limit(m, slot);
    let id = sid(stack);
    let ok = match m.kind {
        Kind::Combustion | Kind::Zombie => false,
        Kind::Vat => slot < 2 && k.vat.iter().filter_map(|r| r.groups.get(slot)).any(|g| g.iter().any(|(i, _)| i.test_keys(stack))),
        Kind::Soul => match slot {
            0 => id == "enderio:filled_soul_vial",
            1 => k.soul.iter().any(|r| r.input.test_keys(stack)),
            _ => false,
        },
        Kind::Slice => match slot {
            0..=5 => k.slice.iter().any(|r| r.inputs.iter().flatten().any(|i| i.test_keys(stack))),
            6 => k.axes.as_ref().is_some_and(|i| i.test_keys(stack)),
            7 => k.shears.as_ref().is_some_and(|i| i.test_keys(stack)),
            _ => false,
        },
        Kind::Enchanter => match slot {
            0 => id == "minecraft:book",
            1 => k.ench.iter().any(|r| r.input.test_keys(stack)),
            2 => k.lapis.as_ref().is_some_and(|i| i.test_keys(stack)),
            _ => false,
        },
        Kind::Tank => slot < 3,
        Kind::Charger => slot == 0,
        Kind::Painter => match slot {
            0 => facade_like(id) || crate::layers::is_paintable_helmet(id) || TEMPLATES.iter().any(|(r, t, _)| *r == id || t.contains(&id)),
            1 => true,
            _ => false,
        },
        _ => false,
    };
    (ok, lim)
}

fn facade_like(id: &str) -> bool {
    crate::conduits::facades::facade_type(id).is_some()
}

// ---- isMachineItemValidForSlot

pub(crate) fn valid_for_slot(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    let k = &c.more;
    let at = |i: usize| e.items.get(i).cloned().flatten();
    match m.kind {
        Kind::Combustion | Kind::Zombie => false,
        Kind::Vat => {
            // TileVat.isMachineRecipeInputValid: a recipe still takes this item with the other inputs there.
            if slot > 1 {
                return false;
            }
            let other = at(1 - slot);
            let tank = read_tank(&e.nbt, "inputTank", 8000);
            k.vat.iter().any(|r| {
                r.groups.get(slot).is_some_and(|g| g.iter().any(|(i, _)| i.test(host, stack)))
                    && other.as_ref().is_none_or(|o| r.groups.get(1 - slot).is_some_and(|g| g.iter().any(|(i, _)| i.test(host, o))))
                    && tank.fluid.as_deref().is_none_or(|f| f == r.fluid_in)
            })
        }
        Kind::Soul => {
            // TileSoulBinder.isMachineItemValidForSlot: alone, a recipe for it; with the other, a recipe for both.
            if slot > 1 {
                return false;
            }
            let mut ins = [at(0), at(1)];
            ins[slot] = Some(stack.clone());
            let other = ins[1 - slot].is_some();
            k.soul.iter().any(|r| soul_fits(host, r, ins[0].as_ref(), ins[1].as_ref(), other))
        }
        Kind::Slice => match slot {
            0..=5 => {
                if let Some(have) = at(slot) {
                    return have.same_item(stack);
                }
                let mut grid: Vec<Option<ItemStack>> = (0..6).map(at).collect();
                grid[slot] = Some(stack.clone());
                // isValidRecipeComponents with the inputs locked to their places.
                k.slice.iter().any(|r| {
                    grid.iter().enumerate().all(|(i, s)| s.as_ref().is_none_or(|s| r.inputs[i].as_ref().is_some_and(|ing| ing.test(host, s))))
                })
            }
            6 => k.axes.as_ref().is_some_and(|i| i.test(host, stack)),
            7 => k.shears.as_ref().is_some_and(|i| i.test(host, stack)),
            _ => false,
        },
        Kind::Enchanter => match slot {
            0 => sid(stack) == "minecraft:book",
            1 => k.ench.iter().any(|r| r.input.test(host, stack)),
            2 => k.lapis.as_ref().is_some_and(|i| i.test(host, stack)),
            _ => false,
        },
        Kind::Tank => tank_valid(host, k, e, m, slot, stack),
        // Energy items don't stack; whether one takes energy is the charger's tick's to find (ITEM_ENERGY).
        Kind::Charger => slot == 0 && max_stack(host, stack) == 1,
        Kind::Painter => match slot {
            0 => painter_partial(host, Some(stack), at(1).as_ref()),
            1 => painter_partial(host, at(0).as_ref(), Some(stack)),
            _ => false,
        },
        _ => false,
    }
}

// ---- The tick of each phase-2 machine

pub(crate) fn tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    match m.kind {
        Kind::Combustion => combustion_tick(host, c, level, pos, e, m, passed),
        Kind::Zombie => zombie_tick(host, c, level, pos, e, m, passed),
        Kind::Enchanter => enchanter_tick(host, c, level, pos, e),
        Kind::Tank => tank_tick(host, c, level, pos, e, m, passed),
        Kind::Charger => charger_tick(host, c, e, m, passed),
        _ => process_tasks(host, c, pos, e, m, passed),
    }
}

/// CombustionMath: (energy per tick, ticks per coolant mB, ticks per fuel mB) for the current fuel and coolant.
fn combustion_math(c: &Caches, e: &Fields, m: &Mach) -> (i32, i32, i32) {
    let k = &c.more;
    let fuel = gs(&e.nbt, "hz_cur_fuel").or_else(|| read_tank(&e.nbt, "fuelTank", 5000).fluid);
    let coolant = gs(&e.nbt, "hz_cur_coolant").or_else(|| read_tank(&e.nbt, "coolantTank", 5000).fluid);
    let (Some(fuel), Some(coolant)) = (fuel.and_then(|f| k.fuel(&f)), coolant.and_then(|f| k.coolant(&f))) else { return (0, 0, 0) };
    let data = cap_data(e, m);
    let cap_q = c.float(&m.key("gen"), &data);
    let mach_q = m.efficiency.map_or(1.0, |key| c.float(key, &data));
    if cap_q == 0.0 || mach_q == 0.0 {
        return (0, 0, 0);
    }
    let ept = (fuel.per_tick as f32 * cap_q * mach_q).round() as i32;
    let cooling = (373.25 - temperature(&coolant.fluid)) * coolant.degrees;
    let to_cool = f64::from(1.15e-4f32) * f64::from(ept) * f64::from(mach_q);
    let tpc = ((cooling / to_cool).round() as i32).max(1);
    let tpf = ((fuel.ticks as f32 / cap_q / 1000.0) as i32).max(1);
    (ept, tpc, tpf)
}

/// TileCombustionGenerator.processTasks / generateEnergy.
fn combustion_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    if !passed {
        si(&mut e.nbt, "active", 0);
        return;
    }
    let max = max_energy(c, e, m);
    let mut coolant = read_tank(&e.nbt, "coolantTank", 5000);
    let mut fuel = read_tank(&e.nbt, "fuelTank", 5000);
    let mut trc = gi(&e.nbt, "ticksRemaingCoolant", 0);
    let mut trf = gi(&e.nbt, "ticksRemaingFuel", 0);
    let mut pause = gi(&e.nbt, "hz_pause", 0) != 0;
    let mut generated = 0;
    let stored = energy(e);
    let mut active = false;
    if (trc > 0 || coolant.amount > 0) && (trf > 0 || fuel.amount > 0) && stored < max {
        let (mut ept, mut tpc, mut tpf) = combustion_math(c, e, m);
        let paused = pause && stored >= max - ept * 200 && stored > max / 8;
        if !paused {
            pause = false;
            if !(trc > 0 && trf > 0 && ept > 0) {
                // The spent fuel or coolant is forgotten; the tanks' are read again.
                if trf <= 0 {
                    rm(&mut e.nbt, "hz_cur_fuel");
                }
                if trc <= 0 {
                    rm(&mut e.nbt, "hz_cur_coolant");
                }
                (ept, tpc, tpf) = combustion_math(c, e, m);
                if ept > 0 {
                    if trc <= 0 {
                        if let Some(f) = coolant.fluid.clone() {
                            ss(&mut e.nbt, "hz_cur_coolant", &f);
                        }
                        trc += tpc * coolant.remove(100);
                    }
                    if trf <= 0 {
                        if let Some(f) = fuel.fluid.clone() {
                            ss(&mut e.nbt, "hz_cur_fuel", &f);
                        }
                        trf += tpf * fuel.remove(100);
                    }
                }
            }
            if ept > 0 && trc > 0 && trf > 0 {
                trc -= 1;
                trf -= 1;
                generated = ept;
                set_energy(e, stored + ept, max);
                active = true;
            }
        }
        si(&mut e.nbt, "hz_tpc", tpc);
        si(&mut e.nbt, "hz_tpf", tpf);
    }
    write_tank(&mut e.nbt, "coolantTank", &coolant);
    write_tank(&mut e.nbt, "fuelTank", &fuel);
    si(&mut e.nbt, "ticksRemaingCoolant", trc);
    si(&mut e.nbt, "ticksRemaingFuel", trf);
    si(&mut e.nbt, "active", i32::from(active));
    si(&mut e.nbt, "generated", generated);
    if energy(e) >= max {
        pause = true;
    }
    si(&mut e.nbt, "hz_pause", i32::from(pause));
    // transmitEnergy with the send key: 1280 / 3840 / 6400 µI/t (the enhanced one a level up).
    let stored = energy(e);
    if stored > 0 {
        let send = stored.min(c.int(&m.key("send"), &cap_data(e, m)));
        let sent = distribute(host, level, pos, e, send);
        set_energy(e, stored - sent, max);
    }
}

/// TileZombieGenerator.processTasks / generateEnergy.
fn zombie_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    if !passed {
        si(&mut e.nbt, "active", 0);
        return;
    }
    let max = max_energy(c, e, m);
    let rate = power_use(c, e, m);
    // ZombieGenConfig / EnderGenConfig: ticksPerBucketOfFuel and minimumTankLevel.
    let ender = m.id == "enderio:ender_generator";
    let per_bucket = config::f32(if ender { config::k::ENDER_TICKS_PER_BUCKET_OF_FUEL } else { config::k::ZOMBIE_TICKS_PER_BUCKET_OF_FUEL });
    let mut tank = read_tank(&e.nbt, "tank", 2000);
    let mut left = gf(&e.nbt, "ticksRemaingFuel", 0.0);
    let mut pause = gi(&e.nbt, "hz_pause", 0) != 0;
    let stored = energy(e);
    // minimumTankLevel of the 2000 mB tank.
    let activation = (2000.0 * config::f32(if ender { config::k::ENDER_MINIMUM_TANK_LEVEL } else { config::k::ZOMBIE_MINIMUM_TANK_LEVEL })) as i32;
    let active = if raw_cap(e, m).none {
        false
    } else if left >= 1.0 {
        left -= 1.0;
        set_energy(e, stored + rate, max);
        true
    } else if tank.amount < activation || (pause && stored >= max - rate * 200 && stored > max / 8) {
        false
    } else {
        pause = false;
        while left < 1.0 && tank.amount > 0 {
            tank.remove(1);
            left += per_bucket / 1000.0;
        }
        if left >= 1.0 {
            left -= 1.0;
            set_energy(e, stored + rate, max);
            true
        } else {
            false
        }
    };
    write_tank(&mut e.nbt, "tank", &tank);
    sf(&mut e.nbt, "ticksRemaingFuel", left);
    si(&mut e.nbt, "active", i32::from(active));
    if energy(e) >= max {
        pause = true;
    }
    si(&mut e.nbt, "hz_pause", i32::from(pause));
    // getMaxEnergySent: no send key, twice the generation.
    let stored = energy(e);
    if stored > 0 {
        let sent = distribute(host, level, pos, e, stored.min(2 * rate));
        set_energy(e, stored - sent, max);
    }
}

/// TileSoulBinder.getPitch: 0.75 + a random 0.08 - 0.04, within 0.7 and 1.05 (the pitch key is 0 at every level).
pub(crate) fn soul_pitch(host: &mut dyn ServerHost) -> f32 {
    (0.75 + next_float(host) * 0.08 - 0.04).clamp(0.7, 1.05)
}

// ---- The task machines (vat, soul binder, slice'n'splice, painter)

/// VatRecipe.matchRecipe: each item an input of its own group, the tank holding enough: (in mB, out mB).
fn vat_match(host: &dyn Host, r: &VatRecipe, items: &[Option<ItemStack>], tank: &Tank) -> Option<(i32, i32)> {
    let present = items.iter().flatten().count() + usize::from(tank.amount > 0);
    if present < r.groups.len() + 1 {
        return None;
    }
    let find = |g: usize| -> Option<f32> {
        let s = items.get(g)?.as_ref()?;
        r.groups.get(g)?.iter().find(|(i, _)| i.test(host, s)).map(|(_, mult)| *mult)
    };
    let m0 = find(0)?;
    let im = if r.groups.len() == 2 { m0 * find(1)? } else { m0 };
    let in_mb = (1000.0 * im).round() as i32;
    let out_mb = (im * r.fluid_mult * 1000.0).round() as i32;
    (tank.fluid.as_deref() == Some(r.fluid_in.as_str()) && tank.amount >= in_mb).then_some((in_mb, out_mb))
}

/// The captured mob of a soul vial (CapturedMob.create(stack)): its entity id.
pub(crate) fn soul_of(stack: &ItemStack) -> Option<String> {
    let d = custom_data(stack)?;
    gs(&d, "entityId").or_else(|| gc(&d, "entity").and_then(|c| gs(c, "id")))
}

// Vanilla's IMob and IAnimals classes for the binder's MONSTERS and ANIMALS (DynamicSoulBinderRecipe).
const MONSTERS: [&str; 39] = [
    "blaze", "bogged", "breeze", "cave_spider", "creaking", "creeper", "drowned", "elder_guardian", "ender_dragon",
    "endermite", "evoker", "ghast", "giant", "guardian", "hoglin", "husk", "illusioner", "magma_cube", "phantom",
    "piglin_brute", "pillager", "ravager", "shulker", "silverfish", "skeleton", "slime", "spider", "stray", "vex",
    "vindicator", "warden", "witch", "wither", "wither_skeleton", "zoglin", "zombie", "zombie_villager",
    "zombified_piglin", "enderman",
];
/// The vanilla mobs (MONSTERS and ANIMALS), as full ids, sorted.
pub(crate) fn all_souls() -> Vec<String> {
    let mut v: Vec<String> = MONSTERS.iter().chain(ANIMALS.iter()).map(|m| format!("minecraft:{m}")).collect();
    v.sort();
    v
}
const ANIMALS: [&str; 41] = [
    "allay", "armadillo", "axolotl", "bat", "bee", "camel", "cat", "chicken", "cod", "cow", "dolphin", "donkey", "fox",
    "frog", "glow_squid", "goat", "horse", "llama", "mooshroom", "mule", "ocelot", "panda", "parrot", "pig",
    "polar_bear", "pufferfish", "rabbit", "salmon", "sheep", "sniffer", "squid", "strider", "tadpole", "trader_llama",
    "tropical_fish", "turtle", "villager", "wolf", "wandering_trader", "iron_golem", "snow_golem",
];

fn monster(id: &str) -> bool {
    id.strip_prefix("minecraft:").is_some_and(|p| MONSTERS.contains(&p))
}

fn animal(id: &str) -> bool {
    id.strip_prefix("minecraft:").is_some_and(|p| ANIMALS.contains(&p))
}

fn soul_supported(r: &SoulRecipe, soul: &str) -> bool {
    match r.mode.as_str() {
        "listed" => r.souls.iter().any(|s| s == soul),
        "monsters" => monster(soul),
        "animals" => animal(soul) && !monster(soul),
        _ => true,
    }
}

/// AbstractSoulBinderRecipe.isValidInput / isRecipe: slot 0 a vial with a soul the recipe takes, slot 1 its input
/// (the item, not its NBT); `both` asks for both.
/// A filled soul vial holding a soul recipe `r` takes (the binder's first slot, as JEI lists the vials).
pub(crate) fn vial_fits(r: &SoulRecipe, s: &ItemStack) -> bool {
    sid(s) == "enderio:filled_soul_vial" && soul_of(s).is_some_and(|soul| soul_supported(r, &soul))
}

fn soul_fits(host: &dyn Host, r: &SoulRecipe, vial: Option<&ItemStack>, item: Option<&ItemStack>, both: bool) -> bool {
    let v = vial.map(|v| sid(v) == "enderio:filled_soul_vial" && soul_of(v).is_some_and(|s| soul_supported(r, &s)));
    let i = item.map(|s| r.input.test(host, s));
    if both { v == Some(true) && i == Some(true) } else { v != Some(false) && i != Some(false) && (v.is_some() || i.is_some()) }
}

/// The binder's next recipe for its inputs (getNextRecipe).
fn soul_recipe<'a>(host: &dyn Host, k: &'a Recipes, items: &[Option<ItemStack>]) -> Option<&'a SoulRecipe> {
    let a = items.first().cloned().flatten();
    let b = items.get(1).cloned().flatten();
    k.soul.iter().find(|r| soul_fits(host, r, a.as_ref(), b.as_ref(), true))
}

/// getXPRequired: what the next recipe needs over what the binder holds; 0 during a task.
fn xp_required(host: &dyn Host, k: &Recipes, nbt: &Compound, items: &[Option<ItemStack>]) -> i64 {
    if gc(nbt, "currentTask").is_some() {
        return 0;
    }
    soul_recipe(host, k, items).map_or(0, |r| exp_for_level(r.levels) - xp_of_nbt(nbt).min(i64::from(i32::MAX)))
}

/// getExcessXP.
fn xp_excess(host: &dyn Host, k: &Recipes, nbt: &Compound, items: &[Option<ItemStack>]) -> i64 {
    let have = xp_of_nbt(nbt).min(i64::from(i32::MAX));
    if gc(nbt, "currentTask").is_none()
        && let Some(r) = soul_recipe(host, k, items)
    {
        return (have - exp_for_level(r.levels)).max(0);
    }
    have
}

/// The binder's result (OutputFilter): APPLY puts the soul on the output, FILTER adds it to the filter's list.
fn soul_output(r: &SoulRecipe, vial: &ItemStack) -> ItemStack {
    let mut out = r.output.clone();
    let soul = custom_data(vial).unwrap_or_default();
    match r.logic.as_str() {
        "apply" => {
            let mut d = custom_data(&out).unwrap_or_default();
            for k in ["entityId", "entity", "customName"] {
                if let Some(v) = soul.get(&js(k)) {
                    d.insert(js(k), v.clone());
                }
            }
            set_custom_data(&mut out, d);
        }
        "filter" => {
            let mut d = custom_data(&out).unwrap_or_default();
            let mut list: Vec<Tag> = glist(&d, "souls").to_vec();
            let mut one = Compound::new();
            if let Some(id) = soul_of(vial) {
                ss(&mut one, "entityId", &id);
            }
            list.push(Tag::Compound(one));
            d.insert(js("souls"), Tag::List(list.into()));
            set_custom_data(&mut out, d);
        }
        _ => {}
    }
    out
}

/// Recipe.isInputForRecipe for the slice'n'splice: shapeless, each grid item to a different input, all used.
fn slice_match(host: &dyn Host, r: &SliceRecipe, grid: &[Option<ItemStack>]) -> bool {
    let mut open: Vec<usize> = (0..6).filter(|i| r.inputs[*i].is_some()).collect();
    for s in grid.iter().flatten() {
        let Some(at) = open.iter().position(|i| r.inputs[*i].as_ref().is_some_and(|ing| ing.test(host, s))) else { return false };
        open.remove(at);
    }
    open.is_empty() && grid.iter().any(Option::is_some)
}

pub(crate) fn next_task(host: &dyn Host, c: &Caches, e: &Fields, m: &Mach, seed: i64) -> Option<(Task, Vec<(usize, u32)>)> {
    let k = &c.more;
    let at = |i: usize| e.items.get(i).cloned().flatten();
    match m.kind {
        Kind::Vat => {
            let items = [at(0), at(1)];
            let tank = read_tank(&e.nbt, "inputTank", 8000);
            for r in &k.vat {
                let Some((in_mb, out_mb)) = vat_match(host, r, &items, &tank) else { continue };
                let mut t = Task::new(3, &r.uid, r.energy as f32, seed);
                t.fluid_in = r.fluid_in.clone();
                t.fluid_out = r.fluid_out.clone();
                t.out_mb = out_mb;
                t.batch = in_mb.max(0) as u32;
                let consumed = (0..r.groups.len()).map(|g| (g, 1)).collect();
                return Some((t, consumed));
            }
            None
        }
        Kind::Soul => {
            let r = soul_recipe(host, k, &e.items)?;
            let vial = at(0)?;
            let mut t = Task::new(4, &r.uid, r.energy as f32, seed);
            t.results = [new_stack("enderio:soul_vial", 1), Some(soul_output(r, &vial))].into_iter().flatten().collect();
            t.batch = r.levels.max(0) as u32;
            Some((t, vec![(0, 1), (1, 1)]))
        }
        Kind::Slice => {
            let grid: Vec<Option<ItemStack>> = (0..6).map(at).collect();
            let r = k.slice.iter().find(|r| slice_match(host, r, &grid))?;
            let mut t = Task::new(5, &r.uid, r.energy as f32, seed);
            t.results = vec![r.output.clone()];
            Some((t, (0..6).filter(|i| grid[*i].is_some()).map(|i| (i, 1)).collect()))
        }
        Kind::Painter => {
            let target = at(0)?;
            let paint = at(1)?;
            let out = paint_result(host, &target, &paint)?;
            // RecipeConfig.energyPerTask (2000 µI) a painting, times the template's factor (cobblestone, reinforced
            // obsidian, workbench); one target, no paint.
            let mut t = Task::new(6, "painter", painter_energy(sid(&target), sid(&out)), seed);
            t.results = vec![out];
            Some((t, vec![(0, 1)]))
        }
        _ => None,
    }
}

/// canInsertResult's own parts: the vat's output tank takes the whole result; the binder has the XP.
pub(crate) fn can_insert(e: &Fields, m: &Mach, t: &Task) -> bool {
    match m.kind {
        Kind::Vat => {
            let mut out = read_tank(&e.nbt, "outputTank", 8000);
            out.fill(&t.fluid_out, t.out_mb, false) >= t.out_mb
        }
        Kind::Soul => xp_of(e) >= exp_for_level(t.batch as i32),
        _ => true,
    }
}

/// startNextTask's own parts: the vat drains its input mB; the binder its XP.
pub(crate) fn task_started(_host: &mut dyn ServerHost, e: &mut Fields, m: &Mach, t: &Task) {
    match m.kind {
        Kind::Vat => {
            let mut tank = read_tank(&e.nbt, "inputTank", 8000);
            tank.remove(t.batch as i32);
            write_tank(&mut e.nbt, "inputTank", &tank);
        }
        Kind::Soul => {
            let need = exp_for_level(t.batch as i32);
            let have = xp_of(e);
            set_xp(e, have - need);
        }
        _ => {}
    }
}

/// taskComplete's own parts: the vat's fluid result; each slice'n'splice tool takes a damage.
pub(crate) fn task_done(host: &mut dyn ServerHost, e: &mut Fields, m: &Mach, t: &Task) {
    match m.kind {
        Kind::Vat => {
            let mut out = read_tank(&e.nbt, "outputTank", 8000);
            out.fill(&t.fluid_out, t.out_mb, true);
            write_tank(&mut e.nbt, "outputTank", &out);
        }
        Kind::Slice => {
            damage_tool(host, e, 6);
            damage_tool(host, e, 7);
        }
        _ => {}
    }
}

/// TileSliceAndSplice: no task starts or goes on without both tools.
pub(crate) fn can_work(host: &dyn Host, e: &Fields, m: &Mach) -> bool {
    if m.kind != Kind::Slice {
        return true;
    }
    let Some(c) = crate::recipes::cached() else { return false };
    let k = &c.more;
    let at = |i: usize| e.items.get(i).cloned().flatten();
    at(6).is_some_and(|s| k.axes.as_ref().is_some_and(|i| i.test(host, &s))) && at(7).is_some_and(|s| k.shears.as_ref().is_some_and(|i| i.test(host, &s)))
}

/// usePower(want > 0) on the slice'n'splice: each tool takes a damage at `toolDamageChance` (0.01).
pub(crate) fn power_used(host: &mut dyn ServerHost, e: &mut Fields, m: &Mach, want: i32) {
    if m.kind != Kind::Slice || want <= 0 {
        return;
    }
    for slot in [6, 7] {
        if next_float(host) < config::f32(config::k::SLICENSPLICE_TOOL_DAMAGE_CHANCE) {
            damage_tool(host, e, slot);
        }
    }
}

/// The level of `ench` on a stack (its `minecraft:enchantments`).
pub(crate) fn enchant_level(stack: &ItemStack, ench: &str) -> i32 {
    let Some(Tag::Compound(c)) = component(stack, "minecraft:enchantments") else { return 0 };
    let map = match c.get(&js("levels")) {
        Some(Tag::Compound(l)) => l.clone(),
        _ => c,
    };
    gi(&map, ench, 0)
}

pub(crate) fn max_damage(host: &dyn Host, stack: &ItemStack) -> u32 {
    let tag = component(stack, "minecraft:max_damage").or_else(|| host.item_default_component(stack.item(), "minecraft:max_damage"));
    match tag {
        Some(Tag::Int(n)) => n.max(0) as u32,
        _ => 0,
    }
}

/// ItemStack.damageItem(1, fakePlayer): Unbreaking may spare it; a tool worn out goes.
pub(crate) fn damage_tool(host: &mut dyn ServerHost, e: &mut Fields, slot: usize) {
    let Some(mut st) = e.items.get(slot).cloned().flatten() else { return };
    let max = max_damage(&*host, &st);
    if max == 0 {
        return;
    }
    let unbreaking = enchant_level(&st, "minecraft:unbreaking");
    if unbreaking > 0 {
        let spared = level_of(&*host)
            .and_then(|l| level_random(host, l, |r| r.next_int_bound(unbreaking + 1)))
            .unwrap_or(0)
            > 0;
        if spared {
            return;
        }
    }
    let d = st.damage() + 1;
    if d >= max {
        e.items[slot] = None;
    } else {
        st.set_damage(d);
        e.items[slot] = Some(st);
    }
}

// ---- The painter (base/recipe/painter, base/block/painted/*): its templates

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PaintKind {
    Any,
    Solid,
    NonSolid,
}

const WOOD: [&str; 9] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak"];

// (painted block, the blocks it paints, which paints it takes). The two kinds of glowstone, packed ice, redstone and
// reinforced obsidian take opaque full cubes (ISolidBlockPaintableBlock) and the rest (INonSolidBlockPaintableBlock).
static TEMPLATES: std::sync::LazyLock<Vec<(&'static str, Vec<&'static str>, PaintKind)>> = std::sync::LazyLock::new(|| {
    let leak = |v: Vec<String>| -> Vec<&'static str> { v.into_iter().map(|s| &*Box::leak(s.into_boxed_str())).collect() };
    let wood = |suffix: &str| leak(WOOD.iter().map(|w| format!("minecraft:{w}_{suffix}")).collect());
    let colours = [
        "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue",
        "brown", "green", "red", "black",
    ];
    vec![
        ("enderio:painted_carpet", leak(colours.iter().map(|c| format!("minecraft:{c}_carpet")).collect()), PaintKind::Any),
        ("enderio:painted_fence", wood("fence"), PaintKind::Any),
        ("enderio:painted_stone_fence", vec!["minecraft:nether_brick_fence"], PaintKind::Any),
        ("enderio:painted_fence_gate", wood("fence_gate"), PaintKind::Any),
        ("enderio:painted_glowstone_solid", vec!["minecraft:glowstone"], PaintKind::Solid),
        ("enderio:painted_glowstone", vec!["minecraft:glowstone"], PaintKind::NonSolid),
        ("enderio:painted_packed_ice_solid", vec!["minecraft:packed_ice"], PaintKind::Solid),
        ("enderio:painted_packed_ice", vec!["minecraft:packed_ice"], PaintKind::NonSolid),
        ("enderio:painted_redstone_block_solid", vec!["minecraft:redstone_block"], PaintKind::Solid),
        ("enderio:painted_redstone_block", vec!["minecraft:redstone_block"], PaintKind::NonSolid),
        ("enderio:painted_reinforced_obsidian", vec!["enderio:reinforced_obsidian"], PaintKind::Solid),
        ("enderio:painted_reinforced_obsidian_nonsolid", vec!["enderio:reinforced_obsidian"], PaintKind::NonSolid),
        ("enderio:painted_sand", vec!["minecraft:sand"], PaintKind::Any),
        ("enderio:painted_cobblestone", vec!["minecraft:cobblestone"], PaintKind::Any),
        ("enderio:painted_crafting_table", vec!["minecraft:crafting_table"], PaintKind::Any),
        ("enderio:painted_slab", wood("slab"), PaintKind::Any),
        (
            "enderio:painted_stone_slab",
            vec!["minecraft:stone_slab", "minecraft:sandstone_slab", "minecraft:cobblestone_slab", "minecraft:brick_slab", "minecraft:stone_brick_slab", "minecraft:nether_brick_slab", "minecraft:quartz_slab"],
            PaintKind::Any,
        ),
        ("enderio:painted_stairs", wood("stairs"), PaintKind::Any),
        (
            "enderio:painted_stone_stairs",
            vec!["minecraft:cobblestone_stairs", "minecraft:brick_stairs", "minecraft:stone_brick_stairs", "minecraft:nether_brick_stairs", "minecraft:sandstone_stairs", "minecraft:quartz_stairs", "minecraft:red_sandstone_stairs", "minecraft:purpur_stairs"],
            PaintKind::Any,
        ),
        ("enderio:painted_wooden_trapdoor", wood("trapdoor"), PaintKind::Any),
        ("enderio:painted_iron_trapdoor", vec!["minecraft:iron_trapdoor"], PaintKind::Any),
        ("enderio:painted_dark_steel_trapdoor", vec!["enderio:dark_steel_trapdoor"], PaintKind::Any),
        ("enderio:painted_wall", vec!["minecraft:cobblestone_wall", "minecraft:mossy_cobblestone_wall"], PaintKind::Any),
        ("enderio:painted_wooden_door", wood("door"), PaintKind::Any),
        ("enderio:painted_iron_door", vec!["minecraft:iron_door"], PaintKind::Any),
        ("enderio:painted_dark_steel_door", vec!["enderio:dark_steel_door"], PaintKind::Any),
        ("enderio:painted_wooden_pressure_plate", vec!["minecraft:oak_pressure_plate"], PaintKind::Any),
        ("enderio:painted_stone_pressure_plate", vec!["minecraft:stone_pressure_plate"], PaintKind::Any),
        ("enderio:painted_heavy_weighted_pressure_plate", vec!["minecraft:heavy_weighted_pressure_plate"], PaintKind::Any),
        ("enderio:painted_light_weighted_pressure_plate", vec!["minecraft:light_weighted_pressure_plate"], PaintKind::Any),
        ("enderio:painted_dark_steel_pressure_plate", vec!["enderio:dark_steel_pressure_plate"], PaintKind::Any),
        ("enderio:painted_soularium_pressure_plate", vec!["enderio:soularium_pressure_plate"], PaintKind::Any),
        ("enderio:painted_fused_quartz", vec!["enderio:fused_quartz"], PaintKind::Any),
        ("enderio:painted_fused_glass", vec!["enderio:fused_glass"], PaintKind::Any),
        ("enderio:painted_enlightened_fused_quartz", vec!["enderio:enlightened_fused_quartz"], PaintKind::Any),
        ("enderio:painted_enlightened_fused_glass", vec!["enderio:enlightened_fused_glass"], PaintKind::Any),
        ("enderio:painted_dark_fused_quartz", vec!["enderio:dark_fused_quartz"], PaintKind::Any),
        ("enderio:painted_dark_fused_glass", vec!["enderio:dark_fused_glass"], PaintKind::Any),
        // BlockDetector: a solid-paintable block that is its own painted block.
        ("enderio:block_detector", vec!["enderio:block_detector"], PaintKind::Solid),
        ("enderio:silent_block_detector", vec!["enderio:silent_block_detector"], PaintKind::Solid),
    ]
});

/// (painted block, the blocks it paints, whether it takes only solid paints): the painter's templates for JEI's cards.
pub(crate) fn painter_templates() -> Vec<(&'static str, Vec<&'static str>, bool)> {
    TEMPLATES.iter().map(|(result, targets, kind)| (*result, targets.clone(), matches!(kind, PaintKind::Solid))).collect()
}

/// PaintUtil.isValid: a block item, not painted itself, of the right kind for the target (solid: an opaque full cube).
fn paint_valid(host: &dyn Host, paint: &ItemStack, kind: PaintKind) -> bool {
    if !crate::conduits::facades::paint_valid(host, paint) {
        return false;
    }
    let Some(block) = host.item_block(paint.item()) else { return false };
    let solid = host
        .block_state_default(block)
        .and_then(|s| s.outline(&host.block_states()))
        .is_some_and(|o| o.len() == 1 && o[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    match kind {
        PaintKind::Any => true,
        PaintKind::Solid => solid,
        PaintKind::NonSolid => !solid,
    }
}

/// PaintUtil.isValid for a painter card's paint: `solid` is the card's `painter_templates` flag (a template that takes
/// only solid paints); otherwise any paint of the right kind.
pub(crate) fn paint_ok_for_card(host: &dyn Host, paint: &ItemStack, solid: bool) -> bool {
    paint_valid(host, paint, if solid { PaintKind::Solid } else { PaintKind::Any })
}

/// isPartialRecipe: some template takes the pair (either may be missing).
fn painter_partial(host: &dyn Host, target: Option<&ItemStack>, paint: Option<&ItemStack>) -> bool {
    // HelmetPainterTemplate.
    if let Some(ok) = crate::layers::helmet_partial(host, target, paint) {
        return ok;
    }
    // FacadePainterRecipe, the conduit facades' template.
    if target.is_some_and(|t| facade_like(sid(t))) && paint.is_none_or(|p| crate::conduits::facades::paint_valid(host, p)) {
        return true;
    }
    if target.is_none() && paint.is_some_and(|p| crate::conduits::facades::paint_valid(host, p)) {
        return true;
    }
    TEMPLATES.iter().any(|(result, targets, kind)| {
        target.is_none_or(|t| targets.contains(&sid(t)) || sid(t) == *result) && paint.is_none_or(|p| paint_valid(host, p, *kind) || sid(p) == *result)
    })
}

/// BasicPainterTemplate.getCompletedResult: the painted block with the paint on it (the target's own data kept when it
/// was painted already); painting with the painted block itself gives the plain block back.
/// RecipeConfig.energyPerTask x energyFactorFor{Cobblestone, ReinforcedObsidian, Workbench} of the template a painting
/// is by (its target or result block).
pub(crate) fn painter_energy(target: &str, result: &str) -> f32 {
    let is = |ids: &[&str]| ids.iter().any(|i| *i == target || *i == result);
    let factor = if is(&["minecraft:cobblestone", "enderio:painted_cobblestone"]) {
        config::f32(config::k::PAINTER_ENERGY_FACTOR_FOR_COBBLESTONE)
    } else if is(&["enderio:reinforced_obsidian", "enderio:painted_reinforced_obsidian", "enderio:painted_reinforced_obsidian_nonsolid"]) {
        config::f32(config::k::PAINTER_ENERGY_FACTOR_FOR_REINFORCED_OBSIDIAN)
    } else if is(&["minecraft:crafting_table", "enderio:painted_crafting_table"]) {
        config::f32(config::k::PAINTER_ENERGY_FACTOR_FOR_WORKBENCH)
    } else {
        1.0
    };
    (config::i32(config::k::PAINTER_ENERGY_PER_TASK) as f32 * factor).trunc()
}

fn paint_result(host: &dyn Host, target: &ItemStack, paint: &ItemStack) -> Option<ItemStack> {
    if let Some(r) = crate::conduits::facades::paint_facade(host, target, paint) {
        return r;
    }
    if let Some(r) = crate::layers::helmet_result(host, target, paint) {
        return r;
    }
    let (t, p) = (sid(target), sid(paint));
    for (result, targets, kind) in TEMPLATES.iter() {
        let is_target = targets.contains(&t) || t == *result;
        if !is_target {
            continue;
        }
        if p == *result || (t == *result && targets.contains(&p)) {
            // Unpainting: the target's original block.
            let original = custom_data(target).and_then(|d| gs(&d, "originalItem")).unwrap_or_else(|| targets[0].to_owned());
            return new_stack(&original, 1);
        }
        if !paint_valid(host, paint, *kind) {
            continue;
        }
        let mut out = new_stack(result, 1)?;
        let mut d = if t == *result { custom_data(target).unwrap_or_default() } else { Compound::new() };
        ss(&mut d, "paintSource", p);
        if t != *result {
            ss(&mut d, "originalItem", t);
        }
        set_custom_data(&mut out, d);
        return Some(out);
    }
    None
}

// ---- The enchanter (TileEnchanter, EnchanterRecipe, ContainerEnchanter)

/// Vanilla's enchantment data the server API doesn't publish (the registry's facts are the client's): (min cost base,
/// per level above the first, max level), for Enchantment.getMinCost and the level cap.
fn ench_data(id: &str) -> Option<(i32, i32, u32)> {
    // Ender IO's own (data/enderio/enchantment, EnchantmentConfig's defaults).
    match id {
        // getMinEnchantability(level) = base + perLevel x level: `a + b x (level - 1)` with a = base + perLevel.
        "enderio:repellent" => {
            let per = config::i32(config::k::REPELLENT_MIN_ENCHANTABILITY_PER_LEVEL);
            return Some((config::i32(config::k::REPELLENT_MIN_ENCHANTABILITY_BASE) + per, per, config::i32(config::k::REPELLENT_MAX_LEVEL).max(1) as u32));
        }
        "enderio:soulbound" => return Some((config::i32(config::k::SOULBOUND_MIN_ENCHANTABILITY), 0, 1)),
        "enderio:witherarrow" => return Some((config::i32(config::k::WITHERARROW_WNIN_ENCHANTABILITY), 0, 1)),
        "enderio:witherweapon" => return Some((config::i32(config::k::WITHERWEAPON_MIN_ENCHANTABILITY), 0, 1)),
        _ => {}
    }
    Some(match id.strip_prefix("minecraft:")? {
        "protection" => (1, 11, 4),
        "sharpness" => (1, 11, 5),
        "fire_protection" => (10, 8, 4),
        "feather_falling" => (5, 6, 4),
        "blast_protection" => (5, 8, 4),
        "smite" | "bane_of_arthropods" | "density" => (5, 8, 5),
        "unbreaking" => (5, 8, 3),
        "projectile_protection" => (3, 6, 4),
        "respiration" | "depth_strider" | "soul_speed" => (10, 10, 3),
        "frost_walker" => (10, 10, 2),
        "aqua_affinity" => (1, 0, 1),
        "thorns" => (10, 20, 3),
        "binding_curse" | "vanishing_curse" | "channeling" => (25, 0, 1),
        "swift_sneak" => (25, 25, 3),
        "mending" => (25, 25, 1),
        "knockback" | "punch" => (5, 20, 2),
        "fire_aspect" => (10, 20, 2),
        "looting" | "fortune" | "luck_of_the_sea" | "lure" | "sweeping_edge" | "wind_burst" => (15, 9, 3),
        "breach" => (15, 9, 4),
        "efficiency" | "power" => (1, 10, 5),
        "piercing" => (1, 10, 4),
        "silk_touch" => (15, 0, 1),
        "quick_charge" => (12, 20, 3),
        "flame" | "infinity" | "multishot" => (20, 0, 1),
        "loyalty" => (12, 7, 3),
        "riptide" => (17, 7, 3),
        "impaling" => (1, 8, 5),
        _ => return None,
    })
}

/// The world's enchantments (Registries.ENCHANTMENT, data packs and mods included): each one's max level and its
/// Enchantment.getMinCost for every level, read from the host when the recipe caches are made.
static ENCHANTMENTS: std::sync::Mutex<Option<HashMap<String, (u32, Vec<i32>)>>> = std::sync::Mutex::new(None);

fn learn_enchantments(host: &dyn Host) {
    let all = host.enchantments();
    if all.is_empty() {
        return;
    }
    let map = all
        .into_iter()
        .map(|e| {
            let costs = (1..=e.max_level.max(1)).map(|l| host.enchantment_min_cost(&e.id, l).unwrap_or(1)).collect();
            (e.id, (e.max_level, costs))
        })
        .collect();
    *ENCHANTMENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(map);
}

/// Enchantment.getMinCost(level), from the registry; the vanilla table (base + per level above the first) until the
/// registry was read.
fn min_cost(id: &str, level: i32) -> i32 {
    let known = ENCHANTMENTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| {
        let (_, costs) = m.get(id)?;
        costs.get((level.max(1) - 1) as usize).or(costs.last()).copied()
    });
    known.unwrap_or_else(|| {
        let (base, per, _) = ench_data(id).unwrap_or((1, 10, 1));
        base + per * (level - 1).max(0)
    })
}

/// getLapizForLevel: max(1, round((maxLevel == 1 ? 5 : level) x lapisCostFactor)); the factor is 3.0 by default.
pub(crate) fn lapis_for_level(level: i32, max: i32) -> u32 {
    ((if max == 1 { 5 } else { level }) as f64 * config::f64(config::k::ENCHANTER_LAPIS_COST_FACTOR)).round().max(1.0) as u32
}

/// EnchanterRecipe.getXPCost: the levels a book of `level` costs.
pub(crate) fn enchant_xp(ench: &str, level: i32, max: i32, cost_mult: f64) -> i32 {
    let (factor, base) = (config::f64(config::k::ENCHANTER_LEVEL_COST_FACTOR), config::i32(config::k::ENCHANTER_BASE_LEVEL_COST));
    let raw = |l: i32| -> i32 { ((f64::from(min_cost(ench, l).max(1)) * cost_mult * factor).round() as i32) + base };
    fn cost(l: i32, max: i32, raw: &dyn Fn(i32) -> i32) -> i32 {
        let l = l.min(max);
        let mut c = raw(l);
        if l < max {
            c = c.max(cost(l + 1, max, raw) / 2);
        }
        c.max(1)
    }
    cost(level, max, &raw)
}

/// An enchantment's max level, for the ones the enchanter knows.
pub(crate) fn ench_max_level(id: &str) -> Option<u32> {
    let known = ENCHANTMENTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|m| m.get(id).map(|e| e.0));
    match known {
        Some(registry) => registry,
        None => ench_data(id).map(|d| d.2),
    }
}

/// The output for slots 0-2: the book, its XP cost in levels, and what taking it consumes from each slot.
fn enchant_preview(host: &dyn Host, k: &Recipes, items: &[Option<ItemStack>]) -> Option<(ItemStack, i32, [u32; 3])> {
    let _book = items.first()?.as_ref().filter(|s| sid(s) == "minecraft:book")?;
    let input = items.get(1)?.as_ref()?;
    let lapis = items.get(2)?.as_ref()?;
    if !k.lapis.as_ref().is_some_and(|i| i.test(host, lapis)) {
        return None;
    }
    for r in &k.ench {
        if !r.input.test(host, input) {
            continue;
        }
        let max = r.max_level.max(1) as i32;
        let level = ((input.count() / r.per_level) as i32).min(max);
        if level < 1 {
            continue;
        }
        let lapis_need = lapis_for_level(level, max);
        if lapis.count() < lapis_need {
            continue;
        }
        let xp = enchant_xp(&r.enchantment, level, max, r.cost_mult);
        let mut out = new_stack("minecraft:enchanted_book", 1)?;
        let mut m = Compound::new();
        m.insert(js(&r.enchantment), Tag::Int(level));
        set_component(&mut out, "minecraft:stored_enchantments", Some(Tag::Compound(m)));
        return Some((out, xp, [1, r.per_level * level as u32, lapis_need]));
    }
    None
}

/// The levels and creative mode of a player.
fn player_levels(host: &dyn Host, uuid: u128) -> Option<(i32, bool)> {
    let p = host.player(uuid)?;
    Some((p.experience(host)?.level, p.is_creative(host).unwrap_or(false)))
}

/// The output slot shows the book while the player at the screen can pay (canTakeStack); a take consumes the inputs
/// and the levels (onTake), with the anvil's sound and bonemeal's particles.
fn enchanter_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields) {
    let k = &c.more;
    if e.items.len() < 4 {
        e.items.resize(4, None);
    }
    let shown = gi(&e.nbt, "hz_shown_book", 0) != 0;
    let taken = shown && e.items[3].is_none();
    let takers = takers(pos);
    if taken {
        let items: Vec<Option<ItemStack>> = (0..3).map(|i| e.items[i].clone()).collect();
        if let Some((_, cost, consumed)) = enchant_preview(&*host, k, &items) {
            for (i, n) in consumed.iter().enumerate() {
                shrink(&mut e.items[i], *n);
            }
            if let Some(u) = takers.first().copied().or_else(|| opener(pos))
                && player_levels(&*host, u).is_some_and(|(_, creative)| !creative)
                && let Some(p) = host.player(u)
            {
                p.give_levels(host, -cost);
            }
            level.level_event(host, 1030, pos, 0);
            level.level_event(host, 2005, [pos[0], pos[1] + 1, pos[2]], 0);
        }
    }
    let items: Vec<Option<ItemStack>> = (0..3).map(|i| e.items[i].clone()).collect();
    let preview = enchant_preview(&*host, k, &items);
    let cost = preview.as_ref().map_or(0, |p| p.1);
    let affordable = opener(pos).and_then(|u| player_levels(&*host, u)).is_some_and(|(l, creative)| creative || l >= cost);
    si(&mut e.nbt, "hz_cost", cost);
    si(&mut e.nbt, "hz_afford", i32::from(affordable));
    let book = preview.filter(|_| affordable).map(|p| p.0);
    si(&mut e.nbt, "hz_shown_book", i32::from(book.is_some()));
    e.items[3] = book;
}

// ---- The fluid tank (TileTank)

/// VoidMode: 0 ALWAYS, 1 IF_NOT_CONTAINER, 2 NEVER (the default).
fn void_mode(e: &Fields) -> i32 {
    // getVoidMode: NEVER when TankConfig.allowVoiding is off.
    if !config::bool(config::k::TANK_ALLOW_VOIDING) {
        return 2;
    }
    gi(&e.nbt, "voidMode", 2).clamp(0, 2)
}

/// TankConfig.SmeltingType.smelt: `smeltTrashIntoLava` (BLOCKS_ONLY by default, ANY_ITEM, DISABLED).
fn smelts_into_lava(host: &dyn Host, st: &ItemStack) -> bool {
    match config::text(config::k::TANK_SMELT_TRASH_INTO_LAVA).to_ascii_uppercase().as_str() {
        "ANY_ITEM" => true,
        "DISABLED" => false,
        _ => host.item_block(st.item()).is_some(),
    }
}

/// canVoidItems: a fluid hotter than 973 K, with TankConfig.allowVoiding (on by default).
fn can_void(e: &Fields, m: &Mach) -> bool {
    config::bool(config::k::TANK_ALLOW_VOIDING) && tanks(e, m)[0].fluid.as_deref().is_some_and(|f| temperature(f) > 973.0)
}

fn tank_recipe<'a>(host: &dyn Host, k: &'a Recipes, fill: bool, stack: &ItemStack, t: &Tank) -> Option<&'a TankRecipe> {
    k.tank.iter().find(|r| {
        r.fill == fill
            && r.input.test(host, stack)
            && if fill { t.fluid.as_deref() == Some(r.fluid.as_str()) && t.amount > 0 } else { t.takes(&r.fluid) }
    })
}

/// A fluid container, by what is known without asking its ITEM_FLUIDS (validity checks have no mutable host): filled
/// buckets and tank items, and the empty containers the game and this mod know.
pub(crate) fn looks_full(stack: &ItemStack) -> bool {
    let id = sid(stack);
    (id.ends_with("_bucket") && id != "minecraft:bucket")
        || (matches!(id, "enderio:fluid_tank" | "enderio:pressurized_fluid_tank") && custom_data(stack).is_some_and(|d| has(&d, "horizon_fluid")))
}

fn looks_empty(stack: &ItemStack) -> bool {
    matches!(sid(stack), "minecraft:bucket" | "enderio:fluid_tank" | "enderio:pressurized_fluid_tank")
}

fn tank_valid(host: &dyn Host, k: &Recipes, e: &Fields, m: &Mach, slot: usize, stack: &ItemStack) -> bool {
    let t = &tanks(e, m)[0];
    let voiding = can_void(e, m);
    let container = looks_full(stack) || looks_empty(stack);
    match slot {
        _ if voiding && void_mode(e) == 0 && slot < 2 => false,
        0 => looks_full(stack) || tank_recipe(host, k, false, stack, t).is_some(),
        1 => looks_empty(stack) || mendable(stack) || tank_recipe(host, k, true, stack, t).is_some(),
        2 => {
            voiding
                && match void_mode(e) {
                    0 => true,
                    1 => !container,
                    _ => false,
                }
        }
        _ => false,
    }
}

fn mendable(stack: &ItemStack) -> bool {
    config::bool(config::k::TANK_ALLOW_MENDING) && stack.damage() > 0 && enchant_level(stack, "minecraft:mending") > 0
}

/// TankMachineRecipe.Logic.convertFluidResult: the mB a recipe moves (a fresh roll for bottles).
fn tank_amount(host: &mut dyn ServerHost, r: &TankRecipe) -> i32 {
    match r.logic.as_str() {
        "xpbottle" => {
            let (a, b) = level_of(&*host)
                .and_then(|l| level_random(host, l, |rand| (rand.next_int_bound(5), rand.next_int_bound(5))))
                .unwrap_or((2, 2));
            r.amount * 20 * (3 + a + b)
        }
        "xp" => r.amount * 20,
        "levels" => (XP_RATIO * exp_for_level(r.amount)) as i32,
        _ => r.amount,
    }
}

/// An output slot takes `stack` whole (areStackMergable, within the stack size).
pub(crate) fn fits(host: &dyn Host, out: &Option<ItemStack>, stack: &ItemStack) -> bool {
    out.as_ref().is_none_or(|o| o.is_stackable_with(stack) && o.count() + stack.count() <= max_stack(host, o))
}

pub(crate) fn put_out(e: &mut Fields, slot: usize, stack: ItemStack) {
    match e.items[slot].as_mut() {
        Some(o) => {
            let _ = o.grow(stack.count());
        }
        None => e.items[slot] = Some(stack),
    }
}

/// processItems every 20 ticks (10 for the pressurized tank): void, then drain, fill and mend.
fn tank_tick(host: &mut dyn ServerHost, c: &Caches, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, passed: bool) {
    let k = &c.more;
    let mut t = tanks(e, m)[0].clone();
    if passed && work(e, if m.level > 1 { 10 } else { 20 }) {
        // voidItems
        if let Some(st) = e.items[2].clone().filter(|_| can_void(e, m)) {
            if t.amount < t.capacity && t.fluid.as_deref() == Some("minecraft:lava") && smelts_into_lava(host, &st) {
                let g = level_random(host, level, |r| r.next_gaussian()).unwrap_or(0.0);
                let add = (g * 0.75 + 3.5).clamp(1.0, 10.0) as i32;
                t.amount = (t.amount + add).min(t.capacity);
                shrink(&mut e.items[2], 1);
            } else {
                shrink(&mut e.items[2], 10);
            }
            let pitch = 2.0 + next_float(host) * 0.4;
            level.play_sound(host, "minecraft:entity.generic.burn", centre(pos), SoundSource::Blocks, 0.05, pitch, None);
        }
        // drainFullContainer: slot 0 into the tank, the container to slot 3.
        if let Some(st) = e.items[0].clone().filter(|_| t.amount < t.capacity) {
            let probe = item_fluid(host, &st);
            if let Some((Some(f), _, _)) = probe.clone().filter(|(f, a, _)| f.as_deref().is_some_and(|f| t.takes(f)) && *a > 0) {
                // Drained in a scratch place, kept only if the emptied container fits slot 3 (a bucket is all or nothing).
                if let Some((g, a, rest)) = item_drain(host, &st, t.room()).filter(|(g, _, _)| *g == f)
                    && rest.as_ref().is_none_or(|r| fits(&*host, &e.items[3], r))
                {
                    t.fill(&g, a, true);
                    shrink(&mut e.items[0], 1);
                    if let Some(r) = rest {
                        put_out(e, 3, r);
                    }
                }
            } else if probe.is_none()
                && let Some(r) = tank_recipe(&*host, k, false, &st, &t)
            {
                let out = r.output.clone();
                if out.as_ref().is_none_or(|o| fits(&*host, &e.items[3], o)) {
                    let amount = tank_amount(host, r);
                    // No capacity check on the recipe path (Java's).
                    t.fluid = Some(r.fluid.clone());
                    t.amount += amount;
                    shrink(&mut e.items[0], 1);
                    if let Some(o) = out {
                        put_out(e, 3, o);
                    }
                    if r.logic == "xpbottle" {
                        level.level_event(host, 2002, pos, 0x0038_5DC6);
                    }
                }
            }
        }
        // fillEmptyContainer: the tank into slot 1, the filled item to slot 4.
        if let (Some(st), Some(f)) = (e.items[1].clone(), t.fluid.clone()) {
            if let Some((n, full)) = item_fill(host, &st, &f, t.amount) {
                if let Some(full) = full
                    && fits(&*host, &e.items[4], &full)
                {
                    t.remove(n);
                    shrink(&mut e.items[1], 1);
                    put_out(e, 4, full);
                }
            } else if let Some(r) = tank_recipe(&*host, k, true, &st, &t) {
                let amount = tank_amount(host, r);
                if let Some(o) = r.output.clone().filter(|o| fits(&*host, &e.items[4], o))
                    && t.amount >= amount
                {
                    t.remove(amount);
                    shrink(&mut e.items[1], 1);
                    put_out(e, 4, o);
                }
            }
        }
        // mendItem: XP juice repairs a Mending item, 2 durability a point.
        if let Some(mut st) = e.items[1].clone().filter(|s| mendable(s) && e.items[4].is_none())
            && t.fluid.as_deref() == Some(XP)
            && t.amount > 0
        {
            let mend = ((i64::from(t.amount) / XP_RATIO) as i32 * 2).min(st.damage() as i32);
            if mend >= 1 {
                st.set_damage(st.damage() - mend as u32);
                t.remove((XP_RATIO * i64::from(mend / 2)) as i32);
                if st.damage() == 0 {
                    e.items[1] = None;
                    e.items[4] = Some(st);
                } else {
                    e.items[1] = Some(st);
                }
            }
        }
    }
    set_tank(e, m, 0, &t);
    // getComparatorOutput: empty 0, else 1 + amount / capacity x 14.
    let cmp = if t.amount == 0 { 0 } else { (1.0 + f64::from(t.amount) / f64::from(t.capacity) * 14.0) as i32 };
    if cmp != gi(&e.nbt, "hz_cmp", 0) {
        si(&mut e.nbt, "hz_cmp", cmp);
        if let Some(state) = level.block_state(&*host, pos) {
            let _ = level.update_neighbors(host, pos, state, NeighbourUpdate::OutputSignal);
        }
    }
}

// ---- The wired charger (TileWiredCharger.processTasks)

/// The energy an item holds (ITEM_ENERGY at a scratch place): (amount, capacity).
fn item_energy(host: &mut dyn ServerHost, stack: &ItemStack) -> Option<(u32, u32)> {
    let one = with_count(stack, 1)?;
    with_scratch(host, one, |host, place| {
        let cap = place.capability(host, &ITEM_ENERGY)?;
        Some((cap.amount(host), cap.capacity(host)))
    })
    .0
}

fn charger_rate(host: &mut dyn ServerHost, c: &Caches, e: &Fields, m: &Mach) -> i32 {
    if m.level == 0 {
        return power_use(c, e, m);
    }
    // getPowerUsePerTick: the item's capacity over the charge key (100 / 60 / 20 at levels 1-3).
    let charge = c.int("enderio:block_wired_charger/charge", &cap_data(e, m)).max(1);
    e.items.first().cloned().flatten().and_then(|s| item_energy(host, &s)).map_or(0, |(_, cap)| (cap.min(i32::MAX as u32) as i32) / charge)
}

fn charger_tick(host: &mut dyn ServerHost, c: &Caches, e: &mut Fields, m: &Mach, passed: bool) {
    if !passed || energy(e) <= 0 {
        return;
    }
    let rate = charger_rate(host, c, e, m);
    si(&mut e.nbt, "hz_rate", rate);
    if let Some(st) = e.items[0].clone() {
        let available = rate.min(energy(e));
        if available > 0 {
            let ((used, p), left) = with_scratch(host, st.clone(), |host, place| {
                let Some(cap) = place.capability(host, &ITEM_ENERGY) else { return (0, 0.0) };
                let used = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, available as u32).unwrap_or(0).min(available as u32))).unwrap_or(0);
                let p = cap.amount(host) as f32 / cap.capacity(host).max(1) as f32;
                (used, p)
            });
            if used > 0 {
                let max = max_energy(c, e, m);
                let now = energy(e);
                set_energy(e, now - used as i32, max);
                e.items[0] = left;
                sf(&mut e.nbt, "hz_progress", p);
                return;
            }
            // Full, or no energy item: to the output slot.
            if e.items[1].is_none() {
                e.items[1] = Some(st);
                e.items[0] = None;
            }
        }
    }
    sf(&mut e.nbt, "hz_progress", 0.0);
}

// ---- Side IO of fluids (doPull / doPush after the items', every 20 ticks), through the neighbours' FLUIDS

/// doPull: up to 250 mB (generators), 100 (vat, tank) or what the binder needs (50 at most) from the neighbour.
pub(crate) fn fluid_pull(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: usize) -> bool {
    if !has_fluids(m) {
        return false;
    }
    let Some(c) = crate::recipes::cached() else { return false };
    let k = &c.more;
    let there = step(pos, f);
    let Some(cap) = level.capability(host, &FLUIDS, there, Some(FACES[opposite(f)])) else { return false };
    // The first fluid they hold.
    let mut offered = None;
    for i in 0..cap.size(host) {
        if cap.amount(host, i) > 0
            && let Some(r) = cap.resource(host, i)
            && let Some(id) = fluid_id(&*host, &r)
        {
            offered = Some((i, r, id));
            break;
        }
    }
    let Some((index, res, fluid)) = offered else { return false };
    let take = |host: &mut dyn ServerHost, want: i32| -> i32 {
        if want <= 0 {
            return 0;
        }
        host.transaction(|host, tx| Ok::<u32, ()>(cap.extract_at(host, tx, index, &res, want as u32).unwrap_or(0).min(want as u32))).unwrap_or(0) as i32
    };
    if m.kind == Kind::Soul {
        let need = xp_required(&*host, k, &e.nbt, &e.items);
        // SoulBinderConfig.soulFluidInputRate.
        let max = (XP_RATIO * need).min(i64::from(config::i32(config::k::SOULBINDER_SOUL_FLUID_INPUT_RATE))) as i32;
        if need <= 0 || fluid != XP {
            return false;
        }
        // Whole points only.
        let n = take(host, max - max % XP_RATIO as i32);
        let have = xp_of(e);
        set_xp(e, have + i64::from(n) / XP_RATIO);
        return n > 0;
    }
    let rate = match m.kind {
        // TileKillerJoe.IO_MB_TICK 250.
        Kind::Combustion | Kind::Zombie | Kind::KillerJoe => 250,
        Kind::Vat | Kind::Tank => 100,
        Kind::Niard => crate::niard::IO_MB_TICK,
        _ => return false,
    };
    let mut ts = tanks(e, m);
    // The combustion generator pulls into its fuel tank, then its coolant; the others into their input tank.
    let order: Vec<usize> = if m.kind == Kind::Combustion { vec![1, 0] } else { vec![0] };
    for i in order {
        if ts[i].room() <= 0 || !tank_accepts(&*host, k, &e.items, m, i, &fluid) || !ts[i].takes(&fluid) {
            continue;
        }
        let n = take(host, rate.min(ts[i].room()));
        if n > 0 {
            ts[i].fill(&fluid, n, true);
            set_tank(e, m, i, &ts[i]);
            return true;
        }
    }
    false
}

/// doPush: the vat's output and the tank 100 mB, the binder's spare XP 50 mB, into the neighbour's FLUIDS.
pub(crate) fn fluid_push(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, e: &mut Fields, m: &Mach, f: usize) -> bool {
    if !matches!(m.kind, Kind::Soul | Kind::Vat | Kind::Tank) {
        return false;
    }
    let there = step(pos, f);
    let Some(cap) = level.capability(host, &FLUIDS, there, Some(FACES[opposite(f)])) else { return false };
    if m.kind == Kind::Soul {
        let Some(c) = crate::recipes::cached() else { return false };
        // SoulBinderConfig.soulFluidOutputRate.
        let max = (XP_RATIO * xp_excess(&*host, &c.more, &e.nbt, &e.items)).min(i64::from(config::i32(config::k::SOULBINDER_SOUL_FLUID_OUTPUT_RATE))) as i32;
        let max = max - max % XP_RATIO as i32;
        if max <= 0 {
            return false;
        }
        // Only whole points leave: offered in points, the most first, all or nothing each.
        let mut moved = 0;
        let mut want = max;
        while want >= XP_RATIO as i32 {
            let Some(res) = fluid_res(&*host, XP, 1) else { break };
            let ok = host
                .transaction(|host, tx| {
                    let n = cap.insert(host, tx, &res, want as u32).unwrap_or(0);
                    if n as i32 == want { Ok(n) } else { Err(()) }
                })
                .is_ok();
            if ok {
                moved = want;
                break;
            }
            want -= XP_RATIO as i32;
        }
        let have = xp_of(e);
        set_xp(e, have - i64::from(moved) / XP_RATIO);
        return moved > 0;
    }
    let i = if m.kind == Kind::Vat { 1 } else { 0 };
    let mut t = tanks(e, m)[i].clone();
    let Some(fluid) = t.fluid.clone() else { return false };
    let n = t.amount.min(100);
    let Some(res) = fluid_res(&*host, &fluid, 1) else { return false };
    let moved = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, &res, n as u32).unwrap_or(0).min(n as u32))).unwrap_or(0) as i32;
    if moved > 0 {
        t.remove(moved);
        set_tank(e, m, i, &t);
        return true;
    }
    false
}

/// The tanks' own validators: fuels and coolants (FuelTank, CoolantTank), the generator's one fluid, the vat's recipe
/// inputs (getInputTank).
fn tank_accepts(host: &dyn Host, k: &Recipes, items: &[Option<ItemStack>], m: &Mach, i: usize, f: &str) -> bool {
    match (m.kind, i) {
        (Kind::Combustion, 0) => k.coolant(f).is_some(),
        (Kind::Combustion, _) => k.fuel(f).is_some(),
        (Kind::Zombie, _) => f == if m.id == "enderio:ender_generator" { ENDER } else { NUTRIENT },
        (Kind::Vat, 0) => {
            let a = items.first().cloned().flatten();
            let b = items.get(1).cloned().flatten();
            k.vat.iter().any(|r| {
                r.fluid_in == f
                    && [a.as_ref(), b.as_ref()]
                        .iter()
                        .enumerate()
                        .all(|(g, s)| s.is_none_or(|s| r.groups.get(g).is_some_and(|l| l.iter().any(|(ing, _)| ing.test(host, s)))))
            })
        }
        (Kind::Tank, _) => true,
        (Kind::LavaGen, _) => f == "minecraft:lava",
        (Kind::KillerJoe, _) => f == NUTRIENT,
        // isValidFluid: a WeatherTask's fluid, and the one already in the tank (SmartTank).
        (Kind::Weather, _) => crate::obelisk::weather_fluid(f),
        (Kind::Farm, _) => f == "minecraft:water",
        (Kind::InvPanel, _) => f == NUTRIENT,
        (Kind::Niard, _) => crate::niard::valid_fluid(host, f),
        _ => false,
    }
}

/// getInputTank(fluid) of ITankAccess.
fn input_tank(host: &dyn Host, k: &Recipes, items: &[Option<ItemStack>], m: &Mach, f: &str) -> Option<usize> {
    match m.kind {
        Kind::Combustion => {
            if k.coolant(f).is_some() {
                Some(0)
            } else if k.fuel(f).is_some() {
                Some(1)
            } else {
                None
            }
        }
        _ => (0..tank_defs(m).len()).find(|i| tank_defs(m)[*i].2 && tank_accepts(host, k, items, m, *i, f)),
    }
}

// ---- The FLUIDS capability others see (SmartTankFluidMachineHandler)

/// A machine's tanks as `side` reaches them: DISABLED nothing; NONE, PULL, PUSH_PULL fill; NONE, PUSH, PUSH_PULL
/// drain; no side reads all and moves none. The soul binder's XP is one tank of XP juice (20 mB a point).
pub(crate) struct MachineFluids(pub BlockSide);

pub(crate) struct Seen {
    m: &'static Mach,
    entity: BlockEntityRef,
    nbt: Compound,
    items: Vec<Option<ItemStack>>,
    fill: bool,
    drain: bool,
}

impl MachineFluids {
    fn read(&self, host: &dyn Host) -> Option<Seen> {
        let (m, entity, f) = read_at(host, &self.0)?;
        if !has_fluids(m) {
            return None;
        }
        let mode = self.0.side.map(|d| face_modes(&f.nbt)[face_index(d)]);
        if mode == Some(IO_DISABLED) {
            return None;
        }
        let fill = mode.is_some_and(|m| matches!(m, IO_NONE | IO_PULL | IO_PUSH_PULL));
        let drain = mode.is_some_and(|m| matches!(m, IO_NONE | IO_PUSH | IO_PUSH_PULL));
        Some(Seen { m, entity, nbt: f.nbt, items: f.items, fill, drain })
    }

    fn write_tank(host: &mut dyn ServerHost, s: &Seen, i: usize, t: &Tank) -> bool {
        let Some((key, ..)) = tank_defs(s.m).get(i).copied() else { return false };
        let mut c = Compound::new();
        sc(&mut c, key, tank_nbt(t));
        matches!(s.entity.merge_keep(host, c), Ok(true))
    }

    fn write_xp(host: &mut dyn ServerHost, s: &Seen, xp: i64) -> bool {
        let mut c = Compound::new();
        sc(&mut c, "xpCont", xp_nbt(xp));
        matches!(s.entity.merge_keep(host, c), Ok(true))
    }
}

impl ResourceHandler<FluidResource> for MachineFluids {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.read(&*host).map_or(0, |s| if s.m.kind == Kind::Soul { 1 } else { tank_defs(s.m).len() })
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        let s = self.read(&*host)?;
        if s.m.kind == Kind::Soul {
            let n = (XP_RATIO * xp_of_nbt(&s.nbt)).min(i64::from(i32::MAX)) as u32;
            return (n > 0).then(|| fluid_res(&*host, XP, n)).flatten();
        }
        let t = tanks_of(&s.nbt, s.m).get(index)?.clone();
        fluid_res(&*host, &t.fluid?, t.amount as u32)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let Some(s) = self.read(&*host) else { return 0 };
        if s.m.kind == Kind::Soul {
            return (XP_RATIO * xp_of_nbt(&s.nbt)).min(i64::from(i32::MAX)) as u32;
        }
        tanks_of(&s.nbt, s.m).get(index).map_or(0, |t| t.amount.max(0) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: Option<&FluidResource>) -> u32 {
        let Some(s) = self.read(&*host) else { return 0 };
        if s.m.kind == Kind::Soul {
            // No fluid in particular: the general limit (the XP tank's).
            return if resource.is_none_or(|r| fluid_id(&*host, r).as_deref() == Some(XP)) { i32::MAX as u32 } else { 0 };
        }
        tank_defs(s.m).get(index).map_or(0, |d| d.1 as u32)
    }

    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let _ = tx;
        let Some(s) = self.read(&*host) else { return 0 };
        let Some(f) = fluid_id(&*host, resource) else { return 0 };
        if !s.fill || amount == 0 || resource.to_stack(1).has_components() {
            return 0;
        }
        let Some(c) = crate::recipes::cached() else { return 0 };
        let k = &c.more;
        if s.m.kind == Kind::Soul {
            // The binder takes no more than the next recipe still needs, in whole points.
            let max = (XP_RATIO * xp_required(&*host, k, &s.nbt, &s.items)).max(0);
            if f != XP || max <= 0 {
                return 0;
            }
            let points = i64::from(amount).min(max) / XP_RATIO;
            if points <= 0 {
                return 0;
            }
            let have = xp_of_nbt(&s.nbt);
            return if Self::write_xp(host, &s, have + points) { (points * XP_RATIO) as u32 } else { 0 };
        }
        let defs = tank_defs(s.m);
        let ts = tanks_of(&s.nbt, s.m);
        let Some(d) = defs.get(index) else { return 0 };
        if !d.2 || !tank_accepts(&*host, k, &s.items, s.m, index, &f) {
            return 0;
        }
        let mut t = ts[index].clone();
        let n = t.fill(&f, amount.min(i32::MAX as u32) as i32, true);
        if n > 0 && Self::write_tank(host, &s, index, &t) { n as u32 } else { 0 }
    })())
    }

    fn extract_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok((|| -> u32 {
        let _ = tx;
        let Some(s) = self.read(&*host) else { return 0 };
        let Some(f) = fluid_id(&*host, resource) else { return 0 };
        if !s.drain || amount == 0 {
            return 0;
        }
        if s.m.kind == Kind::Soul {
            let Some(c) = crate::recipes::cached() else { return 0 };
            if f != XP {
                return 0;
            }
            let points = (i64::from(amount) / XP_RATIO).min(xp_excess(&*host, &c.more, &s.nbt, &s.items));
            if points <= 0 {
                return 0;
            }
            let have = xp_of_nbt(&s.nbt);
            return if Self::write_xp(host, &s, have - points) { (points * XP_RATIO) as u32 } else { 0 };
        }
        let defs = tank_defs(s.m);
        let Some(d) = defs.get(index) else { return 0 };
        // The generators' tanks never drain; the vat's output and the tank do.
        if !d.3 {
            return 0;
        }
        let mut t = tanks_of(&s.nbt, s.m)[index].clone();
        if t.fluid.as_deref() != Some(f.as_str()) {
            return 0;
        }
        let n = t.remove(amount.min(i32::MAX as u32) as i32);
        if n > 0 && Self::write_tank(host, &s, index, &t) { n as u32 } else { 0 }
    })())
    }
}

// ---- The dropped item and its placing

/// The dropped item: the tank's fluid as `horizon_fluid` (the tank item's ITEM_FLUIDS reads it); the enchanter's
/// preview stays behind.
pub(crate) fn item_data(e: &Fields, m: &Mach, root: &mut Compound) {
    if m.kind == Kind::Tank {
        let t = &tanks(e, m)[0];
        if let Some(f) = &t.fluid {
            let mut c = Compound::new();
            ss(&mut c, "Fluid", f);
            si(&mut c, "Amount", t.amount);
            sc(root, "horizon_fluid", c);
        }
    }
    if m.kind == Kind::Enchanter
        && let Some(Tag::Compound(d)) = root.get_mut(&js("data"))
    {
        let kept: Vec<Tag> = glist(d, "inventory").iter().filter(|t| !matches!(t, Tag::Compound(c) if gi(c, "Slot", -1) == 3)).cloned().collect();
        d.insert(js("inventory"), Tag::List(kept.into()));
    }
}

/// readCustomNBT's tank: a tank item filled through its ITEM_FLUIDS (its `horizon_fluid`) wins.
pub(crate) fn placed_data(root: &Compound, e: &mut Fields, m: &Mach) {
    if m.kind != Kind::Tank {
        return;
    }
    if let Some(c) = gc(root, "horizon_fluid") {
        let cap = tank_defs(m)[0].1;
        let amount = gi(c, "Amount", 0).clamp(0, cap);
        let t = Tank { fluid: gs(c, "Fluid").filter(|_| amount > 0), amount, capacity: cap };
        set_tank(e, m, 0, &if t.fluid.is_some() { t } else { Tank { capacity: cap, ..Tank::default() } });
    }
}

// ---- Clicks: buckets on the machines (EnderCore FluidUtil), the soul vial (ItemSoulVial)

/// fillInternalTankFromPlayerHandItem, then fillPlayerHandItemFromInternalTank, through the hand's ITEM_FLUIDS (an
/// empty bucket and an Ender IO fluid: its bucket). True when fluid moved.
pub(crate) fn bucket_click(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, m: &Mach, click: &BlockClick<'_>) -> bool {
    if !has_fluids(m) {
        return false;
    }
    let Some(held) = click.stack.cloned() else { return false };
    let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
    let creative = host.player(click.player).and_then(|p| p.is_creative(&*host)).unwrap_or(false);
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let Some(nbt) = entity.data(&*host) else { return false };
    let items: Vec<Option<ItemStack>> = (0..m.slots as u32).map(|i| entity.item_slot(&*host, i).ok().flatten()).collect();
    let Some(c) = crate::recipes::cached() else { return false };
    let k = &c.more;
    let empty_bucket = sid(&held) == "minecraft:bucket";
    let content = place_fluid(host, &place);
    if content.is_none() && !empty_bucket {
        return false;
    }
    let write = |host: &mut dyn ServerHost, key: &str, v: Compound| {
        let mut c = Compound::new();
        sc(&mut c, key, v);
        let _ = entity.merge_keep(host, c);
    };
    // Into the machine.
    if let Some((Some(f), a, _)) = content.clone().filter(|(_, a, _)| *a > 0) {
        if m.kind == Kind::Soul {
            if f == XP {
                let drained = if creative { Some((f.clone(), a)) } else { place_drain(host, &place, i32::MAX) };
                if let Some((_, n)) = drained {
                    write(host, "xpCont", xp_nbt(xp_of_nbt(&nbt) + i64::from(n) / XP_RATIO));
                    return true;
                }
            }
        } else if let Some(i) = input_tank(&*host, k, &items, m, &f) {
            let mut t = tanks_of(&nbt, m)[i].clone();
            if t.takes(&f) && t.room() > 0 {
                // A creative player's container stays as it was.
                let n = if creative { a.min(t.room()) } else { place_drain(host, &place, t.room()).map_or(0, |(_, n)| n) };
                if n > 0 {
                    t.fill(&f, n, true);
                    write(host, tank_defs(m)[i].0, tank_nbt(&t));
                    return true;
                }
            }
        }
    }
    // Out of the machine, into the container (the output tanks).
    let outs: Vec<usize> = match m.kind {
        Kind::Vat => vec![1],
        Kind::Tank | Kind::Soul => vec![0],
        _ => Vec::new(),
    };
    for i in outs {
        let (f, amount) = if m.kind == Kind::Soul {
            (XP.to_owned(), (XP_RATIO * xp_of_nbt(&nbt)).min(i64::from(i32::MAX)) as i32)
        } else {
            let t = tanks_of(&nbt, m)[i].clone();
            match t.fluid {
                Some(f) => (f, t.amount),
                None => continue,
            }
        };
        if amount <= 0 {
            continue;
        }
        let n = if empty_bucket && (creative || f.starts_with("enderio:")) {
            // An empty bucket: an Ender IO fluid fills it as its own bucket (vanilla's bucket handler has water and
            // lava only); a creative player's empty bucket stays as it was (doFill), the fluid still taken.
            let Some((n, full)) = item_fill(host, &held, &f, amount) else { continue };
            if !creative {
                let Some(full) = full else { continue };
                let ok = host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(&full), 1) == Ok(1) { Ok(()) } else { Err(()) }).is_ok();
                if !ok {
                    continue;
                }
            }
            n
        } else {
            let n = place_fill(host, &place, &f, amount);
            if n <= 0 {
                continue;
            }
            n
        };
        if m.kind == Kind::Soul {
            write(host, "xpCont", xp_nbt(xp_of_nbt(&nbt) - i64::from(n) / XP_RATIO));
        } else {
            let mut t = tanks_of(&nbt, m)[i].clone();
            t.remove(n);
            write(host, tank_defs(m)[i].0, tank_nbt(&t));
        }
        return true;
    }
    false
}

/// The soul vials' Part: catching a mob (itemInteractionForEntity) and letting it out (onItemUse).
pub(crate) struct SoulVial;

#[mod_api::sunrise_part]
impl ItemPart for SoulVial {
    /// Server only, as before: `Some(true)` owned and swung (SuccessServer), `Some(false)` owned without (Consume).
    fn item_interact_mob(&self, host: HostSide, event: &mut ItemInteractMobEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        catch_mob(host, event.entity, event.kind, event.stack)
            .map(|swing| if swing { InteractionResult::SuccessServer } else { InteractionResult::Consume })
    }

    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        server_use_on(host, |host| if release(host, event) { Flow::Cancel } else { Flow::Continue })
    }
}

/// The player holding a vial (the hand that holds this exact stack).
fn vial_hand(host: &mut dyn ServerHost, stack: &ItemStack) -> Option<(PlayerRef, ItemPlace)> {
    let mut players: Vec<PlayerRef> = host.players().acting_player().into_iter().collect();
    players.extend(host.players().server_players());
    for p in players {
        let Some(uuid) = p.entity().uuid(host) else { continue };
        for hand in [Hand::Main, Hand::Off] {
            let place = ItemPlace::PlayerHand { player: uuid, hand };
            if place.with_stack(host, |h| h.project()).flatten().is_some_and(|h| h == *stack) {
                return Some((p, place));
            }
        }
    }
    None
}

/// The hand's one item turned into `result` (an exchange of one: from a bigger stack it goes to the inventory).
fn swap_one(host: &mut dyn ServerHost, place: &ItemPlace, result: &ItemStack) -> bool {
    host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(result), 1) == Ok(1) { Ok(()) } else { Err(()) }).is_ok()
}

/// ItemSoulVial.itemInteractionForEntity: an empty vial (or any vial in creative) takes a living mob, never a player;
/// in creative the mob stays and a filled vial is given.
fn catch_mob(host: &mut dyn ServerHost, entity: i32, kind: &str, stack: &ItemStack) -> Option<bool> {
    let (player, place) = vial_hand(host, stack)?;
    let creative = player.is_creative(&*host).unwrap_or(false);
    if sid(stack) == "enderio:filled_soul_vial" && !creative {
        return None;
    }
    if kind == "minecraft:player" {
        let _ = player.tell(host, Text::literal("Cannot capture players"));
        return Some(true);
    }
    let e = host.entity(entity as u32)?;
    if LivingRef::new(e).alive(&*host) != Some(true) {
        return None;
    }
    let mut nbt = e.nbt(host)?;
    nbt.insert(js("id"), Tag::String(js(kind)));
    let mut data = Compound::new();
    ss(&mut data, "entityId", kind);
    sc(&mut data, "entity", nbt);
    let mut vial = new_stack("enderio:filled_soul_vial", 1)?;
    set_custom_data(&mut vial, data);
    if creative {
        let _ = player.drop_stack(host, vial, false);
        return Some(true);
    }
    if !swap_one(host, &place, &vial) {
        return None;
    }
    e.discard(host);
    Some(true)
}

/// ItemSoulVial.onItemUse: a filled vial lets its mob out on the face clicked; an empty one comes back.
fn release(host: &mut dyn ServerHost, event: &mut UseOnEvent<'_>) -> bool {
    let held = event.stack;
    if sid(held) != "enderio:filled_soul_vial" {
        return false;
    }
    let Some(data) = custom_data(held) else { return false };
    let Some(kind) = soul_of(held) else { return false };
    let Some(level) = host.player(event.player).and_then(|p| p.entity().level(&*host)) else { return false };
    let mut nbt = gc(&data, "entity").cloned().unwrap_or_default();
    for k in ["UUID", "Pos", "Motion", "Rotation", "id"] {
        rm(&mut nbt, k);
    }
    if let Some(name) = gs(&data, "customName") {
        ss(&mut nbt, "CustomName", &name);
    }
    let (p, f) = (event.pos, event.face);
    let at = [f64::from(p[0] + f[0]) + 0.5, f64::from(p[1] + f[1]), f64::from(p[2] + f[2]) + 0.5];
    let Some(mob) = level.spawn_mob(host, &kind, at, SpawnReason::SpawnItemUse) else { return true };
    if !nbt.is_empty() {
        mob.merge_nbt(host, nbt);
    }
    let creative = host.player(event.player).and_then(|p| p.is_creative(&*host)).unwrap_or(false);
    if !creative && let Some(empty) = new_stack("enderio:soul_vial", 1) {
        let place = ItemPlace::PlayerHand { player: event.player, hand: event.hand };
        swap_one(host, &place, &empty);
    }
    true
}

/// The tooltips: a soul vial's mob, a tank item's fluid.
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    let id = sid(stack);
    if (id == "enderio:filled_soul_vial" || id == "enderio:broken_spawner")
        && let Some(soul) = soul_of(stack)
    {
        let (ns, path) = soul.split_once(':').unwrap_or(("minecraft", &soul));
        let name = lang(host, &format!("entity.{ns}.{path}"), path);
        lines.push((Text::literal(&name), u32::MAX));
    }
    if matches!(id, "enderio:fluid_tank" | "enderio:pressurized_fluid_tank")
        && let Some(c) = custom_data(stack).and_then(|d| gc(&d, "horizon_fluid").cloned())
        && let Some(f) = gs(&c, "Fluid")
    {
        let line = format!("{} {} mB", host.fluid_name(&f), commas(i64::from(gi(&c, "Amount", 0))));
        lines.push((Text::literal(&line), u32::MAX));
    }
}

// ---- Menu buttons (server side)

pub(crate) const B_DUMP_INPUT: i32 = 400;
pub(crate) const B_VOID_OUTPUT: i32 = 401;
pub(crate) const B_USE_XP: i32 = 410;
pub(crate) const B_VOID_MODE: i32 = 420; // + mode
pub(crate) fn menu_button(host: &mut dyn ServerHost, player: u128, pos: Pos, e: &mut Fields, m: &Mach, id: i32) -> bool {
    match (m.kind, id) {
        // PacketDumpTank: 1 moves the input into the output (not while active), 2 voids the output.
        (Kind::Vat, B_DUMP_INPUT) => {
            let mut input = read_tank(&e.nbt, "inputTank", 8000);
            let mut output = read_tank(&e.nbt, "outputTank", 8000);
            let msg = if is_active(e, m) {
                Some("Cannot dump tank while the vat is active")
            } else if let Some(f) = input.fluid.clone() {
                if output.takes(&f) && output.room() > 0 {
                    let n = output.fill(&f, input.amount, true);
                    input.remove(n);
                    None
                } else {
                    Some("Output tank is not empty")
                }
            } else {
                None
            };
            write_tank(&mut e.nbt, "inputTank", &input);
            write_tank(&mut e.nbt, "outputTank", &output);
            if let (Some(msg), Some(p)) = (msg, host.player(player)) {
                let _ = p.tell(host, Text::literal(msg));
            }
            true
        }
        (Kind::Vat, B_VOID_OUTPUT) => {
            write_tank(&mut e.nbt, "outputTank", &Tank { capacity: 8000, ..Tank::default() });
            true
        }
        // ContainerSoulBinder.doDrainXP: the player's XP up to the level the next recipe needs (creative: free).
        (Kind::Soul, B_USE_XP) => {
            let Some(c) = crate::recipes::cached() else { return true };
            if task(e).is_some() {
                return true;
            }
            let Some(r) = soul_recipe(&*host, &c.more, &e.items) else { return true };
            let target = exp_for_level(r.levels);
            let have = xp_of(e);
            let Some(p) = host.player(player) else { return true };
            if p.is_creative(&*host).unwrap_or(false) {
                set_xp(e, have + target);
                return true;
            }
            let need = target - have;
            if need <= 0 {
                return true;
            }
            let drain = need.min(player_total_xp(&*host, p));
            if drain > 0 {
                set_xp(e, have + drain);
                add_player_xp(host, p, -drain);
                if let Some(level) = level_of(&*host) {
                    level.play_sound(host, "minecraft:entity.experience_orb.pickup", centre(pos), SoundSource::Blocks, 0.1, 0.5, None);
                }
            }
            true
        }
        // PacketTankVoidMode.
        (Kind::Tank, B_VOID_MODE..=422) => {
            si(&mut e.nbt, "voidMode", id - B_VOID_MODE);
            true
        }
        _ => false,
    }
}

// ---- Data slots for the screens

fn put_tank(d: &mut [i32], at: usize, t: &Tank) {
    d[at] = fluid_no(t.fluid.as_deref());
    put2(d, at + 1, t.amount);
    put2(d, at + 3, t.capacity);
}

/// A tank from a screen's data slots (the mob machines' screens).
pub(crate) fn tank_of_data(d: &[i32], at: usize) -> Tank {
    tank_data(d, at)
}

pub(crate) fn tank_data(d: &[i32], at: usize) -> Tank {
    Tank { fluid: fluid_of_no(d[at]).map(str::to_owned), amount: get2(d, at + 1), capacity: get2(d, at + 3) }
}

pub(crate) fn fill_data(_host: &dyn Host, _c: &Caches, e: &Fields, m: &Mach, d: &mut [i32]) {
    for (i, t) in tanks(e, m).iter().enumerate().take(2) {
        put_tank(d, if i == 0 { D_TANK0 } else { D_TANK1 }, t);
    }
    match m.kind {
        Kind::Combustion => {
            // The power bar's "Max:" is the energy per tick; under the tanks, ticks per mB.
            put2(d, D_USE, gi(&e.nbt, "generated", 0));
            d[D_X] = gi(&e.nbt, "hz_tpc", 0).clamp(0, 65535);
            d[D_X + 1] = gi(&e.nbt, "hz_tpf", 0).clamp(0, 65535);
        }
        Kind::Zombie => d[D_X] = if m.id == "enderio:ender_generator" { 96 } else { 12 },
        Kind::Vat => {
            d[D_X] = gi(&e.nbt, "hz_vm0", 0).clamp(0, 65535);
            d[D_X + 1] = gi(&e.nbt, "hz_vm1", 0).clamp(0, 65535);
            if let Some(t) = task(e) {
                d[D_X + 2] = fluid_no(Some(&t.fluid_in));
                d[D_X + 3] = fluid_no(Some(&t.fluid_out));
            }
        }
        Kind::Soul => {
            put2(d, D_X, xp_of(e).min(i64::from(i32::MAX)) as i32);
            // The next recipe's level + 1 (0: none), worked out on the server (screen_flags).
            d[D_X + 2] = gi(&e.nbt, "hz_soul_lv", 0).clamp(0, 65535);
        }
        Kind::Enchanter => {
            d[D_X] = gi(&e.nbt, "hz_cost", 0).clamp(0, 65535);
            d[D_X + 1] = gi(&e.nbt, "hz_afford", 0);
        }
        Kind::Tank => {
            d[D_X] = void_mode(e);
            d[D_X + 1] = i32::from(can_void(e, m));
        }
        Kind::Charger => {
            put2(d, D_USE, gi(&e.nbt, "hz_rate", 0));
            let p = gf(&e.nbt, "hz_progress", 0.0);
            d[D_PROGRESS] = if p > 0.0 { (p * 10000.0) as i32 + 1 } else { 0 };
        }
        _ => {}
    }
}

/// What the server works out for a screen each tick (the client has no recipe matches): the soul binder's next
/// recipe level, the vat's multiplier labels.
pub(crate) fn screen_flags(host: &mut dyn ServerHost, e: &mut Fields, m: &Mach) {
    let Some(c) = crate::recipes::cached() else { return };
    let k = &c.more;
    if m.kind == Kind::Soul {
        let lv = soul_recipe(&*host, k, &e.items).map_or(0, |r| r.levels.max(0) + 1);
        si(&mut e.nbt, "hz_soul_lv", lv);
    }
    if m.kind == Kind::Vat {
        // The multiplier labels: each input slot's multiplier x 1000 + 1 (0: no label).
        for slot in 0..2usize {
            let mult = e.items.get(slot).cloned().flatten().and_then(|s| {
                k.vat.iter().filter_map(|r| r.groups.get(slot)).flat_map(|g| g.iter()).find(|(i, _)| i.test(&*host, &s)).map(|(_, m)| *m)
            });
            let v = mult.filter(|m| *m > 0.0).map_or(0, |m| (m * 1000.0).round() as i32 + 1);
            si(&mut e.nbt, if slot == 0 { "hz_vm0" } else { "hz_vm1" }, v);
        }
    }
}

/// The binder's needs for its screen, from the menu's data (the server's answer): the required level, and whether
/// the binder holds less XP than it.
fn soul_needs(data: &[i32]) -> Option<(i32, bool)> {
    let lv = data[D_X + 2] - 1;
    if lv < 0 || data[D_PROGRESS] > 0 {
        return None;
    }
    Some((lv, exp_for_level(lv) > i64::from(get2(data, D_X))))
}

// ---- Screens (3.2.4-3.2.12)

pub(crate) fn slots(m: &Mach) -> Vec<Option<[f32; 2]>> {
    if crate::power::ours(m) {
        return crate::power::slots(m);
    }
    if crate::mobs::ours(m) {
        return crate::mobs::slots(m);
    }
    if crate::automation::ours(m) {
        return crate::automation::slots(m);
    }
    if crate::invpanel::ours(m) {
        return crate::invpanel::slots(m);
    }
    let all: Vec<[f32; 2]> = match m.kind {
        Kind::Combustion | Kind::Zombie => vec![[12.0, 60.0]],
        Kind::Vat => vec![[56.0, 12.0], [105.0, 12.0], [8.0, 58.0]],
        Kind::Soul => vec![[38.0, 34.0], [59.0, 34.0], [112.0, 34.0], [134.0, 34.0], [12.0, 60.0]],
        Kind::Slice => vec![
            [44.0, 40.0], [62.0, 40.0], [80.0, 40.0], [44.0, 58.0], [62.0, 58.0], [80.0, 58.0], [54.0, 16.0], [72.0, 16.0],
            [134.0, 49.0], [12.0, 60.0],
        ],
        Kind::Enchanter => vec![[16.0, 35.0], [65.0, 35.0], [85.0, 35.0], [144.0, 35.0]],
        Kind::Tank => vec![[44.0, 21.0], [116.0, 21.0], [15.0, 36.0], [44.0, 52.0], [116.0, 52.0]],
        Kind::Charger => vec![[75.0, 28.0], [126.0, 28.0], [33.0, 60.0]],
        Kind::Painter => vec![[67.0, 34.0], [38.0, 34.0], [121.0, 34.0], [12.0, 60.0]],
        Kind::Niard => crate::niard::SLOTS.to_vec(),
        _ => Vec::new(),
    };
    (0..m.slots).map(|i| all.get(i).copied()).collect()
}

pub(crate) fn texture(m: &Mach) -> &'static str {
    if crate::automation::ours(m) {
        return crate::automation::texture(m);
    }
    match m.kind {
        Kind::Combustion => "enderio:gui/40/combustion_gen",
        Kind::Zombie => "enderio:gui/40/zombie_generator",
        Kind::Vat => "enderio:gui/40/vat",
        Kind::Soul => "enderio:gui/40/soul_fuser",
        Kind::Slice => "enderio:gui/40/slice_and_splice",
        Kind::Enchanter => "enderio:gui/40/enchanter",
        Kind::Tank => "enderio:gui/40/tank",
        Kind::Charger if m.level == 0 => "enderio:gui/40/wired_charger_simple",
        Kind::Charger => "enderio:gui/40/wired_charger",
        Kind::Niard => crate::niard::TEXTURE,
        _ => "enderio:gui/40/painter",
    }
}

fn power_rect(m: &Mach) -> Option<[f32; 4]> {
    match m.kind {
        Kind::Enchanter | Kind::Tank => None,
        Kind::Vat => Some([12.0, 12.0, 9.0, 42.0]),
        Kind::Charger => Some([37.0, 14.0, 9.0, 42.0]),
        _ => Some([16.0, 14.0, 9.0, 42.0]),
    }
}

/// EC RenderUtil.renderGuiTank: the fluid's look (DrawContext::fluid squares; TODO(sunrise#6123): a rect / tinted fluid draw), from the bottom, at least 1 pixel. The
/// API draws a fluid as a square, so each row is squares of the row's height side by side (the last one flush with
/// the right edge).
pub(crate) fn gui_tank(d: &mut dyn DrawContext, o: [f32; 2], fluid: &str, capacity: i32, amount: i32, r: [f32; 4]) {
    if capacity <= 0 || amount <= 0 {
        return;
    }
    let h = (amount as f32 * r[3] / capacity as f32).min(r[3]).max(1.0).floor();
    let (x0, bottom, w) = (o[0] + r[0], o[1] + r[1] + r[3], r[2]);
    let mut y = 0.0;
    while y < h {
        let row = (h - y).min(w).min(16.0);
        let mut x = 0.0;
        while x < w {
            let xx = if x + row > w { w - row } else { x };
            d.fluid(fluid, [x0 + xx, bottom - y - row], row);
            x += row;
        }
        y += row;
    }
}

fn centred(d: &mut dyn DrawContext, o: [f32; 2], s: &str, cx: f32, y: f32, argb: u32, shadow: bool) {
    let w = d.text_width(s);
    text(d, s, o[0] + cx - (w / 2.0).floor(), o[1] + y, argb, shadow);
}

fn generating(host: &dyn ClientHost, d: &mut dyn DrawContext, o: [f32; 2], data: &[i32]) {
    let rate = if data[D_ACTIVE] != 0 { i64::from(get2(data, D_USE)) } else { 0 };
    let line = lang(host, "enderio.gui.combustion_generator.output", "Generating: %s").replacen("%s", &rft(rate), 1);
    centred(d, o, &line, 88.0, 7.0, 0xFFFF_FFFF, true);
}

const ICON_DUMP: [f32; 2] = [128.0, 176.0];
const ICON_VOID: [f32; 2] = [112.0, 176.0];
const ICON_XP: [f32; 2] = [128.0, 224.0];
const VOID_ICONS: [[f32; 2]; 3] = [[0.0, 192.0], [160.0, 208.0], [64.0, 192.0]];
const DUMP1: [f32; 4] = [29.0, 62.0, 16.0, 16.0];
const DUMP2: [f32; 4] = [131.0, 62.0, 16.0, 16.0];
const XP_BUTTON: [f32; 4] = [125.0, 57.0, 16.0, 16.0];
const VOID_BUTTON: [f32; 4] = [155.0, 43.0, 16.0, 16.0];

fn icon_button(d: &mut dyn DrawContext, o: [f32; 2], r: [f32; 4], uv: [f32; 2], mouse: [f32; 2]) {
    button(d, o, r, false, mouse);
    icon(d, o, [r[0] + 1.0, r[1] + 1.0], uv, [16.0, 16.0], [14.0, 14.0]);
}

pub(crate) fn draw(host: &dyn ClientHost, m: &Mach, data: &[i32], d: &mut dyn DrawContext, o: [f32; 2], mouse: [f32; 2]) {
    if crate::power::ours(m) {
        return crate::power::draw(host, m, data, d, o, mouse);
    }
    if crate::mobs::ours(m) {
        return crate::mobs::draw(host, m, data, d, o, mouse);
    }
    if crate::automation::ours(m) {
        return crate::automation::draw(host, m, data, d, o, mouse);
    }
    if crate::invpanel::ours(m) {
        return crate::invpanel::sensor::draw(host, data, d, o, mouse);
    }
    let tex = texture(m);
    let w = if m.kind == Kind::Charger { 218.0 } else { 176.0 };
    spr(d, tex, o, [0.0, 0.0], [0.0, 0.0, w, 166.0]);
    let p = progress(data);
    let t0 = tank_data(data, D_TANK0);
    let t1 = tank_data(data, D_TANK1);
    match m.kind {
        Kind::Combustion => {
            // The gauges show what is over 1000 mB; the first 1000 of each are drawn in the middle.
            let (coolant, fuel) = (&t0, &t1);
            if let Some(f) = &fuel.fluid {
                gui_tank(d, o, f, fuel.capacity - 1000, fuel.amount - 1000, [48.0, 21.0, 15.0, 47.0]);
            }
            if let Some(f) = &coolant.fluid {
                gui_tank(d, o, f, coolant.capacity - 1000, coolant.amount - 1000, [114.0, 21.0, 15.0, 47.0]);
                gui_tank(d, o, f, 1000, coolant.amount.min(1000), [72.0, 28.0, 33.0, 33.0]);
            }
            spr(d, tex, o, [72.0, 28.0], [0.0, 223.0, 33.0, 33.0]);
            if let Some(f) = &fuel.fluid {
                gui_tank(d, o, f, 1000, fuel.amount.min(1000), [81.0, 38.0, 14.0, 14.0]);
            }
            generating(host, d, o, data);
            if data[D_ACTIVE] != 0 {
                for (x, n) in [(114.0, data[D_X]), (48.0, data[D_X + 1])] {
                    let s = lang(host, "enderio.fluid.millibucket.format.tickper", "%s t/mB").replacen("%s", &n.to_string(), 1);
                    centred(d, o, &s, x + 7.0, 21.0 + 4.0 + 47.0, 0xFFFF_FFFF, true);
                }
            }
        }
        Kind::Zombie => {
            if let Some(f) = &t0.fluid {
                gui_tank(d, o, f, t0.capacity, t0.amount, [80.0, 21.0, 16.0, 47.0]);
            }
            generating(host, d, o, data);
            if data[D_ACTIVE] != 0 {
                let s = lang(host, "enderio.fluid.millibucket.format.tickper", "%s t/mB").replacen("%s", &data[D_X].to_string(), 1);
                centred(d, o, &s, 80.0 + 8.0, 21.0 + 4.0 + 46.0, 0xFFFF_FFFF, true);
            }
        }
        Kind::Vat => {
            if let Some(f) = &t0.fluid {
                gui_tank(d, o, f, t0.capacity, t0.amount, [30.0, 12.0, 15.0, 47.0]);
            }
            if let Some(f) = &t1.fluid {
                gui_tank(d, o, f, t1.capacity, t1.amount, [132.0, 12.0, 15.0, 47.0]);
            }
            if let Some(p) = p {
                let s = ((p * 14.0) as i32 + 1) as f32;
                spr(d, tex, o, [81.0, 77.0 - s], [176.0, 14.0 - s, 14.0, s]);
                // The vat window: the input until halfway, then the output (the API draws a fluid with no alpha).
                if let (Some(a), Some(b)) = (fluid_of_no(data[D_X + 2]), fluid_of_no(data[D_X + 3])) {
                    gui_tank(d, o, if p < 0.5 { a } else { b }, 1, 1, [76.0, 34.0, 26.0, 28.0]);
                }
            }
            spr(d, tex, o, [76.0, 34.0], [0.0, 228.0, 26.0, 28.0]);
            vat_labels(d, o, data);
            icon_button(d, o, DUMP1, ICON_DUMP, mouse);
            icon_button(d, o, DUMP2, ICON_VOID, mouse);
        }
        Kind::Soul => {
            if let Some(p) = p {
                spr(d, tex, o, [80.0, 34.0], [176.0, 14.0, ((p * 24.0) as i32 + 1) as f32, 16.0]);
            }
            xp_bar(d, o, data);
            if soul_needs(data).is_some_and(|(_, short)| short) {
                icon_button(d, o, XP_BUTTON, ICON_XP, mouse);
            }
        }
        Kind::Slice => {
            if let Some(p) = p {
                spr(d, tex, o, [103.0, 49.0], [176.0, 14.0, ((p * 24.0) as i32 + 1) as f32, 16.0]);
            }
        }
        Kind::Painter => {
            if let Some(p) = p {
                spr(d, tex, o, [88.0, 34.0], [176.0, 14.0, ((p * 24.0) as i32 + 1) as f32, 16.0]);
            }
        }
        Kind::Enchanter => {
            let cost = data[D_X];
            if cost > 0 {
                let ok = data[D_X + 1] != 0;
                let s = lang(host, "container.repair.cost", "Enchantment Cost: %1$s").replace("%1$s", &cost.to_string()).replacen("%s", &cost.to_string(), 1);
                centred(d, o, &s, 88.0, 57.0, if ok { 0xFF80_FF20 } else { 0xFFFF_6060 }, true);
                if !ok {
                    spr(d, tex, o, [99.0, 33.0], [176.0, 0.0, 28.0, 21.0]);
                }
            }
        }
        Kind::Tank => {
            if data[D_X + 1] != 0 {
                spr(d, tex, o, [14.0, 35.0], [176.0, 0.0, 18.0, 18.0]);
                icon_button(d, o, VOID_BUTTON, VOID_ICONS[data[D_X].clamp(0, 2) as usize], mouse);
            }
            if let Some(f) = &t0.fluid {
                gui_tank(d, o, f, t0.capacity, t0.amount, [80.0, 21.0, 16.0, 47.0]);
            }
        }
        Kind::Charger => {
            if let Some(p) = p {
                let s = (p * 37.0) as i32 as f32;
                spr(d, tex, o, [103.0, 17.0 + 37.0 - s], [242.0, 37.0 - s, 14.0, 38.0]);
            }
            let name = lang(host, &format!("block.{}", m.id.replace(':', ".")), m.id);
            centred(d, o, &name, 109.0, 4.0, 0xFFFF_FFFF, true);
        }
        Kind::Niard => crate::niard::draw(host, data, d, o, mouse),
        _ => {}
    }
    if m.cap.is_some() && data[D_CAP] == 0 {
        let at = if m.kind == Kind::Vat {
            [8.0, 58.0]
        } else if m.kind == Kind::Charger {
            [33.0, 60.0]
        } else {
            [12.0, 60.0]
        };
        icon(d, o, at, ICON_CAPACITOR, [16.0, 16.0], [16.0, 16.0]);
    }
    if let Some(r) = power_rect(m) {
        power_bar(d, o, r, f64::from(get2(data, D_ENERGY)), f64::from(get2(data, D_MAX)), data[D_CAP] != 0);
    }
}

/// GuiVat's multiplier labels: "x<mult>" of each filled input slot, grey, no shadow (from the server's data).
fn vat_labels(d: &mut dyn DrawContext, o: [f32; 2], data: &[i32]) {
    for (i, cx) in [(0usize, 63.0), (1, 113.0)] {
        let v = data[D_X + i];
        if v > 0 {
            let label = format!("x{}", java_float((v - 1) as f32 / 1000.0));
            centred(d, o, &label, cx, 32.0, 0xFF40_4040, false);
        }
    }
}

/// Java's Float.toString for the multipliers (1.0, 1.5, 0.25).
fn java_float(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// ExperienceBarRenderer at (56, 68), 65 long: the level (and the required one), the bar.
fn xp_bar(d: &mut dyn DrawContext, o: [f32; 2], data: &[i32]) {
    let xp = i64::from(get2(data, D_X));
    let level = level_for_xp(xp);
    let need = soul_needs(data);
    let (x, y, len) = (56.0, 68.0, 65.0);
    let short = need.is_some_and(|(l, _)| level < l);
    let label = match need {
        Some((l, _)) => format!("{level}/{l}"),
        None => level.to_string(),
    };
    let color = if short { 0xFFFF_001A } else { 0xFF80_FF20 };
    centred(d, o, &label, x + len / 2.0, y - 11.0, color, !short);
    icon(d, o, [x, y], [0.0, 91.0], [1.0, 5.0], [1.0, 5.0]);
    icon(d, o, [x + 1.0, y], [1.0, 91.0], [len - 2.0, 5.0], [len - 2.0, 5.0]);
    icon(d, o, [x + len - 1.0, y], [125.0, 91.0], [1.0, 5.0], [1.0, 5.0]);
    let cap = xp_bar_cap(level) as f32;
    let frac = ((xp - exp_for_level(level)) as f32 / cap.max(1.0)).clamp(0.0, 1.0);
    let filled = (frac * (len - 2.0)).floor();
    if filled > 0.0 {
        fill(d, o, [x + 1.0, y + 1.0, filled, 3.0], 0xFF00_7F0E);
    }
}

/// The highlight rectangles of the hovered face: (rect, blue for pulling or orange for pushing).
pub(crate) fn tint_rects(m: &Mach) -> Vec<([f32; 4], bool)> {
    if crate::power::ours(m) {
        return crate::power::tint_rects(m);
    }
    if crate::mobs::ours(m) {
        return crate::mobs::tint_rects(m);
    }
    if crate::automation::ours(m) {
        return crate::automation::tint_rects(m);
    }
    if crate::invpanel::ours(m) {
        return Vec::new();
    }
    if crate::niard::ours(m) {
        return crate::niard::tint_rects();
    }
    let sq = |p: [f32; 2]| [p[0], p[1], 16.0, 16.0];
    let s = slots(m);
    let slot = |i: usize| s.get(i).copied().flatten().map(sq);
    let mut out = Vec::new();
    match m.kind {
        Kind::Combustion => {
            out.push(([46.0, 19.0, 19.0, 51.0], true));
            out.push(([112.0, 19.0, 19.0, 51.0], true));
        }
        Kind::Zombie => out.push(([78.0, 19.0, 19.0, 51.0], true)),
        Kind::Vat => {
            out.push(([28.0, 10.0, 19.0, 51.0], true));
            out.push(([130.0, 10.0, 19.0, 51.0], false));
        }
        Kind::Painter => {
            out.extend(slot(0).map(|r| (r, true)));
            out.push(([117.0, 31.0, 24.0, 24.0], false));
        }
        _ => {
            for &i in m.inputs {
                out.extend(slot(i).map(|r| (r, true)));
            }
            for &i in m.outputs {
                out.extend(slot(i).map(|r| (r, false)));
            }
        }
    }
    out
}

fn mb_line(host: &dyn ClientHost, t: &Tank) -> String {
    match &t.fluid {
        Some(f) => format!("{} / {} mB of {}", commas(i64::from(t.amount)), commas(i64::from(t.capacity)), host.fluid_name(f)),
        None => format!("{} / {} mB", commas(i64::from(t.amount)), commas(i64::from(t.capacity))),
    }
}

pub(crate) fn tooltip_lines(host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], lines: &mut Vec<String>) {
    if crate::power::ours(m) {
        return crate::power::tooltip_lines(host, m, data, at, lines);
    }
    if crate::mobs::ours(m) {
        return crate::mobs::tooltip_lines(host, m, data, at, lines);
    }
    if crate::automation::ours(m) {
        return crate::automation::tooltip_lines(host, m, data, at, lines);
    }
    if crate::invpanel::ours(m) {
        return crate::invpanel::sensor::tooltip(host, data, at, lines);
    }
    if crate::niard::ours(m) && !power_rect(m).is_some_and(|r| inside(r, at)) {
        return crate::niard::tooltip_lines(host, data, at, lines);
    }
    let t0 = tank_data(data, D_TANK0);
    let t1 = tank_data(data, D_TANK1);
    if power_rect(m).is_some_and(|r| inside(r, at)) {
        if data[D_CAP] == 0 {
            lines.push(lang(host, "enderio.gui.generic.nocap.line1", "§3Capacitor missing"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line2", "Insert any capacitor so"));
            lines.push(lang(host, "enderio.gui.generic.nocap.line3", "this machine can work!"));
        } else {
            lines.push(lang(host, "enderio.gui.generic.max", "Max: %s").replacen("%s", &rft(i64::from(get2(data, D_USE))), 1));
            let loss = get2(data, D_LOSS) as f32 / 10000.0;
            if loss > 0.0 {
                lines.push(lang(host, "enderio.gui.generic.loss", "Leakage: %s").replacen("%s", &format!("{loss:.2} µI/t"), 1));
            }
            lines.push(format!("{} / {} µI", commas(i64::from(get2(data, D_ENERGY))), commas(i64::from(get2(data, D_MAX)))));
        }
        return;
    }
    let tank_tip = |title: String, t: &Tank, lines: &mut Vec<String>| {
        lines.push(title);
        lines.push(mb_line(host, t));
    };
    let progress_rect: Option<[f32; 4]> = match m.kind {
        Kind::Vat => Some([81.0, 63.0, 14.0, 14.0]),
        Kind::Soul => Some([80.0, 34.0, 24.0, 16.0]),
        Kind::Slice => Some([103.0, 49.0, 24.0, 16.0]),
        Kind::Painter => Some([88.0, 34.0, 24.0, 16.0]),
        _ => None,
    };
    if let (Some(r), Some(p)) = (progress_rect, progress(data))
        && inside(r, at)
    {
        lines.push(lang(host, "enderio.gui.generic.progress", "Progress %s%%").replacen("%s", &((p * 100.0) as i32).to_string(), 1).replace("%%", "%"));
        return;
    }
    match m.kind {
        Kind::Combustion => {
            let named = |key: &str, english: &str, t: &Tank| {
                let base = lang(host, key, english);
                t.fluid.as_deref().map_or(base.clone(), |f| format!("{base}: {}", host.fluid_name(f)))
            };
            if inside([48.0, 21.0, 15.0, 47.0], at) {
                tank_tip(named("enderio.gui.combustion_generator.fuel", "Fuel", &t1), &t1, lines);
            } else if inside([114.0, 21.0, 15.0, 47.0], at) {
                tank_tip(named("enderio.gui.combustion_generator.coolant", "Coolant", &t0), &t0, lines);
            }
        }
        Kind::Zombie => {
            if inside([80.0, 21.0, 15.0, 47.0], at) {
                tank_tip(lang(host, "enderio.gui.zombie_generator.nutrient_tank", "Nutrient Tank"), &t0, lines);
                if t0.amount < 1400 {
                    lines.push(lang(host, "enderio.gui.zombie_generator.minreq", "%s mB Required for activation").replacen("%s", "1,400", 1));
                }
            }
        }
        Kind::Vat => {
            if inside([30.0, 12.0, 15.0, 47.0], at) {
                tank_tip(lang(host, "enderio.gui.vat.input_tank", "Input Tank"), &t0, lines);
            } else if inside([132.0, 12.0, 15.0, 47.0], at) {
                tank_tip(lang(host, "enderio.gui.vat.output_tank", "Output Tank"), &t1, lines);
            } else if inside(DUMP1, at) {
                lines.push(lang(host, "enderio.gui.vat.dump", "Dump Input Tank Into Output Tank"));
            } else if inside(DUMP2, at) {
                lines.push(lang(host, "enderio.gui.vat.void", "Void Output Tank"));
            }
        }
        Kind::Soul => {
            if inside(XP_BUTTON, at) && soul_needs(data).is_some_and(|(_, s)| s) {
                lines.push(lang(host, "enderio.gui.soul_binder.use_xp", "Use Player XP"));
            }
        }
        Kind::Tank => {
            if inside([80.0, 21.0, 16.0, 47.0], at) {
                tank_tip(lang(host, "enderio.gui.tank.tank", "Tank"), &t0, lines);
            } else if data[D_X + 1] != 0 && inside(VOID_BUTTON, at) {
                let i = data[D_X].clamp(0, 2) as usize;
                let key = ["always", "never_container", "never"][i];
                let english = ["Always", "Never containers", "Never"][i];
                lines.push(lang(host, "enderio.gui.tank.void.mode", "Void Mode"));
                lines.push(lang(host, &format!("enderio.gui.tank.void.mode.{key}"), english));
                let desc = lang(host, &format!("enderio.gui.tank.void.mode.{key}.desc"), "");
                if !desc.is_empty() {
                    lines.push(desc);
                }
            } else if data[D_X + 1] != 0 && inside([14.0, 35.0, 18.0, 18.0], at) {
                lines.push(lang(host, "enderio.gui.tank.void.slot", "Void Slot"));
            }
        }
        _ => {}
    }
}

/// A click on a phase-2 screen's own button: the button sent to the server, which checks it (menu_button).
pub(crate) fn click(_host: &dyn ClientHost, m: &Mach, data: &[i32], at: [f32; 2], right: bool, _shift: bool) -> Option<i32> {
    if crate::power::ours(m) {
        return crate::power::click(_host, m, data, at, right);
    }
    if crate::mobs::ours(m) {
        return crate::mobs::click(_host, m, data, at, right);
    }
    if crate::automation::ours(m) {
        return crate::automation::click(_host, m, data, at, right);
    }
    if crate::invpanel::ours(m) {
        return crate::invpanel::sensor::click(at, right);
    }
    if crate::niard::ours(m) {
        return crate::niard::click(_host, data, at, right);
    }
    match m.kind {
        Kind::Vat if inside(DUMP1, at) && !right => Some(B_DUMP_INPUT),
        Kind::Vat if inside(DUMP2, at) && !right => Some(B_VOID_OUTPUT),
        Kind::Soul if inside(XP_BUTTON, at) && !right && soul_needs(data).is_some_and(|(_, s)| s) => Some(B_USE_XP),
        Kind::Tank if inside(VOID_BUTTON, at) && data[D_X + 1] != 0 => {
            let cur = data[D_X].clamp(0, 2);
            Some(B_VOID_MODE + if right { (cur + 2) % 3 } else { (cur + 1) % 3 })
        }
        _ => None,
    }
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn painter_energy_defaults() {
        // RecipeConfig.energyPerTask 2000 times the template's factor.
        assert_eq!(painter_energy("minecraft:oak_fence", "enderio:painted_fence"), 2000.0);
        assert_eq!(painter_energy("minecraft:cobblestone", "enderio:painted_cobblestone"), 6000.0);
        assert_eq!(painter_energy("enderio:reinforced_obsidian", "enderio:painted_reinforced_obsidian"), 20000.0);
        assert_eq!(painter_energy("minecraft:crafting_table", "enderio:painted_crafting_table"), 100_000.0);
    }

    #[test]
    fn enchanter_defaults() {
        // lapisCostFactor 3.0: level 2 needs 6; a one-level enchantment 15.
        assert_eq!(lapis_for_level(2, 5), 6);
        assert_eq!(lapis_for_level(1, 1), 15);
        // The Ender IO enchantments' own cost data follow EnchantmentConfig's defaults.
        assert_eq!(ench_data("enderio:repellent"), Some((15, 5, 4)));
        assert_eq!(ench_data("enderio:soulbound"), Some((16, 0, 1)));
        assert_eq!(ench_data("enderio:witherarrow"), Some((20, 0, 1)));
        assert_eq!(ench_data("enderio:witherweapon"), Some((20, 0, 1)));
    }
}
