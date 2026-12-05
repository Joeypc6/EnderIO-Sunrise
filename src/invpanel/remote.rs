//! ItemRemoteInvAccess and ItemRemoteInvAccessType: the inventory panel remotes. Sneak-using one on a panel binds it;
//! using it opens that panel's screen from afar when it is in range (the basic one 80 blocks on each axis, the
//! advanced one anywhere in the dimension, the ender one anywhere), loaded, and the remote holds at least ten ticks'
//! energy and the fluid one opening costs. While the screen is open the remote pays its energy every 10 ticks; with
//! none left (or no remote in hand) the screen closes as one out of reach does.
//!
//! Energy comes in through `ITEM_ENERGY` (a charger, a capacitor bank's charging), up to 1/100 of the capacity a call;
//! the fluid through `ITEM_FLUIDS` (a tank's container slots), its tier's fluid only, never drained out.

use super::PANEL;
use crate::config::{self, k};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// InvpanelConfig's per-tier values: the item, the range (-1 none), interdimensional, and the keys of mB per open, RF
/// per tick, mB capacity, RF capacity and the fluid. The numbers are read when used (`config`).
pub(crate) struct Tier {
    pub id: &'static str,
    pub range: i32,
    pub interdimensional: bool,
    mb_per_open: &'static str,
    rf_per_tick: &'static str,
    mb_capacity: &'static str,
    rf_capacity: &'static str,
    fluid: &'static str,
}

impl Tier {
    /// remoteInventoryMBPerOpen.
    pub(crate) fn mb_per_open(&self) -> i32 {
        config::i32(self.mb_per_open)
    }
    /// remoteInventoryRFPerTick.
    pub(crate) fn rf_per_tick(&self) -> i32 {
        config::i32(self.rf_per_tick)
    }
    /// remoteInventoryMBCapacity.
    pub(crate) fn mb_capacity(&self) -> i32 {
        config::i32(self.mb_capacity).max(0)
    }
    /// remoteInventoryRFCapacity.
    pub(crate) fn rf_capacity(&self) -> i32 {
        config::i32(self.rf_capacity).max(0)
    }
    /// remoteInventoryFluidTypes: a registry id (a bare name is this mod's).
    pub(crate) fn fluid(&self) -> String {
        config::fluid(self.fluid)
    }
}

pub(crate) static TIERS: [Tier; 3] = [
    Tier {
        id: "enderio:inventory_panel_remote",
        range: 80,
        interdimensional: false,
        mb_per_open: k::INVPANEL_REMOTE_INVENTORY_MBPER_OPEN_TIER0,
        rf_per_tick: k::INVPANEL_REMOTE_INVENTORY_RFPER_TICK_TIER0,
        mb_capacity: k::INVPANEL_REMOTE_INVENTORY_MBCAPACITY_TIER0,
        rf_capacity: k::INVPANEL_REMOTE_INVENTORY_RFCAPACITY_TIER0,
        fluid: k::INVPANEL_REMOTE_INVENTORY_FLUID_TYPES_TIER0,
    },
    Tier {
        id: "enderio:advanced_inventory_panel_remote",
        range: -1,
        interdimensional: false,
        mb_per_open: k::INVPANEL_REMOTE_INVENTORY_MBPER_OPEN_TIER1,
        rf_per_tick: k::INVPANEL_REMOTE_INVENTORY_RFPER_TICK_TIER1,
        mb_capacity: k::INVPANEL_REMOTE_INVENTORY_MBCAPACITY_TIER1,
        rf_capacity: k::INVPANEL_REMOTE_INVENTORY_RFCAPACITY_TIER1,
        fluid: k::INVPANEL_REMOTE_INVENTORY_FLUID_TYPES_TIER1,
    },
    Tier {
        id: "enderio:ender_inventory_panel_remote",
        range: -1,
        interdimensional: true,
        mb_per_open: k::INVPANEL_REMOTE_INVENTORY_MBPER_OPEN_TIER2,
        rf_per_tick: k::INVPANEL_REMOTE_INVENTORY_RFPER_TICK_TIER2,
        mb_capacity: k::INVPANEL_REMOTE_INVENTORY_MBCAPACITY_TIER2,
        rf_capacity: k::INVPANEL_REMOTE_INVENTORY_RFCAPACITY_TIER2,
        fluid: k::INVPANEL_REMOTE_INVENTORY_FLUID_TYPES_TIER2,
    },
];

pub(crate) fn tier(id: &str) -> Option<&'static Tier> {
    TIERS.iter().find(|t| t.id == id)
}

/// ItemRemoteInvAccessType.inRange.
pub(crate) fn in_range(t: &Tier, dim0: &str, p0: Pos, dim1: &str, p1: Pos) -> bool {
    if !t.interdimensional && dim0 != dim1 {
        return false;
    }
    t.range < 0 || ((p0[0] - p1[0]).abs() <= t.range && (p0[1] - p1[1]).abs() <= t.range && (p0[2] - p1[2]).abs() <= t.range)
}

fn energy_of(s: &ItemStack) -> i32 {
    custom_data(s).map_or(0, |c| gi(&c, "Energy", 0)).max(0)
}

fn fluid_of(s: &ItemStack) -> i32 {
    custom_data(s).map_or(0, |c| gi(&c, "fluidAmount", 0)).max(0)
}

fn target_of(s: &ItemStack) -> Option<(String, Pos)> {
    let c = custom_data(s)?;
    let t = gc(&c, "remote")?;
    Some((gs(t, "dim")?, [gi(t, "x", 0), gi(t, "y", 0), gi(t, "z", 0)]))
}

fn with_data(s: &ItemStack, f: impl FnOnce(&mut Compound)) -> ItemStack {
    let mut out = s.clone();
    let mut c = custom_data(s).unwrap_or_default();
    f(&mut c);
    set_custom_data(&mut out, c);
    out
}

fn chat(host: &mut dyn ServerHost, player: u128, key: &str, english: &str) {
    // The server has no language: Ender IO's English (the key names it).
    let _ = key;
    if let Some(p) = host.player(player) {
        let _ = p.action_bar(host, Text::literal(english));
    }
}

// ---- The players with a panel open through a remote

#[derive(Clone)]
struct Open {
    dim: String,
    pos: Pos,
    keep: bool,
}

static OPEN: Mutex<Option<HashMap<u128, Open>>> = Mutex::new(None);

fn open_map<T>(f: impl FnOnce(&mut HashMap<u128, Open>) -> T) -> T {
    f(OPEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// The panel's menu stays open past reach for this player (canInteractWith: a remote with energy in hand).
pub(crate) fn keeps_open(player: u128) -> bool {
    open_map(|m| m.get(&player).is_some_and(|o| o.keep))
}

fn held(host: &dyn Host, player: u128, hand: Hand) -> Option<ItemStack> {
    let p = host.player(player)?;
    LivingRef::new(p.entity()).with_hand_item(host, hand, |s| s.project()).flatten()
}

/// Ticker / InventoryPanelContainer.tick: the remote in the main hand (else the off hand) pays rfPerTick x 10 every 10
/// ticks; the menu stays open while one with energy is held.
pub(crate) fn server_tick(host: &mut dyn ServerHost) {
    let players: Vec<(u128, Open)> = open_map(|m| m.iter().map(|(k, v)| (*k, v.clone())).collect());
    let now = host.level("minecraft:overworld").and_then(|l| l.game_time(&*host)).unwrap_or(0);
    for (player, o) in players {
        let open = host.player(player).and_then(|p| p.container_menu(&*host)).and_then(|m| m.kind(&*host)).flatten();
        if open.as_deref() != Some(PANEL) || super::panel::viewing(player).is_none_or(|(d, p)| d != o.dim || p != o.pos) {
            open_map(|m| m.remove(&player));
            continue;
        }
        let hand = [Hand::Main, Hand::Off].into_iter().find(|h| held(&*host, player, *h).is_some_and(|s| tier(sid(&s)).is_some()));
        let keep = match hand {
            Some(hand) => {
                let Some(s) = held(&*host, player, hand) else { continue };
                let t = tier(sid(&s)).expect("a remote");
                if now % 10 == 0 {
                    // extractInternal: the whole use, or empty.
                    let have = energy_of(&s);
                    let use_ = t.rf_per_tick() * 10;
                    let next = if have >= use_ { have - use_ } else { 0 };
                    if next != have {
                        let new = with_data(&s, |c| si(c, "Energy", next));
                        if let Some(p) = host.player(player) {
                            let _ = LivingRef::new(p.entity()).set_hand_item(host, hand, Some(new));
                        }
                    }
                }
                let energy = held(&*host, player, hand).map_or(0, |s| energy_of(&s));
                if energy <= 0 {
                    chat(host, player, "enderio.remoteinv.chat.outofpower", "ERROR: Out of power");
                }
                energy > 0
            }
            None => false,
        };
        open_map(|m| {
            if let Some(x) = m.get_mut(&player) {
                x.keep = keep;
            }
        });
    }
}

// ---- The item

pub(crate) struct Remote;

pub(crate) fn register(r: &mut dyn Registrar) {
    for t in TIERS.iter() {
        let k = r.item_key(t.id);
        r.item_part(k, Remote);
        r.item_capability(&ITEM_ENERGY, t.id, move |_, place: &ItemPlace| Some(Box::new(RemoteEnergy(place.clone(), t))));
        r.item_capability_before_game(&ITEM_FLUIDS, t.id, move |_, place: &ItemPlace| {
            Some(Box::new(RemoteFluids(place.clone(), t)) as Box<dyn ResourceHandler<FluidResource>>)
        });
    }
}

/// onItemUseFirst: sneaking on a panel binds the remote to it.
fn bind(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let p = host.player(click.player)?;
    if !sneaking(&*host, p) {
        return None;
    }
    let level = here(&*host)?;
    if level.block(&*host, click.pos).and_then(|b| b.id(&*host).map(str::to_owned)).as_deref() != Some(PANEL) {
        return None;
    }
    let s = click.stack?.clone();
    tier(sid(&s))?;
    let dim = host.dimension().to_owned();
    let pos = click.pos;
    let new = with_data(&s, |c| {
        let mut t = Compound::new();
        si(&mut t, "x", pos[0]);
        si(&mut t, "y", pos[1]);
        si(&mut t, "z", pos[2]);
        ss(&mut t, "dim", &dim);
        sc(c, "remote", t);
    });
    let _ = LivingRef::new(p.entity()).set_hand_item(host, click.hand, Some(new));
    chat(host, click.player, "enderio.remoteinv.chat.set", "Target set");
    Some(InteractionResult::Success)
}

/// onItemRightClick: the checks in Java's order, then the panel's screen.
fn use_remote(host: &mut dyn ServerHost, player: u128, hand: Hand, s: &ItemStack) -> Option<InteractionResult> {
    let t = tier(sid(s))?;
    let done = Some(InteractionResult::Success);
    let Some((dim, pos)) = target_of(s) else {
        chat(host, player, "enderio.remoteinv.chat.notarget", "ERROR: No target");
        return done;
    };
    let p = host.player(player)?;
    let here_dim = host.dimension().to_owned();
    let at = p.entity().position(&*host).map_or([0, 0, 0], |v| [v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32]);
    if !in_range(t, &dim, pos, &here_dim, at) {
        chat(host, player, "enderio.remoteinv.chat.outofrange", "ERROR: Out of range");
        return done;
    }
    let Some(level) = host.level(&dim) else {
        chat(host, player, "enderio.remoteinv.chat.invalidtargetworld", "ERROR: Target in unaccessible dimension");
        return done;
    };
    if !level.is_loaded(&*host, pos) {
        chat(host, player, "enderio.remoteinv.chat.notloaded", "ERROR: Target is not loaded");
        return done;
    }
    if level.block(&*host, pos).and_then(|b| b.id(&*host).map(str::to_owned)).as_deref() != Some(PANEL) {
        chat(host, player, "enderio.remoteinv.chat.invalidtarget", "ERROR: Target does not exist");
        return done;
    }
    if energy_of(s) < t.rf_per_tick() * 10 {
        chat(host, player, "enderio.remoteinv.chat.outofpower", "ERROR: Out of power");
        return done;
    }
    let fluid = fluid_of(s);
    if t.mb_per_open() > fluid {
        // "ERROR: Out of {FLUIDNAME}": the fluid's own name (English on the server).
        let fluid_id = t.fluid();
        let path = fluid_id.split_once(':').map_or(fluid_id.as_str(), |(_, p)| p);
        let name: String = path.split('_').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" ");
        chat(host, player, "enderio.remoteinv.chat.outoffluid", &format!("ERROR: Out of {name}"));
        return done;
    }
    let Some(entity) = host.block_entity(level, pos) else {
        chat(host, player, "enderio.remoteinv.chat.error", "ERROR: Technical error, see log");
        return done;
    };
    // drain: the opening's fluid.
    let new = with_data(s, |c| si(c, "fluidAmount", fluid - t.mb_per_open()));
    let _ = LivingRef::new(p.entity()).set_hand_item(host, hand, Some(new));
    open_map(|m| m.insert(player, Open { dim: dim.clone(), pos, keep: true }));
    if entity.data_slots(&*host).is_none_or(|d| d.len() < crate::machine::DATA_SLOTS) {
        let _ = entity.set_data_slots(host, vec![0; crate::machine::DATA_SLOTS]);
    }
    match p.open_menu(host, entity) {
        Ok(true) => super::panel::opened(player, &dim, pos),
        _ => {
            // TODO(sunrise): a block entity's menu in another dimension than the player's (the ender remote across
            // dimensions) needs PlayerRef::open_menu to accept one; refused, the opening's fluid is given back.
            let back = with_data(s, |c| si(c, "fluidAmount", fluid));
            let _ = LivingRef::new(p.entity()).set_hand_item(host, hand, Some(back));
            open_map(|m| m.remove(&player));
            chat(host, player, "enderio.remoteinv.chat.invalidtargetworld", "ERROR: Target in unaccessible dimension");
        }
    }
    done
}

#[mod_api::sunrise_part]
impl ItemPart for Remote {
    fn on_item_use_first(&self, host: HostSide, event: &mut OnItemUseFirstEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else { return None };
        bind(host, event.click)
    }

    fn use_item(&self, host: HostSide, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => {
                let s = event.stack.clone();
                use_remote(host, event.player, event.hand, &s)
            }
            HostSide::Client(_) => Some(InteractionResult::Success),
        }
    }

    /// PowerBarOverlayRenderHelper: the energy as the item's bar.
    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        let Some(t) = tier(sid(event.stack)) else { return };
        let cap = t.rf_capacity().max(1);
        let e = energy_of(event.stack).min(cap);
        *event.bar = Some(((e as i64 * 13 + i64::from(cap) / 2) / i64::from(cap)) as i32).map(|w| (w, 0xFF_0000));
    }
}

/// The tooltip's energy and fluid lines (LangPower.RF, LangFluid.MB).
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    let Some(t) = tier(sid(stack)) else { return };
    let rf = format!("{} / {}", crate::machine::commas(i64::from(energy_of(stack))), crate::machine::lang_power(host, i64::from(t.rf_capacity())));
    lines.push((Text::literal(&rf), u32::MAX));
    let mb = format!("{} mB {}", crate::machine::commas(i64::from(fluid_of(stack))), host.fluid_name(&t.fluid()));
    lines.push((Text::literal(&mb), u32::MAX));
}

/// IInternalPoweredItem: getMaxInput = capacity / 100; no output.
struct RemoteEnergy(ItemPlace, &'static Tier);

impl EnergyHandler for RemoteEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.0.with_stack(host, |s| s.project()).flatten().map_or(0, |s| energy_of(&s) as u32)
    }

    fn capacity(&self, _host: &mut dyn ServerHost) -> u32 {
        self.1.rf_capacity() as u32
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &TransactionContext, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.0.with_stack(host, |s| s.project()).flatten() else { return Ok(0) };
        let have = energy_of(&s);
        let n = (amount.min(i32::MAX as u32) as i32).min(self.1.rf_capacity() / 100).min(self.1.rf_capacity() - have).max(0);
        if n == 0 {
            return Ok(0);
        }
        let Some(next) = with_count(&with_data(&s, |c| si(c, "Energy", have + n)), 1) else { return Ok(0) };
        Ok(if self.0.exchange(host, tx, &ItemResource::of(&next), 1) == Ok(1) { n as u32 } else { 0 })
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

/// The remote's fluid handler (CapabilityProvider): its tier's fluid in, up to the capacity; never out.
struct RemoteFluids(ItemPlace, &'static Tier);

impl ResourceHandler<FluidResource> for RemoteFluids {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, _index: usize) -> Option<FluidResource> {
        let n = self.0.with_stack(host, |s| s.project()).flatten().map_or(0, |s| fluid_of(&s));
        (n > 0).then(|| crate::machines2::fluid_res(&*host, &self.1.fluid(), n as u32)).flatten()
    }
    fn amount(&self, host: &mut dyn ServerHost, _index: usize) -> u32 {
        self.0.with_stack(host, |s| s.project()).flatten().map_or(0, |s| fluid_of(&s) as u32)
    }
    fn capacity(&self, _host: &mut dyn ServerHost, _index: usize, _resource: Option<&FluidResource>) -> u32 {
        self.1.mb_capacity() as u32
    }
    fn insert_at(&self, host: &mut dyn ServerHost, tx: &TransactionContext, _index: usize, resource: &FluidResource, amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        let Some(s) = self.0.with_stack(host, |s| s.project()).flatten() else { return Ok(0) };
        if crate::machines2::fluid_id(&*host, resource).as_deref() != Some(self.1.fluid().as_str()) {
            return Ok(0);
        }
        let have = fluid_of(&s);
        let n = (amount.min(i32::MAX as u32) as i32).min(self.1.mb_capacity() - have).max(0);
        if n == 0 {
            return Ok(0);
        }
        let Some(next) = with_count(&with_data(&s, |c| si(c, "fluidAmount", have + n)), 1) else { return Ok(0) };
        Ok(if self.0.exchange(host, tx, &ItemResource::of(&next), 1) == Ok(1) { n as u32 } else { 0 })
    }
    fn extract_at(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _index: usize, _resource: &FluidResource, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let basic = &TIERS[0];
        assert!(in_range(basic, "a", [0, 64, 0], "a", [80, 0, -80]));
        assert!(!in_range(basic, "a", [0, 64, 0], "a", [81, 64, 0]));
        assert!(!in_range(basic, "a", [0, 64, 0], "b", [0, 64, 0]));
        let adv = &TIERS[1];
        assert!(in_range(adv, "a", [0, 0, 0], "a", [100_000, 0, 0]));
        assert!(!in_range(adv, "a", [0, 0, 0], "b", [0, 0, 0]));
        let ender = &TIERS[2];
        assert!(in_range(ender, "a", [0, 0, 0], "b", [9_999_999, 0, 0]));
    }

    #[test]
    fn tiers_as_config() {
        assert_eq!(TIERS.iter().map(|t| t.mb_per_open()).collect::<Vec<_>>(), [100, 25, 15]);
        assert_eq!(TIERS.iter().map(|t| t.rf_per_tick()).collect::<Vec<_>>(), [4, 6, 8]);
        assert_eq!(TIERS.iter().map(|t| t.mb_capacity()).collect::<Vec<_>>(), [2000, 1000, 1500]);
        assert_eq!(TIERS.iter().map(|t| t.rf_capacity()).collect::<Vec<_>>(), [60_000, 120_000, 150_000]);
    }
}
