Base map for Limoniter's GeoJSON map preview (works with no network).

basemap.bin  Coastlines, country land borders and lakes at 1:110 million (the world view) and 1:50 million
             (when zoomed in), from Natural Earth (https://www.naturalearthdata.com/). Natural Earth is in the
             PUBLIC DOMAIN: "All versions of Natural Earth raster + vector map data found on this website are
             in the public domain. You may use the maps in any manner, including modifying the content and
             design, electronic dissemination, and offset printing. The primary authors, Tom Patterson and Nathaniel
             Vaughn Kelso, and all other contributors renounce all financial claim to the maps and invite you to
             use them for personal, educational, and commercial purposes. No permission is needed to use Natural
             Earth. Crediting the authors is unnecessary." (naturalearthdata.com/about/terms-of-use)

Source files (GeoJSON copies of Natural Earth's shapefiles, from
https://github.com/nvkelso/natural-earth-vector/tree/master/geojson, fetched 4 Dec 2026):
  ne_110m_coastline  ne_110m_admin_0_boundary_lines_land  ne_110m_lakes
  ne_50m_coastline   ne_50m_admin_0_boundary_lines_land   ne_50m_lakes

Built by tools/gen_basemap.py: every point is one of the source's, rounded to 1/100 degree (about 1 km) and thinned
with Douglas-Peucker at that tolerance, then delta-coded and deflated. Nothing is invented. Format: see the script.
Rebuild:  python3 -I tools/gen_basemap.py <folder with the six .geojson files> data/basemap/basemap.bin
