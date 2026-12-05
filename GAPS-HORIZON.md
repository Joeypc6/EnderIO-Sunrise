# Ender IO: Sunrise port vs the Horizon port (read-only audit, 2026-11-26)

OLD = the Horizon port's `mixins/enderio/*.rs` (enderio.rs, enderio_machines.rs,
enderio_conduits.rs, enderio_filters.rs, enderio_signal_filters.rs, enderio_facades.rs, enderio_blast.rs,
enderio_particles.rs, enderio_ui.rs; PLAN.md).
NEW = `src/*` (README.md).

Method: both ports were compared function by function (names, NBT keys, lang keys, constants, hooks) and PLAN.md /
spec-machines.md against the README. The NEW port follows the OLD logic line for line for the machine framework,
capacitors, all 17 machines, the bank, the conduits (item, fluid, energy, redstone), the 11 filter kinds, signal
filters, facades, probe, wrench, soul vial, Jade and the guide (same 16 pages, same 4 languages, same scenes as OLD's
content). The NBT-key and lang-key sets are identical apart from the entries below. So the gap list is short.

## 1. Gaps: OLD has it, NEW lacks it

| # | Feature | Where in OLD | State in NEW | Note |
|---|---|---|---|---|
| 1 | Machine particles: smoke on every active machine (4 puffs at the top corner), SAG mill and Stirling front smoke, Stirling lava drip when lava-fired, combustion generator puffs (enhanced: 3 clusters of 5), zombie / franken / ender generator bubbles | enderio_particles.rs `animate`, `block` (randomDisplayTick, 667 samples within 16 and 32) | missing | NEW has no particle code at all (grep: nothing but one comment in machines2.rs). Sounds are ported, particles are not. |
| 2 | Explosions keep a machine's / bank's contents and honour Java's 1 / size drop chance | enderio.rs `bank_drop`, `machine_item_data`, the `eio-drops` hook; enderio.rs `block_drops` reads the block entity before the removal; be_removed.rs | partial | NEW builds the drop item only in `breaking` (lib.rs, player break). An explosion, piston, `/fill` destroy: slots spill from the fork, config, energy and the bank's stored energy are lost, a plain item drops. Needs a `pre_remove_side_effects`-style hook on the machine and bank blocks (the bundle already uses one, conduits/mod.rs). |
| 3 | Zombie generator and Ender generator JEI categories (ZombieGeneratorRecipeCategory, EnderGeneratorRecipeCategory: 2000 mB tank, rate at level 1, 12 / 96 t/mB), Frank'n'Zombie as a station | enderio_machines.rs `jei_tabs` (loop over `zombie` / `ender`), `CATALYSTS` | missing | jei_cats.rs registers 8 categories (SAG, S'n'S, soul binder, vat, enchanter, tank, combustion, grinding ball) plus alloy / smelting files; none for the three generators. |
| 4 | JEI tank cards for XP-logic recipes show the real fluid amount (`xp` amount x 20, `levels` via exp_for_level, `xpbottle` x 20 x 7) | enderio_machines.rs `jei_tabs` (the `shown` match) | different | jei_cats.rs draws `fluid.amount` raw: the experience-bottle recipe shows 1 mB instead of 140. The server's `tank_amount` (machines2.rs) is right; only the card is wrong. |
| 5 | JEI soul binder card: XP tooltip over the result ("XP: n (L levels)") and the lang keys `enderio.jei.soulbinder.xp` | enderio_machines.rs `jei_tabs` (soul) | different | NEW shows "N levels" text and the soul list on hover; the XP amount is not shown. Minor. |
| 6 | JEI combustion card layout: flame overlay, coolant `t/mB` and fuel `t/mB` texts under the tanks, rate text | enderio_machines.rs `jei_tabs` (combustion) | different | NEW prints "ppt µI/t" and "ticks/bucket" at its own positions and no flame; the coolant's ticks per mB is not computed (CombustionMath temperature formula). |
| 7 | Enchanter: min cost and max level of every enchantment from the registry (modded ones too) | enderio_machines.rs `enchant_preview` (reads the game's enchantment table) | partial | machines2.rs `ench_data` is a table of vanilla names plus Ender IO's four; any other enchantment falls back to cost base 1, per level 10, max level 1 (cheap, level I only). README admits it. |
| 8 | Hardened facade blast rules: the wither-skull cap (0.8 of the base) and the waterlogged floor (fluid resistance 100) | enderio_blast.rs (copy of exploded_positions), PLAN "Gated 2026-11-11" | partial | NEW swaps the block to `conduit_bundle_hardened` (resistance 60, facades.rs); the two special cases in `getExplosionResistance` are not reproduced. Wither immune tag handling is the engine's. |
| 9 | Bundle / filter screen changes without reopening the menu (tab, filter screen) | enderio_screen.rs `set_layout`, enderio_conduits.rs `client_slot` | different | NEW reopens the menu on a tab or filter-screen change (README). Behaves the same except the cursor stack and the panel position may reset on reopen; not tested for item loss. |
| 10 | Server texts translated from the player's language | OLD used English too (enderio_conduits.rs `lang`) | same | listed only so it is not re-reported. |

Items that look like gaps but are not (NEW matches OLD): side IO, IO overlay with drag / zoom / face toggle, slot tints,
redstone picker, Shift-click, power bar, all machine screens and tooltips, void modes, vat dump / void, soul binder "Use
Player XP", enchanter per-level JEI cards, bucket cards of the tank, sound loops (same files, volumes, periods), Jade
lines and options (`plugin_enderio.redstone`, `plugin_enderio.side_config`), the item conduit numbers (4 items, speed
4 + 4 x min(n, 15), 27 slots a try, deficit 10 x moved / max), fluid conduit bucket clicks, filter wheel and ghost
slots, probe copy / paste, Yeta wrench display modes and HUD, creative bank, 2 s energy averages.

## 2. What NEW has that OLD lacked

- Real world fluids and buckets for the ten Ender IO fluids (OLD used a custom capability and paper buckets).
- Energy, items, fluids through the fork's `ENERGY` / `ITEMS` / `FLUIDS` / `ITEM_*` capabilities: every other fork mod
  (Powah, Iron Furnaces, hoppers) interoperates without injections.
- JEI "+" into machines (transfer.rs, server side, `dry_run` with Missing / NoRoom): alloy smelters, SAG, S'n'S, soul
  binder, vat, enchanter.
- Enchantments Repellent, Soulbound, Withering, Decay, Shimmer as data plus enchants.rs (OLD had none; its content
  report said "the native mod registers them").
- Painted blocks draw their paint and keep it when placed (paint.rs; OLD drew plain templates).
- Redstone conduits wire-connect per side (`should_redstone_wire_connect_to`) and read per-face signal (`LevelRef::signal`);
  OLD turned redstone dust to every bundle and used a best-signal approximation.
- Conduit bundle Jade lines (the conduit under the crosshair, its buffer or fluid).
- Wired charger armour and off-hand slots drawn from the player's equipment; enchanter result slot refuses pickup
  for a player who cannot pay (`may_pickup`, lib.rs); exact slot rules with the menu's own slots (alloy mode, binder,
  S'n'S, vat, painter).
- `/enderio` commands menu (GuideME, 2 languages) and `assets/enderio/commands`.
- Menu data kept across saves (`merge_keep`), a workaround for the fork; LAN guest tests; tests for enchantments.
- Per-hardness 10x for hardened facades through `player_break_speed` and a real block resistance of 60.

## 3. Features both lack (README admits)

- In-world renderers of the tank's and the zombie generator's fluid (also soul binder / charger items, vat working
  state, tank light from fluid luminosity).
- The IO overlay's selected-face outline.
- The dark steel upgrades' tank recipes (DSU logic).
- `/enderio config ...` and every Forge config value (defaults compiled in).
- Facade place sound (stone's), server text in English only, tinted paint faces drawn untinted, fluid gauges drawn
  tiled, vat window switches fluid halfway, modded-enchantment costs (see 1.7).
- JEI "+" for tank, Stirling, wired charger, painter and weather obelisk.

## 4. Features both lack (not in either README; found by the audit)

- **Most of the content has no behaviour.** The generator writes 941 blocks / 1,204 items, but only machines, banks,
  conduits, filters, probe, wrench, soul vial, painter targets and the enchantments run code. No behaviour for: dark
  steel tools, armour and upgrades (the sword, bow, anvil...), travel anchor / teleport staff / rod of return,
  attractor, aversion and relocator obelisks, powered spawner and creative spawner, Killer Joe, solar panels, crafter,
  power monitors, creative buffer, inventory panels, vacuum chest, XP vacuum, farming station, reservoir / Niard,
  wireless charger and antennas, cold fire, concussion / confusion charges, death urn, xp obelisk, dialing device,
  dimensional transceiver, magnet, cap bank upgrades in loot.
- Bank display faces: data, wrench cycle and validation exist, but the in-world level bar / IO panel are not drawn.
- Simple alloy smelter / SAG / Stirling gravity (EntityFallingMachine, spec 2.0).
- Stirling generator ghost hint of valid fuels on slot 0 (spec 3.2.3).
- Yeta wrench non-sneak: `rotateBlock` on vanilla blocks and machines, painted-block paint rotation (spec 4.11).
- Conduit probe on machines, banks and other powered tiles, and the creative NBT dump (spec 4.10).
- Loot functions: `set_capacitor` (random capacitor stats), `set_random_dark_upgrade`, `set_random_energy`
  (`report.json` `loot_functions_native`, 29 entries). Loot capacitors drop as level 1.
- Item tooltips: capacitor stats, dark steel energy / upgrades (only the bank, soul vial and tank item have tooltips).
- Zombie generator bubble sound and BubbleFX.
- Item filter edited from the item in hand (needs a held-item menu; filters are edited from the bundle's gear button).
- Guide: 16 pages cover alloy smelter, SAG mill, capacitors, capacitor bank, conduits, glass, power and travel only; no page
  for the vat, soul binder, S'n'S, enchanter, tank, chargers, painter, generators, filters, probe, wrench or facades.
- Content notes from the generator: dark fused glass blocked light (opacity 255), `hasEffect` glint on crystals and
  powders, water-bottle and withering-arrow recipe inputs lose their potion/component.
