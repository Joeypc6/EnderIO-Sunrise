//! Ender IO's configuration (5.3.72's `*Config` classes): every value with Java's section, key, default, range and
//! comment, in `config/enderio/<modid>.json` (`enderio`, `enderiomachines`, `enderioconduits`, `enderioinvpanel`,
//! `enderiopowertools`: Java's `config/enderio/<modid>.cfg`). The table is generated from the Java sources
//! (`tools/gen_config.py` -> `config_table.rs`); the numbers the modules use are read through the typed accessors
//! below with a `k::` key (`config::int(k::SOLAR_SOLAR_PANEL1_GEN)`).
//!
//! A file is read when a server starts and when the client logs in (config files aren't readable during Setup, as
//! in the AE2 port; `Host::config_dir`); a file that isn't JSON is kept as `<file>.bak` and the defaults written;
//! missing keys are written back with their comments (ConfigFileManager's shape: `<key>_comment` beside a key).
//!
//! Server and client: a value Java marks `.sync()` is the server's. A dedicated server sends them to each player
//! who joins (`enderio:config`, a JSON object); the client uses them while connected (`apply_synced`) and its own
//! file again after (`clear_synced`). The rest are each side's own (rendering, GUI, tooltips: `client` in the
//! table), as Java's non-synced ones are.
//!
//! Other groups (Dark Steel, world and fluids, Niard) read their values the same way: every Java key is in the
//! table already, so a module only calls the accessor.

use mod_api::serde_json::{Map, Value as Json};
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

mod table {
    include!("config_table.rs");
}
pub(crate) use table::k;

/// What a value is, with its default.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Bool(bool),
    Int(i64),
    Float(f64),
    /// A string, and the values it may have (empty: any). Enums are strings in Java's case.
    Str(&'static str, &'static [&'static str]),
    /// A fluid's name (`makeFluid`): a registry path of this mod or a full id.
    Fluid(&'static str),
    /// `Things` and `int[]` lists, as strings.
    List(&'static [&'static str]),
}

/// One config value as Java declares it.
pub(crate) struct Def {
    /// The mod id: the file's name.
    pub(crate) file: &'static str,
    /// The Forge category, dotted (`items.darksteel.pickaxe`).
    pub(crate) section: &'static str,
    pub(crate) key: &'static str,
    pub(crate) kind: Kind,
    pub(crate) range: Option<(f64, f64)>,
    /// `.sync()`: the server's value is the one clients use.
    pub(crate) sync: bool,
    /// The client's own (rendering, GUI, tooltips).
    pub(crate) client: bool,
    pub(crate) comment: &'static str,
}

use table::TABLE;

impl Def {
    /// `"<file>:<section>.<key>"`, the form the `k::` constants have.
    fn full(&self) -> String {
        if self.section.is_empty() { format!("{}:{}", self.file, self.key) } else { format!("{}:{}.{}", self.file, self.section, self.key) }
    }

    /// The comment as Java's files carry it: a synced value says so (CommandConfig checks for the text).
    pub(crate) fn full_comment(&self) -> String {
        if self.sync { format!("{} (synced from server)", self.comment) } else { self.comment.to_owned() }
    }

    fn default_value(&self) -> Value {
        match self.kind {
            Kind::Bool(b) => Value::Bool(b),
            Kind::Int(i) => Value::Int(i),
            Kind::Float(f) => Value::Float(f),
            Kind::Str(s, _) | Kind::Fluid(s) => Value::Str(s.to_owned()),
            Kind::List(l) => Value::List(l.iter().map(|s| (*s).to_owned()).collect()),
        }
    }

    /// Possible values of an enum (empty when any value goes).
    pub(crate) fn valid(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Str(_, v) => v,
            _ => &[],
        }
    }

    /// A value read from JSON, within its range and valid values; `None` for a wrong type.
    fn from_json(&self, v: &Json) -> Option<Value> {
        match self.kind {
            Kind::Bool(_) => v.as_bool().map(Value::Bool),
            Kind::Int(_) => {
                let n = v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0 && f.is_finite()).map(|f| f as i64))?;
                Some(Value::Int(self.clamp_int(n)))
            }
            Kind::Float(_) => v.as_f64().filter(|f| f.is_finite()).map(|f| Value::Float(self.clamp_float(f))),
            Kind::Str(..) | Kind::Fluid(_) => {
                let text = v.as_str()?;
                let valid = self.valid();
                if valid.is_empty() {
                    Some(Value::Str(text.to_owned()))
                } else {
                    valid.iter().find(|n| n.eq_ignore_ascii_case(text)).map(|n| Value::Str((*n).to_owned()))
                }
            }
            Kind::List(_) => {
                let items = v.as_array()?;
                Some(Value::List(items.iter().map(|i| i.as_str().map_or_else(|| i.to_string(), str::to_owned)).collect()))
            }
        }
    }

    /// A value typed into `/enderio config set`; `Err` says what is wrong.
    pub(crate) fn from_text(&self, text: &str) -> Result<Value, String> {
        match self.kind {
            Kind::Bool(_) => match text.to_ascii_lowercase().as_str() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                _ => Err("true or false".to_owned()),
            },
            Kind::Int(_) => text.parse::<i64>().map(|n| Value::Int(self.clamp_int(n))).map_err(|_| "a whole number".to_owned()),
            Kind::Float(_) => text.parse::<f64>().ok().filter(|f| f.is_finite()).map(|f| Value::Float(self.clamp_float(f))).ok_or_else(|| "a number".to_owned()),
            Kind::Str(..) | Kind::Fluid(_) => {
                let valid = self.valid();
                if valid.is_empty() {
                    Ok(Value::Str(text.to_owned()))
                } else {
                    // CommandConfig.doSet: the value must be one of the valid values, exactly.
                    valid.iter().find(|n| **n == text).map(|n| Value::Str((*n).to_owned())).ok_or_else(|| valid.join(", "))
                }
            }
            Kind::List(_) => Ok(Value::List(text.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect())),
        }
    }

    fn clamp_int(&self, n: i64) -> i64 {
        match self.range {
            Some((lo, hi)) => n.clamp(lo.max(i64::MIN as f64) as i64, hi.min(i64::MAX as f64) as i64),
            None => n,
        }
    }

    fn clamp_float(&self, f: f64) -> f64 {
        match self.range {
            Some((lo, hi)) => f.clamp(lo, hi),
            None => f,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<String>),
}

impl Value {
    fn to_json(&self) -> Json {
        match self {
            Value::Bool(b) => Json::from(*b),
            Value::Int(i) => Json::from(*i),
            Value::Float(f) => Json::from(*f),
            Value::Str(s) => Json::from(s.as_str()),
            Value::List(l) => Json::from(l.clone()),
        }
    }

    /// As `/enderio config get` prints it (Property.getString).
    pub(crate) fn text(&self) -> String {
        match self {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Str(s) => s.clone(),
            Value::List(l) => l.join(", "),
        }
    }
}

/// The table by full key.
static INDEX: LazyLock<HashMap<String, &'static Def>> = LazyLock::new(|| TABLE.iter().map(|d| (d.full(), d)).collect());

pub(crate) fn def(key: &str) -> Option<&'static Def> {
    INDEX.get(key).copied()
}

/// Every value, by full key.
#[derive(Clone)]
pub(crate) struct Config {
    values: HashMap<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self { values: TABLE.iter().map(|d| (d.full(), d.default_value())).collect() }
    }
}

impl Config {
    fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }
}

/// What this side reads its own file as, and what the connected server's synced values replace in it.
struct State {
    /// The file's values (this side's own).
    local: Config,
    /// `local` with the connected server's synced values over it: what the accessors read.
    effective: Arc<Config>,
    /// The synced values of the server this client is connected to, if any.
    synced: Option<HashMap<String, Value>>,
}

static STATE: LazyLock<RwLock<State>> = LazyLock::new(|| {
    let local = Config::default();
    RwLock::new(State { effective: Arc::new(local.clone()), local, synced: None })
});

fn read_state<T>(f: impl FnOnce(&State) -> T) -> T {
    f(&STATE.read().unwrap_or_else(|e| e.into_inner()))
}

fn rebuild(state: &mut State) {
    let mut eff = state.local.clone();
    if let Some(synced) = &state.synced {
        for (k, v) in synced {
            if def(k).is_some_and(|d| d.sync) {
                eff.values.insert(k.clone(), v.clone());
            }
        }
    }
    state.effective = Arc::new(eff);
}

/// The current values (a snapshot: take it once for a loop).
pub(crate) fn current() -> Arc<Config> {
    read_state(|s| s.effective.clone())
}

fn value<T>(key: &str, pick: impl Fn(&Value) -> Option<T>, fallback: impl FnOnce(&Def) -> T) -> T {
    debug_assert!(def(key).is_some(), "config key {key} is not in the table");
    let found = read_state(|s| s.effective.get(key).and_then(|v| pick(v)));
    found.unwrap_or_else(|| match def(key) {
        Some(d) => pick(&d.default_value()).unwrap_or_else(|| fallback(d)),
        None => panic!("config key {key} is not in the table"),
    })
}

pub(crate) fn bool(key: &str) -> bool {
    value(key, |v| if let Value::Bool(b) = v { Some(*b) } else { None }, |_| false)
}

pub(crate) fn int(key: &str) -> i64 {
    value(key, |v| if let Value::Int(i) = v { Some(*i) } else { None }, |_| 0)
}

/// An int value as the `i32` the module wants (a range wider than that is clamped to it).
pub(crate) fn i32(key: &str) -> i32 {
    int(key).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

pub(crate) fn f64(key: &str) -> f64 {
    value(
        key,
        |v| match v {
            Value::Float(f) => Some(*f),
            // A whole number where the code wants a decimal (Java's `int` config read as a double).
            Value::Int(i) => Some(*i as f64),
            _ => None,
        },
        |_| 0.0,
    )
}

pub(crate) fn f32(key: &str) -> f32 {
    f64(key) as f32
}

/// A string, enum or fluid name.
pub(crate) fn text(key: &str) -> String {
    value(key, |v| if let Value::Str(s) = v { Some(s.clone()) } else { None }, |_| String::new())
}

pub(crate) fn list(key: &str) -> Vec<String> {
    value(key, |v| if let Value::List(l) = v { Some(l.clone()) } else { None }, |_| Vec::new())
}

/// A fluid type value (`fluidType` keys): a registry id, a bare name being this mod's (Java's fluid names).
pub(crate) fn fluid(key: &str) -> String {
    let f = text(key);
    if f.contains(':') { f } else { format!("enderio:{f}") }
}

/// Whether an enum value is the current one (case as the table has it).
pub(crate) fn is(key: &str, name: &str) -> bool {
    text(key).eq_ignore_ascii_case(name)
}

/// The mod ids that have a file.
pub(crate) const FILES: [&str; 5] = ["enderio", "enderiomachines", "enderioconduits", "enderioinvpanel", "enderiopowertools"];

fn file_path(modid: &str) -> String {
    format!("enderio/{modid}.json")
}

/// A file under the game's `config/` folder, by its relative path.
fn read_file(dir: &std::path::Path, path: &str) -> Option<Vec<u8>> {
    std::fs::read(dir.join(path)).ok()
}

fn write_file(dir: &std::path::Path, path: &str, bytes: &[u8]) {
    let path = dir.join(path);
    if let Err(e) = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, bytes)) {
        eprintln!("[eio] config: {} not written: {e}", path.display());
    }
}

/// One file's document as read: the values it had and what to write back (`out`), in Java's sections.
fn read_document(had: &Json, modid: &str, values: &mut HashMap<String, Value>) -> Json {
    let mut out: Map<String, Json> = Map::new();
    for d in TABLE.iter().filter(|d| d.file == modid) {
        let read = had.get(d.section).and_then(|s| s.get(d.key)).and_then(|v| d.from_json(v));
        let value = read.unwrap_or_else(|| d.default_value());
        let section = out.entry(d.section.to_owned()).or_insert_with(|| Json::Object(Map::new()));
        if let Some(s) = section.as_object_mut() {
            if !d.comment.is_empty() {
                s.insert(format!("{}_comment", d.key), Json::from(d.full_comment()));
            }
            s.insert(d.key.to_owned(), value.to_json());
        }
        values.insert(d.full(), value);
    }
    Json::Object(out)
}

/// ConfigHandler's start: the files read (defaults and missing keys written back), the values applied.
pub(crate) fn load(host: &dyn Host) {
    let dir = host.config_dir();
    let mut values = HashMap::new();
    for modid in FILES {
        let path = file_path(modid);
        let (had, fresh) = match read_file(dir, &path).map(|b| mod_api::serde_json::from_slice::<Json>(&b)) {
            None => (Json::Object(Map::new()), true),
            Some(Ok(doc)) if doc.is_object() => (doc, false),
            Some(_) => {
                // Not JSON: kept beside, the defaults used.
                if let Some(b) = read_file(dir, &path) {
                    write_file(dir, &format!("{path}.bak"), &b);
                }
                eprintln!("[eio] config: {path} isn't a JSON object: kept as {path}.bak, defaults used");
                (Json::Object(Map::new()), true)
            }
        };
        let out = read_document(&had, modid, &mut values);
        if (fresh || out != had)
            && let Ok(text) = mod_api::serde_json::to_string_pretty(&out)
        {
            write_file(dir, &path, text.as_bytes());
        }
    }
    let mut st = STATE.write().unwrap_or_else(|e| e.into_inner());
    st.local = Config { values };
    rebuild(&mut st);
    eprintln!("[eio] config: {} values read", TABLE.len());
}

/// `/enderio config save`: the values as they are now written to the files.
pub(crate) fn save(host: &dyn Host) {
    let dir = host.config_dir();
    let cfg = current();
    for modid in FILES {
        let mut out: Map<String, Json> = Map::new();
        for d in TABLE.iter().filter(|d| d.file == modid) {
            let value = cfg.get(&d.full()).cloned().unwrap_or_else(|| d.default_value());
            let section = out.entry(d.section.to_owned()).or_insert_with(|| Json::Object(Map::new()));
            if let Some(s) = section.as_object_mut() {
                if !d.comment.is_empty() {
                    s.insert(format!("{}_comment", d.key), Json::from(d.full_comment()));
                }
                s.insert(d.key.to_owned(), value.to_json());
            }
        }
        if let Ok(text) = mod_api::serde_json::to_string_pretty(&Json::Object(out)) {
            write_file(dir, &file_path(modid), text.as_bytes());
        }
    }
}

/// Sets a value in memory (the file keeps its old one until `save`), as `/enderio config set`.
pub(crate) fn set(key: &str, v: Value) {
    let mut st = STATE.write().unwrap_or_else(|e| e.into_inner());
    // On an integrated server this process is also the client its own server synced to: the value changes there too.
    if let Some(synced) = st.synced.as_mut().filter(|_| def(key).is_some_and(|d| d.sync)) {
        synced.insert(key.to_owned(), v.clone());
    }
    st.local.values.insert(key.to_owned(), v);
    rebuild(&mut st);
}

// ---- The server's synced values

/// The payload the server sends each player who joins: every `.sync()` value, `{ "<key>": value }`.
pub(crate) fn sync_payload() -> Vec<u8> {
    let cfg = current();
    let mut map = Map::new();
    for d in TABLE.iter().filter(|d| d.sync) {
        if let Some(v) = cfg.get(&d.full()) {
            map.insert(d.full(), v.to_json());
        }
    }
    mod_api::serde_json::to_vec(&Json::Object(map)).unwrap_or_default()
}

/// The client: the server's synced values replace this client's own while it is connected. Unknown keys, wrong
/// types and values out of range are left out (the server could be a different version).
pub(crate) fn apply_synced(bytes: &[u8]) {
    let Ok(Json::Object(map)) = mod_api::serde_json::from_slice::<Json>(bytes) else { return };
    let mut synced = HashMap::new();
    for (k, v) in map {
        if let Some(d) = def(&k).filter(|d| d.sync)
            && let Some(value) = d.from_json(&v)
        {
            synced.insert(k, value);
        }
    }
    let mut st = STATE.write().unwrap_or_else(|e| e.into_inner());
    st.synced = Some(synced);
    rebuild(&mut st);
}

/// The client left the server: its own file's values again.
pub(crate) fn clear_synced() {
    let mut st = STATE.write().unwrap_or_else(|e| e.into_inner());
    if st.synced.take().is_some() {
        rebuild(&mut st);
    }
}

pub(crate) const CHANNEL: &str = "enderio:config";

pub(crate) fn register_payload(r: &mut dyn Registrar) {
    r.payload_handlers().registrar("1").play_to_client(PayloadId(CHANNEL.into()), Some(Arc::new(FromServer)));
}

/// The client's side: the server's synced values.
struct FromServer;

impl IPayloadHandler for FromServer {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        // An integrated server's own player: its values are this client's already.
        if cx.client_host().is_ok() {
            apply_synced(&payload.0);
        }
        Ok(())
    }
}

/// A player joined: the dedicated server's synced values go to them.
pub(crate) fn logged_in(host: &mut dyn ServerHost, event: &PlayerLoggedInEvent<'_>) {
    if let Some(p) = host.player(event.player) {
        let _ = p.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(sync_payload()));
    }
}

// ---- Sections (CommandConfig's `<modid>.<category>` names)

/// Every section name `/enderio config list` shows: `<modid>.<category>`, with each category's parents (Forge keeps
/// them as categories too).
pub(crate) fn sections() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in TABLE {
        if d.section.is_empty() {
            continue;
        }
        let mut path = String::new();
        for part in d.section.split('.') {
            if !path.is_empty() {
                path.push('.');
            }
            path.push_str(part);
            let name = format!("{}.{path}", d.file);
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort();
    out
}

/// The values of a section: `<modid>.<category>`, in the table's order (a parent category has none of its own).
pub(crate) fn section_defs(section: &str) -> Vec<&'static Def> {
    TABLE.iter().filter(|d| !d.section.is_empty() && format!("{}.{}", d.file, d.section) == section).collect()
}

/// A value by section and key.
pub(crate) fn lookup(section: &str, key: &str) -> Option<&'static Def> {
    section_defs(section).into_iter().find(|d| d.key == key)
}

/// The current value's text.
pub(crate) fn text_of(d: &Def) -> String {
    current().get(&d.full()).map_or_else(|| d.default_value().text(), Value::text)
}

/// Applies a text to a value (CommandConfig.doSet): `Err` is the possible values, or what the text should be.
pub(crate) fn set_text(d: &Def, text: &str) -> Result<(), String> {
    let v = d.from_text(text)?;
    set(&d.full(), v);
    Ok(())
}

// ---- Shared derived values

/// Capacitor-bank and machine numbers that Java keeps as arrays, by tier index (0 simple .. 6 ultimate).
pub(crate) fn solar_gen(tier: usize) -> i32 {
    const KEYS: [&str; 7] = [
        k::SOLAR_SOLAR_PANEL0_GEN,
        k::SOLAR_SOLAR_PANEL1_GEN,
        k::SOLAR_SOLAR_PANEL2_GEN,
        k::SOLAR_SOLAR_PANEL3_GEN,
        k::SOLAR_SOLAR_PANEL4_GEN,
        k::SOLAR_SOLAR_PANEL5_GEN,
        k::SOLAR_SOLAR_PANEL6_GEN,
    ];
    i32(KEYS[tier.min(6)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_unique_and_defaults_are_inside_ranges() {
        let mut seen = std::collections::HashSet::new();
        for d in TABLE {
            assert!(seen.insert(d.full()), "duplicate {}", d.full());
            assert!(FILES.contains(&d.file), "{} has no file", d.full());
            if let (Some((lo, hi)), Kind::Int(n)) = (d.range, d.kind) {
                assert!((lo..=hi).contains(&(n as f64)), "{} default {n} is outside {lo}..{hi}", d.full());
            }
            if let (Some((lo, hi)), Kind::Float(n)) = (d.range, d.kind) {
                assert!((lo..=hi).contains(&n), "{} default {n} is outside {lo}..{hi}", d.full());
            }
            if let Kind::Str(s, valid) = d.kind {
                assert!(valid.is_empty() || valid.contains(&s), "{} default {s} is not valid", d.full());
            }
        }
        assert!(TABLE.len() > 550, "the table has {} entries", TABLE.len());
    }

    #[test]
    fn java_defaults() {
        assert_eq!(i32(k::SOLAR_SOLAR_PANEL1_GEN), 40);
        assert_eq!(i32(k::ENERGY_TIER2_MAX_IO), 5120);
        assert_eq!(i32(k::WIRELESS_WIRELESS_RANGE_ENHANCED_ANTENNA), 64);
        assert!(!bool(k::WIRELESS_SINGLE_CHARGER));
    }

    /// The numbers the modules held as constants before they read these keys: the table's defaults are Java's, so they
    /// must be the same.
    #[test]
    fn defaults_match_the_old_constants() {
        // Farm (farm.rs).
        assert_eq!((i32(k::FARM_FARM_BONEMEAL_DELAY_SUCCESS), i32(k::FARM_FARM_BONEMEAL_DELAY_FAIL)), (16, 4));
        assert_eq!((f32(k::FARM_FARM_BONEMEAL_CHANCE), f32(k::FARM_FARM_TOOL_DAMAGE_CHANCE)), (0.75, 1.0));
        assert_eq!((i32(k::FARM_FARM_BONEMEAL_ENERGY_USE_SUCCESS), i32(k::FARM_FARM_BONEMEAL_ENERGY_USE_FAIL)), (160, 80));
        assert_eq!((i32(k::FARM_FARM_HARVEST_AXE_ENERGY_USE), i32(k::FARM_FARM_HARVEST_ENERGY_USE)), (1000, 500));
        assert_eq!((i32(k::FARM_FARM_PLANT_ENERGY_USE), i32(k::FARM_FARM_TILL_ENERGY_USE), i32(k::FARM_FARM_SAPLING_RESERVE_AMOUNT)), (0, 0, 8));
        assert_eq!((i32(k::FARM_WATER_TANK_SIZE), i32(k::FARM_WATER_PER_FARMLAND), i32(k::FARM_WATER_CAREFUL_CARE)), (2000, 1, 0));
        assert_eq!((f32(k::FARM_RAIN_WATER_CHANCE), i32(k::FARM_RAIN_WATER_AMOUNT)), (1.0, 100));
        assert_eq!((i32(k::FARMING_HARVEST_RADIUS), i32(k::FARMING_HARVEST_HEIGHT)), (7, 30));
        assert!(bool(k::FARM_USE_OUTPUT_QUEUE) && bool(k::FARM_FARM_STOP_ON_NO_OUTPUT_SLOTS) && bool(k::FARM_ENABLE_CAREFUL_CARE));
        // Inventory panel (invpanel/db.rs, remote.rs).
        assert_eq!((f32(k::INVPANEL_INVENTORY_PANEL_POWER_PER_MB), f32(k::INVPANEL_INVENTORY_PANEL_SCAN_COST_PER_SLOT)), (800.0, 0.1));
        assert_eq!(f32(k::INVPANEL_INVENTORY_PANEL_EXTRACT_COST_PER_OPERATION), 32.0);
        assert!(!bool(k::INVPANEL_INVENTORY_PANEL_FREE));
        // Magnet, blink, conduits, painter, enchanter, machines.
        assert_eq!((i32(k::MAGNET_ENERGY_CAPACITY), i32(k::MAGNET_ENERGY_USE_PER_SECOND), i32(k::MAGNET_RANGE), i32(k::MAGNET_ITEM_LIMIT)), (100_000, 1, 5, 20));
        assert_eq!(int(k::BLINK_COOLDOWN), 10);
        assert!(bool(k::BLINK_ENABLE_BLINK) && bool(k::BLINK_ENABLE_BLINK_THROUGH_SOLID_BLOCKS) && !bool(k::BLINK_ENABLE_BLINK_THROUGH_UNBREAKABLE_BLOCKS));
        assert_eq!(i32(k::PERSONAL_CONDUIT_PIXELS), 3);
        assert_eq!((i32(k::PAINTER_ENERGY_PER_TASK), f32(k::PAINTER_ENERGY_FACTOR_FOR_COBBLESTONE)), (2000, 3.0));
        assert_eq!((i32(k::ENCHANTER_BASE_LEVEL_COST), f64(k::ENCHANTER_LEVEL_COST_FACTOR), f64(k::ENCHANTER_LAPIS_COST_FACTOR)), (2, 0.75, 3.0));
        assert_eq!(i32(k::MACHINES_SLEEP_BETWEEN_FAILED_TRIES), 20);
        assert_eq!(f32(k::SLICENSPLICE_TOOL_DAMAGE_CHANCE), 0.01);
        assert_eq!((i32(k::SOULBINDER_SOUL_FLUID_INPUT_RATE), i32(k::SOULBINDER_SOUL_FLUID_OUTPUT_RATE)), (50, 50));
        // Enchantments, fluids, blocks.
        assert_eq!((f32(k::REPELLENT_CHANCE_BASE), f32(k::REPELLENT_CHANCE_PER_LEVEL), f32(k::REPELLENT_RANGE_BASE), f32(k::REPELLENT_RANGE_PER_LEVEL)), (0.35, 0.1, 8.0, 8.0));
        assert_eq!(int(k::FLUID_NUTRIENT_FOOD_BOOST_DELAY), 400);
        assert_eq!(f64(k::BLOCKS_DARK_STEEL_LADDER_SPEED_BOOST), 0.06);
        assert!(bool(k::FLUID_ROCKET_FUEL_IS_EXPLOSIVE));
        // Fluid types: a bare name is this mod's.
        assert_eq!(fluid(k::TELEPAD_TELEPAD_FLUID_TYPE), "enderio:ender_distillation");
        assert_eq!(fluid(k::STAFFOFLEVITY_FLUID_TYPE), "enderio:vapor_of_levity");
        assert_eq!(text(k::TANK_SMELT_TRASH_INTO_LAVA), "BLOCKS_ONLY");
    }

    #[test]
    fn read_clamps_and_falls_back() {
        let d = def(k::WIRELESS_WIRELESS_RANGE).expect("in the table");
        assert_eq!(d.from_json(&Json::from(1000)), Some(Value::Int(160)));
        assert_eq!(d.from_json(&Json::from(0)), Some(Value::Int(1)));
        assert_eq!(d.from_json(&Json::from("x")), None);
        let mut values = HashMap::new();
        let had = mod_api::serde_json::json!({"wireless": {"wirelessRange": "bad", "singleCharger": true}});
        let out = read_document(&had, "enderiomachines", &mut values);
        assert_eq!(values.get(k::WIRELESS_WIRELESS_RANGE), Some(&Value::Int(16)));
        assert_eq!(values.get(k::WIRELESS_SINGLE_CHARGER), Some(&Value::Bool(true)));
        // The comment of a synced value says so, as the files and CommandConfig expect.
        assert!(out["wireless"]["wirelessRange_comment"].as_str().is_some_and(|c| c.ends_with("(synced from server)")));
    }

    #[test]
    fn set_text_checks_valid_values() {
        let d = lookup("enderiomachines.client", "bloodColor").expect("bloodColor");
        assert!(d.from_text("RED").is_ok());
        assert_eq!(d.from_text("red"), Err("RED, GREEN, AUTO".to_owned()));
        let n = lookup("enderiomachines.wireless", "wirelessRange").expect("range");
        assert_eq!(n.from_text("abc"), Err("a whole number".to_owned()));
    }

    #[test]
    fn sections_include_parents() {
        let s = sections();
        assert!(s.contains(&"enderio.items.darksteel.pickaxe".to_owned()));
        assert!(s.contains(&"enderio.items.darksteel".to_owned()));
        assert!(section_defs("enderio.items.darksteel").iter().all(|d| d.section == "items.darksteel"));
    }

    #[test]
    fn synced_values_override_only_synced_keys() {
        let mut m = Map::new();
        m.insert(k::WIRELESS_WIRELESS_RANGE.to_owned(), Json::from(33));
        m.insert(k::CLIENT_BLOOD_COLOR.to_owned(), Json::from("RED"));
        apply_synced(&mod_api::serde_json::to_vec(&Json::Object(m)).unwrap());
        assert_eq!(int(k::WIRELESS_WIRELESS_RANGE), 33);
        assert_eq!(text(k::CLIENT_BLOOD_COLOR), "AUTO", "a client's own value is not the server's");
        clear_synced();
        assert_eq!(int(k::WIRELESS_WIRELESS_RANGE), 16);
    }
}
