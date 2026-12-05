#!/bin/bash
# LAN: the host opens the test world to LAN; a second client joins as a guest, opens a machine and a bank screen
# (menu data over the network), and moves items through the alloy smelter (server authority on the guest's clicks).
. /z/AE2Converter-build/fork/ctl_enderio.sh
PORT=$(c lan open 0 commands | python -c "import sys,json; d=json.load(sys.stdin); print(d.get('port') or d.get('lan',{}).get('port',''))")
echo "LAN port $PORT"
. /z/AE2Converter-build/fork/ctl_enderio_guest.sh
g launch --resources "$RES" --offscreen >/dev/null 2>&1
g connect "localhost:$PORT" Guest | head -c 200; echo
g wait-ready >/dev/null 2>&1
. /z/AE2Converter-build/fork/ctl_enderio.sh; c command "tp Guest -18.5 69 -21.5 0 30" >/dev/null
. /z/AE2Converter-build/fork/ctl_enderio_guest.sh; g wait 20 >/dev/null; g select 9 >/dev/null
g interact -19 69 -20 | head -c 120; echo
sleep 3; g screenshot 'Z:\AE2Converter-build\fork\eio\lan1.png' >/dev/null; g close >/dev/null
. /z/AE2Converter-build/fork/ctl_enderio.sh; c command "tp Guest -14 70 -22" >/dev/null
. /z/AE2Converter-build/fork/ctl_enderio_guest.sh; g wait 20 >/dev/null; g interact -14 69 -20 | head -c 120; echo
sleep 3; g screenshot 'Z:\AE2Converter-build\fork\eio\lan2.png' >/dev/null; g close >/dev/null
# The guest shift-clicks the smelter's output: it lands in the guest's inventory and leaves the machine (no copy).
. /z/AE2Converter-build/fork/ctl_enderio.sh; c command "tp Guest -18.5 69 -21.5 0 30" >/dev/null
. /z/AE2Converter-build/fork/ctl_enderio_guest.sh; g wait 10 >/dev/null; g interact -19 69 -20 >/dev/null; g wait 10 >/dev/null
g click-slot 303 left shift >/dev/null; g wait 10 >/dev/null; g close >/dev/null
g inventory | python -c "import sys,json; print(json.load(sys.stdin)['counts'])"
. /z/AE2Converter-build/fork/ctl_enderio.sh; c command "data get block -19 69 -20 Items"; c lan close >/dev/null
