//! Small helpers shared by every module: the saved compound's typed reads and writes (Java's field names), item ids
//! without a host, faces, Ender IO's IO and redstone modes, and the server context `G` the ported logic runs with.

use mod_api::*;
use std::collections::HashMap;
use std::sync::OnceLock;

pub(crate) const NS: &str = "enderio";
pub(crate) type Pos = [i32; 3];

// ---- The compound's key type

pub(crate) type JavaString = mod_api::JavaString;

pub(crate) fn js(s: &str) -> JavaString {
    JavaString::from(s)
}

pub(crate) fn key_str(k: &JavaString) -> String {
    k.to_string_lossy().to_string()
}

// ---- NBT reads and writes

pub(crate) fn gi(n: &Compound, k: &str, d: i32) -> i32 {
    match n.get(&js(k)) {
        Some(Tag::Int(v)) => *v,
        Some(Tag::Short(v)) => i32::from(*v),
        Some(Tag::Byte(v)) => i32::from(*v),
        Some(Tag::Long(v)) => *v as i32,
        _ => d,
    }
}

pub(crate) fn si(n: &mut Compound, k: &str, v: i32) {
    if !matches!(n.get(&js(k)), Some(Tag::Int(x)) if *x == v) {
        n.insert(js(k), Tag::Int(v));
    }
}

pub(crate) fn gf(n: &Compound, k: &str, d: f32) -> f32 {
    match n.get(&js(k)) {
        Some(Tag::Float(v)) => f32::from_bits(*v),
        Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
        Some(Tag::Int(v)) => *v as f32,
        _ => d,
    }
}

pub(crate) fn sf(n: &mut Compound, k: &str, v: f32) {
    if !matches!(n.get(&js(k)), Some(Tag::Float(x)) if *x == v.to_bits()) {
        n.insert(js(k), Tag::Float(v.to_bits()));
    }
}

pub(crate) fn gd(n: &Compound, k: &str, d: f64) -> f64 {
    match n.get(&js(k)) {
        Some(Tag::Double(v)) => f64::from_bits(*v),
        Some(Tag::Float(v)) => f64::from(f32::from_bits(*v)),
        _ => d,
    }
}

pub(crate) fn sd(n: &mut Compound, k: &str, v: f64) {
    n.insert(js(k), Tag::Double(v.to_bits()));
}

pub(crate) fn gl(n: &Compound, k: &str) -> i64 {
    match n.get(&js(k)) {
        Some(Tag::Long(v)) => *v,
        Some(Tag::Int(v)) => i64::from(*v),
        _ => 0,
    }
}

pub(crate) fn sl(n: &mut Compound, k: &str, v: i64) {
    if !matches!(n.get(&js(k)), Some(Tag::Long(x)) if *x == v) {
        n.insert(js(k), Tag::Long(v));
    }
}

pub(crate) fn gb(n: &Compound, k: &str) -> bool {
    gi(n, k, 0) != 0
}

pub(crate) fn sb(n: &mut Compound, k: &str, v: bool) {
    n.insert(js(k), Tag::Byte(i8::from(v)));
}

pub(crate) fn gs(n: &Compound, k: &str) -> Option<String> {
    match n.get(&js(k)) {
        Some(Tag::String(s)) => Some(s.to_string_lossy().to_string()),
        _ => None,
    }
}

pub(crate) fn ss(n: &mut Compound, k: &str, v: &str) {
    n.insert(js(k), Tag::String(js(v)));
}

pub(crate) fn gc<'a>(n: &'a Compound, k: &str) -> Option<&'a Compound> {
    match n.get(&js(k)) {
        Some(Tag::Compound(c)) => Some(c),
        _ => None,
    }
}

pub(crate) fn gc_mut<'a>(n: &'a mut Compound, k: &str) -> &'a mut Compound {
    if !matches!(n.get(&js(k)), Some(Tag::Compound(_))) {
        n.insert(js(k), Tag::Compound(Compound::new()));
    }
    match n.get_mut(&js(k)) {
        Some(Tag::Compound(c)) => c,
        _ => unreachable!(),
    }
}

pub(crate) fn sc(n: &mut Compound, k: &str, v: Compound) {
    n.insert(js(k), Tag::Compound(v));
}

pub(crate) fn gia(n: &Compound, k: &str) -> Vec<i32> {
    match n.get(&js(k)) {
        Some(Tag::IntArray(a)) => a.to_vec(),
        _ => Vec::new(),
    }
}

pub(crate) fn sia(n: &mut Compound, k: &str, v: Vec<i32>) {
    n.insert(js(k), Tag::IntArray(v.into()));
}

pub(crate) fn gba(n: &Compound, k: &str) -> Vec<u8> {
    match n.get(&js(k)) {
        Some(Tag::ByteArray(a)) => a.to_vec(),
        _ => Vec::new(),
    }
}

pub(crate) fn sba(n: &mut Compound, k: &str, v: Vec<u8>) {
    n.insert(js(k), Tag::ByteArray(v.into()));
}

pub(crate) fn glist<'a>(n: &'a Compound, k: &str) -> &'a [Tag] {
    match n.get(&js(k)) {
        Some(Tag::List(l)) => l,
        _ => &[],
    }
}

pub(crate) fn rm(n: &mut Compound, k: &str) {
    n.remove(&js(k));
}

pub(crate) fn has(n: &Compound, k: &str) -> bool {
    n.contains_key(&js(k))
}

// ---- Item ids without a host: the registry is fixed for the process, so the maps are made once.

pub(crate) struct Ids {
    by_key: HashMap<ItemKey, &'static str>,
    by_id: HashMap<&'static str, ItemKey>,
}

static IDS: OnceLock<Ids> = OnceLock::new();

/// Makes the item maps (any hook with a host calls this before item ids are read).
pub(crate) fn ensure_ids(host: &dyn Host) {
    IDS.get_or_init(|| {
        let mut by_key = HashMap::new();
        let mut by_id = HashMap::new();
        for k in host.item_keys() {
            let id: &'static str = Box::leak(k.id(host).unwrap_or_default().to_owned().into_boxed_str());
            by_key.insert(k, id);
            by_id.insert(id, k);
        }
        Ids { by_key, by_id }
    });
}

/// The item's id ("" before the maps are made).
pub(crate) fn key_id(k: ItemKey) -> &'static str {
    IDS.get().and_then(|i| i.by_key.get(&k).copied()).unwrap_or("")
}

pub(crate) fn sid(s: &ItemStack) -> &'static str {
    key_id(s.item())
}

pub(crate) fn item_key(id: &str) -> Option<ItemKey> {
    IDS.get().and_then(|i| i.by_id.get(id).copied())
}

/// `count` of item `id` (none for an unknown item or 0).
pub(crate) fn new_stack(id: &str, count: u32) -> Option<ItemStack> {
    ItemStack::new(item_key(id)?, count)
}

pub(crate) fn is_item(s: &Option<ItemStack>, id: &str) -> bool {
    s.as_ref().is_some_and(|s| sid(s) == id)
}

pub(crate) fn count(s: &Option<ItemStack>) -> u32 {
    s.as_ref().map_or(0, ItemStack::count)
}

/// `stack` with `count`, none for 0.
pub(crate) fn with_count(stack: &ItemStack, n: u32) -> Option<ItemStack> {
    if n == 0 {
        return None;
    }
    let mut out = stack.clone();
    out.set_count(n).ok()?;
    Some(out)
}

pub(crate) fn shrink(slot: &mut Option<ItemStack>, by: u32) {
    if let Some(s) = slot.take() {
        *slot = s.shrink(by);
    }
}

/// The item's stack limit (`getMaxStackSize`), at most 64 in a container.
pub(crate) fn max_stack(host: &dyn Host, stack: &ItemStack) -> u32 {
    host.max_stack_size(stack.item()).unwrap_or(64).clamp(1, 64)
}

pub(crate) fn max_stack_id(host: &dyn Host, id: &str) -> Option<u32> {
    item_key(id).and_then(|k| host.max_stack_size(k))
}

/// Same item and components (`ItemStack.areItemStacksEqual` without the count).
pub(crate) fn same(a: &ItemStack, b: &ItemStack) -> bool {
    a.is_stackable_with(b)
}

/// A compound in the stack's `minecraft:custom_data` component.
pub(crate) fn custom_data(stack: &ItemStack) -> Option<Compound> {
    match stack.components()?.as_nbt().get(&js("minecraft:custom_data")) {
        Some(Tag::Compound(c)) => Some(c.clone()),
        _ => None,
    }
}

/// Sets (or, empty, removes) the stack's `minecraft:custom_data`.
pub(crate) fn set_custom_data(stack: &mut ItemStack, data: Compound) {
    let mut patch: Compound = stack.components().map(Compound::from).unwrap_or_default();
    if data.is_empty() {
        patch.remove(&js("minecraft:custom_data"));
    } else {
        patch.insert(js("minecraft:custom_data"), Tag::Compound(data));
    }
    let _ = stack.set_components(patch);
}

/// A component of the stack as NBT (`minecraft:stored_enchantments`...).
pub(crate) fn component(stack: &ItemStack, id: &str) -> Option<Tag> {
    stack.components()?.as_nbt().get(&js(id)).cloned()
}

pub(crate) fn set_component(stack: &mut ItemStack, id: &str, v: Option<Tag>) {
    let mut patch: Compound = stack.components().map(Compound::from).unwrap_or_default();
    match v {
        Some(t) => {
            patch.insert(js(id), t);
        }
        None => {
            patch.remove(&js(id));
        }
    }
    let _ = stack.set_components(patch);
}

/// A stack saved in a compound (`ItemStack.writeToNBT`), and read back.
pub(crate) fn stack_to_nbt(host: &dyn Host, s: &ItemStack) -> Compound {
    s.to_nbt(host).unwrap_or_default()
}

pub(crate) fn stack_from_nbt(host: &dyn Host, c: &Compound) -> Option<ItemStack> {
    ItemStack::from_nbt(host, c)
}

// ---- Faces (Direction order: down, up, north, south, west, east)

pub(crate) const FACES: [Direction; 6] =
    [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];
pub(crate) const FACE_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

pub(crate) fn face_index(d: Direction) -> usize {
    FACES.iter().position(|x| *x == d).unwrap_or(0)
}

pub(crate) fn step(p: Pos, i: usize) -> Pos {
    let d = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]][i];
    [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
}

pub(crate) fn opposite(i: usize) -> usize {
    [1, 0, 3, 2, 5, 4][i]
}

pub(crate) fn face_of_normal(n: [i32; 3]) -> Option<usize> {
    (0..6).find(|&i| step([0, 0, 0], i) == n)
}

pub(crate) fn centre(p: Pos) -> [f64; 3] {
    [f64::from(p[0]) + 0.5, f64::from(p[1]) + 0.5, f64::from(p[2]) + 0.5]
}

pub(crate) fn bp(p: Pos) -> BlockPos {
    BlockPos { x: p[0], y: p[1], z: p[2] }
}

pub(crate) fn pa(p: BlockPos) -> Pos {
    [p.x, p.y, p.z]
}

// ---- IoMode (base/machine/modes/IoMode.java): NONE, PULL, PUSH, PUSH_PULL, DISABLED

pub(crate) const IO_NONE: i32 = 0;
pub(crate) const IO_PULL: i32 = 1;
pub(crate) const IO_PUSH: i32 = 2;
pub(crate) const IO_PUSH_PULL: i32 = 3;
pub(crate) const IO_DISABLED: i32 = 4;

pub(crate) fn pulls(m: i32) -> bool {
    m == IO_PULL || m == IO_PUSH_PULL
}
pub(crate) fn pushes(m: i32) -> bool {
    m == IO_PUSH || m == IO_PUSH_PULL
}
/// canRecieveInput.
pub(crate) fn can_receive(m: i32) -> bool {
    matches!(m, IO_NONE | IO_PULL | IO_PUSH_PULL)
}
/// canOutput.
pub(crate) fn can_output(m: i32) -> bool {
    matches!(m, IO_NONE | IO_PUSH | IO_PUSH_PULL)
}

pub(crate) fn face_modes(n: &Compound) -> [i32; 6] {
    match n.get(&js("faceModes")) {
        Some(Tag::IntArray(a)) if a.len() == 6 => std::array::from_fn(|i| a[i].clamp(0, 4)),
        _ => [IO_NONE; 6],
    }
}

pub(crate) fn set_face_modes(n: &mut Compound, m: [i32; 6]) {
    if m == [IO_NONE; 6] {
        n.remove(&js("faceModes"));
    } else {
        n.insert(js("faceModes"), Tag::IntArray(m.to_vec().into()));
    }
}

/// RedstoneControlMode: IGNORE, ON, OFF, NEVER.
pub(crate) fn condition_met(mode: i32, signal: i32) -> bool {
    match mode {
        1 => signal > 0,
        2 => signal == 0,
        3 => false,
        _ => true,
    }
}

// ---- Players

pub(crate) fn sneaking(host: &dyn Host, player: PlayerRef) -> bool {
    let entity = player.entity();
    entity.is_shift_key_down(host).unwrap_or(false) || entity.is_crouching(host).unwrap_or(false)
}

pub(crate) fn lang(host: &dyn ClientHost, key: &str, english: &str) -> String {
    host.translate(key).unwrap_or_else(|| english.to_owned())
}

/// A Java-style seeded random from the level (vanilla's `Level.random` is only on Random hosts): the level's
/// live stream, lent for the draw (`Level.getRandom()`).
pub(crate) fn level_random<T>(host: &mut dyn ServerHost, level: LevelRef, f: impl FnOnce(&mut dyn RandomSource) -> T) -> Option<T> {
    level.with_random(host, f)
}

/// `merge_data` that keeps the menu's data slots: the fork's merge saves and reloads the block entity, and the
/// reload drops its transient `data` (a machine charged every tick showed a blank screen).
pub(crate) trait MergeKeep {
    fn merge_keep(self, host: &mut dyn ServerHost, c: Compound) -> Result<bool, BlockEntityError>;
}

impl MergeKeep for BlockEntityRef {
    fn merge_keep(self, host: &mut dyn ServerHost, c: Compound) -> Result<bool, BlockEntityError> {
        let before = self.data_slots(&*host).unwrap_or_default();
        let out = self.merge_data(host, c);
        if !before.is_empty() && self.data_slots(&*host).is_some_and(|d| d != before) {
            let _ = self.set_data_slots(host, before);
        }
        out
    }
}

/// The fork's server-only `use_on` answer on Sunrise's both-sides hook: the client defers, as it did, and a claim
/// (`Flow::Cancel`, which swung the hand on the server) is `SuccessServer`.
pub(crate) fn server_use_on(host: HostSide, f: impl FnOnce(&mut dyn ServerHost) -> Flow) -> Option<InteractionResult> {
    match host {
        HostSide::Server(host) => (f(host) == Flow::Cancel).then_some(InteractionResult::SuccessServer),
        HostSide::Client(_) => None,
    }
}

/// A slot of a screen at `position` (GUI pixels from the screen's corner), with no empty-slot icon: Sunrise's screens
/// take `ScreenSlot`s since 2d81263.
pub(crate) fn slot_at(position: [f32; 2]) -> ScreenSlot {
    ScreenSlot { position, no_item_icon: None }
}

/// Screen tooltip lines (built as strings with Minecraft's `§` codes) as the styled lines Sunrise's tooltips take, each
/// keeping its text's own colour.
pub(crate) fn push_legacy_lines(out: &mut Vec<(Text, u32)>, lines: Vec<String>) {
    out.extend(lines.iter().map(|l| (legacy_text(l), u32::MAX)));
}

/// A line with `§` colour and style codes (colours, obfuscated, bold, strikethrough, underline, italic, reset) as
/// styled text.
pub(crate) fn legacy_text(line: &str) -> Text {
    if !line.contains('§') {
        return Text::literal(line);
    }
    let mut root = Text::literal("");
    let mut style = mod_api::text::TextStyle::default();
    let mut parts = line.split('§');
    if let Some(first) = parts.next()
        && !first.is_empty()
    {
        root = root.append(Text::literal(first));
    }
    for part in parts {
        let mut chars = part.chars();
        let Some(code) = chars.next() else { continue };
        let colour = match code.to_ascii_lowercase() {
            '0' => Some("black"),
            '1' => Some("dark_blue"),
            '2' => Some("dark_green"),
            '3' => Some("dark_aqua"),
            '4' => Some("dark_red"),
            '5' => Some("dark_purple"),
            '6' => Some("gold"),
            '7' => Some("gray"),
            '8' => Some("dark_gray"),
            '9' => Some("blue"),
            'a' => Some("green"),
            'b' => Some("aqua"),
            'c' => Some("red"),
            'd' => Some("light_purple"),
            'e' => Some("yellow"),
            'f' => Some("white"),
            _ => None,
        };
        match (colour, code.to_ascii_lowercase()) {
            (Some(c), _) => {
                style = mod_api::text::TextStyle::default();
                style.color = Some(c.to_owned());
            }
            (None, 'k') => style.obfuscated = Some(true),
            (None, 'l') => style.bold = Some(true),
            (None, 'm') => style.strikethrough = Some(true),
            (None, 'n') => style.underlined = Some(true),
            (None, 'o') => style.italic = Some(true),
            (None, 'r') => style = mod_api::text::TextStyle::default(),
            _ => {}
        }
        let rest: String = chars.collect();
        if !rest.is_empty() {
            root = root.append(Text::literal(rest).with_style(style.clone()));
        }
    }
    root
}

// ---- The block entity tick, as the ported logic runs it

/// `block_entity_tick` on a copy: the ticking block entity's saved compound, slots and menu data are copied out,
/// `tick` runs on the copy with the server host (as the hook's detached payload did before the tick view), and what
/// it changed is written back to the block entity in place. Only the fields, slots and data slots the tick changed
/// are written (one the world changed meanwhile through the host keeps that change); data slots keep their count,
/// as the game took a tick's values and not a new length. Saved changes mark the chunk (`setChanged`), as the
/// payload's write-back did.
///
/// `hz_t` (the block entity's tick counter for every-N-ticks work) is the level's game time, put into both copies so
/// it never counts as a change: an idle block entity then writes nothing back and isn't marked changed each tick.
pub(crate) fn tick_copy(event: &mut BlockEntityTickEvent<'_>, tick: impl FnOnce(&mut dyn ServerHost, Pos, &mut mod_api::item::containers::ModBlockEntityFields)) {
    scope_copy_clock(&mut event.subject, true, tick);
}

/// A block entity's saved compound, slots and menu data, copied from a read-only view.
pub(crate) fn view_fields(view: &mod_api::BlockEntityDataView<'_>) -> mod_api::item::containers::ModBlockEntityFields {
    mod_api::item::containers::ModBlockEntityFields {
        nbt: view.nbt().clone(),
        items: (0..view.item_slots() as u32).map(|i| view.copy_item_slot(i)).collect(),
        data: view.data_slots().to_vec(),
    }
}

/// `tick_copy` for any hook that hands a [`BlockEntityScope`] (menu buttons, shift-clicks): `f` works on a copy of
/// the entity's fields with the server host, and what it changed is written back. `None` if the entity is gone.
pub(crate) fn scope_copy<R>(subject: &mut mod_api::BlockEntityScope<'_>, f: impl FnOnce(&mut dyn ServerHost, Pos, &mut mod_api::item::containers::ModBlockEntityFields) -> R) -> Option<R> {
    scope_copy_clock(subject, false, f)
}

fn scope_copy_clock<R>(subject: &mut mod_api::BlockEntityScope<'_>, clock: bool, f: impl FnOnce(&mut dyn ServerHost, Pos, &mut mod_api::item::containers::ModBlockEntityFields) -> R) -> Option<R> {
    let (pos, handle, mut before) = subject.with_view(|view| {
        let items = (0..view.item_slots() as u32).map(|i| view.item_slot(i).and_then(|s| s.to_owned())).collect();
        let fields = mod_api::item::containers::ModBlockEntityFields { nbt: view.nbt().clone(), items, data: view.data_slots().to_vec() };
        (view.position(), view.handle(), fields)
    })?;
    if clock {
        let host = subject.host();
        let t = here(&*host).and_then(|l| l.game_time(&*host)).unwrap_or(0);
        si(&mut before.nbt, "hz_t", t as i32);
    }
    let mut after = before.clone();
    let out = f(subject.host(), pos, &mut after);
    if after == before {
        return Some(out);
    }
    let saved = subject
        .with_view(|mut view| {
            let mut saved = false;
            for (k, v) in after.nbt.iter() {
                if before.nbt.get(k) != Some(v) {
                    saved |= view.set_nbt(k.clone(), Some(v.clone()));
                }
            }
            for k in before.nbt.keys() {
                if !after.nbt.contains_key(k) {
                    saved |= view.set_nbt(k.clone(), None);
                }
            }
            for (i, s) in after.items.iter().enumerate() {
                if before.items.get(i) != Some(s) {
                    saved |= matches!(view.set_item_slot(i as u32, s.clone()), Ok(true));
                }
            }
            for (i, v) in after.data.iter().enumerate().take(before.data.len()) {
                if before.data[i] != *v {
                    view.set_data_slot(i as u32, *v);
                }
            }
            saved
        })
        .unwrap_or(false);
    if saved {
        let _ = handle.set_changed(subject.host());
    }
    Some(out)
}

/// The host's current level (the dimension a hook runs in).
pub(crate) fn here(host: &dyn Host) -> Option<LevelRef> {
    host.level(host.dimension())
}

/// One block-state property at `pos` in the current level (`state.setValue`, flags 3: neighbours and clients), as the
/// API's former `ServerHost::set_block_property` did. Whether it was written.
pub(crate) fn set_prop(host: &mut dyn ServerHost, pos: Pos, key: &str, value: &str) -> bool {
    here(&*host).is_some_and(|level| set_prop_in(host, level, pos, key, value))
}

/// [`set_prop`] in a named level.
pub(crate) fn set_prop_in(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, key: &str, value: &str) -> bool {
    matches!(level.set_block_property(host, pos, key, value, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS), Ok(true))
}

/// Sends the block entity at `pos` in the current level to its clients (the former `ServerHost::block_entity_sync`).
pub(crate) fn sync_at(host: &mut dyn ServerHost, pos: Pos) {
    if let Some(level) = here(&*host) {
        sync_in(host, level, pos);
    }
}

/// [`sync_at`] in a named level.
pub(crate) fn sync_in(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    if let Some(be) = host.block_entity(level, pos) {
        let _ = be.sync(host);
    }
}
