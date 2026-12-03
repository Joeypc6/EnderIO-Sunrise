# Kabellose Ladegeräte

Das **Kabellose Ladegerät** lädt die Energiegegenstände jedes Spielers in seiner Reichweite: Rüstung, Inventar und Nebenhand, bis zu 10.000 µI pro Tick, ein Gegenstand pro Slot. Es speichert 200.000 µI und nimmt Energie von jeder Seite.

- Kabelloses Ladegerät: Reichweite 16 Blöcke.
- Ladeantenne: Reichweite 24; Energie nur von unten.
- Erweiterte Antenne: Reichweite 64; Energie nur von unten. Eine **Antennenverlängerung** oben oder an einer Seite verlängert die Reichweite dort um 128. Sie braucht eine erweiterte Antenne daneben und fällt ab, wenn diese verschwindet.
- Rechtsklick mit leerer Hand auf Ladegerät oder Verlängerung zeigt oder verbirgt die Reichweite.
- Kabellose Lichter in Reichweite beziehen ihre Energie daraus. Beim Abbauen bleibt die Energie am Gegenstand.
- Die **Energiesendeschüssel** ist ein Bauteil.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_wireless_charger.snbt" />
</GameScene>

<RecipeFor id="enderio:wireless_charger" />
<RecipeFor id="enderio:wireless_charger_antenna" />
<RecipeFor id="enderio:wireless_charger_antenna_advanced" />
<RecipeFor id="enderio:wireless_charger_antenna_extension" />
<RecipeFor id="enderio:wireless_dish" />
