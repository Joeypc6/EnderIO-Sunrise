"""Writes Ender IO's assets/ and data/ for the fork build (enderio-fork/), from the 1.12.2 jar.

It runs the upstream content generator (enderio-horizon/tools/make_content.py, unchanged) into a temporary .hmod and
changes what the fork reads differently:

- block entities are declared in code (`r.block_entity_type`), so the machines no longer borrow the beacon's block
  entity: a full machine is an iron-block copy, a machine with its own outline a stone copy;
- Java's `isOpaqueCube() == false` blocks (obelisks, generators with glass, tanks, the conduit bundle...) get
  `properties.occludes: false` (vanilla's noOcclusion);
- the enhanced machines' top block (BlockMachineExtension): `render_shape: INVISIBLE`, `occludes: false`, hardness 2,
  resistance 99999 (setHardness(2.0F), getExplosionResistance 99999, isOpaqueCube / isFullCube false);
- Ender IO's ten fluids become real fork fluids (`data/enderio/sunrise/fluid/*.json`, world fluids with a bucket), so
  tanks, conduits and other mods move them through the FLUIDS capability; the upstream paper "buckets" go;
- the W guide moves to `assets/enderio/ae2guide` (guide-fork reads it on the client);
- JEI's categories go to `assets/enderio/jei/` (jei-fork reads them on the client);
- no `horizon-mod.toml` inside: the fork mod's own manifest is the only one.

Usage: python make_fork_content.py [jar]   (writes ../assets and ../data next to this folder)
"""

import json
import os
import shutil
import sys
import tempfile
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
UPSTREAM_TOOLS = os.path.join(ROOT, "..", "enderio-horizon", "tools")
sys.path.insert(0, UPSTREAM_TOOLS)
import make_content  # noqa: E402

JAR = os.path.join(ROOT, "..", "EnderIO-1.12.2-5.3.72.jar")
ID = "enderio"

# Java blocks whose isOpaqueCube is false (BlockEnchanter, BlockCombustionGenerator, BlockZombieGenerator, ...).
NOT_OPAQUE = {
    "enchanter", "farming_station", "combustion_generator", "enhanced_combustion_generator", "zombie_generator",
    "franken_zombie_generator", "ender_generator", "killer_joe", "niard", "reservoir", "omni_reservoir",
    "soul_binder", "powered_spawner", "creative_spawner", "fluid_tank", "pressurized_fluid_tank", "travel_anchor",
    "dialing_device", "dimensional_transceiver", "vacuum_chest", "xp_vacuum", "conduit_bundle", "inventory_panel",
    "inventory_panel_sensor", "wireless_charger_antenna", "wireless_charger_antenna_advanced",
}

# The fluids (Fluids.java): the still / flowing textures and BlockFluidEnder's tick rate from the viscosity
# (Forge's BlockFluidBase: tickRate = viscosity / 200, at least 1... vanilla water is 5).
FLUIDS = {
    "nutrient_distillation": ("fluid_nutrient_distillation", 1500),
    "hootch": ("fluid_hootch", 900),
    "rocket_fuel": ("fluid_rocket_fuel", 900),
    "fire_water": ("fluid_fire_water", 1000),
    "liquid_sunshine": ("fluid_liquid_sunshine", 1200),
    "cloud_seed": ("fluid_cloud_seed", 1000),
    "cloud_seed_concentrated": ("fluid_cloud_seed_concentrated", 1000),
    "ender_distillation": ("fluid_ender_distillation", 3000),
    "vapor_of_levity": ("fluid_vapor_of_levity", 100),
    "xp_juice": ("fluid_xpjuice", 1000),
}


def fix_block(name, decl):
    props = decl.setdefault("properties", {})
    for k in ("shapes", "collision_shapes"):
        # The fork's shape tables name their properties as a list.
        if k in decl and "property" in decl[k]:
            decl[k]["properties"] = [decl[k].pop("property")]
    if name.endswith("_top") and decl.get("template") == "minecraft:glass":
        # BlockMachineExtension.
        props["render_shape"] = "INVISIBLE"
        props["occludes"] = False
        props["hardness"] = 2.0
        props["explosion_resistance"] = 99999.0
        return decl
    if name.startswith("painted_") or name.startswith("silent_painted_"):
        # Drawn by its block entity with its paint (src/paint.rs): the template's model stays out of the chunk mesh.
        props["render_shape"] = "ENTITYBLOCK_ANIMATED"
        # The non-solid painted blocks (BlockPaintedGlowstone etc. without "_solid") let the faces beside them show.
        if name in ("painted_glowstone", "painted_packed_ice", "painted_redstone_block", "painted_reinforced_obsidian_nonsolid"):
            props["occludes"] = False
        return decl
    # The redstone group (src/redstone.rs, lights.rs, fog.rs).
    if name in ("block_detector", "silent_block_detector"):
        # Painted by its block entity, as the painted blocks are (src/paint.rs).
        props["render_shape"] = "ENTITYBLOCK_ANIMATED"
    if name in ("light", "light_inverted", "electric_light", "electric_light_inverted", "wireless_light", "wireless_light_inverted"):
        # getLightValue: 15 while active (Java's `active` is `powered` here).
        decl["state_light"] = {"properties": ["powered"], "values": {"false": 0, "true": 15}}
    if name == "light_node":
        decl["state_light"] = {"properties": ["active"], "values": {"false": 0, "true": 15}}
        props["replaceable"] = True
    if name == "holy_fog":
        # BlockHolyFog.initDefaultState: 16 quanta.
        decl["default_state"]["amount"] = "15"
    if name == "death_urn":
        # BlockGrave: unbreakable, drawn by its block entity (the owner's head, TESRGrave), its item stacks to 16.
        props["hardness"] = -1.0
        props["render_shape"] = "INVISIBLE"
        decl["components"] = {"minecraft:max_stack_size": 16}
        return decl
    if decl.get("template") == "minecraft:beacon":
        decl["template"] = "minecraft:stone" if "shapes" in decl else "minecraft:iron_block"
        if "shapes" in decl or name in NOT_OPAQUE:
            props["occludes"] = False
    if name in ("reservoir", "omni_reservoir"):
        # The connected frame and the fluid are drawn by the block entity (src/reservoir.rs).
        props["render_shape"] = "ENTITYBLOCK_ANIMATED"
    # The mobs group (src/mobs.rs).
    if name == "creative_spawner":
        # BlockCreativeSpawner: setBlockUnbreakable, resistance 6,000,000 (canEntityDestroy false).
        props["hardness"] = -1.0
        props["explosion_resistance"] = 3600000.0
    if name == "killer_joe":
        # BlockKillerJoe: AABB 2..14 pixels across, full height; getExplosionResistance answers
        # explosionResistantBlockHardness (1200).
        props["explosion_resistance"] = 1200.0
        decl["shapes"] = {"default": [[0.125, 0.0, 0.125, 0.875, 1.0, 0.875]]}
    if name == "inventory_panel":
        # The dye colour (setColor) as a block state, so the block tint can read it (a tint source gets no block
        # entity): `none` or one of the sixteen dyes in DyeColor order (src/invpanel/panel.rs DYE_NAMES).
        decl.setdefault("state_properties", {})["dye"] = {"type": "enum", "values": [
            "none", "black", "red", "green", "brown", "blue", "purple", "cyan", "silver", "gray", "pink", "lime",
            "yellow", "light_blue", "magenta", "orange", "white"]}
        decl.setdefault("default_state", {})["dye"] = "none"
        # BlockInventoryPanel.getBoundingBox: a quarter-block plate on the face it hangs on (its back), by facing.
        decl["shapes"] = {"properties": ["facing"], "values": {
            "down": [[0.0, 0.75, 0.0, 1.0, 1.0, 1.0]], "up": [[0.0, 0.0, 0.0, 1.0, 0.25, 1.0]],
            "north": [[0.0, 0.0, 0.75, 1.0, 1.0, 1.0]], "south": [[0.0, 0.0, 0.0, 1.0, 1.0, 0.25]],
            "west": [[0.75, 0.0, 0.0, 1.0, 1.0, 1.0]], "east": [[0.0, 0.0, 0.0, 0.25, 1.0, 1.0]]}}
    if name == "energy_gauge":
        # BlockGauge: INVISIBLE; the gauges are drawn by the block entity, which publishes the selection box.
        props["render_shape"] = "INVISIBLE"
        props["occludes"] = False
        decl["shapes_from_block_entity"] = True
    return decl


def add_plates(decl):
    """The connector plates (createExternalConnector: min(0.125 + 3 x WIDTH, 1) wide, 0.05 deep) at each arm's end, in
    the outline and collision: a plate against a full block (a lamp, a chest) is then clicked to open its settings
    screen, as in Java, where the plates are part of the bundle's selection boxes. The fork has no per-block-entity
    shape, so every arm end gets one (an arm between two bundles shows a plate's outline there)."""
    props = decl["shapes"]["properties"]
    w0, w1, dp = 0.15625, 0.84375, 0.05
    plate = {
        "down": [w0, 0.0, w0, w1, dp, w1], "up": [w0, 1 - dp, w0, w1, 1.0, w1],
        "north": [w0, w0, 0.0, w1, w1, dp], "south": [w0, w0, 1 - dp, w1, w1, 1.0],
        "west": [0.0, w0, w0, dp, w1, w1], "east": [1 - dp, w0, w0, 1.0, w1, w1],
    }
    for key, boxes in decl["shapes"]["values"].items():
        vals = dict(zip(props, key.split(",")))
        if vals.get("opaque") == "true":
            continue
        for d, box in plate.items():
            if vals.get(d) == "true":
                boxes.append(box)


def main(jar):
    with tempfile.TemporaryDirectory() as tmp:
        out = os.path.join(tmp, "content.hmod")
        make_content.main(jar, out, os.path.join(tmp, "report.json"))
        files = {}
        with zipfile.ZipFile(out) as z:
            for name in z.namelist():
                files[name] = z.read(name)
    files.pop("horizon-mod.toml", None)

    prefix = f"data/{ID}/horizon/block/"
    for name in [n for n in files if n.startswith(prefix)]:
        block = name[len(prefix):-5]
        files[name] = json.dumps(fix_block(block, json.loads(files[name])), indent=1).encode()

    # The bundle with a hardened facade (BlockConduitBundle.getExplosionResistance x 10): a second block of the same
    # block entity type, swapped in and out with the facade, so the game's own explosion reads its resistance.
    bundle = json.loads(files[prefix + "conduit_bundle.json"])
    add_plates(bundle)
    # Java's collidable components and selected box: the block entity publishes them (BlockEntityRef::set_shapes).
    bundle["shapes_from_block_entity"] = True
    files[prefix + "conduit_bundle.json"] = json.dumps(bundle, indent=1).encode()
    bundle["properties"]["explosion_resistance"] = bundle["properties"]["explosion_resistance"] * 10
    files[prefix + "conduit_bundle_hardened.json"] = json.dumps(bundle, indent=1).encode()
    for tree, ext in ((f"assets/{ID}/blockstates/", ".json"), (f"data/{ID}/loot_table/blocks/", ".json")):
        if tree + "conduit_bundle" + ext in files:
            files[tree + "conduit_bundle_hardened" + ext] = files[tree + "conduit_bundle" + ext]
    for name in [n for n in files if n.startswith(f"assets/{ID}/lang/") and n.endswith(".json")]:
        lang = json.loads(files[name])
        if "block.enderio.conduit_bundle" in lang:
            lang["block.enderio.conduit_bundle_hardened"] = lang["block.enderio.conduit_bundle"]
            files[name] = json.dumps(lang, indent=1, ensure_ascii=False).encode()

    # This port's own lang keys (tools/extra_lang.json: { "en_us": { key: text } }), merged over the jar's.
    extra_lang = os.path.join(HERE, "extra_lang.json")
    if os.path.isfile(extra_lang):
        for code, add in json.load(open(extra_lang, encoding="utf-8")).items():
            name = f"assets/{ID}/lang/{code}.json"
            if name in files:
                lang = json.loads(files[name])
                lang.update(add)
                files[name] = json.dumps(lang, indent=1, ensure_ascii=False).encode()

    for fluid, (tex, viscosity) in FLUIDS.items():
        files.pop(f"data/{ID}/horizon/item/{fluid}_bucket.json", None)
        decl = {"sprite": f"{ID}:block/{tex}_still",
                "world": {"tick_delay": max(1, viscosity // 200), "bucket": True}}
        files[f"data/{ID}/horizon/fluid/{fluid}.json"] = json.dumps(decl, indent=1).encode()

    # The guide is read by the client (guide-fork): assets, not data.
    for name in [n for n in files if n.startswith(f"data/{ID}/ae2guide/")]:
        files[f"assets/{ID}/ae2guide/" + name[len(f"data/{ID}/ae2guide/"):]] = files.pop(name)

    extra = os.path.join(HERE, "extra")
    if os.path.isdir(extra):
        for dirpath, _, names in os.walk(extra):
            for n in names:
                full = os.path.join(dirpath, n)
                rel = os.path.relpath(full, extra).replace(os.sep, "/")
                files[rel] = open(full, "rb").read()

    # Live recipe boxes on the item pages (../../tools/guide_recipes.py) and how guide-fork draws the mod's own types.
    sys.path.insert(0, os.path.join(ROOT, "..", "tools"))
    import guide_recipes
    g = f"assets/{ID}/ae2guide/guide.json"
    files[g] = guide_recipes.merge_types(files[g], guide_recipes.add(files, ID))
    guide = json.loads(files[g])
    guide["recipe_layouts"] = {"enderio:alloy_smelting": {"machine": "enderio:alloy_smelter", "inputs": ["inputs"], "outputs": ["output"]}, "enderio:sag_milling": {"machine": "enderio:sag_mill", "inputs": ["input"], "outputs": ["outputs"]}}
    files[g] = json.dumps(guide, indent=1).encode()
    # The world group's changes (worldfx_content.py: heads, insulation, Enderios, owl egg, 1.12 lang keys).
    files = {n.replace(f"data/{ID}/horizon/", f"data/{ID}/sunrise/", 1): d for n, d in files.items()}
    import worldfx_content
    with zipfile.ZipFile(jar) as z:
        worldfx_content.apply(files, worldfx_content.jar_langs(z))
    for tree in ("assets", "data"):
        shutil.rmtree(os.path.join(ROOT, tree), ignore_errors=True)
    for name, data in files.items():
        # Sunrise reads a content mod's blocks, items, menus and tabs from data/<id>/sunrise/ (Horizon's was horizon/).
        name = name.replace(f"data/{ID}/horizon/", f"data/{ID}/sunrise/", 1)
        path = os.path.join(ROOT, *name.split("/"))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(data)
    print(len(files), "files written under", ROOT)


def commands_menu():
    """The `/enderio` commands menu's pages (`../../tools/commands-menu/enderio.json`), written into assets/ after the wipe."""
    import importlib.util
    path = os.path.join(ROOT, "..", "tools", "commands-menu", "pages.py")
    spec = importlib.util.spec_from_file_location("commands_menu_pages", path)
    pages = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(pages)
    pages.install(ROOT, "enderio")


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else JAR)
    commands_menu()
