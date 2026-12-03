#!/bin/bash
# Soulbound with a full hotbar (ten soulbound swords: nine to the hotbar, the tenth to the main inventory) and Decay
# on a mob's weapon (a zombie with a Decay sword withers the player).
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:300] or d)"; }
c tp -60 69 -56 >/dev/null; c wait 100 >/dev/null
run "kill @e[type=!player,distance=..60]"
run "gamemode survival"; run "difficulty normal"; run "clear @p"; run "effect clear @p"
echo "== Decay on a zombie's sword"
run "summon minecraft:zombie -60 69 -58 {PersistenceRequired:1b,equipment:{mainhand:{id:\"minecraft:iron_sword\",count:1,components:{\"minecraft:enchantments\":{\"enderio:witherweapon\":1}}}}}"
for i in 1 2 3 4 5 6 7 8; do c wait 20 >/dev/null; w=$(c command "data get entity @p active_effects" | grep -o wither | head -1); [ -n "$w" ] && break; done
echo "EXPECT: the player has minecraft:wither"
run "data get entity @p active_effects"
run "kill @e[type=zombie]"; run "effect clear @p"
echo "== Soulbound with a full hotbar"
run "clear @p"
for i in $(seq 1 10); do c command "give @p minecraft:diamond_sword[enchantments={\"enderio:soulbound\":1}]" >/dev/null; done
run "give @p minecraft:dirt 5"
run "damage @p 1000 minecraft:generic"; c wait 20 >/dev/null; c respawn >/dev/null; c wait 60 >/dev/null
echo "EXPECT: 10 diamond swords in the inventory (9 hotbar + 1 main), no dirt, none dropped"
c inventory | python -c "
import sys,json; d=json.load(sys.stdin)
f=lambda xs:[s['item'].get('item') if isinstance(s['item'],dict) else s['item'] for s in xs if s.get('item')]
print('hotbar',len(f(d.get('hotbar',[]))),'main',f(d.get('main',[])))"
c entities | python -c "
import sys,json; d=json.load(sys.stdin); print('dropped swords near:', sum(1 for e in d['entities'] if e.get('kind')=='item' and 'sword' in str(e.get('item')) and e['distance']<8))"
run "gamemode creative"
