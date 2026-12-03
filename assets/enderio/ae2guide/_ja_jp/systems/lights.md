# 照明

**照明**は設置したブロックに取り付き、レッドストーン信号を受けている間光ります。**反転**型は信号がない間光ります。通常の**ライト**はそれだけで動きます。

**電気ライト**と**ワイヤレスライト**は、さらに毎ティック1RFを使います（100まで蓄え、導管や機械から一度に最大80を受け取ります）。ワイヤレスライトは範囲内のワイヤレスチャージャーから充電されます。電力のある照明は、周りの空気を見えない**ライトノード**で照らし、照明がなくなるとノードも消えます。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_lights.snbt" />
</GameScene>

<RecipeFor id="enderio:light" />
<RecipeFor id="enderio:electric_light" />
<RecipeFor id="enderio:wireless_light" />
