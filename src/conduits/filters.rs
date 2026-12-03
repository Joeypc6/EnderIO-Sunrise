//! Ender IO 5.3.72's filter items (crazypants.enderio.base.filter): what each filter keeps on its item (custom_data
//! `filter`, Java's NBT names), how it matches (ItemFilter and friends), the edits its screen makes (always on the
//! server, from a validated button id and the player's cursor stack, which is only read), and the filter screens
//! (AbstractFilterGui and its subclasses, 189 x 207, the player's inventory at 14, 119), drawn in place of the bundle's
//! settings panel when its gear button opens one. Ghost slots hold copies in the filter's NBT only: a click never
//! takes, gives or changes a real item.

use super::ui;
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// BasicFilterTypes: slots, isAdvanced, isLimited, isBig.
    Items { slots: usize, advanced: bool, limited: bool, big: bool },
    Mod,
    Power,
    Existing,
    Fluid,
    /// ItemEnchantmentFilter / ItemSoulFilter: createNormal 5 slots, createBig 10.
    Enchant { big: bool },
    Soul { big: bool },
}

pub(crate) const MOD_FILTER: &str = "enderio:mod_item_filter";
pub(crate) const POWER_FILTER: &str = "enderio:power_item_filter";
pub(crate) const EXISTING_FILTER: &str = "enderio:existing_item_filter";
pub(crate) const FLUID_FILTER: &str = "enderio:fluid_filter";
pub(crate) const ENCHANT_FILTER: &str = "enderio:enchantment_filter";
pub(crate) const BIG_ENCHANT_FILTER: &str = "enderio:big_enchantment_filter";
pub(crate) const SOUL_FILTER: &str = "enderio:soul_filter";
pub(crate) const BIG_SOUL_FILTER: &str = "enderio:big_soul_filter";

/// The enchantment and soul filters' slotCount.
pub(crate) fn list_slots(big: bool) -> usize {
    if big { 10 } else { 5 }
}

pub(crate) fn kind(item: &str) -> Option<Kind> {
    Some(match item {
        ENCHANT_FILTER => Kind::Enchant { big: false },
        BIG_ENCHANT_FILTER => Kind::Enchant { big: true },
        SOUL_FILTER => Kind::Soul { big: false },
        BIG_SOUL_FILTER => Kind::Soul { big: true },
        "enderio:basic_item_filter" => Kind::Items { slots: 5, advanced: false, limited: false, big: false },
        "enderio:advanced_item_filter" => Kind::Items { slots: 10, advanced: true, limited: false, big: false },
        "enderio:limited_item_filter" => Kind::Items { slots: 10, advanced: true, limited: true, big: false },
        "enderio:big_item_filter" => Kind::Items { slots: 36, advanced: false, limited: false, big: true },
        "enderio:big_advanced_item_filter" => Kind::Items { slots: 36, advanced: true, limited: false, big: true },
        MOD_FILTER => Kind::Mod,
        POWER_FILTER => Kind::Power,
        EXISTING_FILTER => Kind::Existing,
        FLUID_FILTER => Kind::Fluid,
        _ => return None,
    })
}

/// The item filters of the item conduit's slots (IItemFilterUpgrade).
pub(crate) const ITEM_FILTER_ITEMS: [&str; 12] = [
    "enderio:basic_item_filter",
    "enderio:advanced_item_filter",
    "enderio:limited_item_filter",
    "enderio:big_item_filter",
    "enderio:big_advanced_item_filter",
    MOD_FILTER,
    POWER_FILTER,
    EXISTING_FILTER,
    ENCHANT_FILTER,
    BIG_ENCHANT_FILTER,
    SOUL_FILTER,
    BIG_SOUL_FILTER,
];

// ---- The NBT (NbtValue.FILTER: the item's `filter` compound)

pub(crate) fn filter_tag(stack: &ItemStack) -> Option<Compound> {
    custom_data(stack).and_then(|c| gc(&c, "filter").cloned())
}

pub(crate) fn put_tag(stack: &mut ItemStack, f: Compound) {
    let mut c = custom_data(stack).unwrap_or_default();
    c.insert(js("filter"), Tag::Compound(f));
    set_custom_data(stack, c);
}

fn gbd(c: &Compound, k: &str, d: bool) -> bool {
    gi(c, k, i32::from(d)) != 0
}

fn one_of(s: &ItemStack, n: u32) -> ItemStack {
    with_count(s, n.max(1)).unwrap_or_else(|| s.clone())
}

/// ItemFilter: the constructor's defaults where a key is missing (a new filter item has no tag).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Items {
    pub blacklist: bool,
    pub meta: bool,
    pub nbt: bool,
    pub ore: bool,
    pub sticky: bool,
    /// DamageMode's ordinal.
    pub damage: i32,
    pub items: Vec<Option<ItemStack>>,
}

pub(crate) fn read_items(host: &dyn Host, stack: &ItemStack, slots: usize, advanced: bool) -> Items {
    let mut it = Items { meta: true, nbt: advanced, items: vec![None; slots], ..Items::default() };
    if let Some(c) = filter_tag(stack) {
        it.blacklist = gbd(&c, "isBlacklist", false);
        it.meta = gbd(&c, "matchMeta", true);
        it.nbt = gbd(&c, "matchNBT", advanced);
        it.ore = gbd(&c, "useOreDict", false);
        it.sticky = gbd(&c, "sticky", false);
        it.damage = (gi(&c, "damageMode", 0) & 0xFF).clamp(0, 10);
        for (i, t) in glist(&c, "items").iter().enumerate().take(slots) {
            if let Tag::Compound(t) = t {
                it.items[i] = stack_from_nbt(host, t);
            }
        }
    }
    it
}

/// writeToNBT; an empty slot is an empty compound, so the slots keep their places.
fn write_items(host: &dyn Host, stack: &mut ItemStack, k: Kind, it: &Items) {
    let Kind::Items { advanced, limited, big, .. } = k else { return };
    let mut c = filter_tag(stack).unwrap_or_default();
    sb(&mut c, "isBlacklist", it.blacklist);
    sb(&mut c, "matchMeta", it.meta);
    sb(&mut c, "matchNBT", it.nbt);
    sb(&mut c, "useOreDict", it.ore);
    sb(&mut c, "sticky", it.sticky);
    sb(&mut c, "isAdvanced", advanced);
    sb(&mut c, "isLimited", limited);
    sb(&mut c, "isBig", big);
    si(&mut c, "damageMode", it.damage);
    let list: Vec<Tag> = it.items.iter().map(|s| Tag::Compound(s.as_ref().map(|s| stack_to_nbt(host, s)).unwrap_or_default())).collect();
    c.insert(js("items"), Tag::List(list.into()));
    put_tag(stack, c);
}

/// ModItemFilter: mod0..mod2 ("-" for none), blacklist.
pub(crate) fn read_mods(stack: &ItemStack) -> ([Option<String>; 3], bool) {
    let mut mods: [Option<String>; 3] = Default::default();
    let mut black = false;
    if let Some(c) = filter_tag(stack) {
        for (i, m) in mods.iter_mut().enumerate() {
            *m = gs(&c, &format!("mod{i}")).filter(|s| !s.is_empty() && s != "-");
        }
        black = gbd(&c, "blacklist", false);
    }
    (mods, black)
}

fn write_mods(stack: &mut ItemStack, mods: &[Option<String>; 3], black: bool) {
    let mut c = Compound::new();
    for (i, m) in mods.iter().enumerate() {
        ss(&mut c, &format!("mod{i}"), m.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("-"));
    }
    sb(&mut c, "blacklist", black);
    put_tag(stack, c);
}

/// PowerItemFilter: mode (CmpMode, EQUAL by default), level (0..4, 4 by default), sticky.
pub(crate) fn read_power(stack: &ItemStack) -> (i32, i32, bool) {
    match filter_tag(stack) {
        Some(c) => ((gi(&c, "mode", 2) & 0xFF).clamp(0, 4), gi(&c, "level", 4).clamp(0, 4), gbd(&c, "sticky", false)),
        None => (2, 4, false),
    }
}

fn write_power(stack: &mut ItemStack, mode: i32, level: i32, sticky: bool) {
    let mut c = Compound::new();
    c.insert(js("mode"), Tag::Byte(mode as i8));
    c.insert(js("level"), Tag::Short(level as i16));
    sb(&mut c, "sticky", sticky);
    put_tag(stack, c);
}

/// ExistingItemFilter: the flags and an optional snapshot.
#[derive(Clone, Debug, Default)]
pub(crate) struct Existing {
    pub blacklist: bool,
    pub meta: bool,
    pub nbt: bool,
    pub ore: bool,
    pub sticky: bool,
    pub snapshot: Option<Vec<ItemStack>>,
}

pub(crate) fn read_existing(host: &dyn Host, stack: &ItemStack) -> Existing {
    let mut e = Existing { meta: true, ..Existing::default() };
    if let Some(c) = filter_tag(stack) {
        e.blacklist = gbd(&c, "isBlacklist", false);
        e.meta = gbd(&c, "matchMeta", true);
        e.nbt = gbd(&c, "matchNBT", false);
        e.ore = gbd(&c, "useOreDict", false);
        e.sticky = gbd(&c, "sticky", false);
        if matches!(c.get(&js("snapshot")), Some(Tag::List(_))) {
            e.snapshot = Some(glist(&c, "snapshot").iter().filter_map(|t| if let Tag::Compound(t) = t { stack_from_nbt(host, t) } else { None }).collect());
        }
    }
    e
}

fn write_existing(host: &dyn Host, stack: &mut ItemStack, e: &Existing) {
    let mut c = Compound::new();
    sb(&mut c, "isBlacklist", e.blacklist);
    sb(&mut c, "matchMeta", e.meta);
    sb(&mut c, "matchNBT", e.nbt);
    sb(&mut c, "useOreDict", e.ore);
    sb(&mut c, "sticky", e.sticky);
    if let Some(s) = &e.snapshot {
        let list: Vec<Tag> = s.iter().map(|x| Tag::Compound(stack_to_nbt(host, x))).collect();
        c.insert(js("snapshot"), Tag::List(list.into()));
    }
    put_tag(stack, c);
}

/// ExistingItemFilter.stackEqual: with useOreDict a shared ore name, else the same item, the components with matchNBT
/// (metadata is gone in 26.x).
pub(crate) fn existing_equal(host: &dyn Host, e: &Existing, a: &ItemStack, b: &ItemStack) -> bool {
    (e.ore && ore_match(host, b.item(), a.item())) || (a.item() == b.item() && (!e.nbt || same(a, b)))
}

/// FluidFilter: five fluids by place ("" for none) and the blacklist.
pub(crate) fn read_fluids(stack: &ItemStack) -> ([Option<String>; 5], bool) {
    let mut out: [Option<String>; 5] = Default::default();
    let mut black = false;
    if let Some(c) = filter_tag(stack) {
        for (i, t) in glist(&c, "fluids").iter().enumerate().take(5) {
            if let Tag::String(s) = t {
                out[i] = Some(key_str(s)).filter(|s| !s.is_empty());
            }
        }
        black = gbd(&c, "isBlacklist", false);
    }
    (out, black)
}

fn write_fluids(stack: &mut ItemStack, fluids: &[Option<String>; 5], black: bool) {
    let mut c = Compound::new();
    sb(&mut c, "isBlacklist", black);
    let list: Vec<Tag> = fluids.iter().map(|f| Tag::String(js(f.as_deref().unwrap_or("")))).collect();
    c.insert(js("fluids"), Tag::List(list.into()));
    put_tag(stack, c);
}

/// EnchantmentFilter / SoulFilter (@Store enchantments or souls, blacklist, sticky, slotCount).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picks<T> {
    pub list: Vec<T>,
    pub blacklist: bool,
    pub sticky: bool,
}

impl<T> Default for Picks<T> {
    fn default() -> Self {
        Self { list: Vec::new(), blacklist: false, sticky: false }
    }
}

/// A CapturedMob as the soul filter keeps it: the entity id and the vial's custom name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Soul {
    pub id: String,
    pub name: Option<String>,
}

fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// CapturedMob.containsSoul + create(stack): a stack whose data has `entity`, `entityId` or `EntityTag` (soul vials,
/// broken spawners); 26.x spawn eggs name their mob by item. The id is `entityId`, else the entity NBT's `id`, else
/// the pig.
pub(crate) fn soul_in(stack: &ItemStack) -> Option<Soul> {
    if stack.count() == 0 {
        return None;
    }
    if let Some(d) = custom_data(stack).filter(|d| ["entity", "entityId", "EntityTag"].iter().any(|k| has(d, k))) {
        let nbt = gc(&d, "entity").or_else(|| gc(&d, "EntityTag"));
        let id = gs(&d, "entityId").or_else(|| nbt.and_then(|n| gs(n, "id"))).filter(|s| !s.is_empty()).map_or_else(|| "minecraft:pig".to_owned(), |s| full_id(&s));
        return Some(Soul { id, name: gs(&d, "customName") });
    }
    let egg = sid(stack).strip_prefix("minecraft:")?.strip_suffix("_spawn_egg")?;
    Some(Soul { id: format!("minecraft:{egg}"), name: None })
}

pub(crate) fn read_enchants(stack: &ItemStack) -> Picks<String> {
    let mut p = Picks::default();
    if let Some(c) = filter_tag(stack) {
        p.list = glist(&c, "enchantments").iter().filter_map(|t| if let Tag::String(s) = t { Some(key_str(s)) } else { None }).filter(|s| !s.is_empty()).collect();
        p.blacklist = gbd(&c, "blacklist", false);
        p.sticky = gbd(&c, "sticky", false);
    }
    p
}

pub(crate) fn read_souls(stack: &ItemStack) -> Picks<Soul> {
    let mut p = Picks::default();
    if let Some(c) = filter_tag(stack) {
        p.list = glist(&c, "souls")
            .iter()
            .filter_map(|t| if let Tag::Compound(m) = t { gs(m, "entityId").filter(|s| !s.is_empty()).map(|id| Soul { id: full_id(&id), name: gs(m, "customName") }) } else { None })
            .collect();
        p.blacklist = gbd(&c, "blacklist", false);
        p.sticky = gbd(&c, "sticky", false);
    }
    p
}

fn write_picks<T>(stack: &mut ItemStack, key: &str, p: &Picks<T>, slots: usize, entry: impl Fn(&T) -> Tag) {
    let mut c = Compound::new();
    let list: Vec<Tag> = p.list.iter().map(entry).collect();
    c.insert(js(key), Tag::List(list.into()));
    sb(&mut c, "blacklist", p.blacklist);
    sb(&mut c, "sticky", p.sticky);
    si(&mut c, "slotCount", slots as i32);
    put_tag(stack, c);
}

fn soul_tag(s: &Soul) -> Tag {
    let mut m = Compound::new();
    ss(&mut m, "entityId", &s.id);
    if let Some(n) = &s.name {
        ss(&mut m, "customName", n);
    }
    Tag::Compound(m)
}

/// The enchantments a stack carries (EnchantmentHelper.getEnchantments: a book's stored ones too), by id.
pub(crate) fn enchantments_of(stack: &ItemStack) -> Vec<String> {
    let mut out = Vec::new();
    for comp in ["minecraft:enchantments", "minecraft:stored_enchantments"] {
        let Some(Tag::Compound(c)) = component(stack, comp) else { continue };
        let map = match c.get(&js("levels")) {
            Some(Tag::Compound(l)) => l.clone(),
            _ => c,
        };
        for (k, v) in map.iter() {
            if matches!(v, Tag::Int(n) if *n > 0) || matches!(v, Tag::Byte(_) | Tag::Short(_)) {
                out.push(key_str(k));
            }
        }
    }
    out
}

/// EnchantmentFilter.getInventorySlotContents: an enchanted book with the enchantment at level 1.
pub(crate) fn enchant_book(id: &str) -> Option<ItemStack> {
    let mut b = new_stack("minecraft:enchanted_book", 1)?;
    let mut m = Compound::new();
    m.insert(js(id), Tag::Int(1));
    set_component(&mut b, "minecraft:stored_enchantments", Some(Tag::Compound(m)));
    Some(b)
}

/// SoulFilter.getInventorySlotContents: a filled vial with entityId.
pub(crate) fn soul_vial(id: &str) -> Option<ItemStack> {
    let mut v = new_stack("enderio:filled_soul_vial", 1)?;
    let mut d = Compound::new();
    ss(&mut d, "entityId", id);
    set_custom_data(&mut v, d);
    Some(v)
}

/// EnchantmentFilter.setInventorySlotContents: the stack's enchantments not yet in the list, the first at `slot`, the
/// rest appended, then cut to slotCount; none clears the slot.
fn put_enchants(list: &mut Vec<String>, slot: usize, input: &[String], slots: usize) {
    if input.is_empty() {
        if slot < list.len() {
            list.remove(slot);
        }
        return;
    }
    let mut slot = slot;
    for e in input {
        if list.contains(e) {
            continue;
        }
        if slot < list.len() {
            list[slot] = e.clone();
        } else {
            list.push(e.clone());
        }
        slot = usize::MAX;
    }
    list.truncate(slots);
}

/// SoulFilter.setInventorySlotContents.
fn put_soul(list: &mut Vec<Soul>, slot: usize, input: Option<Soul>) {
    match input {
        Some(s) if slot < list.len() => {
            let dup = list.iter().enumerate().any(|(i, x)| i != slot && x.id == s.id);
            list[slot] = s;
            if dup {
                list.remove(slot);
            }
        }
        Some(s) => {
            if !list.iter().any(|x| x.id == s.id) {
                list.push(s);
            }
        }
        None => {
            if slot < list.len() {
                list.remove(slot);
            }
        }
    }
}

// ---- The ore dictionary (useOreDict): two stacks share an ore name when they share a `c:` item tag that stands for
// one of 1.12's ore names (the content mod writes Ender IO's ore names as c: tags). The category tags no ore name
// stood for (every ingot, every dyed block of a colour...) are left out, or an ingot would pass for any other.

/// The c: item tags the content mod ships, minus the categories (ORE_SKIP in the upstream port).
const ORE_TAGS: &[&str] = &[
    "c:bricks/nether", "c:bricks/normal", "c:chests/wooden", "c:cobblestones", "c:crops/cactus", "c:crops/nether_wart",
    "c:crops/sugar_cane", "c:crops/wheat", "c:dusts/bedrock", "c:dusts/coal", "c:dusts/copper", "c:dusts/glowstone",
    "c:dusts/gold", "c:dusts/iron", "c:dusts/lapis", "c:dusts/obsidian", "c:dusts/prismarine", "c:dusts/quartz",
    "c:dusts/redstone", "c:dusts/soularium", "c:dusts/wheat", "c:dyes/black", "c:dyes/blue", "c:dyes/brown",
    "c:dyes/cyan", "c:dyes/gray", "c:dyes/green", "c:dyes/light_blue", "c:dyes/light_gray", "c:dyes/lime",
    "c:dyes/magenta", "c:dyes/orange", "c:dyes/pink", "c:dyes/purple", "c:dyes/red", "c:dyes/white", "c:dyes/yellow",
    "c:eggs", "c:ender_pearls", "c:end_stones", "c:gears/dark_bimetal", "c:gears/energized", "c:gears/iron",
    "c:gears/stone", "c:gears/vibrant", "c:gears/wood", "c:gems/diamond", "c:gems/emerald", "c:gems/lapis",
    "c:gems/prismarine", "c:gems/quartz", "c:glass_blocks/colorless", "c:glass_blocks/hardened", "c:glass_blocks",
    "c:glowstone", "c:gravels", "c:ingots/conductive_iron", "c:ingots/construction_alloy", "c:ingots/copper",
    "c:ingots/crude_steel", "c:ingots/crystalline_alloy", "c:ingots/crystalline_pink_slime", "c:ingots/dark_steel",
    "c:ingots/electrical_steel", "c:ingots/end_steel", "c:ingots/energetic_alloy", "c:ingots/energetic_silver",
    "c:ingots/gold", "c:ingots/iron", "c:ingots/melodic_alloy", "c:ingots/pulsating_iron", "c:ingots/redstone_alloy",
    "c:ingots/soularium", "c:ingots/stellar_alloy", "c:ingots/vibrant_alloy", "c:ingots/vivid_alloy", "c:nether_stars",
    "c:nuggets/conductive_iron", "c:nuggets/construction_alloy", "c:nuggets/crude_steel", "c:nuggets/crystalline_alloy",
    "c:nuggets/crystalline_pink_slime", "c:nuggets/dark_steel", "c:nuggets/electrical_steel", "c:nuggets/ender_pearl",
    "c:nuggets/end_steel", "c:nuggets/energetic_alloy", "c:nuggets/energetic_silver", "c:nuggets/gold", "c:nuggets/iron",
    "c:nuggets/melodic_alloy", "c:nuggets/pulsating_iron", "c:nuggets/redstone_alloy", "c:nuggets/soularium",
    "c:nuggets/stellar_alloy", "c:nuggets/vibrant_alloy", "c:nuggets/vivid_alloy", "c:obsidians", "c:ores/coal",
    "c:ores/copper", "c:ores/diamond", "c:ores/emerald", "c:ores/gold", "c:ores/iron", "c:ores/lapis", "c:ores/redstone",
    "c:paper", "c:player_workstations/crafting_tables", "c:rods/wooden", "c:sands", "c:sandstone/blocks", "c:silicon",
    "c:slime_balls", "c:storage_blocks/coal", "c:storage_blocks/conductive_iron", "c:storage_blocks/construction_alloy",
    "c:storage_blocks/copper", "c:storage_blocks/crude_steel", "c:storage_blocks/crystalline_alloy",
    "c:storage_blocks/crystalline_pink_slime", "c:storage_blocks/dark_steel", "c:storage_blocks/electrical_steel",
    "c:storage_blocks/end_steel", "c:storage_blocks/energetic_alloy", "c:storage_blocks/energetic_silver",
    "c:storage_blocks/gold", "c:storage_blocks/iron", "c:storage_blocks/lapis", "c:storage_blocks/melodic_alloy",
    "c:storage_blocks/pulsating_iron", "c:storage_blocks/quartz", "c:storage_blocks/redstone",
    "c:storage_blocks/redstone_alloy", "c:storage_blocks/soularium", "c:storage_blocks/stellar_alloy",
    "c:storage_blocks/vibrant_alloy", "c:storage_blocks/vivid_alloy", "c:strings", "c:tools/shears", "c:vines",
];

/// Each item's ore tags (indices into ORE_TAGS), made when first asked; forgotten when the tags reload.
static ORE_IDS: Mutex<Option<HashMap<ItemKey, Vec<u16>>>> = Mutex::new(None);

pub(crate) fn forget_ores() {
    *ORE_IDS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn ore_ids(host: &dyn Host, item: ItemKey) -> Vec<u16> {
    if let Some(v) = ORE_IDS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&item).cloned()) {
        return v;
    }
    let tags = host.tags();
    let v: Vec<u16> = ORE_TAGS
        .iter()
        .enumerate()
        .filter(|(_, t)| Identifier::parse(t).ok().and_then(|id| tags.key(&id)).and_then(|k| tags.is_in_tag(item, k.typed())).unwrap_or(false))
        .map(|(i, _)| i as u16)
        .collect();
    ORE_IDS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(item, v.clone());
    v
}

/// OreDictionary.getOreIDs(a) and (b) share an id.
pub(crate) fn ore_match(host: &dyn Host, a: ItemKey, b: ItemKey) -> bool {
    let (x, y) = (ore_ids(host, a), ore_ids(host, b));
    x.iter().any(|i| y.contains(i))
}

// ---- Matching (ItemFilter, ModItemFilter, PowerItemFilter, ExistingItemFilter, EnchantmentFilter, SoulFilter)

#[derive(Clone, Debug, Default)]
pub(crate) struct ItemFilter {
    pub kind: Option<Kind>,
    pub blacklist: bool,
    pub match_nbt: bool,
    pub sticky: bool,
    pub limited: bool,
    pub items: Vec<Option<ItemStack>>,
    /// DamageMode's ordinal.
    pub damage: i32,
    pub mods: [Option<String>; 3],
    /// PowerItemFilter's CmpMode and level.
    pub power: (i32, i32),
    pub snapshot: Option<Vec<ItemStack>>,
    /// ExistingItemFilter without a snapshot: the connected inventory (`with_inventory`).
    pub inventory: Vec<ItemStack>,
    pub ore: bool,
    pub enchants: Vec<String>,
    pub souls: Vec<String>,
}

pub(crate) fn item_filter(host: &dyn Host, stack: &ItemStack) -> Option<ItemFilter> {
    let k = kind(sid(stack))?;
    let mut f = ItemFilter { kind: Some(k), ..ItemFilter::default() };
    match k {
        Kind::Items { slots, advanced, limited, .. } => {
            let it = read_items(host, stack, slots, advanced);
            f.blacklist = it.blacklist;
            f.match_nbt = it.nbt;
            f.ore = it.ore;
            f.sticky = it.sticky;
            f.limited = limited;
            f.damage = it.damage;
            f.items = it.items;
        }
        Kind::Mod => {
            let (mods, black) = read_mods(stack);
            f.mods = mods;
            f.blacklist = black;
        }
        Kind::Power => {
            let (mode, level, sticky) = read_power(stack);
            f.power = (mode, level);
            f.sticky = sticky;
        }
        Kind::Existing => {
            let e = read_existing(host, stack);
            f.blacklist = e.blacklist;
            f.match_nbt = e.nbt;
            f.ore = e.ore;
            f.sticky = e.sticky;
            f.snapshot = e.snapshot;
        }
        Kind::Enchant { .. } => {
            let p = read_enchants(stack);
            f.enchants = p.list;
            f.blacklist = p.blacklist;
            f.sticky = p.sticky;
        }
        Kind::Soul { .. } => {
            let p = read_souls(stack);
            f.souls = p.list.into_iter().map(|s| s.id).collect();
            f.blacklist = p.blacklist;
            f.sticky = p.sticky;
        }
        Kind::Fluid => return None,
    }
    Some(f)
}

/// DamageMode.passesFilter: the damage fraction, -1 for an item that can't be damaged.
fn damage_passes(host: &dyn Host, mode: i32, item: &ItemStack) -> bool {
    if mode == 0 {
        return true;
    }
    let max = host.max_damage(item.item()).unwrap_or(0);
    let p = if max > 0 { item.damage() as f32 / max as f32 } else { -1.0 };
    match mode {
        1 => p <= 0.25,
        2 => p > 0.25,
        3 => p <= 0.5,
        4 => p > 0.5,
        5 => p <= 0.75,
        6 => p > 0.75,
        7 => p <= 0.0,
        8 => p > 0.0,
        9 => p >= 0.0,
        10 => p < 0.0,
        _ => true,
    }
}

/// ItemFilter.FilterResult.
pub(crate) enum Matched {
    Fail,
    Pass,
    Limit(u32),
}

impl ItemFilter {
    fn items_kind(&self) -> bool {
        matches!(self.kind, Some(Kind::Items { .. }))
    }
    /// isValid: an item filter with an item in it or a damage mode, a soul filter with a soul; the others always.
    pub(crate) fn valid(&self) -> bool {
        match self.kind {
            Some(Kind::Soul { .. }) => !self.souls.is_empty(),
            _ => !self.items_kind() || self.damage != 0 || self.items.iter().any(Option::is_some),
        }
    }
    /// ItemFilter.itemMatched: the damage mode, then the first filter item of the same item (and components when
    /// matchNBT), its count the limit; with useOreDict a shared ore name.
    fn matched(&self, host: &dyn Host, item: &ItemStack) -> Matched {
        if !damage_passes(host, self.damage, item) {
            return Matched::Fail;
        }
        let mut pass = self.damage != 0;
        for f in self.items.iter().flatten() {
            if f.item() == item.item() && (!self.match_nbt || same(f, item)) {
                return Matched::Limit(f.count());
            }
            if self.ore && ore_match(host, f.item(), item.item()) {
                return Matched::Limit(f.count());
            }
            pass = false;
        }
        if pass { Matched::Pass } else { Matched::Fail }
    }
    /// doesItemPassFilter. `energy`: the stack's (amount, capacity) where it lies, for the power filter.
    pub(crate) fn passes(&self, host: &dyn Host, item: &ItemStack, energy: Option<(u32, u32)>) -> bool {
        match self.kind {
            Some(Kind::Mod) => {
                let ns = sid(item).split_once(':').map_or("minecraft", |(n, _)| n);
                self.mods.iter().flatten().any(|m| m == ns) != self.blacklist
            }
            Some(Kind::Power) => {
                // The stack's energy against max x level / 4 by the comparison mode; no energy storage fails.
                let Some((cur, max)) = energy else { return false };
                let (max, cur) = (i64::from(max), i64::from(cur));
                let r = max * i64::from(self.power.1) / 4;
                match self.power.0 {
                    0 => cur < r,
                    1 => cur <= r,
                    2 => cur == r,
                    3 => cur >= r,
                    _ => cur > r,
                }
            }
            Some(Kind::Existing) => {
                let e = Existing { nbt: self.match_nbt, ore: self.ore, ..Default::default() };
                let list = self.snapshot.as_ref().unwrap_or(&self.inventory);
                list.iter().any(|s| existing_equal(host, &e, item, s)) != self.blacklist
            }
            // EnchantmentFilter.doesItemPassFilter: an enchanted item passes an empty filter or one sharing an
            // enchantment, unless blacklisting; one without fails, unless blacklisting.
            Some(Kind::Enchant { .. }) => {
                let have = enchantments_of(item);
                if !have.is_empty() && (self.enchants.is_empty() || have.iter().any(|e| self.enchants.contains(e))) {
                    return !self.blacklist;
                }
                self.blacklist
            }
            // SoulFilter.doesItemPassFilter: a stack holding a soul of a listed type.
            Some(Kind::Soul { .. }) => {
                if soul_in(item).is_some_and(|s| self.souls.contains(&s.id)) {
                    return !self.blacklist;
                }
                self.blacklist
            }
            _ => !self.valid() || (!matches!(self.matched(host, item), Matched::Fail) != self.blacklist),
        }
    }
    /// getMaxCountThatPassesFilter.
    pub(crate) fn max_count(&self, host: &dyn Host, item: &ItemStack, energy: Option<(u32, u32)>) -> u32 {
        if !self.items_kind() {
            return if self.passes(host, item, energy) { u32::MAX } else { 0 };
        }
        if !self.valid() {
            return 0;
        }
        let m = self.matched(host, item);
        if self.limited {
            if let Matched::Limit(n) = m {
                return n;
            }
        }
        if !self.limited && (!matches!(m, Matched::Fail) != self.blacklist) {
            return u32::MAX;
        }
        0
    }
    pub(crate) fn needs_inventory(&self) -> bool {
        self.kind == Some(Kind::Existing) && self.snapshot.is_none()
    }
}

// ---- The edits (PacketFilterUpdate and PacketExistingItemFilterSnapshot, decided on the server)

pub(crate) const A_GHOST_LEFT: i32 = 0;
pub(crate) const A_GHOST_RIGHT: i32 = 40;
/// The mouse wheel over a ghost slot (GuiContainerBase.mouseWheel: GhostSlotHandler's wheel up / down), by slot n.
pub(crate) const A_WHEEL_UP: i32 = 80;
pub(crate) const A_WHEEL_DOWN: i32 = 120;
pub(crate) const A_WHITELIST: i32 = 160;
pub(crate) const A_META: i32 = 161;
pub(crate) const A_NBT: i32 = 162;
pub(crate) const A_ORE: i32 = 163;
pub(crate) const A_STICKY: i32 = 164;
pub(crate) const A_DAMAGE_NEXT: i32 = 165;
pub(crate) const A_DAMAGE_PREV: i32 = 166;
pub(crate) const A_POWER_MODE: i32 = 167;
pub(crate) const A_POWER_LEVEL: i32 = 168;
pub(crate) const A_SNAP_SET: i32 = 169;
pub(crate) const A_SNAP_CLEAR: i32 = 170;
pub(crate) const A_SNAP_MERGE: i32 = 171;
pub(crate) const A_MOD_DELETE: i32 = 172; // 172..175
// Client only: the existing filter's snapshot overlay; and the close arrow.
const A_SHOW: i32 = 198;
pub(crate) const A_CLOSE: i32 = 199;

pub(crate) struct Ctx<'a> {
    /// The player's cursor stack, read only.
    pub carried: Option<&'a ItemStack>,
    /// isStickyModeAvailable: the item conduit's output (insert) filter.
    pub sticky_ok: bool,
    /// The fluid in the cursor stack (FluidUtil.getFluidTypeFromItem).
    pub carried_fluid: Option<String>,
    /// The connected inventory's stacks (getInventoryForSnapshot), for a snapshot.
    pub inventory: Vec<ItemStack>,
}

/// GhostSlotHandler's clicks on an ItemFilterGhostSlot (setInventorySlotContents makes a copy of count 1, then
/// putStack sets the count clamped to 1..limit).
fn ghost(host: &dyn Host, items: &mut [Option<ItemStack>], n: usize, right: bool, hand: Option<&ItemStack>, limit: u32) {
    let one = |s: &ItemStack, c: u32| Some(one_of(s, c.clamp(1, limit)));
    let Some(h) = hand else {
        items[n] = None;
        return;
    };
    match items[n].clone() {
        Some(ex) if same(&ex, h) => {
            if right {
                items[n] = one(&ex, ex.count().saturating_sub(1));
            } else if ex.count() < max_stack(host, &ex) && ex.count() < limit {
                items[n] = one(&ex, ex.count() + 1);
            }
        }
        _ => items[n] = if right { one(h, 1) } else { one(h, h.count().min(limit)) },
    }
}

/// GhostSlotHandler.ghostSlotClickedMouseWheelUp / Down on an ItemFilterGhostSlot.
fn wheel(host: &dyn Host, items: &mut [Option<ItemStack>], n: usize, up: bool, limit: u32) {
    let Some(ex) = items[n].clone() else { return };
    let c = if up {
        if ex.count() < max_stack(host, &ex) && ex.count() < limit { (ex.count() + 1).clamp(1, limit) } else { ex.count() }
    } else {
        ex.count().saturating_sub(1).clamp(1, limit)
    };
    items[n] = Some(one_of(&ex, c));
}

/// The new filter stack, or None when the action changes nothing (or isn't one this filter has).
pub(crate) fn edit(host: &dyn Host, stack: &ItemStack, action: i32, cx: &Ctx<'_>) -> Option<ItemStack> {
    let k = kind(sid(stack))?;
    let mut s = stack.clone();
    let wheel_n = |slots: usize| -> Option<(usize, bool)> {
        let (n, up) = if (A_WHEEL_UP..A_WHEEL_DOWN).contains(&action) {
            (action - A_WHEEL_UP, true)
        } else if (A_WHEEL_DOWN..A_WHEEL_DOWN + 40).contains(&action) {
            (action - A_WHEEL_DOWN, false)
        } else {
            return None;
        };
        ((n as usize) < slots).then_some((n as usize, up))
    };
    let ghost_n = |slots: usize| -> Option<(usize, bool)> {
        let (n, right) = if (A_GHOST_LEFT..A_GHOST_RIGHT).contains(&action) {
            (action, false)
        } else if (A_GHOST_RIGHT..A_GHOST_RIGHT + 40).contains(&action) {
            (action - A_GHOST_RIGHT, true)
        } else {
            return None;
        };
        ((n as usize) < slots).then_some((n as usize, right))
    };
    match k {
        Kind::Items { slots, advanced, limited, .. } => {
            let mut it = read_items(host, stack, slots, advanced);
            let before = it.clone();
            let limit = if limited { 192 } else { 1 };
            if let Some((n, right)) = ghost_n(slots) {
                ghost(host, &mut it.items, n, right, cx.carried, limit);
            } else if let Some((n, up)) = wheel_n(slots) {
                wheel(host, &mut it.items, n, up, limit);
            } else {
                match action {
                    A_WHITELIST if !limited => it.blacklist = !it.blacklist,
                    A_META => it.meta = !it.meta,
                    A_NBT if advanced => it.nbt = !it.nbt,
                    A_ORE if advanced => it.ore = !it.ore,
                    A_STICKY if advanced && cx.sticky_ok => it.sticky = !it.sticky,
                    A_DAMAGE_NEXT if advanced => it.damage = (it.damage + 1) % 11,
                    A_DAMAGE_PREV if advanced => it.damage = (it.damage + 10) % 11,
                    _ => return None,
                }
            }
            if it == before {
                return None;
            }
            write_items(host, &mut s, k, &it);
        }
        Kind::Mod => {
            let (mut mods, mut black) = read_mods(stack);
            if let Some((n, _)) = ghost_n(3) {
                // ModItemFilter.setMod: the item's namespace; an empty cursor clears it.
                mods[n] = cx.carried.map(|h| sid(h).split_once(':').map_or("minecraft", |(ns, _)| ns).to_owned());
            } else if (A_MOD_DELETE..A_MOD_DELETE + 3).contains(&action) {
                mods[(action - A_MOD_DELETE) as usize] = None;
            } else if action == A_WHITELIST {
                black = !black;
            } else {
                return None;
            }
            write_mods(&mut s, &mods, black);
        }
        Kind::Power => {
            let (mut mode, mut level, mut sticky) = read_power(stack);
            match action {
                A_STICKY if cx.sticky_ok => sticky = !sticky,
                A_POWER_MODE => mode = (mode + 1) % 5,
                A_POWER_LEVEL => level = (level + 1) % 5,
                _ => return None,
            }
            write_power(&mut s, mode, level, sticky);
        }
        Kind::Existing => {
            let mut e = read_existing(host, stack);
            match action {
                A_WHITELIST => e.blacklist = !e.blacklist,
                A_META => e.meta = !e.meta,
                A_NBT => e.nbt = !e.nbt,
                A_ORE => e.ore = !e.ore,
                A_STICKY if cx.sticky_ok => e.sticky = !e.sticky,
                A_SNAP_CLEAR => e.snapshot = None,
                A_SNAP_SET | A_SNAP_MERGE => {
                    // setSnapshot / mergeSnapshot: one of each stack the inventory holds, not already in it.
                    let mut snap = if action == A_SNAP_MERGE { e.snapshot.clone().unwrap_or_default() } else { Vec::new() };
                    for st in &cx.inventory {
                        let one = one_of(st, 1);
                        if !snap.iter().any(|x| existing_equal(host, &e, &one, x)) {
                            snap.push(one);
                        }
                    }
                    e.snapshot = Some(snap);
                }
                _ => return None,
            }
            write_existing(host, &mut s, &e);
        }
        Kind::Fluid => {
            let (mut fluids, mut black) = read_fluids(stack);
            if let Some((n, _)) = ghost_n(5) {
                // FluidFilter.setFluid(index, stack): the container's fluid, else none.
                fluids[n] = cx.carried.and(cx.carried_fluid.clone());
            } else if action == A_WHITELIST {
                black = !black;
            } else {
                return None;
            }
            write_fluids(&mut s, &fluids, black);
        }
        // EnchantmentFilterGui / SoulFilterGui: the ghost slots (an empty cursor clears; a cursor stack equal to the
        // shown book or vial adds nothing on a left click and clears on a right one; any other stack is put in),
        // whitelist and sticky (these screens always show sticky).
        Kind::Enchant { big } => {
            let slots = list_slots(big);
            let mut p = read_enchants(stack);
            let before = p.clone();
            if let Some((n, right)) = ghost_n(slots) {
                let shown = p.list.get(n).and_then(|e| enchant_book(e));
                match cx.carried {
                    None => put_enchants(&mut p.list, n, &[], slots),
                    Some(h) if shown.as_ref().is_some_and(|s| same(s, h)) => {
                        if right {
                            put_enchants(&mut p.list, n, &[], slots);
                        }
                    }
                    Some(h) => {
                        let ids = enchantments_of(h);
                        put_enchants(&mut p.list, n, &ids, slots);
                    }
                }
            } else if let Some((n, up)) = wheel_n(slots) {
                // The wheel on the shown book: up does nothing; down clears the slot.
                if !up {
                    put_enchants(&mut p.list, n, &[], slots);
                }
            } else {
                match action {
                    A_WHITELIST => p.blacklist = !p.blacklist,
                    A_STICKY => p.sticky = !p.sticky,
                    _ => return None,
                }
            }
            if p == before {
                return None;
            }
            write_picks(&mut s, "enchantments", &p, slots, |e| Tag::String(js(e)));
        }
        Kind::Soul { big } => {
            let slots = list_slots(big);
            let mut p = read_souls(stack);
            let before = p.clone();
            if let Some((n, right)) = ghost_n(slots) {
                let shown = p.list.get(n).and_then(|x| soul_vial(&x.id));
                match cx.carried {
                    None => put_soul(&mut p.list, n, None),
                    Some(h) if shown.as_ref().is_some_and(|s| same(s, h)) => {
                        if right {
                            put_soul(&mut p.list, n, None);
                        }
                    }
                    Some(h) => put_soul(&mut p.list, n, soul_in(h)),
                }
            } else if let Some((n, up)) = wheel_n(slots) {
                if !up {
                    put_soul(&mut p.list, n, None);
                }
            } else {
                match action {
                    A_WHITELIST => p.blacklist = !p.blacklist,
                    A_STICKY => p.sticky = !p.sticky,
                    _ => return None,
                }
            }
            if p == before {
                return None;
            }
            write_picks(&mut s, "souls", &p, slots, soul_tag);
        }
    }
    (s != *stack).then_some(s)
}

// ---- The screens (client)

pub(crate) const W: f32 = 189.0;
pub(crate) const H: f32 = 207.0;
pub(crate) const INV: [f32; 2] = [14.0, 119.0];

#[derive(Clone)]
pub(crate) struct Btn {
    r: [f32; 4],
    action: i32,
    icon: Option<[f32; 2]>,
    label: Option<String>,
    tip: Vec<String>,
    enabled: bool,
}

fn icon_btn(x: f32, y: f32, action: i32, icon: [f32; 2], tip: Vec<String>) -> Btn {
    Btn { r: [x, y, 16.0, 16.0], action, icon: Some(icon), label: None, tip, enabled: true }
}

fn text_btn(x: f32, y: f32, w: f32, action: i32, label: String, tip: Vec<String>, enabled: bool) -> Btn {
    Btn { r: [x, y, w, 20.0], action, icon: None, label: Some(label), tip, enabled }
}

fn whitelist_btn(host: &dyn ClientHost, x: f32, y: f32, black: bool) -> Btn {
    if black {
        icon_btn(x, y, A_WHITELIST, [0.0, 240.0], vec![ui::lang(host, "enderio.gui.item_filter.blacklist", "Blacklist")])
    } else {
        icon_btn(x, y, A_WHITELIST, [0.0, 224.0], vec![ui::lang(host, "enderio.gui.item_filter.whitelist", "Whitelist")])
    }
}

fn toggle(host: &dyn ClientHost, x: f32, y: f32, action: i32, on: bool, icons: ([f32; 2], [f32; 2]), tips: ([&str; 2], [&str; 2])) -> Btn {
    let [key, english] = if on { tips.0 } else { tips.1 };
    let mut tip = vec![ui::lang(host, key, english)];
    if on && action == A_STICKY {
        tip.push(ui::lang(host, "enderio.gui.item_filter.sticky_enabled2", "Selected items will only be sent to this or other sticky outputs"));
    }
    icon_btn(x, y, action, if on { icons.0 } else { icons.1 }, tip)
}

const META: ([f32; 2], [f32; 2]) = ([160.0, 224.0], [208.0, 224.0]);
const NBT: ([f32; 2], [f32; 2]) = ([176.0, 224.0], [224.0, 224.0]);
const ORE: ([f32; 2], [f32; 2]) = ([192.0, 224.0], [240.0, 224.0]);
const STICKY: ([f32; 2], [f32; 2]) = ([16.0, 240.0], [32.0, 240.0]);
const META_TIPS: ([&str; 2], [&str; 2]) = (["enderio.gui.item_filter.match_meta", "Match Metadata"], ["enderio.gui.item_filter.ignore_meta", "Ignore Metadata"]);
const NBT_TIPS: ([&str; 2], [&str; 2]) = (["enderio.gui.item_filter.match_nbt", "Match NBT"], ["enderio.gui.item_filter.ignore_nbt", "Ignore NBT"]);
const ORE_TIPS: ([&str; 2], [&str; 2]) =
    (["enderio.gui.item_filter.ore_dic_enabled", "Ore Dictionary Enabled"], ["enderio.gui.item_filter.ore_dic_disabled", "Ore Dictionary Disabled"]);
const STICKY_TIPS: ([&str; 2], [&str; 2]) =
    (["enderio.gui.item_filter.sticky_enabled", "Sticky Mode Enabled"], ["enderio.gui.item_filter.sticky_disabled", "Sticky Mode Disabled"]);
/// DamageModeIconHolder, by DamageMode's ordinal.
const DAMAGE_ICONS: [[f32; 2]; 11] = [
    [160.0, 160.0], [0.0, 160.0], [48.0, 160.0], [16.0, 160.0], [64.0, 160.0], [32.0, 160.0], [80.0, 160.0], [112.0, 160.0],
    [96.0, 160.0], [128.0, 160.0], [144.0, 160.0],
];
const DAMAGE_NAMES: [(&str, &str); 11] = [
    ("disabled", "Ignore Damage"),
    ("damage_00_25", "Up to 25% Damaged"),
    ("damage_25_00", "More than 25% Damaged"),
    ("damage_00_50", "Up to 50% Damaged"),
    ("damage_50_00", "More than 50% Damaged"),
    ("damage_00_75", "Up to 75% Damaged"),
    ("damage_75_00", "More than 75% Damaged"),
    ("damage_00_00", "Not Damaged"),
    ("damage_01_00", "Damaged"),
    ("damage_yes", "Can be Damaged"),
    ("damage_not", "Cannot be Damaged"),
];

/// The ghost slots: (x, y, index).
fn ghosts(k: Kind) -> Vec<(f32, f32, usize)> {
    match k {
        // ItemFilter.createGhostSlots at (xOffset + 1, yOffset + 1) = (14, 35).
        Kind::Items { advanced, big, .. } => {
            let (rows, spacing, cols) = if big { (4, 0.0, 9) } else if advanced { (2, 2.0, 5) } else { (1, 2.0, 5) };
            let mut out = Vec::new();
            for row in 0..rows {
                for col in 0..cols {
                    out.push((14.0 + col as f32 * 18.0, 35.0 + row as f32 * 18.0 + spacing * row as f32, row * cols + col));
                }
            }
            out
        }
        Kind::Mod => (0..3).map(|i| (20.0, 46.0 + 22.0 * i as f32, i)).collect(),
        Kind::Fluid => (0..5).map(|i| (14.0 + 18.0 * i as f32, 35.0, i)).collect(),
        // createGhostSlots at (14, 26): 5 rows a column, columns 81 apart.
        Kind::Enchant { big } | Kind::Soul { big } => {
            (0..list_slots(big)).map(|i| (14.0 + 81.0 * (i / 5) as f32, 26.0 + 18.0 * (i % 5) as f32, i)).collect()
        }
        Kind::Power | Kind::Existing => Vec::new(),
    }
}

/// The enchantment or soul filter's names by slot (renderCustomOptions).
fn pick_names(host: &dyn ClientHost, stack: &ItemStack, k: Kind) -> Vec<String> {
    match k {
        Kind::Enchant { .. } => read_enchants(stack)
            .list
            .iter()
            .map(|e| {
                let (ns, path) = e.split_once(':').unwrap_or(("minecraft", e));
                ui::lang(host, &format!("enchantment.{ns}.{path}"), e)
            })
            .collect(),
        Kind::Soul { .. } => read_souls(stack)
            .list
            .iter()
            .map(|s| {
                let (ns, path) = s.id.split_once(':').unwrap_or(("minecraft", &s.id));
                let base = ui::lang(host, &format!("entity.{ns}.{path}"), "");
                let custom = s.name.as_deref().filter(|n| !n.trim().is_empty());
                match (base.trim().is_empty(), custom) {
                    (true, Some(c)) => c.to_owned(),
                    (true, None) => "???".to_owned(),
                    (false, Some(c)) => format!("{c} ({base})"),
                    (false, None) => base,
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn pick_stacks(stack: &ItemStack, k: Kind) -> Vec<Option<ItemStack>> {
    match k {
        Kind::Enchant { .. } => read_enchants(stack).list.iter().map(|e| enchant_book(e)).collect(),
        Kind::Soul { .. } => read_souls(stack).list.iter().map(|s| soul_vial(&s.id)).collect(),
        _ => Vec::new(),
    }
}

/// The name trimmed as renderCustomOptions does: two characters at a time until it fits with "...".
fn trim_name(draw: &dyn DrawContext, s: &str, limit: f32) -> String {
    if draw.text_width(s) <= limit {
        return s.to_owned();
    }
    let mut c: Vec<char> = s.chars().collect();
    while !c.is_empty() && draw.text_width(&format!("{}...", c.iter().collect::<String>())) > limit {
        let n = c.len().saturating_sub(2);
        c.truncate(n);
    }
    format!("{}...", c.iter().collect::<String>())
}

fn buttons(host: &dyn ClientHost, stack: &ItemStack, sticky_ok: bool) -> Vec<Btn> {
    let Some(k) = kind(sid(stack)) else { return Vec::new() };
    let l = |k: &str, e: &str| ui::lang(host, k, e);
    let mut out = vec![icon_btn(3.0, 3.0, A_CLOSE, [0.0, 208.0], vec![l("enderio.gui.item_filter.close", "Close Filter"), l("enderio.gui.item_filter.close2", "Go back to previous inventory")])];
    match k {
        Kind::Items { slots, advanced, limited, big } => {
            let it = read_items(host, stack, slots, advanced);
            // BasicItemFilterGui: butLeft = xOffset + 98; a big filter puts all six in one row at the top.
            let (mut x, mut y) = if big { (if advanced { 58.0 } else { 138.0 }, 13.0) } else { (111.0, 35.0) };
            if !limited {
                out.push(whitelist_btn(host, x, y, it.blacklist));
            }
            x += 20.0;
            out.push(toggle(host, x, y, A_META, it.meta, META, META_TIPS));
            x += 20.0;
            if advanced && sticky_ok {
                out.push(toggle(host, x, y, A_STICKY, it.sticky, STICKY, STICKY_TIPS));
            }
            if big {
                x += 20.0;
            } else {
                x = 111.0;
                y += 20.0;
            }
            if advanced {
                out.push(toggle(host, x, y, A_ORE, it.ore, ORE, ORE_TIPS));
                out.push(toggle(host, x + 20.0, y, A_NBT, it.nbt, NBT, NBT_TIPS));
                let (key, english) = DAMAGE_NAMES[it.damage as usize];
                out.push(icon_btn(x + 40.0, y, A_DAMAGE_NEXT, DAMAGE_ICONS[it.damage as usize], vec![l(&format!("enderio.gui.item_filter.damage.{key}"), english)]));
            }
        }
        Kind::Mod => {
            let (_, black) = read_mods(stack);
            out.push(whitelist_btn(host, 39.0, 24.0, black));
            for i in 0..3 {
                out.push(icon_btn(39.0, 46.0 + 22.0 * i as f32, A_MOD_DELETE + i, [16.0, 192.0], vec![l("enderio.gui.mod.item_filter.delete", "Delete")]));
            }
        }
        Kind::Power => {
            let (mode, level, sticky) = read_power(stack);
            if sticky_ok {
                out.push(toggle(host, 33.0, 34.0, A_STICKY, sticky, STICKY, STICKY_TIPS));
            }
            let m = ["<", "<=", "=", ">=", ">"][mode as usize];
            out.push(text_btn(57.0, 34.0, 40.0, A_POWER_MODE, m.to_owned(), vec![l("enderio.gui.power.item_filter.compare", "Comparison Mode")], true));
            out.push(text_btn(101.0, 34.0, 40.0, A_POWER_LEVEL, format!("{}%", level * 100 / 4), vec![l("enderio.gui.power.item_filter.percent", "Power Percentage")], true));
        }
        Kind::Existing => {
            let e = read_existing(host, stack);
            out.push(toggle(host, 20.0, 36.0, A_META, e.meta, META, META_TIPS));
            out.push(whitelist_btn(host, 40.0, 36.0, e.blacklist));
            out.push(toggle(host, 60.0, 36.0, A_NBT, e.nbt, NBT, NBT_TIPS));
            out.push(toggle(host, 80.0, 36.0, A_ORE, e.ore, ORE, ORE_TIPS));
            if sticky_ok {
                out.push(toggle(host, 100.0, 36.0, A_STICKY, e.sticky, STICKY, STICKY_TIPS));
            }
            let has = e.snapshot.is_some();
            out.push(text_btn(20.0, 60.0, 60.0, A_SNAP_SET, l("enderio.gui.existing.item_filter.snapshot", "Snapshot"), vec![l("enderio.gui.existing.item_filter.snapshot2", "Optional: If no snapshot is set, the inventory content will be used as filter")], true));
            out.push(text_btn(84.0, 60.0, 40.0, A_SNAP_MERGE, l("enderio.gui.existing.item_filter.merge", "Merge"), vec![l("enderio.gui.existing.item_filter.merge2", "Merge the current snapshot with a new one")], has));
            out.push(text_btn(20.0, 84.0, 60.0, A_SNAP_CLEAR, l("enderio.gui.existing.item_filter.clear", "Clear"), vec![l("enderio.gui.existing.item_filter.clear2", "Clear the snapshot")], has));
            out.push(text_btn(84.0, 84.0, 40.0, A_SHOW, l("enderio.gui.existing.item_filter.show", "Show"), vec![l("enderio.gui.existing.item_filter.show2", "Show the current snapshot")], has));
        }
        Kind::Fluid => {
            let (_, black) = read_fluids(stack);
            out.push(whitelist_btn(host, 111.0, 35.0, black));
        }
        // butLeft = 141, y = 10; sticky 20 right, always shown.
        Kind::Enchant { .. } | Kind::Soul { .. } => {
            let (black, sticky) = if matches!(k, Kind::Enchant { .. }) {
                let p = read_enchants(stack);
                (p.blacklist, p.sticky)
            } else {
                let p = read_souls(stack);
                (p.blacklist, p.sticky)
            };
            out.push(whitelist_btn(host, 141.0, 10.0, black));
            out.push(toggle(host, 161.0, 10.0, A_STICKY, sticky, STICKY, STICKY_TIPS));
        }
    }
    out
}

fn texture(k: Kind) -> &'static str {
    match k {
        Kind::Items { big: true, .. } => "enderio:gui/40/big_item_filter",
        Kind::Items { advanced: true, .. } => "enderio:gui/40/advanced_item_filter",
        Kind::Items { .. } => "enderio:gui/40/basic_item_filter",
        Kind::Mod => "enderio:gui/40/mod_item_filter",
        Kind::Fluid => "enderio:gui/40/fluid_filter",
        Kind::Power | Kind::Existing => "enderio:gui/40/item_filter",
        Kind::Enchant { big: true } | Kind::Soul { big: true } => "enderio:gui/40/soul_filter_big",
        Kind::Enchant { .. } | Kind::Soul { .. } => "enderio:gui/40/soul_filter_normal",
    }
}

fn heading(host: &dyn ClientHost, k: Kind) -> String {
    let (key, e) = match k {
        Kind::Items { big: true, advanced: true, .. } => ("enderio.gui.big_advanced_item_filter", "Advanced Big Item Filter"),
        Kind::Items { big: true, .. } => ("enderio.gui.big_item_filter", "Big Item Filter"),
        Kind::Items { limited: true, .. } => ("enderio.gui.limited_item_filter", "Limited Item Filter"),
        Kind::Items { advanced: true, .. } => ("enderio.gui.advanced_item_filter", "Advanced Item Filter"),
        Kind::Items { .. } => ("enderio.gui.basic_item_filter", "Basic Item Filter"),
        Kind::Mod => ("enderio.gui.mod_item_filter", "Mod Item Filter"),
        Kind::Power => ("enderio.gui.power_item_filter", "Power Item Filter"),
        Kind::Existing => ("enderio.gui.existing_item_filter", "Existing Item Filter"),
        Kind::Fluid => ("enderio.gui.fluid_filter", "Basic Fluid Filter"),
        Kind::Enchant { big: true } => ("enderio.gui.enchantment_filter_big", "Big Enchantment Item Filter"),
        Kind::Enchant { .. } => ("enderio.gui.enchantment_filter_normal", "Enchantment Item Filter"),
        Kind::Soul { big: true } => ("enderio.gui.soul_filter_big", "Big Soul Item Filter"),
        Kind::Soul { .. } => ("enderio.gui.soul_filter_normal", "Soul Item Filter"),
    };
    ui::lang(host, key, e)
}

/// The existing filter's snapshot overlay is showing.
static SHOW: Mutex<bool> = Mutex::new(false);

pub(crate) fn reset_client() {
    *SHOW.lock().unwrap_or_else(|e| e.into_inner()) = false;
}

fn showing() -> bool {
    *SHOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// GuiButton: the vanilla button, its two halves, a grey label when disabled.
fn vanilla_button(draw: &mut dyn DrawContext, o: [f32; 2], b: &Btn, mouse: [f32; 2]) {
    let hover = b.enabled && ui::inside(b.r, mouse);
    let face = if !b.enabled { 0xFF5A_5A5A } else if hover { 0xFF7E_88BF } else { 0xFF6F_6F6F };
    ui::fill(draw, o, b.r, 0xFF00_0000);
    ui::fill(draw, o, [b.r[0] + 1.0, b.r[1] + 1.0, b.r[2] - 2.0, b.r[3] - 2.0], face);
    ui::fill(draw, o, [b.r[0] + 1.0, b.r[1] + 1.0, b.r[2] - 2.0, 1.0], if b.enabled { 0xFFAA_AAAA } else { 0xFF6A_6A6A });
    if let Some(s) = &b.label {
        let w = draw.text_width(s);
        let color = if !b.enabled { 0xFFA0_A0A0 } else if hover { 0xFFFF_FFA0 } else { 0xFFE0_E0E0 };
        ui::text(draw, s, o[0] + b.r[0] + (b.r[2] - w) / 2.0, o[1] + b.r[1] + (b.r[3] - 8.0) / 2.0, color, true);
    }
}

/// The filter screen for `stack` (the filter in the bundle's slot), at origin `o`.
pub(crate) fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, o: [f32; 2], stack: &ItemStack, sticky_ok: bool) {
    let Some(k) = kind(sid(stack)) else { return };
    let mouse = ui::mouse();
    ui::spr(draw, texture(k), o, [0.0, 0.0], [0.0, 0.0, W, H]);
    ui::text(draw, &heading(host, k), o[0] + 28.0, o[1] + 13.0, 0xFF40_4040, false);
    for b in buttons(host, stack, sticky_ok) {
        if let Some(ic) = b.icon {
            ui::button(draw, o, b.r, false, mouse);
            ui::icon(draw, o, [b.r[0], b.r[1]], ic, [16.0, 16.0], [16.0, 16.0]);
        } else {
            vanilla_button(draw, o, &b, mouse);
        }
    }
    match k {
        Kind::Items { slots, advanced, limited, .. } => {
            let it = read_items(host, stack, slots, advanced);
            for (x, y, n) in ghosts(k) {
                if let Some(s) = it.items.get(n).cloned().flatten() {
                    // setDisplayStdOverlay: the count only on a limited filter.
                    let shown = if limited { s } else { one_of(&s, 1) };
                    draw.item_stack(&shown, [o[0] + x, o[1] + y], 16.0);
                }
            }
        }
        Kind::Mod => {
            let (mods, _) = read_mods(stack);
            for (i, m) in mods.iter().enumerate() {
                if let Some(m) = m {
                    let mut s = m.clone();
                    while !s.is_empty() && draw.text_width(&s) > 90.0 {
                        s.pop();
                    }
                    ui::text(draw, &s, o[0] + 20.0 + 41.0, o[1] + 46.0 + 22.0 * i as f32 + 4.0, 0xFFFF_FFFF, true);
                }
            }
        }
        Kind::Fluid => {
            let (fluids, _) = read_fluids(stack);
            for (i, f) in fluids.iter().enumerate() {
                if let Some(f) = f {
                    // RenderUtil.renderGuiTank(f, 1000, 1000, x + 1, y + 1, 16, 16).
                    draw.fluid(f, [o[0] + 14.0 + 18.0 * i as f32, o[1] + 35.0], 16.0);
                }
            }
        }
        Kind::Enchant { big } | Kind::Soul { big } => {
            // The names white at the slot + (19, 4); the ghost stacks greyed by the background at 0.5.
            let names = pick_names(host, stack, k);
            let stacks = pick_stacks(stack, k);
            let limit = if big { 61.0 } else { 142.0 };
            for (x, y, n) in ghosts(k) {
                if let Some(Some(s)) = stacks.get(n) {
                    draw.item_stack(s, [o[0] + x, o[1] + y], 16.0);
                    ui::spr_alpha(draw, texture(k), o, [x, y], [x, y, 16.0, 16.0], 0.5);
                }
                if let Some(name) = names.get(n) {
                    let t = trim_name(draw, name, limit);
                    ui::text(draw, &t, o[0] + x + 19.0, o[1] + y + 4.0, 0xFFFF_FFFF, false);
                }
            }
        }
        Kind::Power | Kind::Existing => {}
    }
    for (x, y, _) in ghosts(k) {
        if ui::inside([x, y, 16.0, 16.0], mouse) {
            ui::fill(draw, o, [x, y, 16.0, 16.0], 0x80FF_FFFF);
        }
    }
    if k == Kind::Existing && showing() {
        // SnapshotOverlay: a black frame, a grey panel, the snapshot's items nine to a row.
        ui::fill(draw, o, [8.0, 8.0, W - 11.0 - 8.0, H - 11.0 - 8.0], 0xFF00_0000);
        ui::fill(draw, o, [10.0, 10.0, W - 15.0 - 10.0, H - 15.0 - 10.0], 0xFF99_9999);
        for (i, st) in read_existing(host, stack).snapshot.unwrap_or_default().iter().enumerate() {
            draw.item_stack(st, [o[0] + 15.0 + 20.0 * (i % 9) as f32, o[1] + 10.0 + 20.0 * (i / 9) as f32], 16.0);
        }
    }
}

/// A click at `at` (screen-local): the action to send, `Some(A_CLOSE)` for the arrow; None when nothing was hit; a
/// click the screen used up (the overlay, a disabled button) answers Some(-1).
pub(crate) fn press(host: &dyn ClientHost, stack: &ItemStack, sticky_ok: bool, at: [f32; 2], right: bool) -> Option<i32> {
    let k = kind(sid(stack))?;
    if k == Kind::Existing && showing() {
        reset_client();
        return Some(-1);
    }
    for (x, y, n) in ghosts(k) {
        if ui::inside([x, y, 16.0, 16.0], at) {
            return Some(n as i32 + if right { A_GHOST_RIGHT } else { A_GHOST_LEFT });
        }
    }
    for b in buttons(host, stack, sticky_ok) {
        if !ui::inside(b.r, at) {
            continue;
        }
        if !b.enabled {
            return Some(-1);
        }
        if b.action == A_SHOW {
            *SHOW.lock().unwrap_or_else(|e| e.into_inner()) = true;
            return Some(-1);
        }
        // CycleButton: the right button goes back.
        if b.action == A_DAMAGE_NEXT && right {
            return Some(A_DAMAGE_PREV);
        }
        return if right { Some(-1) } else { Some(b.action) };
    }
    None
}

/// The wheel at `at`: the action to send when it is over a ghost slot whose filter answers the wheel (a limited item
/// filter, the enchantment and soul filters going down); Some(-1) over a ghost slot that ignores it; None elsewhere.
/// Not here: the mod filter's slot shows its last item for 50 ticks (ModFilterGhostSlot.lastItem).
pub(crate) fn wheel_press(stack: &ItemStack, at: [f32; 2], up: bool) -> Option<i32> {
    let k = kind(sid(stack))?;
    let (_, _, n) = ghosts(k).into_iter().find(|(x, y, _)| ui::inside([*x, *y, 16.0, 16.0], at))?;
    let answers = match k {
        Kind::Items { limited, .. } => limited,
        Kind::Enchant { .. } | Kind::Soul { .. } => !up,
        _ => false,
    };
    Some(if answers { n as i32 + if up { A_WHEEL_UP } else { A_WHEEL_DOWN } } else { -1 })
}

/// A ghost slot's tooltip is its item's (name first, the rest grey); the buttons have theirs.
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, sticky_ok: bool, at: [f32; 2], lines: &mut Vec<String>) {
    let Some(k) = kind(sid(stack)) else { return };
    if let Some(n) = ghosts(k).into_iter().find(|(x, y, _)| ui::inside([*x, *y, 16.0, 16.0], at)).map(|g| g.2) {
        let shown = match k {
            Kind::Items { slots, advanced, .. } => read_items(host, stack, slots, advanced).items.get(n).cloned().flatten(),
            Kind::Enchant { .. } | Kind::Soul { .. } => pick_stacks(stack, k).get(n).cloned().flatten(),
            _ => None,
        };
        if let Some(s) = shown {
            let elems = ItemResource::of(&s).tooltip(host, false, false).unwrap_or_default();
            let mut i = 0;
            for e in elems {
                if let TooltipElement::Text(t, _) = e {
                    let t = host.text_string(&t);
                    lines.push(if i == 0 { t } else { format!("\u{a7}7{t}") });
                    i += 1;
                }
            }
            return;
        }
    }
    if k == Kind::Mod {
        for (x, y, _) in ghosts(k) {
            if ui::inside([x, y, 16.0, 16.0], at) {
                lines.push(ui::lang(host, "enderio.gui.mod.item_filter.slot", "Input Slot"));
                return;
            }
        }
    }
    if let Some(b) = buttons(host, stack, sticky_ok).into_iter().find(|b| ui::inside(b.r, at)) {
        lines.extend(b.tip);
    }
}

// ---- A filter opened from the hand (ItemBasicItemFilter.onItemRightClick and the other filters' with Shift held,
// ContainerFilter without a block, PacketHeldFilterUpdate)
//
// A blockless mod menu (`enderio:filter`, data/enderio/sunrise/menu/filter.json) shows the filter's screen for the
// stack in the hand it was opened with. Every edit is a menu button the server checks: the session is the player's,
// the hand still holds a filter of the same item, the action is one of the screen's; then `edit` makes the new stack
// and it replaces the one in that hand. The held slot can't be clicked while the screen is open (ContainerFilter.slotClick
// with no tile). Without a block there is no inventory for the existing filter's snapshot and no sticky mode
// (filterIndex is the hand, never the output filter's 2), as in Java (the snapshot packet finds no filter container).

/// The hand-opened filter menu's type.
pub(crate) const HAND_MENU: &str = "enderio:filter";
/// A press the screen used up; the server ignores it.
const HAND_NOOP: i32 = 999;

/// Every filter item with a screen of its own in Java (the signal filters have none from the hand).
pub(crate) fn hand_items() -> Vec<&'static str> {
    ITEM_FILTER_ITEMS.iter().copied().chain([FLUID_FILTER]).collect()
}

struct HandSession {
    hand: Hand,
    item: &'static str,
    /// The locked inventory slot (the main hand's selected hotbar slot), None for the off hand.
    slot: Option<usize>,
    window: Option<i32>,
}

static HAND: Mutex<Option<HashMap<u128, HandSession>>> = Mutex::new(None);
/// The client's opening hand and locked slot (from the menu's extra bytes).
static CLIENT_HAND: Mutex<Option<(Hand, Option<usize>)>> = Mutex::new(None);

fn hand_sessions<T>(f: impl FnOnce(&mut HashMap<u128, HandSession>) -> T) -> T {
    f(HAND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

fn hand_stack(host: &dyn Host, player: PlayerRef, hand: Hand) -> Option<ItemStack> {
    LivingRef::new(player.entity()).with_hand_item(host, hand, |s| s.project()).flatten()
}

pub(crate) struct FilterItem;
pub(crate) struct FilterMenu;

/// The filter items' use and the hand menu's Part and screen.
pub(crate) fn register_hand(r: &mut dyn Registrar) {
    for id in hand_items() {
        let k = r.item_key(id);
        r.item_part(k, FilterItem);
    }
    r.menu_part(HAND_MENU, FilterMenu);
    let _ = r.register_menu_screen(HAND_MENU, std::sync::Arc::new(hand_screen));
}

/// openGui from the item: the menu for the filter in `hand`.
fn open_hand(host: &mut dyn ServerHost, player: u128, hand: Hand) {
    let Some(p) = host.player(player) else { return };
    let Some(stack) = hand_stack(&*host, p, hand) else { return };
    let Some(item) = hand_items().into_iter().find(|i| *i == sid(&stack)) else { return };
    let Some(key) = host.menu_keys().into_iter().find(|k| k.id(&*host).is_some_and(|n| n.as_str() == HAND_MENU)) else { return };
    let slot = match hand {
        Hand::Main => p.selected_slot(&*host),
        Hand::Off => None,
    };
    let title = Text::translate(format!("item.{}", item.replacen(':', ".", 1)), Vec::new());
    let mut request = ModMenuOpen::new(key, title);
    request.opening_hand = Some(hand);
    let mut extra = vec![u8::from(hand == Hand::Off)];
    extra.extend(slot.map_or(u32::MAX, |s| s as u32).to_le_bytes());
    request.extra = extra;
    hand_sessions(|m| m.insert(player, HandSession { hand, item, slot, window: None }));
    match p.open_mod_menu(host, request) {
        Ok(Some(menu)) => {
            let window = menu.container_id(&*host).filter(|w| *w >= 0);
            hand_sessions(|m| {
                if let Some(s) = m.get_mut(&player) {
                    s.window = window;
                }
            });
        }
        _ => {
            hand_sessions(|m| m.remove(&player));
        }
    }
}

/// The player's open menu, if it is this session's.
fn hand_menu(host: &dyn Host, player: u128) -> Option<MenuRef> {
    let menu = host.player(player)?.container_menu(host)?;
    if menu.kind(host).flatten().as_deref() != Some(HAND_MENU) {
        return None;
    }
    let id = menu.container_id(host)?;
    let w = hand_sessions(|m| m.get(&player).map(|s| s.window))?;
    w.is_none_or(|w| w == id).then_some(menu)
}

fn close_hand(host: &mut dyn ServerHost, player: u128) {
    if let Some(menu) = hand_menu(&*host, player) {
        let _ = menu.close_container(host);
    }
    hand_sessions(|m| m.remove(&player));
}

/// The server's answer to a button of the hand menu.
fn hand_button(host: &mut dyn ServerHost, player: u128, id: i32, carried: Option<&ItemStack>) {
    if id == HAND_NOOP || !(0..200).contains(&id) {
        return;
    }
    let Some((hand, item)) = hand_sessions(|m| m.get(&player).map(|s| (s.hand, s.item))) else { return };
    if hand_menu(&*host, player).is_none() {
        return;
    }
    let Some(p) = host.player(player) else { return };
    // The filter moved or changed: the screen has nothing to edit (ItemMenuHost's check).
    let Some(held) = hand_stack(&*host, p, hand).filter(|s| sid(s) == item) else {
        close_hand(host, player);
        return;
    };
    if id == A_CLOSE {
        close_hand(host, player);
        return;
    }
    if matches!(id, A_SNAP_SET | A_SNAP_CLEAR | A_SNAP_MERGE | A_STICKY) {
        return;
    }
    let carried_fluid = carried.and_then(|_| {
        let place = ItemPlace::PlayerCursor { menu: p.container_menu(&*host)? };
        let cap = place.capability(host, &ITEM_FLUIDS)?;
        let r = (0..cap.size(host)).find_map(|j| (cap.amount(host, j) > 0).then(|| cap.resource(host, j)).flatten())?;
        super::fluids::id_of(&*host, &r)
    });
    let cx = Ctx { carried, sticky_ok: false, carried_fluid, inventory: Vec::new() };
    if let Some(next) = edit(&*host, &held, id, &cx) {
        let _ = LivingRef::new(p.entity()).set_hand_item(host, hand, Some(next));
    }
}

#[mod_api::sunrise_part]
impl ItemPart for FilterItem {
    /// Shift + use: the filter's screen (any other use passes on).
    fn use_item(&self, side: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match side {
            HostSide::Server(host) => {
                let p = host.player(event.player)?;
                if !sneaking(&*host, p) {
                    return None;
                }
                open_hand(host, event.player, event.hand);
                Some(InteractionResult::Success)
            }
            HostSide::Client(host) => {
                let p = host.local_player()?;
                sneaking(&*host, p).then_some(InteractionResult::Success)
            }
        }
    }
}

#[mod_api::sunrise_part]
impl MenuPart for FilterMenu {
    /// Every id reaches `menu_button`, which checks it against the session.
    fn menu_button_valid(&self, _host: &dyn Host, _event: &mut MenuButtonValidEvent<'_>) -> Flow {
        Flow::Cancel
    }

    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        let (player, id) = (event.context.player, event.context.id);
        let carried = event.carried.clone();
        hand_button(event.subject.host(), player, id, carried.as_ref());
    }

    fn menu_removed(&self, _host: &mut dyn ServerHost, event: &mut MenuRemovedEvent<'_>) {
        hand_sessions(|m| {
            if m.get(&event.uuid).is_some_and(|s| s.window.is_none_or(|w| w == event.window)) {
                m.remove(&event.uuid);
            }
        });
    }

    fn menu_slot_rules(&self, _host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        match event.container {
            MenuContainer::Player => {
                let locked = match event.context.player {
                    Some(p) if hand_sessions(|m| m.contains_key(&p)) => hand_sessions(|m| m.get(&p).and_then(|s| s.slot)),
                    _ => CLIENT_HAND.lock().unwrap_or_else(|e| e.into_inner()).and_then(|(_, s)| s),
                };
                if locked == Some(event.slot) {
                    event.may_place = false;
                    event.may_pickup = false;
                }
            }
            MenuContainer::Main => {
                event.may_place = false;
                event.may_pickup = false;
            }
            _ => {}
        }
    }

    fn menu_still_valid(&self, _cx: &dyn LoopContext, event: &mut MenuStillValidEvent<'_>) {
        event.valid = hand_sessions(|m| m.contains_key(&event.player));
    }
}

/// The client's stack in the menu's hand.
fn client_stack(host: &dyn ClientHost) -> Option<ItemStack> {
    let (hand, _) = (*CLIENT_HAND.lock().unwrap_or_else(|e| e.into_inner()))?;
    hand_stack(host, host.local_player()?, hand)
}

fn hand_screen(_host: &dyn ClientHost, open: MenuScreenOpen<'_>) -> Option<MenuScreen> {
    if open.menu != HAND_MENU {
        return None;
    }
    let hand = if open.extra.first() == Some(&1) { Hand::Off } else { Hand::Main };
    let slot = open.extra.get(1..5).and_then(|b| <[u8; 4]>::try_from(b).ok()).map(u32::from_le_bytes).filter(|s| *s != u32::MAX).map(|s| s as usize);
    *CLIENT_HAND.lock().unwrap_or_else(|e| e.into_inner()) = Some((hand, slot));
    reset_client();
    let layout = MenuScreenLayout {
        width: W,
        height: H,
        slots: vec![None],
        inventory_y: INV[1],
        inventory_x: INV[0],
        own_labels: true,
        own_background: true,
        ..MenuScreenLayout::default()
    };
    Some(
        MenuScreen::new(layout)
            .with_draw(|host, frame, d| {
                ui::set_mouse(frame.at);
                if let Some(s) = client_stack(host) {
                    draw(host, d, frame.origin, &s, false);
                }
            })
            .with_click(|host, frame, right| {
                let s = client_stack(host)?;
                match press(host, &s, false, frame.at, right) {
                    Some(a) if a >= 0 => Some(a),
                    Some(_) => Some(HAND_NOOP),
                    None => None,
                }
            })
            .with_tooltip(|host, frame, _slot, lines| {
                let Some(s) = client_stack(host) else { return };
                let mut out = Vec::new();
                tooltip(host, &s, false, frame.at, &mut out);
                crate::util::push_legacy_lines(lines, out);
            }),
    )
}

/// The wheel over the hand screen's ghost slots (GuiContainerBase.mouseWheel); true when it was used.
pub(crate) fn hand_scrolled(host: &dyn ClientHost, by: f64) -> bool {
    if by == 0.0 {
        return false;
    }
    let open = host.local_player().and_then(|p| p.container_menu(host)).and_then(|m| m.kind(host)).flatten();
    if open.as_deref() != Some(HAND_MENU) {
        return false;
    }
    let Some(s) = client_stack(host) else { return false };
    match wheel_press(&s, ui::mouse(), by > 0.0) {
        Some(a) if a >= 0 => ui::send_button(a),
        Some(_) => {}
        None => return false,
    }
    true
}

/// FilterRegistry.isFilterSet: the stack carries a `filter` compound.
pub(crate) fn is_set(stack: &ItemStack) -> bool {
    filter_tag(stack).is_some()
}

/// The filters' tooltip (func_77624_a) with Shift held (showAdvancedTooltips): "Configured" and how to clear it.
pub(crate) fn item_tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    if !hand_items().contains(&sid(stack)) || !is_set(stack) {
        return;
    }
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    if !shift {
        return;
    }
    for (k, e) in [
        ("enderio.item_item_filter_upgrade.configured", "%sConfigured"),
        ("enderio.item_item_filter_upgrade.clear_config_method", "%sPlace in crafting grid to clear"),
    ] {
        let line = ui::lang(host, k, e).replacen("%s", "\u{a7}o", 1);
        lines.push((crate::util::legacy_text(&line), u32::MAX));
    }
}

#[cfg(test)]
mod hand_tests {
    use super::*;

    #[test]
    fn hand_filters() {
        let items = hand_items();
        assert_eq!(items.len(), 13);
        assert!(items.iter().all(|i| kind(i).is_some()));
        assert!(items.contains(&FLUID_FILTER) && items.contains(&MOD_FILTER));
    }
}
