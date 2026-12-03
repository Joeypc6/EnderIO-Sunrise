# Powered Spawner

Der **Powered Spawner** erzeugt Mobs aus Energie. Er ist an einen Mob gebunden: im Amboss mit einem **Broken Spawner** kombinieren (16 Level). Ein ungebundener Spawner lässt sich nicht platzieren.

Im Modus **Spawnen** erzeugt er alle 200 bis 800 Ticks 4 seiner Mobs im Umkreis von 4 Blöcken, für 160 µI/t mal die Kosten des Mobs (ein Kondensator beschleunigt ihn). Sind 6 davon in der Nähe, pausiert er. Seine Mobs verschwinden 2 Minuten lang nicht. Eine Zeile über dem Spawner sagt, warum er nicht spawnen kann.

Im Modus **Einfangen** (der Pfeil) füllt er stattdessen leere Soul Vials mit seinem Mob.

Der **Creative Spawner** braucht keine Energie: ein Operator legt ein gefülltes Soul Vial und optional einen Bezahlgegenstand hinein. Spieler bezahlen dann, um Mobs zu spawnen.

<GameScene zoom="3" interactive={true}>
  <ImportStructure src="enderio:scenes/systems_powered_spawner.snbt" />
</GameScene>

<RecipeFor id="enderio:powered_spawner" />
