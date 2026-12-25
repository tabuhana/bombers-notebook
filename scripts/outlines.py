"""Makes crates/brain/outlines.bin, the shores, lakes and borders under the rain map.

    python -I scripts/outlines.py <folder with the four zips> crates/brain/outlines.bin

They are Natural Earth's, in the public domain, from https://naciscdn.org/naturalearth/10m:
physical/ne_10m_coastline.zip, physical/ne_10m_lakes.zip,
cultural/ne_10m_admin_0_boundary_lines_land.zip and
cultural/ne_10m_admin_1_states_provinces_lines.zip.

For each line: one byte for what it is, how many points it has, and then each point as how far
it is north and east of the one before, the first from 0, 0. A number is in groups of 7 bits,
the lowest first, and 0, -1, 1, -2, 2 are 0, 1, 2, 3, 4, also for how many there are.
"""

import math
import os
import struct
import sys
import zipfile

# Parts of a degree, some 200 metres.
FINE = 500
# What is less far off than this, in degrees, is not worth a point.
OFF = 0.003
# Smaller provinces than the map has room for.
PROVINCES_TO = 7.7

SHORE, LAKE, BORDER, DISPUTED, PROVINCE = range(5)


def border(row):
    kind = row["FEATURECLA"]
    if row["TYPE"] != "Land" or kind in ("Overlay limit", "Lease limit"):
        return None
    return BORDER if kind.startswith("International") else DISPUTED


def province(row):
    if row["FEATURECLA"] not in ("Admin-1 boundary", "Admin-1 region boundary"):
        return None
    return PROVINCE if float(row["MIN_ZOOM"]) <= PROVINCES_TO else None


LAYERS = [
    ("ne_10m_coastline", lambda row: SHORE if row["featurecla"] == "Coastline" else None),
    ("ne_10m_lakes", lambda row: LAKE),
    ("ne_10m_admin_0_boundary_lines_land", border),
    ("ne_10m_admin_1_states_provinces_lines", province),
]


def rows(table):
    count, head, size = struct.unpack("<IHH", table[4:12])
    fields, at, start = [], 32, 1
    while table[at] != 13:
        name = table[at : at + 11].split(b"\0")[0].decode()
        fields.append((name, start, start + table[at + 16]))
        start += table[at + 16]
        at += 32
    for n in range(count):
        row = table[head + n * size : head + (n + 1) * size]
        yield {name: row[a:b].decode("utf-8", "replace").strip() for name, a, b in fields}


def lines(file):
    """The lines of each shape, as (north, east)."""
    at = 100
    while at < len(file):
        size = 2 * struct.unpack(">i", file[at + 4 : at + 8])[0]
        shape = file[at + 8 : at + 8 + size]
        at += 8 + size
        if struct.unpack("<i", shape[:4])[0] == 0:
            yield []
            continue
        parts, points = struct.unpack("<ii", shape[36:44])
        first = struct.unpack(f"<{parts}i", shape[44 : 44 + 4 * parts])
        flat = struct.unpack(f"<{2 * points}d", shape[44 + 4 * parts : 44 + 4 * parts + 16 * points])
        points_of = list(zip(flat[1::2], flat[0::2]))
        yield [points_of[a:b] for a, b in zip(first, first[1:] + (points,))]


def fewer(line):
    """Without the points that lie on the way between others."""
    keep, todo = {0, len(line) - 1}, [(0, len(line) - 1)]
    while todo:
        a, b = todo.pop()
        (north, east), (to_north, to_east) = line[a], line[b]
        # A degree to the east is shorter the farther it is from the middle.
        wide = max(math.cos(math.radians(north)), 0.05)
        along, across = to_north - north, (to_east - east) * wide
        length = along * along + across * across
        most, at = OFF * OFF, None
        for n in range(a + 1, b):
            up, right = line[n][0] - north, (line[n][1] - east) * wide
            part = 0 if length == 0 else min(1, max(0, (up * along + right * across) / length))
            far = (up - part * along) ** 2 + (right - part * across) ** 2
            if far > most:
                most, at = far, n
        if at is not None:
            keep.add(at)
            todo += [(a, at), (at, b)]
    return [line[n] for n in sorted(keep)]


def number(value):
    value = value * 2 if value >= 0 else -value * 2 - 1
    said = bytearray()
    while value > 127:
        said.append(value & 127 | 128)
        value >>= 7
    said.append(value)
    return said


def main(folder, to):
    made = bytearray()
    for name, kind_of in LAYERS:
        z = zipfile.ZipFile(os.path.join(folder, name + ".zip"))
        count, before = [0, 0], len(made)
        for row, parts in zip(rows(z.read(name + ".dbf")), lines(z.read(name + ".shp")), strict=True):
            kind = kind_of(row)
            if kind is None:
                continue
            for line in parts:
                points = [(round(n * FINE), round(e * FINE)) for n, e in fewer(line)]
                points = [p for n, p in enumerate(points) if n == 0 or p != points[n - 1]]
                if len(points) < 2:
                    continue
                made.append(kind)
                made += number(len(points))
                north = east = 0
                for point in points:
                    made += number(point[0] - north) + number(point[1] - east)
                    north, east = point
                count[0] += 1
                count[1] += len(points)
        print(name, count[0], "lines,", count[1], "points,", len(made) - before, "bytes")
    with open(to, "wb") as file:
        file.write(made)
    print(len(made), "bytes")


main(*sys.argv[1:])
