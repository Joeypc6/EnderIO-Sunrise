# Hebel, Detektoren und die Ausstiegsschiene

**Selbstrückstellende Hebel** springen 5, 10, 30, 60 oder 300 Sekunden nach dem Betätigen von selbst zurück. Die **invertierten** geben ein Signal, solange sie aus sind, und keines, solange sie an sind.

Ein **Blockdetektor** gibt auf allen Seiten außer der Vorderseite ein Redstone-Signal, solange der Block davor Luft ist. Er schaut vom Block weg, an dem du ihn platzierst. Der **leise** klickt nicht. Beide lassen sich im Lackierer streichen.

Die **Ausstiegsschiene** wirft den Fahrer aus einer Lore, die darüberrollt, und zerstört die Lore (sie fällt als Gegenstand). Andere Loren kriechen nur darüber.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_redstone_blocks.snbt" />
</GameScene>

<RecipeFor id="enderio:resetting_lever_five" />
<RecipeFor id="enderio:resetting_lever_five_inv" />
<RecipeFor id="enderio:block_detector" />
<RecipeFor id="enderio:silent_block_detector" />
<RecipeFor id="enderio:exit_rail" />
