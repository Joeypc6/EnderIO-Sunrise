#!/bin/bash
# Stage 1: the content loads (blocks, fluids, buckets) and draws. Needs a running test game (ctl_enderio.sh, launch).
. /z/AE2Converter-build/fork/ctl_enderio.sh
c command "gamerule send_command_feedback false" >/dev/null
i=0
for b in alloy_smelter sag_mill stirling_generator vat combustion_generator fluid_tank dark_steel_block fused_quartz soul_binder painting_machine basic_capacitor_bank conduit_bundle electric_light; do
  c command "setblock -20 70 $((i*2)) enderio:$b" | grep -q '"ok":true' || echo "FAIL setblock $b"; i=$((i+1))
done
c command "setblock -20 70 30 enderio:enhanced_alloy_smelter" >/dev/null
c command "setblock -20 71 30 enderio:enhanced_alloy_smelter_top" >/dev/null
c block -20 71 30 | grep -q enhanced_alloy_smelter_top || echo "FAIL top block"
c command "setblock -22 70 0 enderio:hootch" | grep -q '"ok":true' || echo "FAIL fluid block"
c command "give @p enderio:hootch_bucket" | grep -q Gave || echo "FAIL bucket"
grep -i "enderio" "$HORIZON_HOME/enderio.log" | grep -i "warn\|error" && echo "FAIL log" || echo "stage1 ok"
c tp -14 71 11 >/dev/null; c look 90 15 >/dev/null; c screenshot 'Z:\AE2Converter-build\fork\eio\s1.png' >/dev/null
