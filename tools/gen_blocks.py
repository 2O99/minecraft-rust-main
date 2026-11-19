"""Generate `crates/mc-world/src/block/generated.rs` from the Java source.

Reads `net.minecraft.block.Block.registerBlocks`, every block class in
`net.minecraft.block`, and `net.minecraft.block.material.Material`, and
resolves — following the class hierarchy and the setter chains exactly as
the Java constructors run them — each block's material, light opacity, light
value, hardness, resistance, `isOpaqueCube`, `renderAsNormalBlock`,
`getRenderType`, `getRenderBlockPass`, random ticking, tile-entity flag,
step sound and slipperiness.

Usage:
    python tools/gen_blocks.py <path to Tellinq-CB-1.7.10> > crates/mc-world/src/block/generated.rs

The output is checked in; re-run this after changing the generator.
"""

import os
import re
import sys

JAVA = sys.argv[1] if len(sys.argv) > 1 else "../Tellinq-CB-1.7.10"
BLOCK_DIR = os.path.join(JAVA, "src/main/java/net/minecraft/block")
MAT_FILE = os.path.join(BLOCK_DIR, "material/Material.java")


def read(path):
    with open(path, encoding="utf8", errors="replace") as f:
        return f.read()


def body_after(src, start):
    """Return the text between the brace at/after `start` and its match."""
    i = src.index("{", start)
    depth = 0
    for j in range(i, len(src)):
        if src[j] == "{":
            depth += 1
        elif src[j] == "}":
            depth -= 1
            if depth == 0:
                return src[i + 1 : j]
    raise ValueError("unbalanced")


def split_args(s):
    out, depth, cur = [], 0, ""
    for ch in s:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        if ch == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


def paren_content(s, open_idx):
    depth = 0
    for j in range(open_idx, len(s)):
        if s[j] == "(":
            depth += 1
        elif s[j] == ")":
            depth -= 1
            if depth == 0:
                return s[open_idx + 1 : j], j
    raise ValueError("unbalanced parens")


# ------------------------------------------------------------- materials
MATERIAL_BASE = {
    "Material": dict(liquid=False, solid=True, blocks_movement=True, can_block_grass=True),
    "MaterialLiquid": dict(liquid=True, solid=False, blocks_movement=False, can_block_grass=True),
    "MaterialLogic": dict(liquid=False, solid=False, blocks_movement=False, can_block_grass=False),
    "MaterialTransparent": dict(liquid=False, solid=False, blocks_movement=False, can_block_grass=False),
    "MaterialPortal": dict(liquid=False, solid=False, blocks_movement=False, can_block_grass=False),
}


def parse_materials():
    src = read(MAT_FILE)
    mats = {}
    for m in re.finditer(r"public static final Material (\w+) = ", src):
        name = m.group(1)
        rest = src[m.end():]
        # The declaration ends at the first `;` outside braces/parens — the
        # cobweb material (`field_151569_G`) is an anonymous subclass whose
        # body contains its own semicolons.
        depth = 0
        for end, ch in enumerate(rest):
            if ch in "({":
                depth += 1
            elif ch in ")}":
                depth -= 1
            elif ch == ";" and depth == 0:
                break
        decl = rest[:end]
        base = re.search(r"new (Material\w*)\(", decl).group(1)
        p = dict(MATERIAL_BASE[base])
        p.update(translucent=False, burning=False, replaceable=False, requires_tool=False, mobility=0)
        if "blocksMovement() {\n            return false;" in decl:
            p["blocks_movement"] = False
        # Subclass constructors call setters too (`MaterialTransparent` and
        # `MaterialLiquid` make themselves replaceable); they run first.
        setters = []
        if base != "Material":
            sub = read(os.path.join(BLOCK_DIR, f"material/{base}.java"))
            setters += re.findall(r"this\.(set\w+)\(\)", sub)
        setters += re.findall(r"\.(set\w+)\(\)", decl)
        for setter in setters:
            if setter == "setTranslucent":
                p["translucent"] = True
            elif setter == "setBurning":
                p["burning"] = True
            elif setter == "setReplaceable":
                p["replaceable"] = True
            elif setter == "setRequiresTool":
                p["requires_tool"] = True
            elif setter == "setNoPushMobility":
                p["mobility"] = 1
            elif setter == "setImmovableMobility":
                p["mobility"] = 2
        p["opaque"] = (not p["translucent"]) and p["blocks_movement"]
        mats[name] = p
    return mats


# --------------------------------------------------------------- classes
class JClass:
    def __init__(self, name, src):
        self.name = name
        self.src = src
        m = re.search(r"class " + name + r"\b(?:\s+extends\s+(\w+))?(?:\s+implements\s+([\w,\s]+))?\s*\{", src)
        self.parent = m.group(1) if m else None
        self.implements = [s.strip() for s in (m.group(2) or "").split(",") if s.strip()] if m else []
        self.methods = {}
        for meth in ("isOpaqueCube", "renderAsNormalBlock", "getRenderType", "getRenderBlockPass"):
            mm = re.search(r"public (?:boolean|int) " + meth + r"\(\)\s*\{", src)
            if mm:
                b = body_after(src, mm.start()).strip()
                r = re.fullmatch(r"return (.+);", b, re.S)
                self.methods[meth] = r.group(1).strip() if r else b
        # Constructors: keep each with its parameter list and body.
        self.ctors = []
        for cm in re.finditer(r"(?:public|protected|private)\s+" + name + r"\s*\(([^)]*)\)\s*\{", src):
            params = [p.strip().split()[-1] for p in cm.group(1).split(",") if p.strip()]
            self.ctors.append((params, body_after(src, cm.start())))


def parse_classes():
    classes = {}
    for fn in os.listdir(BLOCK_DIR):
        if fn.endswith(".java"):
            name = fn[:-5]
            classes[name] = JClass(name, read(os.path.join(BLOCK_DIR, fn)))
    return classes


# ----------------------------------------------------------- registry
SETTER = re.compile(r"\.(\w+)\(")

# `CreativeTabs` indices (`getTabIndex`).
TABS = {
    "tabBlock": 0,
    "tabDecorations": 1,
    "tabRedstone": 2,
    "tabTransport": 3,
    "tabMisc": 4,
    "tabAllSearch": 5,
    "tabFood": 6,
    "tabTools": 7,
    "tabCombat": 8,
    "tabBrewing": 9,
    "tabMaterials": 10,
    "tabInventory": 11,
}


# `Block.soundType*` fields → the statics in `block/mod.rs`.
SOUND_TYPES = {
    "soundTypeStone": "SOUND_TYPE_STONE",
    "soundTypeWood": "SOUND_TYPE_WOOD",
    "soundTypeGravel": "SOUND_TYPE_GRAVEL",
    "soundTypeGrass": "SOUND_TYPE_GRASS",
    "soundTypePiston": "SOUND_TYPE_PISTON",
    "soundTypeMetal": "SOUND_TYPE_METAL",
    "soundTypeGlass": "SOUND_TYPE_GLASS",
    "soundTypeCloth": "SOUND_TYPE_CLOTH",
    "field_149776_m": "SOUND_TYPE_SAND",
    "soundTypeSnow": "SOUND_TYPE_SNOW",
    "soundTypeLadder": "SOUND_TYPE_LADDER",
    "soundTypeAnvil": "SOUND_TYPE_ANVIL",
}


class Inst:
    """A block instance under construction."""

    def __init__(self):
        self.cls = None
        self.args = []
        self.material = None
        self.hardness = 0.0
        self.resistance = 0.0
        self.light_opacity = None
        self.light_value = 0
        self.ticks = False
        self.texture = None
        self.unlocalized = None
        self.opaque_flag = False  # `this.opaque = true` in BlockSlab(double)
        self.base = None  # stairs / walls: the model block
        self.tab = None  # `setCreativeTab`: a CreativeTabs field name
        self.step_sound = "soundTypeStone"  # Block(Material): `this.stepSound = soundTypeStone`
        self.slipperiness = 0.6  # Block(Material): `this.slipperiness = 0.6F`


def set_hardness(inst, h):
    inst.hardness = h
    if inst.resistance < h * 5.0:
        inst.resistance = h * 5.0


def parse_float(s):
    return float(s.rstrip("FfDd"))


def apply_setters(inst, chain, variables):
    for m in SETTER.finditer(chain):
        name = m.group(1)
        args, _ = paren_content(chain, m.end() - 1)
        a = split_args(args)
        if name == "setHardness":
            set_hardness(inst, parse_float(a[0]))
        elif name == "setResistance":
            inst.resistance = parse_float(a[0]) * 3.0
        elif name == "setBlockUnbreakable":
            set_hardness(inst, -1.0)
        elif name == "setLightOpacity":
            inst.light_opacity = int(a[0])
        elif name == "setLightLevel":
            inst.light_value = int(15.0 * parse_float(a[0]))
        elif name == "setTickRandomly":
            inst.ticks = a[0] == "true"
        elif name == "setBlockTextureName":
            inst.texture = a[0].strip('"')
        elif name == "setBlockName":
            inst.unlocalized = a[0].strip('"')
        elif name == "setCreativeTab":
            inst.tab = None if "null" in a[0] else a[0].split(".")[-1]
        elif name == "setStepSound":
            inst.step_sound = a[0]


def class_chain(classes, name):
    chain = []
    while name and name in classes:
        chain.append(classes[name])
        name = classes[name].parent
    return chain  # derived first


def material_arg(expr):
    m = re.search(r"Material\.(\w+)", expr)
    return m.group(1) if m else None


def run_constructors(classes, inst, cls_name, args, variables):
    """Simulate the constructor chain base → derived for the setters we track."""
    chain = class_chain(classes, cls_name)
    # Bind arguments down the chain: find, for each class, the constructor
    # matching the arity of the call from the subclass, and the super(...)
    # arguments it passes up.
    bound = []  # (class, env) derived first
    call_args = args
    for c in chain:
        if not c.ctors:
            bound.append((c, {}))
            continue
        ctor = next((k for k in c.ctors if len(k[0]) == len(call_args)), c.ctors[0])
        env = dict(zip(ctor[0], call_args))
        body = ctor[1]
        # Follow `this(...)` delegation within the class (e.g. BlockBush()
        # → BlockBush(Material.plants)); the delegate's body runs first.
        for _ in range(4):
            tm = re.match(r"\s*this\(", body)
            if not tm:
                break
            targs, end = paren_content(body, tm.end() - 1)
            targs = [env.get(x, x) for x in split_args(targs)]
            rest = body[end + 1 :]
            ctor = next((k for k in c.ctors if len(k[0]) == len(targs) and k[1] is not body), ctor)
            env = dict(zip(ctor[0], targs))
            body = ctor[1] + ";\n" + rest
        bound.append((c, env, body))
        sm = re.search(r"super\(", body)
        if sm:
            sargs, _ = paren_content(body, sm.end() - 1)
            call_args = [env.get(x, x) for x in split_args(sargs)]
        else:
            call_args = []
        if c.name == "Block":
            break
    # Material: the Material.X passed to Block(Material), resolved through env.
    for item in bound:
        if item[0].name == "Block" and len(item) == 3:
            env = item[1]
            mat = next(iter(env.values()), None)
            if mat is not None:
                inst.material = material_arg(mat) or inst.material
    # Execute constructor bodies from base to derived.
    for item in reversed(bound):
        if len(item) < 3:
            continue
        c, env, body = item
        if c.name == "Block":
            continue
        # Stairs: `super(p_base.blockMaterial)` — material from the model block.
        if c.name == "BlockStairs" and inst.base is not None:
            inst.material = inst.base.material
        # Pane / slab etc. bind their own fields.
        for line in body.split(";"):
            line = line.strip()
            if line.startswith("if") or line.startswith("} else") or line.startswith("else"):
                pass
            if "this.setLightOpacity(" in line:
                inst.light_opacity = int(re.search(r"setLightOpacity\((\d+)\)", line).group(1))
            hm = re.search(r"this\.setHardness\((-?[\d.]+)F?\)", line)
            if hm:
                set_hardness(inst, float(hm.group(1)))
            if "this.setTickRandomly(true)" in line:
                # BlockRedstoneOre / BlockStaticLiquid guard this with a
                # condition on a constructor argument; see the overrides.
                inst.ticks = True
            if "this.opaque = true" in line:
                inst.opaque_flag = True
        # `setCreativeTab((CreativeTabs)null)` (crops, stems) clears it.
        for tab in re.finditer(r"this\.setCreativeTab\((?:CreativeTabs\.(\w+)|(?:\(CreativeTabs\)\s*)?null)\)", body):
            inst.tab = tab.group(1)
        snd = re.search(r"this\.setStepSound\((\w+)\)", body)
        if snd:
            inst.step_sound = snd.group(1)
        elif "this.setStepSound(" in body and inst.base is not None:
            # BlockStairs / BlockWall: `this.setStepSound(base.stepSound)`.
            inst.step_sound = inst.base.step_sound
        slip = re.search(r"this\.slipperiness = ([\d.]+)F", body)
        if slip:
            inst.slipperiness = float(slip.group(1))
        tex = re.search(r'this\.setBlockTextureName\("([^"]+)"\)', body)
        if tex:
            inst.texture = tex.group(1)
        inst.ctor_env = getattr(inst, "ctor_env", {})
        inst.ctor_env[c.name] = env


def parse_new(expr):
    """`new ClassName(args)` → (ClassName, [args], rest-of-chain)."""
    m = re.search(r"new (\w+)\(", expr)
    args, end = paren_content(expr, m.end() - 1)
    return m.group(1), split_args(args), expr[end + 1 :]


def build_registry(classes, mats):
    src = read(os.path.join(BLOCK_DIR, "Block.java"))
    reg = body_after(src, src.index("public static void registerBlocks()"))
    variables = {}
    blocks = []
    for stmt in reg.split(";\n"):
        stmt = stmt.strip()
        vm = re.match(r"Block (var\d+) = (.+)", stmt, re.S)
        am = re.match(r'blockRegistry\.addObject\((\d+), "(\w+)", (.+)\)$', stmt, re.S)
        if vm:
            variables[vm.group(1)] = make(classes, vm.group(2), variables)
        elif am:
            bid, name, expr = int(am.group(1)), am.group(2), am.group(3)
            inst = variables[expr.strip()] if expr.strip() in variables else make(classes, expr, variables)
            blocks.append((bid, name, inst))
    return blocks


def make(classes, expr, variables):
    inst = Inst()
    cls, args, chain = parse_new(expr)
    inst.cls = cls
    inst.args = args
    if cls == "BlockStairs" or cls == "BlockWall" or cls == "BlockStem":
        if args and args[0] in variables:
            inst.base = variables[args[0]]
    inst.material = material_arg(args[0]) if args and material_arg(args[0]) else None
    run_constructors(classes, inst, cls, args, variables)
    if args and material_arg(" ".join(args)) and cls in ("Block", "BlockGlass", "BlockColored", "BlockStainedGlass",
                                                         "BlockGlowstone", "BlockDoor", "BlockTrapDoor",
                                                         "BlockHugeMushroom", "BlockDynamicLiquid",
                                                         "BlockStaticLiquid", "BlockPane", "BlockFence",
                                                         "BlockEndPortal", "BlockPressurePlate",
                                                         "BlockPressurePlateWeighted"):
        inst.material = material_arg(" ".join(args))
    if inst.base is not None and inst.material is None:
        inst.material = inst.base.material
    if inst.base is not None and cls in ("BlockStairs", "BlockWall"):
        # this.setHardness(base.blockHardness);
        # this.setResistance(base.blockResistance / 3.0F);
        set_hardness(inst, inst.base.hardness)
        inst.resistance = inst.base.resistance
    apply_setters(inst, "(" + ")" + chain, variables)
    return inst


# ---------------------------------------------------------- evaluation
def lookup(classes, cls, meth):
    for c in class_chain(classes, cls):
        if meth in c.methods:
            return c.name, c.methods[meth]
    return None, None


def is_tile_provider(classes, cls):
    for c in class_chain(classes, cls):
        if c.name == "BlockContainer" or "ITileEntityProvider" in c.implements:
            return True
    return False


def evaluate(classes, mats, bid, name, inst):
    arg_true = lambda: bool(inst.args) and inst.args[0] == "true"
    _, opaque = lookup(classes, inst.cls, "isOpaqueCube")
    if opaque == "true":
        opaque_cube = True
    elif opaque == "false":
        opaque_cube = False
    elif opaque == "!this.field_150121_P":
        opaque_cube = False  # leaves under fancy graphics (vanilla default)
    elif opaque == "this.field_150004_a":
        opaque_cube = arg_true()  # slab: true only for double slabs
    else:
        raise SystemExit(f"unhandled isOpaqueCube for {name}: {opaque}")

    _, normal = lookup(classes, inst.cls, "renderAsNormalBlock")
    if normal in ("true", "false"):
        render_as_normal = normal == "true"
    elif normal == "this.field_150004_a":
        render_as_normal = arg_true()
    else:
        raise SystemExit(f"unhandled renderAsNormalBlock for {name}: {normal}")

    _, rt = lookup(classes, inst.cls, "getRenderType")
    if re.fullmatch(r"-?\d+", rt or ""):
        render_type = int(rt)
    elif rt and "Material.glass ? 41 : 18" in rt:
        render_type = 41 if inst.material == "glass" else 18
    else:
        raise SystemExit(f"unhandled getRenderType for {name}: {rt}")

    owner, rp = lookup(classes, inst.cls, "getRenderBlockPass")
    if owner == "Block":
        render_pass = 0  # vanilla; the CheatBreaker override is X-ray (not ported)
    elif re.fullmatch(r"\d+", rp):
        render_pass = int(rp)
    elif "Material.water ? 1 : 0" in rp:
        render_pass = 1 if inst.material == "water" else 0
    elif rp == "this.field_150149_b.getRenderBlockPass()":
        render_pass = 0  # stairs: every model block uses pass 0
    else:
        raise SystemExit(f"unhandled getRenderBlockPass for {name}: {rp}")

    # Block(Material) sets lightOpacity from isOpaqueCube() *during* the base
    # constructor, before subclass fields exist: slabs and leaves see their
    # field as false there. Explicit setters afterwards override it.
    if inst.light_opacity is not None:
        opacity = inst.light_opacity
    else:
        early_opaque = opaque_cube
        if opaque == "this.field_150004_a":
            early_opaque = False
        if opaque == "!this.field_150121_P":
            early_opaque = True
        opacity = 255 if early_opaque else 0

    ticks = inst.ticks
    if inst.cls == "BlockRedstoneOre":
        ticks = arg_true()
    if inst.cls == "BlockStaticLiquid":
        ticks = inst.material == "lava"

    if inst.material is None:
        raise SystemExit(f"no material for {name} ({inst.cls})")
    texture = inst.texture or name
    return dict(
        id=bid, name=name, cls=inst.cls, texture=texture, unlocalized=inst.unlocalized or name,
        material=inst.material, hardness=inst.hardness, resistance=inst.resistance,
        light_opacity=opacity, light_value=inst.light_value, opaque_cube=opaque_cube,
        render_as_normal=render_as_normal, render_type=render_type, render_pass=render_pass,
        ticks=ticks, tile_entity=is_tile_provider(classes, inst.cls),
        tab=TABS[inst.tab] if inst.tab else None,
        step_sound=SOUND_TYPES[inst.step_sound], slipperiness=inst.slipperiness,
    )


def rust_f32(v):
    s = repr(float(v))
    return s if "." in s or "e" in s else s + ".0"


def main():
    mats = parse_materials()
    classes = parse_classes()
    blocks = [evaluate(classes, mats, *b) for b in build_registry(classes, mats)]
    out = []
    w = out.append
    w("// @generated by tools/gen_blocks.py from the Java source — do not edit.")
    w("//")
    w("// Sources: net.minecraft.block.Block.registerBlocks, every block class in")
    w("// net.minecraft.block, and net.minecraft.block.material.Material.")
    w("")
    w("use super::{BlockDef, Material};")
    w("")
    for n, p in mats.items():
        const = re.sub(r"(?<=[a-z])(?=[A-Z])", "_", n).upper()
        w(f"pub static {const}: Material = Material {{")
        w(f'    name: "{n}",')
        for k in ("liquid", "solid", "blocks_movement", "can_block_grass", "translucent",
                  "burning", "replaceable", "requires_tool", "opaque"):
            w(f"    {k}: {str(p[k]).lower()},")
        w(f"    mobility: {p['mobility']},")
        w("};")
    w("")
    w(f"/// All {len(blocks)} blocks registered by vanilla 1.7.10, in id order.")
    w("pub static BLOCKS: &[BlockDef] = &[")
    for b in blocks:
        const = re.sub(r"(?<=[a-z])(?=[A-Z])", "_", b["material"]).upper()
        w("    BlockDef {")
        w(f"        id: {b['id']},")
        w(f'        name: "{b["name"]}",')
        w(f'        class: "{b["cls"]}",')
        w(f'        texture: "{b["texture"]}",')
        w(f'        unlocalized: "{b["unlocalized"]}",')
        w(f"        material: &{const},")
        w(f"        hardness: {rust_f32(b['hardness'])},")
        w(f"        resistance: {rust_f32(b['resistance'])},")
        w(f"        light_opacity: {b['light_opacity']},")
        w(f"        light_value: {b['light_value']},")
        w(f"        opaque_cube: {str(b['opaque_cube']).lower()},")
        w(f"        render_as_normal: {str(b['render_as_normal']).lower()},")
        w(f"        render_type: {b['render_type']},")
        w(f"        render_pass: {b['render_pass']},")
        w(f"        ticks_randomly: {str(b['ticks']).lower()},")
        w(f"        tile_entity: {str(b['tile_entity']).lower()},")
        tab = "None" if b["tab"] is None else f"Some({b['tab']})"
        w(f"        creative_tab: {tab},")
        w(f"        step_sound: &super::{b['step_sound']},")
        w(f"        slipperiness: {rust_f32(b['slipperiness'])},")
        w("    },")
    w("];")
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    sys.stdout.write("\n".join(out) + "\n")


if __name__ == "__main__":
    main()
