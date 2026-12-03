# ペインターと塗装ブロック

**ペインター**はあるブロックの見た目を別のブロックにコピーします。対象（階段、ハーフブロック、フェンス、ドア、感圧板、ガラス、コンジットのファサード）とペイント元を入れると、見た目はペイント元、動作は対象のままのブロックができます。サイレント感圧板はカチッと鳴りません。色付きのペイント元（草、葉）は色なしで表示されます。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_painting.snbt" />
</GameScene>

<RecipeFor id="enderio:painting_machine" />
