# Dimensionaler Transceiver

Der **Dimensionale Transceiver** sendet Energie, Gegenstände und Flüssigkeiten an andere Transceiver, egal wie weit entfernt, auch in andere Dimensionen.

Auf einem Kanal-Reiter (Energie, Gegenstände oder Flüssigkeiten) einen Namen eingeben und **+** drücken, um einen Kanal anzulegen; mit geschlossenem Schloss ist er privat: nur du siehst und nutzt ihn. Einen Kanal auswählen und einen Pfeil drücken, um ihn zu **Senden** oder **Empfangen** hinzuzufügen oder wieder zu entfernen; **−** löscht ihn.

Gegenstände in den linken Slots werden gesendet und kommen in den rechten Slots der Empfänger an, die sie über ihre Seiten ausgeben. Hineingepumpte Flüssigkeit geht in die Tanks neben einem Empfänger. Energie über dem eigenen Anteil des Puffers wird gesendet, 10 % gehen unterwegs verloren; Flüssigkeit kostet 100 µI pro Eimer. Er verbraucht außerdem jeden Tick Energie, und ein besserer Kondensator gibt mehr vom Puffer zum Senden frei.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_transceiver.snbt" />
</GameScene>

<RecipeFor id="enderio:dimensional_transceiver" />
