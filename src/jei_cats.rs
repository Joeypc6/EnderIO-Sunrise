//! Ender IO's machine recipe cards for Sunrise's built-in JEI.

mod card;
use self::card::{AnimStart, RecipeDef, SlotRole, tr_arg};
use jei::api::*;
use mod_api::*;
use std::sync::Arc;

const CATEGORIES: &[(&str, &str, &str, [i32; 2])] = &[
    ("enderio:stirling_generator", "tile.block_stirling_generator.name", "enderio:stirling_generator", [133, 70]),
    ("enderio:lava_generator", "tile.block_lava_generator.name", "enderio:lava_heat_exchanger", [160, 70]),
    ("enderio:solar_panel", "tile.block_solar_panel.name", "enderio:solar_panel", [160, 95]),
    ("enderio:painter", "tile.block_painter.name", "enderio:painting_machine", [120, 50]),
    ("enderio:wired_charger", "tile.block_wired_charger.name", "enderio:wired_charger", [146, 49]),
    ("enderio:weather_obelisk", "tile.block_weather_obelisk.name", "enderio:weather_obelisk", [150, 73]),
    ("enderio:infinity", "item.enderio.grains_of_infinity", "enderio:grains_of_infinity", [128, 50]),
    ("enderio:sag_milling", "tile.block_sag_mill.name", "enderio:sag_mill", [109, 78]),
    ("enderio:slicing", "tile.block_slice_and_splice.name", "enderio:slice_and_splice", [125, 70]),
    ("enderio:soul_binding", "tile.block_soul_binder.name", "enderio:soul_binder", [120, 50]),
    ("enderio:fermenting", "tile.block_vat.name", "enderio:vat", [130, 70]),
    ("enderio:enchanting", "tile.block_enchanter.name", "enderio:enchanter", [146, 48]),
    ("enderio:tanking", "tile.block_tank.name", "enderio:fluid_tank", [146, 49]),
    ("enderio:combustion", "tile.block_combustion_generator.name", "enderio:combustion_generator", [133, 70]),
    ("enderio:zombie_generator", "tile.block_zombie_generator.name", "enderio:zombie_generator", [120, 70]),
    ("enderio:ender_generator", "tile.block_ender_generator.name", "enderio:ender_generator", [120, 70]),
    ("enderio:grinding_ball", "SAG Mill Grinding Ball", "enderio:sag_mill", [146, 40]),
    ("enderio:alloy_smelting", "tile.block_alloy_smelter.name", "enderio:alloy_smelter", [82, 78]),
];

const TRANSFERS: [(&[&str], &str); 14] = [
    (&["enderio:simple_alloy_smelter", "enderio:alloy_smelter", "enderio:enhanced_alloy_smelter"], "enderio:alloy_smelting"),
    (&["enderio:simple_powered_furnace", "enderio:alloy_smelter", "enderio:enhanced_alloy_smelter"], "minecraft:smelting"),
    (&["enderio:simple_sag_mill", "enderio:sag_mill", "enderio:enhanced_sag_mill"], "enderio:sag_milling"),
    (&["enderio:slice_and_splice"], "enderio:slicing"),
    (&["enderio:soul_binder"], "enderio:soul_binding"),
    (&["enderio:vat", "enderio:enhanced_vat"], "enderio:fermenting"),
    (&["enderio:enchanter"], "enderio:enchanting"),
    // CrafterRecipeTransferHandler: the recipe into the crafters' ghost grid.
    (&["enderio:crafter", "enderio:simple_crafter"], "minecraft:crafting"),
    // InventoryPanelRecipeTransferHandler, StirlingRecipeCategory (normal and simple), PainterRecipeCategory,
    // WiredChargerRecipeCategory (all three chargers), TankRecipeCategory (both tanks), WeatherObeliskRecipeCategory.
    (&["enderio:inventory_panel"], "minecraft:crafting"),
    (&["enderio:stirling_generator", "enderio:simple_stirling_generator"], "enderio:stirling_generator"),
    (&["enderio:painting_machine"], "enderio:painter"),
    (&["enderio:simple_wired_charger", "enderio:wired_charger", "enderio:enhanced_wired_charger"], "enderio:wired_charger"),
    (&["enderio:fluid_tank", "enderio:pressurized_fluid_tank"], "enderio:tanking"),
    (&["enderio:weather_obelisk"], "enderio:weather_obelisk"),
];

pub(crate) struct Plugin {
    catalysts: Vec<(RecipeTypeId, ItemStack)>,
}

impl Plugin {
    pub(crate) fn new(host: &dyn Host) -> Self {
        let mut catalysts = Vec::new();
        for &(id, _, icon, _) in CATEGORIES {
            if enabled(id) {
                for item in std::iter::once(icon).chain(extra_catalysts(id).iter().copied()) {
                    if let Some(stack) = card::stack(host, item, 1) {
                        catalysts.push((RecipeTypeId(id.into()), stack));
                    }
                }
            }
        }
        for (category, items) in [
            ("minecraft:crafting", &["enderio:crafter", "enderio:simple_crafter"][..]),
            ("minecraft:smelting", &["enderio:simple_powered_furnace", "enderio:alloy_smelter", "enderio:enhanced_alloy_smelter"][..]),
        ] {
            for item in items {
                if let Some(stack) = card::stack(host, item, 1) {
                    catalysts.push((RecipeTypeId(category.into()), stack));
                }
            }
        }
        Self { catalysts }
    }
}

impl JeiPlugin for Plugin {
    fn plugin_uid(&self) -> String {
        "enderio:jei_plugin".into()
    }

    fn register_categories(&self, registration: &mut CategoryRegistration) {
        for &(id, title, _, size) in CATEGORIES {
            if enabled(id) {
                registration.add_category(Arc::new(card::Category { id, title, size }));
            }
        }
    }

    fn register_recipes(&self, host: &dyn ClientHost, registration: &mut RecipeRegistration) {
        for (category, recipe) in recipes(host) {
            if enabled(&category) {
                registration.add_recipe_with_id(RecipeTypeId(category), recipe.id.clone(), recipe.prepare(host));
            }
        }
    }

    fn register_recipe_catalysts(&self, registration: &mut CatalystRegistration) {
        for (category, stack) in &self.catalysts {
            registration.add_item_catalyst(category.clone(), stack.clone());
        }
    }

    fn register_recipe_transfer_handlers(&self, registration: &mut TransferRegistration) {
        for (menus, category) in TRANSFERS {
            for menu in menus {
                registration.add_transfer_handler(Arc::new(Transfer { menu, category }));
            }
        }
    }

    fn register_gui_handlers(&self, registration: &mut GuiHandlerRegistration) {
        registration.add_gui_container_handler(crate::invpanel::PANEL, Arc::new(InventoryPanel));
    }
}

struct InventoryPanel;
impl GuiContainerHandler for InventoryPanel {
    fn extra_areas(&self, screen: &ScreenView<'_>) -> Vec<Rect2i> {
        crate::invpanel::client::extra_areas(screen).into_iter().map(Rect2i::from_f32).collect()
    }
}

struct Transfer {
    menu: &'static str,
    category: &'static str,
}
impl RecipeTransferHandler for Transfer {
    fn menu_type(&self) -> Option<&str> {
        Some(self.menu)
    }

    fn recipe_type(&self) -> RecipeTypeId {
        RecipeTypeId(self.category.into())
    }

    fn check_transfer(&self, _host: &mut dyn ClientHost, recipe: &RegisteredRecipe, _slots: &[RecipeSlot]) -> Result<(), RecipeTransferError> {
        // Ender IO's menu_transfer validates ingredients and capacity on the server.
        recipe.id.as_ref().map(|_| ()).ok_or(RecipeTransferError::Internal)
    }

    fn transfer(&self, host: &mut dyn ClientHost, recipe: &RegisteredRecipe, _slots: &[RecipeSlot], max: bool) -> Result<(), RecipeTransferError> {
        let id = recipe.id.as_deref().ok_or(RecipeTransferError::Internal)?;
        host.transfer_recipe_id(id, max);
        Ok(())
    }
}

/// The upgrades a Dark Steel item can take as far as its kind says (DescriptionRecipeCategory's static rules: its
/// slot and kind; a rule the item's own state decides, a level below or the energy upgrade, answers with a reason,
/// not a silent no, so it still counts).
#[allow(dead_code)]
fn fitting(item: &crate::darksteel::DsItem) -> Vec<&'static crate::darksteel::Upgrade> {
    use crate::darksteel::{Check, rules, upgrades};
    let blank = mod_api::Compound::new();
    upgrades().iter().filter(|u| rules(u, &blank, item).iter().all(|c| *c != Check::Silent)).collect()
}

// DescriptionRecipeCategory.register (a page per Dark Steel item listing its upgrades) waits for an info-page call
// in Sunrise's built-in JEI; `fitting` keeps the rules and their test.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::darksteel::{item, upgrade_by_item};

    fn takes(item_id: &str, upgrade: &str) -> bool {
        let want = upgrade_by_item(upgrade).unwrap();
        fitting(item(item_id).unwrap()).iter().any(|u| std::ptr::eq(*u, want))
    }

    #[test]
    fn pages_list_the_upgrades_a_kind_takes() {
        assert!(takes("enderio:dark_steel_helmet", "enderio:dark_steel_upgrade_night_vision"));
        assert!(!takes("enderio:dark_steel_helmet", "enderio:dark_steel_upgrade_spoon"));
        assert!(takes("enderio:dark_steel_pickaxe", "enderio:dark_steel_upgrade_spoon"));
        assert!(takes("enderio:dark_steel_boots", "enderio:dark_steel_upgrade_jump_3"));
        assert!(!takes("enderio:dark_steel_shield", "enderio:dark_steel_upgrade_anvil_1"));
    }
}

/// PersonalConfig.enable<name>JEI (machines): a category left out when its switch is off. The ones with no switch in
/// Java (the SAG mill, the infinity recipe) are always on.
fn enabled(category: &str) -> bool {
    use crate::config::{bool, k};
    match category {
        "enderio:slicing" => bool(k::PERSONAL_ENABLE_SLICE_AND_SPLICE_JEI),
        "enderio:soul_binding" => bool(k::PERSONAL_ENABLE_SOUL_BINDER_JEI),
        "enderio:fermenting" => bool(k::PERSONAL_ENABLE_VAT_JEI),
        "enderio:enchanting" => bool(k::PERSONAL_ENABLE_ENCHANTER_JEI),
        "enderio:combustion" => bool(k::PERSONAL_ENABLE_COMBUSTION_GEN_JEI),
        "enderio:zombie_generator" => bool(k::PERSONAL_ENABLE_ZOMBIE_GEN_JEI),
        "enderio:ender_generator" => bool(k::PERSONAL_ENABLE_ENDER_GEN_JEI),
        "enderio:grinding_ball" => bool(k::PERSONAL_ENABLE_GRINDING_BALLS_JEI),
        "enderio:stirling_generator" => bool(k::PERSONAL_ENABLE_STIRLING_GEN_JEI),
        "enderio:lava_generator" => bool(k::PERSONAL_ENABLE_LAVA_GENERATOR_JEI),
        "enderio:solar_panel" => bool(k::PERSONAL_ENABLE_SOLAR_JEI),
        "enderio:painter" => bool(k::PERSONAL_ENABLE_PAINTER_JEI),
        "enderio:wired_charger" => bool(k::PERSONAL_ENABLE_WIRED_CHARGER_JEI),
        "enderio:weather_obelisk" => bool(k::PERSONAL_ENABLE_WEATHER_OBELISK_JEI),
        "enderio:infinity" => {
            // InfinityRecipeCategory.registerExtras: on fire or on fire water.
            bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_FIRE_ENABLED) || bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_FIRE_WATER_ENABLED)
        }
        _ => true,
    }
}

fn extra_catalysts(id: &str) -> &'static [&'static str] {
    match id {
        "enderio:alloy_smelting" => &["enderio:simple_alloy_smelter", "enderio:enhanced_alloy_smelter"],
        "enderio:fermenting" => &["enderio:enhanced_vat"],
        "enderio:tanking" => &["enderio:pressurized_fluid_tank"],
        "enderio:combustion" => &["enderio:enhanced_combustion_generator"],
        "enderio:zombie_generator" => &["enderio:franken_zombie_generator"],
        "enderio:grinding_ball" => &["enderio:enhanced_sag_mill"],
        "enderio:sag_milling" => &["enderio:simple_sag_mill", "enderio:enhanced_sag_mill"],
        // MachinesPlugin's catalysts: the simple generator; the panels but the base one; the antenna.
        "enderio:stirling_generator" => &["enderio:simple_stirling_generator"],
        "enderio:solar_panel" => &["enderio:simple_solar_panel", "enderio:advanced_solar_panel", "enderio:vibrant_solar_panel"],
        "enderio:wired_charger" => &["enderio:wireless_charger_antenna"],
        // InfinityRecipeCategory.registerExtras: the blocks it is made on, the fire and the fire water.
        "enderio:infinity" => &["minecraft:bedrock", "minecraft:flint_and_steel", "enderio:fire_water_bucket"],
        _ => &[],
    }
}

/// An ingredient's items (an id, `#tag`, a list, or NeoForge's sized `{ingredient, count}`), each with `count`.
fn items(host: &dyn Host, v: &serde_json::Value, count: u32) -> Vec<(String, u32)> {
    let inner = v.get("ingredient").unwrap_or(v);
    let n = v.get("count").and_then(|c| c.as_u64()).map_or(count, |c| c as u32).max(1);
    match host.recipe_ingredient(&inner.to_string()) {
        Ok(Some(ing)) => ing.order.iter().map(|id| (id.clone(), n)).collect(),
        _ => Vec::new(),
    }
}

fn result(v: &serde_json::Value) -> Vec<(String, u32)> {
    v.get("id").and_then(|i| i.as_str()).map(|id| vec![(id.to_owned(), v.get("count").and_then(|c| c.as_u64()).unwrap_or(1) as u32)]).unwrap_or_default()
}

fn refs(v: &[(String, u32)]) -> Vec<(&str, u32)> {
    v.iter().map(|(i, n)| (i.as_str(), *n)).collect()
}

/// Fluid.getTemperature in kelvin (machines2.rs `temperature`, which is private): Forge's 300, lava 1300, Ender IO's own.
fn temperature(f: &str) -> f64 {
    match f {
        "minecraft:lava" => 1300.0,
        "enderio:fire_water" => 2000.0,
        "enderio:ender_distillation" => 175.0,
        "enderio:vapor_of_levity" => 5.0,
        _ => 300.0,
    }
}

fn energy(e: i64) -> String {
    format!("{} µI", crate::machine::commas(e))
}

fn recipes(host: &dyn Host) -> Vec<(String, RecipeDef)> {
    let mut out = Vec::new();
    let gui = |name: &str| format!("enderio:gui/40/{name}");
    // The old JEI loaded this category from assets/enderio/jei/categories/alloy_smelting.json.
    for r in host.recipes_of_type("enderio:alloy_smelting").iter() {
        let mut card = RecipeDef::new(&r.id)
            .background(&gui("alloy_smelter_auto"), [45.0, 3.0, 82.0, 78.0]);
        for (input, [x, y]) in r.json["inputs"].as_array().into_iter().flatten()
            .zip([[9.0, 14.0], [34.0, 4.0], [58.0, 14.0]])
        {
            card = card.input(x, y, &refs(&items(host, input, 1)));
        }
        card = card.output(34.0, 54.0, &refs(&result(&r.json["output"])));
        if let Some(cost) = r.json["energy"].as_i64() {
            card = card.text(0.0, 70.0, &energy(cost));
        }
        out.push(("enderio:alloy_smelting".into(), card));
    }
    // SliceAndSpliceRecipeCategory: (34, 10) 125 x 70; the axe and shears at (53, 15) / (71, 15), the grid from
    // (43, 39), the output at (133, 48).
    for r in host.recipes_of_type("enderio:slicing").iter() {
        let j = &r.json;
        let mut d = RecipeDef::new(&r.id).background(&gui("slice_and_splice"), [34.0, 10.0, 125.0, 70.0]);
        d = d.other(20.0, 6.0, &[("minecraft:iron_axe", 1), ("minecraft:golden_axe", 1), ("minecraft:diamond_axe", 1)]);
        d = d.other(38.0, 6.0, &[("minecraft:shears", 1)]);
        for (i, v) in j.get("inputs").and_then(|a| a.as_array()).into_iter().flatten().enumerate().take(6) {
            if v.is_null() {
                continue;
            }
            let it = items(host, v, 1);
            d = d.input(10.0 + (i % 3) as f32 * 18.0, 30.0 + (i / 3) as f32 * 18.0, &refs(&it));
        }
        d = d.output(100.0, 39.0, &refs(&result(&j["output"])));
        d = d.text(73.0, 61.0, &energy(j["energy"].as_i64().unwrap_or(0)));
        out.push(("enderio:slicing".to_owned(), d));
    }
    // SoulBinderRecipeCategory: soul_fuser (34, 28) 120 x 50; the vial (37, 33), the item (58, 33), the empty vial
    // (111, 33) and the result (133, 33).
    for r in host.recipes_of_type("enderio:soul_binding").iter() {
        let j = &r.json;
        let mut d = RecipeDef::new(&r.id).background(&gui("soul_fuser"), [34.0, 28.0, 120.0, 50.0]);
        d = d.input(4.0, 6.0, &[("enderio:filled_soul_vial", 1)]);
        d = d.input(25.0, 6.0, &refs(&items(host, &j["input"], 1)));
        d = d.output(78.0, 6.0, &[("enderio:soul_vial", 1)]);
        d = d.output(100.0, 6.0, &refs(&result(&j["output"])));
        let souls: Vec<String> = j["souls"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(str::to_owned).collect();
        let who = if souls.is_empty() { j["souls_mode"].as_str().unwrap_or("").to_owned() } else { souls.join(", ") };
        d = d.hover([4.0, 6.0, 16.0, 16.0], &[&who]);
        // The XP the binder spends (getExperienceForLevel) over the result; `enderio.jei.soulbinder.xp` is "XP:".
        let levels = j["levels"].as_i64().unwrap_or(0);
        d = d.hover([100.0, 6.0, 16.0, 16.0], &[&format!("§7XP: {} ({levels} levels)", crate::machines2::exp_for_level(levels as i32))]);
        d = d.text(5.0, 30.0, &energy(j["energy"].as_i64().unwrap_or(0)));
        d = d.text(5.0, 40.0, &format!("{} levels", j["levels"].as_i64().unwrap_or(0)));
        out.push(("enderio:soul_binding".to_owned(), d));
    }
    // VatRecipeCategory: vat (24, 9) 130 x 70; the items at (31, 2) and (80, 2), the tanks (6, 3) and (108, 3),
    // 15 x 47, 8000 mB.
    for r in host.recipes_of_type("enderio:fermenting").iter() {
        let j = &r.json;
        let groups: Vec<&serde_json::Value> = j["input_groups"].as_array().into_iter().flatten().collect();
        let fin = j["input_fluid"]["fluid"].as_str().unwrap_or("minecraft:water");
        let fmul = j["input_fluid"]["multiplier"].as_f64().unwrap_or(1.0);
        let fout = j["output_fluid"].as_str().unwrap_or("");
        let mut d = RecipeDef::new(&r.id).background(&gui("vat"), [24.0, 9.0, 130.0, 70.0]);
        for (g, x) in groups.iter().zip([32.0f32, 81.0]) {
            let it: Vec<(String, u32)> = g.as_array().into_iter().flatten().flat_map(|e| items(host, e, 1)).collect();
            d = d.input(x, 3.0, &refs(&it));
        }
        // One bucket in makes the multipliers' worth out (the first of each group shown).
        let m0 = groups.first().and_then(|g| g[0]["multiplier"].as_f64()).unwrap_or(1.0);
        let m1 = groups.get(1).and_then(|g| g[0]["multiplier"].as_f64()).unwrap_or(1.0);
        let out_mb = (1000.0 * m0 * m1 * fmul).round() as u32;
        d = d.fluid([6.0, 3.0, 15.0, 47.0], SlotRole::Input, fin, 1000, 8000);
        d = d.fluid([108.0, 3.0, 15.0, 47.0], SlotRole::Output, fout, out_mb, 8000);
        d = d.text(76.0, 59.0, &energy(j["energy"].as_i64().unwrap_or(0)));
        out.push(("enderio:fermenting".to_owned(), d));
    }
    // EnchanterRecipeCategory: enchanter (15, 24) 146 x 48; the book (0, 10), the item (49, 10), lapis (69, 10), the
    // result (128, 10).
    for r in host.recipes_of_type("enderio:enchanting").iter() {
        let j = &r.json;
        let per = j["count"].as_u64().unwrap_or(1).max(1) as u32;
        let ench = j["enchantment"].as_str().unwrap_or("");
        let mult = j["cost_multiplier"].as_f64().unwrap_or(1.0);
        // One card per level, as Java (its own enchantments, not in this world's registry, as level I only).
        let max = crate::machines2::ench_max_level(ench).unwrap_or(1).max(1) as i32;
        let key = ench.split_once(':').map_or_else(|| ench.to_owned(), |(ns, p)| format!("enchantment.{ns}.{p}"));
        for level in 1..=max {
            let lapis = crate::machines2::lapis_for_level(level, max);
            let count = per * level as u32;
            if lapis > 64 || count > 64 {
                break;
            }
            let input = items(host, &j["input"], count);
            if input.is_empty() {
                break;
            }
            let id = format!("{}_{level}", r.id);
            let mut d = RecipeDef::new(&id).background(&gui("enchanter"), [15.0, 24.0, 146.0, 48.0]);
            d = d.input(1.0, 11.0, &[("minecraft:book", 1)]);
            d = d.input(50.0, 11.0, &refs(&input));
            d = d.input(70.0, 11.0, &[("minecraft:lapis_lazuli", lapis)]);
            d = d.output(129.0, 11.0, &[("minecraft:enchanted_book", 1)]);
            // drawInfo: the name with its level (Enchantment.getTranslatedName) above, the XP cost below.
            let lvl = tr_arg(&format!("enchantment.level.{level}"));
            d = d.text_tr(0.0, 0.0, "%s %s", &[&tr_arg(&key), &lvl]);
            d = d.hover([129.0, 11.0, 16.0, 16.0], &[key.as_str()]);
            let xp = crate::machines2::enchant_xp(ench, level, max, mult).to_string();
            d = d.text_tr(9.0, 33.0, "container.repair.cost", &[&xp]);
            out.push(("enderio:enchanting".to_owned(), d));
        }
    }
    // TankRecipeCategory: tank (15, 20) 146 x 49; the container in (44, 21) / (116, 21), out (44, 52) / (116, 52), the
    // tank (80, 21) 16 x 47, 16000 mB.
    for r in host.recipes_of_type("enderio:tanking").iter() {
        let j = &r.json;
        let fill = j["mode"].as_str() == Some("fill");
        let Some(fluid) = j["fluid"]["fluid"].as_str() else { continue };
        let raw = j["fluid"]["amount"].as_i64().unwrap_or(1000);
        // The mB a recipe moves (machines2.rs `tank_amount`; a bottle's roll shown at its average, 3 + 2 + 2).
        let amount = match j["logic"].as_str().unwrap_or("") {
            "xp" => raw * 20,
            "levels" => 20 * crate::machines2::exp_for_level(raw as i32),
            "xpbottle" => raw * 20 * 7,
            _ => raw,
        }
        .clamp(0, i64::from(u32::MAX)) as u32;
        let mut d = RecipeDef::new(&r.id).background(&gui("tank"), [15.0, 20.0, 146.0, 49.0]);
        let input = items(host, &j["input"], 1);
        let output = result(&j["output"]);
        // Filling a container: it goes in on the right (drain side is left in the GUI): left drains into the tank.
        let (xin, xout) = if fill { (101.0, 101.0) } else { (29.0, 29.0) };
        d = d.input(xin, 1.0, &refs(&input));
        if !output.is_empty() {
            d = d.output(xout, 32.0, &refs(&output));
        }
        d = d.fluid([65.0, 1.0, 16.0, 47.0], if fill { SlotRole::Input } else { SlotRole::Output }, fluid, amount, 16000);
        out.push(("enderio:tanking".to_owned(), d));
    }
    // enableTankFluidInOutJEIRecipes (on by default): every fluid's bucket emptied into the tank (left) and an empty
    // bucket filled from it (right), so R on a fluid's bucket finds the tank.
    for f in crate::machines2::FLUID_IDS {
        if !crate::config::bool(crate::config::k::PERSONAL_ENABLE_TANK_FLUID_IN_OUT_JEI) {
            break;
        }
        let Some(bucket) = crate::machines2::bucket_of(f) else { continue };
        let bg = |id: String| RecipeDef::new(&id).background(&gui("tank"), [15.0, 20.0, 146.0, 49.0]);
        let (ns, path) = f.split_once(':').unwrap_or(("minecraft", f));
        let drain = bg(format!("enderio:tank/drain_{ns}_{path}"))
            .input(29.0, 1.0, &[(bucket.as_str(), 1)])
            .output(29.0, 32.0, &[("minecraft:bucket", 1)])
            .fluid([65.0, 1.0, 16.0, 47.0], SlotRole::Output, f, 1000, 16000);
        out.push(("enderio:tanking".to_owned(), drain));
        let fill = bg(format!("enderio:tank/fill_{ns}_{path}"))
            .input(101.0, 1.0, &[("minecraft:bucket", 1)])
            .output(101.0, 32.0, &[(bucket.as_str(), 1)])
            .fluid([65.0, 1.0, 16.0, 47.0], SlotRole::Input, f, 1000, 16000);
        out.push(("enderio:tanking".to_owned(), fill));
    }
    // CombustionRecipeCategory: combustion_gen (28, 7) 133 x 70; coolant (114, 21) and fuel (48, 21), 15 x 47, the
    // rates above them. One card per fuel with each coolant.
    let fuels: Vec<(String, i64, i64)> = host
        .recipes_of_type("enderio:combustion_fuel")
        .iter()
        .filter_map(|r| Some((r.json["fluid"].as_str()?.to_owned(), r.json["power_per_tick"].as_i64().unwrap_or(0), r.json["ticks"].as_i64().unwrap_or(0))))
        .collect();
    let coolants: Vec<(String, f64)> = host.recipes_of_type("enderio:combustion_coolant").iter().filter_map(|r| Some((r.json["fluid"].as_str()?.to_owned(), r.json["degrees_per_mb"].as_f64().unwrap_or(0.0)))).collect();
    for (fuel, ppt, ticks) in &fuels {
        for (cool, degrees) in &coolants {
            // CombustionMath at the basic capacitor: the coolant's ticks per mB from the heat the fuel makes
            // (machines2.rs `combustion_math`), the fuel's ticks per mB from its burn time.
            let to_cool = f64::from(1.15e-4f32) * (*ppt as f32).round() as f64;
            let tpc = ((((373.25 - temperature(cool)) * degrees) / to_cool).round() as i32).max(1);
            let tpf = ((*ticks as f32 / 1000.0) as i32).max(1);
            let mut d = RecipeDef::new(&format!("enderio:combustion/{fuel}/{cool}")).background(&gui("combustion_gen"), [28.0, 7.0, 133.0, 70.0]);
            d = d.fluid([20.0, 14.0, 15.0, 47.0], SlotRole::Input, fuel, 1000, 1000);
            d = d.fluid([86.0, 14.0, 15.0, 47.0], SlotRole::Input, cool, 1000, 1000);
            // The flame the background has a lit copy of, at (72, 28) on the screen.
            d = d.sprite(&gui("combustion_gen"), [0.0, 223.0, 33.0, 33.0], 44.0, 21.0);
            d = d.text(9.0, 2.0, &format!("{} µI/t", crate::machine::commas(*ppt)));
            d = d.text(86.0, 64.0, &format!("{tpc} t/mB"));
            d = d.text(20.0, 64.0, &format!("{tpf} t/mB"));
            out.push(("enderio:combustion".to_owned(), d));
        }
    }
    // ZombieGeneratorRecipeCategory / EnderGeneratorRecipeCategory: one card each (the 2000 mB tank, the rate at level
    // 1, 12 / 96 ticks per mB); the Frank'n'Zombie generator is a station of the zombie one.
    let caches = crate::recipes::caches(host);
    for (cat, block, fluid, t_per_mb) in [("enderio:zombie_generator", "enderio:zombie_generator", "enderio:nutrient_distillation", 12), ("enderio:ender_generator", "enderio:ender_generator", "enderio:ender_distillation", 96)] {
        let rate = crate::machine::mach(block).map_or(0, |m| caches.int(&m.use_key(), &crate::recipes::Cap::basic()));
        let mut d = RecipeDef::new(cat).background(&gui("zombie_generator"), [28.0, 7.0, 120.0, 70.0]);
        d = d.fluid([52.0, 14.0, 16.0, 47.0], SlotRole::Input, fluid, 2000, 2000);
        d = d.text(9.0, 4.0, &format!("{} µI/t", crate::machine::commas(i64::from(rate))));
        d = d.text(52.0, 64.0, &format!("{t_per_mb} t/mB"));
        out.push((cat.to_owned(), d));
    }
    // SagMillRecipeCategory: crusher (44, 3) 109 x 78; the input (36, 9), the four outputs along y 56, the grinding
    // ball (78, 20). Outputs may be tags (`{"tag"}`), so they are resolved here rather than in a JSON category.
    let balls: Vec<String> = host.recipes_of_type("enderio:grinding_ball").iter().filter_map(|r| r.json["item"].as_str().map(str::to_owned)).collect();
    for r in host.recipes_of_type("enderio:sag_milling").iter() {
        let j = &r.json;
        let mut d = RecipeDef::new(&r.id).background(&gui("crusher"), [44.0, 3.0, 109.0, 78.0]);
        d = d.input(36.0, 9.0, &refs(&items(host, &j["input"], 1)));
        let mut i = 0;
        for o in j["outputs"].as_array().into_iter().flatten() {
            let n = o["count"].as_u64().unwrap_or(1) as u32;
            let key = match o["tag"].as_str() {
                Some(t) => serde_json::Value::String(format!("#{t}")),
                None => serde_json::Value::String(o["item"].as_str().or(o["id"].as_str()).unwrap_or("").to_owned()),
            };
            let it = items(host, &key, n);
            if it.is_empty() || i >= 4 {
                continue;
            }
            d = d.output(5.0 + 21.0 * i as f32, 56.0, &refs(&it)).chance(o["chance"].as_f64().unwrap_or(1.0) as f32);
            i += 1;
        }
        if j["bonus"].as_str() != Some("none") && !balls.is_empty() {
            let b: Vec<(&str, u32)> = balls.iter().map(|b| (b.as_str(), 1)).collect();
            d = d.other(78.0, 20.0, &b);
        }
        d = d.text(58.0, 42.0, &energy(j["energy"].as_i64().unwrap_or(0)));
        out.push(("enderio:sag_milling".to_owned(), d));
    }
    // SagMillGrindingBallCategory: jei.grinding_ball.png 146 x 40; the ball at (16, 11), its three rates at x 48.
    for r in host.recipes_of_type("enderio:grinding_ball").iter() {
        let j = &r.json;
        let Some(item) = j["item"].as_str() else { continue };
        let pct = |k: &str| format!("{}%", (j[k].as_f64().unwrap_or(1.0) * 100.0).round() as i64);
        let mut d = RecipeDef::new(&r.id).background("enderio:gui/jei.grinding_ball", [0.0, 0.0, 146.0, 40.0]);
        d = d.other(17.0, 12.0, &[(item, 1)]);
        d = d.text(48.0, 4.0, &format!("Main Output {}", pct("grinding")));
        d = d.text(48.0, 16.0, &format!("Bonus Output {}", pct("chance")));
        d = d.text(48.0, 28.0, &format!("Power Use {}", pct("power")));
        d = d.hover([48.0, 4.0, 90.0, 9.0], &["enderio.jei.grinding_ball.main.line1"]);
        d = d.hover([48.0, 16.0, 90.0, 9.0], &["enderio.jei.grinding_ball.bonus.line1", "enderio.jei.grinding_ball.bonus.line2"]);
        d = d.hover([48.0, 28.0, 90.0, 9.0], &["enderio.jei.grinding_ball.power.line1"]);
        out.push(("enderio:grinding_ball".to_owned(), d));
    }
    out.extend(more_recipes(host));
    out.retain(|(category, _)| enabled(category));
    out
}

// ---- Stirling generator, lava generator, solar panel, painter, wired charger, weather obelisk, infinity powder
//
// The cards of MachinesPlugin's other categories (StirlingRecipeCategory, LavaGeneratorRecipeCategory,
// SolarPanelRecipeCategory, PainterRecipeCategory, WiredChargerRecipeCategory, WeatherObeliskRecipeCategory) and of
// InfinityRecipeCategory, at Java's positions. Java shows energy as an `EnergyIngredient` (RF as an ingredient with
// its own renderer and amount tooltip) and its machines and fire as a `BlockSceneRenderer`.
// TODO(JEI-Sunrise): custom ingredient types (an energy ingredient). The energy is a line of text here, in the slot's place.
// TODO(JEI-Sunrise): a block scene in a card (the generators' and the infinity powder's blocks are icons here).
// TODO(JEI-Sunrise): components on a recipe slot's stack (the painter's result is the painted block's item without its
// paint, as a painted block's paint is item data).

fn more_recipes(host: &dyn Host) -> Vec<(String, RecipeDef)> {
    let mut out = Vec::new();
    let gui = |name: &str| format!("enderio:gui/40/{name}");
    let caches = crate::recipes::caches(host);
    let basic = crate::recipes::Cap::basic();
    let ender = basic.increased(2.0);
    let white = 0xFFFF_FFFF;

    // StirlingRecipeCategory: stirling_generator (28, 7) 133 x 70; the fuel (51, 26), the flame (53, 46), the rates
    // above (9, 14) and (73, 14) and the totals below (2, 60) and (70, 60). One card per burn time, longest first.
    let normal = crate::machine::mach("enderio:stirling_generator");
    let simple = crate::machine::mach("enderio:simple_stirling_generator");
    if let (Some(normal), Some(simple)) = (normal, simple) {
        let mut by_time: std::collections::BTreeMap<i32, Vec<String>> = std::collections::BTreeMap::new();
        for key in host.item_keys() {
            let burn = host.item_burn_time(key).unwrap_or(0);
            if burn > 0
                && let Some(id) = key.id(host)
            {
                by_time.entry(burn).or_default().push(id.to_owned());
            }
        }
        // getBurnTime(item, key, capacitor): the burn time over the generation's step up, times the efficiency, a fifth
        // for a container fuel, over a fifteenth of the base generation.
        let burn_at = |m: &crate::machine::Mach, cap: &crate::recipes::Cap, vanilla: i32, container: bool| -> (i32, i32) {
            let key = m.use_key();
            let default = caches.default_float(&key);
            let rate = caches.int(&key, cap);
            if default <= 0.0 || rate <= 0 {
                return (rate, 0);
            }
            let mut base = vanilla as f32 / (rate as f32 / default) * crate::machine::burn_efficiency(&caches, cap);
            if container {
                base /= 5.0;
            }
            (rate, (base / (default / 15.0)).round() as i32)
        };
        for (burn, ids) in by_time.iter().rev() {
            // Fuels with a container item (buckets) are not for the simple generator.
            let simple_fuel = ids.iter().any(|i| !i.ends_with("_bucket"));
            let first_container = ids.first().is_some_and(|i| i.ends_with("_bucket"));
            let min_machine = if simple_fuel { simple } else { normal };
            let (min_rate, min_ticks) = burn_at(min_machine, &basic, *burn, first_container);
            let (max_rate, max_ticks) = burn_at(normal, &ender, *burn, first_container);
            let list: Vec<(&str, u32)> = ids.iter().map(|i| (i.as_str(), 1)).collect();
            let mut d = RecipeDef::new(&format!("enderio:stirling/{burn}")).background(&gui("stirling_generator"), [28.0, 7.0, 133.0, 70.0]);
            d = d.input(51.0, 26.0, &list);
            d = d.animated_dir(&gui("stirling_generator"), [176.0, 0.0, 13.0, 13.0], 53.0, 46.0, 200, AnimStart::Bottom);
            d = d.text_tr(26.0, 3.0, "enderio.gui.stirling_generator.output", &[""]);
            d = d.text(9.0, 14.0, &format!("{} µI/t", crate::machine::commas(i64::from(min_rate))));
            d = d.text(73.0, 14.0, &format!("{} µI/t", crate::machine::commas(i64::from(max_rate))));
            d = d.text_centered(61.0, 15.0, "-", white);
            d = d.text(2.0, 60.0, &format!("{} µI", crate::machine::commas(i64::from(min_rate) * i64::from(min_ticks))));
            d = d.text(70.0, 60.0, &format!("{} µI", crate::machine::commas(i64::from(max_rate) * i64::from(max_ticks))));
            d = d.text_centered(61.0, 61.0, "-", white);
            d = d.hover([9.0, 14.0, 40.0, 10.0], &["enderio.jei.stirling_generator.range.line1", "enderio.jei.stirling_generator.range.line2"]);
            d = d.hover([73.0, 14.0, 40.0, 10.0], &["enderio.jei.stirling_generator.range.line1", "enderio.jei.stirling_generator.range.line2"]);
            if !simple_fuel {
                // The simple generator's front crossed out: this fuel does not go in it.
                d = d.icon("enderio:simple_stirling_generator", 101.0, 33.0);
                d = d.hover([93.0, 25.0, 32.0, 32.0], &["enderio.jei.stirling_generator.notSimple.line1", "enderio.jei.stirling_generator.notSimple.line2"]);
            }
            out.push(("enderio:stirling_generator".to_owned(), d));
        }
    }

    // LavaGeneratorRecipeCategory: 160 x 70 and no texture; the lava (10, 22), the rates (30, 50) and (90, 50), the
    // burn time (0, 40), the cooling words down the right edge and "decreases with heat buildup" under the scene.
    if let Some(m) = crate::machine::mach("enderio:lava_heat_exchanger") {
        let mut d = RecipeDef::new("enderio:lava_generator");
        d = d.fluid([10.0, 22.0, 16.0, 16.0], SlotRole::Input, "minecraft:lava", 1000, 1000);
        d = d.icon("enderio:lava_heat_exchanger", 70.0, 14.0);
        d = d.icon("minecraft:water_bucket", 100.0, 14.0);
        d = d.text(30.0, 50.0, &format!("{} µI/t", crate::machine::commas(i64::from(caches.int(&m.use_key(), &basic)))));
        d = d.text(90.0, 50.0, &format!("{} µI/t", crate::machine::commas(i64::from(caches.int(&m.use_key(), &ender)))));
        d = d.text_centered(80.0, 50.0, "-", white);
        let fluid_use = caches.int(&m.key("fluid_use"), &basic).max(1);
        // LavaGenConfig.useVanillaBurnTime: a lava bucket's 20,000 ticks (the other value is the furnace's, the same here).
        let burn = 20000;
        d = d.text(0.0, 40.0, &format!("{} t/mB", burn / 1000 / fluid_use));
        d = d.text_tr(120.0, 0.0, "enderio.jei.lavagen.cooling", &[]);
        d = d.text_tr(40.0, 60.0, "enderio.jei.lavagen.heat", &[]);
        out.push(("enderio:lava_generator".to_owned(), d));
    }

    // SolarPanelRecipeCategory: 160 x 95; the four panels along y 45 from x 12, their rates under them at y 80, the
    // sun at (61, 0) and "Generating up to" at y 68.
    let mut d = RecipeDef::new("enderio:solar_panel");
    for (i, panel) in ["enderio:simple_solar_panel", "enderio:solar_panel", "enderio:advanced_solar_panel", "enderio:vibrant_solar_panel"].iter().enumerate() {
        d = d.input(12.0 + 40.0 * i as f32, 45.0, &[(*panel, 1)]);
        d = d.text(40.0 * i as f32, 80.0, &format!("{} µI/t", crate::machine::commas(i64::from(crate::config::solar_gen(i)))));
    }
    d = d.sprite("enderio:gui/weather_sun", [0.0, 0.0, 32.0, 32.0], 61.0, 0.0);
    d = d.text_tr(46.0, 68.0, "enderio.jei.solar_panel.output", &[]);
    d = d.hover([0.0, 65.0, 160.0, 30.0], &["enderio.jei.solar_panel.range.line1"]);
    out.push(("enderio:solar_panel".to_owned(), d));

    // PainterRecipeCategory: painter (34, 28) 120 x 50; the paint (3, 5), the target (32, 5), the result (86, 5), the
    // arrow (54, 6), the 2000 below. JEI's "shortened" list (jeiUseShortenedPainterRecipes): a handful of sample paints.
    let shortened = crate::config::bool(crate::config::k::CLIENT_JEI_USE_SHORTENED_PAINTER_RECIPES);
    let mut paints: Vec<&str> = vec!["minecraft:stone", "minecraft:oak_planks", "minecraft:glass", "minecraft:bricks", "minecraft:sand"];
    if !shortened {
        paints.extend(["minecraft:cobblestone", "minecraft:dirt", "minecraft:gold_block", "minecraft:iron_block", "minecraft:snow_block", "minecraft:white_wool", "minecraft:netherrack"]);
    }
    for (result, targets, solid) in crate::machines2::painter_templates() {
        let paint_items: Vec<(&str, u32)> = paints.iter().filter(|p| !solid || **p != "minecraft:glass").map(|p| (*p, 1)).collect();
        let target_items: Vec<(&str, u32)> = targets.iter().map(|t| (*t, 1)).collect();
        let name = result.trim_start_matches("enderio:");
        let mut d = RecipeDef::new(&format!("enderio:painter/{name}")).background(&gui("painter"), [34.0, 28.0, 120.0, 50.0]);
        d = d.input(3.0, 5.0, &paint_items);
        d = d.input(32.0, 5.0, &target_items);
        d = d.output(86.0, 5.0, &[(result, 1)]);
        d = d.animated_dir(&gui("painter"), [176.0, 14.0, 24.0, 16.0], 54.0, 6.0, 200, AnimStart::Left);
        d = d.text(74.0, 32.0, &energy(2000));
        out.push(("enderio:painter".to_owned(), d));
    }

    // WiredChargerRecipeCategory: wired_charger (49, 15) 100 x 49 and 46 of padding; the item in (71, 12), out (122, 12),
    // the flame (99, 2), the energy at (0, 16). The items that take energy: the capacitor banks and the Rod of Return.
    let mut chargeable: Vec<(String, i64)> = crate::bank::BANK_TIERS.iter().filter(|t| !t.creative).map(|t| (t.id.to_owned(), i64::from(t.storage()))).collect();
    chargeable.push(("enderio:rod_of_return".to_owned(), i64::from(crate::travel::rod_storage())));
    for (item, cap) in chargeable {
        let name = item.trim_start_matches("enderio:");
        let mut d = RecipeDef::new(&format!("enderio:wired_charger/{name}")).background(&gui("wired_charger"), [49.0, 15.0, 100.0, 49.0]);
        d = d.input(71.0, 12.0, &[(item.as_str(), 1)]);
        d = d.output(122.0, 12.0, &[(item.as_str(), 1)]);
        d = d.animated_dir(&gui("wired_charger"), [241.0, 0.0, 14.0, 37.0], 99.0, 2.0, 200, AnimStart::Bottom);
        d = d.text(0.0, 16.0, &energy(cap));
        out.push(("enderio:wired_charger".to_owned(), d));
    }

    // WeatherObeliskRecipeCategory: weather_obelisk (19, 6) 150 x 73; the firework (60, 4), the tank (3, 5) 16 x 63 of
    // 8000, the flame (62, 21), the energy (27, 59) and the weather's picture (83, 4).
    if let Some(m) = crate::machine::mach("enderio:weather_obelisk") {
        let per_mb = caches.default_float(&m.key("fluid_use")).max(1.0);
        let use_per_tick = caches.default_float(&m.key("use"));
        for task in 0..crate::obelisk::TASKS.len() {
            let fluid = crate::obelisk::task_fluid(task);
            let amount = crate::obelisk::task_amount(task);
            let picture = ["weather_sun", "weather_rain", "weather_thunder"][task];
            let mut d = RecipeDef::new(&format!("enderio:weather_obelisk/{picture}")).background(&gui("weather_obelisk"), [19.0, 6.0, 150.0, 73.0]);
            d = d.input(60.0, 4.0, &[("minecraft:firework_rocket", 1)]);
            d = d.fluid([3.0, 5.0, 16.0, 63.0], SlotRole::Input, &fluid, amount.max(0) as u32, 8000);
            d = d.animated_dir(&gui("weather_obelisk"), [176.0, 0.0, 14.0, 33.0], 62.0, 21.0, 200, AnimStart::Bottom);
            d = d.text(27.0, 59.0, &energy((amount as f32 / per_mb * use_per_tick) as i64));
            d = d.sprite(&format!("enderio:gui/{picture}"), [0.0, 0.0, 64.0, 64.0], 83.0, 4.0);
            out.push(("enderio:weather_obelisk".to_owned(), d));
        }
    }

    // InfinityRecipeCategory: infinity (0, 10) 128 x 50; the scene (the block, the fire above) at x 15 to 41, "%" at
    // (59, 26), the Grains of Infinity at (85, 20), the dimensions note at (45, 40).
    {
        use crate::config::{self, k};
        let on_fire = config::bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_FIRE_ENABLED);
        let on_water = config::bool(k::INFINITY_POWDER_IN_WORLD_CRAFTING_FIRE_WATER_ENABLED);
        for block in config::list(k::INFINITY_POWDER_INFINITE_BLOCKS) {
            for (label, above, on) in [("fire", "minecraft:flint_and_steel", on_fire), ("fire_water", "enderio:fire_water_bucket", on_water)] {
                if !on {
                    continue;
                }
                let name = block.replace(':', "_");
                let mut d = RecipeDef::new(&format!("enderio:infinity/{name}/{label}")).background(&gui("infinity"), [0.0, 10.0, 128.0, 50.0]);
                d = d.input(8.0, 24.0, &[(block.as_str(), 1)]);
                d = d.input(8.0, 4.0, &[(above, 1)]);
                d = d.output(85.0, 20.0, &[("enderio:grains_of_infinity", 1)]);
                d = d.text_centered(59.0, 26.0, "%", white);
                if !config::bool(k::INFINITY_POWDER_ENABLE_IN_ALL_DIMENSIONS) {
                    let overworld_only = config::list(k::INFINITY_POWDER_ENABLE_IN_DIMENSIONS) == ["0"];
                    d = d.text_tr(45.0, 40.0, if overworld_only { "enderio.gui.infinity_recipe_dimensions" } else { "enderio.gui.infinity_recipe_dimensions.multi" }, &[]);
                }
                out.push(("enderio:infinity".to_owned(), d));
            }
        }
    }
    out
}
