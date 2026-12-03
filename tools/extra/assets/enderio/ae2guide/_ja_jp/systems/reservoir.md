# リザーバー

**リザーバー**は水を1,000 mB貯めます。2x2に並べた4つのリザーバーに合計2,000 mB以上あると自動で補充され、水が無限になります。隣り合うリザーバーは水位が均され、下のものから満たされ、全体でひとつのタンクに見えます。

バケツで右クリックすると入れたり汲んだりできます。イェタレンチを使うと、リザーバー以外の隣接ブロックへ水を押し出します（自動排出）。

**オムニリザーバー**は任意の液体を1種類貯められ、補充はされません。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_reservoir.snbt" />
</GameScene>

<RecipeFor id="enderio:reservoir" />
<RecipeFor id="enderio:omni_reservoir" />
