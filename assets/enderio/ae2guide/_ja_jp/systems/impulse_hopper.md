# インパルスホッパー

**インパルスホッパー**は正確な数だけ移動させます。中央の列のゴーストスロットにアイテムを置きます（アイテムでクリック、右クリックかホイールで個数変更）。設定した入力スロットがすべて指定数に達し、すべての出力に空きがあると、全部が一度に移動し、アイテムごとにエネルギーを使います。

ロックボタンを押すと、空でない出力には追加しません。速度はキャパシタで上がります。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_impulse_hopper.snbt" />
</GameScene>

<RecipeFor id="enderio:impulse_hopper" />
