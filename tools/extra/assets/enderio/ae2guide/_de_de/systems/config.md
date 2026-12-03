# Konfiguration, Befehle und Tasten

**Konfiguration.** Ender IO liest seine Einstellungen aus `config/enderio/` im Spielordner: `enderio.json`, `enderiomachines.json`, `enderioconduits.json`, `enderioinvpanel.json` und `enderiopowertools.json`. Jeder Wert des Originals steht dort mit Abschnitt, Standardwert und Kommentar (ein Wert mit "synced from server" gehört dem Server: Spieler erhalten ihn beim Beitreten). Fehlende Werte werden beim nächsten Start ergänzt; eine Datei ohne gültiges JSON bleibt als `.bak` erhalten und wird ersetzt.

**/enderio config** (Operatoren, Stufe 4): `list [Abschnitt]`, `get <Abschnitt> <Schlüssel>`, `set <Abschnitt> <Schlüssel> <Wert>`, `save` und `help [Seite]`. Ein Abschnitt heißt `<Datei>.<Abschnitt>`, etwa `enderiomachines.wireless`. Ein gesetzter Wert gilt sofort; `save` schreibt ihn in die Datei. Das Befehlsmenü öffnet `/enderio`.

**Tasten** (Optionen > Steuerung > Ender IO). *Yeta-Schlüssel-Modus* wechselt den Anzeigemodus des Schlüssels (mit der Sonde in der Hand deren Modus); mit Shift geht es zurück. Die Tasten unter *Kamerasteuerung* zoomen: *Hineinzoomen* und *Herauszoomen* (langsam und schnell), *Zoomstufe speichern*, *Zoomstufe abrufen*, *Zoom zurücksetzen* und *Zoom wiederherstellen*.

**Tooltips.** Mit Shift sieht man die Details von Maschinen, Kabeln, Kondensatoren und Filtern. Brennstoffe zeigen ihre Brenndauer, Mahlkugeln der SAG-Mühle ihre Faktoren.

**Rezeptansicht.** Mit JEI haben Stirling-Generator, Lava-Wärmetauscher, Photovoltaikzelle, Lackiermaschine, Kabelladegerät, Wetterobelisk und Körner der Unendlichkeit ihre Rezeptseiten.
