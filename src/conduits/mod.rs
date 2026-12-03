//! Ender IO 5.3.72's conduits (CC0, the Ender IO team) on the fork's API: the conduit bundle (`enderio:conduit_bundle`,
//! up to nine conduits, one per base type, kept in its block entity under Java's field names), the item, fluid, energy
//! and insulated redstone conduits and their networks, the per-side settings screen, the filters (item, fluid,
//! enchantment, soul, mod, power, existing and the redstone signal filters), facades, the probe and the Yeta wrench's
//! display modes.
//!
//! Everything a conduit moves goes through the fork's capabilities: items by `ITEMS`, fluids by `FLUIDS`, energy by
//! `ENERGY` (`move_resources` / `insert` / `extract` in `host.transaction`), so a conduit connects to any block that
//! answers one of them: our machines and capacitor banks, other fork mods, vanilla containers and cauldrons. The
//! bundle answers `ENERGY` and `FLUIDS` itself on its external faces (Java's PowerConduit / LiquidConduit handlers).
//! Redstone conduits read with `LevelRef::signal` and answer `block_signal`.
//! The ME conduit joins AE2's networks as one grid node per bundle (`me.rs`; every AE2 call in `me_ae2.rs`).

pub(crate) mod bundle;
pub(crate) mod caps;
pub(crate) mod data;
pub(crate) mod draw;
pub(crate) mod energy;
pub(crate) mod facades;
pub(crate) mod filters;
pub(crate) mod fluids;
pub(crate) mod items;
pub(crate) mod me;
pub(crate) mod me_ae2;
pub(crate) mod model;
pub(crate) mod nets;
pub(crate) mod redstone;
pub(crate) mod screen;
pub(crate) mod signal_filters;
pub(crate) mod ui;

pub(crate) mod hooks;

use crate::util::*;
use mod_api::*;
use model::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// A position in a dimension (`minecraft:overworld`).
pub(crate) type DPos = (String, Pos);

/// What the server keeps between hooks (one mod instance serves both sides: behind a lock, never held across a call
/// into the game, which may call back into us).
#[derive(Default)]
pub(crate) struct State {
    /// A neighbour changed: look at the external connections again on the next tick (onNeighborBlockChange).
    pub dirty: HashSet<DPos>,
    /// The bundle's arms changed: its block state follows on its next tick.
    pub shapes: HashSet<DPos>,
    /// Bundles to take away (the last conduit wrenched off).
    pub removals: HashSet<DPos>,
    /// The block's external redstone level (getExternalRedstoneLevel), until a neighbour changes.
    pub ext_signal: HashMap<DPos, i32>,
    /// Bundles whose neighbours changed: their redstone network reads its inputs again.
    pub rs_dirty: HashSet<DPos>,
    /// The dimension of each level a bundle ticked in.
    pub dims: HashMap<LevelRef, String>,
    /// The face each bundle's screen shows, and the stacks its three slots held when they were last matched up.
    pub open: HashMap<DPos, (usize, [Option<ItemStack>; 3])>,
    /// The tab the screen shows (whose conduit the slots mirror) and the filter screen open on slot 0 or 1.
    pub view: HashMap<DPos, (Base, Option<usize>)>,
    /// The bundle slots each player's open bundle screen hides (a bit each, as laid out when it opened), and screens
    /// to open again laid out for what they now show: (player, dimension, position, ticks left).
    pub hidden: HashMap<u128, u8>,
    pub reopen: Vec<(u128, String, Pos, i32)>,
    /// AbstractTankConduit.lastEmptyTick / numEmptyEvents, per conduit.
    pub empty_clicks: HashMap<DPos, (i64, u32)>,
    /// Bundles whose facade changed: their block (hardened or not) follows on the next level tick.
    pub harden: HashSet<DPos>,
}

pub(crate) static STATE: Mutex<Option<State>> = Mutex::new(None);

pub(crate) fn st<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// The server's view of one level, for the conduit logic (the ported `Game`).
pub(crate) struct Sv<'a> {
    pub host: &'a mut dyn ServerHost,
    pub level: LevelRef,
    pub dim: String,
}

impl<'a> Sv<'a> {
    /// The level the hook runs in (`host.dimension()`).
    pub(crate) fn here(host: &'a mut dyn ServerHost) -> Option<Self> {
        ensure_ids(&*host);
        let dim = host.dimension().to_owned();
        let level = host.level(&dim)?;
        st(|s| s.dims.insert(level, dim.clone()));
        Some(Sv { host, level, dim })
    }

    pub(crate) fn of(host: &'a mut dyn ServerHost, level: LevelRef) -> Option<Self> {
        ensure_ids(&*host);
        let dim = st(|s| s.dims.get(&level).cloned())?;
        Some(Sv { host, level, dim })
    }

    pub(crate) fn dp(&self, pos: Pos) -> DPos {
        (self.dim.clone(), pos)
    }

    pub(crate) fn block(&self, pos: Pos) -> String {
        self.level.block(&*self.host, pos).map(|b| b.id(&*self.host).unwrap_or_default().to_owned()).unwrap_or_default()
    }

    pub(crate) fn is_bundle(&self, pos: Pos) -> bool {
        is_bundle_id(&self.block(pos))
    }

    pub(crate) fn loaded(&self, pos: Pos) -> bool {
        self.level.is_loaded(&*self.host, pos)
    }

    pub(crate) fn data(&self, pos: Pos) -> Option<Compound> {
        self.host.block_entity(self.level, pos)?.data(&*self.host)
    }

    /// The bundle at `pos` as the world holds it (not the one ticking now: it's out of the world).
    pub(crate) fn bundle_at(&self, pos: Pos) -> Option<Vec<Conduit>> {
        if !self.is_bundle(pos) {
            return None;
        }
        Some(load(&self.data(pos)?))
    }

    pub(crate) fn merge(&mut self, pos: Pos, c: Compound) -> bool {
        let Some(e) = self.host.block_entity(self.level, pos) else { return false };
        e.merge_keep(self.host, c).is_ok()
    }

    /// A bundle's conduits written back (not the ticking one), its shape and its clients to follow.
    pub(crate) fn write_bundle(&mut self, pos: Pos, b: &[Conduit]) {
        let mut c = Compound::new();
        c.insert(js("conduits"), conduits_tag(b));
        self.merge(pos, c);
        let k = self.dp(pos);
        st(|s| s.shapes.insert(k));
        sync_in(self.host, self.level, pos);
    }

    pub(crate) fn sync(&mut self, pos: Pos) {
        sync_in(self.host, self.level, pos);
    }

    pub(crate) fn spawn(&mut self, pos: Pos, drops: Vec<ItemStack>) {
        let c = centre(pos);
        for d in drops {
            let _ = self.level.spawn_item(self.host, c[0], c[1], c[2], d, 10);
        }
    }

    pub(crate) fn sound(&mut self, pos: Pos, sound: &str, volume: f32, pitch: f32) {
        self.level.play_sound(self.host, sound, centre(pos), SoundSource::Blocks, volume, pitch, None);
    }

    pub(crate) fn game_time(&self) -> i64 {
        self.level.game_time(&*self.host).unwrap_or(0)
    }

    pub(crate) fn float(&mut self) -> f32 {
        level_random(self.host, self.level, |r| r.next_float()).unwrap_or(0.5)
    }

    pub(crate) fn energy_cap(&mut self, pos: Pos, d: usize) -> Option<Capability<dyn EnergyHandler>> {
        self.level.capability(self.host, &ENERGY, pos, Some(FACES[d]))
    }

    pub(crate) fn items_cap(&mut self, pos: Pos, d: usize) -> Option<Capability<dyn ResourceHandler<ItemResource>>> {
        self.level.capability(self.host, &ITEMS, pos, Some(FACES[d]))
    }

    pub(crate) fn fluids_cap(&mut self, pos: Pos, d: usize) -> Option<Capability<dyn ResourceHandler<FluidResource>>> {
        self.level.capability(self.host, &FLUIDS, pos, Some(FACES[d]))
    }

    /// A player in this level, and what they hold in the main hand.
    pub(crate) fn held(&self, player: u128) -> Option<ItemStack> {
        let p = self.host.player(player)?;
        LivingRef::new(p.entity()).with_hand_item(&*self.host, Hand::Main, |s| s.project()).flatten()
    }

    pub(crate) fn creative(&self, player: u128) -> bool {
        self.host.player(player).and_then(|p| p.is_creative(&*self.host)).unwrap_or(false)
    }

    pub(crate) fn sneaking(&self, player: u128) -> bool {
        self.host.player(player).is_some_and(|p| sneaking(&*self.host, p))
    }

    /// The player's eye and look (the server's own copy of them).
    pub(crate) fn eye_and_look(&self, player: u128) -> Option<([f64; 3], [f64; 3])> {
        let e = self.host.player(player)?.entity();
        Some((e.eye_position(&*self.host)?, e.view_vector(&*self.host)?))
    }

    pub(crate) fn action_bar(&mut self, player: u128, line: &str) {
        if let Some(p) = self.host.player(player) {
            let _ = p.action_bar(self.host, Text::literal(line));
        }
    }

    pub(crate) fn tell(&mut self, player: u128, line: &str) {
        if let Some(p) = self.host.player(player) {
            let _ = p.tell(self.host, Text::literal(line));
        }
    }

    /// One of what the player holds in the main hand taken (none from a creative player).
    pub(crate) fn use_one(&mut self, player: u128) {
        if self.creative(player) {
            return;
        }
        let Some(stack) = self.held(player) else { return };
        let place = ItemPlace::PlayerHand { player, hand: Hand::Main };
        let r = ItemResource::of(&stack);
        let _ = self.host.transaction(|host, tx| if place.extract(host, tx, &r, 1).unwrap_or(0) == 1 { Ok(()) } else { Err(()) });
    }

    /// `stack` given to the player (their inventory, else dropped at their feet).
    pub(crate) fn give(&mut self, player: u128, stack: ItemStack) {
        let place = ItemPlace::PlayerHand { player, hand: Hand::Main };
        let r = ItemResource::of(&stack);
        let n = stack.count();
        let went = self.host.transaction(|host, tx| Ok::<u32, ()>(place.insert(host, tx, &r, n).unwrap_or(0))).unwrap_or(0);
        if went < n {
            if let (Some(rest), Some(p)) = (with_count(&stack, n - went), self.host.player(player)) {
                let _ = p.drop_stack(self.host, rest, false);
            }
        }
    }

    /// The main hand's stack replaced.
    pub(crate) fn set_held(&mut self, player: u128, stack: Option<ItemStack>) {
        if let Some(p) = self.host.player(player) {
            let _ = LivingRef::new(p.entity()).set_hand_item(self.host, Hand::Main, stack);
        }
    }

    pub(crate) fn mark_dirty(&self, pos: Pos) {
        let k = self.dp(pos);
        st(|s| {
            s.dirty.insert(k.clone());
            s.shapes.insert(k);
        });
    }
}

/// A server line's text: the server has no language, so its lines are Ender IO's English (the key names it).
pub(crate) fn lang(_host: &dyn Host, _key: &str, english: &str) -> String {
    english.to_owned()
}

// ---- The Parts

/// The conduit bundle's block and block entity.
pub(crate) struct Bundle;
/// The conduit items, facades and the probe (their useOn), the wrench's display mode.
pub(crate) struct ConduitItem;
/// The bundle menu's slot rules.
pub(crate) struct BundleMenu;

/// Declares the bundle's block entity type, its parts and capabilities, and the items' parts.
pub(crate) fn register(r: &mut dyn Registrar) {
    let ty = r.block_entity_type("conduit_bundle").blocks(&[BUNDLE, BUNDLE_HARDENED]).build();
    r.block_entity_part(&ty, Bundle).expect("enderio:conduit_bundle is a native block entity type");
    r.block_entity_capability_before_game(&ENERGY, &ty, |_, at, _, _, offer| offer.offer(|| Box::new(caps::BundleEnergy(at))));
    r.block_entity_capability_before_game(&FLUIDS, &ty, |_, at, _, _, offer| offer.offer(|| Box::new(caps::BundleFluids(at))));
    // The settings slots only mirror the conduits' filters and upgrades: no hopper reaches them.
    r.block_entity_capability_before_game(&ITEMS, &ty, |_, _, _, _, offer| offer.offer(|| Box::new(caps::NoItems)));
    for d in &DEFS {
        let k = r.item_key(d.item);
        r.item_part(k, ConduitItem);
    }
    for id in facades::FACADES {
        let k = r.item_key(id);
        r.item_part(k, ConduitItem);
    }
    r.menu_part(BUNDLE, BundleMenu);
    // A filter's screen opened from the hand (Shift + use).
    filters::register_hand(r);
    let _ = r.register_menu_screen(BUNDLE, std::sync::Arc::new(screen::menu_screen));
}

#[mod_api::sunrise_part]
impl BlockPart for Bundle {
    fn explosion_resistance(&self, level: &dyn LevelHost, event: &mut ExplosionResistanceEvent<'_>) -> Option<f32> {
        facades::explosion_resistance(level, event)
    }

    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        bundle::use_on_bundle(host, event.click)
    }

    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        bundle::use_on_bundle(host, event.click)
    }

    fn neighbor_changed(&self, _level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        let k = (event.dimension.key().id().to_owned(), [event.pos.x, event.pos.y, event.pos.z]);
        st(|s| {
            s.dirty.insert(k.clone());
            s.ext_signal.remove(&k);
            s.rs_dirty.insert(k);
        });
    }

    fn is_signal_source(&self, _level: &dyn LevelHost, event: &mut IsSignalSourceEvent) {
        event.source = true;
    }

    fn block_signal(&self, _level: &dyn LevelHost, event: &mut BlockSignalEvent) {
        let dim = event.dimension.key().id().to_owned();
        event.signal = redstone::block_signal(&dim, [event.pos.x, event.pos.y, event.pos.z], face_index(event.face), event.direct);
    }

    fn should_redstone_wire_connect_to(&self, _level: &dyn LevelHost, event: &mut ShouldRedstoneWireConnectToEvent) {
        // canConnectRedstone: a face with a redstone conduit's external connection.
        let dim = event.dimension.key().id().to_owned();
        if let Some(d) = event.direction {
            event.connected = redstone::connects(&dim, [event.pos.x, event.pos.y, event.pos.z], face_index(d));
        }
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Bundle {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }


    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, bundle::tick);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut out = Compound::new();
        for k in ["conduits", "facadeType", "paintSource", "hz_layout"] {
            if let Some(v) = event.entity.nbt().get(&js(k)) {
                out.insert(js(k), v.clone());
            }
        }
        Some(out)
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        draw::submit(host, event);
    }

    fn menu_quick_move(&self, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        let (cs, slot) = (event.container_slots, event.slot);
        // An empty slot moves nothing (the menu's own quick move is still cancelled, as before).
        if let Some(stack) = event.stack.as_mut() {
            crate::util::scope_copy(&mut event.subject, |_, _, entity| screen::quick_move(entity, cs, slot, stack));
        }
        Flow::Cancel
    }

    fn pre_remove_side_effects(&self, _level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let mut drops = Vec::new();
        bundle::removed(event.entity.nbt(), &mut drops);
        // The settings slots' mirrors never spill; each conduit's own drops and the facade do.
        event.effects.set_keep_contents(true);
        for d in drops {
            let _ = event.effects.drop_slot(Some(d));
        }
    }
}

#[mod_api::sunrise_part]
impl ItemPart for ConduitItem {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        server_use_on(host, |host| bundle::item_use_on(host, event))
    }
}

#[mod_api::sunrise_part]
impl MenuPart for BundleMenu {
    fn menu_slot_rules(&self, _host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        screen::slot_rules(event);
    }

    /// Every id of a block's menu reaches `menu_button`, which checks its own ids, as every `clickMenuButton` reached
    /// the Java menu. Main drops a button id its menu's owner doesn't accept.
    fn menu_button_valid(&self, _host: &dyn Host, event: &mut MenuButtonValidEvent<'_>) -> Flow {
        if event.block.is_some() { Flow::Cancel } else { Flow::Continue }
    }

    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        // The bundle's block entity backs its menu.
        if event.context.pos.is_none() {
            return;
        }
        let (id, player) = (event.context.id, event.context.player);
        let carried = event.carried.clone();
        crate::util::scope_copy(&mut event.subject, |host, pos, entity| screen::menu_button(host, player, pos, entity, id, carried.as_ref()));
    }
}
