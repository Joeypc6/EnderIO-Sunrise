#!/bin/bash
# Stage 3b: the bundle settings screen by mouse. Chest -> 3 item conduits -> chest; the source plate's screen
# opened by a right click on it, its extract redstone mode set to "Always active" through the picker, the far plate's
# Insert ticked through its screen. GUI is 427x240 (window 2240x1260): the 206x194 screen's origin is (110, 23).
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:300] or d)"; }
Z=-62
c command "fill -30 68 -66 -18 68 -58 stone" >/dev/null
c command "fill -30 69 -66 -18 74 -58 air" >/dev/null
c command "clear @p" >/dev/null
run "give @p enderio:item_conduit 8"
run "setblock -25 69 $Z minecraft:chest"
run "item replace block -25 69 $Z container.0 with minecraft:cobblestone 16"
run "setblock -21 69 $Z minecraft:chest"
for x in -24 -23 -22; do c tp $x 69 $((Z + 2)) >/dev/null; c place $x 69 $Z --item enderio:item_conduit >/dev/null; done
c select 9 >/dev/null
O="110 23"
shot() { c screenshot "Z:\AE2Converter-build\fork\eio\$1.png" >/dev/null; }
# The source plate (west face of -24): from above.
c tp -23.5 70 $((Z)).5 >/dev/null
c look-at -23.99 69.84 $((Z)).5 >/dev/null; c mouse right click >/dev/null; c wait 10 >/dev/null
c screen | head -c 120; echo
shot b1
# Extract redstone mode: the button (112,49) opens the picker; "Always active" is its top-left cell.
c click-at 230 80 >/dev/null; c wait 5 >/dev/null; c click-at 213 62 >/dev/null; c wait 5 >/dev/null; c close >/dev/null
# The far plate (east face of -22): Insert (22,6).
c tp -22.5 70 $((Z)).5 >/dev/null; c look-at -21.015 69.68 $((Z)).5 >/dev/null; c mouse right click >/dev/null; c wait 10 >/dev/null
c click-at 140 37 >/dev/null; c wait 5 >/dev/null; c close >/dev/null
c wait 300 >/dev/null
echo "EXPECT 16 cobblestone in the far chest:"; run "data get block -21 69 $Z Items"
# A basic item filter in the extract filter slot (301), its screen by the gear (112,92), cobblestone in ghost slot 1.
run "give @p enderio:basic_item_filter"; run "give @p minecraft:cobblestone 4"
run "item replace block -25 69 $Z container.0 with minecraft:dirt 8"; run "item replace block -25 69 $Z container.1 with minecraft:cobblestone 8"
run "item replace block -21 69 $Z container.0 with air"
c tp -23.5 70 $((Z)).5 >/dev/null; c look-at -23.985 69.68 $((Z)).5 >/dev/null; c mouse right click >/dev/null; c wait 10 >/dev/null
slot() { c inventory | python -c "import sys,json; d=json.load(sys.stdin); print([i for i,s in enumerate(d['hotbar']) if s.get('item')=='$1'][0])"; }
c click-slot $(slot enderio:basic_item_filter) >/dev/null; c click-slot 301 >/dev/null; c click-at 230 123 >/dev/null; c wait 10 >/dev/null
c click-slot $(slot minecraft:cobblestone) >/dev/null; c click-at 141 59 >/dev/null; c click-slot 1 >/dev/null; c close >/dev/null
c wait 400 >/dev/null
echo "EXPECT cobblestone only in the far chest, the dirt left:"; run "data get block -21 69 $Z Items"; run "data get block -25 69 $Z Items"
# Redstone: lever -> 3 redstone conduits -> lamp; the lamp plate's screen: Output on, Input off, output colour red (1).
Z2=$((Z - 4))
run "give @p enderio:redstone_conduit 4"
run "setblock -25 69 $Z2 minecraft:lever[face=floor]"; run "setblock -21 69 $Z2 minecraft:redstone_lamp"
for x in -24 -23 -22; do c tp $x 69 $((Z2 + 2)) >/dev/null; c place $x 69 $Z2 --item enderio:redstone_conduit >/dev/null; done
c select 9 >/dev/null; c tp -21.3 70 $((Z2)).5 >/dev/null; c wait 10 >/dev/null; c look-at -21.02 69.8 $((Z2)).5 >/dev/null
c mouse right click >/dev/null; c wait 10 >/dev/null
c click-at 230 37 >/dev/null; c wait 5 >/dev/null; c click-at 140 37 >/dev/null; c wait 5 >/dev/null
for i in $(seq 1 16); do v=$(c command "data get block -22 69 $Z2 conduits[0].\"outputSignalColor.EAST\"" | grep -o "data: [0-9]*" | grep -o "[0-9]*$"); [ "$v" = "1" ] && break; c click-at 230 62 >/dev/null; c wait 6 >/dev/null; done
c close >/dev/null; c tp -26 69 $((Z2 + 1)).5 >/dev/null
c interact -25 69 $Z2 >/dev/null; c wait 10 >/dev/null; echo "EXPECT lamp lit:"; c block -21 69 $Z2 | grep -o "lit=[a-z]*"
c interact -25 69 $Z2 >/dev/null; c wait 10 >/dev/null; echo "EXPECT lamp off:"; c block -21 69 $Z2 | grep -o "lit=[a-z]*"
