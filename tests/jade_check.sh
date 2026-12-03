#!/bin/bash
# Jade: after stage3_conduits.sh (its blocks), looks at a machine, the conduits and the tanks from close by and
# screenshots each to eio/jade_<n>.png (the tooltip is at the top centre of the screen).
. /z/AE2Converter-build/fork/ctl_enderio.sh
c close >/dev/null
c command "gamemode creative" >/dev/null
n=0
for spot in "-21 69 -35 -21 71 -32" "-23 69 -35 -23 71 -32" "-23 69 -38 -23 71 -36" "-23 69 -41 -23 71 -43" \
            "-21 69 -41 -21 71 -43" "-25 69 -35 -25 71 -32"; do
  set -- $spot
  c tp $4 $5 $6 >/dev/null; c wait 10 >/dev/null
  c look-at block $1 $2 $3 >/dev/null; c wait 20 >/dev/null
  echo "== $1 $2 $3: $(c looking-at 2>/dev/null | head -c 200)"
  c screenshot "Z:\\AE2Converter-build\\fork\\eio\\jade_$n.png" >/dev/null
  n=$((n + 1))
done
