# Reservoirs

Ein **Reservoir** fasst 1.000 mB Wasser. Vier Reservoirs im 2x2-Quadrat, mit mindestens 2.000 mB zusammen, füllen sich selbst nach: endloses Wasser. Reservoirs nebeneinander gleichen sich aus und füllen die darunter; zusammen sehen sie wie ein Tank aus.

Rechtsklick mit einem Eimer füllt oder leert es. Mit dem Yeta-Schraubenschlüssel schiebt es sein Wasser in jeden Nachbarn, der kein Reservoir ist (Auto-Auswurf).

Das **Omni-Reservoir** fasst eine beliebige Flüssigkeit und füllt sich nie nach.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_reservoir.snbt" />
</GameScene>

<RecipeFor id="enderio:reservoir" />
<RecipeFor id="enderio:omni_reservoir" />
