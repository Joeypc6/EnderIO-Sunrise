# Configuration, Commands and Keys

**Configuration.** Ender IO reads its settings from `config/enderio/` in the game folder: `enderio.json`, `enderiomachines.json`, `enderioconduits.json`, `enderioinvpanel.json` and `enderiopowertools.json`. Every value of the original is there, with its section, its default and its comment (a value marked "synced from server" is the server's: a player gets the server's value when joining). A file with a missing value is completed on the next start; a file that is not valid JSON is kept as `.bak` and replaced.

**/enderio config** (operators, level 4): `list [section]`, `get <section> <key>`, `set <section> <key> <value>`, `save` and `help [page]`. A section is written `<file>.<section>`, such as `enderiomachines.wireless`. A value set is used at once; `save` writes it into the file. Open the commands menu with `/enderio`.

**Keys** (Options > Controls > Ender IO). *Yeta Wrench Mode* changes the wrench's display mode (the conduit probe's mode with the probe in hand); Shift goes back. The *Camera Controls* keys zoom the view: *Zoom in* and *Zoom out* (slow and fast), *Store Zoom Level*, *Recall Zoom Level*, *Reset Zoom* and *Revert Zoom*.

**Tooltips.** Hold Shift for the details of a machine, conduit, capacitor or filter. Fuels show their burn time, and a SAG mill's grinding balls their multipliers.

**Recipe viewer.** With JEI installed the Stirling generator, lava heat exchanger, photovoltaic cell, painting machine, wired charger, weather obelisk and Grains of Infinity have their recipe pages.
