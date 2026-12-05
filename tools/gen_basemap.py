#!/usr/bin/env python3
"""Packs Natural Earth coastlines, country borders and lakes into data/basemap/basemap.bin for Limoniter's GeoJSON map.

Usage: python -I tools/gen_basemap.py <folder of downloaded files> <output file>

The folder holds these Natural Earth GeoJSON files (public domain, naturalearthdata.com; the copies at
github.com/nvkelso/natural-earth-vector/tree/master/geojson are used):
  ne_110m_coastline  ne_110m_admin_0_boundary_lines_land  ne_110m_lakes
  ne_50m_coastline   ne_50m_admin_0_boundary_lines_land   ne_50m_lakes
Nothing is invented here: every point is one of the source's, rounded to 1/100 degree (about 1 km) and thinned
with Douglas-Peucker at that tolerance.

Format (all of it raw-deflated, as data/names is; miniz_oxide reads it):
  "LMB1", then 6 layers in the order 110m coast, 110m borders, 110m lakes, 50m coast, 50m borders, 50m lakes.
  A layer is: varint path count, then each path: varint point count, then the points as zigzag-varint deltas of
  (longitude, latitude) in 1/100 degree, the first point's delta being from (0, 0).
  Lake paths are closed rings (the last point repeats the first); coast and border paths are open lines.
"""
import json, os, sys, zlib

QUANT = 100
TOLERANCE = 1.0  # in quantised units


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return out


def zigzag(n):
    return (n << 1) ^ (n >> 63) if n < 0 else n << 1


def dp(points, tol):
    if len(points) < 3:
        return points
    keep = [False] * len(points)
    keep[0] = keep[-1] = True
    stack = [(0, len(points) - 1)]
    while stack:
        a, b = stack.pop()
        (ax, ay), (bx, by) = points[a], points[b]
        dx, dy = bx - ax, by - ay
        length = (dx * dx + dy * dy) ** 0.5
        far, at = -1.0, -1
        for i in range(a + 1, b):
            px, py = points[i]
            if length == 0:
                d = ((px - ax) ** 2 + (py - ay) ** 2) ** 0.5
            else:
                d = abs(dy * (px - ax) - dx * (py - ay)) / length
            if d > far:
                far, at = d, i
        if far > tol:
            keep[at] = True
            stack.append((a, at))
            stack.append((at, b))
    return [p for p, k in zip(points, keep) if k]


def paths_of(geometry, closed):
    kind, c = geometry["type"], geometry["coordinates"]
    if kind == "LineString":
        return [c]
    if kind == "MultiLineString":
        return c
    if kind == "Polygon":
        return c
    if kind == "MultiPolygon":
        return [ring for poly in c for ring in poly]
    return []


def layer(path, closed):
    data = json.load(open(path))
    paths = []
    for f in data["features"]:
        if not f.get("geometry"):
            continue
        for line in paths_of(f["geometry"], closed):
            pts = [(round(p[0] * QUANT), round(p[1] * QUANT)) for p in line]
            dedup = [p for i, p in enumerate(pts) if i == 0 or p != pts[i - 1]]
            if closed and len(dedup) > 1 and dedup[0] == dedup[-1]:
                simple = dp(dedup[:-1], TOLERANCE)
                simple.append(simple[0])
            else:
                simple = dp(dedup, TOLERANCE)
            if len(simple) >= (4 if closed else 2):
                paths.append(simple)
    out = varint(len(paths))
    total = 0
    for p in paths:
        out += varint(len(p))
        px = py = 0
        for x, y in p:
            out += varint(zigzag(x - px)) + varint(zigzag(y - py))
            px, py = x, y
        total += len(p)
    print(os.path.basename(path), len(paths), "paths", total, "points")
    return bytes(out)


def main():
    folder, target = sys.argv[1], sys.argv[2]
    blob = b"LMB1"
    for scale in ("110m", "50m"):
        for name, closed in (("coastline", False), ("admin_0_boundary_lines_land", False), ("lakes", True)):
            blob += layer(os.path.join(folder, "ne_%s_%s.geojson" % (scale, name)), closed)
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    packed = c.compress(blob) + c.flush()
    open(target, "wb").write(packed)
    print("raw", len(blob), "packed", len(packed))


main()
