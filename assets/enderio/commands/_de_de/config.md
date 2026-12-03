---
navigation:
  title: "config"
  parent: index.md
  position: 1
  icon: enderio:yeta_wrench
level: 4
---
# config

**Verwendung:**

- `/enderio config list [Abschnitt]`: die Abschnitte (`<Datei>.<Abschnitt>`, etwa `enderiomachines.wireless`) oder die Schlüssel eines Abschnitts; ein Namensteil findet die Abschnitte, die ihn enthalten.
- `/enderio config get <Abschnitt> <Schlüssel>`: der Wert mit seinem Kommentar.
- `/enderio config set <Abschnitt> <Schlüssel> <Wert>`: setzt einen Wert. Er gilt sofort und wird erst mit `save` in die Datei geschrieben. Bei einer Auswahl muss der Wert einer der möglichen sein.
- `/enderio config save`: schreibt die Konfigurationsdateien.
- `/enderio config help [Seite]`: wie der Befehl funktioniert, Seiten 0 bis 4.

Ein vom Server synchronisierter Wert erreicht Spieler beim nächsten Beitritt; was der Client für sich behält (Darstellung, Tooltips), ändert auf einem Server nichts.
