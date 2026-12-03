# テレパッド

**テレパッドブロック**を3x3に9個並べるとテレパッドになります。上に立つものすべてを目的地へ送ります。ジャンプ分が払われるまで1tickあたり最大4,000 µI（遠いほど多く、別ディメンションは100,000 µI）と、毎回50 mBのエンダー蒸留液を使います。**テレポート！**ボタンかレッドストーン信号で起動します。

**座標セレクター**で場所を狙う（インベントリに紙が必要）と**位置プリントアウト**ができます。テレパッドに入れるか、それを持ってスニーククリックすると目的地になります。

テレパッドの方を向いた**ダイヤル装置**はプリントアウトを記録し、選んだものでテレパッドを起動します。**帰還のロッド**（テレパッドをスニーククリックで登録）は右クリックを2.5秒押し続けるとそこへ戻ります。エネルギーとエンダー蒸留液が必要です。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_telepad.snbt" />
</GameScene>

<RecipeFor id="enderio:telepad" />
<RecipeFor id="enderio:dialing_device" />
<RecipeFor id="enderio:coordinate_selector" />
<RecipeFor id="enderio:rod_of_return" />
