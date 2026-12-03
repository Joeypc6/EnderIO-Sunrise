//! Fused glass and fused quartz (base/material/glass): who passes through the holy, unholy and pasture glass and their
//! "not" forms (FusedQuartzType's IPassingCallback, BlockFusedQuartzBase.addCollisionBoxToList).
//!
//! The blocks are content (each colour its own block, and the painted ones); their collision is answered per query by
//! the `collision_shape` block-part hook: an empty shape for an entity the glass lets through, the block's own shape
//! (no answer) for anything else, and for a query with no entity (Java's `entityIn == null`).
//!
//! The query carries the entity's class (player, other living, item, other) and its id but no `Host`, so the
//! monster / animal class of each living entity (Java's `instanceof IMob` / `IAnimals`) is kept here by entity id,
//! learnt on both sides from `entity_tick_pre` (it runs before the entity's own move). 26.3 has no IMob / IAnimals:
//! a mob type's spawn category stands in (MONSTER = IMob; CREATURE, AMBIENT and the water categories = IAnimals),
//! with 1.12's exceptions by type (golems are IAnimals; villagers, wandering traders and allays are neither).
//!
//! The other rules of BlockFusedQuartzBase need nothing here: 26.3 lets a torch stand on glass's full top face
//! (canPlaceTorchOnTop), and a chest under it opens (doesSideBlockChestOpening is false for DOWN; 26.3's chest asks
//! the block above isRedstoneConductor, false for glass). Enlightened glass's light 15 and fused quartz's blast
//! resistance are in the content.
//!
//! TODO(sunrise: no API): the dark variants block all light in Java (getLightOpacity 255). A declared block can't set
//! its light dampening (26.3 `getLightBlock`) apart from occluding; the dark glass is drawn tinted and lets light
//! through. Missing: a content property or block-part answer for a non-occluding block's light block (0..15).

use mod_api::*;
use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// IPassingCallback: who passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rule {
    /// NONE: nothing passes (the plain, enlightened and dark glass).
    Nothing,
    /// PLAYER: holy.
    Player,
    /// MOB: unholy.
    Mob,
    /// ANIMAL: pasture.
    Animal,
    /// NON_PLAYER: not holy.
    NonPlayer,
    /// NON_MOB: not unholy.
    NonMob,
    /// NON_ANIMAL: not pasture.
    NonAnimal,
}

/// What Java's `instanceof` checks would find of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// EntityPlayer.
    Player,
    /// IMob.
    Mob,
    /// IAnimals and not IMob.
    Animal,
    /// A living entity that is neither (a villager, an armour stand).
    Living,
    /// Anything else: items, arrows, boats, falling blocks.
    Thing,
}

/// The callback's canPass.
pub(crate) fn passes(rule: Rule, c: Class) -> bool {
    match rule {
        Rule::Nothing => false,
        Rule::Player => c == Class::Player,
        Rule::Mob => c == Class::Mob,
        Rule::Animal => c == Class::Animal,
        Rule::NonPlayer => c != Class::Player,
        Rule::NonMob => c != Class::Mob,
        // !(IAnimals) || IMob
        Rule::NonAnimal => c != Class::Animal,
    }
}

const KINDS: [(&str, Rule); 6] = [
    ("not_holy_", Rule::NonPlayer),
    ("not_unholy_", Rule::NonMob),
    ("not_pasture_", Rule::NonAnimal),
    ("holy_", Rule::Player),
    ("unholy_", Rule::Mob),
    ("pasture_", Rule::Animal),
];
const FAMILIES: [&str; 6] =
    ["fused_glass", "fused_quartz", "enlightened_fused_glass", "enlightened_fused_quartz", "dark_fused_glass", "dark_fused_quartz"];
const COLOURS: [&str; 16] = [
    "", "_black", "_blue", "_brown", "_cyan", "_gray", "_green", "_light_blue", "_light_gray", "_lime", "_magenta", "_orange",
    "_pink", "_purple", "_red", "_yellow",
];

/// The rule of a glass block id (`enderio:holy_dark_fused_glass_red`, `enderio:painted_not_pasture_fused_quartz`).
pub(crate) fn rule_of(id: &str) -> Option<Rule> {
    let p = id.strip_prefix("enderio:")?;
    let p = p.strip_prefix("painted_").unwrap_or(p);
    let (rule, rest) = KINDS.iter().find_map(|(k, r)| p.strip_prefix(k).map(|rest| (*r, rest))).unwrap_or((Rule::Nothing, p));
    FAMILIES.iter().any(|f| rest.strip_prefix(f).is_some_and(|c| COLOURS.contains(&c))).then_some(rule)
}

/// Every glass block with a passing rule: the six kinds of each family in each colour, and their painted blocks.
fn passing_ids() -> Vec<(String, Rule)> {
    let mut out = Vec::new();
    for (k, r) in KINDS {
        for f in FAMILIES {
            for c in COLOURS {
                out.push((format!("enderio:{k}{f}{c}"), r));
            }
            out.push((format!("enderio:painted_{k}{f}"), r));
        }
    }
    out
}

pub(crate) struct Glass(Rule);

pub(crate) fn register(r: &mut dyn Registrar) {
    for (id, rule) in passing_ids() {
        let k = r.block_key(&id);
        r.block_part(k, Glass(rule));
    }
}

#[mod_api::sunrise_part]
impl BlockPart for Glass {
    /// addCollisionBoxToList: no box for an entity the glass lets through.
    fn collision_shape(&self, _context: &dyn LoopContext, event: &mut CollisionShapeEvent<'_>) {
        let q = event.query;
        let Some(id) = q.entity() else { return };
        let class = match q.kind() {
            CollisionEntityKind::Player => Class::Player,
            CollisionEntityKind::Living => known(id).unwrap_or(Class::Living),
            CollisionEntityKind::Item | CollisionEntityKind::Other => Class::Thing,
        };
        if passes(self.0, class) {
            *event.shape = Some(VoxelShape::empty());
        }
    }
}

// ---- The living entities' classes, by entity id (the same on both sides)

static CLASSES: LazyLock<RwLock<HashMap<u32, Class>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

fn known(id: u32) -> Option<Class> {
    CLASSES.read().ok()?.get(&id).copied()
}

/// IMob / IAnimals of a living entity type, from 1.12's exceptions and else its spawn category.
pub(crate) fn class_of(kind: &str, category: Option<MobCategory>) -> Class {
    match kind {
        "minecraft:player" => return Class::Player,
        // EntityGolem implements IAnimals (the shulker, an IMob, has MONSTER).
        "minecraft:iron_golem" | "minecraft:snow_golem" | "minecraft:copper_golem" => return Class::Animal,
        // EntityVillager is an EntityAgeable, not an animal; the trader and the allay are its kin here.
        "minecraft:villager" | "minecraft:wandering_trader" | "minecraft:allay" => return Class::Living,
        _ => {}
    }
    match category {
        Some(MobCategory::Monster) => Class::Mob,
        Some(MobCategory::Creature | MobCategory::Ambient | MobCategory::Axolotls | MobCategory::UndergroundWaterCreature)
        | Some(MobCategory::WaterCreature | MobCategory::WaterAmbient) => Class::Animal,
        _ => Class::Living,
    }
}

/// `entity_tick_pre` (both sides): learn a new entity's class before its first move.
pub(crate) fn entity_tick(host: &dyn Host, entity: u32, kind: &str) {
    if CLASSES.read().is_ok_and(|m| m.contains_key(&entity)) {
        return;
    }
    let category = host.entity(entity).and_then(|e| e.classification(host));
    let class = class_of(kind, category);
    if let Ok(mut m) = CLASSES.write() {
        // Entity ids are never reused in a session; a long one only drops what it learnt and learns it again.
        if m.len() > 1 << 16 {
            m.clear();
        }
        m.insert(entity, class);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_by_id() {
        assert_eq!(rule_of("enderio:fused_glass"), Some(Rule::Nothing));
        assert_eq!(rule_of("enderio:dark_fused_quartz_red"), Some(Rule::Nothing));
        assert_eq!(rule_of("enderio:holy_fused_glass"), Some(Rule::Player));
        assert_eq!(rule_of("enderio:unholy_enlightened_fused_quartz_light_blue"), Some(Rule::Mob));
        assert_eq!(rule_of("enderio:pasture_dark_fused_glass_yellow"), Some(Rule::Animal));
        assert_eq!(rule_of("enderio:not_holy_fused_quartz"), Some(Rule::NonPlayer));
        assert_eq!(rule_of("enderio:not_unholy_dark_fused_glass_black"), Some(Rule::NonMob));
        assert_eq!(rule_of("enderio:painted_not_pasture_fused_quartz"), Some(Rule::NonAnimal));
        assert_eq!(rule_of("enderio:painted_holy_dark_fused_glass"), Some(Rule::Player));
        assert_eq!(rule_of("enderio:fused_glass_pinkish"), None);
        assert_eq!(rule_of("minecraft:glass"), None);
        // Every registered id reads back its own rule; 6 kinds x 6 families x (16 colours + painted).
        let ids = passing_ids();
        assert_eq!(ids.len(), 6 * 6 * 17);
        for (id, r) in ids {
            assert_eq!(rule_of(&id), Some(r), "{id}");
        }
    }

    #[test]
    fn who_passes() {
        use Class::*;
        let all = [Player, Mob, Animal, Living, Thing];
        let open = |r: Rule| all.iter().copied().filter(|c| passes(r, *c)).collect::<Vec<_>>();
        assert_eq!(open(Rule::Nothing), vec![]);
        assert_eq!(open(Rule::Player), vec![Player]);
        assert_eq!(open(Rule::Mob), vec![Mob]);
        assert_eq!(open(Rule::Animal), vec![Animal]);
        assert_eq!(open(Rule::NonPlayer), vec![Mob, Animal, Living, Thing]);
        assert_eq!(open(Rule::NonMob), vec![Player, Animal, Living, Thing]);
        assert_eq!(open(Rule::NonAnimal), vec![Player, Mob, Living, Thing]);
    }

    #[test]
    fn classes() {
        assert_eq!(class_of("minecraft:zombie", Some(MobCategory::Monster)), Class::Mob);
        assert_eq!(class_of("minecraft:shulker", Some(MobCategory::Monster)), Class::Mob);
        assert_eq!(class_of("minecraft:cow", Some(MobCategory::Creature)), Class::Animal);
        assert_eq!(class_of("minecraft:bat", Some(MobCategory::Ambient)), Class::Animal);
        assert_eq!(class_of("minecraft:squid", Some(MobCategory::WaterCreature)), Class::Animal);
        assert_eq!(class_of("minecraft:iron_golem", Some(MobCategory::Misc)), Class::Animal);
        assert_eq!(class_of("minecraft:villager", Some(MobCategory::Misc)), Class::Living);
        assert_eq!(class_of("minecraft:wandering_trader", Some(MobCategory::Creature)), Class::Living);
        assert_eq!(class_of("minecraft:armor_stand", Some(MobCategory::Misc)), Class::Living);
        assert_eq!(class_of("somemod:beast", Some(MobCategory::Monster)), Class::Mob);
        assert_eq!(class_of("somemod:thing", None), Class::Living);
    }
}
