"""The world group's content changes (world_fx.rs, infinity.rs, magnet.rs, skull.rs, loot.rs), applied to the
generated files by make_fork_content.py, or to the files on disk with `python worldfx_content.py <lang dir>`.

- the four Enderman heads draw through their block entity (`render_shape` INVISIBLE, as BlockEndermanSkull's
  getRenderType);
- Industrial Insulation is no longer a sponge copy (the vanilla sponge would soak water up and turn wet itself; the
  mod's own absorb does Java's);
- Enderios: 10 food and 0.8 saturation (EnderFood.ENDERIOS; 26.3's saturation = food x modifier x 2);
- the owl egg's thrown entity type;
- the 1.12 lang keys the server's texts and the potions use (owl egg, electromagnet, potion names).
"""

import json
import os
import sys

ID = "enderio"
HEADS = ["enderman_head", "reanimated_enderman_head", "tormented_enderman_head", "reanimated_tormented_enderman_head"]
LANG_PREFIXES = (
    "potion.effect.enderio.", "splash_potion.effect.enderio.", "lingering_potion.effect.enderio.",
    "enderio.owlegg.", "item.item_magnet.enabled", "item.item_magnet.disabled",
)


def parse_lang(text):
    out = {}
    for line in text.splitlines():
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        if k.startswith(LANG_PREFIXES):
            out[k] = v
    return out


def apply(files, lang_texts):
    """`files`: path -> bytes (data/<id>/sunrise/..., assets/...). `lang_texts`: 'en_us' -> the 1.12 .lang text."""
    def edit(name, fn):
        if name in files:
            files[name] = json.dumps(fn(json.loads(files[name])), indent=1, ensure_ascii=False).encode()

    def head(d):
        d.setdefault("properties", {})["render_shape"] = "INVISIBLE"
        return d

    for h in HEADS:
        edit(f"data/{ID}/sunrise/block/{h}.json", head)

    def insulation(d):
        d["template"] = "minecraft:stone"
        return d

    edit(f"data/{ID}/sunrise/block/industrial_insulation.json", insulation)

    def enderios(d):
        d.setdefault("components", {})["minecraft:food"] = {"nutrition": 10, "saturation": 16.0}
        return d

    edit(f"data/{ID}/sunrise/item/enderios.json", enderios)
    files[f"data/{ID}/sunrise/entity_type/owl_egg.json"] = json.dumps(
        {"template": "minecraft:snowball", "item": f"{ID}:owl_egg", "damage": 0.0}, indent=1).encode()

    for lang, text in lang_texts.items():
        name = f"assets/{ID}/lang/{lang}.json"
        if name not in files:
            continue
        d = json.loads(files[name])
        d.update(parse_lang(text))
        files[name] = json.dumps(d, indent=1, ensure_ascii=False).encode()


def jar_langs(z):
    out = {}
    for n in z.namelist():
        if n.startswith(f"assets/{ID}/lang/") and n.endswith(".lang"):
            out[os.path.basename(n)[:-5].lower()] = z.read(n).decode("utf-8", "replace")
    return out


def main(lang_dir):
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    files = {}
    for tree in ("data", "assets"):
        for dirpath, _, names in os.walk(os.path.join(root, tree)):
            for n in names:
                full = os.path.join(dirpath, n)
                rel = os.path.relpath(full, root).replace(os.sep, "/")
                if rel.endswith(".json"):
                    files[rel] = open(full, "rb").read()
    before = dict(files)
    langs = {}
    for n in os.listdir(lang_dir):
        if n.endswith(".lang"):
            langs[n[:-5].lower()] = open(os.path.join(lang_dir, n), encoding="utf-8", errors="replace").read()
    apply(files, langs)
    changed = 0
    for name, data in files.items():
        if before.get(name) != data:
            path = os.path.join(root, *name.split("/"))
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "wb") as f:
                f.write(data)
            changed += 1
    print(changed, "files changed")


if __name__ == "__main__":
    main(sys.argv[1])
