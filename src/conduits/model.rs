//! The conduit types, one conduit as the bundle's block entity keeps it (Java's field names), the bundle's geometry
//! (ConduitGeometryUtil, TileConduitBundle's components) and the Yeta wrench's display modes.

use crate::config::{self, k};
use crate::util::*;
use mod_api::*;

pub(crate) const BUNDLE: &str = "enderio:conduit_bundle";
/// The bundle while a hardened facade is on it: the same block entity, 10 x the explosion resistance.
pub(crate) const BUNDLE_HARDENED: &str = "enderio:conduit_bundle_hardened";

/// Either bundle block.
pub(crate) fn is_bundle_id(id: &str) -> bool {
    id == BUNDLE || id == BUNDLE_HARDENED
}
pub(crate) const WRENCH: &str = "enderio:yeta_wrench";
pub(crate) const PROBE: &str = "enderio:conduit_probe";
/// TileConduitBundle.addConduit.
pub(crate) const MAX_CONDUITS: usize = 9;
pub(crate) const DIR_NAMES: [&str; 6] = ["DOWN", "UP", "NORTH", "SOUTH", "WEST", "EAST"];
pub(crate) const PROP_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Base {
    Item,
    Fluid,
    Energy,
    Redstone,
    /// The inventory panel's data conduit (invpanel's DataConduit, `conduits/data.rs`).
    Data,
    /// The Applied Energistics ME conduit (conduit.me's MEConduit, `conduits/me.rs`): normal and dense.
    Me,
}

impl Base {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Base::Item => "item",
            Base::Fluid => "fluid",
            Base::Energy => "energy",
            Base::Redstone => "redstone",
            Base::Data => "data",
            Base::Me => "me",
        }
    }
    /// The base interface's simple name (ConduitDisplayMode names, the probe's copy tags).
    pub(crate) fn java(self) -> &'static str {
        match self {
            Base::Item => "IItemConduit",
            Base::Fluid => "ILiquidConduit",
            Base::Energy => "IPowerConduit",
            Base::Redstone => "IRedstoneConduit",
            Base::Data => "IDataConduit",
            Base::Me => "IMEConduit",
        }
    }
    /// Offsets.registerOffsets: (none, X, Y, Z) as Offset vectors.
    fn offsets(self) -> [[i32; 3]; 4] {
        const E: [i32; 3] = [1, 0, 0];
        const W: [i32; 3] = [-1, 0, 0];
        const U: [i32; 3] = [0, 1, 0];
        const D: [i32; 3] = [0, -1, 0];
        const S: [i32; 3] = [0, 0, 1];
        const N: [i32; 3] = [0, 0, -1];
        match self {
            Base::Item => [E, S, E, E],
            Base::Fluid => [W, N, W, W],
            Base::Energy => [D, D, S, D],
            Base::Redstone => [U, U, N, U],
            // ItemDataConduit: Offset.NONE on every axis.
            Base::Data => [[0, 0, 0]; 4],
            // ItemMEConduit: setOffsets(EAST_UP, SOUTH_UP, NORTH_EAST, EAST_UP).
            Base::Me => [[1, 1, 0], [0, 1, 1], [1, 0, -1], [1, 1, 0]],
        }
    }
}

#[derive(Debug)]
pub(crate) struct Def {
    pub item: &'static str,
    pub base: Base,
    pub tier: usize,
}

/// The conduit items; `tier` is the subtype (energy 0/1/2, fluid normal / pressurized / ender, ME normal / dense).
pub(crate) static DEFS: [Def; 11] = [
    Def { item: "enderio:item_conduit", base: Base::Item, tier: 0 },
    Def { item: "enderio:fluid_conduit", base: Base::Fluid, tier: 0 },
    Def { item: "enderio:pressurized_fluid_conduit", base: Base::Fluid, tier: 1 },
    Def { item: "enderio:ender_fluid_conduit", base: Base::Fluid, tier: 2 },
    Def { item: "enderio:energy_conduit", base: Base::Energy, tier: 0 },
    Def { item: "enderio:enhanced_energy_conduit", base: Base::Energy, tier: 1 },
    Def { item: "enderio:ender_energy_conduit", base: Base::Energy, tier: 2 },
    Def { item: "enderio:redstone_conduit", base: Base::Redstone, tier: 0 },
    Def { item: "enderio:data_conduit", base: Base::Data, tier: 0 },
    // item_me_conduit meta 0 and 1 (isDense), as the later Ender IO names them.
    Def { item: "enderio:me_conduit", base: Base::Me, tier: 0 },
    Def { item: "enderio:dense_me_conduit", base: Base::Me, tier: 1 },
];

pub(crate) fn def_of(item: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.item == item)
}

/// ConduitConfig: tier1/2/3_maxIO of the energy conduits, µI/t, and each conduit's buffer.
pub(crate) fn energy_max_io(tier: usize) -> i32 {
    use crate::config::{self, k};
    config::i32([k::ENERGY_TIER1_MAX_IO, k::ENERGY_TIER2_MAX_IO, k::ENERGY_TIER3_MAX_IO][tier.min(2)])
}

// ---- ConnectionMode: IN_OUT, INPUT, OUTPUT, DISABLED, NOT_SET

pub(crate) const IN_OUT: u8 = 0;
pub(crate) const INPUT: u8 = 1;
pub(crate) const OUTPUT: u8 = 2;
pub(crate) const DISABLED: u8 = 3;
pub(crate) const NOT_SET: u8 = 4;

pub(crate) fn accepts_input(m: u8) -> bool {
    m == IN_OUT || m == INPUT
}
pub(crate) fn accepts_output(m: u8) -> bool {
    m == IN_OUT || m == OUTPUT
}

/// AbstractConduit.getNextConnectionMode: NOT_SET is skipped.
pub(crate) fn next_mode(m: u8) -> u8 {
    let n = (m + 1) % 5;
    if n == NOT_SET { IN_OUT } else { n }
}

pub(crate) fn default_mode(base: Base) -> u8 {
    match base {
        Base::Item => INPUT,
        Base::Redstone => OUTPUT,
        _ => IN_OUT,
    }
}

// RedstoneControlMode: IGNORE, ON, OFF, NEVER. DyeColor: BLACK, RED, GREEN, ... WHITE.
pub(crate) const RS_IGNORE: i32 = 0;
pub(crate) const RS_NEVER: i32 = 3;
pub(crate) const RED: i32 = 1;
pub(crate) const GREEN: i32 = 2;

/// ItemDye.DYE_COLORS (1.12), by DyeColor ordinal.
pub(crate) const DYE_COLORS: [u32; 16] = [
    1_973_019, 11_743_532, 3_887_386, 5_320_730, 2_437_522, 8_073_150, 2_651_799, 11_250_603, 4_408_131, 14_188_952,
    4_312_372, 14_602_026, 6_719_955, 12_801_229, 15_435_844, 15_790_320,
];

/// The 26.3 dyes by DyeColor ordinal (silver is light gray).
const DYE_ITEMS: [&str; 16] = [
    "minecraft:black_dye", "minecraft:red_dye", "minecraft:green_dye", "minecraft:brown_dye", "minecraft:blue_dye",
    "minecraft:purple_dye", "minecraft:cyan_dye", "minecraft:light_gray_dye", "minecraft:gray_dye", "minecraft:pink_dye",
    "minecraft:lime_dye", "minecraft:yellow_dye", "minecraft:light_blue_dye", "minecraft:magenta_dye",
    "minecraft:orange_dye", "minecraft:white_dye",
];

/// DyeColor.getColorFromDye.
pub(crate) fn dye_of(stack: &ItemStack) -> Option<i32> {
    let id = sid(stack);
    DYE_ITEMS.iter().position(|d| *d == id).map(|i| i as i32)
}

pub(crate) const COLOR_NAMES: [&str; 16] = [
    "black", "red", "green", "brown", "blue", "purple", "cyan", "silver", "gray", "pink", "lime", "yellow", "lightBlue",
    "magenta", "orange", "white",
];

pub(crate) const SPEED_UPGRADE: &str = "enderio:extract_speed_upgrade";
pub(crate) const SPEED_DOWNGRADE: &str = "enderio:extract_speed_downgrade";

// ---- One conduit

#[derive(Clone, Debug)]
pub(crate) struct Conduit {
    pub def: &'static Def,
    pub conns: u8,
    pub ext: u8,
    pub modes: [Option<u8>; 6],
    /// The type's own fields (energyStoredRF, pRsMode.<DIR>...), as Java names them.
    pub nbt: Compound,
}

impl Conduit {
    pub(crate) fn new(def: &'static Def) -> Self {
        Conduit { def, conns: 0, ext: 0, modes: [None; 6], nbt: Compound::new() }
    }
    pub(crate) fn mode(&self, d: usize) -> u8 {
        self.modes[d].unwrap_or(default_mode(self.def.base))
    }
    pub(crate) fn set_mode(&mut self, d: usize, m: u8) {
        self.modes[d] = if m == default_mode(self.def.base) { None } else { Some(m) };
    }
    pub(crate) fn has_conn(&self, d: usize) -> bool {
        self.conns & (1 << d) != 0
    }
    pub(crate) fn has_ext(&self, d: usize) -> bool {
        self.ext & (1 << d) != 0
    }
    pub(crate) fn connected(&self, d: usize) -> bool {
        self.has_conn(d) || self.has_ext(d)
    }
    pub(crate) fn has_connections(&self) -> bool {
        self.conns != 0 || self.ext != 0
    }
    /// getExtractionRedstoneMode: energy IGNORE, items and fluids NEVER by default.
    pub(crate) fn rs_mode(&self, d: usize) -> i32 {
        let key = if self.def.base == Base::Energy { "pRsMode." } else { "extRM." };
        let default = if self.def.base == Base::Energy { RS_IGNORE } else { RS_NEVER };
        gi(&self.nbt, &format!("{key}{}", DIR_NAMES[d]), default).clamp(0, 3)
    }
    pub(crate) fn rs_color(&self, d: usize) -> i32 {
        let key = if self.def.base == Base::Energy { "pRsCol." } else { "extSC." };
        gi(&self.nbt, &format!("{key}{}", DIR_NAMES[d]), RED).clamp(0, 15)
    }
    pub(crate) fn set_short(&mut self, key: &str, v: i32) {
        self.nbt.insert(js(key), Tag::Short(v as i16));
    }
    pub(crate) fn set_rs_color(&mut self, d: usize, c: i32) {
        let key = if self.def.base == Base::Energy { "pRsCol." } else { "extSC." };
        self.set_short(&format!("{key}{}", DIR_NAMES[d]), c);
    }
    pub(crate) fn energy(&self) -> i32 {
        gi(&self.nbt, "energyStoredRF", 0)
    }
    /// functionUpgrades.<DIR>, inputFilterUpgrades.<DIR>, outputFilterUpgrades.<DIR>.
    pub(crate) fn stack(&self, _host: &dyn Host, key: &str, d: usize) -> Option<ItemStack> {
        self.stack_raw(key, d)
    }
    pub(crate) fn stack_raw(&self, key: &str, d: usize) -> Option<ItemStack> {
        match self.nbt.get(&js(&format!("{key}.{}", DIR_NAMES[d]))) {
            Some(Tag::Compound(c)) => nbt_stack(c),
            _ => None,
        }
    }
    pub(crate) fn set_stack(&mut self, _host: &dyn Host, key: &str, d: usize, s: Option<&ItemStack>) {
        let k = js(&format!("{key}.{}", DIR_NAMES[d]));
        match s {
            Some(s) => {
                self.nbt.insert(k, Tag::Compound(stack_nbt(s)));
            }
            None => {
                self.nbt.remove(&k);
            }
        }
    }
    pub(crate) fn dir_i(&self, key: &str, d: usize, default: i32) -> i32 {
        gi(&self.nbt, &format!("{key}.{}", DIR_NAMES[d]), default)
    }
    pub(crate) fn set_dir_i(&mut self, key: &str, d: usize, v: i32) {
        si(&mut self.nbt, &format!("{key}.{}", DIR_NAMES[d]), v);
    }
    pub(crate) fn in_color(&self, d: usize) -> i32 {
        self.dir_i("inSC", d, GREEN).clamp(0, 15)
    }
    pub(crate) fn out_color(&self, d: usize) -> i32 {
        self.dir_i("outSC", d, GREEN).clamp(0, 15)
    }
    pub(crate) fn self_feed(&self, d: usize) -> bool {
        self.dir_i("selfFeed", d, 0) != 0
    }
    pub(crate) fn round_robin(&self, d: usize) -> bool {
        self.dir_i("roundRobin", d, 0) != 0
    }
    pub(crate) fn priority(&self, d: usize) -> i32 {
        self.dir_i("priority", d, 0)
    }
    /// getMaximumExtracted: 4; speed upgrades 4 + 4 x min(n, 15); downgrades n.
    pub(crate) fn max_extracted(&self, host: &dyn Host, d: usize) -> i32 {
        match self.stack(host, "functionUpgrades", d) {
            Some(s) if sid(&s) == SPEED_UPGRADE => 4 + 4 * (s.count() as i32).min(15),
            Some(s) if sid(&s) == SPEED_DOWNGRADE => s.count() as i32,
            _ => 4,
        }
    }
    /// EnderLiquidConduit.getExtractSpeedMultiplier: 1; speed upgrades 1 + min(n, 15); downgrades 0.25 x n.
    pub(crate) fn fluid_speed(&self, host: &dyn Host, d: usize) -> f32 {
        match self.stack(host, "functionUpgrades", d) {
            Some(s) if sid(&s) == SPEED_UPGRADE => 1.0 + (s.count() as f32).min(15.0),
            Some(s) if sid(&s) == SPEED_DOWNGRADE => 0.25 * s.count() as f32,
            _ => 1.0,
        }
    }
    /// ConduitTank, kept as `tank` {FluidName, Amount}.
    pub(crate) fn tank(&self) -> (Option<String>, i32) {
        match gc(&self.nbt, "tank") {
            Some(t) => (gs(t, "FluidName").filter(|s| !s.is_empty()), gi(t, "Amount", 0).max(0)),
            None => (None, 0),
        }
    }
    pub(crate) fn set_tank(&mut self, fluid: Option<&str>, amount: i32) {
        let mut t = Compound::new();
        if let Some(f) = fluid.filter(|_| amount > 0) {
            ss(&mut t, "FluidName", f);
            si(&mut t, "Amount", amount);
        }
        self.nbt.insert(js("tank"), Tag::Compound(t));
    }
    pub(crate) fn fluid_locked(&self) -> bool {
        gi(&self.nbt, "fluidLocked", 0) != 0
    }
    /// LiquidConduit.updateTank: 250 mB per connection.
    pub(crate) fn tank_capacity(&self) -> i32 {
        250 * (self.conns.count_ones() + self.ext.count_ones()) as i32
    }
    /// forceConnectionMode: a face the wrench set, whatever the neighbour is.
    pub(crate) fn forced(&self, d: usize) -> Option<u8> {
        let v = gi(&self.nbt, &format!("forcedConnection.{}", DIR_NAMES[d]), -1);
        (0..=4).contains(&v).then_some(v as u8)
    }
    pub(crate) fn force(&mut self, d: usize, m: u8) {
        let k = format!("forcedConnection.{}", DIR_NAMES[d]);
        if m == NOT_SET {
            self.nbt.remove(&js(&k));
        } else {
            si(&mut self.nbt, &k, i32::from(m));
        }
        self.set_mode(d, if m == NOT_SET { OUTPUT } else { m });
    }
    pub(crate) fn rs_input_color(&self, d: usize) -> i32 {
        self.dir_i("inputSignalColor", d, RED).clamp(0, 15)
    }
    pub(crate) fn rs_output_color(&self, d: usize) -> i32 {
        self.dir_i("outputSignalColor", d, GREEN).clamp(0, 15)
    }
    pub(crate) fn rs_strong(&self, d: usize) -> bool {
        self.dir_i("signalStrong", d, 0) != 0
    }
    /// The conduit's item and what rides on it (getDrops: ItemConduit's function upgrades and filters too).
    pub(crate) fn drops(&self, _host: &dyn Host) -> Vec<ItemStack> {
        self.drops_raw()
    }
    pub(crate) fn drops_raw(&self) -> Vec<ItemStack> {
        let mut out: Vec<ItemStack> = new_stack(self.def.item, 1).into_iter().collect();
        for key in ["functionUpgrades", "inputFilterUpgrades", "outputFilterUpgrades"] {
            for d in 0..6 {
                out.extend(self.stack_raw(key, d));
            }
        }
        out
    }
}

/// A stack as the conduit keeps it ({id, count, components}, the 26.x item codec's shape), made and read without a
/// host (a removed bundle's drops are worked out where none is lent).
pub(crate) fn stack_nbt(s: &ItemStack) -> Compound {
    let mut c = Compound::new();
    ss(&mut c, "id", sid(s));
    si(&mut c, "count", s.count() as i32);
    if let Some(comp) = s.components() {
        c.insert(js("components"), Tag::Compound(Compound::from(comp)));
    }
    c
}

pub(crate) fn nbt_stack(c: &Compound) -> Option<ItemStack> {
    let mut s = new_stack(&gs(c, "id")?, gi(c, "count", 1).max(1) as u32)?;
    if let Some(comp) = gc(c, "components") {
        let _ = s.set_components(comp.clone());
    }
    Some(s)
}

fn dirs_of(c: &Compound, key: &str) -> u8 {
    match c.get(&js(key)) {
        Some(Tag::IntArray(a)) => a.iter().filter(|d| (0..6).contains(*d)).fold(0, |m, d| m | (1 << d)),
        _ => 0,
    }
}

fn dirs_tag(m: u8) -> Tag {
    Tag::IntArray((0..6).filter(|d| m & (1 << d) != 0).collect::<Vec<i32>>().into())
}

/// The bundle's conduits, from its compound (the server's, or what the client was sent).
pub(crate) fn load(nbt: &Compound) -> Vec<Conduit> {
    let mut out = Vec::new();
    for t in glist(nbt, "conduits") {
        let Tag::Compound(c) = t else { continue };
        let Some(item) = gs(c, "item") else { continue };
        let Some(def) = def_of(&item) else { continue };
        let mut modes = [None; 6];
        let b = gba(c, "conModes");
        if b.len() == 6 {
            for d in 0..6 {
                let m = b[d].min(NOT_SET);
                modes[d] = (m != default_mode(def.base)).then_some(m);
            }
        }
        let mut rest = c.clone();
        for k in ["item", "connections", "externalConnections", "conModes"] {
            rest.remove(&js(k));
        }
        out.push(Conduit { def, conns: dirs_of(c, "connections"), ext: dirs_of(c, "externalConnections"), modes, nbt: rest });
    }
    out
}

pub(crate) fn save(conduits: &[Conduit], nbt: &mut Compound) {
    nbt.insert(js("conduits"), conduits_tag(conduits));
}

pub(crate) fn conduits_tag(conduits: &[Conduit]) -> Tag {
    let mut list = Vec::new();
    for c in conduits {
        let mut t = c.nbt.clone();
        t.insert(js("item"), Tag::String(js(c.def.item)));
        t.insert(js("connections"), dirs_tag(c.conns));
        t.insert(js("externalConnections"), dirs_tag(c.ext));
        if c.modes.iter().any(Option::is_some) {
            t.insert(js("conModes"), Tag::ByteArray((0..6).map(|d| c.mode(d)).collect::<Vec<u8>>().into()));
        }
        list.push(Tag::Compound(t));
    }
    Tag::List(list.into())
}

pub(crate) fn find(b: &[Conduit], base: Base) -> Option<usize> {
    b.iter().position(|c| c.def.base == base)
}

// ---- Geometry (ConduitGeometryUtil, conduitPixels = 3)

/// ConduitGeometryUtil.WIDTH: `personal.conduitPixels` (3) sixteenths of a block; HWIDTH its half.
pub(crate) fn width() -> f32 {
    config::f32(k::PERSONAL_CONDUIT_PIXELS) / 16.0
}
pub(crate) fn hwidth() -> f32 {
    width() / 2.0
}
pub(crate) type Bb = [f32; 6];

pub(crate) fn core_bb() -> Bb {
    let h = hwidth();
    [0.5 - h, 0.5 - h, 0.5 - h, 0.5 + h, 0.5 + h, 0.5 + h]
}

pub(crate) fn dir_vec(d: usize) -> [f32; 3] {
    let s = step([0, 0, 0], d);
    [s[0] as f32, s[1] as f32, s[2] as f32]
}

pub(crate) fn translate(b: Bb, t: [f32; 3]) -> Bb {
    [b[0] + t[0], b[1] + t[1], b[2] + t[2], b[3] + t[0], b[4] + t[1], b[5] + t[2]]
}

/// BoundingBox.scale: about the box's own centre.
pub(crate) fn scale(b: Bb, s: [f32; 3]) -> Bb {
    let w = (b[3] - b[0]) * (1.0 - s[0]) / 2.0;
    let h = (b[4] - b[1]) * (1.0 - s[1]) / 2.0;
    let dd = (b[5] - b[2]) * (1.0 - s[2]) / 2.0;
    [b[0] + w, b[1] + h, b[2] + dd, b[3] - w, b[4] - h, b[5] - dd]
}

pub(crate) fn expand(b: Bb, e: [f32; 3]) -> Bb {
    [b[0] - e[0], b[1] - e[1], b[2] - e[2], b[3] + e[0], b[4] + e[1], b[5] + e[2]]
}

pub(crate) fn union(a: Bb, b: Bb) -> Bb {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2]), a[3].max(b[3]), a[4].max(b[4]), a[5].max(b[5])]
}

/// BoundingBox.intersects: strictly overlapping.
fn intersects(a: Bb, b: Bb) -> bool {
    b[3] > a[0] && b[0] < a[3] && b[4] > a[1] && b[1] < a[4] && b[5] > a[2] && b[2] < a[5]
}

pub(crate) fn contains(a: Bb, b: Bb) -> bool {
    a[0] <= b[0] && a[1] <= b[1] && a[2] <= b[2] && a[3] >= b[3] && a[4] >= b[4] && a[5] >= b[5]
}

fn volume(b: Bb) -> f32 {
    (b[3] - b[0]) * (b[4] - b[1]) * (b[5] - b[2])
}

fn axis_of(d: Option<usize>) -> usize {
    match d {
        None => 0,
        Some(4 | 5) => 1,
        Some(0 | 1) => 2,
        Some(_) => 3,
    }
}

/// TileConduitBundle.getOffset: none while fewer than two conduits use that direction (all of them for none).
pub(crate) fn offset(b: &[Conduit], base: Base, d: Option<usize>) -> [f32; 3] {
    let count = match d {
        None => b.len(),
        Some(d) => b.iter().filter(|c| c.connected(d)).count(),
    };
    if count < 2 {
        return [0.0; 3];
    }
    let o = base.offsets()[axis_of(d)];
    let w = width();
    [o[0] as f32 * w, o[1] as f32 * w, o[2] as f32 * w]
}

/// createConduitBounds: the core stretched to the face in `d` (none: the core), moved by `off`, clamped to the block.
pub(crate) fn arm_bb(d: Option<usize>, off: [f32; 3]) -> Bb {
    let c = core_bb();
    let mut b = c;
    if let Some(d) = d {
        match d {
            4 => {
                b[0] = 0.0;
                b[3] = c[0];
            }
            5 => {
                b[0] = c[3];
                b[3] = 1.0;
            }
            0 => {
                b[1] = 0.0;
                b[4] = c[1];
            }
            1 => {
                b[1] = c[4];
                b[4] = 1.0;
            }
            2 => {
                b[2] = 0.0;
                b[5] = c[2];
            }
            _ => {
                b[2] = c[5];
                b[5] = 1.0;
            }
        }
    }
    let t = translate(b, off);
    t.map(|v| v.clamp(0.0, 1.0))
}

/// createBoundsForConnectionController: the core 0.8 across and 0.5 along the arm, towards the face.
pub(crate) fn controller_bb(d: usize, off: [f32; 3]) -> Bb {
    let v = dir_vec(d);
    let s = [0.8 * (1.0 - (v[0] * 0.5).abs()), 0.8 * (1.0 - (v[1] * 0.5).abs()), 0.8 * (1.0 - (v[2] * 0.5).abs())];
    let b = scale(core_bb(), s);
    let size = (b[3] - b[0]).min(b[4] - b[1]).min(b[5] - b[2]).max(0.075);
    let m = 0.5 - size * 1.2;
    translate(translate(b, [v[0] * m, v[1] * m, v[2] * m]), off)
}

/// The external connector's two plates (createExternalConnector, width min(0.125 + 3 x WIDTH, 1), depth 0.05).
pub(crate) fn external_bbs(d: usize) -> [Bb; 2] {
    let w = (0.125 + width() * 3.0).min(1.0);
    let depth = 0.05;
    let part = |c_min: f32, c_max: f32, d_min: f32, d_max: f32| -> Bb {
        let v = step([0, 0, 0], d);
        let fix = |x: f32| if x < 0.0 { 1.0 + x } else { x };
        let comp = |i: usize, c: f32, dd: f32| (1 - v[i].abs()) as f32 * c + v[i] as f32 * dd;
        let mn = [fix(comp(0, c_min, d_min)), fix(comp(1, c_min, d_min)), fix(comp(2, c_min, d_min))];
        let mx = [fix(comp(0, c_max, d_max)), fix(comp(1, c_max, d_max)), fix(comp(2, c_max, d_max))];
        [mn[0].min(mx[0]), mn[1].min(mx[1]), mn[2].min(mx[2]), mn[0].max(mx[0]), mn[1].max(mx[1]), mn[2].max(mx[2])]
    };
    [
        part(0.5 - w / 2.0, 0.5 + w / 2.0, 1.0 - depth / 2.0, 1.0),
        part(0.5 - w / 3.0, 0.5 + w / 3.0, 1.0 - depth, 1.0 - depth / 2.0),
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Ck {
    Arm,
    Controller,
    Core,
    Internal,
    External,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Comp {
    pub base: Option<Base>,
    pub bb: Bb,
    pub dir: Option<usize>,
    pub kind: Ck,
}

/// Whether a base type draws the coloured band (energy, items, ender fluid).
pub(crate) fn has_controller(c: &Conduit) -> bool {
    matches!(c.def.base, Base::Energy | Base::Item) || (c.def.base == Base::Fluid && c.def.tier == 2)
}

/// AbstractConduit.getCollidableComponents: an arm for each connected, not disabled direction (and its band).
pub(crate) fn conduit_comps(b: &[Conduit], c: &Conduit) -> Vec<Comp> {
    let mut out = Vec::new();
    for d in 0..6 {
        if !c.connected(d) || c.mode(d) == DISABLED {
            continue;
        }
        let off = offset(b, c.def.base, Some(d));
        out.push(Comp { base: Some(c.def.base), bb: arm_bb(Some(d), off), dir: Some(d), kind: Ck::Arm });
        if has_controller(c) {
            out.push(Comp { base: Some(c.def.base), bb: controller_bb(d, off), dir: Some(d), kind: Ck::Controller });
        }
    }
    out
}

/// TileConduitBundle.addConduitCores: a core at each offset the conduit's connections use (or the plain one).
fn cores(b: &[Conduit], c: &Conduit) -> Vec<Comp> {
    let mut offs: Vec<[f32; 3]> = Vec::new();
    if c.has_connections() {
        for d in (0..6).filter(|d| c.has_ext(*d)).chain((0..6).filter(|d| c.has_conn(*d))) {
            let o = offset(b, c.def.base, Some(d));
            if !offs.contains(&o) {
                offs.push(o);
            }
        }
    } else {
        offs.push(offset(b, c.def.base, None));
    }
    offs.into_iter().map(|o| Comp { base: Some(c.def.base), bb: arm_bb(None, o), dir: None, kind: Ck::Core }).collect()
}

/// TileConduitBundle.addConnectors: the cores, one internal hub where conduits cross or spread, the external plates.
pub(crate) fn connectors(b: &[Conduit]) -> Vec<Comp> {
    let mut temp: Vec<Comp> = Vec::new();
    let mut all: Vec<Comp> = Vec::new();
    for c in b {
        let cs = cores(b, c);
        temp.extend(cs.iter().copied());
        all.extend(conduit_comps(b, c));
        all.extend(cs);
    }
    let mut colliding: Vec<Base> = Vec::new();
    for (i, a) in all.iter().enumerate() {
        for (j, o) in all.iter().enumerate() {
            if i != j && a.kind != Ck::Controller && o.kind != Ck::Controller && intersects(a.bb, o.bb) {
                if let Some(t) = a.base.filter(|t| !colliding.contains(t)) {
                    colliding.push(t);
                }
            }
        }
    }
    let mut hubs: Vec<Bb> = Vec::new();
    if !colliding.is_empty() {
        let mut bb: Option<Bb> = None;
        for t in &colliding {
            if let Some(c) = b.iter().find(|c| c.def.base == *t) {
                for core in cores(b, c) {
                    bb = Some(bb.map_or(core.bb, |x| union(x, core.bb)));
                }
            }
        }
        if let Some(x) = bb {
            hubs.push(scale(x, [1.05; 3]));
        }
    }
    for c in b.iter().filter(|c| c.has_connections()) {
        let cs = cores(b, c);
        if cs.len() > 1 {
            let first = cs[0].bb;
            let bb = cs.iter().fold(first, |acc, x| union(acc, x.bb));
            if volume(bb) > volume(first) * 1.5 {
                hubs.push(scale(bb, [1.05; 3]));
            }
        }
    }
    if let Some(first) = hubs.first().copied() {
        let hub = hubs.iter().fold(first, |a, x| union(a, *x));
        temp.push(Comp { base: None, bb: hub, dir: None, kind: Ck::Internal });
    }
    for d in 0..6 {
        if b.iter().any(|c| c.has_ext(d) && c.mode(d) != DISABLED) {
            temp.push(Comp { base: None, bb: external_bbs(d)[0], dir: Some(d), kind: Ck::External });
        }
    }
    temp
}

/// getCollidableComponents: every conduit's, then the connectors.
pub(crate) fn collidables(b: &[Conduit]) -> Vec<Comp> {
    let mut out: Vec<Comp> = b.iter().flat_map(|c| conduit_comps(b, c)).collect();
    out.extend(connectors(b));
    out
}

/// The arms the block's shape shows (its state's down..east), by the directions any conduit draws an arm in.
pub(crate) fn arm_mask(b: &[Conduit]) -> u8 {
    b.iter().fold(0, |m, c| (0..6).filter(|d| c.connected(*d) && c.mode(*d) != DISABLED).fold(m, |m, d| m | (1 << d)))
}

// ---- The block's shapes (BlockConduitBundle.addCollisionBoxToList, getSelectedBoundingBox)

const FULL: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// The boxes the bundle's block entity publishes as its block's collision and outline (`set_shapes`): a facade makes a
/// full cube, an empty bundle is one, else every collidable component (the conduits' cores, arms and bands, and the
/// connector plates) as Java adds them. Sunrise takes at most 64 boxes a list: past that the rest are one union.
pub(crate) fn shape_boxes(b: &[Conduit], faced: bool) -> Vec<[f64; 6]> {
    if faced || b.is_empty() {
        return vec![FULL];
    }
    let mut out: Vec<[f64; 6]> = Vec::new();
    for c in collidables(b) {
        let bb = c.bb.map(f64::from);
        if !out.contains(&bb) {
            out.push(bb);
        }
    }
    if out.len() > 64 {
        let rest = out.split_off(63);
        let u = rest.iter().skip(1).fold(rest[0], |a, c| [a[0].min(c[0]), a[1].min(c[1]), a[2].min(c[2]), a[3].max(c[3]), a[4].max(c[4]), a[5].max(c[5])]);
        out.push(u);
    }
    out
}

/// getSelectedBoundingBox: with the facade drawn, the cube; else the conduit or external connector the look meets
/// first (a connector plate's own box is moved 0.0125 out and stretched 1.7 x along its axis, any other grown 1.09 x
/// about its centre), or the cube when the look meets none. In the block's own space.
pub(crate) fn selected_box(eye: [f64; 3], dir: [f64; 3], pos: Pos, b: &[Conduit], mode: Mode, facade_drawn: bool) -> [f64; 6] {
    if facade_drawn {
        return FULL;
    }
    let mut best: Option<(f64, Comp)> = None;
    for comp in collidables(b) {
        if comp.base.is_none() && comp.kind != Ck::External {
            continue;
        }
        if !(mode.is_all() || comp.base.is_none_or(|t| mode.renders(t))) {
            continue;
        }
        if let Some((dist, _)) = ray_box(eye, dir, 64.0, pos, comp.bb)
            && best.as_ref().is_none_or(|(d, _)| dist < *d)
        {
            best = Some((dist, comp));
        }
    }
    let Some((_, comp)) = best else { return FULL };
    let bb = match (comp.base, comp.dir) {
        (None, Some(d)) => {
            let back = opposite(d);
            let v = dir_vec(back);
            let moved = translate(comp.bb, v.map(|x| x * 0.0125));
            scale(moved, v.map(|x| 1.0 + x.abs() * 0.7))
        }
        _ => scale(comp.bb, [1.09; 3]),
    };
    bb.map(f64::from)
}

// ---- Ray tracing (BlockConduitBundle.doRayTraceAll), on the server from the player's eye

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    pub comp: Comp,
    pub dist: f64,
    pub face: usize,
}

/// The ray (from `eye` along `dir`, at most `reach`) against a box of the block at `pos`: the distance and the face hit.
fn ray_box(eye: [f64; 3], dir: [f64; 3], reach: f64, pos: Pos, b: Bb) -> Option<(f64, usize)> {
    let (mut t0, mut t1) = (0.0f64, reach);
    let mut face = 0usize;
    for i in 0..3 {
        let (lo, hi) = (f64::from(pos[i]) + f64::from(b[i]), f64::from(pos[i]) + f64::from(b[i + 3]));
        if dir[i].abs() < 1e-12 {
            if eye[i] < lo || eye[i] > hi {
                return None;
            }
            continue;
        }
        let (a, c) = ((lo - eye[i]) / dir[i], (hi - eye[i]) / dir[i]);
        let (near, far) = if a < c { (a, c) } else { (c, a) };
        if near > t0 {
            t0 = near;
            face = match (i, dir[i] > 0.0) {
                (0, true) => 4,
                (0, false) => 5,
                (1, true) => 0,
                (1, false) => 1,
                (2, true) => 2,
                _ => 3,
            };
        }
        t1 = t1.min(far);
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, face))
}

/// How much wider the block state's shape is than the components (5 / 16 against 6.5 / 16 from the centre).
const SHAPE_GROW: f32 = 0.093_75;

/// Every component the player's look meets, nearest first (RaytraceResult.sort); an empty bundle is a cube. The
/// block's shape is coarser than Java's components: a click on the shape's skin that meets no component takes the
/// component under that skin (each grown by 1.5 px), never overriding what Java's ray meets first.
pub(crate) fn ray_all(eye: [f64; 3], dir: [f64; 3], reach: f64, pos: Pos, b: &[Conduit], mode: Mode) -> Vec<Hit> {
    let mut hits = Vec::new();
    for comp in collidables(b) {
        if mode.is_all() || comp.base.is_none_or(|t| mode.renders(t)) {
            if let Some((dist, face)) = ray_box(eye, dir, reach + 1.0, pos, comp.bb) {
                hits.push(Hit { comp, dist, face });
            }
        }
    }
    if hits.is_empty() && !b.is_empty() {
        for comp in collidables(b) {
            if mode.is_all() || comp.base.is_none_or(|t| mode.renders(t)) {
                let grown = expand(comp.bb, [SHAPE_GROW; 3]).map(|v| v.clamp(0.0, 1.0));
                if let Some((dist, face)) = ray_box(eye, dir, reach + 1.0, pos, grown) {
                    hits.push(Hit { comp, dist, face });
                }
            }
        }
    }
    if b.is_empty() {
        if let Some((dist, face)) = ray_box(eye, dir, reach + 1.0, pos, [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]) {
            hits.push(Hit { comp: Comp { base: None, bb: [0.0, 0.0, 0.0, 1.0, 1.0, 1.0], dir: Some(face), kind: Ck::Core }, dist, face });
        }
    }
    hits.sort_by(|a, c| a.dist.total_cmp(&c.dist));
    hits
}

// ---- The Yeta wrench's display mode (ConduitDisplayMode: NEUTRAL, NONE, ALL, then one per base type)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Neutral,
    None,
    All,
    Type(Base),
}

pub(crate) const MODES: [Mode; 9] = [
    Mode::Neutral,
    Mode::None,
    Mode::All,
    Mode::Type(Base::Item),
    Mode::Type(Base::Fluid),
    Mode::Type(Base::Energy),
    Mode::Type(Base::Redstone),
    // ItemDataConduit registers its display mode after the conduits module's four.
    Mode::Type(Base::Data),
    // ItemMEConduit registers its display mode only with AE2 loaded (`modes`).
    Mode::Type(Base::Me),
];

/// The display modes the wrench cycles through: the ME conduit's only while AE2 is installed (MEUtil.isMEEnabled).
pub(crate) fn modes(ae2: bool) -> Vec<Mode> {
    MODES.iter().copied().filter(|m| ae2 || *m != Mode::Type(Base::Me)).collect()
}

impl Mode {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Mode::Neutral => "neutral",
            Mode::None => "none",
            Mode::All => "all",
            Mode::Type(b) => b.java(),
        }
    }
    pub(crate) fn is_all(self) -> bool {
        matches!(self, Mode::All | Mode::Neutral)
    }
    /// renderConduit.
    pub(crate) fn renders(self, t: Base) -> bool {
        match self {
            Mode::All | Mode::Neutral => true,
            Mode::None => false,
            Mode::Type(b) => b == t,
        }
    }
}

/// ConduitDisplayMode.getDisplayMode: the wrench's DISPLAYMODE, ALL for anything else.
pub(crate) fn display_mode(held: Option<&ItemStack>) -> Mode {
    let Some(h) = held.filter(|h| sid(h) == WRENCH) else { return Mode::All };
    let name = custom_data(h).and_then(|c| gs(&c, "DISPLAYMODE"));
    name.and_then(|n| MODES.iter().copied().find(|m| m.name() == n)).unwrap_or(Mode::All)
}

/// The probe's mode (meta 0 probe, 1 copy/paste), kept as custom_data `probeMode`.
pub(crate) fn probe_mode(s: &ItemStack) -> i32 {
    custom_data(s).map_or(0, |c| gi(&c, "probeMode", 0)).clamp(0, 1)
}
