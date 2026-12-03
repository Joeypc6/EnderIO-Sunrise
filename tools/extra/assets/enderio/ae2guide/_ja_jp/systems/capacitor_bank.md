# キャパシタバンク

同じ段階のバンクを並べると一つにまとまり、エネルギーとゲージを共有します。

- 基本：1,000,000 µI、入出力 1,000 µI/t
- 通常：5,000,000 µI、5,000 µI/t
- ヴァイブラント：25,000,000 µI、25,000 µI/t

各面は入力・出力・無効に設定できます。

素手でスニーク右クリックすると、その面に充電ゲージが表示され、もう一度で平均入出力のパネルになります。縦に並んだゲージは一本のバーに、長方形に並んだパネルは一枚の大きなパネルになります。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_capacitor_bank.snbt" />
</GameScene>

<RecipeFor id="enderio:basic_capacitor_bank" />
<RecipeFor id="enderio:capacitor_bank" />
<RecipeFor id="enderio:vibrant_capacitor_bank" />
