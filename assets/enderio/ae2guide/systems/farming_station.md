# Farming Station

The **Farming Station** tills, plants, fertilizes and harvests the square around it, on its own level. It needs a capacitor: a better one makes the square bigger (1 plus 2 per level), stores more seeds a slot and gives the plants extra growth ticks.

- **Tools** (top row): a hoe (tilling, planting, crops, flowers), an axe (trees, melons, pumpkins, chorus) and shears (leaves, grass). Each action wears its tool.
- **Bone meal** (top right) is used on plants now and then.
- **Seeds**: one slot per corner (SW, SE, NW, NE). The lock keeps the last seed so the slot never empties or takes another kind.
- **Outputs**: the six slots on the right; when they are full the farm stops ("Output Full").
- **Water**: the tank keeps the farmland under the square wet (1 mB per watering) and fills in the rain.

It farms wheat, carrots, potatoes, beetroots, sugar cane, cactus, trees (whole trees with leaves), mushrooms, melons and pumpkins (on every other block), nether wart, cocoa on jungle logs and chorus. Problems show as text over the block; "Show Range" draws the area.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_farming_station.snbt" />
</GameScene>

<RecipeFor id="enderio:farming_station" />
