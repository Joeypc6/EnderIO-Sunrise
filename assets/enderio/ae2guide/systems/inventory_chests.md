# Inventory System Storage

Powered chests for the inventory panel's network, from 81 slots (Tiny) to 540 (Extended Warehouse). They have no screen: hoppers, conduits and the Inventory Panel reach them, and only while they have energy (1 to 5 µI/t). A comparator reads how many slots are used. Broken by a player they keep their contents.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_inventory_chests.snbt" />
</GameScene>

<RecipeFor id="enderio:inventory_chest_tiny" />
<RecipeFor id="enderio:inventory_chest_warehouse13" />
