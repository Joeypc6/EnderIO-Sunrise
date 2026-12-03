# レバー、検出器、出口レール

**自動リセットレバー**は、引いてから5・10・30・60・300秒後に自動で戻ります。**反転**型はオフの間に信号を出し、オンの間は出しません。

**ブロック検出器**は、前のブロックが空気の間、前面以外のすべての面にレッドストーン信号を出します。置いたブロックと反対向きになります。**サイレント**型はクリック音がしません。どちらもペインターで塗装できます。

**出口レール**は、上を通ったトロッコから乗っている者を降ろし、トロッコを壊します（アイテムとして落ちます）。ほかのトロッコはゆっくり進むだけです。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_redstone_blocks.snbt" />
</GameScene>

<RecipeFor id="enderio:resetting_lever_five" />
<RecipeFor id="enderio:resetting_lever_five_inv" />
<RecipeFor id="enderio:block_detector" />
<RecipeFor id="enderio:silent_block_detector" />
<RecipeFor id="enderio:exit_rail" />
