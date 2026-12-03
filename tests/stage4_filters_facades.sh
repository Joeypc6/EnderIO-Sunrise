#!/bin/bash
# Stage 4: facades and filters on the stage-3 lines (run stage3 first).
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:500] or d)"; }
run "clear @p"
run "give @p enderio:conduit_facade[minecraft:custom_data={paintSource:\"minecraft:stone\"}]"
run "give @p enderio:hardened_conduit_facade[minecraft:custom_data={paintSource:\"minecraft:oak_planks\"}]"
# A facade on the middle energy conduit: the bundle becomes a full block.
c tp -23 70 -33 >/dev/null; c select enderio:conduit_facade >/dev/null; c look-at block -23 69 -35 >/dev/null
c interact -23 69 -35 >/dev/null
c block -23 69 -35
run "data get block -23 69 -35 facadeType"
# A hardened facade on the middle item conduit, TNT beside it: the bundle stays.
c tp -23 70 -36 >/dev/null; c select enderio:hardened_conduit_facade >/dev/null
c interact -23 69 -38 >/dev/null
run "data get block -23 69 -38 facadeType"
run "summon minecraft:tnt -23 69 -37 {fuse:1}"
sleep 3
c block -23 69 -38
# A basic item filter in the extract filter slot only passes cobblestone (the filter's NBT as its screen writes it).
run "setblock -25 69 -38 minecraft:chest"
run "item replace block -25 69 -38 container.0 with minecraft:dirt 16"
run "item replace block -25 69 -38 container.1 with minecraft:cobblestone 16"
