# Lichter

**Lichter** hängen an dem Block, an dem du sie platzierst, und leuchten bei Redstone-Signal; die **invertierten** leuchten, solange keines anliegt. Das einfache **Licht** braucht sonst nichts.

Das **Elektrische Licht** und das **Kabellose Licht** brauchen außerdem 1 RF pro Tick (sie speichern 100 und nehmen bis zu 80 auf einmal aus einer Leitung oder Maschine). Das Kabellose Licht lädt sich von einem kabellosen Ladegerät in Reichweite. Ein Licht mit Energie erhellt die Luft ringsum mit unsichtbaren **Lichtknoten**, die mit ihm verschwinden.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_lights.snbt" />
</GameScene>

<RecipeFor id="enderio:light" />
<RecipeFor id="enderio:electric_light" />
<RecipeFor id="enderio:wireless_light" />
