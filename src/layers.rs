//! The player render layers (UpgradeRenderManager, UpgradeRenderDispatcher, IRenderUpgrade): the Dark Steel glider
//! wings (GliderUpgradeLayer), the solar panel on the helmet (SolarUpgradeLayer), the painted helmet
//! (PaintedHelmetLayer) and the worn Electromagnet (MagnetLayer), each an `EntityRenderLayer` on both player models;
//! and the painter's HelmetPainterTemplate.
//!
//! - **What a player wears:** a client reads only its own player's equipment, so the server works out each player's
//!   look every tick (the helmet's paint and solar upgrade, the glider worn and on, the magnet, invisibility) and
//!   sends it to every player when it changes, and all of them to a player who joins or changes dimension
//!   (`enderio:layers`). Nothing a client sends is read.
//! - **ElytraUpgradeLayer and CapeFilterLayer:** the elytra upgrade's chestplate wears an equipment asset with a
//!   `wings` layer (`armor::upgrade_components`, `assets/enderio/equipment/*_elytra.json`), so vanilla's WingsLayer
//!   draws ModelElytra from the wearer's elytra or cape texture, else Ender IO's `elytra.png`, with the glint when the
//!   chestplate is enchanted, and vanilla's CapeLayer leaves the cape out, as CapeFilterLayer did.
//! - **The painted helmet's own model** (getArmorModel's `no_render`): a painted helmet's equipment has no asset, so
//!   no armour is drawn for it, on any wearer.
//! - **Frames:** a layer is drawn from the player's feet turned with the body (the frame of `register_entity_layers`);
//!   `model_space` turns that into the model's frame 1.12's LayerRenderer drew in (180° about the body axis and
//!   `scale(-1, -1, 1)`, the player's 0.9375, `translate(0, -1.501, 0)`), and `head` follows the posed head part as
//!   `bipedHead.postRender(0.0625)` did.
//!
//! Not 1:1 (the nearest 26.3 has):
//! - 1.12's layers moved the head items down 0.2 while sneaking because its sneaking head stayed put; 26.3's head part
//!   moves itself, so the posed head is followed instead (as 26.3's CustomHeadLayer does).
//! - The glider's tilt follows the cape's chase (EntityPlayer's `chasingPos`, `cameraYaw`, `distanceWalkedModified`),
//!   which the render state doesn't carry: this module keeps the same per-tick chase from the positions it is drawn
//!   at (one frame late at most).
//! - 26.3 has no Baubles slot: the magnet drawn on the body is the one that works in its stead (`magnet.rs`: the
//!   hotbar's first active, powered magnet, else the off hand's).
//! - The rotations of a sleeping, swimming or fall-flying body (`setupRotations`) are not in the layer frame; the
//!   items are drawn upright then.

use crate::darksteel::{self, Kind, U, armor};
use crate::util::*;
use mod_api::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub(crate) const CHANNEL: &str = "enderio:layers";
/// Server to client: forget every look (a join or a dimension change; the full set follows).
const S_RESET: u8 = 0;
/// Server to client: one player's look.
const S_LOOK: u8 = 1;

/// Material.GLIDER_WINGS.
const GLIDER_WINGS: &str = "enderio:glider_wings";
/// SolarUpgrade's `type.getItemStack()`, by level (SIMPLE, NORMAL, ADVANCED, VIBRANT).
const SOLAR_PANELS: [&str; 4] = ["enderio:simple_solar_panel", "enderio:solar_panel", "enderio:advanced_solar_panel", "enderio:vibrant_solar_panel"];

// ---- What a player wears, as the layers need it

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Look {
    /// The worn Dark Steel helmet's paint (PaintUtil.getPaintSource, else `DSPAINT`): a block's id.
    pub paint: Option<String>,
    /// The worn helmet's solar upgrade level (0 to 3).
    pub solar: Option<u8>,
    /// GliderUpgrade.getRender: the chestplate has the glider and its state is on (StateController.isActive).
    pub glider: bool,
    /// MagnetLayer: a magnet is worn.
    pub magnet: bool,
    /// `isInvisible` (GliderUpgradeLayer draws nothing then).
    pub invisible: bool,
}

impl Look {
    pub(crate) fn encode(&self, id: u32) -> Vec<u8> {
        let mut b = vec![S_LOOK];
        darksteel::put_i32(&mut b, id as i32);
        b.push(u8::from(self.glider) | u8::from(self.magnet) << 1 | u8::from(self.invisible) << 2);
        b.push(self.solar.map_or(0, |l| l.min(3) + 1));
        darksteel::put_str(&mut b, self.paint.as_deref().unwrap_or(""));
        b
    }

    /// The look and whose it is, from an `S_LOOK` message's body (after its kind).
    pub(crate) fn decode(r: &mut darksteel::Rd<'_>) -> Option<(u32, Look)> {
        let id = r.i32()? as u32;
        let flags = r.u8()?;
        let solar = r.u8()?;
        let paint = r.str()?;
        Some((
            id,
            Look {
                paint: (!paint.is_empty()).then_some(paint),
                solar: (1..=4).contains(&solar).then(|| solar - 1),
                glider: flags & 1 != 0,
                magnet: flags & 2 != 0,
                invisible: flags & 4 != 0,
            },
        ))
    }
}

/// The server's last sent look of each player (by entity id).
static SENT: Mutex<Option<HashMap<u32, Look>>> = Mutex::new(None);

fn sent<T>(f: impl FnOnce(&mut HashMap<u32, Look>) -> T) -> T {
    let mut g = SENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

fn worn(host: &dyn Host, p: PlayerRef, slot: EquipmentSlot, kind: Kind) -> Option<ItemStack> {
    LivingRef::new(p.entity()).with_equipment(host, slot, |s| s.project()).flatten().filter(|s| darksteel::item_of(s).is_some_and(|it| it.kind == kind))
}

fn look_of(host: &mut dyn ServerHost, p: PlayerRef) -> Look {
    let head = worn(&*host, p, EquipmentSlot::Head, Kind::Helmet);
    let chest = worn(&*host, p, EquipmentSlot::Chest, Kind::Chestplate);
    let glider = chest.as_ref().is_some_and(|c| darksteel::has_kind(c, U::Glider))
        && darksteel::find(U::Glider, 0).is_some_and(|u| darksteel::active(&*host, p, u));
    let magnet = p.entity().uuid(host).is_some_and(|uuid| crate::magnet::active_magnet(host, uuid).is_some());
    Look {
        paint: head.as_ref().and_then(armor::helmet_paint),
        solar: head.as_ref().and_then(|h| darksteel::level_of(h, U::Solar)).map(|l| l.clamp(0, 3) as u8),
        glider,
        magnet,
        invisible: p.entity().is_invisible(&*host).unwrap_or(false),
    }
}

/// Each server player tick: the player's look, to every player when it changed.
pub(crate) fn player_tick(host: &mut dyn ServerHost, p: PlayerRef) {
    let id = p.entity().id();
    let look = look_of(host, p);
    if sent(|m| m.get(&id) == Some(&look)) {
        return;
    }
    let bytes = look.encode(id);
    sent(|m| m.insert(id, look));
    for to in host.players().server_players() {
        let _ = to.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(bytes.clone()));
    }
}

/// A player joined or changed dimension: every player's look to them.
pub(crate) fn player_joined(host: &mut dyn ServerHost, to: PlayerRef) {
    let _ = to.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(vec![S_RESET]));
    for p in host.players().server_players() {
        let id = p.entity().id();
        if let Some(look) = sent(|m| m.get(&id).cloned()) {
            let _ = to.send_payload(host, &PayloadId(CHANNEL.into()), PayloadBytes(look.encode(id)));
        }
    }
}

// ---- The client's copy

/// What a client draws for a player: the stacks are made when the look arrives.
struct Drawn {
    look: Look,
    paint: Option<ItemStack>,
    solar: Option<ItemStack>,
    magnet: Option<ItemStack>,
}

#[derive(Default)]
struct Client {
    looks: HashMap<u32, Drawn>,
    capes: HashMap<u32, Cape>,
    wings: Option<ItemStack>,
}

static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn cl<T>(f: impl FnOnce(&mut Client) -> T) -> T {
    let mut g = CLIENT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Client::default))
}

struct FromServer;

impl IPayloadHandler for FromServer {
    fn handle(&self, payload: PayloadBytes, cx: &mut dyn IPayloadContext) -> Result<(), PayloadHandleError> {
        let Ok(host) = cx.client_host() else { return Ok(()) };
        ensure_ids(&*host);
        let mut r = darksteel::Rd(&payload.0);
        match r.u8() {
            Some(S_RESET) => cl(|c| {
                c.looks.clear();
                c.capes.clear();
            }),
            Some(S_LOOK) => {
                let Some((id, look)) = Look::decode(&mut r) else { return Ok(()) };
                let paint = look.paint.as_deref().and_then(|p| new_stack(p, 1));
                let solar = look.solar.and_then(|l| new_stack(SOLAR_PANELS[usize::from(l)], 1));
                // The worn magnet is an active one: it has the glint (hasEffect).
                let magnet = look.magnet.then(|| new_stack(crate::magnet::MAGNET, 1)).flatten().map(|mut s| {
                    set_component(&mut s, "minecraft:enchantment_glint_override", Some(Tag::Byte(1)));
                    s
                });
                cl(|c| {
                    if c.wings.is_none() {
                        c.wings = new_stack(GLIDER_WINGS, 1);
                    }
                    c.looks.insert(id, Drawn { look, paint, solar, magnet });
                });
            }
            _ => {}
        }
        Ok(())
    }
}

// ---- The cape's chase (EntityPlayer.onUpdate's chasingPos, cameraYaw; Entity.move's distanceWalkedModified)

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Cape {
    tick: i64,
    pos: [f64; 3],
    prev_chase: [f64; 3],
    chase: [f64; 3],
    prev_bob: f32,
    bob: f32,
    prev_walk: f32,
    walk: f32,
}

impl Cape {
    pub(crate) fn new(tick: i64, pos: [f64; 3]) -> Self {
        Cape { tick, pos, prev_chase: pos, chase: pos, ..Cape::default() }
    }

    /// One tick at `pos`: the chase closes a quarter of the way (snapping when more than 10 blocks away), the bob
    /// follows the horizontal speed (capped at 0.1, none off the ground), the walked distance grows by 0.6 x it.
    pub(crate) fn tick(&mut self, pos: [f64; 3]) {
        let moved = [pos[0] - self.pos[0], pos[1] - self.pos[1], pos[2] - self.pos[2]];
        self.pos = pos;
        self.prev_chase = self.chase;
        for i in 0..3 {
            let d = pos[i] - self.chase[i];
            if !(-10.0..=10.0).contains(&d) {
                self.chase[i] = pos[i];
                self.prev_chase[i] = pos[i];
            }
            self.chase[i] += (pos[i] - self.chase[i]) * 0.25;
        }
        let horizontal = (moved[0] * moved[0] + moved[2] * moved[2]).sqrt() as f32;
        // onGround, as far as the positions tell: no vertical move this tick.
        let on_ground = moved[1].abs() < 1e-3;
        self.prev_bob = self.bob;
        let f = if on_ground { horizontal.min(0.1) } else { 0.0 };
        self.bob += (f - self.bob) * 0.4;
        self.prev_walk = self.walk;
        self.walk += horizontal * 0.6;
    }

    /// Catch up to tick `tick` at `pos` (a long gap starts afresh).
    pub(crate) fn advance(&mut self, tick: i64, pos: [f64; 3]) {
        if tick < self.tick || tick - self.tick > 20 {
            *self = Cape::new(tick, pos);
            return;
        }
        while self.tick < tick {
            self.tick += 1;
            self.tick(pos);
        }
    }

    /// (chase - position, bob, walked distance) at `partial` of the tick, for a player drawn at `pos`.
    pub(crate) fn at(&self, partial: f32, pos: [f64; 3]) -> ([f64; 3], f32, f32) {
        let p = f64::from(partial);
        let d = [0, 1, 2].map(|i| self.prev_chase[i] + (self.chase[i] - self.prev_chase[i]) * p - pos[i]);
        (d, self.prev_bob + (self.bob - self.prev_bob) * partial, self.prev_walk + (self.walk - self.prev_walk) * partial)
    }
}

/// GliderUpgradeLayer's turns, in degrees: (about x, about z, about y), from the chase offset `d`, the body's yaw,
/// the bob, the walked distance and sneaking (LayerCape's own numbers).
pub(crate) fn glider_angles(d: [f64; 3], body_yaw: f32, bob: f32, walk: f32, sneaking: bool) -> (f32, f32, f32) {
    let f = f64::from(body_yaw).to_radians();
    let (d3, d4) = (f.sin(), -f.cos());
    let mut f1 = (d[1] as f32 * 10.0).clamp(-6.0, 32.0);
    let f2 = ((d[0] * d3 + d[2] * d4) as f32 * 100.0).max(0.0);
    let f3 = (d[0] * d4 - d[2] * d3) as f32 * 100.0;
    f1 += (walk * 6.0).sin() * 32.0 * bob * 0.1;
    if sneaking {
        f1 += 25.0;
    }
    (6.0 + f2 / 2.0 + f1, f3 / 2.0, -f3 / 2.0)
}

// ---- Drawing

/// The parts from the root down to the part at `index` (that part last); none when one of them is hidden.
pub(crate) fn chain(index: usize, parent_of: impl Fn(usize) -> Option<(Option<usize>, bool)>) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    let mut at = Some(index);
    while let Some(i) = at {
        if out.len() > 64 {
            return None;
        }
        let (parent, visible) = parent_of(i)?;
        if !visible {
            return None;
        }
        out.push(i);
        at = parent;
    }
    out.reverse();
    Some(out)
}

/// ModelPart.translateAndRotate: the part's pivot in texels, its turns about z, y, then x, its scale.
fn part_pose(draw: &mut dyn BlockEntityDrawContext, p: PartPose) {
    draw.translate([p.x / 16.0, p.y / 16.0, p.z / 16.0]);
    for (axis, a) in [([0.0, 0.0, 1.0], p.z_rot), ([0.0, 1.0, 0.0], p.y_rot), ([1.0, 0.0, 0.0], p.x_rot)] {
        if a != 0.0 {
            draw.rotate_about(axis, a.to_degrees(), [0.0; 3]);
        }
    }
    if [p.x_scale, p.y_scale, p.z_scale] != [1.0; 3] {
        draw.scale([p.x_scale, p.y_scale, p.z_scale]);
    }
}

/// `bipedHead.postRender(0.0625)`: into the posed head's frame; false when the body has no visible head.
fn head(draw: &mut dyn BlockEntityDrawContext, model: &dyn FrameModel) -> bool {
    let Some(h) = model.part("head") else { return false };
    let Some(parts) = chain(h.index, |i| model.part_at(i).map(|p| (p.parent, p.visible))) else { return false };
    for i in parts {
        if let Some(p) = model.part_at(i) {
            part_pose(draw, p.pose());
        }
    }
    true
}

/// From the layer frame (the feet, turned with the body) to the model's (RenderLivingBase.doRender's pose).
fn model_space(draw: &mut dyn BlockEntityDrawContext, entity: &EntityRenderState) {
    let s = entity.living.map_or(1.0, |l| l.scale);
    if s != 1.0 {
        draw.scale([s; 3]);
    }
    // rotate(180 - bodyYaw) then scale(-1, -1, 1): the frame turned -bodyYaw already, and the rest is 180° about x.
    draw.rotate_about([1.0, 0.0, 0.0], 180.0, [0.0; 3]);
    // RenderPlayer.preRenderCallback.
    draw.scale([0.9375; 3]);
    draw.translate([0.0, -1.501, 0.0]);
}

/// PaintedHelmetLayer and SolarUpgradeLayer: an item worn on the head, `lift` blocks above the helmet's place.
fn on_head(draw: &mut dyn BlockEntityDrawContext, model: &dyn FrameModel, stack: &ItemStack, lift: f32) {
    draw.push();
    if head(draw, model) {
        draw.translate([0.0, -0.25 - lift, 0.0]);
        // rotate(180, 0, 1, 0) and scale(0.625, -0.625, -0.625).
        draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
        draw.rotate_about([1.0, 0.0, 0.0], 180.0, [0.0; 3]);
        draw.scale([0.625; 3]);
        draw.item(stack, ItemDisplayContext::Head, None, 0);
    }
    draw.pop();
}

/// UpgradeRenderDispatcher for one player.
struct PlayerLayers;

impl EntityRenderLayer for PlayerLayers {
    fn submit(&self, entity: &EntityRenderState, model: Option<&dyn FrameModel>, draw: &mut dyn BlockEntityDrawContext, _stock: &mut dyn StockLayerDraw) -> Result<(), String> {
        let Some(model) = model else { return Ok(()) };
        let Some((look, paint, solar, magnet, wings, cape)) = cl(|c| {
            let d = c.looks.get(&entity.id)?;
            let cape = if d.look.glider && !d.look.invisible {
                let tick = entity.age.floor() as i64;
                let cape = c.capes.entry(entity.id).or_insert_with(|| Cape::new(tick, entity.position));
                cape.advance(tick, entity.position);
                Some(*cape)
            } else {
                c.capes.remove(&entity.id);
                None
            };
            Some((d.look.clone(), d.paint.clone(), d.solar.clone(), d.magnet.clone(), c.wings.clone(), cape))
        }) else {
            return Ok(());
        };
        draw.push();
        model_space(draw, entity);
        // CHEST: GliderUpgradeLayer.
        if let (Some(wings), Some(cape)) = (wings.filter(|_| look.glider && !look.invisible), cape) {
            let (d, bob, walk) = cape.at(entity.partial, entity.position);
            let living = entity.living;
            let yaw = living.map_or(entity.yaw, |l| l.body_rot);
            let sneaking = living.is_some_and(|l| l.pose == Pose::Crouching);
            let (rx, rz, ry) = glider_angles(d, yaw, bob, walk, sneaking);
            draw.push();
            draw.translate([0.0, -0.15, 0.375]);
            draw.rotate_about([1.0, 0.0, 0.0], rx, [0.0; 3]);
            draw.rotate_about([0.0, 0.0, 1.0], rz, [0.0; 3]);
            draw.rotate_about([0.0, 1.0, 0.0], ry, [0.0; 3]);
            draw.rotate_about([0.0, 1.0, 0.0], 180.0, [0.0; 3]);
            draw.translate([0.0, 0.700_000_05, 0.1]);
            draw.scale([3.0, 3.0, 0.5]);
            draw.item(&wings, ItemDisplayContext::None, None, 0);
            draw.pop();
        }
        // HEAD: SolarUpgradeLayer (the upgrade), then PaintedHelmetLayer (the helmet's own).
        if let Some(s) = &solar {
            on_head(draw, model, s, 0.625);
        }
        if let Some(p) = &paint {
            on_head(draw, model, p, 0.0);
        }
        // The worn magnet: MagnetLayer.
        if let Some(m) = &magnet {
            draw.push();
            if head(draw, model) {
                draw.rotate_about([1.0, 0.0, 0.0], 90.0, [0.0; 3]);
                draw.scale([0.75, 0.9, 2.0]);
                draw.translate([0.0, 0.16875, 0.030625]);
                draw.item(m, ItemDisplayContext::None, None, 0);
            }
            draw.pop();
        }
        draw.pop();
        Ok(())
    }
}

static LAYER: std::sync::OnceLock<Arc<PlayerLayers>> = std::sync::OnceLock::new();

/// `register_entity_layers` (UpgradeRenderManager.onPlayerRenderPre's injection): the dispatcher on both player
/// models, each resource load (the same instance, so a layer that panicked stays off).
pub(crate) fn register_layers(event: &mut RegisterEntityLayersEvent<'_>) {
    let layer = LAYER.get_or_init(|| Arc::new(PlayerLayers)).clone();
    for m in [PlayerModel::Wide, PlayerModel::Slim] {
        let _ = event.layers.add(LayerTarget::Player(m), layer.clone());
    }
}

// ---- HelmetPainterTemplate

/// The Dark Steel helmets the painter takes (ItemDarkSteelArmor.createDarkSteelHelmet / createEndSteelHelmet; the
/// Stellar Alloy helmet is Endergy's, not in this port).
pub(crate) fn is_paintable_helmet(id: &str) -> bool {
    darksteel::item(id).is_some_and(|it| it.kind == Kind::Helmet)
}

/// isValidPaint: a valid paint block, or the same helmet (which takes the paint off).
fn helmet_paint_valid(host: &dyn Host, target: Option<&str>, paint: &ItemStack) -> bool {
    crate::conduits::facades::paint_valid(host, paint) || target.map_or(is_paintable_helmet(sid(paint)), |t| sid(paint) == t)
}

/// isPartialRecipe, for the painter's slots: None when neither stack is the helmet template's.
pub(crate) fn helmet_partial(host: &dyn Host, target: Option<&ItemStack>, paint: Option<&ItemStack>) -> Option<bool> {
    match (target, paint) {
        (Some(t), p) if is_paintable_helmet(sid(t)) => Some(p.is_none_or(|p| helmet_paint_valid(host, Some(sid(t)), p))),
        (None, Some(p)) if is_paintable_helmet(sid(p)) => Some(true),
        _ => None,
    }
}

/// produceCompletedResult: the helmet with the block's paint (`DSPAINT` cleared), or, painted with the same helmet,
/// without paint. None when the target isn't a helmet; Some(None) for a paint it doesn't take.
pub(crate) fn helmet_result(host: &dyn Host, target: &ItemStack, paint: &ItemStack) -> Option<Option<ItemStack>> {
    if !is_paintable_helmet(sid(target)) {
        return None;
    }
    let unpaint = sid(paint) == sid(target);
    let block = if unpaint {
        None
    } else if crate::conduits::facades::paint_valid(host, paint) {
        let Some(b) = host.item_block(paint.item()).and_then(|b| b.id(host).map(str::to_owned)) else { return Some(None) };
        Some(b)
    } else {
        return Some(None);
    };
    let Some(mut out) = with_count(target, 1) else { return Some(None) };
    let mut d = custom_data(target).unwrap_or_default();
    set_helmet_paint(&mut d, block.as_deref());
    set_custom_data(&mut out, d);
    armor::upgrade_components(&mut out);
    Some(Some(out))
}

/// PaintUtil.setPaintSource on the helmet's data (none takes it off), with the legacy `DSPAINT` removed.
pub(crate) fn set_helmet_paint(d: &mut Compound, block: Option<&str>) {
    d.remove(&js(armor::DSPAINT));
    match block {
        Some(b) => ss(d, "paintSource", b),
        None => {
            d.remove(&js("paintSource"));
        }
    }
}

pub(crate) fn register(r: &mut dyn Registrar) {
    r.payload_handlers().registrar("1").play_to_client(PayloadId(CHANNEL.into()), Some(Arc::new(FromServer)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_round_trip() {
        for look in [
            Look::default(),
            Look { paint: Some("minecraft:oak_planks".into()), solar: Some(3), glider: true, magnet: true, invisible: true },
            Look { paint: None, solar: Some(0), glider: false, magnet: true, invisible: false },
        ] {
            let b = look.encode(42);
            let mut r = darksteel::Rd(&b);
            assert_eq!(r.u8(), Some(S_LOOK));
            assert_eq!(Look::decode(&mut r), Some((42, look)));
        }
    }

    #[test]
    fn a_still_glider_tilts_six_degrees() {
        let pos = [10.0, 64.0, -3.0];
        let mut c = Cape::new(0, pos);
        c.advance(5, pos);
        let (d, bob, walk) = c.at(0.5, pos);
        assert_eq!(glider_angles(d, 37.0, bob, walk, false), (6.0, 0.0, -0.0));
        assert_eq!(glider_angles(d, 37.0, bob, walk, true).0, 31.0);
    }

    #[test]
    fn the_chase_trails_and_snaps() {
        let mut c = Cape::new(0, [0.0; 3]);
        c.advance(1, [0.0, 0.0, 1.0]);
        // The chase closes a quarter of the way: 0.75 behind.
        let (d, _, walk) = c.at(1.0, [0.0, 0.0, 1.0]);
        assert!((d[2] + 0.75).abs() < 1e-9);
        assert!((walk - 0.6).abs() < 1e-6);
        c.advance(2, [0.0, 0.0, 50.0]);
        let (d, _, _) = c.at(1.0, [0.0, 0.0, 50.0]);
        assert!(d[2].abs() < 1e-9, "more than 10 blocks away snaps");
    }

    #[test]
    fn walking_south_lifts_the_wings() {
        // Facing south (yaw 0) and moving south: the chase trails north (d.z < 0), f2 = -d.z x 100.
        let (rx, rz, ry) = glider_angles([0.0, 0.0, -0.1], 0.0, 0.0, 0.0, false);
        assert!((rx - 11.0).abs() < 1e-4);
        assert!(rz.abs() < 1e-4 && ry.abs() < 1e-4);
        // The rise clamps at 32 and the fall at -6.
        assert_eq!(glider_angles([0.0, 10.0, 0.0], 0.0, 0.0, 0.0, false).0, 38.0);
        assert_eq!(glider_angles([0.0, -10.0, 0.0], 0.0, 0.0, 0.0, false).0, 0.0);
    }

    #[test]
    fn a_long_gap_starts_afresh() {
        let mut c = Cape::new(0, [0.0; 3]);
        c.advance(100, [5.0, 0.0, 0.0]);
        assert_eq!(c, Cape::new(100, [5.0, 0.0, 0.0]));
    }

    #[test]
    fn chains_run_root_first_and_stop_at_hidden_parts() {
        // 0 root, 1 body (child of 0), 2 head (child of 1).
        let parts = [(None, true), (Some(0), true), (Some(1), true)];
        assert_eq!(chain(2, |i| parts.get(i).copied()), Some(vec![0, 1, 2]));
        let hidden = [(None, true), (Some(0), false), (Some(1), true)];
        assert_eq!(chain(2, |i| hidden.get(i).copied()), None);
    }

    #[test]
    fn helmet_paint_clears_the_legacy_tag() {
        let mut d = Compound::new();
        d.insert(js(armor::DSPAINT), Tag::Compound(Compound::new()));
        set_helmet_paint(&mut d, Some("minecraft:stone"));
        assert_eq!(gs(&d, "paintSource").as_deref(), Some("minecraft:stone"));
        assert!(gc(&d, armor::DSPAINT).is_none());
        set_helmet_paint(&mut d, None);
        assert!(gs(&d, "paintSource").is_none());
    }

    #[test]
    fn only_the_helmets_are_painted() {
        assert!(is_paintable_helmet("enderio:dark_steel_helmet"));
        assert!(is_paintable_helmet("enderio:end_steel_helmet"));
        assert!(!is_paintable_helmet("enderio:dark_steel_chestplate"));
    }
}
