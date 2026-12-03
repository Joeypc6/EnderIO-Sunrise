# Telepad

Neun **Telepadblöcke** im 3x3 bilden ein Telepad. Es schickt alles, was darauf steht, zu seinem Ziel: bis zu 4.000 µI pro Tick, bis der Sprung bezahlt ist (mehr für weite Sprünge, 100.000 µI in eine andere Dimension), und je 50 mB Enderdestillat. Starte es mit **Teleportieren!** oder einem Redstone-Signal.

Ziele mit dem **Koordinatenwähler** auf eine Stelle (Papier im Inventar), um einen **Ortsausdruck** zu drucken; leg ihn ins Telepad oder klicke das Telepad schleichend damit an, um das Ziel zu setzen.

Ein **Wählgerät**, das zum Telepad zeigt, speichert Ausdrucke und startet das Telepad mit dem gewählten. Der **Stab der Rückkehr** (schleichend auf ein Telepad klicken) bringt dich nach 2,5 s Rechtsklick dorthin zurück; er braucht Energie und Enderdestillat.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_telepad.snbt" />
</GameScene>

<RecipeFor id="enderio:telepad" />
<RecipeFor id="enderio:dialing_device" />
<RecipeFor id="enderio:coordinate_selector" />
<RecipeFor id="enderio:rod_of_return" />
