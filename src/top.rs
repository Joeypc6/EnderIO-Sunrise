//! TOPCompatibility (1.12 Ender IO has The One Probe, not WAILA): the probe lines from the server's state, through
//! jade-fork's provider API. Jade draws the energy bar, the tanks and the slots itself from the fork's ENERGY,
//! FLUIDS and ITEMS capabilities; the redstone and side lines are TOP's "extended" ones, options here (off by
//! default, as TopConfig).

#[allow(unused_imports)]
use crate::bank::{bank, with_net};
#[allow(unused_imports)]
use crate::machine::*;
#[allow(unused_imports)]
use crate::util::*;
use mod_api::*;

pub(crate) fn register(host: &dyn Host) {
    mod_api::if_installed!(host, jade, {
        register_jade();
    });
}

/// [`register`] from `client_setup`, whose context has no level host for `if_installed!` but says what is loaded.
pub(crate) fn register_setup(context: &dyn ClientSetupContext) {
    #[cfg(feature = "jade")]
    if context.is_loaded("jade") {
        register_jade();
    }
    let _ = context;
}

#[cfg(feature = "jade")]
fn register_jade() {
    use crate::config::{bool, k};
    // TopConfig.enabled: the probe support can be switched off (read once the files are, else the default: on).
    if !bool(k::TOP_ENABLED) {
        return;
    }
    // TopConfig.show<..>ByDefault: Java shows the rest only in the probe's extended mode; here they are options.
    ::jade::register_option("plugin_enderio.redstone", "Ender IO Redstone", bool(k::TOP_SHOW_REDSTONE_BY_DEFAULT));
    ::jade::register_option("plugin_enderio.side_config", "Ender IO Side Config", bool(k::TOP_SHOW_SIDE_CONFIG_BY_DEFAULT));
    ::jade::register_option("plugin_enderio.range", "Ender IO Range", bool(k::TOP_SHOW_RANGE_BY_DEFAULT));
    ::jade::register_option("plugin_enderio.mobs", "Ender IO Mobs", bool(k::TOP_SHOW_MOBS_BY_DEFAULT));
    ::jade::register_option("plugin_enderio.xp", "Ender IO XP", bool(k::TOP_SHOW_XPBY_DEFAULT));
    ::jade::register_option("plugin_enderio.item_count", "Ender IO Item Count", bool(k::TOP_SHOW_ITEM_COUNT_DEFAULT));
    ::jade::register_option("plugin_enderio.channels", "Ender IO Channels", bool(k::TOP_SHOW_CHANNELS_BY_DEFAULT));
    ::jade::register_option("plugin_enderio.progress", "Ender IO Progress", bool(k::TOP_SHOW_PROGRESS_BY_DEFAULT));
    ::jade::register_mod_name("enderio", "Ender IO");
    ::jade::register_server(lines);
    ::jade::register_progress(progress);
}

#[cfg(feature = "jade")]
fn fields(host: &dyn Host, req: &::jade::Request, slots: usize) -> Option<Fields> {
    let level = host.level(&req.dimension)?;
    let entity = host.block_entity(level, req.pos)?;
    let mut f = Fields::default();
    f.nbt = entity.data(host)?;
    f.items = (0..slots as u32).map(|i| entity.item_slot(host, i).ok().flatten()).collect();
    Some(f)
}

/// mkProgressLine with progress: the bar, "<n> %".
#[cfg(feature = "jade")]
fn progress(host: &mut dyn ServerHost, req: &::jade::Request) -> Vec<(f32, Option<String>)> {
    // TopConfig.showProgressByDefault: the progress line, an option here as the other lines.
    if !::jade::plugin_on(&*host, "plugin_enderio.progress") {
        return Vec::new();
    }
    let Some(m) = mach(&req.block) else { return Vec::new() };
    let Some(e) = fields(&*host, req, m.slots) else { return Vec::new() };
    let p = match m.kind {
        Kind::Stirling => {
            let total = gi(&e.nbt, "totalBurnTime", 0);
            let burn = gi(&e.nbt, "burnTime", 0);
            if burn > 0 && total > 0 { burn as f32 / total as f32 } else { 0.0 }
        }
        _ => task(&e).map_or(0.0, |t| t.progress()),
    };
    if p > 0.0 && energy(&e) > 0 { vec![(p, Some(format!("{} %", (p * 100.0) as i32)))] } else { Vec::new() }
}

#[cfg(feature = "jade")]
fn hit_face(req: &::jade::Request) -> Option<usize> {
    let hit = req.hit.or_else(::jade::request_hit)?;
    let pos = req.pos;
    let local = [hit[0] - f64::from(pos[0]), hit[1] - f64::from(pos[1]), hit[2] - f64::from(pos[2])];
    let mut best = (f64::MAX, 0usize);
    for (axis, plane, face) in [(0usize, 0.0f64, 4usize), (0, 1.0, 5), (1, 0.0, 0), (1, 1.0, 1), (2, 0.0, 2), (2, 1.0, 3)] {
        let d = (local[axis] - plane).abs();
        if d < best.0 {
            best = (d, face);
        }
    }
    Some(best.1)
}

#[cfg(feature = "jade")]
fn lines(host: &mut dyn ServerHost, req: &::jade::Request, out: &mut Vec<::jade::Line>) {
    let block = req.block.as_str();
    if crate::wireless::jade_lines(host, req, out) {
        return;
    }
    if crate::conduits::model::is_bundle_id(block) {
        bundle_lines(host, req, out);
        return;
    }
    if crate::paint::is_painted(block) {
        paint_lines(host, req, out);
        return;
    }
    let is_bank = bank(block).is_some();
    let Some(m) = mach(block).map(Some).or(is_bank.then_some(None)) else { return };
    let Some(e) = fields(&*host, req, m.map_or(1, |m| m.slots)) else { return };
    let mut push = |s: String| out.push(::jade::Line::text(s));
    if let Some(m) = m {
        let c = crate::recipes::caches(&*host);
        let stored = energy(&e);
        let max = if m.kind.powered() && crate::power::has_power(m) { max_energy(&c, &e, m) } else { 0 };
        let p = match m.kind {
            Kind::Stirling => f32::from(u8::from(gi(&e.nbt, "burnTime", 0) > 0)),
            Kind::Combustion | Kind::Zombie => f32::from(u8::from(gi(&e.nbt, "active", 0) != 0)),
            Kind::Enchanter | Kind::Tank => 1.0,
            _ => task(&e).map_or(0.0, |t| t.progress()),
        };
        // mkProgressLine: out of power, or active / idle when there is no progress.
        if p > 0.0 {
            if max > 0 && stored == 0 {
                push(::jade::tr("enderio.top.progress.outofpower", "§4Out of Power", &[]));
            }
        } else if is_active(&e, m) {
            push(::jade::tr("enderio.top.machine.active", "active", &[]));
        } else {
            push(::jade::tr("enderio.top.machine.idle", "idle", &[]));
        }
        // mkEnergyLine: without energy, "No Power" in place of the bar.
        if max > 0 && stored == 0 {
            push(::jade::tr("enderio.top.machine.outofpower", "§4No Power", &[]));
        }
        extra_lines(&*host, req, &e, m, &c, &mut push);
        if m.kind == Kind::Soul {
            // The binder's stored XP (xpCont), as its screen shows it.
            let xp = gc(&e.nbt, "xpCont").map_or(0, |c| gl(c, "xp"));
            if xp > 0 {
                push(format!("{xp} XP"));
            }
        }
        if m.level > 0 && m.kind != Kind::Enchanter && ::jade::plugin_on(&*host, "plugin_enderio.redstone") {
            let mode = gi(&e.nbt, "redstoneControlMode", 0).clamp(0, 3);
            let key = ["ignore", "on", "off", "never"][mode as usize];
            let english = ["Always active", "Active with signal", "Active without signal", "Never active"][mode as usize];
            push(::jade::tr(&format!("enderio.gui.tooltip.redstoneControlMode.{key}"), english, &[]));
            let on = gi(&e.nbt, "redstoneCheckPassed", 1) != 0;
            let state = if on { ::jade::tr("enderio.top.redstone.true", "On", &[]) } else { ::jade::tr("enderio.top.redstone.false", "Off", &[]) };
            push(format!("§eCurrently: §f{state}"));
        }
    } else {
        // mkEnergyLine with I/O: the network's average change and limits.
        let Some((avg, max_in, max_out)) = with_net(&req.dimension, req.pos, |n| {
            ((n.avg_in.average() - n.avg_out.average()).round() as i64, n.max_input(), n.max_output())
        }) else {
            return;
        };
        let sign = if avg == 0 { "§f" } else if avg > 0 { "§a+" } else { "§c" };
        push(format!("§eI/O: §f{sign}{} µI/t", commas(avg)));
        push(format!("§eMax Input: §f{} µI/t", commas(i64::from(max_in))));
        push(format!("§eMax Output: §f{} µI/t", commas(i64::from(max_out))));
    }
    if ::jade::plugin_on(&*host, "plugin_enderio.side_config")
        && let Some(f) = hit_face(req)
    {
        let mode = face_modes(&e.nbt)[f] as usize;
        let colored = ["§7None", "§bPull", "§6Push", "§6Push §f/ §bPull", "§cDisabled"][mode];
        let key = ["none", "pull", "push", "pullPush", "disabled"][mode];
        let side = ::jade::tr(&format!("enderio.top.machine.side.{}", FACE_NAMES[f]), FACE_NAMES[f], &[]);
        push(format!("§eSide: §f{side}"));
        push(format!("§eMode: §f{}", ::jade::tr(&format!("enderio.gui.machine.ioMode.{key}.colored"), colored, &[])));
    }
}

/// mkPaint: "Painted with:" and the paint block, for a painted block (a block detector too).
#[cfg(feature = "jade")]
fn paint_lines(host: &mut dyn ServerHost, req: &::jade::Request, out: &mut Vec<::jade::Line>) {
    let Some(level) = host.level(&req.dimension) else { return };
    let Some(nbt) = host.block_entity(level, req.pos).and_then(|e| e.data(&*host)) else { return };
    let Some(paint) = gs(&nbt, "paintSource").filter(|p| !p.is_empty()) else { return };
    out.push(::jade::Line::text(::jade::tr("enderio.top.paint.header", "§ePainted with:", &[])));
    out.push(::jade::Line::new().with(::jade::El::Icon(paint.clone())).with(::jade::El::Text(::jade::item_name(&paint))));
}

/// What TOPCompatibility adds for the machines beyond the progress, energy, redstone and side lines: the XP, the
/// range, the mobs, the item count and the channels.
#[cfg(feature = "jade")]
fn extra_lines(host: &dyn Host, req: &::jade::Request, e: &Fields, m: &Mach, c: &crate::recipes::Caches, push: &mut dyn FnMut(String)) {
    // mkXPLine: the experience obelisk's container (the soul binder's is above).
    if m.kind == Kind::XpObelisk && ::jade::plugin_on(host, "plugin_enderio.xp") {
        let level = crate::obelisk::level_for_xp(crate::obelisk::xp_of(&e.nbt));
        push(format!("§eXP: §f{level}{}", ::jade::tr("enderio.top.suffix.levels", " Levels", &[])));
    }
    // mkRangeLine (IRanged): the box's sizes, for the obelisks and the vacuums.
    let bounds = match m.kind {
        Kind::Obelisk => Some(crate::obelisk::bounds(req.pos, f64::from(crate::obelisk::range(c, e, m)))),
        Kind::Vacuum | Kind::XpVacuum => Some(crate::vacuum::bounds(req.pos, crate::vacuum::range_of(e, m))),
        _ => None,
    };
    if let Some(b) = bounds
        && ::jade::plugin_on(host, "plugin_enderio.range")
    {
        let size: Vec<String> = (0..3).map(|i| ((b[i + 3] - b[i]).round() as i64).to_string()).collect();
        let sizes = ::jade::tr("enderio.top.range", "%sx%sx%s", &[size[0].as_str(), size[1].as_str(), size[2].as_str()]);
        push(format!("{}{sizes}", ::jade::tr("enderio.top.range.header.pre", "§eRange: §f", &[])));
    }
    // mkMobsBox (EntityAction.Implementer): what the spawner holds, what an obelisk's filter names.
    if ::jade::plugin_on(host, "plugin_enderio.mobs") {
        let (action, mobs): (Option<&str>, Vec<String>) = match m.kind {
            Kind::Spawner => (Some("block_powered_spawner"), crate::mobs::mob_of(e).into_iter().collect()),
            Kind::Obelisk => {
                let action = match m.id {
                    "enderio:attractor_obelisk" => Some("block_attractor_obelisk"),
                    "enderio:aversion_obelisk" => Some("block_aversion_obelisk"),
                    "enderio:relocator_obelisk" => Some("block_relocator_obelisk"),
                    _ => None,
                };
                let mobs = e.items.iter().flatten().filter_map(crate::machines2::soul_of).collect();
                (action, mobs)
            }
            _ => (None, Vec::new()),
        };
        if let Some(action) = action {
            let verb = ::jade::tr(&format!("enderio.entity_action.{action}.action"), action, &[]);
            push(format!("{}{verb}{}", ::jade::tr("enderio.top.action.header.pre", "§e", &[]), ::jade::tr("enderio.top.action.header.post", ":", &[])));
            if mobs.is_empty() {
                push(::jade::tr("enderio.top.action.none", "§4nothing", &[]));
            }
            for mob in mobs {
                let (ns, path) = mob.split_once(':').unwrap_or(("minecraft", &mob));
                push(::jade::tr(&format!("entity.{ns}.{path}"), path, &[]));
            }
        }
    }
    // mkItemFillLevelLine (IHasFillLevel): the vacuum chest's slots.
    if m.kind == Kind::Vacuum && ::jade::plugin_on(host, "plugin_enderio.item_count") {
        let (mut cur, mut max) = (0i64, 0i64);
        for slot in e.items.iter().take(27) {
            match slot {
                Some(st) => {
                    cur += i64::from(st.count());
                    max += i64::from(max_stack(host, st).min(64));
                }
                None => max += 64,
            }
        }
        push(format!("{} / {}{}", commas(cur), commas(max), ::jade::tr("enderio.top.suffix.items", " Items", &[])));
    }
    // mkChannelLine (IChanneledMachine): what the transceiver sends and receives, by kind.
    if m.kind == Kind::Transceiver && ::jade::plugin_on(host, "plugin_enderio.channels") {
        let send = crate::transceiver::read_list(&e.nbt, "sendChannels");
        let recv = crate::transceiver::read_list(&e.nbt, "recieveChannels");
        let none = ::jade::tr("enderio.top.channel.none", "§7None", &[]);
        for (ty, label) in [(crate::transceiver::POWER, "Power"), (crate::transceiver::ITEM, "Items"), (crate::transceiver::FLUID, "Fluids")] {
            let names = |v: &[crate::transceiver::Channel]| -> Vec<String> { v.iter().filter(|c| c.ty == ty).map(|c| c.name.clone()).collect() };
            let (s, r) = (names(&send), names(&recv));
            if s.is_empty() && r.is_empty() {
                continue;
            }
            push(format!("§e{label}"));
            for (key, pre, list) in [("enderio.top.channel.send", "§eSend: §f", &s), ("enderio.top.channel.recv", "§eRecv: §f", &r)] {
                let pre_text = ::jade::tr(&format!("{key}.pre"), pre, &[]);
                if list.is_empty() {
                    push(format!("{pre_text}{none}"));
                }
                for name in list {
                    push(format!("{pre_text}{name}"));
                }
            }
        }
    }
}

/// A conduit bundle. Java's probe takes the bundle's pick block, the conduit under the crosshair
/// (BlockConduitBundle.getPickBlock over doRayTraceAll): that conduit names the box and gives its icon, with what it
/// holds. When the look meets no conduit (a connector, the core, a facade), every conduit is listed under the first
/// one's icon.
#[cfg(feature = "jade")]
fn bundle_lines(host: &mut dyn ServerHost, req: &::jade::Request, out: &mut Vec<::jade::Line>) {
    use crate::conduits::model::{Base, Mode, load, ray_all};
    let Some(level) = host.level(&req.dimension) else { return };
    let Some(nbt) = host.block_entity(level, req.pos).and_then(|e| e.data(&*host)) else { return };
    let bundle = load(&nbt);
    let look = host.player(req.player).and_then(|p| {
        let e = p.entity();
        Some((e.eye_position(&*host)?, e.view_vector(&*host)?))
    });
    let picked = look.and_then(|(eye, dir)| {
        let hits = ray_all(eye, dir, 64.0, req.pos, &bundle, Mode::All);
        let base = hits.first()?.comp.base?;
        bundle.iter().position(|c| c.def.base == base)
    });
    let h: &dyn Host = &*host;
    let contents = |c: &crate::conduits::model::Conduit| -> Option<String> {
        match c.def.base {
            // The ME conduit's channels in use (getChannelsInUse) against 8 or 32, as AE2 shows a smart cable's.
            Base::Me => crate::conduits::me::channels_line(h, req.pos, c).map(|n| ::jade::tr("enderio.jade.me_channels", "%s channels", &[&n])),
            Base::Energy => Some(format!("{} µI", commas(i64::from(c.energy())))),
            Base::Fluid => {
                let (fluid, amount, _) = crate::conduits::fluids::view(&req.dimension, req.pos, c);
                let f = fluid.filter(|_| amount > 0)?;
                let (ns, path) = f.split_once(':').unwrap_or(("minecraft", f.as_str()));
                Some(format!("{} {} mB", ::jade::tr(&format!("block.{ns}.{path}"), path, &[]), commas(i64::from(amount))))
            }
            _ => None,
        }
    };
    if let Some(i) = picked {
        let c = &bundle[i];
        out.push(::jade::Line::new().with(::jade::El::Icon(c.def.item.to_owned())).with(::jade::El::Title(::jade::item_name(c.def.item))));
        if let Some(t) = contents(c) {
            out.push(::jade::Line::text(t));
        }
        return;
    }
    if let Some(first) = bundle.first() {
        out.push(::jade::Line::new().with(::jade::El::Icon(first.def.item.to_owned())));
    }
    for c in &bundle {
        let mut line = ::jade::Line::new().with(::jade::Line::small(c.def.item)).with(::jade::El::Text(::jade::item_name(c.def.item)));
        if let Some(t) = contents(c) {
            line = line.with(::jade::El::Text(format!(" {t}")));
        }
        out.push(line);
    }
}
