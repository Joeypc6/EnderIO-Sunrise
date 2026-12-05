//! Ender IO's redstone blocks and the cold fire: the self-resetting levers (base/block/lever), the block detectors
//! (base/block/detector), the exit rail (base/block/rail) and the cold fire with its igniter (base/block/coldfire,
//! base/item/coldfire).
//!
//! - **Levers:** the template is the vanilla lever (pull, sound, signal). A block entity counts the delay down while
//!   the lever is on (BlockSelfResettingLever schedules `delay` ticks on a click; the count starts at the first tick the
//!   lever is seen on, and survives a restart as the scheduled tick did). The inverted levers answer 15 - signal on
//!   every side, strong and weak, as Java does.
//! - **Detectors:** the template is the observer, whose own pulse is cancelled (`tick_block`); the block is "on" while
//!   the block in front is air, recomputed on every neighbour update and once after placing, and gives weak power on
//!   every side but the front. Paintable through `paint.rs` (the detector is its own painted block, as in Java).
//! - **Exit rail:** a rideable minecart that passes loses its passengers and is destroyed (BlockExitRail.onMinecartPass);
//!   other carts are held to Java's 0.05 blocks per tick.
//! - **Cold fire:** the fire template with its tick cancelled (no spreading, burning or burning out), put out by a left
//!   click on the block it burns on, placed by the igniter (a tank of vapor of levity, 10 mB a use).

use crate::util::*;
use mod_api::*;

type Fields = mod_api::item::containers::ModBlockEntityFields;

// ---- Ids

/// The levers' delays in seconds (BlockSelfResettingLever.create5 ... create300i).
const LEVERS: [(&str, i32); 5] = [("five", 5), ("ten", 10), ("thirty", 30), ("sixty", 60), ("three_hundred", 300)];

pub(crate) fn lever_ids() -> Vec<String> {
    LEVERS.iter().flat_map(|(n, _)| [format!("enderio:resetting_lever_{n}"), format!("enderio:resetting_lever_{n}_inv")]).collect()
}

/// (delay in ticks, inverted) of a lever block id.
pub(crate) fn lever_info(id: &str) -> Option<(i32, bool)> {
    let rest = id.strip_prefix("enderio:resetting_lever_")?;
    let (name, inverted) = match rest.strip_suffix("_inv") {
        Some(n) => (n, true),
        None => (rest, false),
    };
    LEVERS.iter().find(|(n, _)| *n == name).map(|(_, s)| (s * 20, inverted))
}

pub(crate) const DETECTORS: [&str; 2] = ["enderio:block_detector", "enderio:silent_block_detector"];
const EXIT_RAIL: &str = "enderio:exit_rail";
const COLD_FIRE: &str = "enderio:cold_fire";
pub(crate) const IGNITER: &str = "enderio:cold_fire_igniter";

/// DarkSteelConfig.F_COLDFIRE: fluidType (Vapor of Levity), mbCapacity (1000), mbPerUse (10).
fn igniter_fluid() -> String {
    crate::config::fluid(crate::config::k::COLDFIRE_FLUID_TYPE)
}
pub(crate) fn igniter_capacity() -> i32 {
    crate::config::i32(crate::config::k::COLDFIRE_MB_CAPACITY)
}
pub(crate) fn igniter_per_use() -> i32 {
    crate::config::i32(crate::config::k::COLDFIRE_MB_PER_USE)
}
/// BlockExitRail.getRailMaxSpeed, blocks per tick.
pub(crate) const EXIT_RAIL_SPEED: f64 = 0.05;

// ---- State text

/// The value of a property in a block state string (`ns:block[a=b,c=d]`).
pub(crate) fn prop<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let props = text.split_once('[')?.1.trim_end_matches(']');
    props.split(',').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

pub(crate) fn block_of(text: &str) -> &str {
    text.split('[').next().unwrap_or("")
}

fn face_named(name: &str) -> Option<usize> {
    FACE_NAMES.iter().position(|n| *n == name)
}

/// `LevelHost::block_state` is air (`Level.isEmptyBlock`); an unloaded position is not.
pub(crate) fn is_air<L: LevelHost + ?Sized>(level: &L, pos: Pos) -> bool {
    level.block_state(pos).and_then(|s| level.block_states().is_air(s)).unwrap_or(false)
}

// ---- Registration

pub(crate) fn register(r: &mut dyn Registrar) {
    let levers = lever_ids();
    let refs: Vec<&str> = levers.iter().map(String::as_str).collect();
    let ty = r.block_entity_type("resetting_lever").blocks(&refs).build();
    r.block_entity_part(&ty, Lever).expect("enderio:resetting_lever is a native block entity type");
    // (block_entity_part attaches the Part to the type's blocks too; a second block_part is refused at load.)
    for id in DETECTORS {
        let k = r.block_key(id);
        r.block_part(k, Detector);
    }
    let k = r.block_key(EXIT_RAIL);
    r.block_part(k, ExitRail);
    let k = r.block_key(COLD_FIRE);
    r.block_part(k, ColdFire);
    let k = r.item_key(IGNITER);
    r.item_part(k, Igniter);
    r.item_capability_before_game(&ITEM_FLUIDS, IGNITER, |_, place: &ItemPlace| {
        Some(Box::new(IgniterFluids { place: place.clone() }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}

// ---- Levers

pub(crate) struct Lever;

/// The block a lever is attached to, as a face index from the lever (LeverBlock.getConnectedDirection's opposite).
fn lever_attached(text: &str) -> Option<usize> {
    match prop(text, "face")? {
        "floor" => Some(0),
        "ceiling" => Some(1),
        _ => face_named(prop(text, "facing")?).map(opposite),
    }
}

/// What a lever block entity does each tick: count the delay while it is on, then pull it back.
fn lever_tick(host: &mut dyn ServerHost, pos: Pos, f: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let Some(state) = level.block_state(&*host, pos) else { return };
    let Some(text) = host.block_state_string(state) else { return };
    let Some((delay, _)) = lever_info(block_of(&text)) else { return };
    let left = gi(&f.nbt, "left", 0);
    if prop(&text, "powered") != Some("true") {
        if left != 0 {
            si(&mut f.nbt, "left", 0);
        }
        return;
    }
    if left <= 0 {
        si(&mut f.nbt, "left", delay);
        return;
    }
    if left > 1 {
        si(&mut f.nbt, "left", left - 1);
        return;
    }
    si(&mut f.nbt, "left", 0);
    // The reset is the lever's own pull (BlockLever.onBlockActivated with no player): off, the neighbours and the block
    // it is on told, the click.
    if !set_prop_in(host, level, pos, "powered", "false") {
        return;
    }
    if let Some(now) = level.block_state(&*host, pos) {
        let _ = level.update_neighbors(host, pos, now, NeighbourUpdate::Neighbours);
        if let Some(i) = lever_attached(&text) {
            let _ = level.update_neighbors(host, step(pos, i), now, NeighbourUpdate::Neighbours);
        }
    }
    let _ = level.play_sound(host, "minecraft:block.lever.click", centre(pos), SoundSource::Blocks, 0.3, 0.5, None);
}

#[mod_api::sunrise_part]
impl BlockPart for Lever {
    /// getWeakPower / getStrongPower of the inverted levers: 15 minus the lever's.
    fn block_signal(&self, level: &dyn LevelHost, event: &mut BlockSignalEvent) {
        if level.state_block(event.state).and_then(lever_info).is_some_and(|(_, inverted)| inverted) {
            event.signal = 15 - event.signal.clamp(0, 15);
        }
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Lever {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, lever_tick);
    }
}

// ---- Detectors

pub(crate) struct Detector;

/// BlockDetector.getWeakPower: 15 on every side but the one the detector faces, while it is on.
pub(crate) fn detector_signal(facing: usize, asked: usize, on: bool, direct: bool) -> i32 {
    // `asked` is the direction from the reading block towards the detector; the reader sits on the opposite side.
    if on && !direct && opposite(asked) != facing { 15 } else { 0 }
}

/// Sets "powered" from the block in front; `sound` plays the click on a change. True when it changed.
fn detector_refresh(level: &mut dyn LevelWriteHost, pos: Pos, state: BlockState, sound: bool) -> bool {
    let Some(text) = level.state_string(state) else { return false };
    let Some(facing) = prop(&text, "facing").and_then(face_named) else { return false };
    let on = is_air(&*level, step(pos, facing));
    if (prop(&text, "powered") == Some("true")) == on {
        return false;
    }
    if !level.set_block_property(pos, "powered", if on { "true" } else { "false" }, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS) {
        return false;
    }
    if sound && !block_of(&text).contains("silent") {
        // playClickSound: the pressure plate's click, 0.3 at 0.6 on, 0.5 off.
        let (name, pitch) = if on { ("minecraft:block.stone_pressure_plate.click_on", 0.6) } else { ("minecraft:block.stone_pressure_plate.click_off", 0.5) };
        let _ = level.play_sound(name, centre(pos), SoundSource::Blocks, 0.3, pitch);
    }
    true
}

#[mod_api::sunrise_part]
impl BlockPart for Detector {
    /// getStateForPlacement: facing the clicked side, on while the block in front is air.
    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let facing = face_index(event.context.face);
        let front = step(pa(event.context.pos), facing);
        let on = is_air(&*level, front);
        let s = level.state_with_property(event.state, "facing", FACE_NAMES[facing])?;
        level.state_with_property(s, "powered", if on { "true" } else { "false" }).map(Some)
    }

    /// onNeighborChange: the state follows the block in front at once.
    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        detector_refresh(level, pa(event.pos), event.state, true);
    }

    /// One settling tick after placing (the observer's own onPlace resets a powered state): the vanilla pulse is not used.
    fn on_place(&self, level: &mut dyn LevelWriteHost, event: &mut OnPlaceEvent) {
        let _ = level.schedule_block_tick(pa(event.pos), event.state.block(), 1);
    }

    fn tick_block(&self, level: &mut dyn LevelWriteHost, event: &mut TickBlockEvent) -> Flow {
        detector_refresh(level, pa(event.pos), event.state, false);
        Flow::Cancel
    }

    fn block_signal(&self, level: &dyn LevelHost, event: &mut BlockSignalEvent) {
        let Some(text) = level.state_string(event.state) else { return };
        let facing = prop(&text, "facing").and_then(face_named).unwrap_or(0);
        event.signal = detector_signal(facing, face_index(event.face), prop(&text, "powered") == Some("true"), event.direct);
    }
}

// ---- Exit rail

pub(crate) struct ExitRail;

/// The cart's velocity held to the rail's speed on each axis (Minecart.moveAlongTrack clamps by getRailMaxSpeed).
pub(crate) fn clamp_cart(v: [f64; 3]) -> [f64; 3] {
    [v[0].clamp(-EXIT_RAIL_SPEED, EXIT_RAIL_SPEED), v[1], v[2].clamp(-EXIT_RAIL_SPEED, EXIT_RAIL_SPEED)]
}

#[mod_api::sunrise_part]
impl BlockPart for ExitRail {
    fn minecart_pass(&self, host: &mut dyn ServerHost, event: &mut MinecartPassEvent) {
        let cart = event.entity;
        let Some(kind) = host.minecart(cart).and_then(|m| m.kind(&*host)) else { return };
        match kind {
            // canBeRidden: the passengers are put out and the cart is destroyed (killMinecart, which drops it).
            MinecartKind::Rideable => {
                let _ = cart.eject_passengers(host);
                let _ = cart.kill(host);
            }
            // The rest only crawl.
            _ => {
                if let Some(v) = cart.delta_movement(&*host) {
                    let c = clamp_cart(v);
                    if c != v {
                        let _ = cart.set_delta_movement(host, c);
                    }
                }
            }
        }
    }
}

// ---- Cold fire

pub(crate) struct ColdFire;

#[mod_api::sunrise_part]
impl BlockPart for ColdFire {
    /// BlockColdFire.updateTick does nothing: no ageing, spreading, burning or rain.
    fn tick_block(&self, _level: &mut dyn LevelWriteHost, _event: &mut TickBlockEvent) -> Flow {
        Flow::Cancel
    }
}

/// BlockColdFire.onClick (LeftClickBlock, server): hitting a block puts out the cold fire burning on the face that was hit.
pub(crate) fn left_click(host: &mut dyn ServerHost, event: &LeftClickBlockEvent) {
    let Some(level) = here(&*host) else { return };
    // A click on air does nothing (world.isAirBlock); the face is DOWN when none is known.
    let face = face_of_normal(event.face).unwrap_or(0);
    let pos = step(event.pos, face);
    if level.block(&*host, pos).is_none_or(|b| b.id(&*host) != Some(COLD_FIRE)) {
        return;
    }
    // world.playEvent(1009): the fire hiss; then the block goes.
    let _ = level.level_event(host, 1009, pos, 0);
    let _ = level.remove_block(host, pos, false);
}

// ---- The igniter

pub(crate) struct Igniter;

pub(crate) fn igniter_amount(stack: &ItemStack) -> i32 {
    custom_data(stack).map_or(0, |d| gi(&d, "famount", 0)).clamp(0, igniter_capacity())
}

fn with_igniter_amount(stack: &ItemStack, amount: i32) -> Option<ItemStack> {
    let mut one = with_count(stack, 1)?;
    let mut d = custom_data(&one).unwrap_or_default();
    if amount > 0 {
        si(&mut d, "famount", amount);
    } else {
        rm(&mut d, "famount");
    }
    set_custom_data(&mut one, d);
    Some(one)
}

/// ItemColdFireIgniter.onItemUse: the cold fire goes into the air block next to the clicked face, 10 mB of vapor of
/// levity a use. A player's edit rights (`canPlayerEdit`) are not asked: spawn protection and adventure mode have no read here.
fn ignite(host: &mut dyn ServerHost, event: &UseOnEvent<'_>) -> Option<InteractionResult> {
    let player = host.player(event.player)?;
    let level = player.entity().level(&*host)?;
    let face = face_of_normal(event.face)?;
    let pos = step(event.pos, face);
    let air = level.block_state(&*host, pos).and_then(|s| host.block_states().is_air(s)).unwrap_or(false);
    if !air {
        return Some(InteractionResult::SuccessServer);
    }
    let held = event.stack.clone();
    if igniter_per_use() > 0 {
        let have = igniter_amount(&held);
        if have < igniter_per_use() {
            // Lang.COLD_FIRE_NO_FLUID with the fluid's name (server text is English).
            let _ = player.tell(host, Text::literal("ERROR: Out of Vapor of Levity"));
            return Some(InteractionResult::SuccessServer);
        }
        let place = ItemPlace::PlayerHand { player: event.player, hand: event.hand };
        let Some(left) = with_igniter_amount(&held, have - igniter_per_use()) else { return None };
        let ok = host.transaction(|host, tx| if place.exchange(host, tx, &ItemResource::of(&left), 1) == Ok(1) { Ok(()) } else { Err(()) }).is_ok();
        if !ok {
            return Some(InteractionResult::SuccessServer);
        }
    }
    let pitch = level_random(host, level, |r| r.next_float()).unwrap_or(0.5) * 0.4 + 0.8;
    let _ = level.play_sound(host, "minecraft:item.flintandsteel.use", centre(pos), SoundSource::Blocks, 1.0, pitch, None);
    if let Some(fire) = host.block_state_id(COLD_FIRE) {
        let _ = level.set_block(host, pos, fire, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
    }
    Some(InteractionResult::SuccessServer)
}

#[mod_api::sunrise_part]
impl ItemPart for Igniter {
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        // Server only: the client's prediction must not spend the fluid.
        let HostSide::Server(host) = host else { return None };
        ignite(host, event)
    }

    /// PowerBarOverlayRenderHelper.instance_fluid: the tank as a bar under the item.
    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        let have = igniter_amount(event.stack);
        let cap = igniter_capacity().max(1);
        *event.bar = Some(((have * 13 + cap / 2) / cap, 0x99_99FF));
    }
}

/// The igniter's ITEM_FLUIDS (ItemColdFireIgniter.CapabilityProvider): up to 1000 mB of vapor of levity in, nothing out.
pub(crate) struct IgniterFluids {
    place: ItemPlace,
}

impl IgniterFluids {
    fn read(&self, host: &mut dyn ServerHost) -> Option<(ItemStack, i32)> {
        let s = self.place.with_stack(host, |s| s.project()).flatten()?;
        let n = igniter_amount(&s);
        Some((s, n))
    }
}

impl ResourceHandler<FluidResource> for IgniterFluids {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let (_, n) = self.read(host)?;
        crate::machines2::fluid_res(&*host, &igniter_fluid(), n as u32)
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.read(host).map_or(0, |(_, n)| n as u32)
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&FluidResource>) -> u32 {
        igniter_capacity() as u32
    }
    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let taken = (|| -> u32 {
            let Some((s, n)) = self.read(host) else { return 0 };
            if crate::machines2::fluid_id(&*host, resource).as_deref() != Some(igniter_fluid().as_str()) {
                return 0;
            }
            let k = (amount.min(i32::MAX as u32) as i32).min(igniter_capacity() - n);
            if k <= 0 {
                return 0;
            }
            let Some(next) = with_igniter_amount(&s, n + k) else { return 0 };
            if self.place.exchange(host, tx, &ItemResource::of(&next), 1) == Ok(1) { k as u32 } else { 0 }
        })();
        Ok(taken)
    }
    fn extract_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &FluidResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lever_delays_are_java_seconds_in_ticks() {
        assert_eq!(lever_info("enderio:resetting_lever_five"), Some((100, false)));
        assert_eq!(lever_info("enderio:resetting_lever_ten_inv"), Some((200, true)));
        assert_eq!(lever_info("enderio:resetting_lever_thirty"), Some((600, false)));
        assert_eq!(lever_info("enderio:resetting_lever_sixty_inv"), Some((1200, true)));
        assert_eq!(lever_info("enderio:resetting_lever_three_hundred"), Some((6000, false)));
        assert_eq!(lever_info("enderio:resetting_lever_seven"), None);
        assert_eq!(lever_ids().len(), 10);
    }

    #[test]
    fn state_text_reads() {
        let t = "enderio:resetting_lever_five[face=wall,facing=north,powered=true]";
        assert_eq!(prop(t, "powered"), Some("true"));
        assert_eq!(prop(t, "face"), Some("wall"));
        assert_eq!(prop(t, "missing"), None);
        assert_eq!(block_of(t), "enderio:resetting_lever_five");
        // On a wall facing north the lever is on the block to its south.
        assert_eq!(lever_attached(t), Some(3));
        assert_eq!(lever_attached("x[face=floor,facing=east,powered=false]"), Some(0));
        assert_eq!(lever_attached("x[face=ceiling,facing=east,powered=false]"), Some(1));
    }

    #[test]
    fn detector_powers_every_side_but_its_front() {
        // Facing up (1): a reader above it asks with direction Down (0) and gets nothing; every other reader gets 15.
        assert_eq!(detector_signal(1, 0, true, false), 0);
        for asked in [1, 2, 3, 4, 5] {
            assert_eq!(detector_signal(1, asked, true, false), 15, "asked {asked}");
        }
        assert_eq!(detector_signal(1, 1, false, false), 0);
        // Weak power only.
        assert_eq!(detector_signal(1, 1, true, true), 0);
    }

    #[test]
    fn exit_rail_holds_carts_to_its_speed() {
        assert_eq!(clamp_cart([0.4, -0.1, -0.2]), [0.05, -0.1, -0.05]);
        assert_eq!(clamp_cart([0.01, 0.0, 0.02]), [0.01, 0.0, 0.02]);
    }
}
