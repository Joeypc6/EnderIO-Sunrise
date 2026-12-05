#!/bin/bash
# Stage 2b: the phase-2 machines. Each beside a creative bank; screens shot to eio/m_<name>.png.
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:400] or d)"; }
c command "gamerule send_command_feedback true" >/dev/null
c command "fill -40 69 -60 -10 75 -45 air" >/dev/null
c command "fill -40 68 -60 -10 68 -45 stone" >/dev/null
x=-38
put() { # $1 machine, $2.. item replace commands "slot item"
  local m=$1; shift
  run "setblock $x 69 -51 enderio:creative_capacitor_bank"
  run "setblock $x 69 -50 enderio:$m"
  for s in "$@"; do run "item replace block $x 69 -50 container.${s%% *} with ${s#* }"; done
  eval "pos_$m='$x 69 -50'"
  x=$((x+3))
}
put combustion_generator "0 enderio:basic_capacitor"
put vat "2 enderio:basic_capacitor" "0 minecraft:rotten_flesh 4" "1 minecraft:sugar 4"
put slice_and_splice "9 enderio:basic_capacitor" "6 minecraft:iron_axe" "7 minecraft:shears" "0 enderio:soularium_ingot" "1 minecraft:zombie_head" "2 enderio:soularium_ingot" "3 enderio:silicon" "4 minecraft:redstone" "5 enderio:silicon"
put wired_charger "2 enderio:basic_capacitor" "0 enderio:basic_capacitor_bank"
put painting_machine "3 enderio:basic_capacitor" "0 minecraft:oak_fence" "1 minecraft:stone"
put soul_binder "4 enderio:basic_capacitor"
put enchanter "0 minecraft:book" "1 minecraft:quartz 24" "2 minecraft:lapis_lazuli 9"
# Fluids by hand: water and hootch into the combustion generator, water into the vat.
c select 9 >/dev/null
for f in water_bucket hootch_bucket; do
  run "item replace entity @p weapon.mainhand with $( [ $f = water_bucket ] && echo minecraft || echo enderio ):$f"
  c tp -38 70 -48 >/dev/null; c interact -38 69 -50 >/dev/null
done
run "item replace entity @p weapon.mainhand with minecraft:water_bucket"
c tp -35 70 -48 >/dev/null; c interact -35 69 -50 >/dev/null
run "item replace entity @p weapon.mainhand with minecraft:water_bucket"
c interact -35 69 -50 >/dev/null
run "item replace entity @p weapon.mainhand with air"
sleep 60
echo "EXPECT: combustion active; vat outputTank nutrient_distillation 375; slice slot 8 z_logic_controller; charger bank item charging; painter painted_fence; enchanter slot 3 sharpness II book"
for p in "-38 69 -50" "-35 69 -50" "-32 69 -50" "-29 69 -50" "-26 69 -50" "-23 69 -50" "-20 69 -50"; do echo "== $p"; run "data get block $p"; done
i=0
for p in -38 -35 -32 -29 -26 -23 -20; do
  c tp $p 70 -48 >/dev/null; c interact $p 69 -50 >/dev/null; sleep 2
  c screenshot "Z:\AE2Converter-build\fork\eio\m_$i.png" >/dev/null; c close >/dev/null; i=$((i+1))
done
