# Strommonitore und die Energieanzeige

Ein **Strommonitor** an einer Energieleitung zeigt das Netz: was Leitungen, Kondensatorbänke und Maschinen speichern, dazu die durchschnittliche Ein- und Ausgabe. Sein Steuer-Reiter kann ein Redstone-Signal senden, solange der Speicher niedrig ist (um Generatoren zu starten), und aufhören, wenn er wieder voll ist.

Der **Grafische Strommonitor** zeichnet außerdem den Bankspeicher über die Zeit (10 Sekunden bis 7 Tage) in seinem Bildschirm und auf seiner Vorderseite.

Eine **Energieanzeige** neben allem, was Energie speichert, zeigt dessen Füllstand an der Blockseite.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_power_monitor.snbt" />
</GameScene>

<RecipeFor id="enderio:power_monitor" />
<RecipeFor id="enderio:advanced_power_monitor" />
<RecipeFor id="enderio:energy_gauge" />
