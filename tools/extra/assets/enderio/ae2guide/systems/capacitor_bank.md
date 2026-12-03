# Capacitor Banks

Banks of one tier placed side by side join into one: they share their energy and their gauge.

- Basic: 1,000,000 µI, 1,000 µI/t in and out
- Normal: 5,000,000 µI, 5,000 µI/t
- Vibrant: 25,000,000 µI, 25,000 µI/t

Each face can be set to take energy in, give it out, or neither.

Sneak-click a side with an empty hand to show a fill gauge on it, and again for a panel of the average input and output. Gauges stacked in a column join into one bar, and a rectangle of panels shows one big panel.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_capacitor_bank.snbt" />
</GameScene>

<RecipeFor id="enderio:basic_capacitor_bank" />
<RecipeFor id="enderio:capacitor_bank" />
<RecipeFor id="enderio:vibrant_capacitor_bank" />
