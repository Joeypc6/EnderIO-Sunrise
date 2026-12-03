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
//! Not here (needs a Tinkers API, TIC.md): tool materials, traits, the fluids' Tinkers temperatures, and the molten
//! blocks' entity effects (MoltenMetal burns, MoltenEnder teleports, MoltenGlowstone / MoltenRedstone potions).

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
