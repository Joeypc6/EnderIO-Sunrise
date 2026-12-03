//! The global `Hooks` the conduits need, as plain functions lib.rs forwards to (same signatures minus `&self`).

use super::model::*;
use super::{Sv, bundle, draw, facades, filters, screen, ui};
use crate::util::*;
use mod_api::*;

/// The bundles' menu (three slots mirroring the open face's filters and upgrade, closed to hoppers), and the conduit
/// tool's serverbound payload (`bundle::CHANNEL`).
pub(crate) fn declare(r: &mut dyn Registrar) {
    for id in [BUNDLE, BUNDLE_HARDENED] {
        let k = r.block_key(id);
        r.block_container(
            &k,
            ModContainer { slots: 3, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), insert_rules: Vec::new(), menu: Some(BUNDLE.to_owned()) },
        );
    }
    r.payload_handlers().registrar("1").play_to_server(PayloadId(bundle::CHANNEL.into()), std::sync::Arc::new(ToolPayload));
}

/// The sender is the connection's player, never one named in the bytes.
struct ToolPayload;
impl IPayloadHandler for ToolPayload {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(player) = cx.player() else { return Ok(()) };
        let uuid = player.uuid();
        if let Ok(host) = cx.server_host() {
            bundle::net_from_client(host, uuid, &payload.0);
        }
        Ok(())
    }
}

/// Each network's tickEnd, the bundles to take away, the settings screens to open again.
pub(crate) fn level_tick_post(host: HostSide, event: &mut LevelTickPostEvent) {
    let HostSide::Server(host) = host else { return };
    let Some(mut sv) = Sv::of(host, event.level) else { return };
    bundle::level_tick(&mut sv);
}

/// A player's break of a bundle takes one conduit (the block stays while any is left).
pub(crate) fn break_block(host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
    bundle::break_block(host, event.pos)
}

/// The client's queued menu buttons, the wrench overlay's countdown.
pub(crate) fn client_tick_post(host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
    ui::flush(host);
    draw::hud_tick();
}

/// Sneak + wheel with the Yeta wrench or the probe in hand changes its mode (on the server).
pub(crate) fn mouse_scrolling(host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
    let steps = event.scroll[1];
    if steps == 0.0 {
        return Flow::Continue;
    }
    let shift = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    // PersonalConfig.yetaUseSneakMouseWheel (the client's own option).
    if !shift || !crate::config::bool(crate::config::k::PERSONAL_YETA_USE_SNEAK_MOUSE_WHEEL) {
        return Flow::Continue;
    }
    if !tool_mode(host, steps <= 0.0) {
        return Flow::Continue;
    }
    event.cancelled = true;
    Flow::Cancel
}

/// Asks the server to change the held wrench's display mode (`forward`: the next one) or the probe's mode; false when
/// the hand holds neither. The server checks the slot and the item (`bundle::net_from_client`).
pub(crate) fn tool_mode(host: &mut dyn ClientHost, forward: bool) -> bool {
    let Some(held) = draw::held(&*host) else { return false };
    if sid(&held) != WRENCH && sid(&held) != PROBE {
        return false;
    }
    let Some(slot) = host.local_player().and_then(|p| p.selected_slot(&*host)) else { return false };
    // The payload's first byte: 0 for the next mode, 1 for the previous.
    let dir: u8 = u8::from(!forward);
    let _ = host.send_payload_to_server(&PayloadId(bundle::CHANNEL.into()), PayloadBytes(vec![dir, slot as u8]));
    true
}

/// The wheel over an open filter screen's ghost slot.
pub(crate) fn screen_mouse_scrolled_pre(host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
    if screen::scrolled(event.scroll[1]) || super::filters::hand_scrolled(host, event.scroll[1]) {
        event.cancelled = true;
        return Flow::Cancel;
    }
    Flow::Continue
}

pub(crate) fn screen_closing(_host: &dyn ClientHost, _event: &mut ScreenClosingEvent<'_>) {
    screen::closed();
}

/// The client notes the bundle it clicked (its screen's layout is that bundle's).
pub(crate) fn right_click_block(host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
    if let HostSide::Client(host) = host {
        let pos = event.click.pos;
        if host.level(host.dimension()).and_then(|l| l.block(&*host, pos)).is_some_and(|b| is_bundle_id(b.id(&*host).unwrap_or_default())) {
            screen::client_clicked(pos);
        }
    }
    Flow::Continue
}

/// BlockConduitBundle.getSelectedBoundingBox: the default outline (every published box) gives way to the one Java
/// draws, the component the look meets (`block_highlight`, then `submit_custom_geometry`).
pub(crate) fn block_highlight(host: &dyn ClientHost, event: &mut BlockHighlightEvent) -> Flow {
    let id = host.block_state_string(event.state).unwrap_or_default();
    if is_bundle_id(id.split('[').next().unwrap_or("")) { Flow::Cancel } else { Flow::Continue }
}

/// The selected component's outline, drawn as vanilla's block outline is (black, 40% alpha, depth tested).
pub(crate) fn draw_selection(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else { return };
    let pos = [pos.x, pos.y, pos.z];
    let Some(level) = host.level(host.dimension()) else { return };
    if !level.block(host, pos).is_some_and(|b| is_bundle_id(b.id(host).unwrap_or_default())) {
        return;
    }
    let Some(nbt) = host.block_entity(level, pos).and_then(|e| e.data(host)) else { return };
    let Some(player) = host.local_player() else { return };
    let e = player.entity();
    let (Some(eye), Some(look)) = (e.eye_position(host), e.view_vector(host)) else { return };
    let held = super::draw::held(host);
    let mode = display_mode(held.as_ref());
    // YetaUtil.isSolidFacadeRendered: a facade drawn solid (not hidden by the held tool, not transparent).
    let facade_drawn = super::facades::bundle_facade(&nbt).is_some_and(|(t, _)| !super::facades::hides_facades(held.as_ref()) && !super::facades::is_transparent(t));
    let b = selected_box(eye, look, pos, &load(&nbt), mode, facade_drawn);
    let o = pos.map(f64::from);
    let (x, y, z, x1, y1, z1) = (o[0] + b[0] - 0.002, o[1] + b[1] - 0.002, o[2] + b[2] - 0.002, o[0] + b[3] + 0.002, o[1] + b[4] + 0.002, o[2] + b[5] + 0.002);
    let c = [[x, y, z], [x1, y, z], [x1, y, z1], [x, y, z1], [x, y1, z], [x1, y1, z], [x1, y1, z1], [x, y1, z1]];
    let lines: Vec<WorldLine> = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)]
        .iter()
        .map(|&(i, j)| WorldLine::new(c[i], c[j], 0x6600_0000, 2.0, WorldDepth::Tested))
        .collect();
    let _ = draw.lines(&lines);
}

/// The Yeta wrench's display-mode overlay.
pub(crate) fn render_gui_post(host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
    // The hook also runs under F1; Java's overlay draws only with the HUD shown.
    if host.hud_mode() == mod_api::HudMode::AllVisible {
        draw::hud(host, &mut *event.draw);
    }
}

/// The ore dictionary's tag cache follows the tags.
pub(crate) fn tags_updated(_context: &dyn ReloadContext, _event: &mut TagsUpdatedEvent) {
    filters::forget_ores();
}

/// A hardened facade digs 10 x slower.
pub(crate) fn player_break_speed(host: HostSide, event: &mut PlayerBreakSpeedEvent) -> Flow {
    if let HostSide::Server(host) = host {
        if let Some(sv) = Sv::here(host) {
            facades::break_speed(&sv, event.pos, &mut event.new_speed);
        }
    }
    Flow::Continue
}
