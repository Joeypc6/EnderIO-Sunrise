#!/bin/bash
# Stage 3: conduits, through the fork's capabilities.
# Energy: creative bank -> 3 energy conduits -> alloy smelter (gets energy). Items: chest -> 3 item conduits -> chest
# (Java's default: nothing moves until a face extracts; extraction is set in the screen, a manual step).
# Fluids: a fluid tank with water -> 3 fluid conduits -> tank. Redstone: lever beside redstone conduits.
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:500] or d)"; }
run "gamerule send_command_feedback true"
run "fill -30 69 -44 -10 75 -32 air"
run "fill -30 69 -44 -10 75 -32 air"
run "fill -30 68 -44 -10 68 -32 stone"
run "clear @p"
for it in energy_conduit item_conduit fluid_conduit redstone_conduit; do run "give @p enderio:$it 16"; done
c tp -20 72 -30 >/dev/null
line() { # $1 item, $2 z
  for x in -24 -23 -22; do c tp $x 69 $(($2 + 2)) >/dev/null; c place $x 69 $2 --item enderio:$1 2>&1 | python -c "import sys,json; d=json.load(sys.stdin); print(d.get('placed') or d.get('block') or str(d)[:160])"; done
}
# Energy at z=-35.
run "setblock -25 69 -35 enderio:creative_capacitor_bank"
line energy_conduit -35
run "setblock -21 69 -35 enderio:alloy_smelter"
run "item replace block -21 69 -35 container.4 with enderio:basic_capacitor"
# Items at z=-38.
run "setblock -25 69 -38 minecraft:chest"
run "item replace block -25 69 -38 container.0 with minecraft:cobblestone 32"
line item_conduit -38
run "setblock -21 69 -38 minecraft:chest"
# Fluids at z=-41.
run "setblock -25 69 -41 enderio:fluid_tank"
line fluid_conduit -41
run "setblock -21 69 -41 enderio:fluid_tank"
# Extraction as the bundle screen sets it (source face "Always active", far face Insert), then a neighbour change
# so the networks read it again.
c command 'data modify block -24 69 -38 conduits[0]."extRM.WEST" set value 0' >/dev/null
c command 'data modify block -22 69 -38 conduits[0].conModes set value [B;4b,4b,4b,4b,4b,0b]' >/dev/null
run "item replace block -25 69 -41 container.0 with minecraft:water_bucket"
c command 'data modify block -24 69 -41 conduits[0]."extRM.WEST" set value 0' >/dev/null
for p in "-24 70 -38" "-22 70 -38" "-24 70 -41"; do run "setblock $p stone"; done
sleep 15
echo "EXPECT: energy in the smelter, 32 cobblestone in the far chest, about 1000 mB (no more) split between tanks and conduits"
run "data get block -21 69 -35 energy"
run "data get block -21 69 -38 Items"
run "data get block -25 69 -41 tank"
run "data get block -21 69 -41 tank"
for p in "-23 69 -35" "-21 69 -35" "-23 69 -38" "-23 69 -41"; do echo "== $p"; run "data get block $p"; done
c tp -20 73 -30 >/dev/null; c look-at block -23 69 -38 >/dev/null; c screenshot 'Z:\AE2Converter-build\fork\eio\s3.png' >/dev/null
