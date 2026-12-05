//! The travel items: the Staff of Traveling (ItemTravelStaff), the Rod of Return (ItemRodOfReturn), the Staff of
//! Levity (ItemStaffOfLevity), the Coordinate Selector (ItemCoordSelector) and Location Printouts
//! (ItemLocationPrintout, PacketUpdateLocationPrintout).
//!
//! The staff's energy is the Empowered model every Dark Steel item shares (`darksteel::energy`: Java's
//! `enderio.darksteel.upgrade.energyUpgrade` compound with `level` and `energy`); its buffer and intake are the
//! `item_travel_staff` capacitor keys at its Empowered level plus one (it always carries Empowered I:
//! EnergyUpgrade.loadAnyFromItem). The rod keeps a root `energy` (AbstractPoweredItem). Both answer ITEM_ENERGY, so the chargers and every other mod's charger fill them.
//! The rod's and the levity staff's fluid is `famount` (NbtValue.FLUIDAMOUNT) and they take it through ITEM_FLUIDS (a
//! tank's item slots fill them).

use super::target::{self, Target};
use super::*;
use crate::util::*;

static LEVITATION: std::sync::OnceLock<EffectKey> = std::sync::OnceLock::new();

pub(crate) struct Staff;
pub(crate) struct Rod;
pub(crate) struct Levity;
pub(crate) struct Selector;
pub(crate) struct Printout;

pub(crate) fn register(r: &mut dyn Registrar) {
    let _ = LEVITATION.set(r.effect_key("minecraft:levitation"));
    let k = r.item_key(STAFF);
    r.item_part(k, Staff);
    let k = r.item_key(ROD);
    r.item_part(k, Rod);
    let k = r.item_key(LEVITY);
    r.item_part(k, Levity);
    let k = r.item_key(SELECTOR);
    r.item_part(k, Selector);
    let k = r.item_key(PRINTOUT);
    r.item_part(k, Printout);
    r.item_capability(&ITEM_ENERGY, STAFF, |_, place: &ItemPlace| Some(Box::new(ItemEnergy(place.clone(), STAFF))));
    r.item_capability(&ITEM_ENERGY, ROD, |_, place: &ItemPlace| Some(Box::new(ItemEnergy(place.clone(), ROD))));
    r.item_capability_before_game(&ITEM_FLUIDS, ROD, |_, place: &ItemPlace| {
        Some(Box::new(ItemFluid { place: place.clone(), fluid: rod_fluid, capacity: rod_fluid_storage() }) as Box<dyn ResourceHandler<FluidResource>>)
    });
    r.item_capability_before_game(&ITEM_FLUIDS, LEVITY, |_, place: &ItemPlace| {
        Some(Box::new(ItemFluid { place: place.clone(), fluid: levity_fluid, capacity: levity_fluid_storage() }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}

// ---- Energy and fluid on the stack

/// The travel staff capacitor scaler (`idx(1)0:1:1.5:2.5:10:25`) at a capacitor level.
fn staff_scale(level: i32) -> f64 {
    [0.0, 1.0, 1.5, 2.5, 10.0, 25.0][level.clamp(0, 5) as usize]
}

/// The staff's Empowered level (0 to 4; Empowered I when the stack names none).
fn staff_level(s: &ItemStack) -> i32 {
    crate::darksteel::energy::empowered_level(s).unwrap_or(0).clamp(0, 4)
}

/// (capacity, intake) of an energy item.
fn energy_limits(s: &ItemStack) -> (i32, i32) {
    match sid(s) {
        STAFF => {
            let sc = staff_scale(staff_level(s) + 1);
            ((100_000.0 * sc) as i32, (1000.0 * sc) as i32)
        }
        // AbstractPoweredItem(powerStorage, ceil(powerStorage / ticksToRecharge), 0).
        _ => (rod_storage(), (rod_storage() + rod_recharge_ticks() - 1) / rod_recharge_ticks()),
    }
}

pub(crate) fn energy_of(s: &ItemStack) -> i32 {
    let raw = if sid(s) == STAFF { crate::darksteel::energy::raw_energy(s) } else { custom_data(s).map_or(0, |c| gi(&c, "energy", 0)) };
    raw.clamp(0, energy_limits(s).0)
}

fn set_energy(s: &mut ItemStack, v: i32) {
    let v = v.clamp(0, energy_limits(s).0);
    if sid(s) == STAFF {
        crate::darksteel::energy::set_raw_energy(s, v, staff_level(s));
        return;
    }
    let mut c = custom_data(s).unwrap_or_default();
    si(&mut c, "energy", v);
    set_custom_data(s, c);
}

/// The travel item's energy: the staff's, or a Dark Steel item's (the travel upgrade: IItemOfTravel.getEnergyStored).
pub(crate) fn staff_energy(s: &ItemStack) -> i32 {
    if crate::darksteel::item_of(s).is_some() {
        return crate::darksteel::energy_of(s);
    }
    energy_of(s)
}

/// extractInternal: what is left after a travel.
pub(crate) fn set_staff_energy(s: &mut ItemStack, v: i32) {
    if crate::darksteel::item_of(s).is_some() {
        crate::darksteel::set_energy(s, v);
        return;
    }
    set_energy(s, v);
}

fn fluid_of(s: &ItemStack) -> i32 {
    custom_data(s).map_or(0, |c| gi(&c, "famount", 0)).max(0)
}

fn set_fluid(s: &mut ItemStack, v: i32) {
    let mut c = custom_data(s).unwrap_or_default();
    si(&mut c, "famount", v.max(0));
    set_custom_data(s, c);
}

pub(crate) struct ItemEnergy(pub ItemPlace, pub &'static str);

impl ItemEnergy {
    fn read(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        self.0.with_stack(host, |s| s.project()).flatten().filter(|s| sid(s) == self.1)
    }
}

impl EnergyHandler for ItemEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |s| energy_of(&s) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.read(host).map_or(0, |s| energy_limits(&s).0 as u32)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.read(host) else { return Ok(0) };
        let (max, intake) = energy_limits(&s);
        let have = energy_of(&s);
        let k = (amount.min(i32::MAX as u32) as i32).min(intake).min(max - have).max(0);
        if k == 0 {
            return Ok(0);
        }
        let Some(mut one) = with_count(&s, 1) else { return Ok(0) };
        set_energy(&mut one, have + k);
        Ok(if self.0.exchange(host, tx, &ItemResource::of(&one), 1) == Ok(1) { k as u32 } else { 0 })
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        // Neither gives energy back (the rod's maxOutput is 0; the staff's buffer is its own).
        Ok(0)
    }
}

/// FluidCapabilityProvider: one tank of the item's own fluid, filled only.
pub(crate) struct ItemFluid {
    place: ItemPlace,
    /// The tier's fluid type, read when used (`fluidType`).
    fluid: fn() -> String,
    capacity: i32,
}

impl ItemFluid {
    fn read(&self, host: &mut dyn ServerHost) -> Option<ItemStack> {
        self.place.with_stack(host, |s| s.project()).flatten()
    }
}

impl ResourceHandler<FluidResource> for ItemFluid {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let n = fluid_of(&self.read(host)?);
        if n <= 0 {
            return None;
        }
        telepad::fluid_res(&*host, &(self.fluid)(), n as u32)
    }

    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.read(host).map_or(0, |s| fluid_of(&s).min(self.capacity) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: Option<&FluidResource>) -> u32 {
        if resource.is_some_and(|r| telepad::fluid_id(&*host, r).as_deref() != Some((self.fluid)().as_str())) {
            return 0;
        }
        self.capacity as u32
    }

    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.read(host) else { return Ok(0) };
        if telepad::fluid_id(&*host, resource).as_deref() != Some((self.fluid)().as_str()) {
            return Ok(0);
        }
        let have = fluid_of(&s);
        let k = (amount.min(i32::MAX as u32) as i32).min(self.capacity - have).max(0);
        if k == 0 {
            return Ok(0);
        }
        let Some(mut one) = with_count(&s, 1) else { return Ok(0) };
        set_fluid(&mut one, have + k);
        Ok(if self.place.exchange(host, tx, &ItemResource::of(&one), 1) == Ok(1) { k as u32 } else { 0 })
    }

    fn extract_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &FluidResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

fn bar(stored: i32, max: i32, argb: u32) -> Option<(i32, u32)> {
    (max > 0).then(|| (((13.0 * stored.max(0) as f64 / max as f64).round() as i32).clamp(0, 13), argb))
}

/// PowerBarOverlayRenderHelper's red-to-green bar.
fn energy_bar(s: &ItemStack) -> Option<(i32, u32)> {
    let (max, _) = energy_limits(s);
    let e = energy_of(s);
    let f = (e as f32 / max.max(1) as f32).clamp(0.0, 1.0);
    let r = ((1.0 - f) * 255.0) as u32;
    let g = (f * 255.0) as u32;
    bar(e, max, 0xFF00_0000 | (r << 16) | (g << 8))
}

fn player_of_entity(host: &dyn ServerHost, id: Option<i32>) -> Option<PlayerRef> {
    let id = id? as u32;
    host.players().server_players().into_iter().find(|p| p.entity().id() == id)
}

fn sneaking_client(host: &dyn ClientHost) -> bool {
    host.local_player().is_some_and(|p| sneaking(host, p))
}

// ---- The Staff of Traveling

#[mod_api::sunrise_part]
impl ItemPart for Staff {
    /// onItemRightClick: sneaking blinks (worked out on the server), otherwise the selected target is asked for.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(host) => {
                if !sneaking_client(&*host) {
                    controller::staff_use_client(event.hand);
                }
                Some(InteractionResult::Success)
            }
            HostSide::Server(host) => {
                let p = host.player(event.player)?;
                if sneaking(&*host, p) {
                    controller::blink(host, p, event.hand);
                }
                Some(InteractionResult::Success)
            }
        }
    }

    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        *event.bar = energy_bar(event.stack);
    }
}

// ---- The Rod of Return

#[mod_api::sunrise_part]
impl ItemPart for Rod {
    /// onItemRightClick: the use starts (and runs ticksToActivate) only with energy, and not within a second of the
    /// last.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let now = match &host {
            HostSide::Client(h) => h.local_player().and_then(|p| p.entity().level(&**h)).map_or(0, |l| game_time(&**h, l)),
            HostSide::Server(h) => h.player(event.player).and_then(|p| p.entity().level(&**h)).map_or(0, |l| game_time(&**h, l)),
        };
        let last = custom_data(event.stack).map(|c| gl(&c, "lastUsedAt"));
        let rested = last.is_none_or(|l| l < 0 || now - l > 20);
        if rested && energy_of(event.stack) > 0 { None } else { Some(InteractionResult::Fail) }
    }

    fn use_duration(&self, _host: &dyn Host, event: &mut UseDurationEvent<'_>) {
        event.duration = rod_ticks();
    }

    fn use_animation(&self, _host: &dyn Host, event: &mut UseAnimationEvent<'_>) {
        *event.animation = UseAnimation::Bow;
    }

    /// onUsingTick: a rod that can't pay for the ticks so far stops.
    fn on_use_tick(&self, host: HostSide, event: &mut OnUseTickEvent<'_>) {
        let HostSide::Server(host) = host else { return };
        let used = (rod_ticks() - event.remaining) * 1000;
        if energy_of(event.stack) - used >= 0 {
            return;
        }
        let Some(p) = player_of_entity(&*host, event.entity) else { return };
        chat(host, p, "item.item_rod_of_return.chat.notEnoughPower", vec![Text::literal("\u{a7}c")]);
        let _ = LivingRef::new(p.entity()).release_using_item(host);
    }

    /// onPlayerStoppedUsing: the energy for the ticks it was held, once it was held ten (updateStackNBT).
    fn release_using(&self, host: HostSide, event: &mut ReleaseUsingEvent<'_>) {
        let HostSide::Server(host) = host else { return };
        let Some(p) = player_of_entity(&*host, event.entity) else { return };
        if p.is_creative(&*host).unwrap_or(false) {
            return;
        }
        let Some(level) = p.entity().level(&*host) else { return };
        let mut s = event.stack.clone();
        rod_pay(&mut s, game_time(&*host, level), event.time_left);
        let hand = LivingRef::new(p.entity()).used_item_hand(&*host).unwrap_or(Hand::Main);
        set_hand(host, p, hand, Some(s));
    }

    /// onItemUseFirst: sneaking on a telepad sets the rod to it.
    fn on_item_use_first(&self, host: HostSide, event: &mut OnItemUseFirstEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        let click = event.click;
        let (p, level) = player_ref(&*host, click.player)?;
        if !sneaking(&*host, p) {
            return None;
        }
        let target = match telepad::master(&*host, level, click.pos) {
            Some(m) => Some((m, "item.item_rod_of_return.chat.sync.telepad")),
            None if rod_target_anywhere() => Some((click.pos, "item.item_rod_of_return.chat.sync")),
            None => None,
        }?;
        let mut s = event.stack.clone();
        Target::new(target.0, level.dimension_id()).to_stack(&mut s);
        set_hand(host, p, click.hand, Some(s));
        chat(host, p, target.1, vec![Text::literal(format!("{} {} {}", target.0[0], target.0[1], target.0[2]))]);
        Some(InteractionResult::SuccessServer)
    }

    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        *event.bar = energy_bar(event.stack);
    }
}

/// updateStackNBT: the use's time is kept (lastUsedAt) and, once held ten ticks, its energy taken (none left when it
/// wasn't enough). Whether it paid.
fn rod_pay(s: &mut ItemStack, now: i64, time_left: i32) -> bool {
    let mut c = custom_data(s).unwrap_or_default();
    sl(&mut c, "lastUsedAt", now);
    set_custom_data(s, c);
    let Some(cost) = target::rod_energy(time_left) else { return false };
    let have = i64::from(energy_of(s));
    if have - cost < 0 {
        set_energy(s, 0);
        false
    } else {
        set_energy(s, (have - cost) as i32);
        true
    }
}

/// onItemUseFinish: paid for, with 200 mB of Ender Distillation, the user goes to the rod's telepad.
pub(crate) fn rod_finish(host: &mut dyn ServerHost, event: &mut LivingEntityUseItemFinishEvent<'_>) {
    if sid(event.stack) != ROD {
        return;
    }
    let Some(p) = player_of_entity(&*host, event.entity) else { return };
    let Some(level) = p.entity().level(&*host) else { return };
    let mut s = event.stack.clone();
    let (mut power, mut fluid) = (true, true);
    if !p.is_creative(&*host).unwrap_or(false) {
        power = rod_pay(&mut s, game_time(&*host, level), 0);
        if power && rod_fluid_use() > 0 {
            let have = fluid_of(&s);
            fluid = have >= rod_fluid_use();
            set_fluid(&mut s, if fluid { have - rod_fluid_use() } else { 0 });
        }
    }
    *event.result = Some(s.clone());
    if !power {
        chat(host, p, "item.item_rod_of_return.chat.notEnoughPower", vec![Text::literal("\u{a7}c")]);
        return;
    }
    if !fluid {
        chat(host, p, "item.item_rod_of_return.chat.notEnoughFluid", vec![Text::literal("\u{a7}c")]);
        return;
    }
    let Some(t) = Target::of_stack(&s).filter(Target::valid) else {
        chat(host, p, "item.item_rod_of_return.chat.targetNotSet", vec![Text::literal("\u{a7}c")]);
        return;
    };
    controller::teleport_entity(host, p.entity(), level, &t.dim, t.pos, Source::Telepad, false);
}

// ---- The Staff of Levity

#[mod_api::sunrise_part]
impl ItemPart for Levity {
    /// onItemRightClick, sneaking: levitation on (100 mB of Vapor of Levity, 255 s at most) or off, ten ticks apart.
    /// Java switched it on the client alone; here the server does it, and the client follows.
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return Some(InteractionResult::Success) };
        let p = host.player(event.player)?;
        if !sneaking(&*host, p) {
            return Some(InteractionResult::Success);
        }
        let level = p.entity().level(&*host)?;
        let now = game_time(&*host, level);
        let last = st(|s| s.levitated.get(&p.uuid()).copied());
        if last.is_some_and(|l| now >= l && now - l < levity_ticks_between()) {
            return Some(InteractionResult::Success);
        }
        st(|s| s.levitated.insert(p.uuid(), now));
        let key = *LEVITATION.get()?;
        let living = LivingRef::new(p.entity());
        if !living.potion_affected(&*host, key) && fluid_of(event.stack) >= levity_fluid_use() {
            let mut s = event.stack.clone();
            let left = fluid_of(&s) - levity_fluid_use();
            set_fluid(&mut s, left);
            set_hand(host, p, event.hand, Some(s));
            let effect = ActiveEffect::new(key, levity_seconds() * 20, 0, false, true, true);
            living.add_effect(host, &effect);
        } else {
            living.remove_effect(host, key);
        }
        Some(InteractionResult::SuccessServer)
    }

    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        *event.bar = bar(fluid_of(event.stack), levity_fluid_storage(), 0xFF5B_9BD5);
    }
}

// ---- The Coordinate Selector and Location Printouts

/// ItemCoordSelector.printCoords: the block looked at (500 blocks), or the one in front of its face unless sneaking,
/// named in the printout screen; there needs to be paper in the inventory.
fn select(host: &mut dyn ClientHost) -> bool {
    let Some(p) = host.local_player() else { return false };
    let e = p.entity();
    let (Some(eye), Some(look), Some(level)) = (e.eye_position(&*host), e.view_vector(&*host), e.level(&*host)) else { return false };
    let end = [eye[0] + look[0] * 500.0, eye[1] + look[1] * 500.0, eye[2] + look[2] * 500.0];
    let Ok(ClipOutcome::Hit(hit)) = level.clip(&*host, eye, end, ClipBlock::Outline, ClipFluid::None, CollisionContext::Empty) else { return false };
    let mut pos = hit.block;
    if !sneaking(&*host, p) {
        let d = face_vec(hit.face);
        pos = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
    }
    // getGuiElement(1337): the paper first.
    let paper = p.with_inventory(&*host, |inv| inv.iter().any(|(_, v)| v.project().is_some_and(|s| sid(&s) == "minecraft:paper"))).unwrap_or(false);
    if !paper {
        let _ = host.chat_line(Text::translate("item.item_location_printout.chat.noPaper", Vec::new()));
        return false;
    }
    screens::open_printout(host, Target::new(pos, level.dimension_id()), None);
    true
}

fn face_vec(f: BlockFace) -> [i32; 3] {
    match f {
        BlockFace::Down => [0, -1, 0],
        BlockFace::Up => [0, 1, 0],
        BlockFace::North => [0, 0, -1],
        BlockFace::South => [0, 0, 1],
        BlockFace::West => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

#[mod_api::sunrise_part]
impl ItemPart for Selector {
    fn use_item(&self, host: HostSide, _event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Client(host) => Some(if select(host) { InteractionResult::Success } else { InteractionResult::Pass }),
            HostSide::Server(_) => Some(InteractionResult::Consume),
        }
    }
}

#[mod_api::sunrise_part]
impl ItemPart for Printout {
    /// Sneak-use in the air: the printout's name, edited (GuiLocationPrintout on the hand).
    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let t = Target::of_stack(event.stack)?;
        match host {
            HostSide::Client(host) => {
                if !sneaking_client(&*host) {
                    return None;
                }
                screens::open_printout(host, t, Some(event.hand));
                Some(InteractionResult::Success)
            }
            HostSide::Server(host) => {
                let p = host.player(event.player)?;
                sneaking(&*host, p).then_some(InteractionResult::Consume)
            }
        }
    }

    /// onItemUse: a telepad takes the printout's target (if the player may use it), a dialing device adds it.
    fn use_on(&self, host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        let (p, level) = player_ref(&*host, event.player)?;
        let pos = event.pos;
        let block = block_at(&*host, level, pos);
        let Some(t) = Target::of_stack(event.stack) else {
            let _ = p.tell(host, Text::literal("No location? but how.."));
            return Some(InteractionResult::SuccessServer);
        };
        match block.as_str() {
            TELEPAD => {
                let m = telepad::master(&*host, level, pos)?;
                let (_, n) = data_of(&*host, level, m)?;
                if access::can_access(&n, p.uuid()) {
                    let mut c = Compound::new();
                    sc(&mut c, "target", t.to_nbt());
                    let _ = write(host, level, m, c);
                    chat(host, p, "item.item_location_printout.chat.setTarget", Vec::new());
                    let _ = p.tell(host, Text::literal(t.chat()));
                } else if !sneaking(&*host, p) {
                    chat(host, p, "item.item_location_printout.chat.privateBlock", vec![Text::literal(access::owner_name(&n))]);
                }
                Some(InteractionResult::SuccessServer)
            }
            DIALER => {
                let (_, n) = data_of(&*host, level, pos)?;
                let mut list = dialing::targets(&n);
                if !list.contains(&t) {
                    list.push(t.clone());
                }
                let mut c = Compound::new();
                c.insert(js("targets"), Tag::List(list.iter().map(|t| Tag::Compound(t.to_nbt())).collect::<Vec<_>>().into()));
                let _ = write(host, level, pos, c);
                chat(host, p, "item.item_location_printout.chat.addTarget", Vec::new());
                let _ = p.tell(host, Text::literal(t.chat()));
                Some(InteractionResult::SuccessServer)
            }
            _ => None,
        }
    }
}

/// P_PRINTOUT_NEW (createPrintout): a printout of a spot in the player's dimension within 160 blocks, made from a
/// sheet of paper out of their inventory.
pub(crate) fn printout_new(host: &mut dyn ServerHost, player: PlayerRef, r: &mut Rd<'_>) {
    let (Some(pos), Some(name)) = (r.pos(), r.str()) else { return };
    let Some(level) = player.entity().level(&*host) else { return };
    let Some(at) = player.entity().block_position(&*host) else { return };
    let d2: i64 = (0..3).map(|i| i64::from(pos[i] - at[i]).pow(2)).sum();
    if d2 > 25_600 {
        return;
    }
    let Some(slot) = player.with_inventory(&*host, |inv| inv.iter().find(|(_, v)| v.project().is_some_and(|s| sid(&s) == "minecraft:paper")).map(|(i, _)| i)).flatten() else {
        return;
    };
    let Some(paper) = new_stack("minecraft:paper", 1) else { return };
    let place = ItemPlace::PlayerSlot { player: player.uuid(), slot: slot as i32 };
    let took = host.transaction(|host, tx| Ok::<u32, ()>(place.extract(host, tx, &ItemResource::of(&paper), 1).unwrap_or(0))).unwrap_or(0);
    if took != 1 {
        return;
    }
    let Some(mut s) = new_stack(PRINTOUT, 1) else { return };
    let mut t = Target::new(pos, level.dimension_id());
    t.name = target::clean_label(name.trim());
    t.to_stack(&mut s);
    if let Ok(Some(rest)) = player.give_stack(host, s) {
        let _ = player.drop_stack(host, rest, false);
    }
}

/// P_PRINTOUT_NAME (updatePrintout): the name of the printout in a hand.
pub(crate) fn printout_name(host: &mut dyn ServerHost, player: PlayerRef, r: &mut Rd<'_>) {
    let (Some(hand), Some(name)) = (r.u8(), r.str()) else { return };
    let hand = if hand == 1 { Hand::Off } else { Hand::Main };
    let Some(mut s) = hand_stack(&*host, player, hand).filter(|s| sid(s) == PRINTOUT) else { return };
    let Some(mut t) = Target::of_stack(&s) else { return };
    t.name = target::clean_label(name.trim());
    t.to_stack(&mut s);
    set_hand(host, player, hand, Some(s));
}

// ---- Tooltips

pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    let rf = |v: i64| crate::machine::commas(v);
    match sid(stack) {
        STAFF | ROD => {
            let (max, _) = energy_limits(stack);
            if sid(stack) == ROD && rod_fluid_use() > 0 {
                let line = format!("{} / {} mB", rf(i64::from(fluid_of(stack))), rf(i64::from(rod_fluid_storage())));
                lines.push((Text::literal(line), u32::MAX));
            }
            let line = format!("{} / {}", rf(i64::from(energy_of(stack))), crate::machine::lang_power(host, i64::from(max)));
            lines.push((Text::literal(line), u32::MAX));
        }
        LEVITY => {
            let line = format!("{} / {} mB", rf(i64::from(fluid_of(stack))), rf(i64::from(levity_fluid_storage())));
            lines.push((Text::literal(line), u32::MAX));
        }
        PRINTOUT => {
            if let Some(t) = Target::of_stack(stack).filter(Target::valid) {
                lines.push((legacy_text(&format!("\u{a7}7{} {} {}", t.pos[0], t.pos[1], t.pos[2])), u32::MAX));
                lines.push((Text::literal(target::dim_name(&t.dim)), u32::MAX));
            }
        }
        _ => {}
    }
}
