# Powered Spawner

The **Powered Spawner** makes mobs from energy. It is bound to a mob: combine it with a **Broken Spawner** in an anvil (16 levels). An unbound spawner can't be placed.

In **Spawn** mode it spawns 4 of its mob within 4 blocks every 200 to 800 ticks, at 160 µI/t times the mob's cost (a capacitor speeds it up). It stops while 6 of them are near. Its mobs don't despawn for 2 minutes. A line over the spawner says why it can't spawn.

In **Capture** mode (the arrow) it fills empty Soul Vials with its mob instead.

The **Creative Spawner** needs no energy: an operator puts in a filled Soul Vial and, optionally, a payment item. Players then pay to spawn mobs.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_powered_spawner.snbt" />
</GameScene>

<RecipeFor id="enderio:powered_spawner" />
