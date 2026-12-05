# Ender IO in-game tests (Sunrise main 54595dff31, 2026-11-29)

Offscreen, muted, profile `eiomain`, Ender IO alone, a new creative world per round. Driver `rel/eio-round.ps1`;
round files and full logs are kept with the test tools.

| area | result | evidence | broken / notes |
|---|---|---|---|
| Start-up, new world | pass | every round: 0 panics, 0 `/ERROR]` lines | fixed: shield-decoration recipes used a 1.21 serializer name, a fatal load error on this base (5e36330) |
| Screens, 67 machines and blocks (rounds 1e, 2) | pass | `interact` answers `container` for every machine with a Java GUI | fixed: travel anchor, telepad and dialing device had no menu type file, so no screen (in this batch) |
| Blocks with no screen in Java | pass | inventory chests, block detectors, energy gauge, reservoirs, solar panels, single telepad answer `playing` | as Java (openGui false / unformed) |
| Death urn | pass | the owner's empty click removes it | as Java |
| Ticking | pass | power monitor, creative spawner, block detector, XP obelisk, vacuum chest change state; machines below run | |
| Power from a bank to machines | pass | creative bank placed last still feeds the SAG mill, alloy smelter, S'n'S, furnace (round 7) | |
| Machines without a capacitor | pass (as Java) | SAG mill, alloy smelter, Stirling stay idle with no capacitor (round 6) | |
| Simple powered furnace | pass | 2 raw iron -> 2 iron ingots (round 6) | |
| SAG mill | pass | 4 coal -> 5 powdered coal (round 7) | |
| Alloy smelter | pass | iron + coal dust + obsidian -> dark steel ingot (round 7) | |
| Slice'n'Splice | pass | Z-Logic controller made, axe and shears worn (damage 5 / 3) (round 7) | |
| Stirling generator -> capacitor bank | pass | basic bank 0 -> 52 560 uI (round 7) | |
| Save / reload | pass | round 8 reopened round 7's world: same items, recipe in progress kept, energy kept and still rising | |
| Frame time with 33-34 machines | pass so far | ~240 fps, CPU 3.8-4.1 ms/frame, p99 6.5-7.5 ms, per group of 6 machines no change | baseline without Ender IO still to measure; first numbers were capped by the game's AFK limiter (driver fixed) |
| Energy conduit | pass | creative bank -> 3 energy conduits -> powered furnace: 3 raw iron smelted (round 9) | |
| Item, fluid, redstone conduits: connect | pass | placed by a player, each joins its neighbours and the chests / tanks / lever and lamp (`east=true,west=true`) (round 9) | |
| Item, fluid, redstone conduits: transfer | to do | nothing moves with the default modes, as Java (item: INPUT both ends; redstone: OUTPUT reads only, `InsulatedRedstoneConduit.getDefaultConnectionMode`); needs a wrench-set mode test | |
| Dark Steel tools, armour, upgrades | to do | | |
| Vat, soul binder, combustion generator, powered spawner chains | to do | | |
| Redstone and mob groups | to do | | |
| Telepad 3x3 formation | to do | `/fill` does not form it; needs placement by a player | |
| Paint and facades as their own model | gap (Sunrise API) | | sunrise#5081 / #1106 not landed |
