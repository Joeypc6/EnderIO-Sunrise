//! Ender IO 5.3.72 (CC0, the Ender IO team) for the arismoko/horizon fork's mod API: Hooks and Parts only (no mixins,
//! no `[[inject]]`), so it builds against the fork's prebuilt SDK.
//!
//! Where things run:
//! - the machines (`machine`, `machines2`) and capacitor banks (`bank`) tick on the server and meet the world through
//!   the fork's ITEMS, ENERGY and FLUIDS capabilities, so every fork mod's pipes, cables and machines reach them;
//! - the conduits (`conduits`) move items, fluids and energy only through those capabilities, and redstone through
//!   the block signal parts;
//! - the screens (`ui`, `conduits::screen`) are drawn and clicked on the client from the menus' data; the server
//!   checks and applies every button (`menu_button`).
//!
//! The blocks, items, fluids and recipes are content (`assets/`, `data/`, written by tools/make_fork_content.py).

#![allow(dead_code)]

mod automation;
mod bank;
mod charges;
mod commands;
mod commands_menu;
mod crafter;
mod config;
mod conduits;
mod darksteel;
mod enchants;
mod farm;
mod fog;
mod gauge;
mod grave;
mod infinity;
mod inv_charger;
mod invpanel;
mod keys;
mod lights;
mod loot;
mod magnet;
mod machine;
mod machines2;
mod mobs;
mod obelisk;
mod paint;
mod particles;
mod power;
mod reservoir;
mod skull;
mod solar;
mod tank_render;
mod transceiver;
mod recipes;
mod redstone;
mod wireless;
mod world_fx;
#[cfg(feature = "jei")]
mod jei_cats;
mod layers;
mod tooltips;
mod top;
mod transfer;
mod travel;
mod ui;
mod util;
mod vacuum;
mod xp_rod;
mod probe;
mod loot_caps;
mod glass;
mod yeta;
mod niard;
mod machine_render;
mod bank_display;
mod tic;

use crate::bank::{BANK_TIERS, bank};
use crate::machine::*;
use crate::util::*;
use conduits::hooks as ch;
use mod_api::*;

#[derive(Default)]
pub(crate) struct Mod;

/// The machines' Part: their blocks and block entities.
pub(crate) struct Machine;
/// The enhanced machines' top block (BlockMachineExtension).
pub(crate) struct Top;
/// The capacitor banks' Part.
pub(crate) struct Bank;
/// The menus' slot rules.
pub(crate) struct Menus;
/// The machine and bank items: what they carry onto the block they place.
pub(crate) struct MachineItem;

const WRENCH: &str = "enderio:yeta_wrench";

/// The machines' recipe types, every `type` of the data's recipe files outside `minecraft:` (read with `recipes_of_type` or the
/// mod's own loaders): Sunrise refuses a recipe file whose serializer no mod registered, so `register` declares each
/// type and its serializer (the same id). `recipe_type_tests` checks the list against `data/*/recipe`.
pub(crate) const RECIPE_TYPES: &[&str] = &[
    "enderio:alloy_smelting", "enderio:capacitor", "enderio:combustion_coolant", "enderio:combustion_fuel",
    "enderio:enchanting", "enderio:fermenting", "enderio:grinding_ball", "enderio:sag_milling", "enderio:slicing",
    "enderio:soul_binding", "enderio:spawner_entity", "enderio:tanking",
];

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, cx: &RegistrationContext) {
        tic::register(cx);
        for kind in RECIPE_TYPES {
            r.register_recipe_type(kind);
            r.register_raw_recipe_serializer(kind, kind);
        }
        let ids: Vec<&str> = MACHINES.iter().map(|m| m.id).collect();
        let machines = r.block_entity_type("machine").blocks(&ids).build();
        r.block_entity_part(&machines, Machine).expect("enderio:machine is a native block entity type");
        r.block_entity_capability_before_game(&ITEMS, &machines, |_, at, _, _, offer| offer.offer(|| Box::new(MachineItems(at))));
        r.block_entity_capability_before_game(&ENERGY, &machines, |_, at, _, _, offer| offer.offer(|| Box::new(MachineEnergy(at))));
        let banks: Vec<&str> = BANK_TIERS.iter().map(|t| t.id).collect();
        let bank_type = r.block_entity_type("capacitor_bank").blocks(&banks).build();
        r.block_entity_part(&bank_type, Bank).expect("enderio:capacitor_bank is a native block entity type");
        r.block_entity_capability_before_game(&ENERGY, &bank_type, |_, at, _, _, offer| offer.offer(|| Box::new(bank::BankEnergy(at))));
        for top in TOPS {
            let k = r.block_key(top);
            r.block_part(k, Top);
        }
        for id in ids.iter().chain(banks.iter()) {
            // (The inventory panel's menu part and screen are its module's own.)
            if !invpanel::own_menu(id) {
                r.menu_part(id, Menus);
                // Each machine's and bank's menu type is its block's id; the client builds its screen.
                let _ = r.register_menu_screen(id, std::sync::Arc::new(ui::menu_screen));
            }
            let k = r.item_key(id);
            r.item_part(k, MachineItem);
        }
        for t in BANK_TIERS.iter().filter(|t| !t.creative) {
            r.item_capability(&ITEM_ENERGY, t.id, move |_, place: &ItemPlace| Some(Box::new(bank::BankItemEnergy(place.clone(), t))));
        }
        // The containers the old `block_entity_container` hook answered, by block (each answer was fixed per block).
        for m in MACHINES.iter() {
            let k = r.block_key(m.id);
            r.block_container(&k, container(m));
        }
        for t in BANK_TIERS.iter() {
            // ContainerCapBank has no slots; a menu needs one, kept off the screen and closed to items.
            let k = r.block_key(t.id);
            r.block_container(
                &k,
                ModContainer { slots: 1, faces: std::array::from_fn(|_| Vec::new()), inputs: Vec::new(), outputs: Vec::new(), insert_rules: Vec::new(), menu: Some(t.id.to_owned()) },
            );
        }
        ch::declare(r);
        machines2::register(r);
        power::register(r);
        solar::register(r);
        reservoir::register(r);
        gauge::register(r);
        obelisk::register(r);
        charges::register(r);
        grave::register(r);
        xp_rod::register(r);
        paint::register(r);
        redstone::register(r);
        lights::register(r);
        wireless::register_parts(r);
        inv_charger::register(r);
        fog::register(r);
        transceiver::register(r);
        invpanel::register(r);
        conduits::register(r);
        enchants::register(r);
        particles::register(r);
        commands_menu::register_payload(r);
        probe::register(r);
        config::register_payload(r);
        keys::register(r);
        travel::register(r);
        automation::register(r);
        darksteel::register(r);
        world_fx::register(r);
        infinity::register(r);
        magnet::register(r);
        layers::register(r);
        skull::register(r);
        loot::register(r);
        glass::register(r);
        yeta::register(r);
    }

    /// `/enderio`: the commands menu, and Ender IO's `/enderio config ...` (CommandConfig, `commands.rs`).
    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(commands_menu::command());
        commands::register(event);
    }

    fn level_tick_post(&self, host: HostSide, event: &mut LevelTickPostEvent) {
        if let HostSide::Server(h) = host {
            bank::level_tick(h, event.level);
            transceiver::level_tick_post(h, event.level);
            mobs::level_tick(h, event.level);
            ch::level_tick_post(HostSide::Server(h), event);
        } else {
            ch::level_tick_post(host, event);
        }
    }

    fn standalone_models(&self, _cx: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        reservoir::standalone_models(event);
        machine_render::standalone_models(event);
    }

    fn model_baking_completed(&self, host: &mut dyn ClientHost, _event: &mut ModelBakingCompletedEvent) {
        reservoir::resolve_models(host);
        machine_render::resolve_models(host);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        transceiver::server_tick(host, event);
        queued_changes(host);
        power::server_tick(host);
        farm::server_tick(host);
        left_drops(host);
        tank_render::send(host);
        machine_render::send(host);
        enchants::server_tick(host);
        fog::server_tick(host);
        travel::server_tick(host);
        obelisk::server_tick(host);
        vacuum::server_tick(host);
        darksteel::server_tick(host);
        charges::server_tick(host);
        invpanel::server_tick(host);
        world_fx::server_tick(host);
        infinity::server_tick(host);
        loot::server_tick();
        if std::env::var_os("EIO_DEBUG_DATA").is_some()
            && let Some(level) = level_of(&*host)
            && level.game_time(&*host).unwrap_or(0) % 100 == 0
        {
            for (u, p) in with_state(|s| s.open.clone()) {
                let slots = host.block_entity(level, p).and_then(|b| b.data_slots(&*host));
                let menu = host.player(u).and_then(|pl| pl.container_menu(&*host)).is_some();
                eprintln!("[eio] open {p:?} menu {menu} world data {:?}", slots.map(|d| d[..12.min(d.len())].to_vec()));
            }
        }
    }

    fn living_damage_post(&self, _level: &mut dyn HitHost, event: &mut LivingDamagePostEvent<'_>) {
        enchants::damage_post(event);
    }

    /// The powered spawner's mobs stay while they are young (BlockPoweredSpawner.onLivingUpdate).
    fn mob_despawn(&self, host: &dyn Host, event: &mut MobDespawnEvent<'_>) {
        mobs::mob_despawn(host, event);
    }

    fn get_equipment_drop_chance(&self, host: &mut dyn ServerHost, event: &mut GetEquipmentDropChanceEvent<'_>) {
        mobs::drop_chance(host, event);
    }

    /// The loot capacitors a chest is filled with get their data (LootSelector, `enderio:set_capacitor`).
    fn container_loot_filled(&self, _level: &dyn LevelHost, event: &mut ContainerLootFilledEvent<'_, '_>) {
        loot_caps::container_filled(event);
    }

    /// A powered spawner and a broken spawner in an anvil (BlockPoweredSpawner.handleAnvilEvent).
    fn anvil_update(&self, host: HostSide, event: &mut AnvilUpdateEvent<'_>) -> Flow {
        darksteel::anvil_update(event);
        mobs::anvil_update(host, event);
        // Two loot capacitors of the same kind (AnvilCapacitorRecipe).
        loot_caps::anvil_update(event);
        Flow::Continue
    }

    /// The screens' layouts the server decides (the spawner's mode, the creative spawner's admin view).
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        // SwordHandler.onEntityDrop (heads, pearls), then DirectUpgrade's drops into the inventory.
        darksteel::tools::living_drops(host, event);
        enchants::drops(event);
        fog::drops(host, event);
        // SwordHandler.onEntityDrop: the heads.
        skull::drops(host, event);
        // HandlerSoulBound.onPlayerDeathLate: after the soulbound items, the death urn's grave.
        grave::drops(host, event);
        Flow::Continue
    }

    /// BlockColdFire.onClick: a left click puts out the cold fire on the face that was hit.
    fn left_click_block(&self, host: &mut dyn ServerHost, event: &mut LeftClickBlockEvent) -> Flow {
        redstone::left_click(host, event);
        invpanel::left_click(host, event);
        Flow::Continue
    }

    fn mob_spawn_position_check(&self, host: &dyn Host, event: &mut MobSpawnPositionCheckEvent<'_>) {
        obelisk::spawn_check(host, event);
    }

    fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow {
        obelisk::joined(&*host, event);
        charges::joined(&*host, event);
        darksteel::tools::arrow_joined(host, event);
        Flow::Continue
    }

    fn ender_entity_teleport(&self, _context: &dyn LoopContext, event: &mut EnderEntityTeleportEvent<'_>) -> Flow {
        // SwordHandler.onEnderTeleport: a powered Dark Steel sword's hit keeps the enderman there.
        if darksteel::tools::ender_teleport(event) {
            return Flow::Cancel;
        }
        obelisk::ender_teleport(event)
    }

    /// The Dark Steel bows' draw time and force (ItemDarkSteelBow.onPlayerStoppedUsing).
    fn arrow_loose(&self, host: &mut dyn ServerHost, event: &mut ArrowLooseEvent<'_>) -> Flow {
        ensure_ids(&*host);
        darksteel::tools::arrow_loose(host, event);
        Flow::Continue
    }

    fn item_consumption_teleport(&self, host: &mut dyn ServerHost, event: &mut ItemConsumptionTeleportEvent<'_>) -> Flow {
        obelisk::chorus_teleport(&*host, event)
    }

    fn ender_pearl_teleport(&self, host: &mut dyn ServerHost, event: &mut EnderPearlTeleportEvent<'_>) -> Flow {
        obelisk::pearl_teleport(&*host, event)
    }

    fn tnt_primed(&self, host: &mut dyn ServerHost, event: &mut TntPrimedEvent) -> Flow {
        charges::primed(host, event);
        Flow::Continue
    }

    fn explosion_start(&self, host: &mut dyn ServerHost, event: &mut ExplosionStartEvent<'_>) -> Flow {
        charges::explosion(host, event)
    }

    /// WirelessChargerController.onPlayerTick: the wireless chargers in reach charge the player's items.
    /// Fused glass: the monster / animal class of each entity, by id, for the passing rules (both sides).
    fn entity_tick_pre(&self, host: HostSide, event: &mut EntityTickPreEvent<'_>) -> Flow {
        match host {
            HostSide::Server(h) => glass::entity_tick(&*h, event.entity, event.kind),
            HostSide::Client(h) => glass::entity_tick(&*h, event.entity, event.kind),
        }
        Flow::Continue
    }

    fn player_tick_post(&self, host: HostSide, event: &mut PlayerTickPostEvent) {
        if let HostSide::Server(host) = host {
            wireless::player_tick(host, event.player);
            magnet::player_tick(host, event.player);
            layers::player_tick(host, event.player);
            darksteel::player_tick_post(HostSide::Server(host), event.player);
        }
    }

    /// DarkSteelController.onPlayerTick's client half: the local player's glider and multi-jump.
    fn player_tick_pre(&self, host: HostSide, event: &mut PlayerTickPreEvent) {
        darksteel::player_tick_pre(host, event.player);
    }

    /// The Dark Steel armour's materials and the upgrades' modifiers (getAttributeModifiers).
    fn item_attribute_modifier(&self, event: &mut ItemAttributeModifierEvent<'_>) {
        if darksteel::item(key_id(event.stack.item())).is_none() {
            return;
        }
        if let Some(stack) = event.stack.project() {
            darksteel::attribute_modifiers(&stack, event.modifiers);
        }
    }

    /// DarkSteelController.onFall: powered boots take the fall.
    fn living_fall(&self, context: &dyn LoopContext, event: &mut LivingFallEvent<'_>) -> Flow {
        darksteel::armor::living_fall(context, event)
    }

    /// ItemDarkSteelArmor.getProperties: End Steel's extra protection.
    fn living_incoming_damage(&self, _level: &mut dyn HitHost, event: &mut LivingIncomingDamageEvent<'_>) -> Flow {
        darksteel::armor::incoming_damage(event);
        Flow::Continue
    }

    /// PaddingHandler and SoundDetector.
    fn play_sound(&self, host: &mut dyn ClientHost, event: &mut PlaySoundEvent<'_>) {
        darksteel::armor::play_sound(host, event);
    }

    /// The player layers: the glider wings, the helmet's solar panel and paint, the worn magnet (`layers.rs`).
    fn register_entity_layers(&self, _context: &RegistrationContext, event: &mut RegisterEntityLayersEvent<'_>) {
        layers::register_layers(event);
    }

    /// The Dark Steel bows' `pull` on their own draw time.
    fn register_range_select_item_model_property(&self, _context: &RegistrationContext, event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>) {
        if let Ok(id) = Identifier::parse("enderio:bow_pull") {
            event.register(id, |_config| Ok(|_host: &dyn ClientHost, input: &ItemModelPropertyInput<'_>| darksteel::tools::bow_pull(input)));
        }
    }

    /// GenericUpgradeRecipe: an upgraded machine keeps the lesser one's data.
    fn item_crafted(&self, host: &mut dyn ServerHost, event: &mut ItemCraftedEvent<'_>) {
        ensure_ids(&*host);
        darksteel::item_crafted(host, event);
    }

    /// SpeedController.handleFovUpdate.
    fn compute_fov_modifier(&self, host: &dyn ClientHost, event: &mut ComputeFovModifierEvent) {
        darksteel::armor::fov(host, event);
        darksteel::tools::bow_fov(host, event);
    }

    /// StateController.onLogin / onRespawn / onChangedDimension.
    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        // The server's synced config values first, then the Dark Steel state.
        config::logged_in(host, event);
        if let Some(p) = host.player(event.player) {
            darksteel::player_joined(host, p);
            layers::player_joined(host, p);
        }
    }

    fn player_changed_dimension(&self, host: &mut dyn ServerHost, event: &mut PlayerChangedDimensionEvent<'_>) {
        if let Some(p) = host.player(event.player) {
            darksteel::player_joined(host, p);
            layers::player_joined(host, p);
        }
    }

    /// ItemInventoryCharger.getSubItems: the inventory chargers with their Empowered upgrades.
    fn build_creative_mode_tab_contents(&self, host: HostSide, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
        match host {
            HostSide::Server(h) => {
                inv_charger::creative_tab(&*h, event);
                darksteel::creative_tab(&*h, event);
                magnet::creative_tab(&*h, event);
                loot::creative_tab(&*h, event);
                conduits::me::creative_tab(&*h, event);
                tic::creative_tab(&*h, event);
                // BlockPoweredSpawner.getSubBlocks: Java's sample spawners.
                mobs::creative_tab(&*h, event);
            }
            HostSide::Client(h) => {
                inv_charger::creative_tab(&*h, event);
                darksteel::creative_tab(&*h, event);
                magnet::creative_tab(&*h, event);
                loot::creative_tab(&*h, event);
                conduits::me::creative_tab(&*h, event);
                tic::creative_tab(&*h, event);
                // BlockPoweredSpawner.getSubBlocks: Java's sample spawners.
                mobs::creative_tab(&*h, event);
            }
        }
    }

    fn player_respawned(&self, host: &mut dyn ServerHost, event: &mut PlayerRespawnedEvent<'_>) {
        enchants::respawned(event.player);
        if let Some(p) = host.player(event.player) {
            darksteel::player_joined(host, p);
            layers::player_joined(host, p);
        }
    }

    /// ServerChannelRegister and TransceiverRegistry start empty for the next world.
    fn server_stopped(&self, _host: &mut dyn ServerHost, _event: &mut ServerStoppedEvent) {
        transceiver::reset();
    }

    fn server_starting(&self, host: &mut dyn ServerHost, _event: &mut ServerStartingEvent) {
        config::load(&*host);
        top::register(&*host);
        tic::register_api(&*host);
    }

    fn client_player_logging_out(&self, _host: &mut dyn ClientHost, _event: &mut ClientPlayerLoggingOutEvent) {
        config::clear_synced();
    }

    /// The server's synced config values go to each player who joins.
    fn client_setup(&self, context: &mut dyn ClientSetupContext, _event: &mut ClientSetupEvent) {
        top::register_setup(&*context);
        tic::register_api_setup(&*context);
    }

    fn client_player_logging_in(&self, host: &mut dyn ClientHost, _event: &mut ClientPlayerLoggingInEvent) {
        // The client's own files (a server's synced values replace the `.sync()` ones when its payload arrives).
        config::load(&*host);
    }

    #[cfg(feature = "jei")]
    #[subscribe]
    fn register_jei_plugins(&self, host: &mut dyn ClientHost, event: &mut jei::RegisterJeiPluginsEvent) {
        event.register(std::sync::Arc::new(jei_cats::Plugin::new(&*host)));
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        // ItemYetaWrench.onBlockStartBreak: a creative sneak with the wrench opens a bundle's settings instead.
        if yeta::creative_break(host, event.pos) == Flow::Cancel {
            return Flow::Cancel;
        }
        ensure_ids(&*host);
        darksteel::tools::break_block(host, event);
        if ch::break_block(host, event) == Flow::Cancel {
            return Flow::Cancel;
        }
        if grave::unbreakable(&*host, event.pos) {
            return Flow::Cancel;
        }
        invpanel::chest::breaking(host, event.pos);
        loot::spawner_break(host, event);
        breaking(host, event.pos);
        Flow::Continue
    }

    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        paint::block_drops(level, event);
        invpanel::chest::block_drops(level, event);
        reservoir::block_drops(level, event);
        wireless::block_drops(level, event);
        darksteel::screen::block_drops(level, event);
        darksteel::tools::block_drops(level, event);
        loot::spawner_drops(level, event);
        let pos = pa(event.pos);
        let dim = event.dimension.key().id().to_owned();
        let Some(block) = level.state_block(event.state).map(str::to_owned) else { return Flow::Continue };
        if bottom_of(&block).is_some() {
            event.drops.clear();
            return Flow::Continue;
        }
        if mach(&block).is_none() && bank(&block).is_none() {
            return Flow::Continue;
        }
        let key = item_key(&block);
        let index = event.drops.iter().position(|d| d.stack().is_some_and(|s| Some(s.item()) == key));
        // The stack made when the break began (the block entity with its items, taken out so nothing spills).
        let Some(made) = with_state(|s| s.made.remove(&(dim.clone(), pos))) else {
            // Not a player's break (an explosion, `/setblock … destroy`): the loot kept the block item or not
            // (survives_explosion: 1 / size). If it did, the item with the contents and settings drops once the block
            // entity has left (pre_remove_side_effects, then the server tick); else they are lost, as in Java.
            if let Some(i) = index {
                event.drops.remove(i);
                with_state(|s| s.survived.insert(pos, dim));
            }
            return Flow::Continue;
        };
        let drop = ItemDrop::new(made, centre(pos), [0.0; 3], 10);
        match index {
            Some(i) => {
                let _ = event.drops.replace(i, drop);
            }
            None => {
                let _ = event.drops.push(drop);
            }
        }
        Flow::Continue
    }

    fn entity_place(&self, host: &mut dyn ServerHost, event: &mut EntityPlaceEvent) -> Flow {
        paint::entity_place(host, event);
        reservoir::entity_place(host, event);
        wireless::entity_place(host, event);
        invpanel::chest::entity_place(host, event);
        let pos = pa(event.pos);
        let Some(state) = host.block_state_string(event.state) else { return Flow::Continue };
        let block = state.split('[').next().unwrap_or("").to_owned();
        if mach(&block).is_none() && bank(&block).is_none() {
            return Flow::Continue;
        }
        let dim = host.dimension().to_owned();
        let now = here(&*host).and_then(|l| l.game_time(&*host));
        world_fx::machine_touched(&dim, pos, &block, now);
        let placer = event.placer.and_then(|e| e.uuid(host));
        with_state(|s| {
            if let Some((stack, yaw)) = placer.and_then(|p| s.placing_item.remove(&p)) {
                s.placing.insert((dim.clone(), pos), (stack, yaw));
            }
            if let Some(top) = top_of(&block) {
                s.placements.push((dim.clone(), [pos[0], pos[1] + 1, pos[2]], top.to_owned()));
            }
        });
        mark_around(&dim, pos);
        Flow::Continue
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, event: &mut ClientTickPostEvent) {
        let queued = ui::with_ui(|u| std::mem::take(&mut u.queued));
        for id in queued {
            ui::send_button(host, id);
        }
        travel::client_tick_post(host);
        keys::client_tick(host);
        transceiver::client_tick(host);
        invpanel::client::client_tick(host);
        darksteel::client_tick_post(host);
        ch::client_tick_post(host, event)
    }

    /// FovZoomHandler: the zoom keys' level on the field of view.
    fn compute_fov(&self, _host: &dyn ClientHost, event: &mut ComputeFovEvent) {
        keys::compute_fov(event);
    }

    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        ch::mouse_scrolling(host, event)
    }

    fn screen_mouse_scrolled_pre(&self, host: &mut dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if invpanel::client::scrolled(host, event.screen, event.scroll[1]) {
            return Flow::Cancel;
        }
        if ui::scrolled(event.screen, event.scroll) || travel::screens::scrolled(event.screen, event.scroll, host) {
            return Flow::Cancel;
        }
        ch::screen_mouse_scrolled_pre(host, event)
    }

    fn screen_mouse_dragged_pre(&self, host: &mut dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if ui::dragged(host, event.screen, event.delta) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_button_released_pre(&self, _host: &mut dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if ui::released(event.screen) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_key_pressed_pre(&self, _host: &mut dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if travel::screens::key(event.screen, event.key) || ui::key(event.screen, event.key) || darksteel::screen::key(event.screen, event.key) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_char_typed_pre(&self, _host: &mut dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if travel::screens::char_typed(event.screen, event.c) || ui::char_typed(event.screen, event.c) || darksteel::screen::char_typed(event.screen, event.c) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_button_pressed_pre(&self, _host: &mut dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if travel::screens::mouse_pressed(event) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        travel::screens::render_post(host, event);
    }

    fn movement_input_update(&self, host: &dyn ClientHost, event: &mut MovementInputUpdateEvent<'_>) {
        travel::movement_input_update(host, event);
    }

    fn living_entity_use_item_finish(&self, host: HostSide, event: &mut LivingEntityUseItemFinishEvent<'_>) {
        if let HostSide::Server(h) = host {
            loot::eaten(h, event.entity, event.stack);
            travel::living_entity_use_item_finish(HostSide::Server(h), event);
        } else {
            travel::living_entity_use_item_finish(host, event);
        }
    }

    /// The fluids' scheduled ticks (rocket fuel, vapor of levity, fire water on bedrock: world_fx.rs).
    fn fluid_tick(&self, level: &dyn LevelHost, event: &mut FluidTickEvent<'_>) -> Flow {
        world_fx::fluid_tick(level, event);
        Flow::Continue
    }

    /// The dark steel ladder's climb (world_fx.rs).
    fn living_travel(&self, context: &dyn LoopContext, event: &mut LivingTravelEvent<'_>) -> Flow {
        world_fx::living_travel(context, event);
        Flow::Continue
    }

    /// Fire on bedrock (infinity.rs).
    fn neighbor_notify(&self, level: &dyn LevelHost, event: &mut NeighborNotifyEvent) -> Flow {
        infinity::neighbor_notify(level, event);
        Flow::Continue
    }

    /// The owl egg's hit (loot.rs).
    fn projectile_impact(&self, host: &mut dyn ServerHost, event: &mut ProjectileImpactEvent<'_>) -> Flow {
        loot::projectile_impact(host, event);
        Flow::Continue
    }

    /// LootManager.injectTables (loot.rs).
    fn loot_table_load(&self, _context: &dyn DataLoadContext, event: &mut LootTableLoadEvent<'_>) {
        loot::loot_table_load(event);
    }

    /// The fog under Ender IO's fluids (world_fx.rs).
    fn compute_fog_color(&self, host: &dyn ClientHost, event: &mut ComputeFogColorEvent<'_>) {
        world_fx::fog_colour(host, event);
    }

    fn menu_extra_data(&self, host: &mut dyn ServerHost, event: &mut MenuExtraDataEvent<'_>) -> Option<Vec<u8>> {
        // Each answers only for its own menus (travel: anchors, telepads, dialing devices; mobs: the spawners).
        travel::menu_extra_data(host, event).or_else(|| mobs::extra_data(host, event))
    }

    fn screen_closing(&self, host: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        travel::screens::closed(event.screen);
        darksteel::screen::closed(event.screen);
        ui::closed();
        ch::screen_closing(host, event)
    }

    fn right_click_block(&self, host: HostSide, event: &mut RightClickBlockEvent<'_>) -> Flow {
        ch::right_click_block(host, event)
    }

    fn block_highlight(&self, host: &dyn ClientHost, event: &mut BlockHighlightEvent) -> Flow {
        ch::block_highlight(host, event)
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        travel::submit_custom_geometry(host, event);
        ch::draw_selection(host, event.draw);
        mobs::draw_world(host, event.draw);
        obelisk::draw_ranges(host, event.draw);
        wireless::draw_ranges(host, event.draw);
        farm::draw_world(host, event.draw);
        darksteel::armor::draw_sounds(host, event);
        darksteel::tools::draw_aoe(host, event);
        niard::draw_ranges(host, event.draw);
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        ch::render_gui_post(host, event)
    }

    fn tags_updated(&self, context: &dyn ReloadContext, event: &mut TagsUpdatedEvent) {
        recipes::recipes_changed();
        ch::tags_updated(context, event)
    }

    fn recipes_received(&self, _host: &mut dyn ClientHost, _event: &mut RecipesReceivedEvent<'_>) {
        recipes::recipes_changed();
    }

    fn player_harvest_check(&self, host: HostSide, event: &mut PlayerHarvestCheckEvent) {
        darksteel::tools::harvest_check(host, event);
    }

    fn player_break_speed(&self, mut host: HostSide, event: &mut PlayerBreakSpeedEvent) -> Flow {
        // The Dark Steel tools' getDestroySpeed and BreakSpeed handlers.
        darksteel::tools::break_speed(host.reborrow(), event);
        ch::player_break_speed(host, event)
    }

    fn register_block_tint_sources(&self, _context: &RegistrationContext, event: &mut RegisterBlockTintSourcesEvent<'_>) {
        invpanel::panel::register_block_tints(event);
    }

    fn register_item_tint_sources(&self, _context: &RegistrationContext, event: &mut RegisterItemTintSourcesEvent<'_>) {
        invpanel::panel::register_item_tints(event);
    }

    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        // A soul vial's mob, a tank item's fluid.
        let Some(stack) = event.stack.project() else { return };
        let mut lines = Vec::new();
        machines2::tooltip(host, &stack, &mut lines);
        invpanel::remote::tooltip(host, &stack, &mut lines);
        solar::tooltip(host, &stack, &mut lines);
        travel::tooltip(host, &stack, &mut lines);
        mobs::tooltip(host, &stack, &mut lines);
        inv_charger::tooltip(host, &stack, &mut lines);
        darksteel::tooltip(host, &stack, &mut lines);
        magnet::tooltip(host, &stack, &mut lines);
        loot_caps::tooltip(host, &stack, &mut lines);
        conduits::filters::item_tooltip(host, &stack, &mut lines);
        // Java's lang tooltips (common / basic / detailed with Shift), fuels, grinding balls.
        tooltips::tooltip(host, &stack, &mut lines);
        // The bank item: LangPower.RF(stored, max).
        if let Some(t) = bank(sid(&stack)) {
            let (stored, max) = if t.creative {
                (i64::from(t.storage() / 2), i64::from(t.storage()))
            } else {
                (i64::from(bank::item_energy(&stack)), i64::from(t.storage()))
            };
            let line = format!("{} / {}", commas(stored), lang_power(host, max));
            lines.push((Text::literal(&line), u32::MAX));
        }
        for (text, colour) in lines {
            let _ = event.lines.push(text, colour);
        }
    }
}

/// The break of one of our blocks begins (a player's): the machine or bank with its items, config and energy is
/// made into its item now, and its slots are emptied so the removal spills nothing (1.12's machine blocks keep their
/// inventory on the item); `block_drops` hands that item out. An enhanced machine's two blocks go together.
fn breaking(host: &mut dyn ServerHost, pos: Pos) {
    let Some(level) = level_of(&*host) else { return };
    let dim = host.dimension().to_owned();
    let Some(block) = level.block(&*host, pos).map(|b| b.id(&*host).unwrap_or_default().to_owned()) else { return };
    if let Some(bottom) = bottom_of(&block) {
        // BlockMachineExtension: breaking the top breaks the machine, with its drop.
        let below = [pos[0], pos[1] - 1, pos[2]];
        if level.block(&*host, below).is_some_and(|b| b.id(&*host) == Some(bottom)) {
            let drop = take_drop(host, level, below, bottom);
            with_state(|s| s.removals.push((dim, below, bottom.to_owned(), drop)));
        }
        return;
    }
    if mach(&block).is_none() && bank(&block).is_none() {
        return;
    }
    if let Some(stack) = take_drop(host, level, pos, &block) {
        with_state(|s| s.made.insert((dim.clone(), pos), stack));
    }
    obelisk::removed(&dim, pos);
    vacuum::removed(&dim, pos);
    niard::removed(&dim, pos);
    if bank(&block).is_some() {
        bank::destroyed(host, level, &dim, pos);
    }
    if let Some(top) = top_of(&block) {
        with_state(|s| s.removals.push((dim.clone(), [pos[0], pos[1] + 1, pos[2]], top.to_owned(), None)));
    }
    mark_around(&dim, pos);
}

/// The block's item with its kept NBT; the block entity's slots emptied (nothing spills when it goes).
pub(crate) fn take_drop(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, block: &str) -> Option<ItemStack> {
    let entity = host.block_entity(level, pos)?;
    let nbt = entity.data(&*host)?;
    let n = mach(block).map_or(1, |m| m.slots);
    let mut f = Fields::default();
    f.nbt = nbt;
    f.items = (0..n as u32).map(|i| entity.item_slot(&*host, i).ok().flatten()).collect();
    let made = if let Some(m) = mach(block) {
        let c = recipes::caches(&*host);
        machine_drop(&*host, &c, &f, m)
    } else {
        bank(block).and_then(|t| bank::bank_drop(&f, t))
    }?;
    let _ = host.transaction(|host, tx| {
        for i in 0..n as u32 {
            let _ = entity.set_item_slot(host, tx, i, None);
        }
        Ok::<(), ()>(())
    });
    Some(made)
}

/// The machines and banks that left on a removal that was not a player's break and whose item the loot kept: the item
/// with their contents and settings (as a break makes it) at the block's centre; a bank's network is rebuilt.
fn left_drops(host: &mut dyn ServerHost) {
    let left = with_state(|s| std::mem::take(&mut s.left));
    for (dim, pos, block, f) in left {
        let Some(level) = host.level(&dim) else { continue };
        let made = if let Some(m) = mach(&block) {
            let c = recipes::caches(&*host);
            machine_drop(&*host, &c, &f, m)
        } else {
            bank(&block).and_then(|t| bank::bank_drop(&f, t))
        };
        if let Some(made) = made {
            let c = centre(pos);
            let _ = level.spawn_item(host, c[0], c[1], c[2], made, 10);
        }
        if bank(&block).is_some() {
            bank::destroyed(host, level, &dim, pos);
        }
        mark_around(&dim, pos);
    }
}

/// A machine's or bank's block entity leaving: its slots never spill (Ender IO's inventory rides on the item, and a
/// plain removal loses it, as in 1.12). One whose item the loot kept is kept for [`left_drops`].
fn machine_left(level: &dyn LevelHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
    event.effects.set_keep_contents(true);
    let pos = pa(event.pos);
    let Some(dim) = with_state(|s| s.survived.remove(&pos)) else { return };
    let Some(block) = level.state_block(event.state).map(str::to_owned) else { return };
    let e = &event.entity;
    let mut f = Fields::default();
    f.nbt = e.nbt().clone();
    f.items = (0..e.item_slots() as u32).map(|i| e.copy_item_slot(i)).collect();
    f.data = e.data_slots().to_vec();
    with_state(|s| s.left.push((dim, pos, block, f)));
}

/// The block changes queued from hooks that can't set blocks (an enhanced machine's top, a dismantle).
fn queued_changes(host: &mut dyn ServerHost) {
    let (removals, placements) = with_state(|s| (std::mem::take(&mut s.removals), std::mem::take(&mut s.placements)));
    if removals.is_empty() && placements.is_empty() {
        return;
    }
    let air = host.block_state_id("minecraft:air");
    for (dim, p, b, drop) in removals {
        let Some(level) = host.level(&dim) else { continue };
        if level.block(&*host, p).is_some_and(|k| k.id(&*host) == Some(b.as_str()))
            && let Some(air) = air
        {
            let _ = level.set_block(host, p, air, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
            if let Some(d) = drop {
                let at = centre(p);
                let _ = level.spawn_item(host, at[0], at[1], at[2], d, 10);
            }
        }
    }
    for (dim, p, b) in placements {
        let Some(level) = host.level(&dim) else { continue };
        let Some(state) = host.block_state_id(&b) else { continue };
        if level.block(&*host, p).is_some_and(|k| k.id(&*host) == Some("minecraft:air")) {
            let _ = level.set_block(host, p, state, BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS);
        }
    }
}

/// The block at `pos` in the level being ticked (a block entity's id is its type's, `enderio:machine`).
fn block_id(host: &dyn Host, pos: Pos) -> String {
    level_of(host).and_then(|l| l.block(host, pos)).map(|b| b.id(host).unwrap_or_default().to_owned()).unwrap_or_default()
}

/// The player's server-side reach of a click.
fn player_of(host: &dyn Host, uuid: u128) -> Option<(PlayerRef, LevelRef)> {
    let p = host.player(uuid)?;
    let level = p.entity().level(host)?;
    Some((p, level))
}

fn open(host: &mut dyn ServerHost, player: PlayerRef, uuid: u128, level: LevelRef, pos: Pos) -> bool {
    // BlockCreativeSpawner.openGui: no screen for a player who isn't an operator while the spawner is free.
    if !mobs::may_open(&*host, uuid, level, pos) {
        return false;
    }
    let Some(entity) = host.block_entity(level, pos) else { return false };
    // The menu's data slots are sized here (the game takes a tick's writes to the values, not a new length): a
    // machine placed this session has none yet, and its screen would stay blank.
    if entity.data_slots(&*host).is_none_or(|d| d.len() < DATA_SLOTS) {
        let _ = entity.set_data_slots(host, vec![0; DATA_SLOTS]);
    }
    with_state(|s| s.open.insert(uuid, pos));
    let opened = matches!(player.open_menu(host, entity), Ok(true));
    if opened && level.block(&*host, pos).is_some_and(|b| b.id(&*host).is_some_and(invpanel::is_panel)) {
        let dim = host.dimension().to_owned();
        invpanel::panel::opened(uuid, &dim, pos);
    }
    opened
}

/// BlockEio.onBlockActivated with an item: the wrench's face toggle and dismantle, the bank's display faces, a fluid
/// container on the tanks; anything else opens the screen.
fn use_on_ours(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let (player, level) = player_of(&*host, click.player)?;
    let pos = click.pos;
    let block = level.block(&*host, pos)?.id(&*host).unwrap_or_default().to_owned();
    let sneak = sneaking(&*host, player);
    let wrench = click.stack.is_some_and(|s| sid(s) == WRENCH);
    let f = face_of_normal(click.hit.face);
    let dim = host.dimension().to_owned();
    // The creative spawner: wrenching is an operator's.
    if wrench && !mobs::may_wrench(&*host, click.player, &block) {
        return Some(InteractionResult::Fail);
    }
    if wrench && sneak {
        // ToolUtil.breakBlockWithTool: dismantled, with its drop.
        let drop = take_drop(host, level, pos, &block);
        if bank(&block).is_some() {
            bank::destroyed(host, level, &dim, pos);
        }
        if let Some(top) = top_of(&block) {
            with_state(|s| s.removals.push((dim.clone(), [pos[0], pos[1] + 1, pos[2]], top.to_owned(), None)));
        }
        with_state(|s| s.removals.push((dim, pos, block, drop)));
        return Some(InteractionResult::Success);
    }
    if let Some(f) = f {
        if let Some(t) = bank(&block) {
            let sneak_empty = sneak && click.stack.is_none();
            if bank::click_face(host, level, pos, t, f, wrench, sneak_empty) {
                return Some(InteractionResult::Success);
            }
        }
        if wrench && let Some(m) = mach(&block) {
            let entity = host.block_entity(level, pos)?;
            let nbt = entity.data(&*host)?;
            let mut modes = face_modes(&nbt);
            modes[f] = machine_next_mode(m, f, modes[f]);
            let mut c = Compound::new();
            sia(&mut c, "faceModes", modes.to_vec());
            let _ = entity.merge_keep(host, c);
            mark_around(&dim, pos);
            sync_at(host, pos);
            return Some(InteractionResult::Success);
        }
    }
    if sneak {
        return None;
    }
    // BlockEnder.onBlockActivated: a fluid container in the hand fills or empties the tanks first.
    if let Some(m) = mach(&block)
        && (machines2::bucket_click(host, level, pos, m, click) || obelisk::bucket_click(host, level, pos, m, click) || vacuum::bucket_click(host, level, pos, m, click))
    {
        return Some(InteractionResult::Success);
    }
    open(host, player, click.player, level, pos).then_some(InteractionResult::SuccessServer)
}

#[mod_api::sunrise_part]
impl BlockPart for Machine {
    fn animate_tick(&self, host: &mut dyn ClientHost, event: &mut AnimateTickEvent<'_>) {
        particles::animate_tick(host, event);
        power::animate_tick(host, event);
    }

    /// The power monitors' engine control (BlockPowerMonitor.canProvidePower, getWeakPower, canConnectRedstone); the
    /// inventory sensor's signal (BlockInventoryPanelSensor).
    fn is_signal_source(&self, level: &dyn LevelHost, event: &mut IsSignalSourceEvent) {
        if level.state_block(event.state).is_some_and(|b| b == power::MONITOR || b == power::ADV_MONITOR || b == invpanel::SENSOR) {
            event.source = true;
        }
    }

    fn block_signal(&self, level: &dyn LevelHost, event: &mut BlockSignalEvent) {
        if level.state_block(event.state).is_some_and(|b| b == invpanel::SENSOR) {
            event.signal = invpanel::sensor::signal(event.dimension.key().id(), pa(event.pos), face_index(event.face), event.direct);
            return;
        }
        if !event.direct && level.state_block(event.state).is_some_and(|b| b == power::MONITOR || b == power::ADV_MONITOR) {
            event.signal = power::monitor_signal(event.dimension.key().id(), pa(event.pos));
        }
    }

    fn should_redstone_wire_connect_to(&self, level: &dyn LevelHost, event: &mut ShouldRedstoneWireConnectToEvent) {
        if level.state_block(event.state).is_some_and(|b| b == invpanel::SENSOR) {
            if let Some(d) = event.direction {
                event.connected = invpanel::sensor::connects(event.dimension.key().id(), pa(event.pos), face_index(d));
            }
            return;
        }
        if level.state_block(event.state).is_some_and(|b| b == power::MONITOR || b == power::ADV_MONITOR) {
            event.connected = power::monitor_engine_on(event.dimension.key().id(), pa(event.pos));
        }
    }

    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        use_on_ours(host, event.click)
    }

    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        let (player, level) = player_of(&*host, event.click.player)?;
        if sneaking(&*host, player) {
            return None;
        }
        open(host, player, event.click.player, level, event.click.pos).then_some(InteractionResult::SuccessServer)
    }

    fn state_for_placement(&self, level: LevelSide, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        // getStateForPlacement: the front towards the placer; an enhanced machine needs the block above free. The
        // client predicts from its loaded copy, as vanilla does; the server decides.
        let (LevelSide::Server(level) | LevelSide::Client(level)) = level;
        let block = level.state_block(event.state)?.to_owned();
        let m = mach(&block)?;
        if invpanel::is_panel(&block) {
            return invpanel::panel_placement(level, event);
        }
        if m.enhanced {
            let p = event.context.pos;
            let above = level.block_state([p.x, p.y + 1, p.z]);
            if above.and_then(|s| level.state_block(s)).is_some_and(|b| !matches!(b, "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air")) {
                return Some(None);
            }
        }
        // A player faces the front towards themself; a dispenser-style placement, against its direction.
        let y = match event.context.source {
            PlacementSource::Player { yaw, .. } => yaw.rem_euclid(360.0),
            PlacementSource::Directional { direction } => match direction {
                Direction::South => 0.0,
                Direction::West => 90.0,
                Direction::North => 180.0,
                _ => 270.0,
            },
            _ => 0.0,
        };
        let facing = if !(45.0..315.0).contains(&y) {
            "north"
        } else if y < 135.0 {
            "east"
        } else if y < 225.0 {
            "south"
        } else {
            "west"
        };
        level.state_with_property(event.state, "facing", facing).map(Some)
    }

    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        mark_dirty(event.dimension.key().id(), pa(event.pos));
        // AbstractMachineBlock.neighborChanged: a simple machine checks whether it falls.
        if let Some(b) = level.state_block(event.state) {
            world_fx::machine_touched(event.dimension.key().id(), pa(event.pos), b, None);
        }
    }

    /// The Niard's comparator output (BlockNiard.getComparatorInputOverride: its tank's 16ths).
    fn has_analog_output(&self, level: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        if level.state_block(event.state).is_some_and(|b| b == niard::ID) {
            event.output = true;
        }
    }

    fn analog_output(&self, level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        if level.state_block(event.state).is_some_and(|b| b == niard::ID) {
            event.output = niard::comparator_at(event.dimension.key().id(), pa(event.pos));
        }
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Machine {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        machine_left(&*level, event);
    }


    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, |host, pos, entity| {
            let Some(m) = mach(&block_id(&*host, pos)) else { return };
            let before = entity.nbt.get(&js("tank")).cloned();
            machine::tick(host, pos, m, entity);
            machine_render::after_tick(host, pos, m, entity);
            tank_render::note(host.dimension(), pos, m.kind, before.as_ref(), entity.nbt.get(&js("tank")));
        });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        tank_render::submit(host, event);
        power::submit_monitor(host, event);
        transceiver::submit(host, event);
        mobs::submit(host, event);
        obelisk::submit(host, event);
        farm::submit(event);
        machine_render::submit(host, event);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(update_tag(&view_fields(&event.entity)))
    }

    fn menu_quick_move(&self, event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        // An empty slot: nothing to move.
        let Some(stack) = event.stack.as_mut() else { return Flow::Continue };
        let (container_slots, slot) = (event.container_slots, event.slot);
        let _ = machine::take_quick_empty();
        let moved = scope_copy(&mut event.subject, |host, pos, entity| {
            mach(&block_id(&*host, pos)).is_some_and(|m| machine::quick_move(&*host, m, entity, container_slots, slot, stack))
        });
        if moved == Some(true) {
            if machine::take_quick_empty() {
                *event.stack = None;
            }
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }
}

#[mod_api::sunrise_part]
impl BlockPart for Top {
    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        top_click(host, event.click)
    }

    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        top_click(host, event.click)
    }
}

/// BlockMachineExtension.onBlockActivated: the click goes to the machine below.
fn top_click(host: &mut dyn ServerHost, click: &BlockClick<'_>) -> Option<InteractionResult> {
    let (player, level) = player_of(&*host, click.player)?;
    let pos = click.pos;
    let top = level.block(&*host, pos)?.id(&*host).unwrap_or_default().to_owned();
    let bottom = bottom_of(&top)?;
    let below = [pos[0], pos[1] - 1, pos[2]];
    if level.block(&*host, below)?.id(&*host) != Some(bottom) || sneaking(&*host, player) {
        return None;
    }
    open(host, player, click.player, level, below).then_some(InteractionResult::SuccessServer)
}

#[mod_api::sunrise_part]
impl BlockPart for Bank {
    fn use_item_on(&self, side: HostSide<'_>, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        use_on_ours(host, event.click)
    }

    fn use_without_item(&self, side: HostSide<'_>, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = side else { return None };
        let (player, level) = player_of(&*host, event.click.player)?;
        let pos = event.click.pos;
        if sneaking(&*host, player) {
            // Sneak with an empty hand on a side: the display cycle.
            let block = level.block(&*host, pos)?.id(&*host).unwrap_or_default().to_owned();
            let t = bank(&block)?;
            let f = face_of_normal(event.click.hit.face)?;
            return bank::click_face(host, level, pos, t, f, false, true).then_some(InteractionResult::Success);
        }
        open(host, player, event.click.player, level, pos).then_some(InteractionResult::SuccessServer)
    }

    fn neighbor_changed(&self, _level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        mark_dirty(event.dimension.key().id(), pa(event.pos));
    }

    fn has_analog_output(&self, _level: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, _level: &mut dyn LevelRandomHost, event: &mut AnalogOutputEvent) {
        event.output = bank::comparator_at(event.dimension.key().id(), pa(event.pos));
    }
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Bank {
    fn block_entity(&self, _level: LevelSide, _event: &mut BlockEntityEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        machine_left(&*level, event);
    }


    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        tick_copy(event, |host, pos, entity| {
            let Some(t) = bank(&block_id(&*host, pos)) else { return };
            bank::tick(host, pos, t, entity);
            bank_display::after_tick(host, pos, entity);
        });
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        bank_display::submit(host, event);
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(update_tag(&view_fields(&event.entity)))
    }

}

#[mod_api::sunrise_part]
impl MenuPart for Menus {
    fn menu_slot_rules(&self, host: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container != MenuContainer::Main {
            return;
        }
        if bank(event.menu).is_some() {
            event.may_place = false;
            // The bank's one slot is off its screen: the server keeps it closed (it hid it at the opening before).
            event.may_pickup = false;
            return;
        }
        let Some(m) = mach(event.menu) else { return };
        // The creative spawner's soul and template slots: an operator's.
        if mobs::locked_slot(host, m, event.slot, event.context) {
            event.may_place = false;
            event.may_pickup = false;
            return;
        }
        // A slot the screen has no place for (the simple SAG mill's ball slot, ...) is closed to clicks, as the
        // server's copy of the screen hid it at the opening.
        if ui::hidden(event.menu, event.slot) {
            event.may_place = false;
            event.may_pickup = false;
            return;
        }
        let (ok, most) = slot_rule(m, event.slot, event.stack);
        event.may_place = ok && menu_valid(host, m, event.slot, event.stack, event.context);
        if let Some(n) = most {
            event.max_stack = n;
        }
        // The transceiver's "Limit to single items" (getInventoryStackLimit), from its block entity.
        if transceiver::is(m)
            && let Some(n) = transceiver::menu_limit(host, event.context.pos)
        {
            event.max_stack = event.max_stack.min(n);
        }
        // The farm's seed slots (by its capacitor) and the crafter's inputs (by its buffering).
        if let Some(n) = automation::menu_limit(host, m, event.slot, event.context) {
            event.max_stack = n;
        }
    }

    /// The machines' and banks' own ids reach `menu_button` (each checks its own there), as the bundle's do.
    fn menu_button_valid(&self, _host: &dyn Host, event: &mut MenuButtonValidEvent<'_>) -> Flow {
        if event.block.is_some() { Flow::Cancel } else { Flow::Continue }
    }

    fn menu_button(&self, event: &mut MenuButtonEvent<'_>) {
        // The machines' and banks' block entities back their menus.
        if event.context.pos.is_none() {
            return;
        }
        let (player, id) = (event.context.player, event.context.id);
        let carried = &mut *event.carried;
        scope_copy(&mut event.subject, |host, pos, entity| {
            let block = block_id(&*host, pos);
            if let Some(m) = mach(&block) {
                machine::button(host, player, pos, m, entity, id, carried);
            } else if let Some(t) = bank(&block) {
                bank::button(host, pos, t, entity, id);
            }
        });
    }

    fn menu_clicked(&self, _host: &mut dyn ServerHost, event: &mut MenuClickedEvent<'_>) -> Flow {
        // The alloy smelter's output may have been taken (SlotSmelter.onTake).
        if event.slot == 3 {
            let uuid = event.uuid;
            with_state(|s| {
                if let Some(pos) = s.open.get(&uuid).copied() {
                    s.taken.push((uuid, pos));
                }
            });
        }
        Flow::Continue
    }

    /// JEI's "+" into a machine's menu (MachinesPlugin's transfer handlers): the recipe's inputs from the player's
    /// inventory into the recipe slots.
    fn menu_transfer(&self, host: &mut dyn ServerHost, event: &mut MenuTransferEvent<'_>) -> Option<RecipeTransferResult> {
        let m = mach(event.menu)?;
        let pos = event.pos?;
        if automation::ours(m) {
            return automation::transfer(host, m, event.player, pos, event.recipe, event.dry_run);
        }
        if m.kind == machine::Kind::InvPanel {
            return invpanel::panel::transfer(host, m, event.player, pos, event.recipe, event.max, event.dry_run, event.missing_cells);
        }
        transfer::machine(host, m, event.player, pos, event.recipe, event.max, event.dry_run)
    }
}

#[mod_api::sunrise_part]
impl ItemPart for MachineItem {
    fn use_on(&self, mut host: HostSide, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        // A powered spawner without a mob is not placed (PoweredBlockItem.onItemUse).
        if mobs::refuse_unbound(host.reborrow(), event.stack, event.player) {
            return Some(InteractionResult::Fail);
        }
        server_use_on(host, |host| Self::use_on_server(host, event))
    }

    /// BlockItemCapBank: with `personal.capacitorBankRenderPowerOverlayOnItem` (off by default) the bank item gets a power
    /// bar (the client's own option).
    fn item_bar(&self, _host: &dyn ClientHost, event: &mut ItemBarEvent<'_>) {
        if !config::bool(config::k::PERSONAL_CAPACITOR_BANK_RENDER_POWER_OVERLAY_ON_ITEM) {
            return;
        }
        let Some(tier) = bank::bank(sid(event.stack)).filter(|t| !t.creative) else { return };
        let (have, max) = (i64::from(bank::item_energy(event.stack)), i64::from(tier.storage().max(1)));
        *event.bar = Some((((13 * have + max / 2) / max).clamp(0, 13) as i32, 0xFF_0000));
    }
}

impl MachineItem {
    fn use_on_server(host: &mut dyn ServerHost, event: &mut UseOnEvent<'_>) -> Flow {
        // The item's kept NBT goes to the block it places (`entity_place` maps the player to the position), with the
        // player's heading (a bank's gauge face).
        let yaw = host.player(event.player).and_then(|p| p.entity().rotation(&*host)).map_or(f32::NAN, |r| r[0]);
        let stack = event.stack.clone();
        let player = event.player;
        with_state(|s| s.placing_item.insert(player, (stack, yaw)));
        Flow::Continue
    }
}

#[cfg(test)]
mod recipe_type_tests {
    /// The top-level `"type"` of a recipe file's JSON object (a small scanner: the mod has no JSON parser of its own).
    fn top_type(text: &str) -> Option<String> {
        let b = text.as_bytes();
        let (mut i, mut depth, mut key, mut expect_value) = (0usize, 0i32, None::<String>, false);
        while i < b.len() {
            match b[i] {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                b':' if depth == 1 => expect_value = true,
                b',' if depth == 1 => (expect_value, key) = (false, None),
                b'"' => {
                    let start = i + 1;
                    i += 1;
                    while b[i] != b'"' {
                        i += if b[i] == b'\\' { 2 } else { 1 };
                    }
                    let s = &text[start..i];
                    if depth == 1 {
                        if !expect_value {
                            key = Some(s.to_owned());
                        } else if key.as_deref() == Some("type") {
                            return Some(s.to_owned());
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push(p);
            }
        }
    }

    /// Every recipe file's type outside `minecraft:` is registered (else Sunrise refuses the whole recipe load).
    #[test]
    fn every_data_recipe_type_is_registered() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        let mut files = Vec::new();
        for ns in std::fs::read_dir(&data).into_iter().flatten().flatten() {
            walk(&ns.path().join("recipe"), &mut files);
        }
        assert!(!files.is_empty(), "no recipe files under {}", data.display());
        for f in files {
            // recipe/tconstruct/: Tinkers' types, behind `neoforge:mod_loaded tconstruct` (dropped before the type is
            // looked up; Tinkers registers them), checked by tic.rs's test.
            if f.components().any(|c| c.as_os_str() == "tconstruct") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            let t = top_type(text.trim_start_matches('\u{feff}')).unwrap_or_default();
            assert!(
                t.starts_with("minecraft:") || super::RECIPE_TYPES.contains(&t.as_str()),
                "{}: {t} is not registered",
                f.display()
            );
        }
    }
}
