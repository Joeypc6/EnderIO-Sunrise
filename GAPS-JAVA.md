# Ender IO Sunrise port vs Java Ender IO 5.3.72 (1.12.2): what is still missing

Read-only audit, 2026-11-26. Port = this repository (main, `ecbf030`). Java = Ender IO 5.3.72's source (`crazypants/enderio`).
Not counted as missing (being finished on branches `port/automation` and `port/invpanel` in `rel/eio-wt/`): farming station, crafter and simple crafter,
inventory panel, panel sensor, inventory chests (9), inventory remotes, data conduit, remote awareness upgrade, the panel's JEI/guide/Jade parts.

Method: the five `*Object` enums (base 193 entries, machines 64, powertools 8, conduits 11, invpanel 17, plus the ME / OC / Refined Storage / Forestry / TiC objects),
each checked by grepping its id in `src/`; then every item class, block class, handler, fluid, potion, loot class, key, config, JEI plugin and command. "Content only" = the generator wrote the
block / item / model / recipe / lang (so it can be crafted and placed) but nothing in `src/` gives it behaviour.

Sizes: **S** = under about 150 lines of Rust, one hook. **M** = 150 to 600 lines, or a screen / payload. **L** = over 600 lines, or several modules.
"API" notes say whether the pinned SDK surface (`.sunrise/sdk/api`) lists a matching hook (grep of names only; not compiled).

## 0. Summary

- **Ported with behaviour (all 64 machine ids except Niard and the two automation ones; power tools; conduits; filters; facades; painted blocks; levers; detectors; fogs; cold fire; charges; death urn; obelisks; vacuums; travel; transceiver; wireless; spawners; Killer Joe; probe; wrench; soul vial; enchantments).**
- **Biggest hole: the whole Dark Steel / End Steel system** (13 tools and armour pieces, 5 End Steel pieces, ~45 upgrades, the upgrade screen and anvils). Today they are diamond-template items with no energy, no upgrades, no effects. About 70 ids.
- **Next: small world behaviours with no code at all:** fluid effects (hootch, sunshine, rocket fuel, vapor of levity, nutrient, fire water, cloud seed), Grains-of-Infinity in-world crafting, infinity block, industrial insulation, enderman skulls and skull drops, Electromagnet, Enderios, owl egg, spawner break drop, 3 potions, chest loot injection, ladder boost, reinforced obsidian rules.
- **Machines:** Niard (fluid placer) is not in any group and not ported. Probe on machines, in-world display of the bank, enchanter book, wired charger items, fused glass passing rules.
- **Client side:** no keybinds at all (Java has 23), no config at all (Java has about 580 values and `/enderio config`), no Shift-detail tooltips (473 lang keys), no JEI categories for Stirling, Lava gen, Solar, Painter, Wired charger, Weather, Infinity; no RF ingredient.
- **Correction to STATUS.md:** "Enderface reach" is not a Java feature. `ItemEnderface` is the creative tab icon item (no creative tab, no use handler; JEI hides it). Nothing to port; remove it from the blocked list (sunrise#5824 is not needed for 5.3.72).

## 1. Dark Steel, End Steel, upgrades (src: new `darksteel/` module)

Port state for all rows: content only (`dark_steel_*` / `end_steel_*` items are `minecraft:diamond_*` templates, stack 1; upgrades are plain items; `dark_steel_anvil` is the vanilla anvil template). Only the sword and axe ids are used elsewhere (Killer Joe weapon list, wither skeleton sword).

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 1.1 | Energy framework: Empowered I-V (`EnergyUpgrade`, `EnergyUpgradeManager`), per-item capacitor keys (storage, input, use, absorption ratio), `absorbDamageWithEnergy` in every `setDamage`, ITEM_ENERGY on tools and armour, vertical energy bar overlay, `getEnergyStored` tooltips, creative-tab full and empty variants | `base/item/darksteel/upgrade/energy/*`, `IDarkSteelItem`, `AbstractUpgrade`, `UpgradeRegistry`, `handler/darksteel/DarkSteelController` | absent (the inventory chargers have a private Empowered level `eio_energy_upgrade`, `inv_charger.rs`; reuse it) | L |
| 1.2 | Upgrade state: NBT upgrade list, `canAddToItem`, level prerequisites, the upgrade item (`ItemUpgrades`, NBT `enderio:dsu`), per-upgrade enabled/active flags and sync | `StateController`, `PacketUpgradeState`, `UpgradeRegistry`, `ItemUpgrades` | absent | L |
| 1.3 | Dark Steel / End Steel armour (8 + shields): equipment tiers and attribute modifiers (armour, toughness, per-slot), energy, upgrade slots, repair with ingots, painted helmet | `ItemDarkSteelArmor`, `attributes/EquipmentData`, `DarkSteelAttributeModifiers` | partial: ids exist with diamond stats | M |
| 1.4 | Dark Steel Sword and End Steel sword: powered hit (damage per power), `hitByDarkSteelSword` (cancels enderman teleport), ender pearl drops from endermen (config chance + looting), skull drops (`getSkullDropChance`, capacitor keys HEAD_*), works for any player kill even without the sword (vanilla chance) | `ItemDarkSteelSword`, `handler/darksteel/SwordHandler` | absent (`ender_entity_teleport` hook exists in lib.rs for the inhibitor only) | M |
| 1.5 | Pickaxe (obsidian speed with power, effective-block rules, torch placing from inventory, energy use per block), Axe (tree felling `onBlockStartBreak`, power use), Shears (area shearing of leaves/wool/entities), Crook, Hand ("backhoe": shovel, hoe use), Treetap (rubber only: N/A without IC2/Forestry) | `ItemDarkSteelPickaxe`, `ItemDarkSteelAxe`, `ItemDarkSteelShears`, `ItemDarkSteelCrook`, `ItemDarkSteelHand`, `ItemDarkSteelTreetap` | absent | L |
| 1.6 | Dark Steel Bow and End Steel bow (energy draw time, speed, FOV on draw, power use per shot) | `ItemDarkSteelBow` | absent | M |
| 1.7 | Dark Steel Shield / End Steel shield (power absorbs blocked damage, banner-colour render `DarkShieldRenderer`, `DarkShieldRecipes` banner crafting) | `ItemDarkSteelShield`, `DarkShieldRecipes` | absent | M |
| 1.8 | Upgrades, one by one (all absent): **Speed I-III** (`SpeedUpgrade`, `SpeedController`: sprint/walk energy, attribute), **Jump I-III** (`JumpUpgrade`, client `doJump`, fall damage reduction `onFall`), **Step assist** (step height 1.0023, `updateStepHeight`), **Night vision** (effect while worn, key), **Padding** (`PaddingHandler`: reduces armour damage wear), **Swim** (`SwimUpgrade`: depth-strider attribute), **Glider** (`GliderUpgrade`: glide speeds, sprint variant, key toggle, layer), **Elytra** (`ElytraUpgrade`: real elytra flight, cape filter layer), **Travel** (`TravelUpgrade`: staff of travelling from armour; the travel code exists in `src/travel/`), **Direct** (`DirectUpgrade`: block drops straight to inventory, energy per drop), **Spoon** and **Hoe** (`SpoonUpgrade`, `HoeUpgrade`: pickaxe also shovels / tills), **Explosive I-V, Carpet, Depth** (`ExplosiveUpgrade`, `ExplosiveTargets`: mines an area with TNT-like pattern), **Sound detector** (`SoundDetector`, `SoundParticle`: draws sound sources), **Solar I-IV** (`machines/darksteel/upgrade/solar/SolarUpgrade`: charges by sky light, layer), **Anvil I-III** (`AnvilUpgrade`: repair/rename in the item), **Inventory I-III** (`StorageUpgrade`, `StorageContainer`, `StorageGui`, `StorageCap`: item-held chest by armour slot, key `inventory`, `PacketOpenInventory`) | see classes | each S to M; **Inventory** is M-L; **Explosive**, **Glider**, **Elytra**, **Sound detector** are M | 15 x S-M = L overall |
| 1.9 | Upgrade screen (key `dsu`, `PacketOpenDSU`): slot selector over the worn armour and held tools, upgrade slots, power bar, anvil sub-screen with rename and XP cost (`DSUContainer`, `DSUGui`, `AnvilSubContainer`, `AnvilSubGui`, `SlotSelector`, `UpgradeCap`) | `handler/darksteel/gui/*` | absent | L |
| 1.10 | Dark Steel Anvil (right click opens the upgrade screen instead of the vanilla anvil, wear chance config, sounds 1030/1029), Dark Paper Anvil (breaks into 1-6 Black Paper, never falls apart normally), Broken Anvil (BlockFalling; drops dark steel nuggets / ingots / blocks by `dsaMaterialWorth`, `dsaMinDrop`, `dsaMaxDrop`), chipped / damaged states | `base/block/darksteel/anvil/*` | partial: placeable as vanilla anvil template (vanilla anvil screen, vanilla wear); no DS screen, no paper drops, no broken anvil drops | M |
| 1.11 | Repair and upgrade recipes: `DarkSteelRepairRecipe` (ingots repair any DS item), `GenericUpgradeRecipe` / `GenericUpgradeRecipeShapeless` (machine upgrade recipes keep the input's NBT: energy, contents, settings), the capacitor `AnvilCapacitorRecipe` | `handler/darksteel/DarkSteelRepairRecipe`, `config/recipes/Generic*`, `loot/AnvilCapacitorRecipe` | data recipes only (`alloy_smelter_upgrade.json` etc. are plain shaped recipes: result is a fresh block, input data lost) | M |
| 1.12 | Tooltips for DS items: energy, upgrade list with active state, repair ingots, Shift-detail (`DarkSteelTooltipManager`) | `handler/darksteel/DarkSteelTooltipManager` | absent | M |
| 1.13 | Player-side renderers: glider wings, elytra, solar panel on back, painted helmet, magnet layer | `GliderUpgradeLayer`, `ElytraUpgradeLayer`, `SolarUpgradeLayer`, `PaintedHelmetLayer`, `CapeFilterLayer`, `MagnetLayer` | absent | M |
| 1.14 | Painter template for the helmet (paint a DS helmet with a block) | `base/recipe/painter/HelmetPainterTemplate` | absent (grep `helmet`: nothing) | S |
| 1.15 | Loot functions on DS items: `set_random_dark_upgrade`, `SetRandomUpgrade`, `SetRandomEnergy`; chest tables use `set_damage` only | `loot/SetRandomDarkUpgrade`, `SetRandomUpgrade`, `SetRandomEnergy` | absent | S |
| 1.16 | N/A in Sunrise: Thaumcraft armour upgrades (Goggles, Thaumaturge robes), The One Probe upgrade (Jade covers it), Forestry upgrades, Baubles slots | `integration/thaumcraft`, `integration/top`, `darksteel_upgrades_forestry.xml` | skip | - |

## 2. Fluids, infinity, potions, in-world effects (src: new `world_fx.rs`)

Fluids are real world fluids with buckets and tanks (`data/enderio/sunrise/fluid/*`, `machines2.rs` FLUIDS), but the 10 fluid JSONs carry no behaviour. SDK has `entity_inside`, `fluid_part`, `mob_effect*`, `potion*`, `tick_block` hooks.

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 2.1 | Hootch: touching gives Nausea 150 ticks; flammable, fire source, spread 60, flammability 1 | `BlockFluidEio.Hootch` | absent | S |
| 2.2 | Liquid Sunshine: touching gives Levitation 50 ticks + Glowing 1200; render level scaled to 15 | `BlockFluidEio.LiquidSunshine` | absent (only the weather obelisk and solar code know the fluid) | S |
| 2.3 | Cloud Seed Concentrated: touching gives Blindness 40 ticks | `BlockFluidEio.CloudSeedConcentrated` | absent | S |
| 2.4 | Rocket Fuel: touching gives Jump Boost IV 150 ticks; flammable; explodes when fire is adjacent (`rocketFuelIsExplosive`: chain of explosions up the column, strength 0.5 growing 5% to 7, source block extra 2.0) | `BlockFluidEio.RocketFuel` | absent | S-M |
| 2.5 | Vapor of Levity: pushes entities up (+0.1 motion); random tick turns neighbouring air into snow layers or water into ice; falling-dust particles | `BlockFluidEio.VaporOfLevity` | absent | M |
| 2.6 | Nutrient Distillation: a touching player gains 1 food / 0.1 saturation every 400 ticks (`nutrientFoodBoostDelay`) | `BlockFluidEio.NutrientDistillation` | absent | S |
| 2.7 | Fire Water: flammable, fire source, lava-like "inside material" test; on a random tick over bedrock spawns Grains of Infinity from `enderio:infinityfluid` loot (`inWorldCraftingFireWaterEnabled`) | `BlockFluidEio.FireWater` | absent | M |
| 2.8 | Fluid physics: densities, viscosities, temperatures, gaseous (vapor), luminosity 10 on one fluid, fog colours when submerged | `fluid/Fluids.java` | partial: `tick_delay` only in the JSON; densities and fog not set | S |
| 2.9 | Grains of Infinity in-world crafting: fire placed on bedrock burns `fireMinAge` ticks then drops the `enderio:infinity` loot table as burning items with a sound; fire removed when `doFireTick` is off; per-dimension toggles; `infinity.json`, `infinityfluid.json`, `reward.json` loot tables | `base/material/material/MaterialCraftingHandler`, `InfinityConfig` | absent: no handler, and the three loot tables are not in `data/enderio/loot_table/` (only `blocks`, `chests`) | M |
| 2.10 | Infinity Block, compressed, double compressed ("not rock"): falling block, breaks into 9 / 81 / 729 Grains of Infinity when touching water, on a fall (chance fall distance / 10), or at random; 30% to spawn an endermite; particles | `base/block/infinity/BlockInfinity` | content only (gravel template) | M |
| 2.11 | Industrial Insulation: sponge, removes fluid blocks around it up to a range when placed or on neighbour change | `base/block/insulation/BlockIndustrialInsulation` | content only | S |
| 2.12 | The three potion types and their long / strong forms: Confusion (900 / 2400 ticks nausea), Floating (140, strong level III, long 560 levitation), Withering (wither); no brewing recipes in Java (obtained by command or loot) | `base/potion/*` | absent | S |
| 2.13 | Fluid-bucket loot: Fire Water bucket 5% in one vanilla chest table (`LootManager`) | `base/loot/LootManager` | absent | S |
| 2.14 | Wither-immune obsidian: Reinforced Obsidian is explosion-proof (`onBlockExploded` no-op, `canEntityDestroy` false for wither and wither skull), push reaction BLOCK, redstone-dust particles 25% | `BlockReinforcedObsidianBase` | partial: obsidian template, resistance 1200 (not immune: wither can break, pistons push) | S |
| 2.15 | Dark Steel Ladder: speed boost per tick while climbing (`darkSteelLadderSpeedBoost`) | `BlockDarkSteelLadder` | content only (ladder template) | S |
| 2.16 | Dark iron bars, End iron bars: resistance 2000 / 1000, hardness 5 | `BlockDarkIronBars`, `BlockEndIronBars` | content: check `explosion_resistance` in the JSON | S |
| 2.17 | Decoration 1-3 (type00..15), Industrial insulation texture variants: cosmetic | `BlockDecoration`, `BlockDecorationFacing` | content only, enough | - |

## 3. Items and mobs

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 3.1 | Electromagnet: powered item (RF capacity `magnetPowerCapacity`, use per second), pulls items in range `magnetRange` (max items, blacklist, main inventory or hotbar), toggle by right click and key, glint when active, creative full variant, player render layer, Baubles N/A | `base/item/magnet/ItemMagnet`, `MagnetController`, `PacketMagnetState`, `MagnetLayer` | absent (vacuum chest has its own item pulling; `vacuum.rs` mentions "magnet" for MagnetUtil only) | M |
| 3.2 | Enderios (the only `EnderFood`): 10 hunger, 0.8 saturation, bowl returned, random teleport on eating (`enderiosTeleportChance`, `enderiosTeleportRange`), reward loot table | `base/material/food/ItemEnderFood`, `RandomTeleportUtil` | absent | S |
| 3.3 | Enderman Skull block (4 types: base, reanimated, tormented, reanimated-tormented; 16-step rotation, shape, glowing eyes for two types); tormented ones used by the aversion obelisk | `base/block/skull/BlockEndermanSkull`, `TileEndermanSkull`, renderer | content only (the obelisk draws the head item) | M |
| 3.4 | Skull drops from kills (zombie, skeleton, wither skeleton, creeper, enderman) with Ender IO's chance model (also without the DS sword) | `SwordHandler.getSkullDropChance`, `dropSkull` | absent | S (with 1.4) |
| 3.5 | Owl Egg: thrown, 1 in 8 spawns an `enderiozoo:owl`, otherwise a "no owl" action-bar message; item-crack particles | `ItemOwlEgg`, `EntityOwlEgg` | absent; owl mod does not exist here, so only the throw and message (needs a throwable-item entity) | S-M |
| 3.6 | Broken spawner from breaking a vanilla spawner: `BrokenSpawnerHandler` (drop chance, tool blacklist, entity blacklist, spawn-delay advance, survival only) | `base/item/spawner/BrokenSpawnerHandler`, `BrokenSpawnerConfig` | absent (only the anvil binding in `mobs.rs`) | S |
| 3.7 | Yeta wrench: non-sneak `rotateBlock` on vanilla blocks and machines, doors use the lower half, painted-block paint rotation (`PaintUtil.rotate`), creative-mode break of Yeta-aware blocks | `ItemYetaWrench.onItemUseFirst`, `onBlockStartBreak` | partial: dismantle, IO toggle, display modes, HUD exist; rotate absent | S |
| 3.8 | Conduit probe on non-bundle blocks: machines, banks and every powered tile print their power / network data; creative probe dumps the tile NBT (client and server) | `ItemConduitProbe`, `PacketConduitProbe` (`IHasConduitProbeData`, `ILegacyPoweredTile`) | partial: bundle only | M |
| 3.9 | Filters opened from the item (sneak + use opens the filter screen for item, advanced, limited, big, existing, mod, power, soul, enchantment, fluid filters) and "configured" tooltip | `ItemBasicItemFilter` etc. `func_77659_a` | absent (filters are edited only from the bundle screen) | M |
| 3.10 | Capacitor items: random "loot capacitors" (`LootSelector`: base level, 1-8 random key upgrades, names) and tooltip with the key list; `AnvilCapacitorRecipe` | `loot/LootSelector`, `base/capacitor/ItemCapacitor`, `NBTCapacitorData` | partial: capacitor levels 1-3 and scalers work; `loot_capacitor` / `_alt` behave as level 1; no per-key NBT stats, no tooltip | M |
| 3.11 | Soul Vial / Broken Spawner / Soul filter details beyond capture, release and spawner use | `ItemSoulVial` | ported | - |
| 3.12 | Item-held Empowered inventory charger screen (DS upgrade screen in survival) | `ItemInventoryCharger` | partial (creative variants only); depends on 1.9 | S after 1.9 |

## 4. Machines and power tools

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 4.1 | **Niard** (`block_niard`): fluid placer, 2000 mB tank, input bucket slot, places fluid blocks in a radius (classic, finite, vanilla fluids, downflow or upflow by density), XP juice spawns XP orbs, power, range display, fizzle effect, GUI, JEI none | `machines/machine/niard/*` (1,070 lines Java) | absent (not in any wave) | L |
| 4.2 | Capacitor bank in-world display: level bar and IO panel on the faces (`InfoDisplayType`), data and wrench cycling already exist; the drawing is absent | `powertools/machine/capbank/render/CapBankRenderer` | partial | M |
| 4.3 | Enchanter floating book model (`EnchanterModelRenderer`), wired charger items inside (`TESRWiredCharger`), vat working state, soul binder working render (`SoulBinderBlockRenderMapper`), powered spawner mob inside (blocked on sunrise#5275), Niard fluid render | `machines/machine/*/*Renderer*` | absent (only tank, zombie generators, Killer Joe, gauge, monitors, reservoir, obelisks, transceiver, grave draw) | M |
| 4.4 | Fused Quartz / Glass passing rules: holy (players only pass), unholy (mobs), pasture (animals), their negations, in 6 x 2 x 3 families; solid for everything else; dark variants block light (opacity 255); enlightened emit light 15; torch placement and chest-opening rules | `base/material/glass/*`, `IPassingCallback`, `FusedQuartzType` | partial: blocks, light 15 for enlightened, resistance and painting done; no entity-dependent collision, no dark opacity | M (needs an entity-aware collision hook; SDK lists `entity_collision_bounds`) |
| 4.5 | Simple machines fall as `EntityFallingMachine` when the block below is air (simple alloy smelter, simple SAG mill, simple stirling) | `base/machine/entity/EntityFallingMachine`, `AbstractMachineBlock` line 328 | absent | S |
| 4.6 | Stirling generator ghost hint of valid fuels in the fuel slot | `TileStirlingGenerator`, spec 3.2.3 | absent | S |
| 4.7 | Painted blocks: painted sand falls, painted workbench opens crafting, painted pressure-plate entity types and silent variants, door painter template, `MobilityFlagForPaintedBlocksMixin` (pistons) | `BlockPaintedSand`, `BlockPaintedWorkbench`, `PressurePlatePainterTemplate`, `DoorPainterTemplate` | ported by templates; verify the sand and the piston flag in game | S (verify) |
| 4.8 | Experience and tank details already listed as "not 1:1" in README: IO overlay face outline, bank / tank in-world fluid light, vat window fade, tinted paint faces, enchanter modded costs, zombie bubbles BubbleFX | README "Workarounds", GAPS-HORIZON 3 | known, API-blocked or minor | S each |
| 4.9 | Attractor slime direction (sunrise#6124), wired charger real equipment slots (sunrise#5823) | README | blocked on Sunrise | - |

## 5. Conduits

All four types (power incl. enhanced / ender, liquid basic / pressurized / ender, item, redstone insulated) are ported with filters, signal filters, facades, probe copy / paste and the bundle screen. Missing:

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 5.1 | ME Conduit (normal and dense): joins an AE2 grid, channel usage, colour, per-side access | `conduit/me/*` | absent; AE2-Sunrise exists in this workspace but a cross-mod grid API is needed | L |
| 5.2 | Refined Storage conduit and RS crafting / crafting speed upgrades | `conduit/refinedstorage/*` | absent; no RS on Sunrise | skip |
| 5.3 | OpenComputers conduit | `conduit/oc/*` | absent; no OC on Sunrise | skip |
| 5.4 | Data Conduit (inventory panel link) | `invpanel/conduit` | in the invpanel branch | - |
| 5.5 | Species item filter (Forestry) | `integration/forestry` | N/A | skip |
| 5.6 | Conduit config values: `ConduitConfig` (19 values: item speeds, power tiers, render pixels, tick rates, facade settings) | `conduits/config/ConduitConfig` | defaults compiled in; see 7.1 | in 7.1 |

## 6. Loot, advancements, recipes

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 6.1 | Chest loot injection: the generated `enderio:chests/*` tables (10: mineshaft, desert pyramid, end city, igloo, jungle temple and dispenser, nether bridge, dungeon, blacksmith, mansion) exist in `data/enderio/loot_table/chests/` but nothing adds them to the vanilla tables, so Ender IO loot never generates | `base/loot/LootManager` (`injectTables`, `PersonalConfig.lootGeneration`) | absent: no `data/minecraft/loot_table` overrides, no loot modifier; SDK lists `loot_table_load` and loot modifiers | S-M |
| 6.2 | Loot functions: `SetRandomEnergy`, `SetRandomUpgrade`, `UseThings`, `Potion`, `LootSelector` | `base/loot/*` | absent (see 1.15, 3.10) | in 1.15, 3.10 |
| 6.3 | Advancements (41 in the port vs the Java set): triggers use `inventory_changed` only | `assets/enderio/advancements` | ported; verify DS and infinity ones once those exist | S |
| 6.4 | XML recipe system (`config/enderio/recipes/user/*.xml`, `RecipeLoader`, `disabled` flags, `loadCoreRecipes`) | `base/config/recipes/*` | different by design: Sunrise datapacks replace it; custom recipe types exist for the machines | - |
| 6.5 | Recipe tweaks in `misc.xml` (stick from 2 logs gives 16, chest from wood) | `recipes/misc.xml` | check `data/minecraft/recipe` (none shipped) | S |

## 7. Config, commands, keybinds, client UI

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 7.1 | Config: about 580 values in `*Config` (Dark Steel 175, Machines: farm 21, solar 25, spawner 16, Killer Joe 13, lava 14, tank, telepad, weather, vacuum...; Personal 29 + 18; Item 28; Enchantment 28; Teleport 16; Recipe 16; Block 14; Conduit 19; Invpanel 12; Infinity 9; Integration 12; Top 11) incl. behaviour switches (`rocketFuelIsExplosive`, `inWorldCraftingEnabled`, `yetaUseSneakMouseWheel`, `lootGeneration`, machine sounds and particles, `candyColors`) | `base/config/*`, `machines/config/*`, `conduits/config`, `powertools/config`, `invpanel/config` | absent: all defaults compiled in. SDK lists `config` / `config_dir` / `config_screen`; branch `port/clientcfg`: `config.rs` + generated table (579 values), `config/enderio/<modid>.json`, synced values sent on join; the travel, wireless, spawner, Killer Joe, vacuum, obelisk, solar, lava, generator, tank, vat, transceiver, charge, capacitor bank and conduit numbers read it. Other groups: call `config::int(config::k::X)` | L (mechanical; one `config.rs` with a typed table, then replace constants) |
| 7.2 | `/enderio config set / get / list / save / help` (dedicated server, OP) | `base/config/command/CommandConfig` | absent: `assets/enderio/commands` guide says "no commands"; branch `port/clientcfg`: `commands.rs` | M (after 7.1) |
| 7.3 | Keybinds (23): `inventory` (DS storage), `dsu` (DS screen), `glidertoggle`, `soundlocator`, `nightvision`, `stepassist`, `speed`, `jump`, `tnt`, `gogglesofrevealing`, `top` (N/A), `yetawrenchmode` (Y), `magnet`, `fovReset`, `fovUnReset`, `fovStore`, `fovRecall`, `fovPlus`, `fovMinus`, `fovPlusFast`, `fovMinusFast`; the Yeta mode key works as sneak + wheel / sneak + right click only | `base/handler/KeyTracker`, `FovZoomHandler` | absent: no key registration in `src/` (grep). SDK lists `register_key_mapping` and `fov_modifier`; branch `port/clientcfg`: `keys.rs` (Yeta wrench mode, the eight camera keys, FOV zoom); the DS and magnet keys are rows for their groups | M (FOV zoom M, the DS and magnet keys come with 1.x and 3.1) |
| 7.4 | Shift-detail tooltips and common lines for every item and block (`SpecialTooltipHandler`, `IAdvancedTooltipProvider`, 473 lang keys), burn-time tooltip on fuels, SAG grinding-ball multiplier tooltip, fluid-container tooltips | `base/gui/tooltip/*`, `SpecialTooltipHandler` | partial: only bank energy, tank fluid, soul vial mob, solar, travel, mobs, inventory charger lines in `lib.rs item_tooltip`; branch `port/clientcfg`: `tooltips.rs` (lang tooltips with Shift, fuels, grinding balls); the generator-screen fuel line and painted tooltip are not made | M |
| 7.5 | JEI categories: Stirling generator (fuels), Lava generator, Solar panel, Painter (every painter recipe), Wired charger, Weather obelisk, Infinity (fire / fire water on bedrock) | `machines/integration/jei/*Category`, `InfinityRecipeCategory` | absent (port has Alloy, Smelting, SAG, S'n'S, Soul binder, Vat, Enchanter, Tank, Combustion, Zombie, Ender generator, Grinding ball); branch `port/clientcfg`: all seven categories (`jei_cats.rs`) | M (7 small cards) |
| 7.6 | JEI extras: RF as an ingredient (`EnergyIngredient`), description category for DS items, item hiding registry (hide `itemEnderface` and hidden recipe ids from `hiding_*.xml`), ghost-ingredient drag into filter slots, advanced GUI handler (exclusion zones for side panels), `MobContainerSubtypeInterpreter` and `UpgradeItemSubtypeInterpreter` (vial and upgrade subtypes), recipe button replacement | `base/integration/jei/*`, `RecipeButtonHandler` | absent (the transfer handlers for machines exist, `transfer.rs`) | M |
| 7.7 | JEI "+" for tank, Stirling, wired charger, painter, weather obelisk | `MachinesPlugin` | not made (README); not made: the tank, Stirling, wired charger, painter and weather obelisk "+" need their menus mapped in `transfer.rs` | S |
| 7.8 | Guide: pages for the unported ids point to `systems/inactive.md`; the 2 branches fix theirs; new pages needed for everything in sections 1 to 4 (en, de, ja, ru, short) | `assets/enderio/ae2guide` | partial | M (per group) |
| 7.9 | Jade lines for the newly ported blocks (obelisks, vacuums, solar, buffers, spawners): verify `top.rs` covers their kinds | `integration/top/TOPCompatibility` | verify; branch `port/clientcfg`: painted-with, XP, range, mobs, item count and channels added to `top.rs` | S |
| 7.10 | Cosmetics: GUI background branding, animated gear and ender armour, conduit pixel width, candy colours, Christmas / Space Day splash and special font (`SpecialFont`), `DevVersionWarningHandler`, diagnostics (`ProfilerAntiReactor`, `ConduitNeighborUpdateTracker`) | `base/handler/*`, `base/diagnostics/*` | skip (not behaviour); GUI branding is S if wanted | - |

## 8. Cross-mod (optional, other Sunrise ports exist in this workspace)

| # | What | Java class | State | Size |
|---|---|---|---|---|
| 8.1 | Tinkers' Construct: molten Ender / Glowstone / Redstone / metals (alloys), smeltery casting recipes for Ender IO alloys, modifiers (`TraitTeleport`, `TraitPickup`), the Ender IO book, `TicMaterials` | `integration/tic/*` | absent; TinkersConstruct-Sunrise is in `rel/` | M-L, only with that port's API |
| 8.2 | AE2: Ender IO hoes (certus / nether quartz hoe) for the farming station | `integration/ae2/AE2Util` | with the farming branch | S |
| 8.3 | ME conduit: see 5.1 | | | L |
| 8.4 | Other mods' farmers, ore dust compat, BuildCraft / TE tool providers, IC2 / Mekanism / Botania / Thaumcraft hooks (about 40 classes) | `base/integration/*` | N/A on Sunrise | skip |

## 9. Already known and documented in README / STATUS (not new)

Wired charger equipment slots (sunrise#5823), attractor slime (#6124), paint faces untinted (#5081, #1106), IO overlay face outline, fluid gauge tiling (#6123), spawner mob inside (#5275, #6127, #6042), in-world transceiver portal fade, `DrawContext::entity` for the spawner, Forge spawn checks, Server texts in English, Baubles slots.

## 10. Suggested split into independent port groups

Each group has its own module files; shared files (`lib.rs`, `util.rs`, `machine.rs`, `lang`, guide) get small additive edits only. Do after the `automation` and `invpanel` branches are merged.

| Group | Contents | New modules | Touches | Total size | Depends on |
|---|---|---|---|---|---|
| **G1 Dark Steel** | section 1 whole (framework, armour, tools, sword and skull drops, upgrades, DSU screen, anvils, repair and upgrade recipes, DS tooltips, DS keys, layers, helmet painter, loot functions) and 3.12 | `darksteel/` (mod.rs, energy.rs, upgrades.rs, armor.rs, tools.rs, screen.rs, anvil.rs, render.rs) | `inv_charger.rs` (reuse Empowered), `travel/items.rs` (travel upgrade), `recipes` data, 3.10 shares the capacitor NBT | L (about 4,000 lines; split inside: framework + armour + upgrades first, tools and screen second) | none |
| **G2 World and fluids** | section 2 (fluid effects, infinity block, in-world infinity crafting, insulation, potions, ladder, obsidian), 3.1 magnet, 3.2 Enderios, 3.3 + 3.4 skulls, 3.5 owl egg, 3.6 spawner break, 6.1 loot injection, 4.5 falling machines | `world_fx.rs`, `infinity.rs`, `magnet.rs`, `skull.rs`, `loot.rs` | `data/enderio/sunrise/fluid/*`, loot tables, `fog.rs` (reuse infinity powder), `vacuum.rs` (magnet util) | M-L (about 1,800 lines) | 3.4 skull chance model shares constants with G1 (do 3.4 in G2 with the vanilla chance only; G1 adds the DS terms) |
| **G3 Machines and renderers** | 4.1 Niard, 4.2 bank display, 4.3 enchanter book / wired charger items / vat / soul binder renders, 4.4 fused glass passing, 4.6 Stirling ghost, 3.7 wrench rotate, 3.8 probe on machines, 3.9 filters from the item, 3.10 loot capacitors | `niard.rs`, `machine_render.rs`, `glass.rs`, `probe.rs` | `machine.rs` `MACHINES` table (Niard row), `bank.rs`, `conduits/filters.rs` (hand opening), `top.rs` | L (about 2,500 lines) | none |
| **G4 Client, config, JEI, guide** | 7.1 config and 7.2 command, 7.3 non-DS keys and FOV zoom, 7.4 tooltips, 7.5 to 7.7 JEI, 7.8 guide pages for G1 to G3 as they land, 7.9 Jade check | `config.rs`, `commands.rs`, `keys.rs`, `tooltips.rs`, `jei_cats.rs` additions, `tools/extra/` JEI JSON | every module reads config later (mechanical swap), so land the table first | L (about 2,500 lines, mostly mechanical) | G1 to G3 for their config entries and JEI / guide pages; the config table and tooltips can start now |
| **G5 Cross-mod (optional)** | 5.1 / 8.3 ME conduit against AE2-Sunrise, 8.1 TiC fluids and recipes | `me_conduit.rs`, `tic.rs` | `conduits/model.rs` (a fifth conduit kind), AE2-Sunrise API | L | needs those ports' public API; start only if the user wants it |

Order of value for a "feature-complete" claim: G1 (about 70 dead ids), then G2 (many small visible behaviours), then G3, then G4, then G5.
