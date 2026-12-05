//! TravelController, PacketTravelEvent and TeleportUtil.
//!
//! The client (as Java's): the travel blocks it has loaded report themselves each client tick; standing on a travel
//! anchor or holding a Staff of Traveling shows them as markers (TravelEntitySpecialRenderer: a ghost of the block,
//! the item shown, the label) and the one the look is on (within 0.087 rad, the nearest) is selected; a jump or sneak
//! on an anchor, or the staff's use, asks the server to travel there. With nothing selected, a jump or sneak on an
//! anchor picks the next anchor straight above or below (updateVerticalTarget).
//!
//! The server checks the request against the world (PacketTravelEvent did none of this): the player stands on a
//! travel source or holds the staff, the target is a visible travel block the player may see and use (a protected one
//! asks for its code), it is in range of the player's eye, the two blocks above it are clear, the staff has the energy,
//! and the inhibitor lets it; then it moves the player and takes the staff's energy. A blink is worked out on the
//! server from the player's eye and look.

use super::target;
use super::*;
use crate::util::*;

// ---- What a travel block is to the client

#[derive(Clone)]
pub(crate) struct Seen {
    pub label: String,
    pub item: Option<ItemStack>,
    /// isVisible && canSeeBlock for this client's player.
    pub shown: bool,
    /// isTravelSource: a block to depart from.
    pub source: bool,
    pub access: bool,
    pub tick: u64,
}

#[derive(Clone)]
pub(crate) struct Marker {
    pub pos: Pos,
    pub label: String,
    pub selected: bool,
}

#[derive(Default)]
struct Client {
    tick: u64,
    seen: HashMap<Pos, Seen>,
    dimension: String,
    on: Option<Pos>,
    selected: Option<Pos>,
    show: bool,
    markers: Vec<Marker>,
    was_jumping: bool,
    was_sneaking: bool,
    outbox: Vec<Vec<u8>>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn cl<T>(f: impl FnOnce(&mut Client) -> T) -> T {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

pub(crate) fn queue_send(bytes: Vec<u8>) {
    cl(|c| c.outbox.push(bytes));
}

/// A travel block's client tick: what it shows this client's player.
pub(crate) fn client_seen(host: &dyn ClientHost, pos: Pos, state: BlockState, n: &Compound) {
    let state = host.block_state_string(state).unwrap_or_default();
    let block = state.split('[').next().unwrap_or("");
    let (source, visible, see) = match block {
        ANCHOR => (true, access::visible(n), true),
        // TileTelePad: a travel source and visible only as a formed telepad's master; canSeeBlock the same.
        TELEPAD => {
            let master = prop(&state, "part").as_deref() == Some("master");
            (master && telepad_is_anchor(), master && telepad_is_anchor() && access::visible(n), master)
        }
        _ => return,
    };
    let me = host.local_player().map(|p| p.uuid()).unwrap_or(0);
    let shown = visible && see && access::can_see(n, me);
    let access = access::can_access(n, me);
    let item = access::item_label(host, n);
    let label = access::label(n);
    cl(|c| {
        let tick = c.tick;
        c.seen.insert(pos, Seen { label, item, shown, source, access, tick });
    });
}

fn staff_in(host: &dyn ClientHost, p: PlayerRef, hand: Hand) -> bool {
    LivingRef::new(p.entity()).with_hand_item(host, hand, |s| s.project()).flatten().is_some_and(|s| is_travel_item(host, p, hand, &s))
}

/// isTravelItemActiveForPlayer: the staff, or a Dark Steel sword or pickaxe with the travel upgrade in the main hand
/// while sneaking (IItemOfTravel.isActive).
pub(crate) fn is_travel_item(host: &dyn Host, p: PlayerRef, hand: Hand, s: &ItemStack) -> bool {
    sid(s) == STAFF || (hand == Hand::Main && crate::darksteel::travel_active(host, p, s))
}

fn eye_and_look(host: &dyn Host, e: EntityRef) -> Option<([f64; 3], [f64; 3])> {
    let eye = e.eye_position(host)?;
    let look = e.view_vector(host).or_else(|| e.rotation(host).map(|r| target::look_vector(r[0], r[1])))?;
    Some((eye, look))
}

fn centre_of(p: Pos) -> [f64; 3] {
    [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5]
}

fn dist2(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// The block under the player's feet (getActiveTravelBlock): x, floor(minY) - 1, z.
fn under(host: &dyn Host, e: EntityRef) -> Option<Pos> {
    let p = e.position(host)?;
    let min_y = e.bounding_box(host).map_or(p[1], |b| b[0][1]);
    Some([p[0].floor() as i32, min_y.floor() as i32 - 1, p[2].floor() as i32])
}

/// The client tick's end (onClientTick): what the player stands on, whether the markers show, the selection.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    let outbox = cl(|c| std::mem::take(&mut c.outbox));
    for b in outbox {
        send(host, b);
    }
    let Some(p) = host.local_player() else {
        cl(|c| *c = Client::default());
        return;
    };
    let e = p.entity();
    let dim = e.level(&*host).map(|l| dim_of(l)).unwrap_or_default();
    let spectator = p.is_spectator(&*host).unwrap_or(false);
    let staff_main = staff_in(&*host, p, Hand::Main);
    let staff_any = staff_main || staff_in(&*host, p, Hand::Off);
    let staff_rendering = staff_main || (enable_offhand_travel() && staff_any);
    let under = under(&*host, e);
    let eye_look = eye_and_look(&*host, e);
    cl(|c| {
        if c.dimension != dim {
            c.seen.clear();
            c.dimension = dim;
        }
        c.tick += 1;
        let now = c.tick;
        c.seen.retain(|_, s| s.tick + 2 >= now);
        c.markers.clear();
        if spectator {
            c.show = false;
            c.selected = None;
            c.on = None;
            return;
        }
        c.on = under.filter(|u| c.seen.get(u).is_some_and(|s| s.source));
        c.show = c.on.is_some() || staff_any;
        c.selected = None;
        let Some((eye, look)) = eye_look else { return };
        if !c.show {
            return;
        }
        // TravelEntitySpecialRenderer.shouldRender / renderTileEntity: visible, not the block stood on (more than two
        // away from it), within the staff's or the anchor's range of the eye.
        let max = f64::from(if staff_rendering { range_staff() } else { range_blocks() });
        let mut best = f64::MAX;
        for (pos, s) in c.seen.iter() {
            if !s.shown {
                continue;
            }
            if let Some(on) = c.on {
                let d = ((0..3).map(|i| f64::from(on[i] - pos[i]).powi(2)).sum::<f64>()).sqrt();
                if d <= 2.0 {
                    continue;
                }
            }
            let loc = centre_of(*pos);
            if dist2(eye, loc) > max * max {
                continue;
            }
            c.markers.push(Marker { pos: *pos, label: s.label.clone(), selected: false });
            // updateSelectedTarget.
            let (d, a) = target::distance_and_angle(eye, look, loc);
            if Some(*pos) != c.on && d < best && a < target::HIT_ANGLE {
                best = d;
                c.selected = Some(*pos);
            }
        }
        let sel = c.selected;
        for m in c.markers.iter_mut() {
            m.selected = Some(m.pos) == sel;
        }
    });
}

fn travel_bytes(source: Source, hand: Hand, pos: Pos) -> Vec<u8> {
    let mut b = vec![P_TRAVEL, if source == Source::Staff { 1 } else { 0 }, if hand == Hand::Off { 1 } else { 0 }];
    for v in pos {
        put_i32(&mut b, v);
    }
    b
}

/// The movement keys (onClientTick's input part): a jump or sneak pressed on an anchor travels to the selection, or
/// with none, to the next anchor above or below.
pub(crate) fn input(host: &dyn ClientHost, event: &mut MovementInputUpdateEvent<'_>) {
    let keys = event.input.key_presses;
    let (jump, sneak) = (keys.jump, keys.sneak);
    let mut sent = false;
    let vertical = |dir: i32, on: Pos, seen: &HashMap<Pos, Seen>| -> Option<Pos> {
        let level = host.local_player()?.entity().level(host)?;
        (1..=range_blocks()).map(|i| [on[0], on[1] + dir * i, on[2]]).find(|p| {
            seen.get(p).is_some_and(|s| s.access) && clear(host, level, [p[0], p[1] + 1, p[2]]) && clear(host, level, [p[0], p[1] + 2, p[2]])
        })
    };
    cl(|c| {
        let jump_edge = jump && !c.was_jumping;
        let sneak_edge = sneak && !c.was_sneaking;
        c.was_jumping = jump;
        c.was_sneaking = sneak;
        let Some(on) = c.on else { return };
        let target = if let Some(sel) = c.selected {
            ((jump_edge && activate_jump()) || (sneak_edge && activate_sneak())).then_some(sel)
        } else if jump_edge {
            vertical(1, on, &c.seen)
        } else if sneak_edge {
            vertical(-1, on, &c.seen)
        } else {
            None
        };
        if let Some(t) = target {
            c.outbox.push(travel_bytes(Source::Block, Hand::Main, t));
            sent = true;
        }
    });
    if sent {
        event.input.key_presses.jump = false;
    }
}

/// The staff's use on the client (activateTravelAccessable): the selected target, asked of the server.
pub(crate) fn staff_use_client(hand: Hand) -> bool {
    if hand == Hand::Off && !enable_offhand_travel() {
        return false;
    }
    cl(|c| {
        let Some(sel) = c.selected else { return false };
        c.outbox.push(travel_bytes(Source::Staff, hand, sel));
        true
    })
}

// ---- Drawing the markers

fn quad_box(c: [f64; 3], h: f64, argb: u32) -> Vec<WorldQuad> {
    let (x0, y0, z0, x1, y1, z1) = (c[0] - h, c[1] - h, c[2] - h, c[0] + h, c[1] + h, c[2] + h);
    let faces = [
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ];
    faces.into_iter().map(|f| WorldQuad::new(f, argb, WorldDepth::ThroughWalls)).collect()
}

/// TravelEntitySpecialRenderer: each target's block, scaled by getScaleForCandidate and tinted (blockBlend 0.6 grey
/// at 0.4, selectedBlockBlend orange at 0.35), seen through walls, and its label above it (orange when selected).
/// The block's own model can't be drawn blended in the world's geometry, so its ghost is a tinted cube.
pub(crate) fn draw(host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    // A dialer's search box, while its screen's Show Range is on (RangeParticle, RANGE_COLOR).
    let level = host.local_player().and_then(|p| p.entity().level(host));
    for d in screens::ranges() {
        let Some(level) = level else { break };
        if block_at(host, level, d) != DIALER {
            continue;
        }
        let facing = state_prop(host, level, d, "facing").unwrap_or_else(|| "north".to_owned());
        let (a, b) = target::dialer_bounds(d, &facing);
        let c = [f64::from(a[0] + b[0] + 1) / 2.0, f64::from(a[1] + b[1] + 1) / 2.0, f64::from(a[2] + b[2] + 1) / 2.0];
        let half = f64::from(b[0] - a[0] + 1) / 2.0;
        let _ = event.draw.quads(&quad_box(c, half, 0x6622_7581));
    }
    let markers = cl(|c| if c.show { c.markers.clone() } else { Vec::new() });
    if markers.is_empty() {
        return;
    }
    let Some(p) = host.local_player() else { return };
    let Some((eye, look)) = eye_and_look(host, p.entity()) else { return };
    let fov = f64::from(event.view.camera.fov_degrees);
    let mut quads = Vec::new();
    for m in &markers {
        let c = centre_of(m.pos);
        let (d, a) = target::distance_and_angle(eye, look, c);
        let sf = target::marker_scale(d, a, fov);
        let argb = if m.selected { 0x59E6_541A } else { 0x6699_9999 };
        quads.extend(quad_box(c, 0.5 * sf, argb));
        if !m.label.trim().is_empty() {
            let text = if m.selected { legacy_text(&format!("\u{a7}6{}", m.label)) } else { Text::literal(&m.label) };
            let at = [c[0], c[1] + 1.2 * sf - 0.5, c[2]];
            let _ = event.draw.name_tag(at, &text, NameTagOptions::new(true, true, 0xF0));
        }
    }
    let _ = event.draw.quads(&quads);
}

/// renderItemLabel: the item shown, facing the camera above the marker's centre, when the block is a marker.
pub(crate) fn submit_item(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let pos = event.pos;
    let Some((item, sel)) = cl(|c| {
        if !c.show {
            return None;
        }
        let m = c.markers.iter().find(|m| m.pos == pos)?;
        Some((c.seen.get(&pos)?.item.clone()?, m.selected))
    }) else {
        return;
    };
    let _ = sel;
    let Some(p) = host.local_player() else { return };
    let Some((eye, look)) = eye_and_look(host, p.entity()) else { return };
    let view = event.draw.view();
    let (yaw, pitch, fov) = (view.camera.yaw, view.camera.pitch, f64::from(view.camera.fov_degrees));
    let (d, a) = target::distance_and_angle(eye, look, centre_of(pos));
    let sf = target::marker_scale(d, a, fov) as f32;
    let draw = &mut *event.draw;
    draw.push();
    draw.translate([0.5, 0.75, 0.5]);
    draw.rotate_about([0.0, 1.0, 0.0], -yaw, [0.0; 3]);
    draw.rotate_about([1.0, 0.0, 0.0], pitch, [0.0; 3]);
    draw.scale([sf, sf, sf]);
    draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
    draw.unlit(true);
    let _ = draw.item(&item, ItemDisplayContext::Gui, None, 0);
    draw.unlit(false);
    draw.pop();
}

// ---- The server's side

/// canTeleportTo's block test (isClear without the opacity): air, or a block whose box averages under 0.7 a side.
pub(crate) fn clear(host: &dyn Host, level: LevelRef, pos: Pos) -> bool {
    let Some(state) = level.block_state(host, pos) else { return false };
    let block = host.block_state_string(state).unwrap_or_default();
    let block = block.split('[').next().unwrap_or("");
    if matches!(block, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air") {
        return true;
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let _ = level.visit_block_collision(host, pos, &mut |b| {
        for i in 0..3 {
            lo[i] = lo[i].min(b[i]);
            hi[i] = hi[i].max(b[i + 3]);
        }
        std::ops::ControlFlow::Continue(())
    });
    if lo[0] > hi[0] {
        return true;
    }
    ((hi[0] - lo[0]) + (hi[1] - lo[1]) + (hi[2] - lo[2])) / 3.0 < 0.7
}

/// isValidTarget: the two blocks a player would stand in are clear (above a travel block; at a blink's spot).
fn valid_target(host: &dyn Host, level: LevelRef, pos: Pos, source: Source, eye: [f64; 3]) -> bool {
    let base = if source == Source::Blink { pos } else { [pos[0], pos[1] + 1, pos[2]] };
    let up = [base[0], base[1] + 1, base[2]];
    let reachable = |p: Pos| p[1] >= 1 && (source != Source::Blink || blink_through_solid() || can_blink_to(host, level, p, eye, centre_of(p)));
    level.in_world_bounds(host, base).unwrap_or(true) && reachable(base) && reachable(up) && clear(host, level, base) && clear(host, level, up)
}

/// TravelController.canBlinkTo (with `enableBlinkThroughSolidBlocks` off): the ray from the eye to the spot passes only
/// clear blocks, stepping a block at a time past each. A block that doesn't count as clear (isClear's light opacity is not
/// asked here) stops it; with `enableBlinkThroughNonSolidBlocks` off any block does.
fn can_blink_to(host: &dyn Host, level: LevelRef, bc: Pos, mut start: [f64; 3], target: [f64; 3]) -> bool {
    let fluids = if blink_through_non_solid() { ClipFluid::None } else { ClipFluid::Any };
    // Java recurses once per block step; the range is at most 512 blocks.
    for _ in 0..600 {
        let Some(hit) = level.clip(host, start, target, ClipBlock::Collider, fluids, CollisionContext::Empty).ok().and_then(|o| match o { ClipOutcome::Hit(h) if !h.miss => Some(h), _ => None }) else { return true };
        if !blink_through_non_solid() || !clear(host, level, hit.block) {
            return false;
        }
        if hit.block == bc {
            return true;
        }
        let d = [target[0] - start[0], target[1] - start[1], target[2] - start[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len < 1e-9 {
            return true;
        }
        start = [start[0] + d[0] / len, start[1] + d[1] / len, start[2] + d[2] / len];
    }
    false
}

/// What the travel block at `pos` is to `player`: (its data, visible to them as a target, a source).
fn travel_block(host: &dyn Host, level: LevelRef, pos: Pos, player: u128) -> Option<(Compound, bool, bool)> {
    let block = block_at(host, level, pos);
    let (_, n) = data_of(host, level, pos)?;
    let (visible, source) = match block.as_str() {
        ANCHOR => (access::visible(&n), true),
        TELEPAD => {
            let master = telepad::part(host, level, pos).as_deref() == Some("master") && telepad::whole(host, level, pos);
            (master && telepad_is_anchor() && access::visible(&n), master && telepad_is_anchor())
        }
        _ => return None,
    };
    let shown = visible && access::can_see(&n, player);
    Some((n, shown, source))
}

/// The energy a staff holds and the staff, in `hand`.
fn staff(host: &dyn Host, player: PlayerRef, hand: Hand) -> Option<ItemStack> {
    hand_stack(host, player, hand).filter(|s| is_travel_item(host, player, hand, s))
}

/// P_TRAVEL: a travel to the block at `pos` from an anchor (source 0) or with the staff in a hand (source 1).
pub(crate) fn from_client(host: &mut dyn ServerHost, player: PlayerRef, r: &mut Rd<'_>) {
    let (Some(source), Some(hand), Some(pos)) = (r.u8(), r.u8(), r.pos()) else { return };
    let source = if source == 1 { Source::Staff } else { Source::Block };
    let hand = if hand == 1 { Hand::Off } else { Hand::Main };
    let Some(level) = player.entity().level(&*host) else { return };
    if player.is_spectator(&*host).unwrap_or(false) {
        return;
    }
    let uuid = player.uuid();
    let Some((n, shown, _)) = travel_block(&*host, level, pos, uuid) else { return };
    if !shown {
        return;
    }
    let mut item = None;
    match source {
        Source::Block => {
            // The player stands on a travel source (not the target itself).
            let Some(on) = under(&*host, player.entity()) else { return };
            if on == pos || !travel_block(&*host, level, on, uuid).is_some_and(|(_, _, s)| s) {
                return;
            }
        }
        _ => {
            if hand == Hand::Off && !enable_offhand_travel() {
                return;
            }
            let Some(s) = staff(&*host, player, hand) else { return };
            item = Some(s);
        }
    }
    // activateTravelAccessable / onInput: a protected block asks for its code first.
    if access::requires_password(&n, uuid) {
        access::open_auth(host, player, level, pos);
        return;
    }
    travel_to(host, player, level, source, hand, pos, item.as_ref(), false, Some(&n));
}

/// travelToLocation and the server's teleport (PacketTravelEvent.doServerTeleport): checks, moves, pays.
#[allow(clippy::too_many_arguments)]
fn travel_to(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, source: Source, hand: Hand, pos: Pos, item: Option<&ItemStack>, conserve: bool, data: Option<&Compound>) -> bool {
    if source != Source::Blink
        && let Some(n) = data
        && !access::can_access(n, player.uuid())
    {
        chat(host, player, "enderio.gui.travel_accessable.unauthorized", Vec::new());
        return false;
    }
    let Some(eye) = player.entity().eye_position(&*host) else { return false };
    let d2 = dist2(eye, centre_of(pos));
    // getRequiredPower: the staff's energy for the distance.
    let mut cost = 0;
    if let Some(s) = item {
        cost = target::staff_cost(d2.sqrt(), source.cost());
        if cost > items::staff_energy(s) {
            action_bar(host, player, "item.item_travel_staff.chat.notEnoughPower", Vec::new());
            return false;
        }
    }
    let r = f64::from(source.range());
    if d2 > r * r {
        if source != Source::Blink {
            action_bar(host, player, "enderio.gui.travel_accessable.outofrange", Vec::new());
        }
        return false;
    }
    if !valid_target(&*host, level, pos, source, eye) {
        if source != Source::Blink {
            action_bar(host, player, "enderio.gui.travel_accessable.invalidtarget", Vec::new());
        }
        return false;
    }
    if !teleport_entity(host, player.entity(), level, level.dimension_id(), pos, source, conserve) {
        return false;
    }
    if cost > 0
        && let Some(s) = item
    {
        let mut s = s.clone();
        let left = items::staff_energy(&s) - cost;
        items::set_staff_energy(&mut s, left);
        set_hand(host, player, hand, Some(s));
    }
    true
}

/// TeleportUtil.serverTeleport / doServerTeleport: the sound where the entity was and where it lands, the entity to
/// the block's top centre (+0.5, +1.1, +0.5), its fall forgotten; across dimensions through the level change. A blink
/// keeps the look as the motion. False when the inhibitor refuses it.
pub(crate) fn teleport_entity(host: &mut dyn ServerHost, entity: EntityRef, level: LevelRef, dim: &str, pos: Pos, source: Source, conserve: bool) -> bool {
    let from = entity.position(&*host).unwrap_or([0.0; 3]);
    let from_block = [from[0].floor() as i32, from[1].floor() as i32, from[2].floor() as i32];
    if travel_blocked(level, from_block) {
        return false;
    }
    let to_level = host.level(dim);
    if to_level.is_some_and(|l| travel_blocked(l, pos)) {
        return false;
    }
    let to = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 1.1, f64::from(pos[2]) + 0.5];
    let _ = level.play_sound(host, source.sound(), from, source.sound_source(), 1.0, 1.0, None);
    let moved = if dim == level.dimension_id() {
        entity.teleport_to(host, to, None)
    } else {
        entity.teleport_to_level(host, dim, to, None)
    };
    if !moved {
        return false;
    }
    let _ = entity.reset_fall_distance(host);
    if let Some(l) = to_level {
        let _ = l.play_sound(host, source.sound(), to, source.sound_source(), 1.0, 1.0, None);
    }
    if conserve
        && let Some((_, look)) = eye_and_look(&*host, entity)
        && entity.set_delta_movement(host, look).is_ok()
    {
        let _ = entity.sync_velocity(host);
    }
    true
}

/// Blocks a blink stops in front of (isBlackListedBlock): `blockBlacklist`'s, and the unbreakable ones unless
/// `enableBlinkThroughUnbreakableBlocks`.
fn unbreakable(id: &str) -> bool {
    crate::magnet::blacklisted(id, &config::list(config::k::BLINK_BLOCK_BLACKLIST))
        || (!blink_through_unbreakable()
            && matches!(
            id,
            "minecraft:bedrock"
                | "minecraft:barrier"
                | "minecraft:end_portal_frame"
                | "minecraft:end_portal"
                | "minecraft:end_gateway"
                | "minecraft:command_block"
                | "minecraft:chain_command_block"
                | "minecraft:repeating_command_block"
                | "minecraft:structure_block"
                | "minecraft:jigsaw"
                | "minecraft:reinforced_deepslate"
                | "minecraft:light"
                | "minecraft:test_block"
                | "minecraft:test_instance_block"
        ))
}

fn floor_pos(v: [f64; 3]) -> Pos {
    [v[0].floor() as i32, v[1].floor() as i32, v[2].floor() as i32]
}

/// ItemTravelStaff's sneak use (doBlink): a short hop along the look, stopping before what blocks the way.
pub(crate) fn blink(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand) -> bool {
    if !enable_blink() {
        return false;
    }
    if hand == Hand::Off && !enable_offhand_blink() {
        return false;
    }
    let Some(level) = player.entity().level(&*host) else { return false };
    let now = game_time(&*host, level);
    let last = st(|s| s.blinked.get(&player.uuid()).copied());
    if last.is_some_and(|l| now - l < blink_delay() && now >= l) {
        return false;
    }
    let Some(item) = staff(&*host, player, hand) else { return false };
    let Some((eye, look)) = eye_and_look(&*host, player.entity()) else { return false };
    let range = f64::from(range_blink());
    let end = [eye[0] + look[0] * range, eye[1] + look[1] * range, eye[2] + look[2] * range];
    // EntityPlayer.getYOffset: -0.35.
    let height = -0.35;
    let look_comp = -look[1] * height;
    let mut max = range + look_comp;
    let around = |host: &mut dyn ServerHost, sample: [f64; 3], conserve: bool| -> bool {
        let b = floor_pos(sample);
        [-1, 0, 1].iter().any(|dy| travel_to(host, player, level, Source::Blink, hand, [b[0], b[1] + dy, b[2]], Some(&item), conserve, None))
    };
    let fluids = if blink_through_non_solid() { ClipFluid::None } else { ClipFluid::Any };
    let hit = level.clip(&*host, eye, end, ClipBlock::Collider, fluids, CollisionContext::Empty).ok().and_then(|o| match o { ClipOutcome::Hit(h) if !h.miss => Some(h), _ => None });
    let done = match hit {
        None => {
            let mut i = max;
            let mut done = false;
            while i > 1.0 {
                let s = [eye[0] + look[0] * i, eye[1] + look[1] * i - height, eye[2] + look[2] * i];
                if around(host, s, true) {
                    done = true;
                    break;
                }
                i -= 1.0;
            }
            done
        }
        Some(h) => {
            // Util.raytraceAll: the blacklisted blocks along the way bring the end in.
            let steps = (range * 4.0) as i32;
            let mut last = None;
            for k in 0..=steps {
                let t = f64::from(k) / 4.0;
                let b = floor_pos([eye[0] + look[0] * t, eye[1] + look[1] * t, eye[2] + look[2] * t]);
                if last == Some(b) {
                    continue;
                }
                last = Some(b);
                if unbreakable(&block_at(&*host, level, b)) {
                    max = max.min((dist2(eye, centre_of(b))).sqrt() - 1.5 - look_comp);
                }
            }
            let bp = h.block;
            let target_bc = [f64::from(bp[0]), f64::from(bp[1]), f64::from(bp[2])];
            let to_hit = dist2(eye, centre_of(bp)).sqrt();
            let mut done = false;
            let mut sd = 1.5;
            let mut tele = to_hit + sd;
            while tele < max {
                let s = [target_bc[0] + look[0] * sd, target_bc[1] + look[1] * sd - height, target_bc[2] + look[2] * sd];
                if around(host, s, false) {
                    done = true;
                    break;
                }
                sd += 1.0;
                tele += 1.0;
            }
            if !done {
                sd = -0.5;
                tele = to_hit + sd;
                while tele > 1.0 {
                    let s = [target_bc[0] + look[0] * sd, target_bc[1] + look[1] * sd - height, target_bc[2] + look[2] * sd];
                    if around(host, s, false) {
                        done = true;
                        break;
                    }
                    sd -= 1.0;
                    tele -= 1.0;
                }
            }
            done
        }
    };
    if done {
        st(|s| s.blinked.insert(player.uuid(), now));
        let _ = LivingRef::new(player.entity()).swing(host, hand, true);
    }
    done
}
