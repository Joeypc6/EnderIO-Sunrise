//! The telepad (TileTelePad, BlockTelePad): nine telepad blocks in a 3x3 form one machine, whose middle (the master)
//! keeps the energy, the Ender Distillation tank, the target and the queue of entities standing on it; every other
//! block answers for it (getMasterCapability, getParent): a pipe or cable on any of them fills the master, a click on
//! any of them opens the master's screen. Breaking one takes the 3x3 apart again. A formed telepad is a travel anchor
//! too (telepadIsTravelAnchor), its master the one to travel to.
//!
//! A teleport (TileTelePad.processTasks): the entities on the pad are queued (the screen's button, a rising redstone
//! signal, the dialing device); the master spends up to `use` µI a tick until the requirement (telepad_power) is met,
//! then takes 50 mB of Ender Distillation and sends the first one to the target.

use super::target::{self, Target};
use super::*;
use crate::util::*;

/// The telepad block's part (`single` until formed).
pub(crate) fn part(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<String> {
    (block_at(host, level, pos) == TELEPAD).then(|| state_prop(host, level, pos, "part").unwrap_or_else(|| "single".to_owned()))
}

/// getMaster: the formed 3x3's master for any of its blocks (None for a single or a broken one).
pub(crate) fn master(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Pos> {
    let p = part(host, level, pos)?;
    let m = target::master_of(pos, &p)?;
    (part(host, level, m).as_deref() == Some("master")).then_some(m)
}

/// Whether the 3x3 around `m` is whole: each block a telepad playing its part.
pub(crate) fn whole(host: &dyn Host, level: LevelRef, m: Pos) -> bool {
    target::PARTS.iter().all(|(name, o)| part(host, level, [m[0] + o[0], m[1] + o[1], m[2] + o[2]]).as_deref() == Some(*name))
}

/// The master's target (TileTelePad.getTarget), None when none was set.
pub(crate) fn target_of(n: &Compound) -> Option<Target> {
    gc(n, "target").and_then(Target::read)
}

// ---- Forming and breaking (BlockTelePad.getStateForPlacement, breakBlock)

/// A telepad was placed: if it completes a 3x3 of single blocks, the nine take their parts.
pub(crate) fn placed(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    let single = |p: Pos| part(&*host, level, p).as_deref() == Some("single");
    let Some(m) = target::new_master(pos, single) else { return };
    for (name, o) in target::PARTS {
        let p = [m[0] + o[0], m[1] + o[1], m[2] + o[2]];
        let _ = set_prop_in(host, level, p, "part", name);
    }
}

/// neighbor_changed of a telepad block: a formed one whose 3x3 is no longer whole goes back to single (each block
/// that changes tells its neighbours, so the whole 3x3 comes apart, as updateMultiBlock(false) did); its redstone is
/// looked at on the server tick.
pub(crate) fn neighbor_changed(level: &mut dyn LevelWriteHost, dim: &str, pos: Pos) {
    let read = |p: Pos| -> Option<String> {
        let s = level.block_state(p)?;
        if level.state_block(s) != Some(TELEPAD) {
            return None;
        }
        Some(level.state_string(s).and_then(|s| prop(&s, "part")).unwrap_or_else(|| "single".to_owned()))
    };
    let Some(me) = read(pos) else { return };
    if me != "single"
        && let Some(m) = target::master_of(pos, &me)
    {
        let whole = target::PARTS.iter().all(|(name, o)| read([m[0] + o[0], m[1] + o[1], m[2] + o[2]]).as_deref() == Some(*name));
        if !whole {
            let _ = level.set_block_property(pos, "part", "single", BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
        }
    }
    st(|s| {
        s.redstone.insert((dim.to_owned(), pos));
    });
}

/// updateRedstoneState: a rising signal on any block of a formed telepad sends what stands on it.
pub(crate) fn redstone(host: &mut dyn ServerHost, level: LevelRef, dim: &str, pos: Pos) {
    let Some(m) = master(&*host, level, pos) else { return };
    let powered = level.has_neighbor_signal(&*host, pos);
    let Some((_, n)) = data_of(&*host, level, m) else { return };
    let before = gb(&n, "redstoneActivePrev");
    if powered != before {
        let mut c = Compound::new();
        sb(&mut c, "redstoneActivePrev", powered);
        let _ = write(host, level, m, c);
    }
    if powered && !before {
        teleport_all(host, level, dim, m);
    }
}

// ---- Clicks

/// BlockTelePad.openGui: the master's screen for anyone who may use it; an unformed pad says so.
pub(crate) fn click(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, pos: Pos) -> Option<InteractionResult> {
    let Some(m) = master(&*host, level, pos) else {
        action_bar(host, player, "enderio.status.telepad.unformed", Vec::new());
        return Some(InteractionResult::SuccessServer);
    };
    let (_, n) = data_of(&*host, level, m)?;
    if access::can_access(&n, player.uuid()) {
        access::open(host, player, level, m, Mode::Telepad);
    } else if !sneaking(&*host, player) {
        action_bar(host, player, "enderio.chat.travel_accessable.error.private", vec![Text::literal(access::owner_name(&n))]);
    }
    Some(InteractionResult::SuccessServer)
}

pub(crate) const B_TELEPORT: i32 = 1;
pub(crate) const B_SETTINGS: i32 = 2;

/// The telepad screen's buttons: Teleport! (teleportAll) and the gear (the travel settings, the owner's).
pub(crate) fn button(host: &mut dyn ServerHost, player: u128, dim: &str, pos: Pos, n: &Compound, id: i32) {
    let Some(level) = host.level(dim) else { return };
    match id {
        B_TELEPORT if access::can_access(n, player) => teleport_all(host, level, dim, pos),
        // A screen with another layout reopens the menu, a couple of ticks on (as the conduit screens do).
        B_SETTINGS if access::can_ui(n, player) => st(|s| s.reopen.push((player, dim.to_owned(), pos, Mode::Settings, 2))),
        access::B_BACK => st(|s| s.reopen.push((player, dim.to_owned(), pos, Mode::Telepad, 2))),
        _ => {}
    }
}

// ---- Teleporting

/// getRange: the 3x3 and three blocks above it.
fn range(m: Pos) -> ([f64; 3], [f64; 3]) {
    (
        [f64::from(m[0] - 1), f64::from(m[1]), f64::from(m[2] - 1)],
        [f64::from(m[0] + 2), f64::from(m[1] + 3), f64::from(m[2] + 2)],
    )
}

fn in_range(host: &dyn Host, m: Pos, e: EntityRef) -> bool {
    let (a, b) = range(m);
    e.is_alive(host).unwrap_or(false)
        && e.position(host).is_some_and(|p| (0..3).all(|i| p[i] >= a[i] && p[i] < b[i]))
}

/// teleportAll: every entity on the pad joins the queue, if the master has a target.
pub(crate) fn teleport_all(host: &mut dyn ServerHost, level: LevelRef, dim: &str, m: Pos) {
    let Some((_, n)) = data_of(&*host, level, m) else { return };
    let Some(t) = target_of(&n).filter(Target::valid) else { return };
    let (a, b) = range(m);
    let mut found = Vec::new();
    let _ = level.visit_entities_in(&*host, a, b, &mut |e| {
        found.push(e);
        std::ops::ControlFlow::Continue(())
    });
    if found.is_empty() {
        return;
    }
    let need = target::telepad_power(m, t.pos, t.dim == dim);
    st(|s| {
        let q = s.queues.entry((dim.to_owned(), m)).or_default();
        for e in found {
            if !q.contains(&e) {
                q.push_back(e);
            }
        }
    });
    let mut c = Compound::new();
    si(&mut c, "requiredPower", need);
    let _ = write(host, level, m, c);
}

/// The master's tick (processTasks): a printout in the input slot sets the target; the queue spends energy and sends
/// its first entity when the requirement is met.
pub(crate) fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    if part(&*host, level, pos).as_deref() != Some("master") {
        return;
    }
    let dim = dim_of(level);
    if e.items.len() < 2 {
        e.items.resize(2, None);
    }
    if e.data.len() < screens::DATA_SLOTS {
        e.data.resize(screens::DATA_SLOTS, 0);
    }
    // A location printout sets the target and moves to the output.
    if e.items[1].is_none()
        && let Some(t) = e.items[0].as_ref().and_then(Target::of_stack)
    {
        sc(&mut e.nbt, "target", t.to_nbt());
        e.items[1] = e.items[0].take();
        queue_sync(&dim, pos);
    }
    let key = (dim.clone(), pos);
    let head = st(|s| {
        let q = s.queues.entry(key.clone()).or_default();
        q.front().copied()
    });
    if let Some(head) = head {
        let required = gi(&e.nbt, "requiredPower", 0);
        let used = gi(&e.nbt, "powerUsed", 0);
        if used >= required {
            st(|s| s.queues.get_mut(&key).and_then(VecDeque::pop_front));
            teleport(host, level, &dim, pos, e, head);
            si(&mut e.nbt, "powerUsed", 0);
        } else {
            let stored = gi(&e.nbt, "energy", 0);
            let usable = TELEPAD_USE.min(required).min(stored).max(0);
            si(&mut e.nbt, "energy", stored - usable);
            si(&mut e.nbt, "powerUsed", used + usable);
        }
        // updateQueuedEntities, every 5 ticks: those who stepped off or died leave the queue.
        if game_time(&*host, level) % 5 == 0 {
            let host_ref: &dyn Host = &*host;
            st(|s| {
                if let Some(q) = s.queues.get_mut(&key) {
                    q.retain(|e| in_range(host_ref, pos, *e));
                }
            });
        }
    }
    let (active, head) = st(|s| {
        let q = s.queues.get(&key);
        (q.is_some_and(|q| !q.is_empty()), q.and_then(|q| q.front().copied()))
    });
    if !active {
        st(|s| s.queues.remove(&key));
        si(&mut e.nbt, "powerUsed", 0);
    }
    let name = head.and_then(|h| h.name(&*host)).unwrap_or_default();
    if gs(&e.nbt, "current").unwrap_or_default() != name {
        ss(&mut e.nbt, "current", &name);
        queue_sync(&dim, pos);
    }
    fill_data(e, active);
}

fn fill_data(e: &mut Fields, active: bool) {
    let d = &mut e.data;
    crate::machine::put2(d, screens::D_ENERGY, gi(&e.nbt, "energy", 0));
    d[screens::D_FLUID] = tank(&e.nbt).1;
    let required = gi(&e.nbt, "requiredPower", 0);
    let used = gi(&e.nbt, "powerUsed", 0);
    d[screens::D_PROGRESS] = if active && required > 0 { ((used as f64 / required as f64) * 1000.0).clamp(0.0, 1000.0) as i32 } else { 0 };
    d[screens::D_BLOCKED] = i32::from(gb(&e.nbt, "wasBlocked"));
    d[screens::D_ACTIVE] = i32::from(active);
}

/// teleport(entity): 50 mB of the reagent, then the entity to the target (serverTeleport); a player's screen closes.
fn teleport(host: &mut dyn ServerHost, level: LevelRef, dim: &str, m: Pos, e: &mut Fields, entity: EntityRef) {
    if gi(&e.nbt, "requiredPower", 0) <= 0 {
        return;
    }
    let player = host.players().server_players().into_iter().find(|p| p.entity() == entity);
    let (fluid, amount) = tank(&e.nbt);
    if telepad_fluid_use() > 0 {
        if amount < telepad_fluid_use() {
            // The tank can't be drained from outside, so Java's drain here takes nothing.
            if let Some(p) = player {
                chat(host, p, "enderio.chat.telepad.noFluid", vec![Text::translate(&format!("fluid_type.{}", telepad_fluid().replacen(':', ".", 1)), Vec::new())]);
            }
            sb(&mut e.nbt, "wasBlocked", true);
            return;
        }
        set_tank(&mut e.nbt, &fluid, amount - telepad_fluid_use());
    }
    let Some(t) = target_of(&e.nbt).filter(Target::valid) else { return };
    let ok = controller::teleport_entity(host, entity, level, &t.dim, t.pos, Source::Telepad, false);
    sb(&mut e.nbt, "wasBlocked", !ok);
    if let Some(menu) = player.and_then(|p| p.container_menu(&*host)) {
        let _ = menu.close_container(host);
    }
    let _ = dim;
    let _ = m;
}

// ---- The tank (SmartTank of Ender Distillation, filled only from outside)

pub(crate) fn tank(n: &Compound) -> (String, i32) {
    let t = gc(n, "tank");
    let amount = t.map_or(0, |t| gi(t, "Amount", 0)).clamp(0, telepad_tank());
    (t.and_then(|t| gs(t, "FluidName")).filter(|_| amount > 0).unwrap_or_default(), amount)
}

fn set_tank(n: &mut Compound, fluid: &str, amount: i32) {
    let mut c = Compound::new();
    if amount > 0 {
        ss(&mut c, "FluidName", fluid);
        si(&mut c, "Amount", amount);
    }
    sc(n, "tank", c);
}

// ---- Capabilities: the energy (telepad and dialer) and the reagent tank, each answered for the master

/// The block entity a side of a travel block reaches: a telepad's master (none for a single), a dialer itself.
fn holder(host: &dyn Host, at: &BlockSide) -> Option<(Pos, &'static str)> {
    match block_at(host, at.level, at.pos).as_str() {
        TELEPAD => master(host, at.level, at.pos).map(|m| (m, TELEPAD)),
        DIALER => Some((at.pos, DIALER)),
        _ => None,
    }
}

pub(crate) struct TravelEnergy(pub BlockSide);

impl TravelEnergy {
    fn limits(block: &str) -> (i32, i32) {
        if block == TELEPAD { (TELEPAD_BUFFER, TELEPAD_INTAKE) } else { (DIALER_BUFFER, DIALER_INTAKE) }
    }
}

impl EnergyHandler for TravelEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        let Some((p, _)) = holder(&*host, &self.0) else { return 0 };
        data_of(&*host, self.0.level, p).map_or(0, |(_, n)| gi(&n, "energy", 0).max(0) as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        holder(&*host, &self.0).map_or(0, |(_, b)| Self::limits(b).0 as u32)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let _ = tx;
        let Some((p, b)) = holder(&*host, &self.0) else { return Ok(0) };
        let Some((entity, n)) = data_of(&*host, self.0.level, p) else { return Ok(0) };
        let (max, intake) = Self::limits(b);
        let stored = gi(&n, "energy", 0).max(0);
        let k = (amount.min(i32::MAX as u32) as i32).min(intake).min(max - stored).max(0);
        if k == 0 {
            return Ok(0);
        }
        let mut c = Compound::new();
        si(&mut c, "energy", stored + k);
        Ok(if matches!(entity.merge_keep(host, c), Ok(true)) { k as u32 } else { 0 })
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

pub(crate) struct TelepadFluids(pub BlockSide);

impl TelepadFluids {
    fn read(&self, host: &dyn Host) -> Option<(BlockEntityRef, Compound)> {
        let (p, b) = holder(host, &self.0)?;
        if b != TELEPAD {
            return None;
        }
        data_of(host, self.0.level, p)
    }
}

pub(crate) fn fluid_id(host: &dyn Host, r: &FluidResource) -> Option<String> {
    r.fluid().key().map(|k| k.id(host).unwrap_or_default().to_owned())
}

pub(crate) fn fluid_res(host: &dyn Host, f: &str, n: u32) -> Option<FluidResource> {
    let k = host.fluid_key(f)?;
    Some(FluidResource::of(&FluidStack::new(k, n.max(1))))
}

impl ResourceHandler<FluidResource> for TelepadFluids {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        usize::from(self.read(&*host).is_some())
    }

    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let (_, n) = self.read(&*host)?;
        let (f, a) = tank(&n);
        if a <= 0 {
            return None;
        }
        fluid_res(&*host, &f, a as u32)
    }

    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.read(&*host).map_or(0, |(_, n)| tank(&n).1 as u32)
    }

    fn capacity(&self, host: &mut dyn ServerHost, _index: usize, resource: Option<&FluidResource>) -> u32 {
        if self.read(&*host).is_none() || resource.is_some_and(|r| fluid_id(&*host, r).as_deref() != Some(telepad_fluid().as_str())) {
            return 0;
        }
        telepad_tank() as u32
    }

    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let _ = tx;
        let Some((entity, n)) = self.read(&*host) else { return Ok(0) };
        if fluid_id(&*host, resource).as_deref() != Some(telepad_fluid().as_str()) || resource.to_stack(1).has_components() {
            return Ok(0);
        }
        let (_, have) = tank(&n);
        let k = (amount.min(i32::MAX as u32) as i32).min(telepad_tank() - have).max(0);
        if k == 0 {
            return Ok(0);
        }
        let mut c = Compound::new();
        set_tank(&mut c, &telepad_fluid(), have + k);
        Ok(if matches!(entity.merge_keep(host, c), Ok(true)) { k as u32 } else { 0 })
    }

    fn extract_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &FluidResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        // setCanDrain(false).
        Ok(0)
    }
}

/// ITEMS of a telepad block (the master's two slots, getMasterCapability) or of the dialer: printouts in through the
/// INPUT slot, out of the OUTPUT one.
pub(crate) struct TravelItems(pub BlockSide);

impl TravelItems {
    fn read(&self, host: &dyn Host) -> Option<(BlockEntityRef, [Option<ItemStack>; 2])> {
        let (p, _) = holder(host, &self.0)?;
        let e = host.block_entity(self.0.level, p)?;
        let s = |i: u32| e.item_slot(host, i).ok().flatten();
        Some((e, [s(0), s(1)]))
    }
}

impl ResourceHandler<ItemResource> for TravelItems {
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        if self.read(&*host).is_some() { 2 } else { 0 }
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        self.read(&*host)?.1.get(index)?.as_ref().map(ItemResource::of)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.read(&*host).and_then(|(_, s)| s.get(index).cloned().flatten()).map_or(0, |s| s.count())
    }

    fn capacity(&self, _host: &mut dyn ServerHost, index: usize, _resource: Option<&ItemResource>) -> u32 {
        u32::from(index < 2)
    }

    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((e, slots)) = self.read(&*host) else { return Ok(0) };
        let stack = resource.as_stack();
        if index != 0 || amount == 0 || slots[0].is_some() || sid(stack) != PRINTOUT || Target::of_stack(stack).is_none() {
            return Ok(0);
        }
        let Some(one) = resource.to_stack(1) else { return Ok(0) };
        Ok(if matches!(e.set_item_slot(host, tx, 0, Some(one)), Ok(true)) { 1 } else { 0 })
    }

    fn extract_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, index: usize, resource: &ItemResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some((e, slots)) = self.read(&*host) else { return Ok(0) };
        let Some(held) = slots[1].as_ref() else { return Ok(0) };
        if index != 1 || amount == 0 || !resource.matches(held) {
            return Ok(0);
        }
        let n = held.count().min(amount);
        let rest = with_count(held, held.count() - n);
        Ok(if matches!(e.set_item_slot(host, tx, 1, rest), Ok(true)) { n } else { 0 })
    }
}
