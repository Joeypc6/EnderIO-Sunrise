//! Photovoltaic panels (machines/machine/solar: TileSolarPanel, SolarPanelNetwork, SolarType, SolarConfig): the
//! panels of one kind that touch side by side are one network; the network works out every 100 ticks what the sun
//! (time of day, weather, sky above each panel) gives, and each panel offers the network's energy of the tick to the
//! block below it through that block's `ENERGY` (from above), as Java pushes into the receptor under the panel.
//! A panel answers `ENERGY` on its bottom face (what the network makes now, of its peak), taking and giving nothing.

use crate::config;
use crate::util::*;
use mod_api::*;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// The panels and SolarConfig.blockGen (energy per tick each): simple, normal, advanced, vibrant.
pub(crate) const PANELS: [(&str, i32); 4] = [
    ("enderio:simple_solar_panel", 10),
    ("enderio:solar_panel", 40),
    ("enderio:advanced_solar_panel", 80),
    ("enderio:vibrant_solar_panel", 160),
];

/// SolarConfig.solarRecalcSunTick.
fn recalc() -> i64 { config::int(config::k::SOLAR_SOLAR_RECALC_SUN_TICK) }
const SUNSHINE: &str = "enderio:liquid_sunshine";

/// SolarConfig.solarPanel<n>Gen of the panel (the numbers in `PANELS` are the defaults).
pub(crate) fn rf_per_tick(id: &str) -> Option<i32> {
    PANELS.iter().position(|(p, _)| *p == id).map(config::solar_gen)
}

pub(crate) struct Solar;

// ---- The networks (SolarPanelNetwork)

#[derive(Default)]
struct Net {
    panels: HashSet<Pos>,
    max_per_tick: i32,
    avail_per_tick: i32,
    avail_this_tick: i32,
    last_tick: i64,
    next_collect: i64,
}

#[derive(Default)]
struct Nets {
    of: HashMap<(String, Pos), u32>,
    nets: HashMap<(String, u32), Net>,
    next: u32,
}

static NETS: Mutex<Option<Nets>> = Mutex::new(None);

fn nets<T>(f: impl FnOnce(&mut Nets) -> T) -> T {
    f(NETS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Nets::default))
}

fn block_at(host: &dyn Host, level: LevelRef, p: Pos) -> Option<String> {
    level.block(host, p).map(|b| b.id(host).unwrap_or_default().to_owned())
}

/// destroyNetwork: its panels forget it and build a new one on their next tick.
fn destroy(dim: &str, id: u32) {
    nets(|n| {
        if let Some(net) = n.nets.remove(&(dim.to_owned(), id)) {
            for p in net.panels {
                n.of.remove(&(dim.to_owned(), p));
            }
        }
    });
}

/// The network a panel's neighbour changed beside: gone (a panel placed or broken beside it joins or splits it).
pub(crate) fn neighbour_changed(dim: &str, pos: Pos) {
    if let Some(id) = nets(|n| n.of.get(&(dim.to_owned(), pos)).copied()) {
        destroy(dim, id);
    }
}

/// SolarPanelNetwork.build / cleanupMemberlist: the panels of the same kind reached side by side (any kind with
/// SolarConfig.canSolarTypesJoin), the old networks they had taken over.
fn build(host: &dyn Host, level: LevelRef, dim: &str, pos: Pos, kind: &str) -> u32 {
    let joins = config::bool(config::k::SOLAR_CAN_SOLAR_TYPES_JOIN);
    let mut panels = HashSet::new();
    let mut todo = vec![pos];
    while let Some(p) = todo.pop() {
        if !panels.insert(p) {
            continue;
        }
        for f in 2..6 {
            let q = step(p, f);
            if !panels.contains(&q) && block_at(host, level, q).as_deref().is_some_and(|b| b == kind || (joins && rf_per_tick(b).is_some())) {
                todo.push(q);
            }
        }
    }
    nets(|n| {
        let olds: HashSet<u32> = panels.iter().filter_map(|p| n.of.get(&(dim.to_owned(), *p)).copied()).collect();
        for id in olds {
            if let Some(net) = n.nets.remove(&(dim.to_owned(), id)) {
                for p in net.panels {
                    n.of.remove(&(dim.to_owned(), p));
                }
            }
        }
        n.next = n.next.wrapping_add(1);
        let id = n.next;
        for p in &panels {
            n.of.insert((dim.to_owned(), *p), id);
        }
        n.nets.insert((dim.to_owned(), id), Net { panels, next_collect: 0, last_tick: -1, ..Net::default() });
        id
    })
}

// ---- The sun (TileSolarPanel.calculateLightRatio, calculateLocalLightRatio)

/// 1.12's World.getCelestialAngle(1.0) from the time of day (26.3's sun follows the same curve).
pub(crate) fn celestial_angle(day_time: i64) -> f32 {
    let i = day_time.rem_euclid(24000) as f32;
    let mut f = (i + 1.0) / 24000.0 - 0.25;
    if f < 0.0 {
        f += 1.0;
    }
    if f > 1.0 {
        f -= 1.0;
    }
    let f1 = 1.0 - ((f64::from(f) * std::f64::consts::PI).cos() as f32 + 1.0) / 2.0;
    f + (f1 - f) / 3.0
}

/// calculateLightRatio: the sky light left after the darkening (time, rain, thunder), times the cosine of the sun's
/// angle eased a fifth towards noon, in fifteenths.
pub(crate) fn light_ratio(sky_darken: i32, day_time: i64) -> f32 {
    let light = 15 - sky_darken;
    let tau = std::f32::consts::PI * 2.0;
    let mut angle = celestial_angle(day_time) * tau;
    if angle < std::f32::consts::PI {
        angle += (0.0 - angle) * 0.2;
    } else {
        angle += (tau - angle) * 0.2;
    }
    let v = ((light as f32) * angle.cos()).round() as i32;
    v.clamp(0, 15) as f32 / 15.0
}

fn day_time(host: &dyn Host, level: LevelRef) -> i64 {
    level.clock_time(host).or_else(|| level.day_time(host)).unwrap_or(6000)
}

pub(crate) fn level_ratio(host: &dyn Host, level: LevelRef) -> f32 {
    light_ratio(level.get_sky_darken(host).unwrap_or(0), day_time(host, level))
}

/// Liquid Sunshine right above: its level (getScaledLevel: the fluid's eighths).
fn sunshine(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<f32> {
    let fs = level.fluid_state(host, [pos[0], pos[1] + 1, pos[2]])?;
    (config::bool(config::k::SOLAR_SOLAR_POWERED_BY_SUNSHINE) && fs.amount > 0 && fs.fluid.id(host) == Some(SUNSHINE)).then(|| f32::from(fs.amount) / 8.0)
}

/// isSolarPowered: the sky seen from the block above.
fn sees_sky(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    level.can_see_sky(host, [pos[0], pos[1] + 1, pos[2]]).unwrap_or(false)
}

/// isPowered: the sky, or Liquid Sunshine above (solarPoweredBySunshine).
fn powered(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    sees_sky(host, level, pos) || sunshine(host, level, pos).is_some()
}

pub(crate) fn local_ratio(host: &dyn Host, level: LevelRef, pos: Pos, base: f32) -> f32 {
    let mut ratio = if sees_sky(host, level, pos) { base } else { 0.0 };
    if ratio < 1.0
        && let Some(v) = sunshine(host, level, pos)
    {
        ratio = ratio.max(v);
    }
    ratio
}

/// updateEnergy: once a tick, and every 100 ticks the network's production worked out again.
fn update(host: &dyn Host, level: LevelRef, dim: &str, id: u32) {
    let tick = level.game_time(host).unwrap_or(0);
    let (last, next, panels) = match nets(|n| n.nets.get(&(dim.to_owned(), id)).map(|x| (x.last_tick, x.next_collect, x.panels.clone()))) {
        Some(v) => v,
        None => return,
    };
    if tick == last {
        return;
    }
    let mut collected = None;
    if tick > next {
        let base = level_ratio(host, level);
        let (mut max, mut avail) = (0i32, 0i32);
        for p in &panels {
            let Some(rf) = block_at(host, level, *p).as_deref().and_then(rf_per_tick) else {
                destroy(dim, id);
                return;
            };
            max += rf;
            avail += (rf as f32 * local_ratio(host, level, *p, base)).floor() as i32;
        }
        collected = Some((max, avail));
    }
    nets(|n| {
        if let Some(net) = n.nets.get_mut(&(dim.to_owned(), id)) {
            net.last_tick = tick;
            if let Some((max, avail)) = collected {
                net.next_collect = tick + recalc();
                net.max_per_tick = max;
                net.avail_per_tick = avail;
            }
            net.avail_this_tick = net.avail_per_tick;
        }
    });
}

fn net_of(dim: &str, pos: Pos) -> Option<u32> {
    nets(|n| n.of.get(&(dim.to_owned(), pos)).copied())
}

/// SolarPanelNetwork.getConduitProbeInformation (the conduit probe on a panel, `probe.rs`): the last access is read
/// before getEnergyAvailablePerTick updates it, as Java's order has it; no network (NoSolarPanelNetwork) prints nothing.
pub(crate) fn probe_lines(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Vec<Text> {
    let dim = host.dimension().to_owned();
    let Some(id) = net_of(&dim, pos) else { return Vec::new() };
    let now = level.game_time(&*host).unwrap_or(0);
    let last = nets(|n| n.nets.get(&(dim.clone(), id)).map(|x| x.last_tick)).unwrap_or(-1);
    update(&*host, level, &dim, id);
    let Some((panels, avail, max)) = nets(|n| n.nets.get(&(dim.clone(), id)).map(|x| (x.panels.clone(), x.avail_per_tick, x.max_per_tick))) else {
        return Vec::new();
    };
    let lit = |s: String| Text::literal(s);
    let mut out = vec![
        Text::translate("enderio.block_solar_panel.probe.production", vec![lit(panels.len().to_string()), lit(avail.to_string()), lit(max.to_string())]),
        Text::translate("enderio.block_solar_panel.probe.last_access", vec![lit((now - last).to_string())]),
    ];
    let mut sorted: Vec<Pos> = panels.into_iter().collect();
    sorted.sort_unstable();
    for p in sorted {
        if !powered(&*host, level, p) {
            out.push(Text::translate("enderio.block_solar_panel.probe.no_sun", vec![lit(format!("{}, {}, {}", p[0], p[1], p[2]))]));
        }
    }
    if out.len() == 2 {
        out.push(Text::translate("enderio.block_solar_panel.probe.all_sun", Vec::new()));
    }
    out
}

/// TileSolarPanel.doUpdate on the server.
fn tick(host: &mut dyn ServerHost, pos: Pos, e: &mut Fields) {
    let Some(level) = here(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(kind) = block_at(&*host, level, pos) else { return };
    if rf_per_tick(&kind).is_none() {
        return;
    }
    let id = match net_of(&dim, pos) {
        Some(id) => id,
        None => build(&*host, level, &dim, pos, &kind),
    };
    let idle = gi(&e.nbt, "hz_idle", 0);
    if idle > 0 {
        si(&mut e.nbt, "hz_idle", idle - 1);
        return;
    }
    let below = [pos[0], pos[1] - 1, pos[2]];
    let takes = crate::bank::takes_energy(host, level, below, Some(Direction::Up)).unwrap_or(false);
    if !takes {
        let r = level_random(host, level, |r| r.next_int_bound(256)).unwrap_or(0);
        si(&mut e.nbt, "hz_idle", r);
        return;
    }
    update(&*host, level, &dim, id);
    let can = nets(|n| n.nets.get(&(dim.clone(), id)).map_or(0, |x| x.avail_this_tick));
    if can > 0 {
        let sent = crate::machine::give_energy(host, level, below, Some(Direction::Up), can);
        nets(|n| {
            if let Some(net) = n.nets.get_mut(&(dim.clone(), id)) {
                net.avail_this_tick = (net.avail_this_tick - sent).max(0);
            }
        });
    } else {
        let r = level_random(host, level, |r| r.next_int_bound(32)).unwrap_or(0);
        si(&mut e.nbt, "hz_idle", r);
    }
}

type Fields = mod_api::item::containers::ModBlockEntityFields;

/// `ENERGY` of a panel's bottom face (InternalGeneratorTileWrapper of ILegacyPoweredTile): stored is what the
/// network makes per tick now, the capacity its peak; it takes and gives nothing (it pushes).
pub(crate) struct PanelEnergy(pub BlockSide);

impl PanelEnergy {
    fn figures(&self, host: &mut dyn ServerHost) -> (u32, u32) {
        let dim = host.dimension().to_owned();
        let Some(id) = net_of(&dim, self.0.pos) else { return (0, 0) };
        update(&*host, self.0.level, &dim, id);
        nets(|n| n.nets.get(&(dim.clone(), id)).map_or((0, 0), |x| (x.avail_per_tick.max(0) as u32, x.max_per_tick.max(0) as u32)))
    }
}

impl EnergyHandler for PanelEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        self.figures(host).0
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        self.figures(host).1
    }

    fn insert(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }

    fn extract(&self, _host: &mut dyn ServerHost, _tx: &TransactionContext, _amount: u32) -> Result<u32, TransactionError<Overanswered>> {
        Ok(0)
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    let ids: Vec<&str> = PANELS.iter().map(|(id, _)| *id).collect();
    let ty = r.block_entity_type("solar_panel").blocks(&ids).build();
    r.block_entity_part(&ty, Solar).expect("enderio:solar_panel is a native block entity type");
    r.block_entity_capability_before_game(&ENERGY, &ty, |_, at, _, _, offer| {
        // canConnectEnergy: the bottom only.
        if at.side == Some(Direction::Down) {
            offer.offer(|| Box::new(PanelEnergy(at)));
        }
    });
}

/// BlockItemSolarPanel: "Max Output: <n> µI/t".
pub(crate) fn tooltip(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>) {
    let Some(rf) = rf_per_tick(sid(stack)) else { return };
    let line = lang(host, "enderio.block_solar_panel.tooltip.maxoutput", "Max Output: %s").replacen("%s", &crate::ui::rft(i64::from(rf)), 1);
    lines.push((Text::literal(&line), u32::MAX));
}

#[mod_api::sunrise_part]
impl BlockPart for Solar {
    fn neighbor_changed(&self, _level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        neighbour_changed(event.dimension.key().id(), pa(event.pos));
    }

    /// BlockSolarPanel.randomDisplayTick: the vibrant panel's coloured specks while the sun reaches it, more in
    /// brighter light.
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        let Some(id) = host.block_state_string(event.state) else { return };
        if !id.starts_with("enderio:vibrant_solar_panel") {
            return;
        }
        let pos = pa(event.pos);
        let level = event.level;
        if !powered(&*host, level, pos) {
            return;
        }
        let ratio = local_ratio(&*host, level, pos, level_ratio(&*host, level));
        if ratio / 3.0 <= event.random.next_float() {
            return;
        }
        let Some(k) = crate::power::KEYS.get() else { return };
        let x = f64::from(pos[0]) + 0.5 + (f64::from(event.random.next_float()) - 0.5) * 0.5;
        let z = f64::from(pos[2]) + 0.5 + (f64::from(event.random.next_float()) - 0.5) * 0.5;
        let y = f64::from(pos[1]) + 0.15625;
        let c = [0.278_431_37, 0.623_529_4, 0.639_215_7];
        let _ = host.add_particle(&ParticleOptions::dust(k.dust, c, 1.0), [x, y, z], [0.0; 3]);
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Solar {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_and_midnight() {
        // Noon (6000): the full sky light; midnight (18000): none.
        assert_eq!(light_ratio(0, 6000), 1.0);
        assert_eq!(light_ratio(11, 18000), 0.0);
        // Rain darkens the sky (getSkyDarken 3 at noon): 12 / 15.
        assert_eq!(light_ratio(3, 6000), 0.8);
    }

    #[test]
    fn morning_is_weaker() {
        let morning = light_ratio(0, 1000);
        assert!(morning > 0.0 && morning < 1.0, "{morning}");
    }

    #[test]
    fn panel_outputs() {
        assert_eq!(rf_per_tick("enderio:simple_solar_panel"), Some(10));
        assert_eq!(rf_per_tick("enderio:vibrant_solar_panel"), Some(160));
        assert_eq!(rf_per_tick("enderio:alloy_smelter"), None);
    }
}
