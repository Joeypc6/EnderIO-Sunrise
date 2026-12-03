# 太陽光発電セル

ソーラーパネルは昼間にエネルギーを作り、**真下**のブロック（コンジット、バンク、機械）へ送ります。

- 基本：10 µI/t、光電：40 µI/t、高度：80 µI/t、ヴァイブラント：160 µI/t（正午）。
- 朝夕、雨、雷では少なくなり、夜間や上空が開けていないと発電しません。
- パネルの真上に液体の日光があっても発電します。
- 同じ種類のパネルを隣り合わせに置くとひとつのアレイになり、アレイの下にブロックが1つあれば足ります。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_solar.snbt" />
</GameScene>

<RecipeFor id="enderio:simple_solar_panel" />
<RecipeFor id="enderio:solar_panel" />
<RecipeFor id="enderio:advanced_solar_panel" />
<RecipeFor id="enderio:vibrant_solar_panel" />
