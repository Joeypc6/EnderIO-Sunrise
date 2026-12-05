//! Tinkers' Construct integration, the data side (TicControl, integration/tic/fluids/*).
//!
//! The thirteen fluids (glowgas, molten redstone, liquefied ender pearls and one molten fluid per alloy) and their
//! buckets are always registered, as Java's `Fluid`s exist whatever the recipes do; the recipes under
//! `data/enderio/recipe/tconstruct/` carry `neoforge:mod_loaded tconstruct` and are dropped without Tinkers
//! (`tools/make_tic_content.py` writes them all). What this module adds is the creative tab: the buckets are listed
//! only when Tinkers is loaded, as Java's TicControl made the fluids only when TiC's smeltery was there.
//!
//! Luminosity (metals 6, glowstone 15, redstone 6, ender 3) is not stated: the pinned build's fluid file has no
//! `light_level` field (TODO: add it to the files when it does).
//!
//! Through `tconstruct::api` (Tinkers 3.12.4, optional): the fluids' Tinkers temperatures, the ten alloys as tool
//! materials (TicMaterials; JSON in `tools/tic/`, ranges agreed with the Tinkers session, TIC.md) and Ender IO's own
//! traits as modifiers (TicTraits), registered once from `server_starting` / `client_setup`.
//!
//! Not here yet (STATUS.md): the molten blocks' entity effects, enderport's thrown harvest drops, enderpickup's
//! head-drop credit, and the bodies of the TiC 1.12 traits (shocking, crude, unnatural, alien, duritos, cheapskate),
//! which are registered as empty shells until their 1.12 behaviour is read.

use crate::util::*;
use mod_api::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// The fluids Java's TicControl creates (also the ids of their buckets, `<id>_bucket`).
pub(crate) const FLUIDS: [&str; 13] = [
    "glowstone", "redstone", "ender", "electrical_steel", "energetic_alloy", "vibrant_alloy", "redstone_alloy",
    "conductive_iron", "pulsating_iron", "dark_steel", "soularium", "end_steel", "construction_alloy",
];

static LOADED: AtomicBool = AtomicBool::new(false);

/// Called from `register`: whether the `tconstruct` package is there (TicControl.doFluids).
pub(crate) fn register(cx: &RegistrationContext) {
    LOADED.store(cx.mods().get("tconstruct").is_some(), Ordering::Relaxed);
}

pub(crate) fn loaded() -> bool {
    LOADED.load(Ordering::Relaxed)
}

pub(crate) fn bucket_ids() -> impl Iterator<Item = String> {
    FLUIDS.iter().map(|f| format!("enderio:{f}_bucket"))
}

/// The buckets go last in Ender IO's items tab, with Tinkers; without it they are not listed (`/give` still works).
pub(crate) fn creative_tab(host: &dyn Host, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "enderio:items" || !loaded() {
        return;
    }
    ensure_ids(host);
    for id in bucket_ids() {
        if let Some(stack) = new_stack(&id, 1) {
            let _ = event.output.insert(CreativeTabPlacement::Last, stack, CreativeTabVisibility::Both);
        }
    }
}

/// The ten alloys made tool materials (TicMaterials), ids `enderio:<alloy>`.
pub(crate) const MATERIALS: [&str; 10] = [
    "electrical_steel", "energetic_alloy", "vibrant_alloy", "redstone_alloy", "conductive_iron", "pulsating_iron",
    "dark_steel", "soularium", "end_steel", "construction_alloy",
];

macro_rules! tic_json {
    ($dir:literal; $($n:literal),*) => { [$(($n, include_str!(concat!("../tools/tic/", $dir, "/", $n, ".json")))),*] };
}
macro_rules! alloys {
    ($dir:literal) => {
        tic_json!($dir; "electrical_steel", "energetic_alloy", "vibrant_alloy", "redstone_alloy", "conductive_iron",
            "pulsating_iron", "dark_steel", "soularium", "end_steel", "construction_alloy")
    };
}
#[allow(dead_code)]
const DEFS: [(&str, &str); 10] = alloys!("definition");
#[allow(dead_code)]
const STATS: [(&str, &str); 10] = alloys!("stats");
#[allow(dead_code)]
const TRAITS: [(&str, &str); 10] = alloys!("traits");
#[allow(dead_code)]
const MODIFIERS: [(&str, &str); 8] =
    tic_json!("modifiers"; "alien", "cheapskate", "crude", "duritos", "enderpickup", "enderport", "shocking", "unnatural");

macro_rules! fluid_files {
    ($($n:literal),*) => { [$(($n, include_str!(concat!("../data/enderio/sunrise/fluid/", $n, ".json")))),*] };
}
#[allow(dead_code)]
const FLUID_FILES: [(&str, &str); 13] = fluid_files!(
    "glowstone", "redstone", "ender", "electrical_steel", "energetic_alloy", "vibrant_alloy", "redstone_alloy",
    "conductive_iron", "pulsating_iron", "dark_steel", "soularium", "end_steel", "construction_alloy"
);

/// (kelvin, rgb) of a fluid file: its `temperature` (Java meltingPoint + 273) and its `tint`'s colour.
#[allow(dead_code)]
fn fluid_numbers(json: &str) -> (i32, u32) {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let k = v["temperature"].as_i64().unwrap_or(300) as i32;
    let tint = v["tint"].as_u64().unwrap_or(0xFFFF_FFFF) as u32;
    (k, tint & 0xFF_FFFF)
}

#[allow(dead_code)]
static TIC_DONE: std::sync::Once = std::sync::Once::new();

/// From `server_starting`: registers the temperatures, modifiers and materials with Tinkers, once.
pub(crate) fn register_api(host: &dyn Host) {
    let _ = host;
    mod_api::if_installed!(host, tconstruct, {
        TIC_DONE.call_once(register_tinkers);
    });
}

/// From `client_setup` (no level host there): the same, when Tinkers is loaded.
pub(crate) fn register_api_setup(context: &dyn ClientSetupContext) {
    #[cfg(feature = "tconstruct")]
    if context.is_loaded("tconstruct") {
        TIC_DONE.call_once(register_tinkers);
    }
    let _ = context;
}

#[cfg(feature = "tconstruct")]
fn register_tinkers() {
    use ::tconstruct::api;
    for (f, json) in FLUID_FILES {
        api::register_fluid_temperature(&format!("enderio:{f}"), fluid_numbers(json).0);
    }
    for (name, def) in MODIFIERS {
        let hooks: Option<Box<dyn api::ModifierHooks>> = match name {
            "enderpickup" => Some(Box::new(hooks::Pickup)),
            "enderport" => Some(Box::new(hooks::Teleport)),
            _ => None,
        };
        if let Err(e) = api::register_modifier(&format!("enderio:{name}"), def, hooks) {
            eprintln!("Ender IO: Tinkers refused modifier enderio:{name}: {e:?}");
        }
    }
    for i in 0..MATERIALS.len() {
        let name = DEFS[i].0;
        let rgb = FLUID_FILES.iter().find(|(f, _)| *f == name).map_or(0xFF_FFFF, |(_, j)| fluid_numbers(j).1);
        if let Err(e) = api::register_material(&format!("enderio:{name}"), DEFS[i].1, STATS[i].1, TRAITS[i].1, rgb) {
            eprintln!("Ender IO: Tinkers refused material enderio:{name}: {e:?}");
        }
    }
}

#[cfg(feature = "tconstruct")]
mod hooks {
    use super::*;

    /// TraitPickup: the drops of a harvested block go straight to the breaker (DirectUpgrade.doDirect, no energy).
    /// TODO: the on-hit head-drop credit (`eio:hbdf`) once Ender IO's head drops read it.
    pub(super) struct Pickup;
    impl ::tconstruct::api::ModifierHooks for Pickup {
        fn process_harvest_drops(&self, _level: &dyn LevelHost, _tool: &ItemStack, _modifier_level: i32, event: &mut BlockDropsEvent<'_>) {
            let Some(uuid) = event.breaker else { return };
            let stacks: Vec<ItemStack> = event.drops.iter().filter_map(|d| d.stack().and_then(|v| v.project())).collect();
            if stacks.is_empty() {
                return;
            }
            event.drops.clear();
            let p = pa(event.pos);
            crate::darksteel::tools::queue_direct(uuid, stacks, [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5]);
        }
    }

    /// TraitTeleport: after a hit, with chance level x 0.21 the target is thrown up to 24 blocks away
    /// (RandomTeleportUtil.teleportEntity). TODO: the harvest-drop half (teleportSpawnItem).
    pub(super) struct Teleport;
    impl ::tconstruct::api::ModifierHooks for Teleport {
        fn after_melee_hit(&self, host: &mut dyn ServerHost, _attacker: LivingRef, _tool: &ItemStack, level: i32, target: u32) {
            if crate::world_fx::rnd_f64() >= f64::from(level) * 0.21 {
                return;
            }
            if let Some(l) = host.entity(target).and_then(|e| host.living(e)) {
                crate::loot::random_teleport(host, l, 24.0);
            }
        }
    }
}

#[cfg(test)]
mod tic_api_tests {
    use super::*;

    #[test]
    fn material_json_parses_and_lines_up() {
        for (i, m) in MATERIALS.iter().enumerate() {
            assert_eq!((DEFS[i].0, STATS[i].0, TRAITS[i].0), (*m, *m, *m));
            for j in [DEFS[i].1, STATS[i].1, TRAITS[i].1] {
                assert!(serde_json::from_str::<serde_json::Value>(j).unwrap().is_object(), "{m}");
            }
        }
        for (n, j) in MODIFIERS {
            assert!(serde_json::from_str::<serde_json::Value>(j).unwrap().is_object(), "{n}");
        }
        assert_eq!(fluid_numbers(FLUID_FILES[9].1).0, 1813, "dark steel");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::serde_json;

    fn read(path: &str) -> String {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    #[test]
    fn every_fluid_has_its_files() {
        for f in FLUIDS {
            let fluid: serde_json::Value = serde_json::from_str(&read(&format!("data/enderio/sunrise/fluid/{f}.json"))).unwrap();
            assert_eq!(fluid["world"]["bucket"], true, "{f}");
            assert!(fluid["temperature"].as_i64().unwrap() > 0, "{f}");
            read(&format!("assets/enderio/items/{f}_bucket.json"));
        }
        assert_eq!(bucket_ids().count(), 13);
    }

    #[test]
    fn alloy_fluids_follow_java() {
        // Alloy.java: density 9000, luminosity 6, temperature = melting point + 273 (dark steel 1540).
        let dark: serde_json::Value = serde_json::from_str(&read("data/enderio/sunrise/fluid/dark_steel.json")).unwrap();
        assert_eq!(dark["temperature"], 1813);
        assert_eq!(dark["density"], 9000);
        // Redstone 1973 K; glowstone gaseous; ender 4000.
        let redstone: serde_json::Value = serde_json::from_str(&read("data/enderio/sunrise/fluid/redstone.json")).unwrap();
        assert_eq!(redstone["temperature"].as_i64(), Some(1973));
        let glow: serde_json::Value = serde_json::from_str(&read("data/enderio/sunrise/fluid/glowstone.json")).unwrap();
        assert!(glow["density"].as_i64().unwrap() < 0);
        let ender: serde_json::Value = serde_json::from_str(&read("data/enderio/sunrise/fluid/ender.json")).unwrap();
        assert_eq!(ender["density"].as_i64(), Some(4000));
    }

    #[test]
    fn recipes_are_conditional_on_tinkers() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/enderio/recipe/tconstruct");
        let mut n = 0;
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
                assert_eq!(v["neoforge:conditions"][0]["type"], "neoforge:mod_loaded", "{p:?}");
                assert_eq!(v["neoforge:conditions"][0]["modid"], "tconstruct", "{p:?}");
                n += 1;
            }
        }
        assert!(n > 100, "{n}");
    }
}
