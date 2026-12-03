# Inventarpanel

Das **Inventarpanel** listet jeden Gegenstand in den Inventaren, die sein **Datenleitungs**-Netz erreicht. Häng es an ein Leitungsbündel mit einer Datenleitung: jede Verbindung der Datenleitung zu einer Kiste, Maschine oder einem anderen Inventar fügt es hinzu (im Leitungsmenü deaktivierte Verbindungen zählen nicht).

Es läuft mit **Nährstoffdestillat** in seinem 2.000-mB-Tank (per Leitung oder Eimer): Durchsuchen und Herausnehmen verbrauchen es.

- Suche nach Namen oder mit `@mod` nach Mod; sortiere nach Name, Mod oder Anzahl. Ein Gegenstandsfilter im Platz oben rechts grenzt die Liste ein.
- Klick nimmt einen Stapel, Rechtsklick die Hälfte, Umschalt-Klick ins Inventar.
- Das Handwerksraster füllt sich aus dem Netz nach (Pfeilknopf; mit Umschalt volle Stapel). Links lassen sich bis zu 10 Rezepte speichern.
- Gegenstandsleitungen leeren den Rückgabebereich ins Lager; ein Klick auf seinen Titel macht ihn zu einem kleinen Lager.

Der **Inventarsensor** neben einer Datenleitung sendet ein Redstone-Signal, solange das Netz weniger von seinem Gegenstand hat als „Start“, bis es mindestens „Stopp“ hat.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_inventory_panel.snbt" />
</GameScene>

<RecipeFor id="enderio:inventory_panel" />
<RecipeFor id="enderio:data_conduit" />
<RecipeFor id="enderio:inventory_panel_sensor" />
