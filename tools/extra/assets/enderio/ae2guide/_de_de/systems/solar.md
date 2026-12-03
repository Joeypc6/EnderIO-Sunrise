# Photovoltaikzellen

Solarpanels erzeugen bei Tageslicht Energie und geben sie an den Block **unter** sich ab (Leitung, Bank oder Maschine).

- Einfach: 10 µI/t, Photovoltaik: 40 µI/t, Fortschrittlich: 80 µI/t, Vibrierend: 160 µI/t mittags.
- Weniger morgens und abends, bei Regen und Gewitter; nachts oder ohne freien Himmel nichts.
- Flüssiger Sonnenschein direkt über einem Panel lässt es ebenfalls leuchten.
- Panels einer Art nebeneinander bilden ein Feld; ein Block unter dem Feld genügt.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_solar.snbt" />
</GameScene>

<RecipeFor id="enderio:simple_solar_panel" />
<RecipeFor id="enderio:solar_panel" />
<RecipeFor id="enderio:advanced_solar_panel" />
<RecipeFor id="enderio:vibrant_solar_panel" />
