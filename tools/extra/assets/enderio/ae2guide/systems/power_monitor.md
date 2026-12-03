# Power Monitors and the Energy Gauge

A **Power Monitor** touching an energy conduit shows the network: what the conduits, capacitor banks and machines hold, and the average input and output. Its control tab can emit a redstone signal while the storage is low (to start generators) and stop when it is full again.

The **Graphical Power Monitor** also draws the bank storage over time (10 seconds to 7 days) in its screen and on its front.

An **Energy Gauge** placed beside anything that stores energy shows its fill level on that block's side.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_power_monitor.snbt" />
</GameScene>

<RecipeFor id="enderio:power_monitor" />
<RecipeFor id="enderio:advanced_power_monitor" />
<RecipeFor id="enderio:energy_gauge" />
