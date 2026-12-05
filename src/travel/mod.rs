//! Ender IO's travel system (base/teleport, machines/machine/teleport, base/item/{travelstaff, rodofreturn,
//! staffoflevity, coordselector}): travel anchors, the telepad and dialing device, the Staff of Traveling, the Rod of
//! Return, the Staff of Levity, the coordinate selector and location printouts.
//!
//! Where things run, as Java split them, with the server deciding:
//! - the client finds the anchors in view (`controller`: their block entities' client ticks), picks the one the look
//!   is on, draws the markers over them and reads the jump and sneak keys on an anchor; it only *asks*: a travel is a
//!   payload naming the target, which the server checks (the target is a visible, accessible travel block, in range,
//!   not obstructed, the item in the hand has the energy, the inhibitor lets it) before it moves the player;
//! - a blink is worked out on the server from the player's own eye and look;
//! - the anchors' and the telepad's settings, the dialing device's targets and the printouts' names are menu buttons
//!   or payloads the server checks (the owner, the open menu, the values) before it applies them.
//!
//! Numbers are TeleportConfig, TelePadConfig, ItemConfig and the capacitor keys' defaults (FIXED scalers).

pub(crate) mod access;
pub(crate) mod controller;
pub(crate) mod dialing;
pub(crate) mod items;
pub(crate) mod screens;
pub(crate) mod target;
pub(crate) mod telepad;

use crate::config;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};


// ---- Config (TeleportConfig, TelePadConfig, ItemConfig, capacitor_machines.xml)

/// defaultTeleportRangeBlocks: anchor to anchor.
pub(crate) fn range_blocks() -> i32 { config::i32(config::k::TELEPORT_DEFAULT_TELEPORT_RANGE_BLOCKS) }
/// defaultTeleportRangeItemToBlock: the staff to an anchor.
pub(crate) fn range_staff() -> i32 { config::i32(config::k::TELEPORT_DEFAULT_TELEPORT_RANGE_ITEM_TO_BLOCK) }
/// defaultTeleportRangeItem: the staff's blink.
pub(crate) fn range_blink() -> i32 { config::i32(config::k::TELEPORT_DEFAULT_TELEPORT_RANGE_ITEM) }
pub(crate) fn cost_staff() -> f32 { config::f32(config::k::TELEPORT_DEFAULT_TELEPORT_ENERGY_COST_ITEM_TO_BLOCK) }
pub(crate) fn cost_blink() -> f32 { config::f32(config::k::TELEPORT_DEFAULT_TELEPORT_ENERGY_COST_ITEM) }
/// blink.cooldown: ticks between blinks (10).
pub(crate) fn blink_delay() -> i64 { config::int(config::k::BLINK_COOLDOWN) }
/// blink.enableBlink: travel items may blink at all.
pub(crate) fn enable_blink() -> bool { config::bool(config::k::BLINK_ENABLE_BLINK) }
pub(crate) fn visual_scale() -> f32 { config::f32(config::k::TELEPORT_VISUAL_SCALE) }
/// blink.enableOffHandTravel / enableOffHandBlink.
pub(crate) fn enable_offhand_travel() -> bool { config::bool(config::k::BLINK_ENABLE_OFF_HAND_TRAVEL) }
pub(crate) fn enable_offhand_blink() -> bool { config::bool(config::k::BLINK_ENABLE_OFF_HAND_BLINK) }
/// blink.enableBlinkThroughSolidBlocks / NonSolidBlocks / UnbreakableBlocks.
pub(crate) fn blink_through_solid() -> bool { config::bool(config::k::BLINK_ENABLE_BLINK_THROUGH_SOLID_BLOCKS) }
pub(crate) fn blink_through_non_solid() -> bool { config::bool(config::k::BLINK_ENABLE_BLINK_THROUGH_NON_SOLID_BLOCKS) }
pub(crate) fn blink_through_unbreakable() -> bool { config::bool(config::k::BLINK_ENABLE_BLINK_THROUGH_UNBREAKABLE_BLOCKS) }
pub(crate) fn activate_jump() -> bool { config::bool(config::k::TELEPORT_ACTIVATE_JUMP) }
pub(crate) fn activate_sneak() -> bool { config::bool(config::k::TELEPORT_ACTIVATE_SNEAK) }

pub(crate) fn telepad_power_coeff() -> i32 { config::i32(config::k::TELEPAD_TELEPAD_POWER_COEFFICIENT) }
pub(crate) fn telepad_power_interdim() -> i32 { config::i32(config::k::TELEPAD_TELEPAD_POWER_INTERDIMENSIONAL) }
/// telepadFluidUse (the tank holds ten).
pub(crate) fn telepad_fluid_use() -> i32 { config::i32(config::k::TELEPAD_TELEPAD_FLUID_USE) }
pub(crate) fn telepad_tank() -> i32 { telepad_fluid_use() * 10 }
/// telepadFluidType (Ender Distillation by default).
pub(crate) fn telepad_fluid() -> String { config::fluid(config::k::TELEPAD_TELEPAD_FLUID_TYPE) }
/// telepadLockDimension / telepadLockCoords: the coordinates come from a printout, not the screen's fields.
pub(crate) fn telepad_lock_dim() -> bool { config::bool(config::k::TELEPAD_TELEPAD_LOCK_DIMENSION) }
pub(crate) fn telepad_lock_coords() -> bool { config::bool(config::k::TELEPAD_TELEPAD_LOCK_COORDS) }
pub(crate) fn telepad_is_anchor() -> bool { config::bool(config::k::TELEPAD_TELEPAD_IS_TRAVEL_ANCHOR) }
/// block_tele_pad intake / buffer / use (FIXED).
pub(crate) const TELEPAD_INTAKE: i32 = 4000;
pub(crate) const TELEPAD_BUFFER: i32 = 100_000;
pub(crate) const TELEPAD_USE: i32 = 4000;

/// block_dialing_device intake / buffer / use / use_teleport / use_paper (FIXED).
pub(crate) const DIALER_INTAKE: i32 = 80;
pub(crate) const DIALER_BUFFER: i32 = 100_000;
pub(crate) const DIALER_USE: i32 = 5;
pub(crate) const DIALER_USE_TELEPORT: i32 = 1000;
pub(crate) const DIALER_USE_PAPER: i32 = 1000;

pub(crate) fn rod_storage() -> i32 { config::i32(config::k::RODOFRETURN_POWER_STORAGE) }
pub(crate) fn rod_ticks() -> i32 { config::i32(config::k::RODOFRETURN_TICKS_TO_ACTIVATE) }
pub(crate) fn rod_recharge_ticks() -> i32 { config::i32(config::k::RODOFRETURN_TICKS_TO_RECHARGE) }
pub(crate) fn rod_fluid_storage() -> i32 { config::i32(config::k::RODOFRETURN_FLUID_STORAGE) }
pub(crate) fn rod_fluid_use() -> i32 { config::i32(config::k::RODOFRETURN_FLUID_USE_PER_TELEPORT) }
pub(crate) fn rod_rf_per_tick() -> i32 { config::i32(config::k::RODOFRETURN_ENERGY_PER_TICK) }
pub(crate) fn rod_target_anywhere() -> bool { config::bool(config::k::RODOFRETURN_CAN_TARGET_ANYWHERE) }

pub(crate) fn levity_fluid_use() -> i32 { config::i32(config::k::STAFFOFLEVITY_FLUID_USE_PER_TELEPORT) }
pub(crate) fn levity_fluid_storage() -> i32 { config::i32(config::k::STAFFOFLEVITY_FLUID_STORAGE) }
pub(crate) fn levity_ticks_between() -> i64 { config::int(config::k::STAFFOFLEVITY_TICKS_BETWEEN_ACTIVATIONS) }
pub(crate) fn levity_seconds() -> i32 { config::i32(config::k::STAFFOFLEVITY_DURATION_SECONDS) }
/// staffOfLevity.fluidType (Vapor of Levity by default).
pub(crate) fn levity_fluid() -> String { config::fluid(config::k::STAFFOFLEVITY_FLUID_TYPE) }
/// rodOfReturn.fluidType (Ender Distillation by default).
pub(crate) fn rod_fluid() -> String { config::fluid(config::k::RODOFRETURN_FLUID_TYPE) }

pub(crate) const ANCHOR: &str = "enderio:travel_anchor";
pub(crate) const TELEPAD: &str = "enderio:telepad";
pub(crate) const DIALER: &str = "enderio:dialing_device";
pub(crate) const STAFF: &str = "enderio:staff_of_travelling";
pub(crate) const LEVITY: &str = "enderio:staff_of_levity";
pub(crate) const ROD: &str = "enderio:rod_of_return";
pub(crate) const SELECTOR: &str = "enderio:coordinate_selector";
pub(crate) const PRINTOUT: &str = "enderio:location_printout";

/// SoundRegistry: TRAVEL_SOURCE_BLOCK and _ITEM are the enderman's teleport, TELEPAD Ender IO's own.
pub(crate) const SOUND_TRAVEL: &str = "minecraft:entity.enderman.teleport";
pub(crate) const SOUND_TELEPAD: &str = "enderio:telepad.teleport";

/// TravelSource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Block,
    Staff,
    Blink,
    Telepad,
}

impl Source {
    pub(crate) fn range(self) -> i32 {
        match self {
            Source::Block => range_blocks(),
            Source::Staff => range_staff(),
            Source::Blink => range_blink(),
            Source::Telepad => 0,
        }
    }
    pub(crate) fn cost(self) -> f32 {
        match self {
            Source::Staff => cost_staff(),
            Source::Blink => cost_blink(),
            _ => 0.0,
        }
    }
    pub(crate) fn sound(self) -> &'static str {
        if self == Source::Telepad { SOUND_TELEPAD } else { SOUND_TRAVEL }
    }
    pub(crate) fn sound_source(self) -> SoundSource {
        match self {
            Source::Block | Source::Telepad => SoundSource::Blocks,
            _ => SoundSource::Players,
        }
    }
}

/// The inhibitor's hook: whether a teleport into (or out of) `pos` is refused (Java's TeleportEntityEvent cancelled by
/// BlockInhibitorObelisk.onTeleport). The staff, the blink and the telepad all go through `teleport_entity`, which asks
/// for each end; an active inhibitor whose range holds the block refuses it.
pub(crate) fn travel_blocked(level: LevelRef, pos: Pos) -> bool {
    let p = [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])];
    crate::obelisk::inhibited(Some(level.dimension_id()), p, p)
}

// ---- The server's state

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The anchor's (or telepad's) travel settings: GuiTravelAccessable / GuiAugmentedTravelAccessible.
    Settings,
    /// GuiTravelAuth: the access code of a protected anchor.
    Auth,
    /// GuiTelePad.
    Telepad,
    /// GuiDialingDevice.
    Dialer,
}

impl Mode {
    pub(crate) fn byte(self) -> u8 {
        match self {
            Mode::Settings => 0,
            Mode::Auth => 1,
            Mode::Telepad => 2,
            Mode::Dialer => 3,
        }
    }
    pub(crate) fn of(b: u8) -> Mode {
        match b {
            1 => Mode::Auth,
            2 => Mode::Telepad,
            3 => Mode::Dialer,
            _ => Mode::Settings,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    /// The travel menu each player has open: the dimension, the block and what it shows.
    pub open: HashMap<u128, (String, Pos, Mode)>,
    /// The menu being opened (menu_extra_data asks during the opening, before the old one's removal is done).
    pub pending: HashMap<u128, (String, Pos, Mode)>,
    /// The codes typed into GuiTravelAuth (ghost slots), by player.
    pub codes: HashMap<u128, [Option<ItemStack>; 5]>,
    /// The game time of each player's last blink and staff-of-levity use (lastBlickTick, lastActivationTick).
    pub blinked: HashMap<u128, i64>,
    pub levitated: HashMap<u128, i64>,
    /// The telepads' queues (TileTelePad.toTeleport), by dimension and master: transient, as Java's.
    pub queues: HashMap<(String, Pos), VecDeque<EntityRef>>,
    /// Telepad parts whose redstone input changed (neighbor_changed can't reach the entities): checked on the tick.
    pub redstone: HashSet<(String, Pos)>,
    /// Block entities to send to their clients at the end of the server tick.
    pub sync: HashSet<(String, Pos)>,
    /// Players whose menu closes on the next tick (an accepted access code).
    pub close: Vec<u128>,
    /// Menus to open again with another screen (player, dimension, block, screen, ticks to wait).
    pub reopen: Vec<(u128, String, Pos, Mode, i32)>,
    /// Blocks to set on the next server tick (state, from a hook that can't).
    pub sets: Vec<(String, Pos, String, String)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(crate) fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

pub(crate) fn queue_sync(dim: &str, pos: Pos) {
    st(|s| {
        s.sync.insert((dim.to_owned(), pos));
    });
}

// ---- Parts

/// The travel blocks' Part (anchors, telepads, the dialing device): their blocks and block entities.
pub(crate) struct Travel;
/// Their menus.
pub(crate) struct TravelMenus;

pub(crate) const CHANNEL: &str = "enderio:travel";

pub(crate) fn register(r: &mut dyn Registrar) {
    let blocks = [ANCHOR, TELEPAD, DIALER];
    let ty = r.block_entity_type("travel").blocks(&blocks).build();
    r.block_entity_part(&ty, Travel).expect("enderio:travel is a native block entity type");
    r.block_entity_capability_before_game(&ENERGY, &ty, |level, at, state, _, offer| {
        // The telepad's parts answer for their master (getMasterCapability); the dialer for itself.
        if matches!(level.state_block(state), Some(TELEPAD | DIALER)) {
            offer.offer(|| Box::new(telepad::TravelEnergy(at)));
        }
    });
    r.block_entity_capability_before_game(&ITEMS, &ty, |level, at, state, _, offer| {
        if matches!(level.state_block(state), Some(TELEPAD | DIALER)) {
            offer.offer(|| Box::new(telepad::TravelItems(at)) as Box<dyn ResourceHandler<ItemResource>>);
        }
    });
    r.block_entity_capability_before_game(&FLUIDS, &ty, |level, at, state, _, offer| {
        if level.state_block(state) == Some(TELEPAD) {
            offer.offer(|| Box::new(telepad::TelepadFluids(at)) as Box<dyn ResourceHandler<FluidResource>>);
        }
    });
    for (block, slots) in [(ANCHOR, 1usize), (TELEPAD, 2), (DIALER, 2)] {
        let k = r.block_key(block);
        // The anchor's menu has no slots of its own (ContainerTravelAccessable); a menu needs one, kept off the screen.
        let io: Vec<usize> = if slots == 2 { vec![0, 1] } else { Vec::new() };
        let (inputs, outputs) = if slots == 2 { (vec![0], vec![1]) } else { (Vec::new(), Vec::new()) };
        r.block_container(
            &k,
            ModContainer { slots, faces: std::array::from_fn(|_| io.clone()), inputs, outputs, insert_rules: Vec::new(), menu: Some(block.to_owned()) },
        );
        r.menu_part(block, TravelMenus);
        let _ = r.register_menu_screen(block, Arc::new(screens::menu_screen));
    }
    items::register(r);
    r.payload_handlers().registrar("1").play_to_server(PayloadId(CHANNEL.into()), Arc::new(FromClient));
}

// ---- Payloads (client to server): each one is checked before anything happens

pub(crate) const P_TRAVEL: u8 = 1;
pub(crate) const P_LABEL: u8 = 2;
pub(crate) const P_PRINTOUT_NEW: u8 = 3;
pub(crate) const P_PRINTOUT_NAME: u8 = 4;
/// A blink asked by a Dark Steel item with the travel upgrade (its use found no target to travel to).
pub(crate) const P_BLINK: u8 = 5;

pub(crate) fn send(host: &mut dyn ClientHost, bytes: Vec<u8>) {
    let _ = host.send_payload_to_server(&PayloadId(CHANNEL.into()), PayloadBytes(bytes));
}

pub(crate) fn put_i32(b: &mut Vec<u8>, v: i32) {
    b.extend_from_slice(&v.to_be_bytes());
}

pub(crate) fn put_str(b: &mut Vec<u8>, s: &str) {
    let s = &s.as_bytes()[..s.len().min(255)];
    b.push(s.len() as u8);
    b.extend_from_slice(s);
}

/// A reader over a payload's bytes.
pub(crate) struct Rd<'a>(pub &'a [u8]);

impl Rd<'_> {
    pub(crate) fn u8(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }
    pub(crate) fn i32(&mut self) -> Option<i32> {
        if self.0.len() < 4 {
            return None;
        }
        let v = i32::from_be_bytes([self.0[0], self.0[1], self.0[2], self.0[3]]);
        self.0 = &self.0[4..];
        Some(v)
    }
    pub(crate) fn pos(&mut self) -> Option<Pos> {
        Some([self.i32()?, self.i32()?, self.i32()?])
    }
    pub(crate) fn str(&mut self) -> Option<String> {
        let n = self.u8()? as usize;
        if self.0.len() < n {
            return None;
        }
        let s = String::from_utf8_lossy(&self.0[..n]).into_owned();
        self.0 = &self.0[n..];
        Some(s)
    }
}

struct FromClient;

impl IPayloadHandler for FromClient {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(player) = cx.player() else { return Ok(()) };
        let Ok(host) = cx.server_host() else { return Ok(()) };
        let mut r = Rd(&payload.0);
        match r.u8() {
            Some(P_TRAVEL) => controller::from_client(host, player, &mut r),
            Some(P_LABEL) => access::label_from_client(host, player, &mut r),
            Some(P_PRINTOUT_NEW) => items::printout_new(host, player, &mut r),
            Some(P_PRINTOUT_NAME) => items::printout_name(host, player, &mut r),
            Some(P_BLINK) => {
                if let Some(h) = r.u8() {
                    controller::blink(host, player, if h == 1 { Hand::Off } else { Hand::Main });
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ---- Shared server helpers

pub(crate) fn block_at(host: &dyn Host, level: LevelRef, pos: Pos) -> String {
    level.block(host, pos).and_then(|b| b.id(host).map(str::to_owned)).unwrap_or_default()
}

/// A block state's property, read from its full name (`enderio:telepad[part=n]`).
pub(crate) fn prop(state: &str, key: &str) -> Option<String> {
    let inner = state.split_once('[')?.1.strip_suffix(']')?;
    inner.split(',').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.to_owned()))
}

/// The block a state is of (`enderio:telepad`).
pub(crate) fn state_id(host: &dyn Host, s: BlockState) -> String {
    host.block_state_string(s).map(|s| s.split('[').next().unwrap_or("").to_owned()).unwrap_or_default()
}

pub(crate) fn state_prop(host: &dyn Host, level: LevelRef, pos: Pos, key: &str) -> Option<String> {
    let s = level.block_state(host, pos)?;
    prop(&host.block_state_string(s)?, key)
}

pub(crate) fn data_of(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<(BlockEntityRef, Compound)> {
    let e = host.block_entity(level, pos)?;
    let n = e.data(host)?;
    Some((e, n))
}

/// Writes `c` into the block entity at `pos` and sends it to the clients at the tick's end.
pub(crate) fn write(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, c: Compound) -> bool {
    let Some(e) = host.block_entity(level, pos) else { return false };
    let ok = matches!(e.merge_keep(host, c), Ok(true));
    queue_sync(level.dimension_id(), pos);
    ok
}

pub(crate) fn player_ref(host: &dyn Host, uuid: u128) -> Option<(PlayerRef, LevelRef)> {
    let p = host.player(uuid)?;
    let l = p.entity().level(host)?;
    Some((p, l))
}

pub(crate) fn dim_of(level: LevelRef) -> String {
    level.dimension_id().to_owned()
}

pub(crate) fn action_bar(host: &mut dyn ServerHost, player: PlayerRef, key: &str, args: Vec<Text>) {
    let _ = player.action_bar(host, Text::translate(key, args));
}

pub(crate) fn chat(host: &mut dyn ServerHost, player: PlayerRef, key: &str, args: Vec<Text>) {
    let _ = player.tell(host, Text::translate(key, args));
}

pub(crate) fn hand_stack(host: &dyn Host, player: PlayerRef, hand: Hand) -> Option<ItemStack> {
    LivingRef::new(player.entity()).with_hand_item(host, hand, |s| s.project()).flatten()
}

pub(crate) fn set_hand(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, stack: Option<ItemStack>) {
    let _ = LivingRef::new(player.entity()).set_hand_item(host, hand, stack);
}

pub(crate) fn game_time(host: &dyn Host, level: LevelRef) -> i64 {
    level.game_time(host).unwrap_or(0)
}

// ---- Hooks (called from lib.rs)

/// The server tick's end: the block entities changed this tick go to their clients; queued block changes; the
/// telepads' redstone.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let (sets, redstone) = st(|s| (std::mem::take(&mut s.sets), std::mem::take(&mut s.redstone)));
    for (dim, pos, key, value) in sets {
        if let Some(level) = host.level(&dim) {
            let _ = set_prop_in(host, level, pos, &key, &value);
        }
    }
    for (dim, pos) in redstone {
        if let Some(level) = host.level(&dim) {
            telepad::redstone(host, level, &dim, pos);
        }
    }
    for player in st(|s| std::mem::take(&mut s.close)) {
        if let Some(menu) = host.player(player).and_then(|p| p.container_menu(&*host)) {
            let _ = menu.close_container(host);
        }
    }
    let due = st(|s| {
        for r in s.reopen.iter_mut() {
            r.4 -= 1;
        }
        let due: Vec<_> = s.reopen.iter().filter(|r| r.4 <= 0).cloned().collect();
        s.reopen.retain(|r| r.4 > 0);
        due
    });
    for (player, dim, pos, mode, _) in due {
        if let (Some(p), Some(level)) = (host.player(player), host.level(&dim)) {
            access::open(host, p, level, pos, mode);
        }
    }
    let sync = st(|s| std::mem::take(&mut s.sync));
    for (dim, pos) in sync {
        if let Some(level) = host.level(&dim) {
            sync_in(host, level, pos);
        }
    }
}

/// `menu_extra_data`: what a travel menu shows (its mode; the dialer's telepad).
pub(crate) fn menu_extra_data(host: &mut dyn ServerHost, event: &MenuExtraDataEvent<'_>) -> Option<Vec<u8>> {
    if !matches!(event.block, ANCHOR | TELEPAD | DIALER) {
        return None;
    }
    let (dim, pos, mode) = st(|s| s.pending.get(&event.player).or_else(|| s.open.get(&event.player)).cloned())?;
    if pos != event.pos {
        return None;
    }
    let mut b = vec![mode.byte()];
    if mode == Mode::Dialer
        && let Some(level) = host.level(&dim)
        && let Some(tp) = dialing::find_telepad(&*host, level, pos)
    {
        b.push(1);
        for v in tp {
            put_i32(&mut b, v);
        }
    }
    Some(b)
}

pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    items::tooltip(host, stack, lines);
}

pub(crate) fn client_tick_post(host: &mut dyn ClientHost) {
    controller::client_tick(host);
    screens::client_tick(host);
}

pub(crate) fn movement_input_update(host: &dyn ClientHost, event: &mut MovementInputUpdateEvent<'_>) {
    controller::input(host, event);
}

pub(crate) fn submit_custom_geometry(host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    controller::draw(host, event);
}

pub(crate) fn living_entity_use_item_finish(host: HostSide, event: &mut LivingEntityUseItemFinishEvent<'_>) {
    if let HostSide::Server(host) = host {
        items::rod_finish(host, event);
    }
}

pub(crate) use crate::machine::Fields;

#[mod_api::sunrise_part]
impl BlockPart for Travel {
    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let host = match side {
            HostSide::Server(host) => host,
            HostSide::Client(host) => return client_click(&*host),
        };
        let (p, level) = player_ref(&*host, event.click.player)?;
        // A sneaking click with an item goes to the item (a printout, the rod: doesSneakBypassUse).
        if sneaking(&*host, p) {
            return None;
        }
        click(host, p, level, event.click.pos)
    }

    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let host = match side {
            HostSide::Server(host) => host,
            HostSide::Client(host) => return client_click(&*host),
        };
        let (p, level) = player_ref(&*host, event.click.player)?;
        if sneaking(&*host, p) {
            return None;
        }
        click(host, p, level, event.click.pos)
    }

    fn set_placed_by(&self, host: &mut dyn ServerHost, event: &mut SetPlacedByEvent<'_>) {
        let (level, pos) = (event.level, event.pos);
        let block = state_id(&*host, event.state);
        if matches!(block.as_str(), ANCHOR | TELEPAD) {
            access::placed(host, level, pos, event.placer);
        }
        if block == TELEPAD {
            telepad::placed(host, level, pos);
        }
    }

    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        if level.state_block(event.state)? != DIALER {
            return None;
        }
        dialing::state_for_placement(level, event).map(Some)
    }

    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        if level.state_block(event.state) == Some(TELEPAD) {
            telepad::neighbor_changed(level, event.dimension.key().id(), pa(event.pos));
        }
    }

    /// BlockTravelAnchor.removedByPlayer: the owner's to break, or anyone's when public.
    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, event: &mut OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        let (_, level) = player_ref(&*host, event.player)?;
        let block = state_id(&*host, event.state);
        if !matches!(block.as_str(), ANCHOR | TELEPAD) {
            return None;
        }
        let (_, n) = data_of(&*host, level, event.pos)?;
        if access::may_harvest(host, event.player, &n, event.will_harvest) { None } else { Some(false) }
    }
}

/// The client's side of a click on a travel block (BlockEio.onBlockActivated): taken, so the item in the hand isn't
/// used too, unless sneaking.
fn client_click(host: &dyn ClientHost) -> Option<InteractionResult> {
    let sneak = host.local_player().is_some_and(|p| sneaking(host, p));
    (!sneak).then_some(InteractionResult::Success)
}

/// A click on a travel block: the anchor's settings, the telepad's screen, the dialer's.
fn click(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, pos: Pos) -> Option<InteractionResult> {
    match block_at(&*host, level, pos).as_str() {
        ANCHOR => access::anchor_click(host, p, level, pos),
        TELEPAD => telepad::click(host, p, level, pos),
        DIALER => {
            access::open(host, p, level, pos, Mode::Dialer);
            Some(InteractionResult::SuccessServer)
        }
        _ => None,
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Travel {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, |host, pos, e| {
            let Some(level) = here(&*host) else { return };
            match block_at(&*host, level, pos).as_str() {
                TELEPAD => telepad::tick(host, pos, e),
                DIALER => dialing::tick(host, pos, e),
                _ => {}
            }
        });
    }

    fn block_entity_client_tick(&self, event: &mut BlockEntityClientTickEvent<'_>) {
        let subject = &mut event.subject;
        let Some((pos, state, nbt)) = subject.with_view(|v| (v.position(), v.state(), v.nbt().clone())) else { return };
        let host = subject.host();
        controller::client_seen(&*host, pos, state, &nbt);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(event.entity.nbt().clone())
    }

    /// getMaxRenderDistanceSquared: TravelSource.getMaxDistanceSq (the staff's 256 blocks).
    fn block_entity_view_distance(&self, _host: &dyn ClientHost, event: &mut BlockEntityViewDistanceEvent<'_>) {
        if matches!(event.block, ANCHOR | TELEPAD) {
            event.distance = f64::from(range_staff());
        }
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        controller::submit_item(host, event);
    }
}

/// The menu a player has open, if it is the travel menu at `pos`.
fn opened(player: u128, pos: Option<Pos>) -> Option<(String, Pos, Mode)> {
    st(|s| s.open.get(&player).cloned()).filter(|o| Some(o.1) == pos)
}

#[mod_api::sunrise_part]
impl MenuPart for TravelMenus {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        // The telepad's settings and code screens hide its slots (the server knows which screen is open).
        let hidden = event.context.player.and_then(|p| opened(p, event.context.pos)).is_some_and(|o| matches!(o.2, Mode::Settings | Mode::Auth));
        if event.menu == ANCHOR || hidden {
            event.may_place = false;
            event.may_pickup = false;
            return;
        }
        // The INPUT slot takes a location printout (LOCATION_PRINTOUTS), one; the OUTPUT only gives.
        if event.slot == 0 {
            event.may_place = sid(event.stack) == PRINTOUT && target::Target::of_stack(event.stack).is_some();
            event.max_stack = 1;
        } else {
            event.may_place = false;
        }
        let _ = host;
    }

    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        let (player, id) = (event.context.player, event.context.id);
        let Some((dim, pos, mode)) = opened(player, event.context.pos) else { return };
        let carried = &mut *event.carried;
        scope_copy(&mut event.subject, |host, at, e| {
            if at != pos {
                return;
            }
            match mode {
                Mode::Settings | Mode::Auth => {
                    if id == access::B_BACK {
                        telepad::button(host, player, &dim, pos, &e.nbt, id);
                    } else {
                        access::button(host, player, pos, mode, e, id, carried);
                    }
                }
                Mode::Telepad => telepad::button(host, player, &dim, pos, &e.nbt, id),
                Mode::Dialer => dialing::button(host, player, &dim, pos, e, id),
            }
        });
    }

    fn menu_still_valid(&self, _context: &dyn LoopContext, event: &mut MenuStillValidEvent<'_>) {
        // The code screen of a protected anchor is opened from afar (PacketOpenAuthGui).
        if opened(event.player, event.pos).is_some_and(|o| o.2 == Mode::Auth) {
            event.valid = true;
        }
    }

    fn menu_removed(&self, _host: &mut dyn ServerHost, event: &mut MenuRemovedEvent<'_>) {
        st(|s| {
            s.open.remove(&event.uuid);
            s.codes.remove(&event.uuid);
        });
    }
}
