#!/bin/bash
# JEI: from the inventory's item panel, U (right click) on each machine (its categories as a station) and R (left
# click) on outputs; a screenshot of each recipe window to eio/jei_<n>.png.
. /z/AE2Converter-build/fork/ctl_enderio.sh
c command "gamemode survival" >/dev/null
c close >/dev/null; c open-inventory >/dev/null; c wait 10 >/dev/null
# Clicks the panel button labelled $1 (right click when $2 = right), paging forward until it shows.
first_page() {
  for i in $(seq 1 80); do
    prv=$(c screen | python -c "
import sys,json; d=json.load(sys.stdin)
b=[x for x in d.get('buttons',[]) if x.get('label') in ('Previous Page','Prev Page')]
print('%d %d' % (b[0]['x']+b[0]['w']/2, b[0]['y']+b[0]['h']/2) if b else '')")
    [ -z "$prv" ] && return 0
    c click-at $prv >/dev/null; c wait 2 >/dev/null
  done
}
find_click() {
  first_page
  for i in $(seq 1 80); do
    hit=$(c screen | LABEL="$1" python -c "
import sys,json,os; d=json.load(sys.stdin)
b=[x for x in d.get('buttons',[]) if x.get('label')==os.environ['LABEL']]
print('%d %d' % (b[0]['x']+b[0]['w']/2, b[0]['y']+b[0]['h']/2) if b else '')")
    if [ -n "$hit" ]; then c click-at $hit $2 >/dev/null; c wait 10 >/dev/null; return 0; fi
    nxt=$(c screen | python -c "
import sys,json; d=json.load(sys.stdin)
b=[x for x in d.get('buttons',[]) if x.get('label')=='Next Page']
print('%d %d' % (b[0]['x']+b[0]['w']/2, b[0]['y']+b[0]['h']/2) if b else '')")
    [ -z "$nxt" ] && return 1
    c click-at $nxt >/dev/null; c wait 2 >/dev/null
  done
  return 1
}
n=0
for spec in "Alloy Smelter|right" "SAG Mill|right" "Slice'N'Splice|right" "Soul Binder|right" "The Vat|right" "Enchanter|right" "Fluid Tank|right" "Combustion Generator|right" "Dark Steel Ingot|" "Grains of Infinity|" "Nutrient Distillation Bucket|"; do
  label=${spec%|*}; btn=${spec#*|}
  if find_click "$label" $btn; then echo "shown: $label"; else echo "NOT FOUND: $label"; fi
  c screenshot "Z:\AE2Converter-build\fork\eio\jei_$n.png" >/dev/null
  # Every tab of the window (JEI's tabs along the top, 28 px apart from x 146).
  for t in 1 2 3 4; do c click-at $((124 + 28 * t)) 21 >/dev/null; c wait 5 >/dev/null; c screenshot "Z:\AE2Converter-build\fork\eio\jei_${n}_$t.png" >/dev/null; done
  n=$((n+1))
  c key esc tap >/dev/null; c wait 5 >/dev/null; c open-inventory >/dev/null; c wait 5 >/dev/null
done
c close >/dev/null; c command "gamemode creative" >/dev/null
