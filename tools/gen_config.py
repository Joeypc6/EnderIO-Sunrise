#!/usr/bin/env python3
"""Reads Ender IO 5.3.72's *Config.java (decompiled) and writes src/config_table.rs: every config value with its
section, key, default, range, comment and sync flag, as Java declares them.  Run:
  python tools/gen_config.py <decomp>/enderio/src/crazypants/enderio > src/config_table.rs
"""
import os, re, sys

SRC = sys.argv[1]
ROOTS = {  # package dir -> Java's mod id (the config file's name: config/enderio/<modid>.json)
    'base': 'enderio',
    'machines': 'enderiomachines',
    'conduits': 'enderioconduits',
    'invpanel': 'enderioinvpanel',
    'powertools': 'enderiopowertools',
}


def strip_comments(s):
    out, i, n = [], 0, len(s)
    while i < n:
        c = s[i]
        if c == '"':
            j = i + 1
            while s[j] != '"':
                j += 2 if s[j] == '\\' else 1
            out.append(s[i:j + 1])
            i = j + 1
        elif s.startswith('//', i):
            while i < n and s[i] != '\n':
                i += 1
        elif s.startswith('/*', i):
            i = s.index('*/', i) + 2
        else:
            out.append(c)
            i += 1
    return ''.join(out)


def match_paren(s, i):
    depth, j = 0, i
    while True:
        c = s[j]
        if c == '"':
            j += 1
            while s[j] != '"':
                j += 2 if s[j] == '\\' else 1
        elif c in '({[':
            depth += 1
        elif c in ')}]':
            depth -= 1
            if depth == 0:
                return j
        j += 1


def split_args(s):
    args, depth, cur, j = [], 0, '', 0
    while j < len(s):
        c = s[j]
        if c == '"':
            k = j + 1
            while s[k] != '"':
                k += 2 if s[k] == '\\' else 1
            cur += s[j:k + 1]
            j = k + 1
            continue
        if c in '({[':
            depth += 1
        if c in ')}]':
            depth -= 1
        if c == ',' and depth == 0:
            args.append(cur.strip())
            cur = ''
        else:
            cur += c
        j += 1
    if cur.strip():
        args.append(cur.strip())
    return args


def jstr(tok):
    parts = re.findall(r'"((?:[^"\\]|\\.)*)"', tok)
    txt = ''.join(parts)
    txt = txt.replace('\\n', '\n').replace('\\"', '"').replace("\\'", "'").replace('\\\\', '\\')
    return txt


def num(tok):
    if tok.strip() == 'LIMIT':
        return 21862
    t = tok.strip().rstrip('FfLlDd').replace('_', '')
    return float(t) if re.search(r'[.eE]', t) else int(t)


sections = {}  # "Class.NAME" -> (pkg, path)
files = []
for pkg in ROOTS:
    for dp, _, fs in os.walk(os.path.join(SRC, pkg, 'config')):
        for f in sorted(fs):
            if (f.endswith('.java') and 'Config' in f and '$' not in f
                    and f not in ('Config.java', 'ConfigHandlerEIO.java')
                    and 'recipes' not in dp and 'command' not in dp and 'factory' not in dp):
                files.append((pkg, os.path.join(dp, f)))
files.sort()

texts = {p: strip_comments(open(p, encoding='utf-8').read()) for _, p in files}

defs = []
for pkg, path in files:
    cls = os.path.basename(path)[:-5]
    for m in re.finditer(r'(\w+)\s*=\s*([\w.]+)\.section\("([^"]*)"\)', texts[path]):
        defs.append((pkg, cls, m.group(1), m.group(2), m.group(3)))


def lookup(pkg, cls, expr):
    if expr in ('Config.F', 'BaseConfig.F'):
        return (pkg, '')
    if f'{cls}.{expr}' in sections:
        return sections[f'{cls}.{expr}']
    return sections.get(expr)


for _ in range(10):
    for pkg, cls, name, parent, sec in defs:
        r = lookup(pkg, cls, parent)
        if r is None:
            continue
        rp, rpath = r
        full = (rpath + sec) if sec.startswith('.') else sec
        sections[f'{cls}.{name}'] = (rp, full)

entries, seen = [], set()
for pkg, path in files:
    cls = os.path.basename(path)[:-5]
    t = texts[path]
    for m in re.finditer(r'\b(\w+)\s*\.(make|makeFluid)\(', t):
        fac, kind = m.group(1), m.group(2)
        r = sections.get(f'{cls}.{fac}') or sections.get(fac)
        if r is None:
            print(f'// UNRESOLVED factory {fac} in {cls}', file=sys.stderr)
            continue
        o = m.end() - 1
        c = match_paren(t, o)
        args = split_args(t[o + 1:c])
        k = c + 1
        mods = {}
        while True:
            mm = re.match(r'\s*\.(setMin|setMax|setRange|sync|startup|setComment)\(', t[k:])
            if not mm:
                break
            o2 = k + mm.end() - 1
            c2 = match_paren(t, o2)
            mods[mm.group(1)] = split_args(t[o2 + 1:c2])
            k = c2 + 1
        key = jstr(args[0])
        ent = dict(pkg=pkg, cls=cls, section=r[1], key=key, mods=mods)
        if kind == 'makeFluid':
            ent.update(type='fluid', default=jstr(args[1]), comment=jstr(args[2]) if len(args) > 2 else '')
        else:
            d = args[1]
            valid = None
            comment = ''
            rest = args[2:]
            if rest and rest[0].startswith('new String[]'):
                valid = re.findall(r'"([^"]*)"', rest[0])
                rest = rest[1:]
            if rest:
                comment = jstr(rest[0])
            if d in ('true', 'false'):
                ent.update(type='bool', default=d == 'true')
            elif d.startswith('"'):
                ent.update(type='str', default=jstr(d), valid=valid)
            elif d.startswith('new Things'):
                ent.update(type='list', default=re.findall(r'"([^"]*)"', d))
            elif re.fullmatch(r'-?[\d._eE]+[FfLlDd]?', d):
                v = num(d)
                is_float = isinstance(v, float) or d.endswith(('F', 'f', 'D'))
                ent.update(type='float' if is_float else 'int', default=float(v) if is_float else v)
            elif d.startswith('DarkSteelConfig.COLS.'):
                ent.update(type='str', default=d.split('.')[-1], valid=['COL1', 'COL3', 'COL5', 'COL7', 'COL9'])
            elif d == 'new int[]{0}':
                ent.update(type='list', default=['0'])
            elif d == 'LIMIT':
                ent.update(type='int', default=21862)  # min(XpUtil.getMaxLevelsStorableL(), level for MAX_XP_POINTS), obelisk.rs
            elif d.endswith('[i]') and cls == 'InvpanelConfig':
                continue  # the three remote tiers are added below
            elif 'Math.random' in d:
                ent.update(type='bool', default=False)
            elif re.fullmatch(r'[\w.]+\.[A-Z_]+', d):
                ent.update(type='str', default=d.split('.')[-1], valid=[], enum=d.split('.')[-2])
            else:
                mm = re.match(r'-?[\d.]+', d)
                if mm:
                    ent.update(type='float', default=float(mm.group(0)))
                    print(f'// computed default {d} in {cls}.{key}', file=sys.stderr)
                else:
                    print(f'// UNPARSED default {d} in {cls}.{key}', file=sys.stderr)
                    continue
            ent['comment'] = comment
        ent['stem'] = ROOTS[pkg]
        ident = (ent['stem'], ent['section'], key)
        if ident in seen:
            continue
        seen.add(ident)
        entries.append(ent)

TIERS = {'remoteInventoryMBPerOpenTier': ([100, 25, 15], 'MB required to open the panel', 0),
         'remoteInventoryRFPerTickTier': ([4, 6, 8], 'RF used per tick when the panel is open', 0),
         'remoteInventoryMBCapacityTier': ([2000, 1000, 1500], 'Capacity of the internal tank in MB', 0),
         'remoteInventoryRFCapacityTier': ([60000, 120000, 150000], 'Capacity of the internal energy storage', 0)}
for base, (vals, com, mn) in TIERS.items():
    for i, v in enumerate(vals):
        entries.append(dict(pkg='invpanel', cls='InvpanelConfig', section='invpanel', key=f'{base}{i}', mods={'sync': [], 'setMin': ['0.0']}, type='int', default=v, comment=com, stem='enderioinvpanel'))
for i, f in enumerate(['nutrient_distillation', 'ender_distillation', 'vapor_of_levity']):
    entries.append(dict(pkg='invpanel', cls='InvpanelConfig', section='invpanel', key=f'remoteInventoryFluidTypesTier{i}', mods={'sync': []}, type='str', default=f, valid=[], comment='The type of fluid required', stem='enderioinvpanel'))

ENUMS = {'BloodType': ['RED', 'GREEN', 'AUTO'], 'LootConfig': ['VANILLA', 'DEVELOPMENT', 'DISABLED'], 'TooltipPaintEnum': ['NEVER', 'AUTO', 'ALWAYS']}


CLIENT_ONLY = {('teleport', 'activateJump'), ('teleport', 'activateSneak'), ('teleport', 'visualScale'),
               ('conduit', 'updateLightingWhenHidingFacades'), ('invpanel', 'inventoryPanelScaleText'),
               ('telepad', 'telepadShrinkEffect'), ('farm', 'waterFarmlandParticles'), ('gauge', 'updateFrequency')}


def is_client(e):
    # Not .sync(): the client's own (rendering, GUI, tooltips); the personal sections are the player's.
    if (e['section'], e['key']) in CLIENT_ONLY:
        return True
    return e['cls'] in ('ClientConfig', 'PersonalConfig') or e['section'].startswith('personal')


def rs(s):
    return '"' + s.replace('\\', '\\\\').replace('"', '\\"').replace('\n', '\\n') + '"'


def snake(s):
    s = re.sub(r'[^0-9A-Za-z]+', '_', s)
    s = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', s)
    return s.upper().strip('_')


names = {}
for e in entries:
    last = e['section'].split('.')[-1] if e['section'] else ''
    n = snake(f"{last}_{e['key']}") if last else snake(e['key'])
    names.setdefault(n, []).append(e)
for n, es in names.items():
    for e in es:
        e['const'] = n if len(es) == 1 else snake(f"{e['stem']}_{e['section']}_{e['key']}")
for e in entries:
    e['client'] = is_client(e)


def f64(x):
    r = repr(float(x))
    return r


out = ['// @generated by tools/gen_config.py from Ender IO 5.3.72 (*Config.java). Do not edit.', '',
       'use super::{Def, Kind};', '', 'pub(super) static TABLE: &[Def] = &[']
for e in entries:
    mods = e['mods']
    mn = mx = None
    if 'setMin' in mods:
        mn = num(mods['setMin'][0])
    if 'setMax' in mods:
        mx = num(mods['setMax'][0])
    if 'setRange' in mods:
        mn, mx = num(mods['setRange'][0]), num(mods['setRange'][1])
    t = e['type']
    if t == 'bool':
        kind = f"Kind::Bool({'true' if e['default'] else 'false'})"
    elif t == 'int':
        kind = f"Kind::Int({e['default']})"
    elif t == 'float':
        kind = f"Kind::Float({f64(e['default'])})"
    elif t == 'fluid':
        kind = f"Kind::Fluid({rs(e['default'])})"
    elif t == 'list':
        kind = 'Kind::List(&[' + ', '.join(rs(x) for x in e['default']) + '])'
    else:
        valid = e.get('valid') or []
        if e.get('enum'):
            valid = ENUMS.get(e['enum'], [])
        kind = f"Kind::Str({rs(e['default'])}, &[" + ', '.join(rs(x) for x in valid) + '])'
    # Java's Rod of Return `energyPerTick` has a default (35000) above its own range (1 to 1000): the port always used the
    # default, so the range is left off that one value.
    if t in ('int', 'float') and isinstance(e['default'], (int, float)):
        if (mn is not None and e['default'] < mn) or (mx is not None and e['default'] > mx):
            print(f"// default outside range, range dropped: {e['key']}", file=sys.stderr)
            mn = mx = None
    if mn is not None or mx is not None:
        rng =f"Some(({f64(mn) if mn is not None else '-f64::MAX'}, {f64(mx) if mx is not None else 'f64::MAX'}))"
    else:
        rng = 'None'
    out.append(f"    Def {{ file: {rs(e['stem'])}, section: {rs(e['section'])}, key: {rs(e['key'])}, kind: {kind}, "
               f"range: {rng}, sync: {'true' if 'sync' in mods else 'false'}, client: {'true' if e['client'] else 'false'}, "
               f"comment: {rs(e['comment'])} }},")
out.append('];')
out.append('')
out.append('/// Keys by name (`<last section segment>_<key>` in upper snake case): `"<file>:<section>.<key>"`.')
out.append('#[allow(dead_code)]')
out.append('pub(crate) mod k {')
for e in entries:
    path = (e['section'] + '.' if e['section'] else '') + e['key']
    out.append(f"    pub(crate) const {e['const']}: &str = {rs(e['stem'] + ':' + path)};")
out.append('}')
sys.stdout.buffer.write(('\n'.join(out) + '\n').encode('utf-8'))
print(f'// {len(entries)} entries', file=sys.stderr)
