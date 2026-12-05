#!/bin/bash
# The client group: config files, /enderio config, the shift tooltips, the Yeta wrench key, the zoom keys, the JEI cards
# and the Jade lines. Prints EXPECT lines with what each read should show. Run in a scratch world (day, peaceful).
. /z/AE2Converter-build/fork/ctl_enderio.sh
run() { c command "$1" | python -c "import sys,json; d=json.load(sys.stdin); print(' | '.join(d.get('chat',[]))[:600] or d)"; }
run "gamerule send_command_feedback true"
run "gamemode creative"

echo "== 1. the config files exist (config/enderio/*.json) with Java's sections and comments"
ls -la "$APPDATA/sunrise/instances"/*/config/enderio/ 2>/dev/null | head -12
echo "EXPECT: enderio.json, enderiomachines.json, enderioconduits.json, enderioinvpanel.json, enderiopowertools.json"

echo "== 2. /enderio config (operator)"
run "enderio config list enderiomachines.wireless"
echo "EXPECT: wirelessRange, wirelessRangeAntenna, wirelessRangeEnhancedAntenna, wirelessRangeEnhancedAntennaExtension, singleCharger"
run "enderio config get enderiomachines.wireless wirelessRange"
echo "EXPECT: the comment, 'enderiomachines.wireless wirelessRange = 16', 'Players need to reconnect' is NOT shown (get)"
run "enderio config set enderiomachines.wireless wirelessRange 32"
echo "EXPECT: '... wirelessRange = 32', the reconnect warning and 'You need to save the config'"
run "enderio config set enderiomachines.client bloodColor purple"
echo "EXPECT: the error line with the possible values RED, GREEN, AUTO"
run "enderio config save"
echo "EXPECT: 'Ender IO Configuration saved'; wirelessRange is 32 in enderiomachines.json"
run "enderio config set enderiomachines.wireless wirelessRange 16"
run "enderio config save"
run "enderio config help 2"
echo "EXPECT: the help text of page 2 and 'More with /enderio config help 3'"

echo "== 3. a changed number is used: the solar panel's output"
run "enderio config set enderiomachines.generator.solar solarPanel1Gen 400"
run "setblock 0 70 0 enderio:solar_panel"
echo "EXPECT: the panel's Jade line / gauge shows 400 per tick in daylight (40 by default)"
run "enderio config set enderiomachines.generator.solar solarPanel1Gen 40"

echo "== 4. shift tooltips: hold an alloy smelter, then Shift"
run "give @p enderio:alloy_smelter"
c screenshot 'Z:\AE2Converter-build\fork\eio\clientcfg_tip.png' >/dev/null
echo "EXPECT (no Shift): the item name and '<Hold Shift>'; (Shift): 'Used to create EnderIO alloys' and two more lines"

echo "== 5. keys: Options > Controls lists Ender IO with Yeta Wrench Mode (Y) and the Camera Controls zoom keys"
run "give @p enderio:yeta_wrench"
c key y >/dev/null; c wait 5 >/dev/null
echo "EXPECT: the wrench's display mode changed (its tooltip or the HUD overlay); Shift+Y goes back"

echo "== 6. the zoom: bind 'Zoom in', hold it, the field of view narrows; 'Reset Zoom' restores it"

echo "== 7. JEI: R on Stirling Generator / Painting Machine / Weather Obelisk / Grains of Infinity"
echo "EXPECT: a card each, with the machine's background and the rates as text"

echo "== 8. Jade: look at a painted block, an XP obelisk, an attractor obelisk (option 'Ender IO Range')"
echo "EXPECT: 'Painted with:' and the paint; 'XP: N Levels'; 'Range: 17x17x17' with the option on"
