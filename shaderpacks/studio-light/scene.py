"""The studio scene: a small glass and steel house with lamps, a desk and trees, built with commands.

Usage: scene.py [--out FILE]  -- write `horizon-ctl script` lines (stdout by default).
Run them in a creative superflat world, the player near 0 -60 0 so the chunks are loaded:
`horizon-ctl script FILE`. Every block is placed by command from fixed seeds, so each run is the same.
"""
import argparse
import random

G = -60  # first air block of a superflat world; the grass is at G - 1


def fill(x1, y1, z1, x2, y2, z2, block):
    return f'command fill {x1} {y1} {z1} {x2} {y2} {z2} {block}'


def block(x, y, z, name):
    return f'command setblock {x} {y} {z} {name}'


def tree(x, z, height, seed):
    rng = random.Random(seed)
    top = G + height
    out = []
    for dy, r in ((-2, 2), (-1, 3), (0, 2), (1, 2), (2, 1)):
        for dx in range(-r, r + 1):
            for dz in range(-r, r + 1):
                d = dx * dx + dz * dz
                if d > r * r + 1 or (d >= r * r - 1 and rng.random() < 0.45):
                    continue
                out.append(block(x + dx, top + dy, z + dz, 'minecraft:oak_leaves[persistent=true]'))
    out.append(fill(x, G, z, x, top, z, 'minecraft:spruce_log'))
    return out


def house():
    steel = 'minecraft:gray_concrete'
    out = [
        fill(-5, G - 1, -4, 5, G - 1, 4, 'minecraft:spruce_planks'),
        # Terrace to the south: a flat, pale surface that shows every shadow edge.
        fill(-5, G - 1, 5, 6, G - 1, 9, 'minecraft:smooth_stone'),
        # Glass walls, then the steel frame.
        fill(-5, G, -4, 5, G + 3, -4, 'minecraft:glass'),
        fill(-5, G, 4, 5, G + 3, 4, 'minecraft:glass'),
        fill(-5, G, -3, -5, G + 3, 3, 'minecraft:glass'),
        fill(5, G, -3, 5, G + 3, 3, 'minecraft:glass'),
    ]
    for x in (-5, -2, 2, 5):
        for z in (-4, 4):
            out.append(fill(x, G, z, x, G + 3, z, steel))
    for x in (-5, 5):
        out.append(fill(x, G, 0, x, G + 3, 0, steel))
    # Roof: one block overhang, two skylight strips that drop bars of light inside.
    out += [
        fill(-6, G + 4, -5, 6, G + 4, 5, steel),
        fill(-3, G + 4, -2, -2, G + 4, 2, 'minecraft:glass'),
        fill(2, G + 4, -2, 2, G + 4, 2, 'minecraft:glass'),
        # Door opening in the south wall.
        fill(0, G, 4, 1, G + 2, 4, 'minecraft:air'),
    ]
    # Desk, chair, a shelf and lamps.
    out += [
        fill(-1, G, -2, 1, G, -2, 'minecraft:dark_oak_slab[type=top]'),
        block(0, G, -1, 'minecraft:spruce_stairs[facing=south]'),
        block(-1, G + 1, -2, 'minecraft:lantern'),
        fill(-4, G, -3, -4, G + 1, -2, 'minecraft:bookshelf'),
        block(-4, G + 2, -3, 'minecraft:lantern'),
        block(4, G, -3, 'minecraft:barrel'),
        block(4, G + 1, -3, 'minecraft:lantern'),
        block(-4, G + 3, 2, 'minecraft:lantern[hanging=true]'),
        block(4, G + 3, 2, 'minecraft:lantern[hanging=true]'),
        # Lamp posts on the terrace.
        fill(-4, G, 8, -4, G + 1, 8, 'minecraft:dark_oak_fence'),
        block(-4, G + 2, 8, 'minecraft:lantern'),
        fill(5, G, 8, 5, G + 1, 8, 'minecraft:dark_oak_fence'),
        block(5, G + 2, 8, 'minecraft:lantern'),
    ]
    return out


def commands():
    out = [
        'command gamemode creative',
        'command gamerule advance_time false',
        'command gamerule advance_weather false',
        'command gamerule spawn_mobs false',
        'command gamerule random_tick_speed 0',
        'command weather clear',
        'command time set noon',
    ]
    for y in range(G, G + 14, 7):
        for x in (-24, 0):
            for z in (-24, 0):
                out.append(fill(x, y, z, x + 23, y + 6, z + 23, 'minecraft:air'))
    out.append(fill(-24, G - 1, -24, 23, G - 1, 23, 'minecraft:grass_block'))
    out += house()
    trees = [(-11, -7, 6), (-9, 6, 5), (-13, 12, 7), (9, -9, 7), (12, 0, 6), (13, 9, 5),
             (-1, -11, 8), (-15, -1, 6), (5, -15, 6), (17, -5, 7), (-7, -16, 7), (-16, 16, 6)]
    for i, (x, z, h) in enumerate(trees):
        out += tree(x, z, h, 100 + i)
    rng = random.Random(7)
    taken = {(x, z) for x, z, _ in trees}
    for _ in range(90):
        x, z = rng.randint(-20, 20), rng.randint(-20, 20)
        if (-7 <= x <= 7 and -6 <= z <= 10) or (x, z) in taken:
            continue
        plant = rng.choice(['short_grass', 'short_grass', 'fern', 'dandelion', 'oxeye_daisy'])
        out.append(block(x, G, z, f'minecraft:{plant}'))
    # A figure at the desk stands in for the maid: it shows how entities are lit.
    out += [
        f'command summon minecraft:villager 1.5 {G} -0.5 {{NoAI:1b,Silent:1b,Rotation:[160f,0f]}}',
        'command kill @e[type=minecraft:item]',
    ]
    return out


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--out')
    a = p.parse_args()
    text = '\n'.join(commands()) + '\n'
    if a.out:
        open(a.out, 'w', encoding='utf-8').write(text)
    else:
        print(text, end='')
