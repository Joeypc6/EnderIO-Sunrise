# Рычаги, детекторы и выходной рельс

**Самосбрасывающиеся рычаги** сами возвращаются через 5, 10, 30, 60 или 300 секунд после включения. **Инвертированные** дают сигнал, пока выключены, и не дают, пока включены.

**Детектор блоков** даёт сигнал красного камня со всех сторон, кроме передней, пока блок перед ним — воздух. Он смотрит от блока, к которому его ставят. **Тихий** не щёлкает. Оба красятся в красильне.

**Выходной рельс** высаживает седока из проезжающей вагонетки и ломает её (она выпадает предметом). Остальные вагонетки по нему лишь ползут.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_redstone_blocks.snbt" />
</GameScene>

<RecipeFor id="enderio:resetting_lever_five" />
<RecipeFor id="enderio:resetting_lever_five_inv" />
<RecipeFor id="enderio:block_detector" />
<RecipeFor id="enderio:silent_block_detector" />
<RecipeFor id="enderio:exit_rail" />
