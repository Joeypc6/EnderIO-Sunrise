//! The conduit probe used on a block that is no conduit bundle (ItemConduitProbe.onItemUse, PacketConduitProbe): the
//! bundle's own clicks are `conduits::bundle`. As in Java:
//! - a creative player gets the block entity's data of any Ender IO block: `CLIENT: ` (the client's copy, on the
//!   client) and `SERVER: ` / `SAVE: ` (the server's) in chat;
//! - in probe mode (not copy mode) on an Ender IO powered tile (`ILegacyPoweredTile`: the legacy-powered machines,
//!   the capacitor banks, the solar panels, the lights, the wireless charger) the click is used up, and the tiles
//!   with probe data (`IHasConduitProbeData`, only the solar panels in 5.3.72) print it: the network's production,
//!   when its energy was last taken, and the panels that cannot see the sun.
//!
//! The probe's `onItemUse` runs after the block's own click: a machine's screen opens first, so on machines the probe
//! acts with Shift held (`doesSneakBypassUse`), as in 1.12. Server-side only for the server's lines; the client prints
//! only its own copy of the data.

use crate::util::*;
use mod_api::*;

pub(crate) const PROBE: &str = crate::conduits::model::PROBE;

pub(crate) struct ProbeItem;

pub(crate) fn register(r: &mut dyn Registrar) {
    let k = r.item_key(PROBE);
    r.item_part(k, ProbeItem);
}

/// PacketConduitProbe.canCreatePacket for blocks that are no bundle: ILegacyPoweredTile or IHasConduitProbeData.
pub(crate) fn powered_tile(id: &str) -> bool {
    crate::machine::mach(id).is_some_and(|m| m.kind.powered())
        || crate::bank::bank(id).is_some()
        || crate::solar::rf_per_tick(id).is_some()
        || LIGHTS.contains(&id)
        || id == "enderio:wireless_charger"
}

/// TileElectricLight's blocks (every light variant has it).
const LIGHTS: [&str; 6] = [
    "enderio:light",
    "enderio:light_inverted",
    "enderio:electric_light",
    "enderio:electric_light_inverted",
    "enderio:wireless_light",
    "enderio:wireless_light_inverted",
];

/// The probe's mode on the stack (0 probe, 1 copy): ItemStack damage in 1.12.
fn probe_mode(stack: &ItemStack) -> i32 {
    custom_data(stack).map_or(0, |c| gi(&c, "probeMode", 0))
}

fn block_id(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<String> {
    level.block(host, pos).map(|b| b.id(host).unwrap_or_default().to_owned())
}

#[mod_api::sunrise_part]
impl ItemPart for ProbeItem {
    fn use_on(&self, side: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        let pos = event.pos;
        match side {
            HostSide::Client(host) => {
                let level = host.level(host.dimension())?;
                let id = block_id(&*host, level, pos)?;
                if crate::conduits::model::is_bundle_id(&id) {
                    return None;
                }
                let creative = host.local_player().and_then(|p| p.is_creative(&*host)).unwrap_or(false);
                if creative && id.starts_with("enderio:") {
                    if let Some(d) = host.block_entity(level, pos).and_then(|e| e.data(&*host)) {
                        let _ = host.chat_line(Text::literal(format!("CLIENT: {}", snbt_compound(&d))));
                    }
                }
                (probe_mode(event.stack) == 0 && powered_tile(&id)).then_some(InteractionResult::Success)
            }
            HostSide::Server(host) => {
                let level = here(&*host)?;
                let id = block_id(&*host, level, pos)?;
                if crate::conduits::model::is_bundle_id(&id) {
                    return None;
                }
                let player = host.player(event.player)?;
                let mut lines: Vec<Text> = Vec::new();
                if player.is_creative(&*host).unwrap_or(false) && id.starts_with("enderio:") {
                    if let Some(d) = host.block_entity(level, pos).and_then(|e| e.data(&*host)) {
                        // getUpdatePacket's tag and writeToNBT: Sunrise keeps one copy of the data on the server.
                        let s = snbt_compound(&d);
                        lines.push(Text::literal(format!("SERVER: {s}")));
                        lines.push(Text::literal(format!("SAVE: {s}")));
                    }
                }
                let used = probe_mode(event.stack) == 0 && powered_tile(&id);
                if used && crate::solar::rf_per_tick(&id).is_some() {
                    lines.extend(crate::solar::probe_lines(host, level, pos));
                }
                for l in lines {
                    let _ = player.tell(host, l);
                }
                used.then_some(InteractionResult::Success)
            }
        }
    }
}

// ---- NBT as text (NBTTagCompound.toString)

fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

fn snbt_key(k: &str) -> String {
    if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')) { k.to_owned() } else { quote(k) }
}

pub(crate) fn snbt(t: &Tag) -> String {
    match t {
        Tag::End => String::new(),
        Tag::Byte(b) => format!("{b}b"),
        Tag::Short(s) => format!("{s}s"),
        Tag::Int(i) => i.to_string(),
        Tag::Long(l) => format!("{l}L"),
        Tag::Float(b) => format!("{}f", f32::from_bits(*b)),
        Tag::Double(b) => format!("{}d", f64::from_bits(*b)),
        Tag::ByteArray(v) => format!("[B;{}]", v.iter().map(|b| format!("{}b", *b as i8)).collect::<Vec<_>>().join(",")),
        Tag::String(s) => quote(&s.to_string_lossy()),
        Tag::List(v) => format!("[{}]", v.iter().map(snbt).collect::<Vec<_>>().join(",")),
        Tag::Compound(c) => snbt_compound(c),
        Tag::IntArray(v) => format!("[I;{}]", v.iter().map(i32::to_string).collect::<Vec<_>>().join(",")),
        Tag::LongArray(v) => format!("[L;{}]", v.iter().map(|l| format!("{l}L")).collect::<Vec<_>>().join(",")),
    }
}

pub(crate) fn snbt_compound(c: &Compound) -> String {
    let parts: Vec<String> = c.iter().map(|(k, v)| format!("{}:{}", snbt_key(&key_str(k)), snbt(v))).collect();
    format!("{{{}}}", parts.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nbt_text() {
        let mut c = Compound::new();
        si(&mut c, "energy", 12);
        ss(&mut c, "name", "a \"b\"");
        sb(&mut c, "on", true);
        let s = snbt_compound(&c);
        assert!(s.starts_with('{') && s.ends_with('}'));
        assert!(s.contains("energy:12"));
        assert!(s.contains("name:\"a \\\"b\\\"\""));
        assert!(s.contains("on:1b"));
        assert_eq!(snbt(&Tag::Long(5)), "5L");
        assert_eq!(snbt(&Tag::IntArray(vec![1, 2])), "[I;1,2]");
        assert_eq!(snbt_key("with space"), "\"with space\"");
    }

    #[test]
    fn powered_tiles() {
        assert!(powered_tile("enderio:alloy_smelter"));
        assert!(powered_tile("enderio:capacitor_bank"));
        assert!(powered_tile("enderio:simple_solar_panel"));
        assert!(powered_tile("enderio:electric_light"));
        // The tank and the enchanter have no energy.
        assert!(!powered_tile("enderio:fluid_tank"));
        assert!(!powered_tile("enderio:enchanter"));
        assert!(!powered_tile("minecraft:stone"));
    }
}
