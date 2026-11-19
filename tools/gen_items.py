"""Generate `crates/mc-item/src/generated.rs` from the Java source.

Reads the `itemRegistry.addObject(id, name, (new ItemX(args)).setters...)`
lines of `net.minecraft.item.Item.registerItems` (ids 256 and up; block
items are derived from the block table at run time) and resolves, as the
constructors run them, each item's maximum stack size, maximum damage,
`hasSubtypes`, `full3D`, texture and translation key. Tool and armor
durability come from `Item.ToolMaterial` / `ItemArmor.ArmorMaterial`.

Usage:
    python tools/gen_items.py <path to Tellinq-CB-1.7.10> > crates/mc-item/src/generated.rs

The output is checked in; re-run this after changing the generator.
"""

import os
import re
import sys

JAVA = sys.argv[1] if len(sys.argv) > 1 else "../Tellinq-CB-1.7.10"
ITEM_DIR = os.path.join(JAVA, "src/main/java/net/minecraft/item")


def read(path):
    with open(path, encoding="utf8", errors="replace") as f:
        return f.read()


TOOL_USES = {"WOOD": 59, "STONE": 131, "IRON": 250, "EMERALD": 1561, "GOLD": 32}
ARMOR_FACTOR = {"CLOTH": 5, "CHAIN": 15, "IRON": 15, "GOLD": 7, "DIAMOND": 33}
ARMOR_REDUCTION = {
    "CLOTH": [1, 3, 2, 1],
    "CHAIN": [2, 5, 4, 1],
    "IRON": [2, 6, 5, 2],
    "GOLD": [2, 5, 3, 1],
    "DIAMOND": [3, 8, 6, 3],
}
ARMOR_BASE = [11, 16, 15, 13]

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


def split_args(s):
    out, depth, cur = [], 0, ""
    for ch in s:
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        if ch == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


def class_chain(cls):
    """The class and its superclasses up to `Item`, most derived first."""
    chain = []
    while cls and cls != "Item":
        path = os.path.join(ITEM_DIR, cls + ".java")
        if not os.path.exists(path):
            break
        src = read(path)
        chain.append((cls, src))
        m = re.search(r"class\s+" + cls + r"\s+extends\s+(\w+)", src)
        cls = m.group(1) if m else None
    return chain


def constructor_effects(cls):
    """Setter effects of the constructors, base class first."""
    eff = {}
    for name, src in reversed(class_chain(cls)):
        m = re.search(r"(?:public|protected)?\s+" + name + r"\s*\([^)]*\)\s*\{", src)
        if not m:
            continue
        body = src[m.end():m.end() + 1500]
        body = body[: body.find("\n    }")]
        for k, v in re.findall(r"this\.(maxStackSize)\s*=\s*(\d+)", body):
            eff["stack"] = int(v)
        for v in re.findall(r"this\.setMaxStackSize\((\d+)\)", body):
            eff["stack"] = int(v)
        for v in re.findall(r"this\.setMaxDamage\((\d+)\)", body):
            eff["damage"] = int(v)
        if "getMaxUses()" in body:
            eff["damage"] = "tool"
        if "getDurability(" in body:
            eff["damage"] = "armor"
        # `setCreativeTab((CreativeTabs)null)` clears it.
        for v in re.findall(r"this\.setCreativeTab\((?:CreativeTabs\.(\w+)|(?:\(CreativeTabs\)\s*)?null)\)", body):
            eff["tab"] = v or None
        if "this.setHasSubtypes(true)" in body:
            eff["subtypes"] = True
        if "this.setFull3D()" in body or "this.bFull3D = true" in body:
            eff["full3d"] = True
    return eff


def full3d_override(cls):
    for _, src in class_chain(cls):
        if re.search(r"boolean isFull3D\(\)\s*\{\s*return true;", src):
            return True
    return False


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    src = read(os.path.join(ITEM_DIR, "Item.java"))
    start = src.index("public static void registerItems()")
    body = src[start:src.index("HashSet var1", start)]
    # `Item var0 = (new ItemBucket(...))...;` is registered later by name.
    locals_ = dict(re.findall(r"Item (var\d+) = (.*);", body))
    items = []
    for line in body.splitlines():
        m = re.match(r'\s*itemRegistry\.addObject\((\d+), "(\w+)", (.*)\);\s*$', line)
        if not m:
            continue
        iid, name, expr = int(m.group(1)), m.group(2), m.group(3)
        expr = locals_.get(expr, expr)
        cm = re.search(r"new (\w+)\(", expr)
        cls = cm.group(1)
        # Constructor arguments.
        i = cm.end()
        depth, j = 1, i
        while depth:
            if expr[j] == "(":
                depth += 1
            elif expr[j] == ")":
                depth -= 1
            j += 1
        args = split_args(expr[i:j - 1])
        chain = expr[j:]
        eff = constructor_effects(cls)
        stack = eff.get("stack", 64)
        damage = eff.get("damage", 0)
        armor = None
        if damage == "tool":
            mat = re.search(r"ToolMaterial\.(\w+)", expr).group(1)
            damage = TOOL_USES[mat]
        elif damage == "armor":
            mat = re.search(r"ArmorMaterial\.(\w+)", expr).group(1)
            slot = int(args[2])
            damage = ARMOR_BASE[slot] * ARMOR_FACTOR[mat]
            armor = (slot, ARMOR_REDUCTION[mat][slot])
        subtypes = eff.get("subtypes", False)
        full3d = eff.get("full3d", False) or full3d_override(cls)
        for v in re.findall(r"\.setMaxStackSize\((\d+)\)", chain):
            stack = int(v)
        for v in re.findall(r"\.setMaxDamage\((\d+)\)", chain):
            damage = int(v)
        if ".setHasSubtypes(true)" in chain:
            subtypes = True
        if ".setFull3D()" in chain:
            full3d = True
        tab = eff.get("tab")
        for v in re.findall(r"\.setCreativeTab\((?:CreativeTabs\.(\w+)|null)\)", chain):
            tab = v or None
        un = re.search(r'\.setUnlocalizedName\("(\w+)"\)', chain)
        tex = re.search(r'\.setTextureName\("([\w/]+)"\)', chain)
        items.append(dict(id=iid, name=name, cls=cls, unlocalized=un.group(1) if un else name,
                          texture=tex.group(1) if tex else None, stack=stack, damage=damage,
                          subtypes=subtypes, full3d=full3d, armor=armor,
                          tab=TABS[tab] if tab else None))

    w = sys.stdout.write
    w("// @generated by tools/gen_items.py from the Java source — do not edit.\n//\n")
    w("// Source: net.minecraft.item.Item.registerItems and the item classes'\n")
    w("// constructors.\n\n")
    w("use super::ItemDef;\n\n")
    w("/// Every item with an id of 256 or more, by id.\n")
    w(f"pub static ITEMS: [ItemDef; {len(items)}] = [\n")
    for it in items:
        tex = f'Some("{it["texture"]}")' if it["texture"] else "None"
        armor = f"Some({it['armor']})" if it["armor"] else "None"
        w("    ItemDef {\n")
        w(f"        id: {it['id']},\n")
        w(f"        name: \"{it['name']}\",\n")
        w(f"        class: \"{it['cls']}\",\n")
        w(f"        unlocalized: \"{it['unlocalized']}\",\n")
        w(f"        texture: {tex},\n")
        w(f"        max_stack: {it['stack']},\n")
        w(f"        max_damage: {it['damage']},\n")
        w(f"        has_subtypes: {str(it['subtypes']).lower()},\n")
        w(f"        full_3d: {str(it['full3d']).lower()},\n")
        w(f"        armor: {armor},\n")
        w("        block: None,\n")
        tab = "None" if it["tab"] is None else f"Some({it['tab']})"
        w(f"        creative_tab: {tab},\n")
        w("    },\n")
    w("];\n")


main()
