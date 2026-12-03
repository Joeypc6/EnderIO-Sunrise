# ソウルバインダー

空の**ソウルバイアル**でモブを右クリックすると魂を捕らえます。**ソウルバインダー**は、満たしたバイアルとアイテムをエネルギーと経験値レベルで結晶・トークン・フィルターに変えます。バイアルは空になって戻ります。

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_soul_binder.snbt" />
</GameScene>

<ItemGrid>
  <ItemIcon id="enderio:enticing_crystal" />
  <ItemIcon id="enderio:ender_crystal" />
  <ItemIcon id="enderio:prescient_crystal" />
  <ItemIcon id="enderio:sentient_ender" />
  <ItemIcon id="enderio:frank_n_zombie" />
  <ItemIcon id="enderio:animal_token" />
  <ItemIcon id="enderio:monster_token" />
  <ItemIcon id="enderio:player_token" />
  <ItemIcon id="enderio:broken_spawner" />
</ItemGrid>

<RecipeFor id="enderio:soul_binder" />
<RecipeFor id="enderio:soul_vial" />
