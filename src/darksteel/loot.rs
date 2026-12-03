//! The Dark Steel loot functions (base/loot: SetRandomDarkUpgrade, SetRandomUpgrade, SetRandomEnergy), registered as
//! loot function types so loot tables can name them: `enderio:set_random_dark_upgrade` (2 to 5 random upgrades that
//! fit the item), `enderio:random_dsu` (the stack becomes a random upgrade item, enabled or not) and
//! `enderio:set_random_energy` (10% to 60% of an Empowered item's capacity).

use super::*;
use crate::util::*;
use mod_api::*;
use std::sync::Arc;

/// The loot stack's component patch as an item stack's (for the upgrade rules), and back.
fn to_stack(edit: &LootStackEditor<'_>) -> Option<ItemStack> {
    let view = edit.view();
    let mut s = ItemStack::new(view.item()?, 1)?;
    let mut patch = Compound::new();
    for (id, tag) in view.components() {
        match tag {
            Some(t) => {
                patch.insert(js(id), t.clone());
            }
            None => {
                patch.insert(js(&format!("!{id}")), Tag::Compound(Compound::new()));
            }
        }
    }
    let _ = s.set_components(patch);
    Some(s)
}

fn write_back(edit: &mut LootStackEditor<'_>, s: &ItemStack) -> Result<(), String> {
    let patch = s.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
    let list: Vec<(String, Option<Tag>)> = patch
        .iter()
        .filter(|(k, _)| key_str(k) != "minecraft:damage")
        .map(|(k, v)| {
            let k = key_str(k);
            match k.strip_prefix('!') {
                Some(id) => (id.to_owned(), None),
                None => (k, Some(v.clone())),
            }
        })
        .collect();
    edit.set_components(list).map_err(|e| format!("{e:?}"))
}

struct RandomDarkUpgrade;

impl ModLootFunction for RandomDarkUpgrade {
    /// SetRandomDarkUpgrade: 2 to 5 upgrades whose slot shows on the item, each one that can go on (the next tried
    /// after one that can't).
    fn apply(&self, stack: &mut LootStackEditor<'_>, context: &mut dyn LootTypeContext) -> Result<(), String> {
        let Some(mut s) = to_stack(stack) else { return Ok(()) };
        let Some(it) = item_of(&s) else { return Ok(()) };
        let list: Vec<&Upgrade> = upgrades().iter().filter(|u| screen::visible(u, it)).collect();
        if list.is_empty() {
            return Ok(());
        }
        let rnd = context.random();
        let max = rnd.next_int_bound(4) + 2;
        let mut count = 0;
        let mut tries = list.len() as i32 * max;
        let mut next = rnd.next_int_bound(list.len() as i32) as usize;
        while count < max && tries > 0 {
            tries -= 1;
            let u = list[next];
            if can_add(u, &s) == Check::Pass {
                u.add(&mut s);
                count += 1;
                next = rnd.next_int_bound(list.len() as i32) as usize;
            } else if next == 0 {
                next = list.len() - 1;
            } else {
                next -= 1;
            }
        }
        write_back(stack, &s)
    }
}

struct RandomUpgradeItem;

impl ModLootFunction for RandomUpgradeItem {
    /// SetRandomUpgrade: a random upgrade's item, enabled half the time.
    fn apply(&self, stack: &mut LootStackEditor<'_>, context: &mut dyn LootTypeContext) -> Result<(), String> {
        let rnd = context.random();
        let u = &upgrades()[rnd.next_int_bound(upgrades().len() as i32) as usize];
        let enabled = rnd.next_boolean();
        let Some(s) = upgrade_item(u, enabled) else { return Ok(()) };
        let mut ls = LootStack::new(s.item(), 1);
        let patch = s.components().map(|c| c.as_nbt().clone()).unwrap_or_default();
        ls.components = patch.iter().map(|(k, v)| (key_str(k), Some(v.clone()))).collect();
        stack.replace(ls).map_err(|e| format!("{e:?}"))
    }
}

struct RandomEnergy;

impl ModLootFunction for RandomEnergy {
    /// SetRandomEnergy: 10% plus up to 50% of the capacity.
    fn apply(&self, stack: &mut LootStackEditor<'_>, context: &mut dyn LootTypeContext) -> Result<(), String> {
        let Some(mut s) = to_stack(stack) else { return Ok(()) };
        let Some(h) = holder(&s) else { return Ok(()) };
        let f = context.random().next_float();
        let v = (f64::from(h.capacity) * 0.1 + f64::from(h.capacity) * 0.5 * f64::from(f)) as i32;
        set_energy(&mut s, v);
        write_back(stack, &s)
    }
}

struct Codec(fn() -> Arc<dyn ModLootFunction>);

impl ModLootFunctionCodec for Codec {
    fn decode(&self, _data: &serde_json::Value) -> Result<Arc<dyn ModLootFunction>, String> {
        Ok((self.0)())
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let entries: [(&str, fn() -> Arc<dyn ModLootFunction>); 3] = [
        ("enderio:set_random_dark_upgrade", || Arc::new(RandomDarkUpgrade)),
        ("enderio:random_dsu", || Arc::new(RandomUpgradeItem)),
        ("enderio:set_random_energy", || Arc::new(RandomEnergy)),
    ];
    for (id, f) in entries {
        if let Ok(i) = Identifier::parse(id) {
            r.register_loot_function_type(&i, Codec(f));
        }
    }
}
