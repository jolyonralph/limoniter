use super::*;

const INKSCAPE: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape (http://www.inkscape.org/) -->
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:xlink="http://www.w3.org/1999/xlink" width="100.00000" height="50.5000" viewBox="0 0 100 50" version="1.1" inkscape:version="1.2">
  <sodipodi:namedview id="base" inkscape:zoom="2.5"/>
  <metadata><rdf:RDF><rdf:Description/></rdf:RDF></metadata>
  <defs id="defs1"/>
  <g inkscape:label="Layer 1" id="layer1"><g/></g>
  <g id="layer2" transform="translate(0.12345678,10)">
    <rect x="0" y="0" width="10.123456" height="20" fill="#ff0000" opacity="1" style="fill:#aabbcc;-inkscape-font-specification:Sans;stroke-width:0.26458333"/>
    <path d="M 10.0000,20.5000 L 30.123456,40 l -5,.5 z" fill="rgb(0, 128, 0)" stroke="none"/>
  </g>
</svg>
"##;

fn tidy_ok(text: &str, o: &Options) -> String {
    tidy(text, o).unwrap()
}

#[test]
fn editor_leftovers_comments_empty_groups_and_defaults_go() {
    let out = tidy_ok(INKSCAPE, &Options::default());
    for gone in ["inkscape", "sodipodi", "rdf", "metadata", "defs1", "Created with", "layer1", "<g/>", "opacity=\"1\"", "stroke=\"none\"", "version=\"1.1\""] {
        assert!(!out.contains(gone), "{gone} still there:\n{out}");
    }
    assert!(!out.contains("xmlns:xlink") && out.contains("xmlns=\"http://www.w3.org/2000/svg\""), "{out}");
    assert!(out.contains("width=\"100\"") && out.contains("height=\"50.5\""), "{out}");
    assert!(out.contains("transform=\"translate(.123,10)\"") && out.contains("width=\"10.123\""), "{out}");
    assert!(out.contains("d=\"M10 20.5L30.123 40l-5 .5z\""), "{out}");
    assert!(out.contains("fill=\"#0f0\"") || out.contains("fill=\"#008000\"") || out.contains("fill=\"green\""), "{out}");
    assert!(out.contains("style=\"fill:#abc;stroke-width:.265\""), "{out}");
    assert!(out.len() < INKSCAPE.len() / 2, "{} of {}", out.len(), INKSCAPE.len());
    assert!(out.starts_with("<?xml") && out.ends_with("</svg>\n"));
}

#[test]
fn tidying_twice_changes_nothing_more() {
    for layout in Layout::ALL {
        let o = Options { layout, ..Options::default() };
        let once = tidy_ok(INKSCAPE, &o);
        assert_eq!(tidy_ok(&once, &o), once, "{layout:?}");
    }
}

#[test]
fn what_it_does_not_know_stays() {
    let src = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:my=\"urn:mine\" my:thing=\"1\">\n<my:widget a='x \"y\"'>text &amp; more</my:widget>\n<script><![CDATA[ if (a < b) {} ]]></script>\n<text x=\"1\"> spaced  <tspan>out</tspan> </text></svg>";
    let out = tidy_ok(src, &Options { layout: Layout::Pretty, ..Options::default() });
    assert!(out.contains("xmlns:my=\"urn:mine\"") && out.contains("my:thing=\"1\"") && out.contains("<my:widget a='x \"y\"'>text &amp; more</my:widget>"), "{out}");
    assert!(out.contains("<![CDATA[ if (a < b) {} ]]>") && out.contains("<text x=\"1\"> spaced  <tspan>out</tspan> </text>"), "{out}");
}

#[test]
fn defaults_stay_where_a_parent_or_a_use_could_make_them_mean_something() {
    let inner = "<svg xmlns=\"http://www.w3.org/2000/svg\"><g fill=\"red\"><path d=\"M0 0\" fill=\"#000\"/></g><path d=\"M0 0\" fill=\"#000\" stroke-width=\"1\"/></svg>";
    let out = tidy_ok(inner, &Options { colours: false, ..Options::default() });
    assert!(out.contains("<path d=\"M0 0\" fill=\"#000\"/>"), "the one under red stays: {out}");
    assert!(out.contains("<path d=\"M0 0\"/>"), "the free one loses both: {out}");
    let with_use = "<svg xmlns=\"http://www.w3.org/2000/svg\"><defs><path id=\"p\" d=\"M0 0\" fill=\"#000\"/></defs><use href=\"#p\" fill=\"red\"/></svg>";
    assert!(tidy_ok(with_use, &Options { colours: false, ..Options::default() }).contains("fill=\"#000\""));
    // Opacity of 1 is the default wherever it is.
    assert!(!tidy_ok("<svg xmlns=\"http://www.w3.org/2000/svg\"><g opacity=\"0.5\"><rect opacity=\"1\"/></g></svg>", &Options::default()).contains("opacity=\"1\""));
}

#[test]
fn numbers_and_colours() {
    assert_eq!(round_number("0.500", 3), ".5");
    assert_eq!(round_number("-0.0004", 3), "0");
    assert_eq!(round_number("-0.25", 3), "-.25");
    assert_eq!(round_number("12.3456", 2), "12.35");
    assert_eq!(round_number("100", 2), "100");
    assert_eq!(round_all("1.23456em 0.5%", 2), "1.23em .5%");
    assert_eq!(shorten_colour("#FFFFFF"), "#fff");
    assert_eq!(shorten_colour("#ff0000"), "red");
    assert_eq!(shorten_colour("#112233"), "#123");
    assert_eq!(shorten_colour("black"), "#000");
    assert_eq!(shorten_colour("rgb(255,255,0)"), "#ff0");
    assert_eq!(shorten_colour("rgb(10%, 20%, 30%)"), "#1a334d");
    assert_eq!(shorten_colour("url(#grad)"), "url(#grad)");
    assert_eq!(shorten_colour("currentColor"), "currentColor");
    assert_eq!(shorten_colour("#abcd"), "#abcd");
}

#[test]
fn path_data_is_rewritten_compactly_and_arcs_keep_their_flags() {
    assert_eq!(tidy_path("M 10,10 L 20,-5 .5,.5", Some(3)).as_deref(), Some("M10 10L20-5 .5.5"));
    assert_eq!(tidy_path("M0 0a1 1 0 1 0 2 2a1 1 0 0 1-2.00 -2z", Some(2)).as_deref(), Some("M0 0a1 1 0 1 0 2 2a1 1 0 0 1-2-2z"));
    // Flags run into the numbers in compact input.
    assert_eq!(tidy_path("M0 0a1 1 0 0110 10", None).as_deref(), Some("M0 0a1 1 0 0 1 10 10"));
    assert_eq!(tidy_path("M1 2x", None), None);
    assert_eq!(tidy_path("M1", None), None);
}

#[test]
fn layouts() {
    let src = "<svg xmlns=\"http://www.w3.org/2000/svg\">\n  <g>\n    <rect/>\n    <circle  r=\"1\" />\n  </g>\n</svg>\n";
    let keep = tidy_ok(src, &Options { editor: false, comments: false, empty_groups: false, defaults: false, round: None, colours: false, ..Options::default() });
    assert_eq!(keep, "<svg xmlns=\"http://www.w3.org/2000/svg\">\n  <g>\n    <rect/>\n    <circle r=\"1\"/>\n  </g>\n</svg>\n");
    let min = tidy_ok(src, &Options { layout: Layout::Minify, ..Options::default() });
    assert_eq!(min, "<svg xmlns=\"http://www.w3.org/2000/svg\"><g><rect/><circle r=\"1\"/></g></svg>");
    let pretty = tidy_ok(&min, &Options { layout: Layout::Pretty, ..Options::default() });
    assert_eq!(pretty, "<svg xmlns=\"http://www.w3.org/2000/svg\">\n  <g>\n    <rect/>\n    <circle r=\"1\"/>\n  </g>\n</svg>\n");
}

#[test]
fn things_that_are_not_svg_say_so() {
    assert!(tidy("<html></html>", &Options::default()).is_err());
    assert!(tidy("<svg><g></svg>", &Options::default()).unwrap_err().contains("line 1"));
    assert!(tidy("<svg a=1/>", &Options::default()).is_err());
    assert!(tidy("<svg><!-- open", &Options::default()).is_err());
    assert!(looks_like_svg("<svg/>") && !looks_like_svg("hello"));
}

#[test]
fn the_declaration_can_go() {
    let out = tidy_ok("<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>", &Options { declaration: true, layout: Layout::Minify, ..Options::default() });
    assert_eq!(out, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
}
