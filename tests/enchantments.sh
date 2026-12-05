#!/bin/bash
# Ender IO's enchantments: registered from data (/enchant accepts them), made at the enchanter, and their effects:
# Decay (melee wither), Withering (a skeleton's Withering bow), Repellent (an attacker teleported away), Soulbound
# (kept through death). Prints EXPECT lines with what each read should show.
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:400] or d)"; }
ents() { c entities | python -c "
import sys,json; d=json.load(sys.stdin); es=d.get('entities',d) if isinstance(d,dict) else d
for e in es[:6]: print(e.get('type') or e.get('kind'), e.get('distance'), e.get('pos') or e.get('position'))"; }
run "gamerule send_command_feedback true"
run "difficulty normal"
run "fill -66 69 -66 -54 74 -54 air"
run "fill -66 68 -66 -54 68 -54 stone"
run "kill @e[type=!player,distance=..40]"
c tp -60 69 -56 >/dev/null; c wait 100 >/dev/null  # let the chunks load and tick
run "clear @p"
run "gamemode creative"

echo "== 1. enchanter makes a Decay book"
run "setblock -60 69 -60 enderio:enchanter"
run "item replace block -60 69 -60 container.0 with minecraft:book"
run "item replace block -60 69 -60 container.1 with enderio:withering_powder 4"
run "item replace block -60 69 -60 container.2 with minecraft:lapis_lazuli 15"
c look-at block -60 69 -60 >/dev/null; c interact -60 69 -60 >/dev/null; c wait 20 >/dev/null
echo "EXPECT: slot 3 an enchanted_book with enderio:witherweapon"
run "data get block -60 69 -60 Items"
c screenshot 'Z:\AE2Converter-build\fork\eio\ench_1.png' >/dev/null
c close >/dev/null

echo "== 2. /enchant accepts each (registered from data)"
for e in witherweapon repellent soulbound witherarrow; do
  run "item replace entity @p weapon.mainhand with minecraft:diamond_chestplate"
  [ $e = witherweapon ] && run "item replace entity @p weapon.mainhand with minecraft:iron_sword"
  [ $e = witherarrow ] && run "item replace entity @p weapon.mainhand with minecraft:bow"
  run "enchant @p enderio:$e"
done

echo "== 3. Decay: a player's sword hit withers"
run "item replace entity @p weapon.mainhand with minecraft:iron_sword[enchantments={\"enderio:witherweapon\":1}]"
run "gamemode survival"
run "summon minecraft:pig -60 69 -58 {NoAI:1b,Tags:[\"eio_t\"]}"
c wait 10 >/dev/null
id=$(c entities | python -c "
import sys,json; d=json.load(sys.stdin); es=d.get('entities',d) if isinstance(d,dict) else d
p=[e for e in es if 'pig' in str(e.get('type') or e.get('kind'))]; print(p[0].get('id') if p else '')")
c look-at entity $id >/dev/null; c wait 5 >/dev/null; c attack >/dev/null; c wait 10 >/dev/null
echo "EXPECT: the pig has minecraft:wither"
run "data get entity @e[type=pig,tag=eio_t,limit=1] active_effects"
run "kill @e[type=pig]"

echo "== 4. Withering: a skeleton's Withering bow"
run "gamemode survival"
run "effect clear @p"
run "summon minecraft:skeleton -60 69 -64 {equipment:{mainhand:{id:\"minecraft:bow\",count:1,components:{\"minecraft:enchantments\":{\"enderio:witherarrow\":1}}}},Tags:[\"eio_t\"]}"
for i in 1 2 3 4 5 6 7 8 9 10 11 12; do c wait 40 >/dev/null; w=$(c command "data get entity @p active_effects" | grep -o "wither" | head -1); [ -n "$w" ] && break; done
echo "EXPECT: the player has minecraft:wither"
run "data get entity @p active_effects"
run "kill @e[type=skeleton]"
run "effect clear @p"
run "effect give @p minecraft:instant_health 1 5"

echo "== 5. Repellent: a zombie hitting the player is teleported away"
run "item replace entity @p armor.chest with minecraft:iron_chestplate[enchantments={\"enderio:repellent\":4}]"
run "item replace entity @p weapon.mainhand with minecraft:air"
run "summon minecraft:zombie -60 69 -57 {Tags:[\"eio_t\"],PersistenceRequired:1b}"
for i in 1 2 3 4 5 6 7 8; do c wait 20 >/dev/null; c command "effect give @p minecraft:instant_health 1 3" >/dev/null; done
echo "EXPECT: the zombie well away from (-60, -56) (over 5 blocks), the player hurt (events)"
run "data get entity @e[type=zombie,tag=eio_t,limit=1] Pos"
c events 2>/dev/null | python -c "import sys,json; d=json.load(sys.stdin); ev=d.get('events',d); print([e for e in ev if 'hurt' in json.dumps(e)][-3:])" 2>/dev/null
run "kill @e[type=zombie]"

echo "== 6. Soulbound: kept through death"
run "clear @p"
run "give @p minecraft:diamond_sword[enchantments={\"enderio:soulbound\":1}]"
run "give @p minecraft:dirt 5"
run "kill @p"
c wait 20 >/dev/null; c respawn >/dev/null; c wait 40 >/dev/null
echo "EXPECT: the soulbound diamond sword in the inventory, no dirt (dropped at death)"
c inventory | python -c "import sys,json; d=json.load(sys.stdin); print(json.dumps(d)[:600])"
run "gamemode creative"
