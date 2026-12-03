# Crafter

Der **Crafter** stellt ein Rezept selbstständig her. Klicke mit Gegenständen in das linke 3x3-Raster, um das Rezept festzulegen (leere Hand leert ein Feld); das Ergebnis steht daneben. JEIs "+" auf einem Werkbankrezept setzt das Raster ebenfalls.

Jeder der neun Slots rechts nimmt nur den Gegenstand seines Feldes. Hat jedes Feld seinen Gegenstand, wird hergestellt, mit Energie pro Vorgang, und das Ergebnis (und Reste wie leere Eimer) kommt in die Ausgabe. Ohne gültiges Rezept gibt er zurück, was er hält.

Der Knopf unter den Redstone- und IO-Knöpfen wechselt zwischen Stapeln und einzelnen Gegenständen als Puffer. Der Kondensator macht ihn schneller.

Der **einfache Crafter** arbeitet genauso, mit fester Geschwindigkeit (ein Vorgang pro Sekunde) und ohne Kondensator, Redstone- oder Pufferknopf.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_crafter.snbt" />
</GameScene>

<RecipeFor id="enderio:crafter" />

<RecipeFor id="enderio:simple_crafter" />
