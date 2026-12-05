# Ender IO for Sunrise: status

Ender IO 5.3.72 (1.12.2, CC0) as a native Sunrise mod, from the workspace's `enderio-fork` (the Sunrise rewrite of
the earlier Horizon port). Source on GitHub, no release yet.

## Sunrise Dev 814d486

This branch targets Dev 2026-12-02 and SDK `814d486a73389a36d02a4e5b1e04e43edd13a439`.
Ender IO registers its recipe cards, catalysts, transfer handlers and Inventory Panel exclusion areas with built-in JEI 26.3.
Transfers still use Ender IO's server-side menu checks. Staff of Travelling raycasts stop at unloaded columns.
Linux VM checks passed with JEI enabled and disabled. All 191 Rust unit tests passed with built-in JEI enabled.

- Built-in JEI does not call the recipe category's custom tooltip hook in this Dev build. The tooltip definitions remain in the cards.
- Inventory Panel search sync can update JEI's filter, but the SDK has no setter for the text of an already-mounted EditBox.
- JEI uses an 18-pixel hit area at the bottom of each fluid well. The full well still renders.
- In-game smoke testing on this Dev build is pending.

The three wired charger menus use Sunrise's native armour and off-hand slots (#7130).
Powered and creative spawners read registered entity dimensions before spawning (#6334).
The spawn-rule query (#6259) runs with real light when both the vanilla and mod checks
are enabled. The SDK combines both checks. Its light override still enforces non-light
vanilla rules, so the independent settings retain collision-only placement for now.

## Previous Dev build

- **Pin:** Sunrise Dev 2026-11-26, game commit `ba1f24e4ad41246b558230aa665539dc768b1287`, mixins `e59da90`.
  SDK in `.sunrise/sdk` (copied from AE2-Sunrise's fetched SDK for the same build).
- **Build (2026-11-26 12:37):** `cargo sunrise-mod check` passes with every optional library (JEI-Sunrise 0.5.6,
  GuideME 0.1.2 .smod, Jade 26.3.16 .smod from `shared-test-mods`), features `jei` and `guideme` compiled; `cargo
  sunrise-mod build` packs `target/sunrise-mod/enderio.smod` (copied to `shared-test-mods/enderio-5.3.73-3ad0638.smod`).
- **Tests:** `cargo test --lib` 8/8 pass (transfer and recipe types). `cargo clippy --lib`: no errors, 98 style
  warnings (collapsible ifs, the handlers' `Ok((|| ..)())` wrappers, cfg names).
- **In game:** not tested at this pin yet; steps in `shared-test-mods/TESTS.md` (Ender IO), waiting for the shared game.

## Done since the copy

| Commit | What |
|---|---|
| `aee0928` | Repin: hook signatures (`use_item_on` / `use_without_item` on `HostSide`, `render_gui_post` with the HUD mode for F1, `neighbor_changed` on `LevelWriteHost`, ticks hooks removed: every machine, bank and bundle ticks); `menu_button` and `menu_quick_move` on the block-entity scope (`util::scope_copy`); the bundle's removal through `BlockRemovalEffects`; shape reads (`block_state_outline`, `visit_block_shape`); `set_prop` / `sync_at` helpers for the removed host calls; `pad_slots` (#4463) removed |
| `14d8c9f` | Machine particles (randomDisplayTick: smoke, SAG / Stirling front smoke, lava drip, combustion puffs, zombie bubbles) on `animate_tick`. Explosions and `/setblock … destroy`: a machine or bank whose item the loot kept (`survives_explosion`, 1 / size) drops with its contents and settings; else they are lost, as in Java; a bank's network is rebuilt |
| `bb21198` | Enchanter: max levels and min costs from the registry (`Host::enchantments`, `enchantment_min_cost`): modded enchantments price as Java |
| `74350c8` | W guide: every item and block has a page (en, de, ja, ru); JEI: zombie and ender generator categories, Frank'n'Zombie station, tank XP amounts, soul binder XP, combustion card |
| `0587bcd` | Tank and zombie generators draw their fluid in the world (`fluid_box`); manifest licence, credits, links; icon |
| `7cd89d4`, `21bef40`, `3ad0638` | Compile fixes from the compiler: `TransactionContext` handlers returning `Result`, block-entity data views, prepared drops by index, `draw.block(state)`, typed tags, `TooltipLines`, `PlacementSource` yaw, command results |

Gap audit against the Horizon port: `GAPS-HORIZON.md`.

## Blocked on a Sunrise API

(The Enderface needs nothing: in 5.3.72 it is only the creative-tab icon, so sunrise#5824 is not needed.)

| Feature | Issue | State here |
|---|---|---|
| Wired charger armour and off-hand slots as real menu slots | sunrise#5823 (merged as #7130, main 1427a62e9c; not on our pin yet) | Workaround: drawn from the player's equipment at Java's positions; a click swaps on the server. On the next pin: `player_equipment` in `menu/wired_charger.json` (+ the enhanced and simple ones), `armor_x/armor_y/offhand_x/offhand_y` in the layout, workaround removed |
| Attractor: a slime's SlimeMoveControl direction | sunrise#6124 | `TODO(sunrise#6124)` in `obelisk.rs` (AttractGoal): `MobRef` has no `SlimeMoveControl.setDirection`; the slime is looked toward the obelisk only |
| Facades and painted blocks showing the paint as the block's own model (connected textures, appearance) | sunrise#5081, sunrise#1106 | Workaround: the block entity draws the paint (`paint.rs`); tinted paint faces drawn untinted |

## Not ported yet

Nothing is left inactive: every block and item is ported with behaviour (the group sections below), and the
guide has no "Not Active Yet" page any more. What is still open is in `GAPS-OPEN-2026-11-27.md` and the TODOs
named above; the guide pages are in `assets/enderio/ae2guide/`.

## Redstone group (branch `port/redstone`)

Ported with behaviour: the ten self-resetting levers, both block detectors (paintable), the exit rail, cold fire and its igniter,
the six lights with their light nodes, holy, holier and infinity fog. Not built or tested in game yet; see the README's redstone
section for what differs from Java. Blocked: the wireless lights charge only from chargers registered in `wireless.rs` (the
wireless charger block entity is not ported yet).

## Mobs group (branch `port/mobs`)

Ported with behaviour (`src/mobs.rs`): the powered spawner (spawn and capture modes, the mob's cost multiplier from
`data/enderio/recipe/powered_spawner/`, the anvil binding with a broken spawner, notifications over the block, despawn
protection, range box), the creative spawner (operator soul and payment template, players pay), Killer Joe (nutrient
tank, weapon, a fake player's attacks, mending from XP orbs, wireless charging of the weapon, range box). Not tested in
game yet; see the README's mobs section for what differs from Java.
## Wireless group (branch `port/wireless`)

Ported with behaviour: the wireless charger, antenna, advanced antenna and antenna extension (range registry, players'
items charged each tick, the antenna multiblock with connectors and extensions, range display, energy kept on the item),
the four inventory chargers (Empowered energy on the stack, ITEM_ENERGY, on/off, every-second charging of the
neighbour slots or the whole inventory). The wireless lights now draw from the chargers. The dish is a crafting part
only, as in Java. The Dark Steel upgrade screen puts the Empowered upgrade on an inventory charger in survival (Dark
Steel group). Not tested in game yet.
## Inventory panel group (branch `port/invpanel`)

Ported with behaviour: the data conduit (a bundle conduit type with its tab), the inventory panel (database, item list,
search, sort, JEI sync, crafting grid, refill, stored recipes, return / storage area, Nutrient Distillation fuel),
the inventory sensor, the three remotes, the nine inventory chests; the remote awareness upgrade is a crafting part.
Not tested in game yet. The panel's dye colour shows on its tinted face (block tint from the block entity). Not ported: the panel falling when unattached (respectsGravity: EntityFallingMachine), JEI's "+" into
the panel's grid (needs a crafting recipe's cell layout by id), the paintable chests and sensor.
## Dark Steel group (branch `port/darksteel`)

Ported with behaviour (`src/darksteel/`): the 22 Dark Steel and End Steel tools and armour (Empowered energy in
Java's upgrade NBT, ITEM_ENERGY, wear paid in energy, materials and End Steel's extra protection, equipment models),
all 39 upgrade items (activation with XP, the rules, the upgrade screen with its anvil tab, the nine storage slots),
the armour upgrades (speed, jump, step assist, night vision, padding, sound locator, flippers, glider, elytra, solar,
inventory), the tool upgrades (travel, explosive with carpet and depth, direct, spoon, fork), the sword's heads and
pearls, the pickaxe, axe (trees), crook (crowns), shears (areas, mobs), bow (draw time, force, FOV), the Dark Steel and
Dark Paper anvils and the broken anvil, anvil repair with ingots, the upgrade recipes' data carry-over, the three loot
functions, the keys, the upgrade screen. The inventory chargers and the travel staff share the Empowered model. Not built in
game yet; the one blocked part is the player layers (glider wings, elytra, solar panel, painted helmet, cape filter; and the
painter's helmet template that needs them), a `TODO(port: register_entity_layers)` in `darksteel/armor.rs`. The energy bar is
the vanilla horizontal one (Java's is vertical).

## Client group (branch `port/clientcfg`)

Config table (579 Java values, `config/enderio/<modid>.json`, synced values sent to joining players), `/enderio config`, the Yeta
wrench and zoom keys, Java's shift tooltips, the missing JEI categories (Stirling, lava, solar, painter, wired charger, weather,
infinity) and the Jade pass. Blocked on JEI-Sunrise: an energy ingredient type, block scenes, components on recipe stacks (TODOs in
`jei_cats.rs`). The `/enderio` commands menu pages are generated by `rel/tools/commands-menu` (outside the repo): its spec needs
the `config` command, or a regeneration overwrites `assets/enderio/commands`. Not built or tested in game yet.

## Next

1. In-game test (shared dev game, the steps in TESTS.md); fix what it finds; screenshots for `page.toml`.
2. In game: hardened facade vs TNT (no block swap now), walking into / through conduits (collision per component),
   the outline on the looked-at conduit only.
3. The 94 unported ids (2026-11-26, in progress): wave 1 in worktrees `rel/eio-wt/<group>` on branches
   `port/<group>` (brief `rel/eio-wt/BRIEF.md`): redstone (levers, detectors, lights, cold fire, fogs, exit rail),
   power (solar, buffers, reservoirs, monitors, gauge, impulse hopper, lava heat exchanger), world (obelisks, vacuums,
   experience rod, death urn, charges), travel (anchor, staffs, telepad, dialing device, selector, printout, rod of
   return). Wave 2 after merging: powered spawner, farming station, Killer Joe, crafters, inventory and wireless
   chargers, dimensional transceiver, the inventory panel system (panels, remotes, sensor, chests, data conduit).
4. Upload (public repo `Joeypc6/EnderIO-Sunrise`, registry listing) only through the coordinator, with the user's OK.

## Wave 3 and after (2026-11-26)

- Wave 3 in worktrees (`rel/eio-wt/<group>`, from `GAPS-JAVA.md` section 10): darksteel (G1), worldfx (G2), machines3
  (G3), clientcfg (G4).
- G5 cross-mod, decided (user via coordinator, 2026-11-26): port the ME conduit (AE2-Sunrise) and Tinkers' fluids and
  recipes (TinkersConstruct-Sunrise) as optional dependencies, after the core waves. API additions in those ports are
  agreed with their sessions first (AE2: local_8cddeebf…, Tinkers: local_90833d17…).
- Testing: port first, test later (session rules); ask the coordinator for a shared-game slot when feature-complete.

## Build of main, 2026-11-26 18:44 (commit 256dbbc)

All nine wave 1-2 groups merged (redstone, power, travel, transceiver, mobs, world, wireless, automation, invpanel):
`cargo sunrise-mod check` passes with JEI, GuideME and Jade; `cargo test --lib` 105/105. 50 machines. Not tested in game
(port first, test later). Wave 3 (darksteel, worldfx, machines3, clientcfg) and G5 cross-mod still to come.

## Build of main, 2026-11-26 21:46

All 13 groups merged (waves 1-3, clientcfg last): `cargo sunrise-mod check` passes with JEI, GuideME and Jade;
`cargo test --lib` 183/183. Not tested in game. G5 cross-mod (ME conduit, Tinkers) started.

## G5 cross-mod, 2026-11-26 22:23 (main 8e5a778)

`cargo sunrise-mod check` passes with JEI, GuideME, Jade and AE2-Sunrise. `cargo test --lib` passes 191 of 191. Nothing is tested in game.

- **ME conduit** (normal and dense, `port/me`):
  - It is a fifth conduit kind on AE2's external grid nodes: `ae2::api`, AE2-Sunrise one-to-one 641a550.
  - It is an optional dependency, `ae2 ^15.4.15`.
  - Its recipes and creative tab entries exist only when AE2 is installed.
  - The pure-fluix recipe is dropped, because 26.x AE2 has no pure fluix.
  - Testing needs an AE2 .smod with ext-node, which isn't packed yet.
- **Tinkers data** (`port/tic`):
  - 13 molten fluids with buckets.
  - Melting, casting, alloy and material recipes under `data/enderio/recipe/tconstruct/`, guarded by `neoforge:mod_loaded`.
- **Through `tconstruct::api`** (Tinkers 3.12.4, `src/tic.rs`), not tested in game yet:
  - the 13 fluids' temperatures;
  - the 10 tool materials (drafts moved to the Tinkers session's ranges: limbs +-0.25, soularium 900, netherite only
    for end steel);
  - the 8 modifiers: enderpickup (drops to the inventory) and enderport (hit teleport) have code, the six TiC 1.12
    traits are empty shells (TODO: their 1.12 behaviour);
  - the Tinkers mattock counts as a hoe in the farming station.
  - TODO: enderport's thrown harvest drops, enderpickup's head-drop credit, the Tinkers beheading level for skull drops.
- **Not ported:**
  - fluid light levels: the fluid file at this pin has no light field;
  - the molten blocks' entity effects.

## On the next repin

- **sunrise#6137** (fixes #6129, rollup 241, fdf9d341c1): make the `enderio:*` entries in the vanilla enchantment tags required again, replacing `{"id":…,"required":false}` with a plain id. Do it in `data/minecraft/tags/enchantment/` and in the generator or `tools/extra`.
