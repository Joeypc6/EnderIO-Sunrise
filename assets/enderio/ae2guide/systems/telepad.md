# Telepad

Nine **Telepad Blocks** in a 3x3 form a Telepad. It sends everything standing on it to its target, using up to 4,000 µI a tick until the jump is paid for (more for longer jumps, 100,000 µI to another dimension) and 50 mB of Ender Distillation each time. Start it with **Teleport!** or a redstone signal.

Aim the **Coordinate Selector** at a spot (with paper in your inventory) to print a **Location Printout**; put it in the Telepad, or sneak-click the Telepad with it, to set the target.

A **Dialing Device** facing the Telepad keeps a list of printouts and starts the Telepad with the one you pick. The **Rod of Return** (sneak-click a Telepad to bind it) takes you back there after holding right-click for 2.5 s; it needs energy and Ender Distillation.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_telepad.snbt" />
</GameScene>

<RecipeFor id="enderio:telepad" />
<RecipeFor id="enderio:dialing_device" />
<RecipeFor id="enderio:coordinate_selector" />
<RecipeFor id="enderio:rod_of_return" />
