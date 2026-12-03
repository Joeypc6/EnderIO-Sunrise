# Crafter

The **Crafter** crafts a recipe on its own. Click the left 3x3 grid with items to set the recipe (an empty hand clears a cell); the result shows beside it. JEI's "+" on a crafting recipe sets the grid too.

Each of the nine slots on the right takes only the item of its cell. When every cell has its item, it crafts, using energy for each craft, and puts the result (and leftovers such as empty buckets) into the output. Without a valid recipe it gives back what it holds.

The button under the redstone and IO buttons switches between buffering stacks and single items. The capacitor makes it faster.

The **Simple Crafter** works the same with a fixed speed (one craft a second) and no capacitor, redstone or buffering buttons.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_crafter.snbt" />
</GameScene>

<RecipeFor id="enderio:crafter" />

<RecipeFor id="enderio:simple_crafter" />
