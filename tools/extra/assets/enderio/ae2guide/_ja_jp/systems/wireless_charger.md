# ワイヤレスチャージャー

**ワイヤレスチャージャー**は範囲内の全プレイヤーのエネルギーアイテム（防具、インベントリ、オフハンド）を、1スロット1個のアイテムに限り毎ティック最大10,000 µI充電します。200,000 µIを蓄え、どの面からもエネルギーを受け取ります。

- ワイヤレスチャージャー：範囲16ブロック。
- チャージャーアンテナ：範囲24、エネルギーは下からのみ。
- 高度なアンテナ：範囲64、エネルギーは下からのみ。上面か側面に**アンテナ延長**を付けると、その方向の範囲が128伸びます。延長は隣に高度なアンテナが必要で、アンテナがなくなると落ちます。
- 素手で右クリックすると範囲を表示／非表示します。
- 範囲内のワイヤレスライトはここから電力を得ます。壊してもエネルギーはアイテムに残ります。
- **ワイヤレス送電ディッシュ**は素材です。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_wireless_charger.snbt" />
</GameScene>

<RecipeFor id="enderio:wireless_charger" />
<RecipeFor id="enderio:wireless_charger_antenna" />
<RecipeFor id="enderio:wireless_charger_antenna_advanced" />
<RecipeFor id="enderio:wireless_charger_antenna_extension" />
<RecipeFor id="enderio:wireless_dish" />
