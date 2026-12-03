# Lights

**Lights** hang on the block you place them on and shine while they get a redstone signal; the **inverted** ones shine while they do not. The plain **Light** needs nothing else.

The **Electric Light** and the **Wireless Light** also use 1 RF a tick (they hold 100, and take up to 80 at a time from a conduit or machine). The Wireless Light fills itself from a wireless charger in range. A powered light lights the air around it with invisible **Light Nodes**, which go away when it does.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_lights.snbt" />
</GameScene>

<RecipeFor id="enderio:light" />
<RecipeFor id="enderio:electric_light" />
<RecipeFor id="enderio:wireless_light" />
