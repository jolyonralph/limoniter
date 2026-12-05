//! XMP: the RDF/XML parsed, every property flattened to a path (`dc:creator[1]`,
//! `Iptc4xmpCore:CreatorContactInfo/Iptc4xmpCore:CiEmailWork`), language alternatives with their language, one table
//! per namespace, and the packet pretty-printed at the end.

use roxmltree::{Document, Node};

use super::{Out, base64, clip, table};
use crate::i18n::{tf, tr};
use crate::image_meta::{AiKind, Section, Table};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

const NAMESPACES: &[(&str, &str)] = &[
    ("http://purl.org/dc/elements/1.1/", "Dublin Core"),
    ("http://ns.adobe.com/xap/1.0/", "XMP Basic"),
    ("http://ns.adobe.com/xap/1.0/rights/", "XMP Rights"),
    ("http://ns.adobe.com/xap/1.0/mm/", "XMP Media Management"),
    ("http://ns.adobe.com/xap/1.0/bj/", "XMP Basic Job Ticket"),
    ("http://ns.adobe.com/xap/1.0/t/pg/", "XMP Paged-Text"),
    ("http://ns.adobe.com/xmp/1.0/DynamicMedia/", "XMP Dynamic Media"),
    ("http://ns.adobe.com/photoshop/1.0/", "Photoshop"),
    ("http://ns.adobe.com/tiff/1.0/", "TIFF"),
    ("http://ns.adobe.com/exif/1.0/", "EXIF"),
    ("http://cipa.jp/exif/1.0/", "EXIF (CIPA)"),
    ("http://ns.adobe.com/exif/1.0/aux/", "EXIF Auxiliary"),
    ("http://ns.adobe.com/camera-raw-settings/1.0/", "Camera Raw"),
    ("http://ns.adobe.com/lightroom/1.0/", "Lightroom"),
    ("http://ns.adobe.com/pdf/1.3/", "Adobe PDF"),
    ("http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/", "IPTC Core"),
    ("http://iptc.org/std/Iptc4xmpExt/2008-02-29/", "IPTC Extension"),
    ("http://ns.useplus.org/ldf/xmp/1.0/", "PLUS"),
    ("http://www.metadataworkinggroup.com/schemas/regions/", "MWG Regions"),
    ("http://www.metadataworkinggroup.com/schemas/keywords/", "MWG Keywords"),
    ("http://ns.microsoft.com/photo/1.0/", "Microsoft Photo"),
    ("http://www.digikam.org/ns/1.0/", "digiKam"),
    ("http://ns.google.com/photos/1.0/panorama/", "Google Panorama"),
    ("http://ns.google.com/photos/1.0/camera/", "Google Camera"),
    ("http://ns.google.com/photos/1.0/container/", "Google Container"),
    ("http://ns.apple.com/faceinfo/1.0/", "Apple Face Info"),
    ("http://ns.adobe.com/hdr-gain-map/1.0/", "HDR Gain Map"),
    ("http://ns.adobe.com/xmp/extension/", "XMP Extension"),
    ("http://ns.adobe.com/xmp/note/", "XMP Note"),
    ("http://ns.adobe.com/xap/1.0/g/img/", "XMP Thumbnail"),
    ("http://rs.tdwg.org/dwc/index.htm", "Darwin Core"),
    ("http://creativecommons.org/ns#", "Creative Commons"),
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "RDF"),
    ("http://ns.adobe.com/xap/1.0/sType/ResourceRef#", "Resource Reference"),
    ("http://ns.adobe.com/xap/1.0/sType/ResourceEvent#", "Resource Event"),
    ("http://c2pa.org/", "C2PA"),
];

struct Prop {
    ns: String,
    prefix: String,
    path: String,
    value: String,
    lang: String,
    kind: &'static str,
}

fn prefix_of(node: Node, ns: Option<&str>) -> String {
    match ns {
        Some(uri) => node.lookup_prefix(uri).unwrap_or("").to_string(),
        None => String::new(),
    }
}

fn qname(node: Node) -> (String, String) {
    let t = node.tag_name();
    let p = prefix_of(node, t.namespace());
    let name = if p.is_empty() { t.name().to_string() } else { format!("{p}:{}", t.name()) };
    (name, t.namespace().unwrap_or("").to_string())
}

fn attr_prefixed(node: Node, a: roxmltree::Attribute) -> String {
    let p = prefix_of(node, a.namespace());
    if p.is_empty() { a.name().to_string() } else { format!("{p}:{}", a.name()) }
}

fn is_rdf(n: Node, name: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(RDF) && n.tag_name().name() == name
}

fn lang_of(n: Node) -> String {
    n.attributes().find(|a| a.namespace() == Some(XML_NS) && a.name() == "lang").map(|a| a.value().to_string()).unwrap_or_default()
}

struct Collect {
    props: Vec<Prop>,
}

impl Collect {
    fn leaf(&mut self, ns: &str, path: &str, value: String, lang: String, kind: &'static str) {
        let prefix = path.split([':', '/', '[']).next().unwrap_or("").to_string();
        self.props.push(Prop { ns: ns.to_string(), prefix, path: path.to_string(), value, lang, kind });
    }

    /// The fields of a structure: a Description's attributes and child elements.
    fn fields(&mut self, node: Node, base: &str, root_ns: &str, kind: &'static str) {
        for a in node.attributes() {
            if a.namespace() == Some(XML_NS) || a.namespace() == Some(RDF) {
                continue;
            }
            if a.namespace().is_none() && a.name() == "xmlns" {
                continue;
            }
            let name = attr_prefixed(node, a);
            let path = if base.is_empty() { name } else { format!("{base}/{name}") };
            let ns = if base.is_empty() { a.namespace().unwrap_or("").to_string() } else { root_ns.to_string() };
            self.leaf(&ns, &path, a.value().to_string(), String::new(), kind);
        }
        for c in node.children().filter(|c| c.is_element()) {
            self.property(c, base, root_ns, kind);
        }
    }

    fn property(&mut self, el: Node, base: &str, root_ns: &str, kind: &'static str) {
        let (name, ns) = qname(el);
        let path = if base.is_empty() { name } else { format!("{base}/{name}") };
        let root = if base.is_empty() { ns } else { root_ns.to_string() };
        let lang = lang_of(el);
        if let Some(r) = el.attributes().find(|a| a.namespace() == Some(RDF) && a.name() == "resource") {
            self.leaf(&root, &path, r.value().to_string(), lang.clone(), "Resource");
        }
        let elems: Vec<Node> = el.children().filter(|c| c.is_element()).collect();
        let parse_resource = el.attributes().any(|a| a.namespace() == Some(RDF) && a.name() == "parseType" && a.value() == "Resource");
        let has_plain_attrs = el.attributes().any(|a| a.namespace() != Some(RDF) && a.namespace() != Some(XML_NS) && !(a.namespace().is_none() && a.name() == "xmlns"));
        if let Some(container) = elems.iter().find(|c| is_rdf(**c, "Seq") || is_rdf(**c, "Bag") || is_rdf(**c, "Alt")) {
            let ckind: &'static str = match container.tag_name().name() {
                "Seq" => "Seq item",
                "Bag" => "Bag item",
                _ => "Alt item",
            };
            let mut n = 0;
            for li in container.children().filter(|c| is_rdf(*c, "li")) {
                n += 1;
                let item = format!("{path}[{n}]");
                self.item(li, &item, &root, ckind);
            }
            if n == 0 {
                self.leaf(&root, &path, String::new(), String::new(), match ckind {
                    "Seq item" => "Seq (empty)",
                    "Bag item" => "Bag (empty)",
                    _ => "Alt (empty)",
                });
            }
        } else if parse_resource || (!elems.is_empty() && elems.iter().all(|c| !is_rdf(*c, "Description")) && !elems.is_empty() && el.text().is_none_or(|t| t.trim().is_empty())) {
            self.fields(el, &path, &root, "Struct field");
        } else if let Some(desc) = elems.iter().find(|c| is_rdf(**c, "Description")) {
            self.fields(*desc, &path, &root, "Struct field");
        } else if has_plain_attrs && elems.is_empty() && el.text().is_none_or(|t| t.trim().is_empty()) {
            // A struct written as attributes of the property element.
            self.fields(el, &path, &root, "Struct field");
        } else if elems.is_empty() && el.attributes().all(|a| a.namespace() != Some(RDF) || a.name() != "resource") {
            let text: String = el.children().filter(|c| c.is_text()).map(|c| c.text().unwrap_or("")).collect();
            self.leaf(&root, &path, text.trim().to_string(), lang, kind);
        }
    }

    fn item(&mut self, li: Node, path: &str, root: &str, kind: &'static str) {
        let lang = lang_of(li);
        let elems: Vec<Node> = li.children().filter(|c| c.is_element()).collect();
        if let Some(r) = li.attributes().find(|a| a.namespace() == Some(RDF) && a.name() == "resource") {
            self.leaf(root, path, r.value().to_string(), lang, "Resource");
        } else if let Some(desc) = elems.iter().find(|c| is_rdf(**c, "Description")) {
            self.fields(*desc, path, root, "Struct field");
        } else if li.attributes().any(|a| a.namespace() == Some(RDF) && a.name() == "parseType" && a.value() == "Resource") || !elems.is_empty() {
            self.fields(li, path, root, "Struct field");
        } else {
            let text: String = li.children().filter(|c| c.is_text()).map(|c| c.text().unwrap_or("")).collect();
            self.leaf(root, path, text.trim().to_string(), lang, kind);
        }
    }
}

fn pretty(node: Node, depth: usize, lines: &mut Vec<String>) {
    if lines.len() > 4000 {
        return;
    }
    let pad = "  ".repeat(depth);
    for c in node.children() {
        if c.is_element() {
            let (name, _) = qname(c);
            let mut head = format!("{pad}<{name}");
            for ns in c.namespaces() {
                // Only declarations made on this element.
                let inherited = c.parent().is_some_and(|p| p.namespaces().any(|q| q.name() == ns.name() && q.uri() == ns.uri()));
                if !inherited {
                    match ns.name() {
                        Some(p) => head.push_str(&format!(" xmlns:{p}=\"{}\"", ns.uri())),
                        None => head.push_str(&format!(" xmlns=\"{}\"", ns.uri())),
                    }
                }
            }
            for a in c.attributes() {
                let n = attr_prefixed(c, a);
                head.push_str(&format!(" {n}=\"{}\"", clip(a.value(), 400).replace('"', "&quot;")));
            }
            let kids: Vec<Node> = c.children().filter(|k| k.is_element() || (k.is_text() && !k.text().unwrap_or("").trim().is_empty())).collect();
            if kids.is_empty() {
                lines.push(format!("{head}/>"));
            } else if kids.iter().all(|k| k.is_text()) {
                let text: String = kids.iter().map(|k| k.text().unwrap_or("").trim()).collect::<Vec<_>>().join(" ");
                lines.push(format!("{head}>{}</{name}>", clip(&text, 600)));
            } else {
                lines.push(format!("{head}>"));
                pretty(c, depth + 1, lines);
                lines.push(format!("{pad}</{name}>"));
            }
        }
    }
}

fn friendly(ns: &str, prefix: &str) -> String {
    match NAMESPACES.iter().find(|(u, _)| *u == ns) {
        Some((_, n)) => (*n).to_string(),
        None => {
            if prefix.is_empty() { ns.to_string() } else { prefix.to_string() }
        }
    }
}

/// "46,30.5N" or "46,30,12N": degrees, minutes (and seconds), a hemisphere letter.
fn xmp_coord(s: &str) -> Option<f64> {
    let s = s.trim();
    let hemi = s.chars().last()?;
    let (num, sign) = match hemi {
        'N' | 'E' => (&s[..s.len() - 1], 1.0),
        'S' | 'W' => (&s[..s.len() - 1], -1.0),
        _ => (s, 1.0),
    };
    let parts: Vec<f64> = num.split(',').map(|p| p.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
    let v = match parts.as_slice() {
        [d] => *d,
        [d, m] => d + m / 60.0,
        [d, m, sec] => d + m / 60.0 + sec / 3600.0,
        _ => return None,
    };
    Some(v * sign)
}

pub fn read(text: &str, label: &str, out: &mut Out) {
    let title = if label.is_empty() { tr("XMP").to_string() } else { format!("{} ({label})", tr("XMP")) };
    let text = text.trim_start_matches('\u{feff}').trim_matches('\0');
    let start = text.find("<?xpacket").or_else(|| text.find("<x:xmpmeta")).or_else(|| text.find("<rdf:RDF")).or_else(|| text.find('<')).unwrap_or(0);
    let body = &text[start..];
    let doc = match Document::parse(body) {
        Ok(d) => d,
        Err(e) => {
            // A packet with a stray byte at the end is common: try without trailing junk.
            let end = body.rfind("?>").map(|i| i + 2).or_else(|| body.rfind('>').map(|i| i + 1)).unwrap_or(body.len());
            match Document::parse(&body[..end]) {
                Ok(d) => d,
                Err(_) => {
                    let mut t = table("Packet (not valid XML)", &["Line", "Text"]);
                    for (i, l) in body.lines().take(400).enumerate() {
                        t.rows.push(vec![(i + 1).to_string(), clip(l, 400)]);
                    }
                    out.section(Section { title, rows: vec![(tr("Problem").to_string(), tf!("The XMP packet isn't valid XML: {e}"))], tables: vec![t] });
                    xmp_text_evidence(body, &mut out.evidence);
                    return;
                }
            }
        }
    };
    let mut c = Collect { props: Vec::new() };
    let mut descriptions = 0;
    for rdf in doc.descendants().filter(|n| is_rdf(*n, "RDF")) {
        for d in rdf.children().filter(|n| is_rdf(*n, "Description")) {
            descriptions += 1;
            c.fields(d, "", "", "Text");
        }
    }
    let mut rows = vec![
        (tr("Packet size").to_string(), tf!("{n} bytes", n = text.len())),
        (tr("Descriptions").to_string(), descriptions.to_string()),
        (tr("Properties").to_string(), c.props.len().to_string()),
    ];
    let mut order: Vec<String> = Vec::new();
    for p in &c.props {
        if !order.contains(&p.ns) {
            order.push(p.ns.clone());
        }
    }
    let mut tables: Vec<Table> = Vec::new();
    for ns in &order {
        let first = c.props.iter().find(|p| &p.ns == ns);
        let prefix = first.map(|p| p.prefix.clone()).unwrap_or_default();
        let name = friendly(ns, &prefix);
        let mut t = table("XMP", &["Property", "Value", "Language", "Kind"]);
        t.title = if ns.is_empty() { tr("XMP: no namespace").to_string() } else { format!("XMP: {name} ({prefix}) {ns}") };
        for p in c.props.iter().filter(|p| &p.ns == ns) {
            let mut value = p.value.clone();
            if (p.path.ends_with("xmpGImg:image") || value.len() > 2000)
                && let Some(b) = base64(&value).filter(|b| b.starts_with(&[0xFF, 0xD8]))
            {
                value = tf!("({n} bytes of JPEG thumbnail, shown as a small picture)", n = b.len());
                out.embed(tr("XMP thumbnail").to_string(), b);
            }
            t.rows.push(vec![p.path.clone(), clip(&value, 2000), p.lang.clone(), tr(p.kind).to_string()]);
        }
        tables.push(t);
    }
    if c.props.iter().any(|p| p.path.ends_with("HasExtendedXMP")) {
        rows.push((tr("Extended XMP").to_string(), tr("The packet refers to extended XMP (HasExtendedXMP); its parts are joined by the format reader where the file has them").to_string()));
    }
    if descriptions == 0 {
        rows.push((tr("Problem").to_string(), tr("No rdf:Description found in the packet").to_string()));
    }
    // The packet itself.
    let mut lines = Vec::new();
    pretty(doc.root(), 0, &mut lines);
    let mut raw = table("XMP packet (pretty-printed)", &["Line", "XML"]);
    for (i, l) in lines.iter().enumerate().take(4000) {
        raw.rows.push(vec![(i + 1).to_string(), l.clone()]);
    }
    if lines.len() > 4000 {
        rows.push((tr("Note").to_string(), tr("The packet has more than 4000 lines; the printout stops there").to_string()));
    }
    tables.push(raw);

    // Facts, location and evidence.
    let get = |suffix: &str| c.props.iter().find(|p| p.path == suffix && !p.value.is_empty()).map(|p| p.value.clone());
    if let Some(s) = get("dc:creator[1]") {
        super::Facts::fill(&mut out.facts.author, s);
    }
    if let Some(p) = c.props.iter().find(|p| p.path.starts_with("dc:rights[") && !p.value.is_empty()) {
        super::Facts::fill(&mut out.facts.copyright, p.value.clone());
    }
    if let Some(s) = get("xmp:CreatorTool").or_else(|| get("tiff:Software")) {
        super::Facts::fill(&mut out.facts.software, s);
    }
    if let Some(s) = get("tiff:Make") {
        super::Facts::fill(&mut out.facts.make, s);
    }
    if let Some(s) = get("tiff:Model") {
        super::Facts::fill(&mut out.facts.model, s);
    }
    if let Some(s) = get("exif:DateTimeOriginal").or_else(|| get("photoshop:DateCreated")) {
        super::Facts::fill(&mut out.facts.taken, s.replace('T', " "));
    }
    if out.tags.location.is_none()
        && let (Some(la), Some(lo)) = (get("exif:GPSLatitude").and_then(|s| xmp_coord(&s)), get("exif:GPSLongitude").and_then(|s| xmp_coord(&s)))
        && la.abs() <= 90.0
        && lo.abs() <= 180.0
    {
        let alt = get("exif:GPSAltitude").and_then(|s| {
            let v = match s.split_once('/') {
                Some((n, d)) => n.trim().parse::<f64>().ok()? / d.trim().parse::<f64>().ok().filter(|d| *d != 0.0)?,
                None => s.trim().parse::<f64>().ok()?,
            };
            Some(if get("exif:GPSAltitudeRef").as_deref() == Some("1") { -v } else { v })
        });
        out.tags.location = Some((la, lo, alt));
    }
    if out.tags.orientation.is_none()
        && let Some(v) = get("tiff:Orientation").and_then(|s| s.trim().parse::<u16>().ok()).filter(|v| (1..=8).contains(v))
    {
        out.tags.orientation = Some(v);
    }
    for p in &c.props {
        xmp_evidence(p, &mut out.evidence);
    }
    out.section(Section { title, rows, tables });
}

fn last_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path).split('[').next().unwrap_or(path)
}

fn xmp_evidence(p: &Prop, ev: &mut super::ai::Evidence) {
    let name = last_name(&p.path);
    let v = p.value.trim();
    if v.is_empty() {
        return;
    }
    let short = name.rsplit(':').next().unwrap_or(name);
    if short.eq_ignore_ascii_case("DigitalSourceType") {
        if let Some((kind, word)) = super::ai::source_type(v) {
            ev.add(kind, tf!("XMP: {name} is {word}"));
        }
        return;
    }
    if matches!(short, "AISystemUsed" | "AIPromptInformation" | "AISystemVersionUsed") {
        ev.add(AiKind::Generated, tf!("XMP: {name} records an AI system ({v})", v = clip(v, 80)));
        return;
    }
    let in_history = p.path.contains("History") || p.path.contains("stEvt:") || p.path.contains("DerivedFrom");
    if matches!(short, "CreatorTool" | "Software" | "Producer" | "softwareAgent" | "agent") {
        if let Some(g) = super::ai::generator_name(v) {
            ev.add(AiKind::Generated, tf!("XMP: {name} names {g} ({v})", v = clip(v, 80)));
        } else if let Some(f) = super::ai::editing_feature(v) {
            ev.add(AiKind::Edited, tf!("XMP: {name} names {f}"));
        }
        return;
    }
    if in_history && let Some(f) = super::ai::editing_feature(v) {
        ev.add(AiKind::Edited, tf!("XMP: history ({name}) names {f}"));
        return;
    }
    if matches!(short, "description" | "title" | "Headline" | "Caption" | "UserComment") {
        if super::ai::midjourney_job(v) {
            ev.add(AiKind::Generated, tf!("XMP: {name} has a Midjourney Job ID"));
        } else if let Some(g) = super::ai::generator_name(v).filter(|g| *g == "Midjourney" || v.len() < 60) {
            let _ = g;
        }
    }
}

/// For a packet that isn't valid XML: look for the well-known words.
fn xmp_text_evidence(body: &str, ev: &mut super::ai::Evidence) {
    for line in body.lines() {
        if let Some(i) = line.to_lowercase().find("digitalsourcetype") {
            let tail = &line[i..];
            for w in tail.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
                if let Some((kind, word)) = super::ai::source_type(w) {
                    ev.add(kind, tf!("XMP: DigitalSourceType is {word}"));
                }
            }
        }
    }
}
