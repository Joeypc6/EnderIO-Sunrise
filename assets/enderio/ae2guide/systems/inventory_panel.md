# Inventory Panel

The **Inventory Panel** lists every item in the inventories its **Data Conduit** network reaches. Hang it on a conduit bundle that holds a data conduit: each data conduit connection to a chest, machine or other inventory adds that inventory (disable a connection in the conduit's screen to leave it out).

It runs on **Nutrient Distillation** in its 2,000 mB tank (pipe it in or use a bucket): scanning and taking items out use it.

- Search by name, or by mod with `@mod`; sort by name, mod or count. An item filter in the top right slot narrows the list.
- Click an item to take a stack, right-click for half, shift-click into your inventory.
- The crafting grid refills from the network (the arrow button; shift for full stacks). Up to 10 recipes can be stored on the left.
- Item conduits empty the return area back into storage; click its title to make it a small storage area instead.

The **Inventory Sensor** next to a data conduit emits a redstone signal while the network holds fewer of its item than "start", until it holds at least "stop".

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_inventory_panel.snbt" />
</GameScene>

<RecipeFor id="enderio:inventory_panel" />
<RecipeFor id="enderio:data_conduit" />
<RecipeFor id="enderio:inventory_panel_sensor" />
