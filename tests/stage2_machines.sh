#!/bin/bash
# Stage 2: machines and banks. A creative bank powers an alloy smelter (vanilla smelting) and a SAG mill; a Stirling
# generator burns coal into a basic bank; a hopper feeds the smelter through ITEMS; a Powah-free check of the ENERGY cap.
. /z/AE2Converter-build/fork/ctl_enderio.sh
c command "gamerule send_command_feedback true" >/dev/null
c command "fill -30 69 -30 -10 75 -10 air" >/dev/null
c command "fill -30 68 -30 -10 68 -10 stone" >/dev/null
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:300] or d)"; }
run "setblock -20 69 -20 enderio:creative_capacitor_bank"
run "setblock -19 69 -20 enderio:alloy_smelter"
run "setblock -21 69 -20 enderio:sag_mill"
run "item replace block -19 69 -20 container.4 with enderio:basic_capacitor"
run "item replace block -19 69 -20 container.0 with minecraft:raw_iron 6"
run "item replace block -21 69 -20 container.6 with enderio:basic_capacitor"
run "item replace block -21 69 -20 container.0 with minecraft:iron_ore 2"
# Stirling into a basic bank.
run "setblock -15 69 -20 enderio:stirling_generator"
run "setblock -14 69 -20 enderio:basic_capacitor_bank"
run "item replace block -15 69 -20 container.1 with enderio:basic_capacitor"
run "item replace block -15 69 -20 container.0 with minecraft:coal 4"
# A hopper under a chest feeds a second smelter (ITEMS capability).
run "setblock -19 69 -16 enderio:simple_powered_furnace"
run "setblock -20 69 -16 enderio:creative_capacitor_bank"
run "setblock -19 70 -16 minecraft:hopper[facing=down]"
run "setblock -19 71 -16 minecraft:chest"
run "item replace block -19 71 -16 container.0 with minecraft:raw_gold 3"
sleep 25
for p in "-19 69 -20" "-21 69 -20" "-15 69 -20" "-14 69 -20" "-19 69 -16"; do echo "== $p"; run "data get block $p"; done
