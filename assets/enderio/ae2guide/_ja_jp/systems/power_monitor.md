# 電力モニターとエネルギーゲージ

エネルギーコンジットに接した**電力モニター**は、ネットワークの状態（コンジット、キャパシタバンク、機械が貯めている量と平均の入出力）を表示します。制御タブでは、貯蔵量が少ない間レッドストーン信号を出し（発電機の起動用）、満タンに戻ると止められます。

**グラフィカル電力モニター**は、バンクの貯蔵量の推移（10秒〜7日）も画面と前面に描きます。

エネルギーを貯めるブロックの隣に置いた**エネルギーゲージ**は、そのブロックの側面に充填量を表示します。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_power_monitor.snbt" />
</GameScene>

<RecipeFor id="enderio:power_monitor" />
<RecipeFor id="enderio:advanced_power_monitor" />
<RecipeFor id="enderio:energy_gauge" />
