//! Edits to GeoJSON text, as the map makes them, with no window. Every function takes the text and what to do and
//! returns the new text; the caller turns the two into the one smallest change (`json_edit::minimal`) and puts that
//! through the buffer, so Undo is one step, and layout, comments and key order elsewhere stay as they were.
//! A vertex moved changes two numbers. A vertex added or removed changes one position and its comma. A new feature
//! is appended to the collection laid out like the last one.

use crate::geo_ops::Geom;
use crate::geojson::{Feature, Pos, Shape};
use crate::i18n::tr;
use crate::json_edit::{self as je, Edit, Tree};
use crate::json_spans::{self as spans, NONE, Parsed, Ty};

pub type Out = Result<String, String>;

/// A number with at most `places` decimals and no zeros at the end.
pub fn fmt_num(v: f64, places: usize) -> String {
    let mut s = format!("{v:.places$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_string() } else { s }
}

fn pos_json(p: Pos, places: usize) -> String {
    format!("[{}, {}]", fmt_num(p[0], places), fmt_num(p[1], places))
}

fn list_json(points: &[Pos], places: usize) -> String {
    format!("[{}]", points.iter().map(|p| pos_json(*p, places)).collect::<Vec<_>>().join(", "))
}

fn parse(text: &str) -> Result<Parsed, String> {
    spans::parse(text).map_err(|e| crate::i18n::tf!("The text must be valid JSON before the map can edit it ({}).", e.message))
}

/// Parses, lets `f` say what to change, and makes the changes.
fn run(text: &str, f: impl FnOnce(&Tree<'_>) -> Result<Vec<Edit>, String>) -> Out {
    let parsed = parse(text)?;
    let tree = Tree { text, nodes: &parsed.nodes };
    let edits = f(&tree)?;
    Ok(je::apply(text, &edits))
}

fn unreadable() -> String {
    tr("This feature has parts the map could not read, so it has to be edited in the text.").to_string()
}

/// The node whose value starts at this byte.
pub fn node_at(tree: &Tree<'_>, off: usize) -> Option<usize> {
    let i = tree.at_offset(off)?;
    (tree.nodes[i].value.0 as usize == off).then_some(i)
}

/// The member of an object with this key.
pub fn member(tree: &Tree<'_>, object: usize, key: &str) -> Option<usize> {
    if tree.nodes[object].ty != Ty::Object {
        return None;
    }
    tree.children(object).into_iter().find(|c| tree.key_text(*c) == key)
}

fn number(tree: &Tree<'_>, node: usize) -> Option<f64> {
    tree.value_text(node).trim().parse().ok()
}

/// Where a shape's positions are written.
pub struct ShapeNodes {
    /// The array holding each ring (a line is one ring; a point is its own position).
    pub containers: Vec<usize>,
    /// The position nodes of each ring.
    pub rings: Vec<Vec<usize>>,
    /// Whether a ring's text repeats its first position at the end (polygons).
    pub closed: Vec<bool>,
    pub polygon: bool,
    pub point: bool,
}

pub fn shape_nodes(tree: &Tree<'_>, f: &Feature, shape: usize) -> Result<ShapeNodes, String> {
    let span = f.shape_spans.get(shape).ok_or_else(unreadable)?;
    let top = node_at(tree, span.bytes.start).ok_or_else(unreadable)?;
    let is_pos = |n: usize| tree.nodes[n].ty == Ty::Array && tree.children(n).first().is_some_and(|c| tree.nodes[*c].ty == Ty::Number);
    match &f.shapes[shape] {
        Shape::Point(_) => {
            if !is_pos(top) {
                return Err(unreadable());
            }
            Ok(ShapeNodes { containers: vec![top], rings: vec![vec![top]], closed: vec![false], polygon: false, point: true })
        }
        Shape::Line(l) => {
            let kids = tree.children(top);
            if kids.len() != l.len() || !kids.iter().all(|k| is_pos(*k)) {
                return Err(unreadable());
            }
            Ok(ShapeNodes { containers: vec![top], rings: vec![kids], closed: vec![false], polygon: false, point: false })
        }
        Shape::Polygon(rs) => {
            let ring_nodes = tree.children(top);
            if ring_nodes.len() != rs.len() {
                return Err(unreadable());
            }
            let mut rings = Vec::new();
            let mut closed = Vec::new();
            for (node, parsed) in ring_nodes.iter().zip(rs) {
                let kids = tree.children(*node);
                if !kids.iter().all(|k| is_pos(*k)) || (kids.len() != parsed.len() && kids.len() + 1 != parsed.len()) {
                    return Err(unreadable());
                }
                closed.push(kids.len() == parsed.len());
                rings.push(kids);
            }
            Ok(ShapeNodes { containers: ring_nodes, rings, closed, polygon: true, point: false })
        }
    }
}

/// The first two numbers of a position written as new ones (a third, if there, is kept).
fn set_pos(tree: &Tree<'_>, node: usize, p: Pos, places: usize) -> Result<Vec<Edit>, String> {
    let kids = tree.children(node);
    if kids.len() < 2 {
        return Err(unreadable());
    }
    Ok((0..2).map(|i| Edit { start: tree.nodes[kids[i]].value.0 as usize, end: tree.nodes[kids[i]].value.1 as usize, text: fmt_num(p[i], places) }).collect())
}

fn pos_of(tree: &Tree<'_>, node: usize) -> Option<Pos> {
    let kids = tree.children(node);
    Some([number(tree, *kids.first()?)?, number(tree, *kids.get(1)?)?])
}

/// Moves one vertex. `index` counts the positions of the ring (a polygon's closing position moves with the first).
pub fn move_vertex(text: &str, f: &Feature, shape: usize, ring: usize, index: usize, to: Pos, places: usize) -> Out {
    run(text, |tree| {
        let s = shape_nodes(tree, f, shape)?;
        let nodes = s.rings.get(ring).ok_or_else(unreadable)?;
        let node = *nodes.get(index).ok_or_else(unreadable)?;
        let mut edits = set_pos(tree, node, to, places)?;
        if s.closed[ring] && index == 0 && nodes.len() > 1 {
            edits.extend(set_pos(tree, nodes[nodes.len() - 1], to, places)?);
        }
        Ok(edits)
    })
}

/// A new vertex after the one at `after`, laid out like its neighbours.
pub fn insert_vertex(text: &str, f: &Feature, shape: usize, ring: usize, after: usize, p: Pos, places: usize) -> Out {
    run(text, |tree| {
        let s = shape_nodes(tree, f, shape)?;
        if s.point {
            return Err(tr("A point has one position.").to_string());
        }
        let nodes = s.rings.get(ring).ok_or_else(unreadable)?;
        let node = *nodes.get(after).ok_or_else(unreadable)?;
        let n = &tree.nodes[node];
        let gap = |a: usize, b: usize| -> Option<String> {
            let g = &tree.text[tree.nodes[a].stop()..tree.nodes[b].start()];
            (!g.contains('/') && g.contains(',')).then(|| g.to_string())
        };
        let sep = nodes.get(after + 1).and_then(|next| gap(node, *next)).or_else(|| after.checked_sub(1).and_then(|prev| gap(nodes[prev], node))).unwrap_or_else(|| ", ".to_string());
        let at = n.stop();
        Ok(vec![Edit { start: at, end: at, text: format!("{sep}{}", pos_json(p, places)) }])
    })
}

/// A line grown by one position at its start or its end, laid out like its neighbours.
pub fn extend_line(text: &str, f: &Feature, shape: usize, at_start: bool, to: Pos, places: usize) -> Out {
    if !at_start {
        let last = match f.shapes.get(shape) {
            Some(Shape::Line(l)) => l.len().checked_sub(1).ok_or_else(unreadable)?,
            _ => return Err(tr("Only a line can be extended.").to_string()),
        };
        return insert_vertex(text, f, shape, 0, last, to, places);
    }
    run(text, |tree| {
        if !matches!(f.shapes.get(shape), Some(Shape::Line(_))) {
            return Err(tr("Only a line can be extended.").to_string());
        }
        let s = shape_nodes(tree, f, shape)?;
        let nodes = s.rings.first().ok_or_else(unreadable)?;
        let first = *nodes.first().ok_or_else(unreadable)?;
        let gap = nodes.get(1).and_then(|next| {
            let g = &tree.text[tree.nodes[first].stop()..tree.nodes[*next].start()];
            (!g.contains('/') && g.contains(',')).then(|| g.to_string())
        });
        let at = tree.nodes[first].start();
        Ok(vec![Edit { start: at, end: at, text: format!("{}{}", pos_json(to, places), gap.unwrap_or_else(|| ", ".to_string())) }])
    })
}

/// A vertex's third number, if it has one.
pub fn altitude(text: &str, f: &Feature, shape: usize, ring: usize, index: usize) -> Result<Option<f64>, String> {
    let parsed = parse(text)?;
    let tree = Tree { text, nodes: &parsed.nodes };
    let s = shape_nodes(&tree, f, shape)?;
    let node = *s.rings.get(ring).and_then(|r| r.get(index)).ok_or_else(unreadable)?;
    Ok(tree.children(node).get(2).and_then(|k| number(&tree, *k)))
}

/// Gives a vertex a third number (an altitude, in metres), or takes it away with None. Only that number changes.
pub fn set_altitude(text: &str, f: &Feature, shape: usize, ring: usize, index: usize, altitude: Option<f64>) -> Out {
    run(text, |tree| {
        let s = shape_nodes(tree, f, shape)?;
        let nodes = s.rings.get(ring).ok_or_else(unreadable)?;
        let mut targets = vec![*nodes.get(index).ok_or_else(unreadable)?];
        // A polygon's closing position is the first again, and says the same.
        if s.closed[ring] && index == 0 && nodes.len() > 1 {
            targets.push(nodes[nodes.len() - 1]);
        }
        let mut edits = Vec::new();
        for node in targets {
            let kids = tree.children(node);
            if kids.len() < 2 {
                return Err(unreadable());
            }
            match (altitude, kids.get(2)) {
                (Some(a), Some(third)) => edits.push(Edit { start: tree.nodes[*third].value.0 as usize, end: tree.nodes[*third].value.1 as usize, text: fmt_num(a, 4) }),
                (Some(a), None) => {
                    // Written as the other two are: the same comma and spacing.
                    let at = tree.nodes[kids[1]].stop();
                    let gap = &tree.text[tree.nodes[kids[0]].stop()..tree.nodes[kids[1]].start()];
                    let sep = if gap.contains('/') || !gap.contains(',') { ", " } else { gap };
                    edits.push(Edit { start: at, end: at, text: format!("{sep}{}", fmt_num(a, 4)) });
                }
                (None, Some(third)) => edits.push(Edit { start: tree.nodes[kids[1]].stop(), end: tree.nodes[*third].stop(), text: String::new() }),
                (None, None) => {}
            }
        }
        Ok(edits)
    })
}

/// Removes a vertex. A line keeps two positions and a ring three corners.
pub fn delete_vertex(text: &str, f: &Feature, shape: usize, ring: usize, index: usize) -> Out {
    run(text, |tree| {
        let s = shape_nodes(tree, f, shape)?;
        if s.point {
            return Err(tr("A point has one position; delete the feature instead.").to_string());
        }
        let nodes = s.rings.get(ring).ok_or_else(unreadable)?;
        let least = if s.polygon { if s.closed[ring] { 4 } else { 3 } } else { 2 };
        if nodes.len() <= least {
            return Err(if s.polygon { tr("A ring needs three corners.").to_string() } else { tr("A line needs two positions.").to_string() });
        }
        let node = *nodes.get(index).ok_or_else(unreadable)?;
        let n = &tree.nodes[node];
        let mut edits = Vec::new();
        if let Some(next) = nodes.get(index + 1) {
            edits.push(Edit { start: n.start(), end: tree.nodes[*next].start(), text: String::new() });
        } else {
            let prev = &tree.nodes[nodes[index - 1]];
            edits.push(Edit { start: prev.stop(), end: n.stop(), text: String::new() });
        }
        if s.closed[ring] && index == 0 {
            // The new first corner is the ring's end as well.
            let last = nodes[nodes.len() - 1];
            let new_first = tree.nodes[nodes[1]].value;
            edits.push(Edit { start: tree.nodes[last].value.0 as usize, end: tree.nodes[last].value.1 as usize, text: tree.slice(new_first).to_string() });
        }
        Ok(edits)
    })
}

/// Changes every position of these features (all their shapes), as `map` says.
pub fn transform_features(text: &str, features: &[&Feature], map: &dyn Fn(Pos) -> Pos, places: usize) -> Out {
    run(text, |tree| {
        let mut edits = Vec::new();
        for f in features {
            for shape in 0..f.shapes.len() {
                let s = shape_nodes(tree, f, shape)?;
                for ring in &s.rings {
                    for node in ring {
                        let p = pos_of(tree, *node).ok_or_else(unreadable)?;
                        edits.extend(set_pos(tree, *node, map(p), places)?);
                    }
                }
            }
        }
        Ok(edits)
    })
}

/// The `features` array of a collection (or None: a lone feature or geometry).
fn features_array(tree: &Tree<'_>) -> Option<usize> {
    let c = member(tree, 0, "features")?;
    (tree.nodes[c].ty == Ty::Array).then_some(c)
}

/// What to put in the text for a new feature, laid out like the others.
fn feature_member(tree: &Tree<'_>, geom: &Geom, props: &[(String, String)], places: usize, multi: bool, indent: &str, unit: &str) -> String {
    let geometry = geom.to_json(places);
    if !multi {
        let p = props.iter().map(|(k, v)| format!("{}: {v}", spans::escape(k))).collect::<Vec<_>>().join(", ");
        return format!("{{\"type\": \"Feature\", \"properties\": {{{p}}}, \"geometry\": {geometry}}}");
    }
    let _ = tree;
    let inner = format!("{indent}{unit}");
    let mut s = format!("{{\n{inner}\"type\": \"Feature\",\n{inner}\"properties\": ");
    if props.is_empty() {
        s.push_str("{}");
    } else {
        s.push_str("{\n");
        let rows: Vec<String> = props.iter().map(|(k, v)| format!("{inner}{unit}{}: {v}", spans::escape(k))).collect();
        s.push_str(&rows.join(",\n"));
        s.push_str(&format!("\n{inner}}}"));
    }
    s.push_str(&format!(",\n{inner}\"geometry\": {geometry}\n{indent}}}"));
    s
}

/// Adds features at the end of the collection. Each is a geometry and its properties (name, JSON literal).
pub fn append_features(text: &str, items: &[(Geom, Vec<(String, String)>)], places: usize) -> Out {
    append_with(text, items.len(), |i, tree, multi, indent, unit| feature_member(tree, &items[i].0, &items[i].1, places, multi, indent, unit))
}

/// Adds whole features (as JSON values, so altitudes, ids and any property survive) at the end of the collection,
/// laid out like the last one.
pub fn append_json(text: &str, items: &[serde_json::Value]) -> Out {
    append_with(text, items.len(), |i, _tree, multi, indent, _unit| {
        if !multi {
            return items[i].to_string();
        }
        let pretty = serde_json::to_string_pretty(&items[i]).unwrap_or_default();
        pretty.lines().enumerate().map(|(n, l)| if n == 0 { l.to_string() } else { format!("{indent}{l}") }).collect::<Vec<_>>().join("\n")
    })
}

fn append_with(text: &str, count: usize, member_text: impl Fn(usize, &Tree<'_>, bool, &str, &str) -> String) -> Out {
    if count == 0 {
        return Ok(text.to_string());
    }
    run(text, |tree| {
        let Some(array) = features_array(tree) else {
            return Err(tr("New features can only be added to a FeatureCollection.").to_string());
        };
        let kids = tree.children(array);
        let unit = tree.indent_unit();
        let multi = match kids.last() {
            Some(last) => tree.slice((tree.nodes[*last].start() as u32, tree.nodes[*last].stop() as u32)).contains('\n'),
            None => tree.slice(tree.nodes[0].value).contains('\n'),
        };
        let indent = match kids.last() {
            Some(last) => tree.indent_at(tree.nodes[*last].start()).to_string(),
            None => format!("{}{unit}", tree.indent_at(tree.nodes[array].start())),
        };
        let sep = match kids.last() {
            Some(last) if tree.first_on_line(tree.nodes[*last].start()) => format!(",\n{indent}"),
            _ => ", ".to_string(),
        };
        let members: Vec<String> = (0..count).map(|i| member_text(i, tree, multi, &indent, &unit)).collect();
        if kids.is_empty() {
            // Empty array: the first goes the way `add_member_text` lays things out, the rest follow it.
            return tree.add_member_text(array, &members.join(&if multi { format!(",\n{indent}") } else { ", ".to_string() }));
        }
        let last = *kids.last().expect("not empty");
        Ok(tree.insert_after(last, &members.join(&sep)))
    })
}

/// Takes features out of the collection (the features whose text starts at these bytes).
pub fn delete_features(text: &str, starts: &[usize]) -> Out {
    let mut starts = starts.to_vec();
    starts.sort_unstable();
    starts.dedup();
    let mut text = text.to_string();
    // The last first, so the places of the others hold.
    for start in starts.into_iter().rev() {
        text = run(&text, |tree| {
            let node = node_at(tree, start).ok_or_else(unreadable)?;
            if tree.nodes[node].parent == NONE {
                return Err(tr("The whole file is one feature; clear the text instead.").to_string());
            }
            Ok(tree.delete(node)?.0)
        })?;
    }
    Ok(text)
}

/// A copy of each feature right after it.
pub fn duplicate_features(text: &str, starts: &[usize]) -> Out {
    let mut starts = starts.to_vec();
    starts.sort_unstable();
    starts.dedup();
    let mut text = text.to_string();
    for start in starts.into_iter().rev() {
        text = run(&text, |tree| {
            let node = node_at(tree, start).ok_or_else(unreadable)?;
            if tree.nodes[node].parent == NONE {
                return Err(tr("The whole file is one feature; there is nothing to copy it into.").to_string());
            }
            Ok(tree.duplicate(node)?.0)
        })?;
    }
    Ok(text)
}

/// Gives the feature at `start` this geometry in place of its own.
pub fn replace_geometry(text: &str, start: usize, geom: &Geom, places: usize) -> Out {
    run(text, |tree| {
        let node = node_at(tree, start).ok_or_else(unreadable)?;
        let json = geom.to_json(places);
        if tree.nodes[node].parent == NONE && member(tree, node, "geometry").is_none() && member(tree, node, "coordinates").is_some() {
            // A bare geometry.
            return Ok(tree.set_value(node, &json));
        }
        match member(tree, node, "geometry") {
            Some(g) => Ok(tree.set_value(g, &json)),
            None => tree.add_member_text(node, &format!("\"geometry\": {json}")),
        }
    })
}

/// The feature at `start` takes the first geometry, and a copy of it (same properties) is put after it for each of
/// the others.
pub fn replace_feature_with(text: &str, start: usize, geoms: &[Geom], places: usize) -> Out {
    let Some((first, rest)) = geoms.split_first() else { return Ok(text.to_string()) };
    let parsed = parse(text)?;
    let tree = Tree { text, nodes: &parsed.nodes };
    let node = node_at(&tree, start).ok_or_else(unreadable)?;
    let Some(g) = member(&tree, node, "geometry") else {
        return replace_geometry(text, start, first, places);
    };
    let (f0, f1) = (tree.nodes[node].start(), tree.nodes[node].stop());
    let (g0, g1) = (tree.nodes[g].value.0 as usize, tree.nodes[g].value.1 as usize);
    let copies: Vec<String> = rest.iter().map(|geom| format!("{}{}{}", &text[f0..g0], geom.to_json(places), &text[g1..f1])).collect();
    let mut out = replace_geometry(text, start, first, places)?;
    for copy in copies.iter().rev() {
        out = run(&out, |t| {
            let n = node_at(t, start).ok_or_else(unreadable)?;
            Ok(t.insert_after(n, copy))
        })?;
    }
    Ok(out)
}

/// Adds a hole (a closed ring) to a polygon shape.
pub fn add_hole(text: &str, f: &Feature, shape: usize, ring: &[Pos], places: usize) -> Out {
    run(text, |tree| {
        let s = shape_nodes(tree, f, shape)?;
        if !s.polygon {
            return Err(tr("Only a polygon can have a hole.").to_string());
        }
        let mut closed = ring.to_vec();
        if closed.first() != closed.last() {
            closed.push(closed[0]);
        }
        let container = tree.nodes.iter().position(|n| n.value.0 as usize == f.shape_spans[shape].bytes.start && n.is_container()).ok_or_else(unreadable)?;
        tree.add_member_text(container, &list_json(&closed, places))
    })
}

/// Takes a hole out (ring 1 or later).
pub fn remove_ring(text: &str, f: &Feature, shape: usize, ring: usize) -> Out {
    run(text, |tree| {
        let s = shape_nodes(tree, f, shape)?;
        if !s.polygon || ring == 0 || ring >= s.containers.len() {
            return Err(tr("Only a hole can be removed.").to_string());
        }
        Ok(tree.delete(s.containers[ring])?.0)
    })
}

fn nested(keys: &[String], literal: &str) -> String {
    match keys.split_first() {
        None => literal.to_string(),
        Some((k, rest)) => format!("{{{}: {}}}", spans::escape(k), nested(rest, literal)),
    }
}

fn put(tree: &Tree<'_>, node: usize, keys: &[String], literal: &str) -> Result<Vec<Edit>, String> {
    let Some((key, rest)) = keys.split_first() else { return Ok(Vec::new()) };
    match member(tree, node, key) {
        Some(c) if rest.is_empty() => Ok(tree.set_value(c, literal)),
        Some(c) if tree.nodes[c].ty == Ty::Object => put(tree, c, rest, literal),
        Some(c) => Ok(tree.set_value(c, &nested(rest, literal))),
        None => tree.add_member_text(node, &format!("{}: {}", spans::escape(key), nested(rest, literal))),
    }
}

/// Sets a member of the feature at `start` (`["properties", "name"]`, or `["id"]`) to a JSON literal, making the
/// objects on the way if they aren't there.
pub fn set_member(text: &str, start: usize, path: &[String], literal: &str) -> Out {
    run(text, |tree| {
        let node = node_at(tree, start).ok_or_else(unreadable)?;
        if tree.nodes[node].ty != Ty::Object {
            return Err(unreadable());
        }
        put(tree, node, path, literal)
    })
}

fn walk(tree: &Tree<'_>, start: usize, path: &[String]) -> Result<usize, String> {
    let mut node = node_at(tree, start).ok_or_else(unreadable)?;
    for key in path {
        node = member(tree, node, key).ok_or_else(|| tr("That member isn't there.").to_string())?;
    }
    Ok(node)
}

#[cfg(test)]
/// Takes a member out.
pub fn remove_member(text: &str, start: usize, path: &[String]) -> Out {
    run(text, |tree| Ok(tree.delete(walk(tree, start, path)?)?.0))
}

#[cfg(test)]
/// Renames a member's key.
pub fn rename_member(text: &str, start: usize, path: &[String], to: &str) -> Out {
    run(text, |tree| {
        let node = walk(tree, start, path)?;
        if let Some(parent) = Some(tree.nodes[node].parent).filter(|p| *p != NONE)
            && tree.key_text(node) != to
            && member(tree, parent as usize, to).is_some()
        {
            return Err(tr("There is already a property with that name.").to_string());
        }
        tree.rename_key(node, to)
    })
}

/// Sets the same member in many features with one read of the text.
pub fn set_member_many(text: &str, starts: &[usize], path: &[String], literal: &str) -> Out {
    run(text, |tree| {
        let mut edits = Vec::new();
        for start in starts {
            let node = node_at(tree, *start).ok_or_else(unreadable)?;
            if tree.nodes[node].ty == Ty::Object {
                edits.extend(put(tree, node, path, literal)?);
            }
        }
        Ok(edits)
    })
}

/// Takes the member out of every one of these features that has it.
pub fn remove_member_many(text: &str, starts: &[usize], path: &[String]) -> Out {
    run(text, |tree| {
        let mut edits = Vec::new();
        for start in starts {
            if let Ok(node) = walk(tree, *start, path) {
                edits.extend(tree.delete(node)?.0);
            }
        }
        Ok(edits)
    })
}

/// Renames the member in every one of these features that has it (and has no member of the new name).
pub fn rename_member_many(text: &str, starts: &[usize], path: &[String], to: &str) -> Out {
    run(text, |tree| {
        let mut edits = Vec::new();
        for start in starts {
            if let Ok(node) = walk(tree, *start, path) {
                let parent = tree.nodes[node].parent as usize;
                if member(tree, parent, to).is_none() {
                    edits.extend(tree.rename_key(node, to)?);
                }
            }
        }
        Ok(edits)
    })
}

/// One property of a feature as it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub key: String,
    pub ty: Ty,
    /// A string's text unescaped; anything else as written (nested values compact on one line).
    pub text: String,
}

/// Every feature's properties (in the order of `geo.features`), from one read of the text.
pub fn properties_all(text: &str, geo: &crate::geojson::Geo) -> Vec<Vec<Prop>> {
    let Ok(parsed) = spans::parse(text) else { return vec![Vec::new(); geo.features.len()] };
    let tree = Tree { text, nodes: &parsed.nodes };
    geo.features
        .iter()
        .map(|f| {
            let Some(p) = node_at(&tree, f.span.bytes.start).and_then(|n| member(&tree, n, "properties")) else { return Vec::new() };
            if tree.nodes[p].ty != Ty::Object {
                return Vec::new();
            }
            tree.children(p)
                .into_iter()
                .map(|c| {
                    let n = &tree.nodes[c];
                    let text = match n.ty {
                        Ty::String => spans::unescape(tree.slice(n.value)),
                        Ty::Object | Ty::Array => tree.slice(n.value).split_whitespace().collect::<Vec<_>>().join(" "),
                        _ => tree.slice(n.value).to_string(),
                    };
                    Prop { key: tree.key_text(c), ty: n.ty, text }
                })
                .collect()
        })
        .collect()
}

/// The feature's `id`, as a JSON literal, if it has one.
pub fn feature_id(text: &str, start: usize) -> Option<String> {
    let parsed = spans::parse(text).ok()?;
    let tree = Tree { text, nodes: &parsed.nodes };
    let n = node_at(&tree, start)?;
    member(&tree, n, "id").map(|c| tree.value_text(c).to_string())
}

/// Text typed into a value that is of this type, as a JSON literal: the type is kept (a number must stay one),
/// and a null takes whatever the text looks like.
pub fn literal_typed(ty: Ty, input: &str) -> Result<String, String> {
    use je::Kind;
    let t = input.trim();
    match ty {
        Ty::String => je::literal_for(Kind::Text, input),
        Ty::Number if t.is_empty() => Ok("null".to_string()),
        Ty::Number => je::literal_for(Kind::Number, input),
        Ty::Bool => je::literal_for(Kind::Bool, input),
        Ty::Object | Ty::Array => {
            let p = spans::parse(t).map_err(|e| e.message)?;
            if p.nodes.first().is_some_and(|n| n.ty == ty) { Ok(t.to_string()) } else { Err(tr("That isn't the same kind of value.").to_string()) }
        }
        Ty::Null => Ok(if t.is_empty() || t == "null" {
            "null".to_string()
        } else if spans::is_number(t) || t == "true" || t == "false" {
            t.to_string()
        } else {
            spans::escape(input)
        }),
    }
}

/// The text of the feature at `start`.
pub fn feature_text(text: &str, start: usize) -> Option<String> {
    let parsed = spans::parse(text).ok()?;
    let tree = Tree { text, nodes: &parsed.nodes };
    let n = node_at(&tree, start)?;
    Some(tree.value_text(n).to_string())
}

/// Replaces the feature at `start` with this text, which must be one JSON object.
pub fn replace_feature_text(text: &str, start: usize, new: &str) -> Out {
    let check = spans::parse(new).map_err(|e| e.message)?;
    if check.nodes.first().is_none_or(|n| n.ty != Ty::Object) {
        return Err(tr("A feature is one JSON object.").to_string());
    }
    run(text, |tree| {
        let node = node_at(tree, start).ok_or_else(unreadable)?;
        Ok(tree.set_value(node, new))
    })
}

/// Turns old text and new text into the one change, as the two ends in (line, character) and the replacement.
pub fn one_change(old: &str, new: &str) -> ((usize, usize), (usize, usize), String) {
    let e = je::minimal(old, new);
    (je::line_col(old, e.start), je::line_col(old, e.end), e.text)
}

/// Makes the one change in a buffer, as one undoable step. False if nothing changed.
pub fn put_in_buffer(buf: &mut crate::text_buffer::TextBuffer, old: &str, new: &str) -> bool {
    let (from, to, text) = one_change(old, new);
    buf.replace_text_span(from, to, &text)
}

#[cfg(test)]
#[path = "geo_edit_tests.rs"]
mod tests;
