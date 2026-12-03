# トラベルアンカー

**トラベルアンカー**の上に立つと、96ブロック以内のアンカーがマーカーで表示されます。どれかを見てジャンプかスニークするとそこへ移動します。何も見ていなければ、真上か真下の次のアンカーへ移動します。

**トラベルの杖**はどこからでもアンカーを表示します。右クリックで見ているアンカーへ移動（256ブロックまで）、スニーク右クリックで視線方向に最大16ブロックのブリンク。どちらも1ブロックあたり250 µI。杖は有線チャージャーで充電します。

アンカーを右クリックすると、名前、上に表示するアイテム、非表示、プライベートや保護（5個のアイテムのコード）を設定できます。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_travel.snbt" />
</GameScene>

<RecipeFor id="enderio:travel_anchor" />
<RecipeFor id="enderio:staff_of_travelling" />
