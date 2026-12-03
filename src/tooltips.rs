//! Ender IO's tooltips (`SpecialTooltipHandler`, `TooltipHandlerBurnTime`, `TooltipHandlerGrinding`): the lines of an
//! item or block that Java keeps in its lang file as `<name>.tooltip.common`, `.basic` and `.detailed` (`.line1` to
//! `.line12`, or one string) and shows by one rule:
//!
//! - holding Shift: the common lines, then the detailed ones;
//! - otherwise: the basic lines, the common ones and, if the item has detailed lines, `<Hold Shift>`.
//!
//! Java's `<name>` is the 1.12 unlocalized name (`tile.block_alloy_smelter`, `item.item_yeta_wrench`); this port's
//! ids differ for some, so [`ALIASES`] names those. The lang entries are Java's own (`assets/enderio/lang`), so a
//! language Java translated reads in it. Lines that need the item's own data (a soul vial's mob, a tank's fluid, the
//! solar panel's output, the travel items' energy) are the modules' (`item_tooltip` in lib.rs).
//!
//! Fuels get Java's "Fuel Details / Burn time" lines (`personal.tooltips.enableFurnaceFuelTooltip`), and a SAG
//! mill's grinding balls their multipliers on Shift.

use crate::config;
use crate::util::*;
use mod_api::text::TextStyle;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// (this port's item path, Java's unlocalized name) where the two do not follow `tile.block_<path>` /
/// `item.item_<path>`.
pub(crate) const ALIASES: &[(&str, &str)] = &[
    ("death_urn", "item.block_death_pouch"),
    ("unfired_death_urn", "item.item_material.death_urn_unfired"),
    ("crystalline_pink_slime_ingot", "item.item_alloy_endergy_ingot_crystalline_pink_slime"),
    ("hardened_conduit_facade", "item.item_conduit_facade.hardened"),
    ("transparent_conduit_facade", "item.item_conduit_facade.transparent"),
    ("transparent_hardened_conduit_facade", "item.item_conduit_facade.transparent.hardened"),
    ("coordinate_selector", "item.item_coord_selector"),
    ("enderios", "item.item_ender_food.enderios"),
    ("basic_inventory_charger", "item.item_inventory_charger_basic"),
    ("simple_inventory_charger", "item.item_inventory_charger_simple"),
    ("vibrant_inventory_charger", "item.item_inventory_charger_vibrant"),
    ("inventory_panel_remote", "item.item_inventory_remote_basic"),
    ("advanced_inventory_panel_remote", "item.item_inventory_remote_advanced"),
    ("ender_inventory_panel_remote", "item.item_inventory_remote_ender"),
    ("electromagnet", "item.item_magnet"),
    ("simple_machine_chassis", "item.item_material.simple_machine_chassi"),
    ("enhanced_machine_chassis", "item.item_material.enhanced_machine_chassi"),
    ("soul_machine_chassis", "item.item_material.soul_machine_chassi"),
    ("unsouled_machine_chassis", "item.item_material.unsouled_machine_chassi"),
    ("staff_of_travelling", "item.item_travel_staff"),
    ("experience_rod", "item.item_xp_transfer"),
    ("basic_capacitor_bank", "tile.block_cap_bank"),
    ("capacitor_bank", "tile.block_cap_bank"),
    ("vibrant_capacitor_bank", "tile.block_cap_bank"),
    ("creative_capacitor_bank", "tile.block_cap_bank"),
    ("wireless_charger_antenna", "tile.block_normal_wireless_charger"),
    ("wireless_charger_antenna_advanced", "tile.block_enhanced_wireless_charger"),
    ("wireless_charger_antenna_extension", "tile.block_wireless_charger_extension"),
    ("xp_obelisk", "tile.block_experience_obelisk"),
    ("farming_station", "tile.block_farm_station"),
    ("energy_gauge", "tile.block_gauge"),
    ("infinity_block", "tile.block_infinity_0"),
    ("compressed_infinity_block", "tile.block_infinity_1"),
    ("double_compressed_infinity_block", "tile.block_infinity_2"),
    ("lava_heat_exchanger", "tile.block_lava_generator"),
    ("reinforced_obsidian_block", "tile.block_reinforced_obsidian"),
    ("simple_powered_furnace", "tile.block_simple_furnace"),
    ("fluid_tank", "tile.block_tank"),
    ("pressurized_fluid_tank", "tile.block_tank"),
    ("telepad", "tile.block_tele_pad"),
    ("dimensional_transceiver", "tile.block_transceiver"),
    ("painted_dark_steel_pressure_plate", "tile.block_painted_pressure_plate.darksteel"),
    ("silent_painted_dark_steel_pressure_plate", "tile.block_painted_pressure_plate.darksteel.silent"),
    ("painted_heavy_weighted_pressure_plate", "tile.block_painted_pressure_plate.iron"),
    ("silent_painted_heavy_weighted_pressure_plate", "tile.block_painted_pressure_plate.iron.silent"),
    ("painted_light_weighted_pressure_plate", "tile.block_painted_pressure_plate.gold"),
    ("silent_painted_light_weighted_pressure_plate", "tile.block_painted_pressure_plate.gold.silent"),
    ("painted_soularium_pressure_plate", "tile.block_painted_pressure_plate.soularium"),
    ("silent_painted_soularium_pressure_plate", "tile.block_painted_pressure_plate.soularium.silent"),
    ("painted_stone_pressure_plate", "tile.block_painted_pressure_plate.stone"),
    ("silent_painted_stone_pressure_plate", "tile.block_painted_pressure_plate.stone.silent"),
    ("painted_tuned_soularium_pressure_plate", "tile.block_painted_pressure_plate.tuned"),
    ("silent_painted_tuned_soularium_pressure_plate", "tile.block_painted_pressure_plate.tuned.silent"),
    ("painted_wooden_pressure_plate", "tile.block_painted_pressure_plate.wood"),
    ("silent_painted_wooden_pressure_plate", "tile.block_painted_pressure_plate.wood.silent"),
];

/// Java's names an item path may have, in the order they are tried.
pub(crate) fn candidates(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some((_, base)) = ALIASES.iter().find(|(p, _)| *p == path) {
        out.push((*base).to_owned());
    }
    for prefix in ["tile.block_", "item.item_", "item.block_", "item.item_material."] {
        out.push(format!("{prefix}{path}"));
    }
    out
}

/// The 1.12 name's lines: `<key>.line1` to `.line12` while they exist, else the one string `<key>`.
fn multiline(host: &dyn ClientHost, key: &str) -> Vec<String> {
    if host.translate(&format!("{key}.line1")).is_some() {
        let mut out = Vec::new();
        for n in 1..=12 {
            match host.translate(&format!("{key}.line{n}")) {
                Some(line) => out.push(line),
                None => break,
            }
        }
        out
    } else {
        host.translate(key).map(|s| s.split('\n').map(str::to_owned).collect()).unwrap_or_default()
    }
}

/// Which of Java's names has tooltip lines (remembered: the lang does not change while the game runs).
fn base_of(host: &dyn ClientHost, path: &str) -> Option<String> {
    static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
    if let Some(found) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|c| c.get(path)) {
        return found.clone();
    }
    let found = candidates(path).into_iter().find(|base| {
        ["common", "basic", "detailed"].iter().any(|kind| {
            let key = format!("{base}.tooltip.{kind}");
            host.translate(&format!("{key}.line1")).is_some() || host.translate(&key).is_some()
        })
    });
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path.to_owned(), found.clone());
    found
}

fn plain(line: &str) -> (Text, u32) {
    (Text::literal(line), u32::MAX)
}

/// Which lines, by Java's rule: the kinds in order, for Shift held or not.
pub(crate) fn kinds(shift: bool, has_detailed: bool) -> (Vec<&'static str>, bool) {
    if shift { (vec!["common", "detailed"], false) } else { (vec!["basic", "common"], has_detailed) }
}

/// `SpecialTooltipHandler.addTooltip` for one of this mod's items.
pub(crate) fn resource_lines(host: &dyn ClientHost, stack: &ItemStack, out: &mut Vec<(Text, u32)>) {
    let id = sid(stack);
    let Some(path) = id.strip_prefix("enderio:") else { return };
    let Some(base) = base_of(host, path) else { return };
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    let detailed = multiline(host, &format!("{base}.tooltip.detailed"));
    let (kinds, show_details) = kinds(shift, !detailed.is_empty());
    for kind in kinds {
        let lines = if kind == "detailed" { detailed.clone() } else { multiline(host, &format!("{base}.tooltip.{kind}")) };
        out.extend(lines.iter().map(|l| plain(l)));
    }
    if show_details {
        // addShowDetailsTooltip: white and italic, `endercore.tooltip.showDetails`.
        let line = lang(host, "enderio.tooltip.showDetails", "<Hold Shift>");
        let mut style = TextStyle::default();
        style.color = Some("white".to_owned());
        style.italic = Some(true);
        out.push((Text::literal(&line).with_style(style), u32::MAX));
    }
}

/// TooltipHandlerBurnTime (outside a generator's screen): "Fuel Details", "Burn time N ticks".
pub(crate) fn fuel_lines(host: &dyn ClientHost, stack: &ItemStack, out: &mut Vec<(Text, u32)>) {
    if !config::bool(config::k::TOOLTIPS_ENABLE_FURNACE_FUEL_TOOLTIP) {
        return;
    }
    let burn = crate::recipes::burn_time(host, stack);
    if burn <= 0 {
        return;
    }
    out.push(plain(&lang(host, "enderio.fuel.tooltip.heading", "Fuel Details")));
    let line = lang(host, "enderio.fuel.tooltip.burnTime", "Burn time %s ticks").replacen("%s", &burn.to_string(), 1);
    let mut style = TextStyle::default();
    style.italic = Some(true);
    out.push((Text::literal(&format!(" {line}")).with_style(style), u32::MAX));
}

/// A grinding ball's multipliers in percent: (main output, bonus output, power use) as TooltipHandlerGrinding shows.
pub(crate) fn percent(x: f32) -> i32 {
    (x * 100.0).round() as i32
}

/// TooltipHandlerGrinding: while Shift is held, the ball's multipliers (`enderio:grinding_ball` recipes).
pub(crate) fn grinding_lines(host: &dyn ClientHost, stack: &ItemStack, out: &mut Vec<(Text, u32)>) {
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    if !shift {
        return;
    }
    let id = sid(stack);
    for r in host.recipes_of_type("enderio:grinding_ball").iter() {
        let j = &r.json;
        if j.get("item").and_then(|i| i.as_str()) != Some(id) {
            continue;
        }
        let f = |k: &str| j.get(k).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
        let rows = [("1", "§9", None), ("2", "§7", Some(f("grinding"))), ("3", "§7", Some(f("chance"))), ("4", "§7", Some(f("power")))];
        for (n, colour, value) in rows {
            let key = format!("enderio.grindingball.tooltip.line{n}");
            let mut text = lang(host, &key, "%s");
            text = text.replacen("%s", colour, 1);
            if let Some(v) = value {
                text = text.replacen("%s", &percent(v).to_string(), 1);
            }
            out.push(plain(&text));
        }
        return;
    }
}

/// Everything this module adds to a stack's tooltip.
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, out: &mut Vec<(Text, u32)>) {
    resource_lines(host, stack, out);
    fuel_lines(host, stack, out);
    grinding_lines(host, stack, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_shows_common_and_detailed_only() {
        assert_eq!(kinds(true, true), (vec!["common", "detailed"], false));
        assert_eq!(kinds(false, true), (vec!["basic", "common"], true));
        assert_eq!(kinds(false, false), (vec!["basic", "common"], false));
    }

    #[test]
    fn candidates_try_the_alias_first() {
        assert_eq!(candidates("telepad")[0], "tile.block_tele_pad");
        assert_eq!(candidates("alloy_smelter")[0], "tile.block_alloy_smelter");
        assert!(candidates("yeta_wrench").contains(&"item.item_yeta_wrench".to_owned()));
    }

    #[test]
    fn aliases_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for (p, _) in ALIASES {
            assert!(seen.insert(*p), "{p} twice");
        }
    }

    #[test]
    fn percent_rounds() {
        assert_eq!(percent(1.0), 100);
        assert_eq!(percent(0.755), 76);
    }
}
