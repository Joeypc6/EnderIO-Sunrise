#!/usr/bin/env python3
"""Drafts of Ender IO's ten Tinkers' Construct materials for Tinkers 1.20's own JSON (code comes later, TIC.md).

Writes tools/tic/{definition,stats,traits}/<alloy>.json (the bodies of data/<ns>/tinkering/materials/...) and
tools/tic/modifiers/<name>.json (data/<ns>/tinkering/modifiers/..., Ender IO's own traits). Java's numbers are those of
integration/tic/materials/TicMaterials.java; the formulas below turn TiC 1.12's stat types into 1.20's:

  head    durability = Java head durability, mining_speed = Java speed, melee_attack = Java attack,
          mining_tier = Java harvest level (0 wood, 1 stone, 2 iron, 3 diamond, 4+ netherite)
  handle  durability = (modifier * head + flat) / head - 1, clamped to 1.20's -0.35..0.25 range; the other three
          multipliers have no Java counterpart: 0
  grip    1.20 mirrors the handle's durability and the head's attack: durability = handle's, melee_damage = head's
          attack, accuracy 0
  limb    durability = head durability; draw_speed = (Java draw speed - 1) * 0.1; velocity = (range - 1) * 0.05 +
          bonus damage * 0.02; accuracy 0; all clamped to 1.20's -0.3..0.3
  binding {} (1.20's binding has no numbers; Java's extra durability is the grip's durability above only through the
          handle formula, so it is listed in TIC.md and not applied)
"""
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
ID = "enderio"
# name: (head dur, speed, attack, level, handle modifier, handle flat, extra flat, bow (draw, range, bonus))
JAVA = {
    "electrical_steel": (306, 6.5, 2.25, 2, 0.75, 80, 75, (1.5, 0.9, 1.0)),
    "energetic_alloy": (690, 2.5, 5.6, 3, 2.0, -800, 400, (0.5, 0.8, 1.0)),
    "vibrant_alloy": (220, 3.5, 9.0, 4, 0.5, -50, 60, (0.75, 1.0, 5.0)),
    "redstone_alloy": (120, 2.5, 1.5, 0, 1.0, -5, 150, (2.5, 0.4, 0.0)),
    "conductive_iron": (106, 6.75, 1.25, 2, 1.25, 100, 250, (1.5, 0.9, 1.25)),
    "pulsating_iron": (920, 6.0, 2.0, 1, 1.05, 250, 250, (0.25, 3.5, 6.0)),
    "dark_steel": (550, 7.0, 6.0, 4, 0.9, 150, 250, (0.3, 2.5, 9.0)),   # level: DarkSteelConfig miningLevel[0] = 4
    "soularium": (900,   # Tinkers session: mid-tier, 800-1000 (Java 1555)
                    1.0, 1.0, 0, 0.5, 1500, 1250, (0.1, 0.5, 0.0)),
    "end_steel": (400, 8.25, 5.0, 5, 0.9, 50, 150, (0.3, 2.5, 9.0)),    # level: miningLevel[1] = 5
    "construction_alloy": (50, 1.25, 1.0, 1, 0.5, 10, 10, (3.0, 0.5, 0.0)),
}
TIERS = {0: "minecraft:wood", 1: "minecraft:stone", 2: "minecraft:iron", 3: "minecraft:diamond", 4: "minecraft:diamond"}  # Tinkers session: netherite only for the top tier (end steel)
# (1.20 tier number of the definition: wood 0 .. netherite 4)
DEF_TIER = {0: 1, 1: 1, 2: 2, 3: 3, 4: 3, 5: 4}


def clamp(v, lo, hi):
    return max(lo, min(hi, v))


def r(v, n=2):
    return round(v + 0.0, n)


def stats(name):
    dur, speed, atk, lvl, mod, flat, extra, (draw, rng, bonus) = JAVA[name]
    atk = min(atk, 3.5)
    hd = r(clamp((mod * dur + flat) / dur - 1, -0.35, 0.25))
    return {"stats": {
        "tconstruct:binding": {},
        "tconstruct:grip": {"accuracy": 0.0, "durability": hd, "melee_damage": atk},
        "tconstruct:handle": {"durability": hd, "melee_damage": 0.0, "melee_speed": 0.0, "mining_speed": 0.0},
        "tconstruct:head": {"durability": dur, "melee_attack": atk, "mining_speed": speed,
                            "mining_tier": TIERS.get(lvl, "minecraft:netherite")},
        "tconstruct:limb": {"accuracy": 0.0, "draw_speed": r(clamp((draw - 1) * 0.1, -0.25, 0.25)),
                            "durability": dur,
                            "velocity": r(clamp((rng - 1) * 0.05 + bonus * 0.02, -0.25, 0.25))},
    }}


def tr(name, level=1):
    return {"name": name, "level": level}


# Java trait -> 1.20 (see TIC.md); per Java stat: head -> tconstruct:head, handle -> handle + grip, extra -> binding,
# bow -> limb, projectile / bowstring -> no 1.20 stat (kept in "default" with a note in TIC.md).
TRAITS = {
    "electrical_steel": {"default": [tr("tconstruct:lightweight")], "head": [tr("enderio:shocking")]},
    "energetic_alloy": {"default": [tr("tconstruct:stonebound")], "head": [tr("enderio:unnatural")],
                        "handle": [tr("tconstruct:holy")]},
    "vibrant_alloy": {"default": [tr("enderio:enderpickup")], "head": [tr("enderio:enderport", 2)]},
    "redstone_alloy": {"default": [tr("enderio:crude")], "head": [tr("enderio:shocking")],
                       "handle": [tr("tconstruct:writable")]},
    "conductive_iron": {"default": [tr("tconstruct:lightweight")], "head": [tr("enderio:crude", 2)]},
    "pulsating_iron": {"default": [tr("enderio:enderport", 1)], "head": [tr("enderio:enderport", 3)],
                       "handle": [tr("enderio:enderport", 1)], "binding": [tr("enderio:enderport", 1)],
                       "projectile": [tr("tconstruct:venom")]},
    "dark_steel": {"default": [tr("enderio:unnatural")], "head": [tr("tconstruct:enderference")],
                   "binding": [tr("tconstruct:dense")], "limb": [tr("tconstruct:dense")]},
    "soularium": {"default": [tr("enderio:duritos")], "head": [tr("tconstruct:fiery")],
                  "binding": [tr("tconstruct:jagged")], "handle": [tr("tconstruct:fiery")],
                  "bowstring": [tr("tconstruct:writable")]},
    "end_steel": {"default": [tr("enderio:unnatural")], "head": [tr("tconstruct:enderference"), tr("enderio:alien")]},
    "construction_alloy": {"default": [tr("enderio:cheapskate")]},
}
# Java stat name -> 1.20 stat types
STAT = {"head": ["tconstruct:head"], "handle": ["tconstruct:handle", "tconstruct:grip"],
        "binding": ["tconstruct:binding"], "limb": ["tconstruct:limb"]}


def traits(name):
    t = TRAITS[name]
    out = {"default": t.get("default", [])}
    per = {}
    for k, v in t.items():
        if k == "default":
            continue
        if k in STAT:
            for s in STAT[k]:
                per.setdefault(s, []).extend(v)
        else:
            # projectile / bowstring: no stat of that name in 1.20; applied to every stat instead (documented).
            out["default"] = out["default"] + v
    if per:
        out["perStat"] = per
    return out


def definition(name):
    lvl = JAVA[name][3]
    return {"craftable": False, "hidden": False, "sortOrder": 30 + list(JAVA).index(name),
            "tier": DEF_TIER[lvl]}


def write(path, obj):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(obj, indent=2) + "\n")


# Ender IO's own modifiers: bodies for data/enderio/tinkering/modifiers/. The modules Tinkers 1.20 has no counterpart
# for (random teleport, direct pickup, the TiC 1.12 traits whose source is not in the reference tree) stay empty and
# are Rust code later (TIC.md).
MODIFIERS = {
    "enderpickup": {"level_display": "tconstruct:default", "modules": [], "priority": 10},
    "enderport": {"level_display": "tconstruct:default", "modules": [], "priority": 12},
    "shocking": {"level_display": "tconstruct:default", "modules": []},
    "crude": {"level_display": "tconstruct:default", "modules": []},
    "unnatural": {"level_display": "tconstruct:default", "modules": []},
    "alien": {"level_display": "tconstruct:default", "modules": []},
    "duritos": {"level_display": "tconstruct:default", "modules": []},
    "cheapskate": {"level_display": "tconstruct:default", "modules": []},
}


def main():
    rows = []
    for name in JAVA:
        write(os.path.join(HERE, "definition", f"{name}.json"), definition(name))
        s = stats(name)
        write(os.path.join(HERE, "stats", f"{name}.json"), s)
        write(os.path.join(HERE, "traits", f"{name}.json"), traits(name))
        st = s["stats"]
        rows.append((name, st["tconstruct:head"], st["tconstruct:handle"], st["tconstruct:limb"]))
    for name, body in MODIFIERS.items():
        write(os.path.join(HERE, "modifiers", f"{name}.json"), body)
    for name, h, hd, lb in rows:
        print(f"| {name} | {h['durability']} | {h['mining_speed']} | {h['mining_tier'].split(':')[1]} | {h['melee_attack']} | "
              f"{hd['durability']} | {lb['draw_speed']} | {lb['velocity']} |")


if __name__ == "__main__":
    main()
