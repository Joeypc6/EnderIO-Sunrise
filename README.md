# Ender IO for Sunrise

<img src="icon.png" alt="Ender IO" width="96">

Ender IO 5.3.72 for Minecraft 1.12.2 (the Ender IO team, CC0; see `LICENSE`, `NOTICE`) as a native mod on
[Sunrise](https://playsunrise.net)'s mod API (Minecraft Java 26.3): Hooks and Parts only, no mixins and no `[[inject]]`.
It started as a port to Horizon, Sunrise's predecessor; `GAPS-HORIZON.md` compares the two, and `STATUS.md` has
the state, what is blocked on which Sunrise API, and what is not ported yet.

- **Game build:** pinned to Sunrise Dev 2026-12-02, game commit `814d486a73389a36d02a4e5b1e04e43edd13a439`.
- **Status:** alpha. `PARITY.md` audits every feature against Java Ender IO; the project page lists the known issues.
- **Optional dependencies:** `guideme` (the W guide, `assets/enderio/ae2guide`), `jei` (Sunrise's built-in JEI: recipe categories and "+"
  into the machines), `jade` (machine and conduit lines).

## Layout

- `src/lib.rs`: hooks and the machine, top-block and bank Parts; `machine.rs` (the framework, alloy smelters, SAG
  mills, Stirling generators, side IO, the ITEMS and ENERGY handlers), `machines2.rs` (generators, vat, soul binder,
  slice'n'splice, enchanter, tanks, chargers, painter; the FLUIDS handler), `bank.rs` (capacitor bank networks),
  `recipes.rs` (capacitor scalers, recipe caches), `ui.rs` (machine and bank screens), `top.rs` (Jade lines),
  `conduits/` (bundle, energy / item / fluid / redstone conduits, filters, signal filters, facades, the bundle
  screen, probe and wrench; the ME conduit in `me.rs`, its every AE2 call in `me_ae2.rs`, through the optional
  `ae2` dependency's `ae2::api`).
- `redstone.rs` (self-resetting levers, block detectors, exit rail, cold fire and its igniter), `lights.rs` (the six lights
  and their light nodes), `fog.rs` (holy, holier and infinity fog), `wireless.rs` (the wireless chargers, their
  antennas and registry), `inv_charger.rs` (the inventory chargers).
- `assets/`, `data/`: written by `tools/make_fork_content.py` from the jar, through the upstream generator; extra files
  (JEI categories, the guide's `guide.json`) are in `tools/extra/`.
- `tests/`: the in-game test scripts.

## Sunrise APIs used

- **Energy:** machines and banks answer `ENERGY` (before the game's), machines push through their neighbours'
  `ENERGY` in transactions; energy conduits move energy only through `ENERGY`; the bank item answers `ITEM_ENERGY`;
  chargers charge any `ITEM_ENERGY` item. Every other Sunrise mod interoperates through it.
- **Items:** machines answer `ITEMS` with their face IO modes; side IO and item conduits use the neighbours' `ITEMS`.
- **Fluids:** Ender IO's ten fluids are real world fluids with buckets; tanks answer `FLUIDS`; fluid conduits and
  side IO use `FLUIDS`; containers in hand through `ITEM_FLUIDS`.
- **Redstone:** conduits read `LevelRef::signal` per face and emit through `block_signal`.
- **Menus and screens:** block-entity screens at Java's slot positions, slot rules through `MenuPart`.
- **JEI's "+" into a machine** (`src/transfer.rs`, Sunrise's `menu_transfer`, server side): JEI 1.12's
  BasicRecipeTransferHandler as MachinesPlugin registers it, for the alloy smelters (alloying, and vanilla smelting
  for the ones that smelt), SAG mills, slice'n'splice, soul binder, vat and enchanter. The recipe's n-th input goes
  into the n-th recipe slot, one item each, from the recipe slots and then the player's main inventory (rows, then
  hotbar); Shift moves as many whole sets as there are, up to the smallest recipe slot's limit. What was in the slots
  goes back into the inventory (or to the player). The check (`dry_run`) answers Missing or NoRoom as JEI's did.
  Not made: the tank, Stirling generator, wired charger, painter and weather obelisk handlers (no JEI category for
  them in this port, or no recipe the viewer can name).

- **Hardened facades:** `BlockPart::explosion_resistance` reads the bundle's facade from its block entity: 10 x the
  block's resistance with a hardened facade (BlockConduitBundle.getExplosionResistance); vanilla still applies the
  cell's fluid and a dangerous wither skull's cap. The 10 x hardness is `player_break_speed`. A bundle left on the
  old `conduit_bundle_hardened` block (the swap this port used before) moves back to `conduit_bundle`.
- **Conduit shapes:** the bundle block declares `shapes_from_block_entity`; its block entity publishes Java's
  collidable components (`BlockEntityRef::set_shapes`; a facade gives a full cube; at most 64 boxes, the rest as one
  union) whenever the conduits change, so collision and picking follow each conduit. The outline is Java's
  getSelectedBoundingBox: the default highlight is cancelled (`block_highlight`) and the component the look meets is
  drawn (`submit_custom_geometry`). The arm states stay as the declared fallback shape.

## Tinkers' Construct (data side)

`TIC.md`: thirteen molten fluids with buckets (buckets listed in the creative tab only with `tconstruct`, `src/tic.rs`), and
`data/enderio/recipe/tconstruct/` (melting, casting, alloys, material items), all behind `neoforge:mod_loaded tconstruct`; written by
`tools/make_tic_content.py`. Tool materials, traits and the molten blocks' entity effects wait for a Tinkers API.

## The redstone group (levers, detectors, lights, fogs, cold fire, exit rail)

- **Levers:** the vanilla lever with a block entity that counts the reset delay down (5, 10, 30, 60, 300 s) while it is on;
  the `_inv` ones answer `15 - signal` on every side (`block_signal`), strong and weak, as Java's do.
- **Block detectors:** the observer template with its own pulse cancelled (`tick_block`); "on" while the block in front is
  air, kept by `neighbor_changed`; weak power on every side but the front. They are painted blocks (`paint.rs`): the painter
  makes the same detector with a paint on it; a painted one draws as a plain cube of the paint (the front marker is lost).
- **Lights:** `face` is the side the light hangs on, `powered` Java's `active`; light 15 while powered (`state_light`). Electric
  and wireless ones keep 0 to 100 RF in their block entity (ENERGY, 80 a call), use 1 a tick while lit, and place up to 17
  `light_node` blocks (a block entity listing its parents); the wireless ones take from the wireless chargers
  registered in `wireless.rs`. Nodes check their parents every 5 ticks (Java: random tick).
- **Fogs:** a block entity per fog block holds the wait until its next update (Java's scheduled tick) and, for the holier fog,
  its quanta (Java: a sparse array on the chunk). Infinity fog creatures carry the scoreboard tag `enderio:infinity` and drop
  Grains of Infinity 31.4% of the time. Not ported: the custom particle (vanilla `end_rod` / `smoke` stand in), `isAir`, the
  head turn, the date-gated snowman.
- **Cold fire:** the fire template with `tick_block` cancelled; a left click on the block it burns on puts it out
  (`left_click_block`); the igniter (a tank of 1,000 mB vapor of levity answering `ITEM_FLUIDS`, 10 mB a use) places it. The
  player's edit rights (spawn protection) are not asked, and the creative tab has no full igniter.
- **Exit rail:** `minecart_pass`: a rideable cart loses its passengers and is destroyed; other carts are held to 0.05 blocks a tick.
- **Travel** (`src/travel/`): travel anchors, the telepad (a 3x3 whose blocks answer ENERGY, FLUIDS and ITEMS for
  its master), the dialing device, the Staff of Traveling, the Rod of Return, the Staff of Levity, the coordinate
  selector and location printouts. The client finds the travel blocks it has loaded (their block entities' client
  ticks), selects by look, draws the markers (`submit_custom_geometry` through walls; the item shown in
  `block_entity_submit`) and reads jump and sneak (`movement_input_update`); a travel is a payload
  (`enderio:travel`) the server checks (source, visibility, access, range, clear landing, energy, the inhibitor hook
  `travel::travel_blocked`) before it moves the player. Blinks are worked out on the server. The staff and rod
  answer ITEM_ENERGY (the chargers fill them), the rod and the levity staff ITEM_FLUIDS (fill only). Screens: the
  anchor's settings and code screens, the telepad's (and its travel settings), the dialer's, and the printout's
  (the mod's own screen).

## The Dimensional Transceiver (`transceiver.rs`)

- **Channels:** the world's register is kept in `<world>/enderio/transceiver_channels.txt` (`ServerHost::world_dir`),
  written on each change. Adds, deletes and the send / receive lists are payloads (`enderio:transceiver`) the server
  checks against the player's open transceiver menu; a private channel is always the asking player's, and each client
  is sent only the public channels and its own.
- **Transfers across levels:** Sunrise writes block entities only in the level being ticked, so a sender reads its
  receivers (slots, energy, settings, plus what is already on its way) and decides as Java does; what it sent goes in
  at the end of the receiver's level tick. Items a receiver no longer takes go back to the sender's inputs (or drop at
  it). Fluids fill a receiver's neighbours in the same transaction when the receiver is in the level in place; one in
  another level takes up to what its tick found its neighbours take, and the fluid waits in it (`hz_fin`) meanwhile.
- **Not 1:1:** the in-world portal does not fade its alpha; the fluid handler reports no tank contents.

## The mobs group (powered and creative spawners, Killer Joe)

- **Powered spawner** (`src/mobs.rs`, on the machine framework): bound to a mob by an anvil with a broken spawner (16
  levels; an unbound one isn't placed). Spawn mode: a task of 200-800 ticks (over the capacitor's speed) at the use key
  times the mob's cost (EntityDataRegistry from `data/enderio/recipe/powered_spawner/*.json`: `*`, `*boss*`, wildcards),
  then 4 tries of SpawnerLogic: no more than 6 of the mob within 4 blocks, 3 places each, the mob's box free of blocks,
  liquids and other entities. Capture mode: an empty soul vial becomes a vial of the mob (task of 500 ticks). The mode
  button reopens the screen (its slots change). The notifications are drawn over the block while it is active (the
  world's name tags, through walls). Spawned mobs carry `enderio.spawned_by_powered_spawner.<time>` and are kept from
  despawning for 120 s (`mob_despawn`: Java's persistenceRequired); a wither skeleton holds a dark steel sword one
  time in ten (drop chance 0.00001 through `get_equipment_drop_chance`).
- **Creative spawner**: unbreakable; an operator (permission level 2+) sets the soul vial and the payment template;
  others see the payment slot only and no screen while the spawner is free; every 20 ticks with the payment (every
  1200 free) 4 tries, the home zone (30 blocks, 16 mobs) set on the creatures spawned.
- **Killer Joe**: the 2,000 mB nutrient tank (pipes, buckets; starts at 1,400 mB), the weapon slot (swords, axes, the
  stick, the dark steel sword and axe; pulled out through an output face), facing where the placer looked (kept in the
  block entity: the jar has no facing). Its swing timer counts while it could act; when the weapon's cooldown (20 / its
  attack speed) is over, at the level's tick, Sunrise's fake player `[Killer Joe]` attacks the first living thing in the
  kill box (4 ahead, 2 aside, 2 up and down) with the weapon at full charge (`PlayerAction::Attack`): enchantments,
  wear, a player's drops and XP; 5 mB a hit. A Mending weapon draws the XP orbs in the hoover box (10 ahead, 10 aside)
  and mends 2 durability a point. Wireless chargers in range charge the weapon (`wireless.rs`). The weapon is drawn in
  Joe's hand with its swing, the tank as the zombie generator's.
- **Not 1:1:** the spawner tries a place by spawning the mob and taking it back if it doesn't fit, the first time a
  kind is spawned (Sunrise has no entity type size before a spawn; later tries use the size learnt). The spawned mob
  inside the spawner isn't drawn (no API to draw an entity model in a block entity's submit; `DrawContext::entity` is
  the GUI's). Forge's `canEntitySpawn` (other mods denying, `poweredSpawnerUseForgeSpawnChecks`) is not asked: Sunrise
  has no spawner-spawn check event (`mob_spawn_placement_check` is the game's own spawns'; sunrise#6042). The mob inside the
  spawner waits on sunrise#5275, a mob type's size before spawning on sunrise#6127. Killer Joe's fake player
  is out of reach for a target over 6 blocks from its eye (the game's attack check; the kill box's far corners), and
  its name doesn't carry the owner's; PvP and permission checks are the game's. The range box of the spawner doesn't
  rise with the mob's height.
- **Obelisks, vacuums, charges, death urn, experience rod** (`obelisk.rs`, `vacuum.rs`, `charges.rs`, `grave.rs`,
  `xp_rod.rs`): the obelisks and vacuums are machines (`Kind::world()`, `Profile::World`). Aversion and relocator:
  `mob_spawn_position_check` (natural and chunk spawns, never a spawner's), the relocator's catches through
  `entity_join_level`. Inhibitor: `ender_entity_teleport`, `item_consumption_teleport`, `ender_pearl_teleport`.
  Attractor: a mod goal (`EntityPart::register_goals`, AttractTask at priority 0) on the vanilla mob types; endermen it
  holds never teleport. Weather: `LevelRef::set_weather` once its firework (a vanilla rocket of 70 ticks) is gone.
  XP obelisk and XP vacuum: XP juice through `FLUIDS` (20 mB a point). Charges: the template TNT is primed by the
  game; the primed TNT at a charge's place is drawn as the charge (`block_state`) and its explosion is cancelled
  (`explosion_start`) for the charge's effect. Death urn: `living_drops` after the soulbound items. Range boxes:
  `submit_custom_geometry` quads, the client's toggle. Floating obelisk items: `block_entity_submit` with `spin`.

## The wireless group (wireless chargers and antennas, inventory chargers)

- **Wireless chargers** (`wireless.rs`): one block entity type for `wireless_charger`, `wireless_charger_antenna` and
  `wireless_charger_antenna_advanced` (200,000 µI, 10,000 a call through `ENERGY`; the antennas only from below). Each
  registers its range box in the registry on its tick (Java's `BoundingBox(pos).expand(r)`, so one block more on the
  positive sides); `player_tick_post` charges each player's armour, main inventory and off hand from the chargers in
  reach (10,000 per part per tick, items alone in their slot, through `ITEM_ENERGY`); the wireless lights take from
  them. The energy rides on the dropped item (`storedEnergyRF`).
- **The antenna multiblock:** the extension's `facing` (Java's `base`) is set on placement and kept by `update_shape`
  (another advanced antenna beside it, or air with its drop); the advanced antenna's five sides show the connector by
  `update_shape` from the extensions hanging on them, and each connector adds 128 to that side of the range. An
  empty-hand click on a charger or extension shows the range box on that client (`submit_custom_geometry`, quads);
  Jade shows the antenna's energy on an extension.
- **Inventory chargers** (`inv_charger.rs`): the Empowered upgrade's level, energy and on/off are on the stack
  (`eio_energy_upgrade`, `energy`, `enabled`); `ITEM_ENERGY` in and out; `inventory_tick` every 20 ticks charges the
  neighbour slots (simple) or the whole inventory; right click toggles (glint through
  `minecraft:enchantment_glint_override`); the creative tab has the Empowered I and full Empowered IV ones. The Dark Steel
  upgrade screen (sneak right click, `darksteel/screen.rs`) puts the upgrade on in survival.
- Not 1:1: Baubles slots (none in 26.3); the item energy bar is the vanilla horizontal one (Java's is vertical).

## The automation group (farming station, crafters)

- **Farming station** (`farm.rs`): TileFarmStation and FarmLogic on the framework, with the farmers in the registry's order
  (flowers, reeds, cactus, trees, mushrooms, melons, pumpkins, nether wart, cocoa, chorus, crops). Drops are the 26.3 loot
  tables rolled with the farmer's tool and its fake player (`[EioFarmer]`, FarmLogic's UUID) as breaker
  (`LevelRef::block_drops`); tilling and bone meal are that fake player's use of a hoe copy or the bone meal
  (`perform_action_scoped`); the boost is `block_random_tick`. Notifications ride the update tag and draw as name tags
  over the block; "Show Range" draws the area with world quads.
- **Watering:** Sunrise's water ticket has no predicate (Forge's asked canWater, 1 mB, at each farmland check), so the
  farm holds a ticket over the level below its area while it has redstone, power and water, and takes the water at the
  farmland's expected check rate (randomTickSpeed / 4096 per block a tick). Rain fills the tank by 26.3's
  precipitation chance for the column (no precipitation hook).
- **Crafters** (`crafter.rs`): the ghost grid is set by menu buttons from the server's cursor; crafting matches through
  `LevelRef::recipe_for`; JEI's "+" on `minecraft:crafting` fills the ghost grid on the server (`menu_transfer`).

## The inventory panel group (`invpanel/`, `conduits/data.rs`)

- **Data conduit:** a ninth conduit type of the bundle (`Base::Data`, Offset.NONE, its own tab in the bundle screen:
  enabled or not). Each external connection that is not DISABLED to a block with an `ITEMS` handler (no inventory panel)
  is a source of its network's database (`invpanel/db.rs`, one per network, gone with the network).
- **Database:** InventoryDatabaseServer's scan: one inventory per scan, a pause of 1 + slots / 9 ticks (at most 20) after
  it, each inventory again no sooner than 30 ticks (1 + slots / 9, at most 1,200); a slot counts only if a simulated
  extraction of it gives it back as it is (NormalInventory.scanSlot). Entries are keyed by item, damage and component
  patch; their ids stay while the database lives. Extraction goes back through each slot's handler in its own
  transaction; nothing is handed out that was not taken.
- **Inventory panel** (machine framework, `Kind::InvPanel`, its own menu part and screen): placed against the face it
  was clicked on; its back is its only face (NONE), so fluids and the return area's items pass there; the item handler
  closes while extraction is disabled (`hz_items_closed`). Power: Java's float refuelled to half a mB's worth (800 per
  mB) from its 2,000 mB Nutrient Distillation tank; 0.1 a scanned slot; an extraction costs 32 + 32 per item (Java's
  extractItems charges the per-operation cost for each item; the per-item 12 is never read). The item list goes to each
  viewer on the panel's channel (full after a reset, then the changed entries every scan and after each fetch). A
  fetch is a menu button naming the entry and the action (and before it the list's generation, so a stale list takes
  nothing); the server works out the count (a stack, half, one) and the target (cursor, first empty inventory slot).
  The crafting result is taken by a button (one to the cursor, shift: as many as the inventory takes); the refill and
  stored recipes run Java's CraftingHelper on the server. The filter text is the only client data, at most 32
  characters.
- **Inventory sensor** (`Kind::InvSensor`): every 10 ticks after a slow start of 10; weak signal 15 on every face not
  DISABLED; it uses its 2 µI/t of whatever it has (Java's ContinuousTask), so it works without power too.
- **Remotes:** bound by sneak-use on a panel (`on_item_use_first`); opening checks range, dimension, loaded, the block,
  10 ticks of energy and the opening's fluid, then opens the panel's menu (`open_menu`) and `menu_still_valid` keeps it
  open while a remote with energy is held; rfPerTick x 10 every 10 ticks. `ITEM_ENERGY` in (capacity / 100 a call),
  `ITEM_FLUIDS` in (the tier's fluid only).
- **Inventory chests:** their own block entity type; the slots are a block entity attachment (`AttachedItems`), as a
  block container holds 256 at most and they have up to 540. No screen (Java's openGui is false).
## The Dark Steel group (`src/darksteel/`)

- **Empowered energy** (`energy.rs`): one model for every Empowered item (the Dark Steel gear, the inventory chargers,
  the travel staff): Java's upgrade NBT in `minecraft:custom_data` (`enderio.darksteel.upgrade.<id>` with `level`, and
  `energy` in the Empowered one); the capacitor keys at the level plus one. ITEM_ENERGY in (and out for the chargers),
  so every charger fills them. Wear (`damage_item`) is paid in energy at the absorption ratio's chance; stacks are
  edited in place (`ItemPlace::edit`: no equip sound, no new stack).
- **Upgrades** (`mod.rs`): the 39 upgrades with Java's rules (slots, prerequisites, levels, which can be removed),
  activated with XP levels on the item; the states (speed, jump, glider...) are saved on the player
  (`enderio:flags`, NeoForge's persistent data) and sent to every client; a key's click is a payload the server checks.
- **Armour** (`armor.rs`): the material's armour and toughness (`item_attribute_modifier`, Empowered while powered);
  End Steel's extra protection (`living_incoming_damage`); falls taken by powered boots (`living_fall`, paid at the next
  tick); speed (an attribute that follows the state on the stack, its walked distance paid), step assist (the
  player's `step_height`), night vision (the server's effect), glider and multi-jump (the client's own movement, as
  Java; the jump's energy is checked and taken by the server), elytra (`minecraft:glider` on the chestplate), the
  sound locator and padding (`play_sound`), solar.
- **Tools** (`tools.rs`): the sword's Empowered bonus, its hits (enderman teleport blocked), heads and pearls; the
  pickaxe (obsidian, glass, explosive area with its outline, spoon), axe (whole trees), crook (crowns, extra drops),
  shears (areas, mobs through a fake player), bow (`arrow_loose`: the draw time; the arrow's speed), direct drops.
- **The upgrade screen** (`screen.rs`): a blockless menu whose slots are all the server's (`menu_clicked`); a tab
  change reopens it in place. The anvil tab runs vanilla's rules, then every mod's `anvil_update`
  (`PlayerRef::anvil_update`). **Armour inventory** (`storage.rs`): the same way, per piece.
- **Not 1:1:** swim speed is `water_movement_efficiency` (no SWIM_SPEED attribute in 26.3); the energy bar is the
  vanilla horizontal one; End Steel's animated armour frames (equipment textures aren't animated) are the first
  frame; the glider wings, elytra, solar panel and painted helmet layers on the player are not drawn yet (port work:
  an `EntityRenderLayer` on the player model through `register_entity_layers`); the sound locator's marker is a white quad (no textured world quad); the upgrade recipes'
  data shows on the crafted item, not in the grid's preview.
## The world group (fluids in the world, infinity, heads, electromagnet, loot)

- `world_fx.rs`: the fluids' touch effects, fire, Rocket Fuel's blasts, Vapor of Levity's frost, Nutrient feeding, Fire
  Water as lava, XP Juice's light and the fogs under the fluids; the Dark Steel Ladder (`is_ladder` + `living_travel`),
  Reinforced Obsidian (no blast, no wither, no piston), Industrial Insulation (not a sponge copy any more) and the
  simple machines that fall (a falling block carries the state; the contents ride on the side and go back in where it
  lands, or into its dropped item).
- `infinity.rs`: fire on bedrock (`neighbor_notify`, 260 ticks) and Fire Water on bedrock roll `enderio:infinity` /
  `enderio:infinityfluid`; the three Infinity blocks break up into Grains by a liquid or a fall.
- `skull.rs`: the Enderman heads (placement rotation, drawn turning towards the player) and the vanilla head drops.
  `dark_steel_terms` is left for the Dark Steel port's sword terms.
- `magnet.rs`: the Electromagnet. `loot.rs`: chest loot injection (`loot_table_load`), the broken spawner from a vanilla
  spawner, Enderios' teleport, the Owl Egg, the three potions in the creative tab.
- Not 1:1 (see each module's doc): mod world fluids take no random ticks (fire water's are simulated), fluids can't flow
  up, the ladder's down boost, rain on Infinity blocks, potions aren't registry entries, no magnet layer on the player.
## The machines-3 group (Niard, bank displays, machine renders, glass, wrench, probe, filters, loot capacitors)

- **Niard** (`niard.rs`, on the machine framework): the 2,000 mB `inputTank` (FLUIDS fill only, 100 mB side pulls,
  buckets), a full container in the input slot drained every 20 ticks, `use` energy each tick, one bucket placed
  every `delay` ticks for `work` energy in the first free column of RadiusIterator's walk over the capacitor's
  `range` (`LevelRef::place_fluid` for the source, `level=8` falling blocks above it), up for a fluid with a density
  under 1, XP juice as orbs, sleep 200 ticks when nothing fits. Screen at GuiNiard's places (tank, flowing window,
  ghost buckets, show-range toggle drawn with `submit_custom_geometry`), the tank drawn in the glass, comparator
  output in 16ths. Not ported: the block's light from its fluid's luminosity (needs `dynamic_light` on the block).
- **Capacitor bank displays** (`bank_display.rs`): LEVEL_BAR faces draw FillGaugeBakery's gauge (a column of one
  tier joins into one bar, filled by the network's ratio), IO faces IoDisplay's panel (a rectangle of IO faces is
  one panel drawn by its top left bank, the averages as text). The server sends the network's numbers in `hz_disp`
  every 20 ticks.
- **Machine renders** (`machine_render.rs`): the enchanter's book (EnchanterModel through `model_part`), the wired
  charger's input item turning, the soul binder's frame turned by its progress while it works (a standalone model),
  the Stirling generator's ghost fuel; vat and soul binder display-tick particles in `particles.rs`. Not ported:
  the enchanter item's book (an item-model renderer), the charger item's pulsing light.
- **Fused glass** (`glass.rs`): `collision_shape` by the querying entity (players, monsters by spawn category,
  animals); the dark glass still lets light through (no light-blocking for a non-occluding block).
- **Yeta wrench** (`yeta.rs`), **probe** (`probe.rs`), **filters from the hand** (`conduits/filters.rs`, menu
  `enderio:filter`), **loot capacitors** (`loot_caps.rs`, rolled in `container_loot_filled`).

## Workarounds kept (Sunrise API gaps)

- **Attractor on mod mobs and slimes:** on the pinned build a goal is registered per entity type at load
  (`entity_part`), so only the vanilla mob types get the attraction goal; a mod's mob is sent along a path from the
  obelisk's tick instead. Sunrise main's global `register_goals` (every mob) replaces this on the next repin. A slime
  moves by its SlimeMoveControl direction, which `MobRef` can't set (sunrise#6124): it is turned toward the obelisk
  only. Java's Target and Enderman handlers are as Java: the obelisk's fake player (`fake_player`, one per obelisk, a
  block above it) is the attack target of zombified piglins, spiders, silverfish and endermen (`MobRef::set_target`;
  a brain-driven mob refuses the write, as vanilla's setter does).
- **Weather rocket sparks and the obelisks' loading particles** are sent from the server (dust of the task's
  colour); Java drew them on the client. The confusion charge's nausea is applied by the server (Java's client did).
- **Vacuum reservations** (MagnetUtil's `ECpuller`) are kept in memory, not in the entity's data.

- **Contents ride on the item:** Ender IO's machines and banks keep their inventory and settings on the dropped item.
  A player's break makes the item and empties the slots first (`break_block`); any other removal keeps the slots from
  spilling (`pre_remove_side_effects`), and if the loot kept the block item (an explosion's 1 / size,
  `/setblock … destroy`) the item with the contents drops on the next server tick (it needs a host the level hooks
  don't have). A plain `/setblock` or a creative break loses the contents, as in 1.12.
- **Menu data kept across saves of the block entity:** `merge_data` saves and reloads the block entity,
  which drops its transient menu `data`; every handler write goes through `merge_keep` (util.rs), which puts it back.
- **Bundle and filter screens:** a screen's slot layout is fixed when it opens, so a tab or filter-screen change
  reopens the menu (as Iron Furnaces does).
- **Server text:** the probe's lines, the action bar and the vat / soul vial messages are English (no translation on
  the server); Jade lines use `tr` markers.
- **Menu slot rules:** item sets the recipe caches make (what alloys, smelts, burns, mills), and since Sunrise's slot
  context (hook v4) the machines whose rule reads their other slots use the exact isMachineItemValidForSlot with the
  menu's own slots: the alloy smelter (with its mode), soul binder, slice'n'splice, vat (its two inputs; the tank's
  fluid isn't synced to the client, so the tick and the ITEMS handler check it) and painter. Automation goes through
  the exact rules of the ITEMS handler.
- **Fluid gauges:** `DrawContext::fluid` draws squares (a rect / tint fluid draw is sunrise#6123), so gauges are tiled; the vat's window switches its fluid
  halfway instead of fading.
- **Painted blocks:** no baked-model / ModelData API (a design only), so the block entity draws them (`src/paint.rs`):
  a full block as the paint's model, a shaped one as its outline's boxes in the paint's face textures (as copycat
  blocks do); the template's model is left out of the chunk mesh. Tinted paint faces (grass, leaves) are drawn untinted.
- **Wired charger armour and off-hand slots:** a mod menu can't hold player-equipment slots, so they are drawn from the
  player's equipment at Java's positions and a click swaps the cursor with that slot on the server.
- **Not ported (no API):** the IO overlay's selected-face outline; the dark steel upgrades' tank recipes.

## Tested in game on Horizon's successor fork (2026-11-13, build native-514ecf9-b97bc734c322, with jade, jei and guideme; `tests/`)

These results are from the fork build before Sunrise; the Sunrise build's results are in `STATUS.md`.

- **Stage 1 (content):** blocks, the enhanced machines' invisible top, fluids placed as world fluids, buckets; machine
  models and the non-opaque blocks draw (`stage1_content.sh`).
- **Stage 2 (machines):** a creative bank powers an alloy smelter (6 raw iron smelted) and a SAG mill (2 iron ore to 4
  powdered iron) through ENERGY; a Stirling generator burns coal and pushes into a basic bank; a hopper feeds a simple
  powered furnace through ITEMS (3 raw gold smelted); the fluid tank takes a water bucket (`stage2_machines.sh`).
  Screens: the alloy smelter (Java's texture, slots, power bar, redstone / IO / mode buttons) and the capacitor bank
  (Max I/O, the two fields, the redstone buttons) with live data.
- **Stage 3 (conduits):** energy conduits carry a creative bank's energy into an alloy smelter; item conduits move 32
  cobblestone chest to chest; fluid conduits move a tank's 1,000 mB of water into another tank with no fluid made or
  lost (`stage3_conduits.sh`; extraction set as the bundle screen sets it).
- **Stage 4 (facades):** a painted facade makes the bundle a full block; a hardened facade's bundle survives TNT next
  to it while the unprotected bundles are destroyed (`stage4_filters_facades.sh`).
- **Integrations:** Jade shows the energy bar, the slots and Ender IO's "idle" line; `/guideme enderio` opens the
  Ender IO guide with its tree.

Second round (2026-11-13, build native-514ecf9-66d3a3e9ada5; `tests/stage2b_machines2.sh`, `stage3b_screens.sh`,
`lan_guest.sh`):
- **Blank screen data fixed:** a machine charged every tick showed an empty power bar and progress, because the
  fork's `merge_data` reloads the block entity and drops its menu data; handler writes now keep it (`merge_keep`).
- **Phase-2 machines:** the combustion generator runs on hootch and water poured in by bucket clicks; the vat makes
  375 mB nutrient distillation from rotten flesh, sugar and 2 buckets of water; the slice'n'splice makes a Z-logic
  controller and wears its axe and shears; the wired charger charges a capacitor bank item and moves it out; the
  painter paints an oak fence with stone; the enchanter offers a Sharpness II book for 24 quartz; the soul vial
  catches a pig (a villager's own trade click comes first, as vanilla). Their screens open at Java's layouts.
- **Wired charger armour slot:** a diamond helmet carried onto the head slot is worn.
- **Painted blocks:** painted stairs and slab placed from items draw as oak planks in the stairs and slab shapes.
- **Hardened facade:** the bundle becomes `conduit_bundle_hardened`, survives TNT beside it by the game's own
  explosion code with its conduit kept, and swaps back when the facade is broken off.
- **Bundle screen by mouse:** a plate's right click opens the settings screen; the extract redstone mode set to
  "Always active" in the picker and Insert ticked on the far plate move 16 cobblestone chest to chest; a basic item
  filter put in the extract filter slot, its screen opened by the gear, cobblestone set in a ghost slot: of 8 dirt
  and 8 cobblestone only the cobblestone crosses.
- **Redstone conduits:** with the lamp plate's screen (Output ticked, Input off, output colour red), a lever three
  conduits away lights the lamp and switches it off again.
- **LAN:** a second client joins the opened world as a guest, sees the alloy smelter's screen with its live data and
  the bank's, and shift-clicks the 6 iron ingots out (in the guest's inventory, gone from the machine).
- **JEI** (`tests/jei_check.sh`, jei-fork built in): U on each of the 8 machines opens its categories (Alloy
  Smelter, SAG Mill, Slice'N'Splice, Soul Binder, The Vat, Enchanter, Fluid Tank, Combustion Generator) with Java's
  backgrounds and slot positions, the stations in the tabs (simple and enhanced variants too), fluids drawn as their
  textures at Java's 8,000 / 16,000 mB scales; R on Dark Steel Ingot shows its alloy and crafting recipes. Fixed
  here: SAG outputs given as tags (quartz, sulfur) were blank and the energy text sat on the ball slot, so SAG milling
  moved to the Rust API (tags resolved, the grinding balls in the ball slot, the text below it). The enchanter has
  one card per level as Java (item and lapis counts per level, "Sharpness II" above through jei-fork's `text_tr`,
  the XP cost below; Ender IO's own enchantments, not registered in this world, show level I). The tank has Java's
  bucket cards (enableTankFluidInOutJEIRecipes): each fluid's bucket emptied and filled, so R on Nutrient
  Distillation Bucket finds them; R on Grains of Infinity shows its crafting and its two SAG recipes.
- **Jade** (`tests/jade_check.sh`): machines show the energy bar, "idle"/"active" and the slots; fluid tanks
  "Water 1,000 mB"; the creative bank its I/O and limits; conduit bundles list their conduits (icon, name, an
  energy conduit's buffer, a fluid conduit's fluid). As Java's pick block, the conduit under the crosshair (the
  bundle's own ray trace from the player's eye) names the box with its icon and contents; a look at a connector or
  the core lists every conduit.

- **Enchantment tags (sunrise#6129, engine bug):** the five enchantments are optional entries (`"required": false`) in the vanilla enchantment tags (`curse`, `treasure`, `non_treasure`, `tradeable`, `in_enchanting_table`, `on_random_loot`), so those tags survive; until the fix, Ender IO's enchantments drop out of them (not offered by the enchanting table, trades or loot).
- **Enchantments** (`tests/enchantments.sh`): Repellent, Soulbound, Withering, Decay and Shimmer are data
  (`data/enderio/enchantment/*.json` plus the vanilla enchantment tags), so `/enchant`, the enchanting table and the
  enchanter (a Decay book from 4 withering dust) all know them, and JEI shows every level. Decay's wither is the JSON's
  `post_attack`; `src/enchants.rs` does the rest: Withering's wither on an arrow hit (the fork runs weapon `post_attack`
  for melee only), Repellent's teleport (a zombie hitting the player was sent about 25 blocks away), and Soulbound
  (the sword comes back after death and respawn, the dirt drops). Workarounds: a mob's melee on a player has no causing
  entity in `living_damage_post` (its `last_attacker` is used); a stack written right after respawn goes in through
  the hotbar's held slot, because an `ItemPlace` insert to a just-respawned player moves nothing. A tenth
  soulbound stack (hotbar full) goes into the main inventory through the player's `ENTITY_ITEMS` (vanilla `Inventory`
  indices; closed 2026-11-14, tested in the all-mods game: 9 hotbar + 1 main, none dropped). A `/kill` death has no
  damage source and skips `living_drops` (fork), so tests die by `/damage` (`tests/enchantments2.sh`).
  A zombie holding a Decay sword withers the player.

`EIO_DEBUG_DATA=1` in the game's environment prints the machines' menu data and the redstone networks' channels
(log and screen) for debugging.

## Config, commands, keys, tooltips, JEI and Jade (the client group)

- **Config** (`src/config.rs`, the table `src/config_table.rs` generated from the Java `*Config` classes by `tools/gen_config.py`):
  579 values with Java's sections, keys, defaults, ranges and comments, in `config/enderio/<modid>.json`
  (`enderio`, `enderiomachines`, `enderioconduits`, `enderioinvpanel`, `enderiopowertools`). The files are read when a server
  starts and when the client logs in (config files are not readable during Setup), a broken file kept as `.bak`, missing keys
  written back with their comments. A module reads a number with `config::int(config::k::SOLAR_SOLAR_PANEL1_GEN)` (also `i32`,
  `f32`, `f64`, `bool`, `text`, `list`); every Java key has a constant (`<last section>_<key>`), so the Dark Steel, world and
  Niard groups only call the accessor. Values Java marks `.sync()` are the server's: a server sends them to each player who joins
  (`enderio:config`, a JSON object) and the client uses them until it leaves (`apply_synced`, `clear_synced`); the rest (rendering,
  GUI, tooltips: `client` in the table) are each side's own. Swapped to read it so far: the travel numbers (ranges, costs, the
  telepad, the Rod of Return, the Staff of Levity), the wireless chargers, the spawner and Killer Joe, the vacuums, the obelisks
  (attracted mobs, XP rate, weather tank and fluid amounts), the solar panels (output, recalculation, sunshine, joining), the lava
  generator, the zombie and ender generators, the tanks, the vat, the transceiver, the charges, the fog's drop chance, the capacitor
  banks, the conduit tiers (energy and fluid IO, extraction, item sleeps and slot checks, different tiers connecting), the Yeta
  wheel and the Jade and JEI switches. Also read now (at use time, never cached): the farm (FarmConfig and FarmingConfig:
bone meal, energy, tool damage, sapling reserve, water, rain, the output queue, careful care, the tree area), the inventory panel
(power per mB, scan and extract costs, `inventoryPanelFree`, the remote's tiers), the magnet (capacity, use, range, item limit,
blacklist, main inventory), the enchantments (Repellent chance and range, the enabled switches, the enchanter's data), the
enchanter's costs, the painter's energy and factors, the loot capacitors' numbers and combining, the blink keys (enable, through
solid, non-solid and unbreakable blocks, the block blacklist, cooldown, off-hand), the conduit width (`conduitPixels`) and
`usePhyscialDistance`, the alloy smelters' profiles and the synthetic recipes, the tank's trash, mending and voiding, the slice'n'splice's
tool damage, the soul binder's fluid rates, Killer Joe's PvP-off keys, the inhibitor's slime and squid keys, the broken spawner's
chance and tool blacklist, the Enderios, the infinity powder (min age, sound, in-world crafting, dimensions, infinite blocks), the
nutrient delay, rocket fuel's explosions, the dark steel ladder's boost, `machineParticlesEnabled`, the capacitor bank's item bar,
`sleepBetweenFailedTries` and the fluid-type keys of the telepad, the Rod of Return, the Staff of Levity, the weather obelisk and
the remote panels. Left on constants (the key stays in the file and the table):
  - the Dark Steel keys (`items.darksteel.*`, the dark steel solar upgrade's `darkSteelSolar*` and `helmetChargeOthers`, the dark
    steel anvil's `blocks.dark_steel_anvil.*`): the Dark Steel module's;
  - no 26.3 counterpart: `respectsGravity*` (falling machines need a falling-block-with-tile API), `allowWaterInHell` (the engine
    hisses water away in the Nether), `killerProvokesCreeperExplosions` / `killerProvokesZombieHordes` (no SummonAid or creeper-target
    hook), `poweredSpawnerUseVanillaSpawnChecks` / `UseForgeSpawnChecks` (TODO sunrise#6042), `poweredSpawnerAddAllMobsCreative`,
    `allowTileEntitiesAsPaintSource` (no "has a block entity" query), `paintedGlowstoneRequireSilkTouch` (loot data),
    `loadCoreRecipes` (recipes are datapack JSON), `glass*` connection keys (model data), the enchantments' rarity and
    enchantability (`data/enderio/enchantment/*.json`), `yetaUseSneakRightClick` and `yetaOverlayMode` (the wrench's air use and
    overlay), `machineSounds*` (the sound loop is the server's), `candyColors`, `celebrate*`, `GUIBranding*`, `animated*`, the recipe
    button keys and `hiding.disableHiding` (JEI), `tooltips.*`, `top.*`, `integration.*` and `diagnostics.*` (Forge, TOP, Baubles and
    debugging switches), the `magnet` Baubles keys, `conduit.dynamicLighting`, `updateLightingWhenHidingFacades`,
    `transparentFacadesLetThroughBeaconBeam`, `energy.detailedTracking` and `redstone.showState` (1.12 render and light paths);
  - read by no Java code either: `lavagen.output*Enabled`, `impulseHopperWorkEveryTick`, `inventoryPanelExtractCostPerItem`,
    `deathpouch.*`, `gauge.*`.
- **`/enderio config`** (`src/commands.rs`, operators of level 4): `list`, `get`, `set`, `save`, `help`, with Java's texts. A value
  set takes effect at once and is written by `save`; the sections are `<modid>.<category>`.
- **Keys and zoom** (`src/keys.rs`): the Yeta wrench mode key (Y; Shift goes back; the probe's mode with the probe) and the
  eight camera keys (zoom in and out, slow and fast, store, recall, reset, unreset), as Sunrise key mappings under Ender IO;
  the zoom is `compute_fov`. The Dark Steel keys and the magnet key are rows to add to `keys::KEYS` with their actions.
- **Tooltips** (`src/tooltips.rs`): Java's lang tooltips (`<name>.tooltip.common / basic / detailed`) by its rule: Shift shows the
  common and detailed lines, else the basic and common lines and `<Hold Shift>`; the 1.12 names are found by `tile.block_<id>` /
  `item.item_<id>` or the table `ALIASES`. Fuels get "Burn time" (inside a Stirling generator's screen also "Generates N at M/t" with the generator's own burn time),
  fluid containers (buckets, tanks) of a combustion fuel or coolant their power and burn time or degrees on Shift, painted
  blocks' items "Painted with: X" / "Not painted" (`enablePainterTooltip`), SAG grinding balls their multipliers on Shift.
- **JEI** (`src/jei_cats.rs`): cards for the Stirling generator (per burn time), lava heat exchanger, photovoltaic cell, painting
  machine (every template with sample paints), wired charger (banks and the Rod of Return), weather obelisk and the Grains of
  Infinity; the `personal.enable*JEI` switches turn categories off. TODO(JEI-Sunrise): custom ingredient types (RF as an
  ingredient: the energy is text here), block scenes in a card (icons here), components on a recipe slot's stack (the painter's
  result has no paint on it).
- **Jade** (`src/top.rs`): beside the progress, energy, redstone and side lines, the painted-with line of painted blocks, the XP
  obelisk's level, the range of obelisks and vacuums, the spawner's and obelisks' mobs, the vacuum chest's item count and the
  transceiver's channels, each an option whose default is TopConfig's. Owner (probe debug mode only) and notifications are not shown.
