//! Ender IO's wireless chargers (machines/machine/wireless: BlockWirelessCharger, BlockNormalWirelessCharger,
//! BlockEnhancedWirelessCharger, BlockAntenna, TileWirelessCharger; base/power/wireless: WirelessChargerController,
//! WirelessChargedLocation).
//!
//! - **The registry:** the chargers in a level, found by whoever needs wireless energy: the players' items (each
//!   player tick, [`player_tick`]), the wireless lights (`lights.rs`) and later Killer Joe. A charger block entity calls
//!   [`register`] on its first tick (again when its range changes) and [`deregister`] when it goes; each carries the
//!   box it reaches (`IWirelessCharger.getRange`), whether it is running (`isActive`) and what it gives
//!   (`takeEnergy`). `take_energy` asks the chargers whose range holds the position, nearest first, until `max` is
//!   taken (WirelessChargedLocation.takeEnergy).
//! - **The blocks:** `wireless_charger` (the block version: range 16, energy from every side), `wireless_charger_antenna`
//!   (range 24, energy from below only) and `wireless_charger_antenna_advanced` (range 64, energy from below only) hold
//!   200,000 µI, take 10,000 a call and give each player's items up to 10,000 a tick per part of the inventory
//!   (armour, main, off hand), only to items alone in their slot. `wireless_charger_antenna_extension` hangs on a side
//!   or the top of an advanced antenna (`facing`: the side its antenna is on) and stretches that side of the range by
//!   128; the antenna's `up`/`east`/... properties show the connector, so the two look and act as one structure. An
//!   extension whose antenna goes moves to another advanced antenna beside it or drops (BlockAntenna.neighborChanged).
//! - **Range display:** an empty-hand click on a charger or an extension shows (and hides) the purple range box, grown
//!   out over a second (RangeParticle), on the clicking client.
//! - A charger keeps its energy on its dropped item (`storedEnergyRF`, BlockEnder.getDrops with the tile's NBT).

use crate::config;
use crate::redstone::{block_of, prop};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// What the wireless charger block entity gives the registry.
#[derive(Clone, Copy)]
pub(crate) struct Charger {
    /// The box it reaches, inclusive: (min, max) block positions.
    pub range: (Pos, Pos),
    /// `isActive`: powered and allowed to run (its redstone mode).
    pub active: fn(&mut dyn ServerHost, &str, Pos) -> bool,
    /// `takeEnergy(max)`: what it gives, at most `max`.
    pub take: fn(&mut dyn ServerHost, &str, Pos, i32) -> i32,
}

static CHARGERS_IN: Mutex<Vec<(String, Pos, Charger)>> = Mutex::new(Vec::new());

fn chargers<T>(f: impl FnOnce(&mut Vec<(String, Pos, Charger)>) -> T) -> T {
    f(&mut CHARGERS_IN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// WirelessChargerController.registerCharger (again, to move or resize one).
pub(crate) fn register(dim: &str, pos: Pos, charger: Charger) {
    chargers(|c| {
        c.retain(|(d, p, _)| !(d == dim && *p == pos));
        c.push((dim.to_owned(), pos, charger));
    });
}

/// WirelessChargerController.deregisterCharger.
pub(crate) fn deregister(dim: &str, pos: Pos) {
    chargers(|c| c.retain(|(d, p, _)| !(d == dim && *p == pos)));
}

/// The range a charger registered with, if it is registered.
pub(crate) fn registered(dim: &str, pos: Pos) -> Option<(Pos, Pos)> {
    chargers(|c| c.iter().find(|(d, p, _)| d == dim && *p == pos).map(|(_, _, ch)| ch.range))
}

/// Forgets the chargers at `pos` in every level (for a removal hook that does not say which level; a charger still
/// there in another level registers again on its next tick).
fn deregister_everywhere(pos: Pos) {
    chargers(|c| c.retain(|(_, p, _)| *p != pos));
}

pub(crate) fn contains(range: &(Pos, Pos), at: Pos) -> bool {
    (0..3).all(|i| at[i] >= range.0[i] && at[i] <= range.1[i])
}

fn dist2(a: Pos, b: Pos) -> i64 {
    (0..3).map(|i| i64::from(a[i] - b[i]).pow(2)).sum()
}

/// The registered chargers whose range holds `at`, nearest first.
pub(crate) fn chargers_at(dim: &str, at: Pos) -> Vec<(Pos, Charger)> {
    let mut found: Vec<(Pos, Charger)> =
        chargers(|c| c.iter().filter(|(d, _, ch)| d == dim && contains(&ch.range, at)).map(|(_, p, ch)| (*p, *ch)).collect());
    found.sort_by_key(|(p, _)| dist2(*p, at));
    found
}

/// WirelessChargedLocation.takeEnergy: from the active chargers in reach, nearest first, up to `max`.
pub(crate) fn take_energy(host: &mut dyn ServerHost, dim: &str, at: Pos, max: i32) -> i32 {
    let mut charged = 0;
    for (pos, ch) in chargers_at(dim, at) {
        if !(ch.active)(host, dim, pos) {
            continue;
        }
        charged += (ch.take)(host, dim, pos, max - charged);
        if charged >= max {
            break;
        }
    }
    charged
}

// ---- The blocks and their numbers (ChargerConfig, capacitor_machines.xml)

pub(crate) const CHARGER: &str = "enderio:wireless_charger";
pub(crate) const ANTENNA: &str = "enderio:wireless_charger_antenna";
pub(crate) const ADVANCED: &str = "enderio:wireless_charger_antenna_advanced";
pub(crate) const EXTENSION: &str = "enderio:wireless_charger_antenna_extension";
pub(crate) const CHARGERS: [&str; 3] = [CHARGER, ANTENNA, ADVANCED];

/// ChargerConfig.wirelessRange, wirelessRangeAntenna, wirelessRangeEnhancedAntenna, wirelessRangeEnhancedAntennaExtension.
pub(crate) fn range() -> i32 { config::i32(config::k::WIRELESS_WIRELESS_RANGE) }
pub(crate) fn range_antenna() -> i32 { config::i32(config::k::WIRELESS_WIRELESS_RANGE_ANTENNA) }
pub(crate) fn range_advanced() -> i32 { config::i32(config::k::WIRELESS_WIRELESS_RANGE_ENHANCED_ANTENNA) }
pub(crate) fn range_extension() -> i32 { config::i32(config::k::WIRELESS_WIRELESS_RANGE_ENHANCED_ANTENNA_EXTENSION) }
/// ChargerConfig.singleCharger.
fn single_charger() -> bool { config::bool(config::k::WIRELESS_SINGLE_CHARGER) }
/// enderio:block_wireless_charger/intake, /buffer, /charge (FIXED scalers).
pub(crate) const INTAKE: i32 = 10_000;
pub(crate) const BUFFER: i32 = 200_000;
pub(crate) const OUTPUT: i32 = 10_000;
/// TileWirelessCharger's stored field.
const KEY: &str = "storedEnergyRF";

/// The advanced antenna's connector sides (BlockEnhancedWirelessCharger: up, east, west, north, south), as face indices.
const CONNECTOR_FACES: [usize; 5] = [1, 5, 4, 2, 3];
/// BlockAntenna.findBase: EnumFacing order without UP.
const BASE_FACES: [usize; 5] = [0, 2, 3, 4, 5];

pub(crate) fn is_charger(id: &str) -> bool {
    CHARGERS.contains(&id)
}

/// getChargingStrength from the charger's state: the inclusive block box it reaches. Java's box is
/// `BoundingBox(pos).expand(r)` (pos - r to pos + 1 + r) and `contains(BlockPos)` takes both ends, so a charger reaches
/// one block further on the positive sides; kept as Java has it.
pub(crate) fn range_of(state_text: &str, pos: Pos) -> Option<(Pos, Pos)> {
    let block = block_of(state_text);
    let r = match block {
        CHARGER => range(),
        ANTENNA => range_antenna(),
        ADVANCED => range_advanced(),
        _ => return None,
    };
    let mut lo = [pos[0] - r, pos[1] - r, pos[2] - r];
    let mut hi = [pos[0] + 1 + r, pos[1] + 1 + r, pos[2] + 1 + r];
    if block == ADVANCED {
        let on = |k: &str| prop(state_text, k) == Some("connector");
        if on("up") {
            hi[1] += range_extension();
        }
        if on("east") {
            hi[0] += range_extension();
        }
        if on("west") {
            lo[0] -= range_extension();
        }
        if on("north") {
            lo[2] -= range_extension();
        }
        if on("south") {
            hi[2] += range_extension();
        }
    }
    Some((lo, hi))
}

/// BlockEnhancedWirelessCharger.canConnect: the block on side `face` is an extension hanging on this antenna.
pub(crate) fn connects(neighbour_text: Option<&str>, face: usize) -> bool {
    neighbour_text.is_some_and(|t| block_of(t) == EXTENSION && prop(t, "facing") == Some(FACE_NAMES[opposite(face)]))
}

/// BlockAntenna.findBase: the first side (down, north, south, west, east) with an advanced antenna.
pub(crate) fn find_base(block_at: &dyn Fn(usize) -> Option<String>) -> Option<usize> {
    BASE_FACES.into_iter().find(|f| block_at(*f).as_deref() == Some(ADVANCED))
}

/// canConnectEnergy: the block version from every side, the antennas from below only.
fn takes_from(block: &str, side: Option<Direction>) -> bool {
    block == CHARGER || matches!(side, None | Some(Direction::Down))
}

// ---- The charger block entity

type Fields = mod_api::item::containers::ModBlockEntityFields;

pub(crate) struct ChargerBlock;
pub(crate) struct Extension;
pub(crate) struct ChargerItem;

#[derive(Default)]
struct State {
    /// Chargers leaving: their energy, for the dropped item (`block_drops`).
    leaving: HashMap<Pos, i32>,
    placing_item: HashMap<u128, ItemStack>,
    placing: HashMap<(String, Pos), i32>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

pub(crate) fn register_parts(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("wireless_charger").blocks(&CHARGERS).build();
    r.block_entity_part(&ty, ChargerBlock).expect("enderio:wireless_charger is a native block entity type");
    r.block_entity_capability_before_game(&ENERGY, &ty, |level, at, state, _, offer| {
        if level.state_block(state).is_some_and(|b| takes_from(b, at.side)) {
            offer.offer(|| Box::new(ChargerEnergy(at)));
        }
    });
    for id in CHARGERS {
        // (block_entity_part attaches ChargerBlock to these blocks too.)
        let k = r.item_key(id);
        r.item_part(k, ChargerItem);
    }
    let k = r.block_key(EXTENSION);
    r.block_part(k, Extension);
}

fn stored(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<(BlockEntityRef, i32)> {
    let entity = host.block_entity(level, pos)?;
    let e = gi(&entity.data(host)?, KEY, 0);
    Some((entity, e.clamp(0, BUFFER)))
}

fn set_stored(host: &mut dyn ServerHost, entity: BlockEntityRef, v: i32) -> bool {
    let mut c = Compound::new();
    si(&mut c, KEY, v.clamp(0, BUFFER));
    entity.merge_keep(host, c).is_ok()
}

fn charger_block(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<String> {
    let id = level.block(host, pos)?.id(host)?.to_owned();
    is_charger(&id).then_some(id)
}

/// isActive (always true for a charger that is there); a charger that went is forgotten (getChargers' cleanup).
fn active(host: &mut dyn ServerHost, dim: &str, pos: Pos) -> bool {
    let present = host.level(dim).and_then(|l| charger_block(&*host, l, pos)).is_some();
    if !present {
        deregister(dim, pos);
    }
    present
}

/// takeEnergy.
fn take(host: &mut dyn ServerHost, dim: &str, pos: Pos, max: i32) -> i32 {
    let Some(level) = host.level(dim) else { return 0 };
    let Some((entity, have)) = stored(&*host, level, pos) else { return 0 };
    let n = have.min(max.max(0));
    if n > 0 && set_stored(host, entity, have - n) { n } else { 0 }
}

/// TileWirelessCharger.doUpdate: registers itself (and again when its extensions change its range).
fn tick(host: &mut dyn ServerHost, pos: Pos, f: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(text) = level.block_state(&*host, pos).and_then(|s| host.block_state_string(s)) else { return };
    let Some(range) = range_of(&text, pos) else { return };
    if let Some(e) = st(|s| s.placing.remove(&(dim.clone(), pos))) {
        // BlockEio.onBlockPlacedBy: the item's energy (readCustomNBT).
        si(&mut f.nbt, KEY, e.clamp(0, BUFFER));
    }
    if registered(&dim, pos) != Some(range) {
        register(&dim, pos, Charger { range, active, take });
    }
    // WirelessRenderMapper: the block version draws its lit front while active, and isActive is always true.
    if block_of(&text) == CHARGER && prop(&text, "active") != Some("true") {
        set_prop(host, pos, "active", "true");
    }
}

/// ENERGY of a charger (ILegacyPoweredTile.Receiver through InternalRecieverTileWrapper): up to 10,000 a call.
pub(crate) struct ChargerEnergy(pub BlockSide);

impl EnergyHandler for ChargerEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        stored(&*host, self.0.level, self.0.pos).map_or(0, |(_, e)| e as u32)
    }

    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        BUFFER as u32
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((entity, have)) = stored(&*host, self.0.level, self.0.pos) else { return Ok(0) };
        // PowerHandlerUtil.recieveInternal: min(maxReceive, getMaxEnergyRecieved, room).
        let n = (amount.min(i32::MAX as u32) as i32).min(INTAKE).min(BUFFER - have).max(0);
        Ok(if n > 0 && set_stored(host, entity, have + n) { n as u32 } else { 0 })
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

// ---- Players' items (WirelessChargerController.onPlayerTick, TileWirelessCharger.chargeItems)

/// The player's slots in the order Java charges them: armour (feet to head), the main inventory, the off hand.
const ARMOUR: [i32; 4] = [100, 101, 102, 103];
const OFF_HAND: [i32; 1] = [-106];

/// The end of a player's server tick (not a spectator's): the chargers in reach charge the player's items.
pub(crate) fn player_tick(host: &mut dyn ServerHost, player: PlayerRef) {
    if player.is_spectator(&*host).unwrap_or(false) {
        return;
    }
    let Some(uuid) = player.entity().uuid(host) else { return };
    let Some(at) = player.entity().block_position(&*host) else { return };
    let dim = host.dimension().to_owned();
    for (pos, ch) in chargers_at(&dim, at) {
        if !(ch.active)(host, &dim, pos) {
            continue;
        }
        if charge_player(host, &dim, pos, uuid) && single_charger() {
            return;
        }
    }
}

fn charge_player(host: &mut dyn ServerHost, dim: &str, pos: Pos, uuid: u128) -> bool {
    let main: Vec<i32> = (0..36).collect();
    let mut res = charge_items(host, dim, pos, uuid, &ARMOUR);
    res |= charge_items(host, dim, pos, uuid, &main);
    res |= charge_items(host, dim, pos, uuid, &OFF_HAND);
    // Baubles: no 26.3 equivalent (the vanilla inventory has no accessory slots).
    res
}

/// chargeItems: up to OUTPUT from the charger's store, item by item, to items alone in their slot that take energy.
fn charge_items(host: &mut dyn ServerHost, dim: &str, pos: Pos, uuid: u128, slots: &[i32]) -> bool {
    let Some(level) = host.level(dim) else { return false };
    let Some((entity, have)) = stored(&*host, level, pos) else { return false };
    let mut left = have;
    let mut available = OUTPUT.min(have);
    let mut charged = false;
    for &slot in slots {
        if available <= 0 {
            break;
        }
        let place = ItemPlace::PlayerSlot { player: uuid, slot };
        if place.amount(host) != 1 {
            continue;
        }
        let Some(cap) = place.capability(host, &ITEM_ENERGY) else { continue };
        let (cur, max) = (cap.amount(host), cap.capacity(host));
        if cur >= max {
            continue;
        }
        let can_use = (available as u32).min(max - cur);
        let used = host.transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, can_use).unwrap_or(0).min(can_use))).unwrap_or(0);
        if used > 0 {
            left -= used as i32;
            available -= used as i32;
            charged = true;
        }
    }
    if left != have {
        set_stored(host, entity, left);
    }
    charged
}

// ---- The multiblock: the advanced antenna's connectors and its extensions

fn text_at(level: &dyn LevelHost, pos: Pos) -> Option<String> {
    level.block_state(pos).and_then(|s| level.state_string(s))
}

/// getActualState of the advanced antenna: each side shows the connector while an extension hangs on it.
fn with_connectors(level: &dyn LevelHost, state: BlockState, pos: Pos) -> BlockState {
    let mut out = state;
    for f in CONNECTOR_FACES {
        let neighbour = text_at(level, step(pos, f));
        let v = if connects(neighbour.as_deref(), f) { "connector" } else { "dish" };
        out = level.state_with_property(out, FACE_NAMES[f], v).unwrap_or(out);
    }
    out
}

fn base_of(level: &dyn LevelHost, pos: Pos) -> Option<usize> {
    find_base(&|f| text_at(level, step(pos, f)).map(|t| block_of(&t).to_owned()))
}

#[mod_api::sunrise_part]
impl BlockPart for ChargerBlock {
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        if level.state_block(event.state) != Some(ADVANCED) {
            return None;
        }
        Some(Some(with_connectors(level, event.state, pa(event.context.pos))))
    }

    fn update_shape(&self, level: &mut dyn LevelTicksHost, event: &mut UpdateShapeEvent) -> Option<BlockState> {
        if level.state_block(event.state) != Some(ADVANCED) {
            return None;
        }
        let f = face_index(event.direction);
        if !CONNECTOR_FACES.contains(&f) {
            return None;
        }
        let neighbour = level.state_string(event.neighbour);
        let v = if connects(neighbour.as_deref(), f) { "connector" } else { "dish" };
        level.state_with_property(event.state, FACE_NAMES[f], v)
    }

    /// onBlockActivated with an empty main hand: toggleRange.
    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        range_click(side, event.click, event.click.pos)
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for ChargerBlock {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, tick);
    }

    /// invalidate: deregisterCharger; the energy goes onto the dropped item.
    fn pre_remove_side_effects(&self, _level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos = pa(event.pos);
        deregister_everywhere(pos);
        let e = gi(event.entity.nbt(), KEY, 0);
        if e > 0 {
            st(|s| s.leaving.insert(pos, e));
        }
    }

    /// onChunkUnload: deregisterCharger (it registers again when it loads).
    fn on_chunk_unloaded(&self, host: HostSide, event: &mut OnChunkUnloadedEvent<'_>) {
        if let HostSide::Server(host) = host {
            let dim = host.dimension().to_owned();
            deregister(&dim, event.pos);
        }
    }
}

#[mod_api::sunrise_part]
impl BlockPart for Extension {
    /// getStateForPlacement: it hangs on the advanced antenna beside it.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let f = base_of(level, pa(event.context.pos))?;
        level.state_with_property(event.state, "facing", FACE_NAMES[f]).map(Some)
    }

    /// canPlaceBlockAt: only beside an advanced antenna.
    fn can_survive(&self, level: LevelSide, event: &mut CanSurviveEvent) -> Option<bool> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let pos = pa(event.pos);
        // A level view that can't read the neighbours leaves the decision to the template (the server still decides).
        if BASE_FACES.iter().all(|f| level.block_state(step(pos, *f)).is_none()) {
            return None;
        }
        Some(base_of(level, pos).is_some())
    }

    /// neighborChanged: an extension whose antenna went moves to another one beside it, or drops.
    fn update_shape(&self, level: &mut dyn LevelTicksHost, event: &mut UpdateShapeEvent) -> Option<BlockState> {
        let text = level.state_string(event.state)?;
        let f = face_index(event.direction);
        if prop(&text, "facing") != Some(FACE_NAMES[f]) || level.state_block(event.neighbour) == Some(ADVANCED) {
            return None;
        }
        let pos = pa(event.pos);
        let gone = level.state_block(event.neighbour).map(str::to_owned);
        let other = find_base(&|g| if g == f { gone.clone() } else { text_at(&*level, step(pos, g)).map(|t| block_of(&t).to_owned()) });
        match other {
            Some(g) => level.state_with_property(event.state, "facing", FACE_NAMES[g]),
            None => level.block_state_id("minecraft:air"),
        }
    }

    /// onBlockActivated with an empty main hand: the antenna's toggleRange (getParent).
    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let pos = event.click.pos;
        let text = match &side {
            HostSide::Server(h) => h.level(h.dimension()).and_then(|l| l.block_state(&**h, pos)).and_then(|s| h.block_state_string(s)),
            HostSide::Client(h) => h.level(h.dimension()).and_then(|l| l.block_state(&**h, pos)).and_then(|s| h.block_state_string(s)),
        }?;
        let f = FACE_NAMES.iter().position(|n| Some(*n) == prop(&text, "facing"))?;
        range_click(side, event.click, step(pos, f))
    }
}

// ---- Keeping the energy on the item

pub(crate) fn block_drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) {
    let Some(block) = level.state_block(event.state).filter(|b| is_charger(b)).map(str::to_owned) else { return };
    let Some(e) = st(|s| s.leaving.remove(&pa(event.pos))) else { return };
    let Some(key) = item_key(&block) else { return };
    for i in 0..event.drops.len() {
        let Some(mut d) = event.drops.get(i).filter(|d| d.stack().is_some_and(|s| s.item() == key)).and_then(|d| d.to_item_drop()) else { continue };
        let mut c = custom_data(&d.stack).unwrap_or_default();
        si(&mut c, KEY, e);
        set_custom_data(&mut d.stack, c);
        let _ = event.drops.replace(i, d);
        return;
    }
}

pub(crate) fn entity_place(host: &mut dyn ServerHost, event: &EntityPlaceEvent) {
    let Some(state) = host.block_state_string(event.state) else { return };
    if !is_charger(block_of(&state)) {
        return;
    }
    let Some(p) = event.placer.and_then(|e| e.uuid(host)) else { return };
    let dim = host.dimension().to_owned();
    st(|s| {
        if let Some(stack) = s.placing_item.remove(&p)
            && let Some(e) = custom_data(&stack).map(|c| gi(&c, KEY, 0)).filter(|e| *e > 0)
        {
            s.placing.insert((dim, pa(event.pos)), e);
        }
    });
}

#[mod_api::sunrise_part]
impl ItemPart for ChargerItem {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        server_use_on(host, |_| {
            let (stack, player) = (event.stack.clone(), event.player);
            st(|s| s.placing_item.insert(player, stack));
            Flow::Continue
        })
    }
}

// ---- The range display (TileWirelessCharger.toggleRange, RangeParticle), on the client

/// The chargers showing their range on this client: dimension, position and the game time it was switched on.
static SHOWING: Mutex<Vec<(String, Pos, i64)>> = Mutex::new(Vec::new());
/// RangeParticle: INIT_TIME and AGE_LIMIT.
const GROW_TICKS: f64 = 20.0;
const SHOW_LIMIT: i64 = 12_000;
/// TileWirelessCharger.color: (0.41568628, 0.23921569, 0.49019608, 0.4) as ARGB.
const RANGE_COLOUR: u32 = 0x666A_3D7D;

fn range_click(side: HostSide<'_>, click: &BlockClick<'_>, charger: Pos) -> Option<InteractionResult> {
    if click.hand != Hand::Main || click.stack.is_some() {
        return None;
    }
    if let HostSide::Client(host) = side {
        let dim = host.dimension().to_owned();
        let now = host.level(&dim).and_then(|l| l.game_time(&*host)).unwrap_or(0);
        let mut g = SHOWING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = g.iter().position(|(d, p, _)| *d == dim && *p == charger) {
            g.remove(i);
        } else {
            g.push((dim, charger, now));
        }
    }
    Some(InteractionResult::Success)
}

/// RangeParticle.scale: the box grown from the block's centre by `scale`, 0.01 wider on each side.
pub(crate) fn grown(pos: Pos, range: (Pos, Pos), scale: f64) -> ([f64; 3], [f64; 3]) {
    let c = centre(pos);
    let lerp = |a: f64, b: i32| a * (1.0 - scale) + f64::from(b) * scale;
    let lo = [lerp(c[0], range.0[0]) - 0.01, lerp(c[1], range.0[1]) - 0.01, lerp(c[2], range.0[2]) - 0.01];
    let hi = [lerp(c[0], range.1[0]) + 0.01, lerp(c[1], range.1[1]) + 0.01, lerp(c[2], range.1[2]) + 0.01];
    (lo, hi)
}

pub(crate) fn draw_ranges(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let dim = host.dimension().to_owned();
    let Some(level) = host.level(&dim) else { return };
    let now = level.game_time(host).unwrap_or(0);
    let mut g = SHOWING.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_empty() {
        return;
    }
    // isAlive: the charger is still there and the box is younger than its limit.
    g.retain(|(d, p, t)| *d != dim || (now - *t < SHOW_LIMIT && level.block(host, *p).and_then(|b| b.id(host)).is_some_and(is_charger)));
    let mut quads = Vec::new();
    for (_, pos, t) in g.iter().filter(|(d, _, _)| *d == dim) {
        let Some(text) = level.block_state(host, *pos).and_then(|s| host.block_state_string(s)) else { continue };
        let Some(range) = range_of(&text, *pos) else { continue };
        let scale = ((now - *t) as f64 / GROW_TICKS).clamp(0.0, 1.0);
        let (a, b) = grown(*pos, range, scale);
        let c = [
            [a[0], a[1], a[2]],
            [b[0], a[1], a[2]],
            [b[0], a[1], b[2]],
            [a[0], a[1], b[2]],
            [a[0], b[1], a[2]],
            [b[0], b[1], a[2]],
            [b[0], b[1], b[2]],
            [a[0], b[1], b[2]],
        ];
        for [i, j, k, l] in [[0, 1, 2, 3], [7, 6, 5, 4], [0, 4, 5, 1], [2, 6, 7, 3], [0, 3, 7, 4], [1, 5, 6, 2]] {
            // Java draws it with culling off: both windings.
            quads.push(WorldQuad::new([c[i], c[j], c[k], c[l]], RANGE_COLOUR, WorldDepth::Tested));
            quads.push(WorldQuad::new([c[l], c[k], c[j], c[i]], RANGE_COLOUR, WorldDepth::Tested));
        }
    }
    if !quads.is_empty() {
        let _ = draw.quads(&quads);
    }
}

// ---- The probe (ITEProxy: an extension shows its antenna's energy)

/// Jade lines for an extension: its antenna's stored energy. Whether the block was an extension.
#[cfg(feature = "jade")]
pub(crate) fn jade_lines(host: &mut dyn ServerHost, req: &::jade::Request, out: &mut Vec<::jade::Line>) -> bool {
    if req.block != EXTENSION {
        return false;
    }
    let Some(level) = host.level(&req.dimension) else { return true };
    let Some(text) = level.block_state(&*host, req.pos).and_then(|s| host.block_state_string(s)) else { return true };
    let Some(f) = FACE_NAMES.iter().position(|n| Some(*n) == prop(&text, "facing")) else { return true };
    if let Some((_, e)) = stored(&*host, level, step(req.pos, f)) {
        let line = format!("{} / {} µI", crate::machine::commas(i64::from(e)), crate::machine::commas(i64::from(BUFFER)));
        out.push(::jade::Line::text(line));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn always(_: &mut dyn ServerHost, _: &str, _: Pos) -> bool {
        true
    }
    fn give(_: &mut dyn ServerHost, _: &str, _: Pos, max: i32) -> i32 {
        max.min(10)
    }

    #[test]
    fn ranges_are_inclusive_boxes() {
        let r = ([0, 0, 0], [4, 4, 4]);
        assert!(contains(&r, [0, 4, 2]));
        assert!(!contains(&r, [5, 0, 0]));
        assert!(!contains(&r, [0, -1, 0]));
    }

    #[test]
    fn chargers_in_reach_come_nearest_first_per_dimension() {
        let ch = Charger { range: ([-8, -8, -8], [8, 8, 8]), active: always, take: give };
        register("overworld", [6, 0, 0], ch);
        register("overworld", [1, 0, 0], ch);
        register("nether", [0, 0, 0], ch);
        let found = chargers_at("overworld", [0, 0, 0]);
        assert_eq!(found.iter().map(|(p, _)| *p).collect::<Vec<_>>(), vec![[1, 0, 0], [6, 0, 0]]);
        assert!(chargers_at("overworld", [50, 0, 0]).is_empty());
        assert_eq!(registered("overworld", [6, 0, 0]), Some(([-8, -8, -8], [8, 8, 8])));
        deregister("overworld", [1, 0, 0]);
        deregister("overworld", [6, 0, 0]);
        deregister("nether", [0, 0, 0]);
        assert!(chargers_at("overworld", [0, 0, 0]).is_empty());
        assert_eq!(registered("overworld", [6, 0, 0]), None);
    }

    #[test]
    fn ranges_follow_java_boxes() {
        // BoundingBox(pos).expand(16): pos - 16 to pos + 17, both ends included.
        assert_eq!(range_of("enderio:wireless_charger[active=true]", [0, 64, 0]), Some(([-16, 48, -16], [17, 81, 17])));
        assert_eq!(range_of("enderio:wireless_charger_antenna", [10, 0, 10]), Some(([-14, -24, -14], [35, 25, 35])));
        let plain = "enderio:wireless_charger_antenna_advanced[east=dish,north=dish,south=dish,up=dish,west=dish]";
        assert_eq!(range_of(plain, [0, 0, 0]), Some(([-64, -64, -64], [65, 65, 65])));
        let up_west = "enderio:wireless_charger_antenna_advanced[east=dish,north=dish,south=dish,up=connector,west=connector]";
        assert_eq!(range_of(up_west, [0, 0, 0]), Some(([-192, -64, -64], [65, 193, 65])));
        assert_eq!(range_of("enderio:wireless_charger_antenna_extension[facing=down]", [0, 0, 0]), None);
    }

    #[test]
    fn extensions_connect_only_when_hanging_on_the_antenna() {
        // An extension above the antenna hangs on its bottom (facing down): the antenna's up side connects.
        assert!(connects(Some("enderio:wireless_charger_antenna_extension[facing=down]"), 1));
        assert!(!connects(Some("enderio:wireless_charger_antenna_extension[facing=east]"), 1));
        // East of the antenna, the extension's antenna is to its west.
        assert!(connects(Some("enderio:wireless_charger_antenna_extension[facing=west]"), 5));
        assert!(!connects(Some("minecraft:stone"), 5));
        assert!(!connects(None, 2));
    }

    #[test]
    fn find_base_skips_up_and_keeps_java_order() {
        let only_up = |f: usize| (f == 1).then(|| ADVANCED.to_owned());
        assert_eq!(find_base(&only_up), None);
        let north_and_east = |f: usize| matches!(f, 2 | 5).then(|| ADVANCED.to_owned());
        assert_eq!(find_base(&north_and_east), Some(2));
        let below = |f: usize| Some(if f == 0 { ADVANCED } else { "minecraft:air" }.to_owned());
        assert_eq!(find_base(&below), Some(0));
    }

    #[test]
    fn antennas_take_energy_only_from_below() {
        assert!(takes_from(CHARGER, Some(Direction::North)));
        assert!(takes_from(ANTENNA, Some(Direction::Down)));
        assert!(!takes_from(ANTENNA, Some(Direction::Up)));
        assert!(!takes_from(ADVANCED, Some(Direction::East)));
        assert!(takes_from(ADVANCED, None));
    }

    #[test]
    fn the_range_box_grows_from_the_centre() {
        let range = ([-16, -16, -16], [17, 17, 17]);
        let (a, b) = grown([0, 0, 0], range, 0.0);
        assert!((a[0] - 0.49).abs() < 1e-9 && (b[0] - 0.51).abs() < 1e-9);
        let (a, b) = grown([0, 0, 0], range, 1.0);
        assert!((a[1] + 16.01).abs() < 1e-9 && (b[2] - 17.01).abs() < 1e-9);
    }
}
