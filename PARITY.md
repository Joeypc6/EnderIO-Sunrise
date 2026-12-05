# Ender IO on Sunrise: parity with Java Ender IO 5.3.72

Audited 2026-12-05 on the development branch `port/batch2` (Sunrise main 54595dff31), which is not yet in this repository: the source here is the earlier 814d486 line. Statuses come from the code and from 13 in-game test rounds (their log, `TESTS-INGAME.md`, comes with that branch): Same needs in-game evidence; code that is ported but not yet checked in game is Untested.

**Parity: 16% (24 of 149 rows Same).**

| Status | Rows |
|---|---|
| Same | 24 |
| Differs | 9 |
| Missing | 0 |
| Engine-blocked | 3 |
| Untested | 113 |

| Area | Feature | Status | Notes |
|---|---|---|---|
| Machine | simple powered furnace | Same | 2 raw iron -> 2 iron ingots (round 6) |
| Machine | simple alloy smelter | Untested | screen opens in game; function not yet checked |
| Machine | alloy smelter | Same | iron + coal dust + obsidian -> dark steel (round 7) |
| Machine | enhanced alloy smelter | Untested | screen opens in game; function not yet checked |
| Machine | simple sag mill | Untested | screen opens in game; function not yet checked |
| Machine | sag mill | Same | coal -> powdered coal with bonus (round 7) |
| Machine | enhanced sag mill | Untested | screen opens in game; function not yet checked |
| Machine | simple stirling generator | Untested | screen opens in game; function not yet checked |
| Machine | stirling generator | Same | coal burned, bank charged 0 -> 52 560 uI (round 7) |
| Machine | combustion generator | Untested | screen opens in game; function not yet checked |
| Machine | enhanced combustion generator | Untested | screen opens in game; function not yet checked |
| Machine | zombie generator | Untested | screen opens in game; function not yet checked |
| Machine | franken zombie generator | Untested | screen opens in game; function not yet checked |
| Machine | ender generator | Untested | screen opens in game; function not yet checked |
| Machine | vat | Untested | screen opens in game; function not yet checked |
| Machine | enhanced vat | Untested | screen opens in game; function not yet checked |
| Machine | soul binder | Untested | screen opens in game; function not yet checked |
| Machine | slice and splice | Same | Z-Logic controller made, tools worn (round 7) |
| Machine | enchanter | Untested | screen opens in game; function not yet checked |
| Machine | fluid tank | Untested | screen opens in game; function not yet checked |
| Machine | pressurized fluid tank | Untested | screen opens in game; function not yet checked |
| Machine | simple wired charger | Untested | code ported; armour and off-hand slots drawn from the player (real menu slots need sunrise#7130 on the pin) |
| Machine | wired charger | Untested | code ported; armour and off-hand slots drawn from the player (real menu slots need sunrise#7130 on the pin) |
| Machine | enhanced wired charger | Untested | code ported; armour and off-hand slots drawn from the player (real menu slots need sunrise#7130 on the pin) |
| Machine | painting machine | Untested | screen opens in game; function not yet checked |
| Machine | item buffer | Untested | screen opens in game; function not yet checked |
| Machine | power buffer | Untested | screen opens in game; function not yet checked |
| Machine | omni buffer | Untested | screen opens in game; function not yet checked |
| Machine | creative buffer | Untested | screen opens in game; function not yet checked |
| Machine | impulse hopper | Untested | screen opens in game; function not yet checked |
| Machine | lava heat exchanger | Untested | screen opens in game; function not yet checked |
| Machine | power monitor | Untested | screen opens in game; function not yet checked |
| Machine | advanced power monitor | Untested | screen opens in game; function not yet checked |
| Machine | dimensional transceiver | Differs | doesn't report the receivers' neighbours' tanks to other mods (getTankProperties); filling works. Reachable with the current API, to do |
| Machine | powered spawner | Engine-blocked | works in code; the mob turning inside isn't drawn: sunrise#5275 |
| Machine | creative spawner | Untested | screen opens in game; function not yet checked |
| Machine | killer joe | Untested | screen opens in game; function not yet checked |
| Machine | attractor obelisk | Untested | slimes steered with SlimeMoveControl.setDirection (sunrise#6124, in Dev 814d486); not yet checked in game |
| Machine | aversion obelisk | Untested | screen opens in game; function not yet checked |
| Machine | relocator obelisk | Untested | screen opens in game; function not yet checked |
| Machine | inhibitor obelisk | Untested | screen opens in game; function not yet checked |
| Machine | weather obelisk | Untested | screen opens in game; function not yet checked |
| Machine | xp obelisk | Untested | screen opens in game; function not yet checked |
| Machine | vacuum chest | Untested | screen opens in game; function not yet checked |
| Machine | xp vacuum | Untested | screen opens in game; function not yet checked |
| Machine | farming station | Untested | screen opens in game; function not yet checked |
| Machine | crafter | Untested | screen opens in game; function not yet checked |
| Machine | simple crafter | Untested | screen opens in game; function not yet checked |
| Machine | inventory panel | Untested | screen opens in game; function not yet checked |
| Machine | inventory panel sensor | Untested | screen opens in game; function not yet checked |
| Machine | niard | Untested | screen opens in game; function not yet checked |
| Machine | capacitor slot requirement | Same | machines without a capacitor stay idle (round 6) |
| Machine | side IO, redstone modes | Untested | code ported |
| Machine | enhanced two-block machines (top half) | Untested | placed in game; formed look not checked |
| Block | basic / capacitor / vibrant capacitor banks | Same | basic bank charged by a Stirling (round 7) |
| Block | creative capacitor bank | Same | powers neighbours, also those placed before it (round 7) |
| Block | bank multiblock joining | Untested | code ported |
| Block | energy gauge | Untested | places; no screen, as Java |
| Block | travel anchor | Untested | screen opens (round 6); travel not checked |
| Block | telepad 3x3 | Untested | single telepad places; forming not checked |
| Block | dialing device | Untested | screen opens (round 6) |
| Block | solar panels (4 tiers) | Untested | place; generation not checked |
| Block | reservoir / omni reservoir | Untested | place, no screen as Java |
| Block | inventory chests (9 sizes) | Untested | place, no screen as Java |
| Block | death urn and graves | Same | the owner's click removes an empty urn, as Java (round 1) |
| Block | block detector / silent block detector | Untested | ticks and powers in game; detection not checked |
| Block | self-resetting levers (10) | Untested | code ported |
| Block | electric lights, light nodes | Untested | code ported |
| Block | exit rail | Untested | code ported |
| Block | cold fire and igniter | Untested | code ported |
| Block | charges (concussion, confusion, ender) | Untested | code ported |
| Block | enderman / tormented / reanimated heads | Untested | code ported |
| Block | dark steel / end steel bars, ladder, door, trapdoor | Untested | code ported |
| Block | dark steel anvils (3 states) | Untested | code ported; config values wired on port/config-keys |
| Block | dark paper anvils | Untested | code ported |
| Block | fused glass / quartz families (16 colours each, holy/unholy/pasture) | Differs | dark variants don't block all light (no light-opacity API) |
| Block | painted blocks (stairs, slabs, fences, walls, plates, sand, glowstone...) | Engine-blocked | paint drawn by the block, not as the paint's model: sunrise#5081, sunrise#1106 |
| Block | conduit facades / hardened facades | Engine-blocked | same as painted blocks: sunrise#5081, sunrise#1106 |
| Block | decoration blocks (37) | Untested | code ported |
| Block | infinity blocks, fog | Differs | rain handling and climbing speed hooks missing (no API) |
| Block | industrial insulation | Untested | code ported |
| Block | metal storage blocks (13 alloys) | Untested | code ported |
| Block | Ender IO fluids (13 molten, glowgas, nutrients...) | Differs | no light level on fluids; flow direction of light fluids not reproduced (no API) |
| Conduit | energy conduits (3 tiers) | Same | creative bank -> 3 conduits -> furnace smelted (round 9) |
| Conduit | item conduits | Untested | connect in game; transfer needs extraction mode set in the settings screen, not yet checked |
| Conduit | fluid conduits (basic, ender) | Untested | connect in game; transfer not checked |
| Conduit | insulated redstone conduit | Untested | connects; default modes match Java; signal transfer not checked |
| Conduit | data conduit | Untested | code ported |
| Conduit | ME conduit (with AE2) | Untested | code ported; AE2 link built without the AE2 pack |
| Conduit | conduit settings screen, Yeta wrench | Same | wrench changes connection modes (round 13b) |
| Conduit | item / fluid / signal filters | Untested | code ported |
| Conduit | speed upgrades and downgrades | Untested | code ported |
| Conduit | conduit probe | Untested | code ported |
| Item | dark steel pickaxe, axe, sword | Same | axe cut a log, 1 durability (round 10); sword and pick equip |
| Item | dark steel armour (4 pieces) | Same | equips with Java durability (round 10) |
| Item | end steel tools and armour | Untested | code ported |
| Item | dark steel bow, shears, crook, treetap, backhoe | Untested | code ported |
| Item | dark and end steel shields | Untested | code ported, banner patterns on port/batch2 |
| Item | Dark Steel upgrades (50, anvil applied) | Untested | code ported |
| Item | player layers (glider, elytra, solar, cape) | Untested | code ported on port/batch2 |
| Item | Staff of Travelling, travel and blink | Untested | code ported |
| Item | electromagnet | Untested | code ported, with its key |
| Item | inventory charger (4 tiers) | Untested | code ported |
| Item | soul vial, broken spawner | Untested | code ported |
| Item | experience rod | Untested | code ported |
| Item | coordinate selector, location printout | Untested | code ported |
| Item | inventory panel remotes (3) | Differs | the ender remote doesn't open across dimensions (no API) |
| Item | capacitors (basic, double, octadic, loot) | Same | basic capacitor makes machines run (round 7) |
| Item | grinding balls (13) | Untested | code ported |
| Item | ingots, nuggets, gears, crystals, powders, materials | Untested | code ported; dark steel ingot made in game |
| Item | Enderios (cake food) | Untested | code ported |
| Item | Yeta wrench | Same | changes conduit modes (round 13b) |
| Recipe type | alloy smelting | Same | made in game (round 7) |
| Recipe type | SAG milling | Same | made in game (round 7) |
| Recipe type | slicing | Same | made in game (round 7) |
| Recipe type | soul binding | Untested | data and code ported |
| Recipe type | fermenting (vat) | Untested | data and code ported |
| Recipe type | enchanting | Untested | data and code ported |
| Recipe type | painting | Untested | data and code ported |
| Recipe type | tanking | Untested | data and code ported |
| Recipe type | wired charging | Untested | data and code ported |
| Recipe type | Stirling fuels | Same | made in game (round 7) |
| Recipe type | combustion fuels and coolants | Untested | data and code ported |
| Recipe type | weather obelisk | Untested | data and code ported |
| Recipe type | shield decoration | Same | fixed to 26.3's serializer; game loads (5e36330) |
| Recipe type | misc.xml tweaks (sticks, chest, hopper from logs) | Untested | added on port/batch2 |
| Mechanic | power network (banks, conduits, machines) | Same | energy moves bank -> conduit -> machine (round 9) |
| Mechanic | save and reload of machines | Same | items, recipe progress and energy kept (round 8) |
| Mechanic | machine ticking, active state | Same | state changes after placing (rounds 1-2) |
| Mechanic | enchantments (Repellent, Soulbound, Withering, Decay, Shimmer) | Untested | code ported |
| Mechanic | loot chest injection | Untested | code ported |
| Mechanic | mob drops (skulls, ender pearls with the dark sword) | Untested | code ported |
| Mechanic | powered spawner spawn checks | Untested | uses Sunrise's spawn-rule query on the newer base |
| Mechanic | falling simple machines and inventory panel | Untested | code ported |
| Mechanic | magnet pulling | Untested | code ported |
| Mechanic | graves on death | Untested | code ported |
| Config | 579 Java config values | Differs | 443 read on port/batch2, 34 more on port/config-keys; 102 have no 26.x meaning or need APIs (listed in the agent report) |
| Config | right-click place with a tool, slot-zero places eight | Untested | done with vanilla key mapping clicks (next hotbar slot, use, back); needs a real-input game test |
| Command | /enderio config (list, get, set, save) | Untested | code ported |
| Command | /enderio help pages | Untested | code ported |
| Integration | JEI categories and recipe '+' | Untested | code ported; JEI moves to Sunrise's built-in JEI on the newer base |
| Integration | JEI energy ingredient, block scenes | Differs | shown as text and icons (JEI-Sunrise has no custom ingredient type) |
| Integration | Jade probe lines | Untested | code ported |
| Integration | GuideME W guide (53 pages x 4 languages) | Untested | pages ship; not opened in game this round |
| Integration | Tinkers' Construct: fluids, recipes | Untested | data ported |
| Integration | Tinkers' Construct: materials, modifiers | Differs | registered through tconstruct::api; six TiC 1.12 traits are empty shells |
| Integration | AE2 ME conduit | Untested | code ported |
| World | world generation | Same | Ender IO 5.3.72 adds no world generation; none here |
| Performance | 35 machines idle | Differs | about 0.9 ms per server tick and 0.14 ms per frame, over the 0.1 ms target |
