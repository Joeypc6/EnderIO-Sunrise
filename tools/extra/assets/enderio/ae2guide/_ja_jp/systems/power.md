# 電力

発電機はエネルギー（µI、RFと同じ）を作ります。**スターリング発電機**は燃料を燃やして60 µI/tを出し、**燃焼発電機**は燃料液体（ヒーチ、ファイアウォーター、ロケット燃料）を燃やし、冷却材（水またはレビティの蒸気）が必要です。[ゾンビ発電機](zombie_generators.md)は蒸留液を燃やします。[太陽光発電セル](solar.md)は太陽からエネルギーを作ります。

エネルギーコンジットで**キャパシタバンク**や機械へ送ります：

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_power.snbt" />
</GameScene>

<RecipeFor id="enderio:stirling_generator" />
<RecipeFor id="enderio:simple_stirling_generator" />
<RecipeFor id="enderio:combustion_generator" />
<RecipeFor id="enderio:enhanced_combustion_generator" />
