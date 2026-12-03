# Farmstation

Die **Farmstation** pflügt, pflanzt, düngt und erntet das Quadrat um sich herum, auf ihrer eigenen Höhe. Sie braucht einen Kondensator: ein besserer vergrößert das Quadrat (1 plus 2 pro Stufe), lagert mehr Saatgut pro Slot und gibt den Pflanzen zusätzliche Wachstumsticks.

- **Werkzeuge** (obere Reihe): eine Hacke (pflügen, pflanzen, Feldfrüchte, Blumen), eine Axt (Bäume, Melonen, Kürbisse, Chorus) und eine Schere (Laub, Gras). Jede Aktion nutzt ihr Werkzeug ab.
- **Knochenmehl** (oben rechts) wird ab und zu auf Pflanzen verwendet.
- **Saatgut**: ein Slot pro Ecke (SW, SO, NW, NO). Das Schloss behält das letzte Saatgut, damit der Slot nie leer wird oder eine andere Sorte annimmt.
- **Ausgaben**: die sechs Slots rechts; sind sie voll, hält die Farm an ("Ausgabe voll").
- **Wasser**: der Tank hält das Ackerland unter dem Quadrat feucht (1 mB pro Bewässerung) und füllt sich im Regen.

Sie bewirtschaftet Weizen, Karotten, Kartoffeln, Rote Bete, Zuckerrohr, Kakteen, Bäume (ganze Bäume mit Laub), Pilze, Melonen und Kürbisse (auf jedem zweiten Block), Netherwarzen, Kakao an Tropenholz und Chorus. Probleme stehen als Text über dem Block; "Reichweite zeigen" zeichnet den Bereich.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_farming_station.snbt" />
</GameScene>

<RecipeFor id="enderio:farming_station" />
