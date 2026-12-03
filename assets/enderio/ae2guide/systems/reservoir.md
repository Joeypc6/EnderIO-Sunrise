# Reservoirs

A **Reservoir** holds 1,000 mB of water. Four reservoirs in a 2x2 square, with at least 2,000 mB between them, refill themselves: endless water. Reservoirs side by side level out, and fill the ones below them; together they look like one tank.

Right-click with a bucket to fill or empty it. With the Yeta Wrench it pushes its water into every neighbour that isn't a reservoir (auto-eject).

The **Omni Reservoir** holds any one fluid and never refills.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_reservoir.snbt" />
</GameScene>

<RecipeFor id="enderio:reservoir" />
<RecipeFor id="enderio:omni_reservoir" />
