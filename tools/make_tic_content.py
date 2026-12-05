#!/usr/bin/env python3
"""Ender IO's Tinkers' Construct integration, data side (TicControl, fluids/*, TicRegistration, base/material/alloy).

Writes, under tools/extra/ (so `make_fork_content.py` keeps them) and straight into data/ and assets/:
  - the 13 fluids (glowstone, redstone, ender, one per alloy) as world fluids with buckets, tinted copies of an own
    molten texture, bucket item models tinted by the fluid colour, lang names;
  - data/enderio/recipe/tconstruct/**: melting, casting (table and basin), alloy, tool-material recipes. Every file
    carries the engine's built-in `neoforge:conditions` (mod_loaded tconstruct) so it is dropped without Tinkers.
Run from anywhere: `python tools/make_tic_content.py` (needs Pillow; reads the Tinkers port to learn what melts).
Amounts are Tinkers 1.20's: 90 mB an ingot, 10 a nugget, 810 a block (Java 144 / 16 / 1296, x 0.625).
"""
import glob
import json
import math
import os
import shutil
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
EXTRA = os.path.join(HERE, "extra")
TINKERS = "Z:/AE2Converter-build/rel/TinkersConstruct-Sunrise"
TC_DATA = os.path.join(TINKERS, "data", "tconstruct")
ID = "enderio"
COND = [{"type": "neoforge:mod_loaded", "modid": "tconstruct"}]

# base/material/alloy/Alloy.java: (name, colour, melting point). Fluid temperature = melting point + 273 (kelvin).
ALLOYS = [
    ("electrical_steel", 11119017, 1202), ("energetic_alloy", 14259020, 855), ("vibrant_alloy", 11978864, 640),
    ("redstone_alloy", 11609895, 1084), ("conductive_iron", 11230559, 1127), ("pulsating_iron", 2920516, 1132),
    ("dark_steel", 7105644, 1540), ("soularium", 6904653, 363), ("end_steel", 16514227, 940),
    ("construction_alloy", 2693162, 290),
]
MELT = {n: mp for n, _, mp in ALLOYS}
INGOT, NUGGET, BLOCK = 90, 10, 810          # Tinkers 1.20 (Java 144 / 16 / 1296: x 0.625)
SCALE = 0.625
# Glowstone: Java 250 per dust, 1000 per block; scaled by 0.625 like the ingots, as the coordinator asked (one place:
# change here). Redstone (100 / 900) and Ender (250 / 27) keep Java's numbers.
GLOW_DUST, GLOW_BLOCK = round(250 * SCALE), round(1000 * SCALE)
RED_DUST, RED_BLOCK = 100, 900
ENDER_PEARL, ENDER_POWDER = 250, 27

# Fluids: id -> (java temperature K, density, viscosity, light, colour ARGB, sprite). The pinned build's fluid file has
# no `light_level` field (only sprite, tint, world, temperature, density, viscosity), so `light` is documented only.
FLUIDS = {}
for _n, _c, _mp in ALLOYS:
    FLUIDS[_n] = (_mp + 273, 9000, 3000, 6, 0xFF000000 | _c, "enderio:block/fluid_molten_still")
FLUIDS["glowstone"] = (1773, -500, 100, 15, 0xFFFFFFFF, "enderio:block/fluid_glowstone_still")
# Java: Blocks.LIT_REDSTONE_ORE light 9, x 7 / 10 (integer).
FLUIDS["redstone"] = (1973, 1200, 1500, 9 * 7 // 10, 0xFFFF0000, "enderio:block/fluid_molten_still")
FLUIDS["ender"] = (1273, 4000, 35, 3, 0xFF000000 | 1801067, "enderio:block/fluid_molten_still")


def recipe_temp(fluid_kelvin):
    """Tinkers 1.20's recipes use the fluid's kelvin - 300 (dark steel: fluid 1813, recipe 1513)."""
    return fluid_kelvin - 300


# ---------------------------------------------------------------------------- output helpers
def put(path, data):
    """Write `data` (bytes or str, LF) to tools/extra/<path> and to <path>."""
    if isinstance(data, str):
        data = data.encode("utf-8")
    for base in (EXTRA, ROOT):
        full = os.path.join(base, *path.split("/"))
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "wb") as f:
            f.write(data)


def jdump(obj):
    return json.dumps(obj, indent=1, ensure_ascii=False) + "\n"


def put_json(path, obj):
    put(path, jdump(obj))


def recipe(kind_dir, name, body):
    body = {"neoforge:conditions": COND, **body}
    put_json(f"data/{ID}/recipe/tconstruct/{kind_dir}/{name}.json", body)


# ---------------------------------------------------------------------------- melting / cooling time
# Tinkers 1.20's time for a 90 mB ingot by temperature (read off its metal recipes); the time scales with the square
# root of the amount (nugget 1/3, block 3x). Cooling uses the same curve.
_T = [(100, 33), (225, 39), (294, 42), (330, 43), (400, 46), (425, 47), (500, 50), (550, 52), (605, 54), (700, 57),
      (760, 59), (800, 60), (900, 63), (999, 66), (1050, 68), (1100, 69), (1150, 71), (1200, 72), (1250, 74),
      (1300, 75), (1350, 76), (1400, 78), (1475, 80)]


def ingot_time(t):
    if t <= _T[0][0]:
        return _T[0][1] * math.sqrt(max(t, 1) / _T[0][0])
    for (t0, v0), (t1, v1) in zip(_T, _T[1:]):
        if t <= t1:
            return v0 + (v1 - v0) * (t - t0) / (t1 - t0)
    t0, v0 = _T[-1]
    return v0 + (t - t0) * 0.03


def melt_time(t, amount):
    return max(1, round(ingot_time(t) * math.sqrt(amount / 90)))


# ---------------------------------------------------------------------------- what melts (resolver)
def norm_tag(tag):
    for p in ("forge:", "c:"):
        if tag.startswith(p):
            return tag[len(p):]
    return tag


def fluid_id_of(fluid_json):
    if "fluid" in fluid_json:
        return fluid_json["fluid"]
    tag = fluid_json.get("tag", "")
    if tag.startswith("forge:"):
        return "tconstruct:" + tag[6:]
    return None


def load_tinkers_melting():
    """key ('#', tag) or ('i', item id) -> (fluid, amount, temperature) from the Tinkers port's melting recipes."""
    out = {}
    fluids = {os.path.basename(f)[:-5] for f in glob.glob(os.path.join(TC_DATA, "sunrise", "fluid", "*.json"))}
    pattern = os.path.join(TC_DATA, "recipe", "smeltery", "melting", "**", "*.json")
    for f in sorted(glob.glob(pattern, recursive=True)):
        try:
            d = json.load(open(f, encoding="utf-8"))
        except Exception:
            continue
        if d.get("type") != "tconstruct:melting":
            continue
        fl = fluid_id_of(d["result"])
        if not fl or fl.split(":")[1] not in fluids:
            continue
        ing = d["ingredient"]
        for e in ing if isinstance(ing, list) else [ing]:
            if "tag" in e:
                key = ("#", norm_tag(e["tag"]))
            elif "item" in e:
                key = ("i", e["item"])
            else:
                continue
            out.setdefault(key, (fl, d["result"]["amount"], d["temperature"]))
    return out


TC_MELT = load_tinkers_melting()


def own_table():
    t = {}
    for n, c, mp in ALLOYS:
        f, temp = f"{ID}:{n}", recipe_temp(mp + 273)
        for kind, amt in (("ingot", INGOT), ("nugget", NUGGET), ("block", BLOCK)):
            t[("i", f"{ID}:{n}_{kind}")] = (f, amt, temp)
        t[("#", f"ingots/{n}")] = (f, INGOT, temp)
        t[("#", f"nuggets/{n}")] = (f, NUGGET, temp)
        t[("#", f"storage_blocks/{n}")] = (f, BLOCK, temp)
    g, r, e = (recipe_temp(FLUIDS[k][0]) for k in ("glowstone", "redstone", "ender"))
    for k in (("i", "minecraft:glowstone_dust"), ("#", "dusts/glowstone")):
        t[k] = (f"{ID}:glowstone", GLOW_DUST, g)
    for k in (("i", "minecraft:glowstone"), ("#", "glowstone"), ("#", "storage_blocks/glowstone")):
        t[k] = (f"{ID}:glowstone", GLOW_BLOCK, g)
    for k in (("i", "minecraft:redstone"), ("#", "dusts/redstone")):
        t[k] = (f"{ID}:redstone", RED_DUST, r)
    for k in (("i", "minecraft:redstone_block"), ("#", "storage_blocks/redstone")):
        t[k] = (f"{ID}:redstone", RED_BLOCK, r)
    for k in (("i", "minecraft:ender_pearl"), ("#", "ender_pearls")):
        t[k] = (f"{ID}:ender", ENDER_PEARL, e)
    t[("i", f"{ID}:powdered_ender_pearl")] = (f"{ID}:ender", ENDER_POWDER, e)
    # Tinkers' glass and obsidian melt through item tags and a data table this resolver does not read.
    t[("i", "minecraft:glass")] = ("tconstruct:molten_glass", 1000, 750)
    t[("i", "minecraft:obsidian")] = ("tconstruct:molten_obsidian", 1000, 1000)
    return t


OWN = own_table()


def resolve(ing):
    """An alloy smelter ingredient string ('#c:ingots/iron' or an item id) -> (fluid, amount, temp) or None."""
    key = ("#", norm_tag(ing[1:])) if ing.startswith("#") else ("i", ing)
    return OWN.get(key) or TC_MELT.get(key)


# ---------------------------------------------------------------------------- fluids, buckets, lang
def write_fluids():
    for name, (kelvin, density, visc, light, argb, sprite) in FLUIDS.items():
        decl = {"sprite": sprite}
        if sprite.endswith("molten_still"):
            decl["tint"] = argb
        decl.update({"temperature": kelvin, "density": density, "viscosity": visc,
                     "world": {"tick_delay": max(1, visc // 200), "bucket": True}})
        put_json(f"data/{ID}/sunrise/fluid/{name}.json", decl)
        put_json(f"assets/{ID}/items/{name}_bucket.json", {"model": {
            "type": "minecraft:model", "model": f"{ID}:item/molten_bucket",
            "tints": [{"type": "minecraft:constant", "value": argb & 0xFFFFFF}]}})
    put_json(f"assets/{ID}/models/item/molten_bucket.json",
             {"parent": "minecraft:item/generated", "textures": {"layer0": f"{ID}:item/bucket/molten"}})


def write_textures():
    from PIL import Image
    frames = 16
    for name, flowing in (("still", 0), ("flow", 1)):
        im = Image.new("RGBA", (16, 16 * frames))
        for f in range(frames):
            for y in range(16):
                for x in range(16):
                    t = f / frames
                    a = math.sin(2 * math.pi * (x / 16 + y / 16 + t))
                    b = math.sin(2 * math.pi * (2 * x / 16 - y / 16 + t * 2))
                    c = math.sin(2 * math.pi * (y / 16 * 2 + t * flowing + x / 16 * 3))
                    v = 0.62 + 0.17 * a + 0.12 * b + 0.09 * c
                    g = max(0, min(255, int(v * 255)))
                    im.putpixel((x, f * 16 + y), (g, g, g, 255))
        tmp = os.path.join(ROOT, "assets", ID, "textures", "block", f"fluid_molten_{name}.png")
        os.makedirs(os.path.dirname(tmp), exist_ok=True)
        im.save(tmp)
        put(f"assets/{ID}/textures/block/fluid_molten_{name}.png", open(tmp, "rb").read())
        put(f"assets/{ID}/textures/block/fluid_molten_{name}.png.mcmeta", '{"animation": {"frametime": 2}}\n')
    # The bucket: Ender IO's own grey can, tinted per fluid by its item model.
    src = os.path.join(ROOT, "assets", ID, "textures", "item", "bucket", "hootch.png")
    put(f"assets/{ID}/textures/item/bucket/molten.png", open(src, "rb").read())


NAMES = {
    "en_us": {"glowstone": "Glowgas", "redstone": "Molten Redstone", "ender": "Liquefied Ender Pearls",
              "electrical_steel": "Molten Electrical Steel", "energetic_alloy": "Molten Energetic Alloy",
              "vibrant_alloy": "Molten Vibrant Alloy", "redstone_alloy": "Molten Redstone Alloy",
              "conductive_iron": "Molten Conductive Iron", "pulsating_iron": "Molten Pulsating Iron",
              "dark_steel": "Molten Dark Steel", "soularium": "Molten Soularium", "end_steel": "Molten End Steel",
              "construction_alloy": "Molten Iron Alloy"},
    "de_de": {"glowstone": "Glühgas", "redstone": "Geschmolzenes Redstone", "ender": "Verflüssigte Enderperlen",
              "electrical_steel": "Geschmolzener Elektrostahl", "energetic_alloy": "Geschmolzene Energielegierung",
              "vibrant_alloy": "Geschmolzene Vibrierende Legierung", "redstone_alloy": "Geschmolzene Redstone-Legierung",
              "conductive_iron": "Geschmolzenes Leitfähiges Eisen", "pulsating_iron": "Geschmolzenes Pulsierendes Eisen",
              "dark_steel": "Geschmolzener Dunkelstahl", "soularium": "Geschmolzenes Soularium",
              "end_steel": "Geschmolzener Endstahl", "construction_alloy": "Geschmolzene Eisenlegierung"},
}


def lang_names():
    """Name per language: the jar's own `fluid.*` text where the lang has it (ja, ru), else en / de above."""
    out = {}
    for code in ("en_us", "de_de", "ja_jp", "ru_ru"):
        path = os.path.join(ROOT, "assets", ID, "lang", f"{code}.json")
        lang = json.load(open(path, encoding="utf-8"))
        add = {}
        for name in FLUIDS:
            key = f"fluid.{ID}.{name}" if name in ("glowstone", "redstone", "ender") else f"fluid.{name}"
            text = lang.get(key) or NAMES.get(code, {}).get(name) or NAMES["en_us"][name]
            bucket = f"{text} Bucket" if code == "en_us" else (f"{text}-Eimer" if code == "de_de" else text)
            add[f"block.{ID}.{name}"] = text
            add[f"fluid_type.{ID}.{name}"] = text
            add[f"item.{ID}.{name}_bucket"] = bucket
        out[code] = add
    return out


def write_lang():
    extra = os.path.join(HERE, "extra_lang.json")
    data = json.load(open(extra, encoding="utf-8"))
    for code, add in lang_names().items():
        data.setdefault(code, {}).update(add)
        path = os.path.join(ROOT, "assets", ID, "lang", f"{code}.json")
        lang = json.load(open(path, encoding="utf-8"))
        lang.update(add)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(json.dumps(lang, indent=1, ensure_ascii=False))
    with open(extra, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(data, indent=1, ensure_ascii=False) + "\n")


# ---------------------------------------------------------------------------- recipes
def melting(name, ing, fluid, amount, temp):
    recipe("melting", name, {"type": "tconstruct:melting", "ingredient": ing,
                             "result": {"fluid": fluid, "amount": amount},
                             "temperature": temp, "time": melt_time(temp, amount)})


def table(name, fluid, amount, temp, result, cast=None, consumed=False, switch=False):
    body = {"type": "tconstruct:casting_table"}
    if cast:
        body["cast"] = cast
        if consumed:
            body["cast_consumed"] = True
    body.update({"cooling_time": melt_time(temp, amount), "fluid": {"fluid": fluid, "amount": amount},
                 "result": result})
    if switch:
        body["switch_slots"] = True
    recipe("casting", name, body)


def basin(name, fluid, amount, temp, result, cast=None, consumed=False):
    body = {"type": "tconstruct:casting_basin"}
    if cast:
        body["cast"] = cast
        if consumed:
            body["cast_consumed"] = True
    body.update({"cooling_time": melt_time(temp, amount), "fluid": {"fluid": fluid, "amount": amount},
                 "result": result})
    recipe("casting", name, body)


GEM_CAST = {"tag": "tconstruct:casts/multi_use/gem"}


def write_alloy_items():
    for n, c, mp in ALLOYS:
        f, temp = f"{ID}:{n}", recipe_temp(mp + 273)
        for kind, amt, cast_tag in (("ingot", INGOT, "ingot"), ("nugget", NUGGET, "nugget"), ("block", BLOCK, None)):
            item = f"{ID}:{n}_{kind}"
            melting(f"{n}_{kind}", {"item": item}, f, amt, temp)
            if cast_tag:
                table(f"{n}_{kind}", f, amt, temp, item, cast={"tag": f"tconstruct:casts/multi_use/{cast_tag}"})
            else:
                basin(f"{n}_{kind}", f, amt, temp, item)
        # Grinding balls: 24 melt to 5 ingots' worth (floor, as Java's max(1, floor(...))); a ball casts from
        # 1.875 nuggets (Java 30 mB; here 18.75 mB, rounded up as Java's ceil).
        ball = f"{ID}:{n}_grinding_ball"
        melting(f"{n}_grinding_ball", {"item": ball}, f, max(1, math.floor(5 * INGOT / 24)), temp)
        table(f"{n}_grinding_ball", f, math.ceil(1.875 * NUGGET), temp, ball, cast=GEM_CAST)
    # The balls of other mods' alloys (balls.xml: 24 smelt to 5 nuggets; cast from 1.875 nuggets).
    for n in ("signalum", "enderium", "lumium"):
        fl, amt, temp = TC_MELT.get(("#", f"nuggets/{n}"), (None, None, None))
        if not fl:
            continue
        ball = f"{ID}:{n}_grinding_ball"
        melting(f"{n}_grinding_ball", {"item": ball}, fl, max(1, math.floor(5 * amt / 24)), temp)
        table(f"{n}_grinding_ball", fl, math.ceil(1.875 * amt), temp, ball, cast=GEM_CAST)


def write_special_fluids():
    g, r, e = (recipe_temp(FLUIDS[k][0]) for k in ("glowstone", "redstone", "ender"))
    # Glowstone (Glowstone.registerGlowstoneRecipes): dust, block, and the basin casts the block.
    melting("glowstone_dust", {"item": "minecraft:glowstone_dust"}, f"{ID}:glowstone", GLOW_DUST, g)
    melting("glowstone_block", {"item": "minecraft:glowstone"}, f"{ID}:glowstone", GLOW_BLOCK, g)
    basin("glowstone_block", f"{ID}:glowstone", GLOW_BLOCK, g, "minecraft:glowstone")
    # Redstone.
    melting("redstone_dust", {"item": "minecraft:redstone"}, f"{ID}:redstone", RED_DUST, r)
    melting("redstone_block", {"item": "minecraft:redstone_block"}, f"{ID}:redstone", RED_BLOCK, r)
    basin("redstone_block", f"{ID}:redstone", RED_BLOCK, r, "minecraft:redstone_block")
    # Ender: the pearl melts to 250 and is cast with the gem cast; the powder melts to 27.
    melting("ender_pearl", {"item": "minecraft:ender_pearl"}, f"{ID}:ender", ENDER_PEARL, e)
    table("ender_pearl", f"{ID}:ender", ENDER_PEARL, e, "minecraft:ender_pearl", cast=GEM_CAST)
    melting("ender_powder", {"item": f"{ID}:powdered_ender_pearl"}, f"{ID}:ender", ENDER_POWDER, e)


def write_materials_xml():
    """materials.xml's casting recipes (they need no Tinkers cast) and its reverse casting of casts."""
    iron = "tconstruct:molten_iron"
    iron_t = TC_MELT[("#", "ingots/iron")][2]
    gold_t = TC_MELT[("#", "ingots/gold")][2]
    # Pulsating / vibrant crystal: 8 nuggets, the diamond / emerald is the (consumed) cast.
    for n, gem, out in (("pulsating_iron", "minecraft:diamond", "pulsating_crystal"),
                        ("vibrant_alloy", "minecraft:emerald", "vibrant_crystal")):
        table(out, f"{ID}:{n}", 8 * NUGGET, recipe_temp(MELT[n] + 273), f"{ID}:{out}", cast={"item": gem}, consumed=True)
    # Gears: iron gear from 40 iron nuggets with a Grain of Infinity as the cast; the others over an iron gear.
    table("iron_gear", iron, 40 * NUGGET, iron_t, f"{ID}:iron_gear", cast={"item": f"{ID}:grains_of_infinity"}, consumed=True)
    for n, out in (("energetic_alloy", "energized_gear"), ("vibrant_alloy", "vibrant_gear"),
                   ("dark_steel", "dark_bimetal_gear")):
        table(out, f"{ID}:{n}", 8 * NUGGET, recipe_temp(MELT[n] + 273), f"{ID}:{out}",
              cast={"item": f"{ID}:iron_gear"}, consumed=True)
    # Stone gear: Java casts it from 4 cobblestone, which has no Tinkers fluid; it was skipped there too.
    # Reverse casting: two gold ingots over a gear (stone, energized, vibrant) / a grinding ball make a cast.
    for item in ("stone_gear", "energized_gear", "vibrant_gear"):
        table(f"gear_cast_from_{item}", "tconstruct:molten_gold", 2 * INGOT, gold_t, "tconstruct:gear_cast",
              cast={"item": f"{ID}:{item}"}, consumed=True, switch=True)
    for n in [a for a, _, _ in ALLOYS] + ["signalum", "enderium", "lumium"]:
        table(f"gem_cast_from_{n}_grinding_ball", "tconstruct:molten_gold", 2 * INGOT, gold_t, "tconstruct:gem_cast",
              cast={"item": f"{ID}:{n}_grinding_ball"}, consumed=True, switch=True)


def gcd_all(xs):
    g = 0
    for x in xs:
        g = math.gcd(g, x)
    return g


def is_block_item(item):
    return os.path.exists(os.path.join(ROOT, "data", ID, "sunrise", "block", item.split(":")[1] + ".json")) \
        or item in ("minecraft:glass", "minecraft:glowstone")


def write_alloys():
    """TicRegistration.registerAlloyRecipe / tryBasinAloying over Ender IO's alloy smelter recipes."""
    skipped = []
    for f in sorted(glob.glob(os.path.join(ROOT, "data", ID, "recipe", "alloy_smelter", "*.json"))):
        name = os.path.basename(f)[:-5]
        d = json.load(open(f, encoding="utf-8"))
        inputs = [(i["ingredient"], i["count"]) for i in d["inputs"]]
        if len(inputs) < 2:
            continue
        out_item, out_count = d["output"]["id"], d["output"].get("count", 1)
        res = resolve(out_item)
        if res is None:
            # tryBasinAloying: a block result, exactly two inputs, one with a fluid, the other a single block.
            if out_count == 1 and len(inputs) == 2 and is_block_item(out_item):
                a, b = (resolve(i[0]) for i in inputs)
                if (a is None) != (b is None):
                    if a:
                        (fl, unit, temp), cast, n, cast_count = a, inputs[1][0], inputs[0][1], inputs[1][1]
                    else:
                        (fl, unit, temp), cast, n, cast_count = b, inputs[0][0], inputs[1][1], inputs[0][1]
                    if cast_count == 1 and not cast.startswith("#") and is_block_item(cast):
                        basin(f"alloy_{name}", fl, unit * n, temp, out_item, cast={"item": cast}, consumed=True)
                        continue
            skipped.append(name)
            continue
        used = {res[0]}
        fl_in = []
        ok = True
        for ing, count in inputs:
            r = resolve(ing)
            if r is None or r[0] in used:
                ok = False
                break
            used.add(r[0])
            fl_in.append((r[0], r[1] * count))
        if not ok:
            skipped.append(name)
            continue
        out_amt = res[1] * out_count
        g = gcd_all([out_amt] + [a for _, a in fl_in])
        if g > 1:
            out_amt //= g
            fl_in = [(fl, a // g) for fl, a in fl_in]
        recipe("alloy", name, {"type": "tconstruct:alloy",
                               "inputs": [{"fluid": fl, "amount": a} for fl, a in fl_in],
                               "result": {"fluid": res[0], "amount": out_amt}, "temperature": res[2]})
    return skipped


def write_materials():
    """Tool materials' items and fluids (`tconstruct:material`, `material_fluid`, `material_melting`); the material
    ids are enderio:<alloy>, registered by code later (TIC.md)."""
    for n, c, mp in ALLOYS:
        mat, temp = f"{ID}:{n}", recipe_temp(mp + 273)
        recipe("material", f"{n}_ingot", {"type": "tconstruct:material", "ingredient": {"item": f"{ID}:{n}_ingot"},
                                          "material": mat, "needed": 1, "value": 1})
        recipe("material", f"{n}_nugget", {"type": "tconstruct:material", "ingredient": {"item": f"{ID}:{n}_nugget"},
                                           "material": mat, "needed": 9, "value": 1})
        recipe("material", f"{n}_block", {"type": "tconstruct:material", "ingredient": {"item": f"{ID}:{n}_block"},
                                          "leftover": {"item": f"{ID}:{n}_ingot", "count": 1},
                                          "material": mat, "needed": 1, "value": 9})
        recipe("material", f"{n}_fluid", {"type": "tconstruct:material_fluid",
                                          "fluid": {"fluid": f"{ID}:{n}", "amount": INGOT}, "output": mat,
                                          "temperature": temp})
        recipe("material", f"{n}_melting", {"type": "tconstruct:material_melting", "input": mat,
                                            "result": {"fluid": f"{ID}:{n}", "amount": INGOT}, "temperature": temp})


def clean():
    for base in (EXTRA, ROOT):
        shutil.rmtree(os.path.join(base, "data", ID, "recipe", "tconstruct"), ignore_errors=True)


def main():
    clean()
    write_fluids()
    write_textures()
    write_lang()
    write_alloy_items()
    write_special_fluids()
    write_materials_xml()
    skipped = write_alloys()
    write_materials()
    print("alloy smelter recipes without a Tinkers alloy / basin recipe:", ", ".join(skipped))


if __name__ == "__main__":
    sys.exit(main())
