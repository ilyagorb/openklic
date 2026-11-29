//! Element trees to records: every child element kept, in order, under its local name.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use crate::gml::{GEOMETRY_ELEMENTS, parse_bare_polygon, parse_geometry};
use crate::record::{Feature, Property, Report, Value};
use crate::rules;
use crate::xml::Node;

/// Where a property sits, for the report.
struct At<'r> {
    class: &'r str,
    id: Option<&'r str>,
}

fn count(map: &mut BTreeMap<String, u64>, key: String) {
    *map.entry(key).or_default() += 1;
}

fn note_attributes(n: &Node, report: &mut Report) {
    // xsi:nil and nilReason mean something only on a nil element; on any other they are not kept.
    if !n.nil {
        for (attr, present) in [("nil", n.nil_given), ("nilReason", n.nil_reason.is_some())] {
            if present {
                count(
                    &mut report.attributes_not_kept,
                    format!("{}@{attr}", n.name),
                );
            }
        }
    }
    for a in &n.other_attributes {
        count(&mut report.attributes_not_kept, format!("{}@{a}", n.name));
    }
    if n.mixed_text {
        count(&mut report.text_not_kept, n.name.to_string());
    }
}

/// The coordinate system attributes are read only by a geometry; on anything else they are not
/// kept, and say so.
fn note_unused_srs(n: &Node, report: &mut Report) {
    for (attr, present) in [
        ("srsName", n.srs.is_some()),
        ("srsDimension", n.dim.is_some()),
    ] {
        if present {
            count(
                &mut report.attributes_not_kept,
                format!("{}@{attr}", n.name),
            );
        }
    }
}

/// What a geometry held that its reader did not read: the elements it never visited (GML's
/// metadata, such as `gml:name`, among them), the attributes it had no use for, text beside its
/// elements. Its `gml:id`s identify the geometry the shape now is, and are taken as read. `own`
/// is false for a geometry that is itself the property, whose attributes were noted already.
fn note_unread_geometry(g: &Node, own: bool, report: &mut Report) {
    if own {
        for (attr, present) in [
            ("href", g.href.is_some()),
            ("nil", g.nil_given),
            ("nilReason", g.nil_reason.is_some()),
            ("uom", g.uom.is_some()),
        ] {
            if present {
                count(
                    &mut report.attributes_not_kept,
                    format!("{}@{attr}", g.name),
                );
            }
        }
        for a in &g.other_attributes {
            count(&mut report.attributes_not_kept, format!("{}@{a}", g.name));
        }
        if g.mixed_text {
            count(&mut report.text_not_kept, g.name.to_string());
        }
    }
    for (attr, given, read) in [
        ("srsName", g.srs.is_some(), g.srs_read.get()),
        ("srsDimension", g.dim.is_some(), g.dim_read.get()),
    ] {
        if given && !read {
            count(
                &mut report.attributes_not_kept,
                format!("{}@{attr}", g.name),
            );
        }
    }
    for c in &g.children {
        if c.read.get() {
            note_unread_geometry(c, true, report);
        } else {
            count(
                &mut report.elements_not_kept,
                format!("{}/{}", g.name, c.name),
            );
        }
    }
}

/// An element whose children are only polygon rings is a polygon written without its
/// `gml:Polygon` (IMKL 1.5's `lev:Locatie`).
fn is_bare_polygon(n: &Node) -> bool {
    n.children.iter().any(|c| c.name == "exterior")
        && n.children
            .iter()
            .all(|c| c.name == "exterior" || c.name == "interior")
}

/// `own`: whether the geometry is an element of its own inside the property (the usual
/// `ligging`/`gml:Point`), rather than the property itself; `property` is the property's name.
fn geometry_value(
    g: &Node,
    inherited_srs: Option<&str>,
    own: bool,
    property: &str,
    at: &At,
    report: &mut Report,
) -> Value {
    let parsed = if GEOMETRY_ELEMENTS.contains(&g.name) {
        parse_geometry(g, inherited_srs)
    } else {
        parse_bare_polygon(g)
    };
    match parsed {
        Ok((shape, warn)) => {
            if warn.unclosed {
                report.issue(
                    at.class,
                    at.id,
                    format!("a ring of gml:{} was not closed; it was closed", g.name),
                );
            }
            if warn.gaps > 0 {
                report.issue(
                    at.class,
                    at.id,
                    format!(
                        "gml:{}: {} curve segment(s) do not start where the one before ends; \
                         the parts were joined across the gap",
                        g.name, warn.gaps
                    ),
                );
            }
            note_unread_geometry(g, own, report);
            for rule in rules::broken(&shape.geometry, &warn) {
                *report
                    .geometry_rules
                    .entry(rule.key().to_string())
                    .or_default()
                    .entry(at.class.to_string())
                    .or_default() += 1;
            }
            if let Some(why) = rules::doubt(&warn, shape.geometry.positions_count()) {
                report.doubtful(at.class, at.id, format!("`{property}`: {why}"));
            }
            Value::Geometry(shape)
        }
        Err(e) => {
            report.issue(at.class, at.id, e.clone());
            Value::Unreadable(e)
        }
    }
}

/// The ids and the references to them, gathered while the records are built: walking the
/// records again afterwards cost a sixth of the parse, nearly all of it in cache misses. Both
/// borrow from the GML text.
#[derive(Debug, Default)]
pub(crate) struct Refs<'a> {
    /// Every `gml:id` of a feature or of an element in one.
    ids: Vec<Cow<'a, str>>,
    /// Every reference that names a `gml:id`: the id, the property's name, and the index of the
    /// feature that holds it.
    hrefs: Vec<(Cow<'a, str>, &'a str, usize)>,
    /// The index the feature being built will have.
    pub feature: usize,
}

/// Whether an element holds child elements or text other than whitespace. A nil element and a
/// reference should hold neither, and what they do hold is not read.
fn has_content(n: &Node) -> bool {
    !n.children.is_empty() || n.mixed_text || !n.text.trim_matches(WHITESPACE).is_empty()
}

const WHITESPACE: [char; 4] = [' ', '\t', '\n', '\r'];

/// What a feature element itself holds that a record has no place for: text of its own (a
/// feature is its child elements) and any attribute but its `gml:id`, so that the report
/// accounts for them.
pub(crate) fn note_feature(n: &Node, report: &mut Report) {
    // `nil` and `nilReason` on an element that is not nil are counted by `note_attributes`.
    for (attr, present) in [
        ("href", n.href.is_some()),
        ("nil", n.nil),
        ("nilReason", n.nil && n.nil_reason.is_some()),
        ("uom", n.uom.is_some()),
        ("srsName", n.srs.is_some()),
        ("srsDimension", n.dim.is_some()),
    ] {
        if present {
            count(
                &mut report.attributes_not_kept,
                format!("{}@{attr}", n.name),
            );
        }
    }
    if n.children.is_empty() && !n.text.trim_matches(WHITESPACE).is_empty() {
        count(&mut report.text_not_kept, n.name.to_string());
    }
}

/// The node is taken mutably only to move a leaf's text into the record rather than copy it.
fn property<'a>(n: &mut Node<'a>, at: &At, report: &mut Report, refs: &mut Refs<'a>) -> Property {
    note_attributes(n, report);
    if let Some(id) = &n.id {
        refs.ids.push(id.clone());
    }
    let value = if n.nil {
        note_unused_srs(n, report);
        // A nil element says "no value"; one that holds a value all the same contradicts
        // itself. The nil is kept, and the feature is listed so that a person can look.
        if has_content(n) {
            report.issue(
                at.class,
                at.id,
                format!(
                    "`{}` is nil (xsi:nil) and has content; the content was not read",
                    n.name
                ),
            );
        }
        if n.href.is_some() {
            report.issue(
                at.class,
                at.id,
                format!(
                    "`{}` is nil (xsi:nil) and has an xlink:href; the reference was not read",
                    n.name
                ),
            );
        }
        Value::Nil(n.nil_reason.as_deref().map(str::to_string))
    } else if let Some(h) = n.href.as_deref() {
        if has_content(n) {
            report.issue(
                at.class,
                at.id,
                format!(
                    "`{}` has an xlink:href and content; only the reference was read",
                    n.name
                ),
            );
        }
        note_unused_srs(n, report);
        if is_internal(h)
            && let Some(href) = &n.href
        {
            refs.hrefs.push((href.clone(), n.name, refs.feature));
        }
        Value::Href(h.to_string())
    } else if GEOMETRY_ELEMENTS.contains(&n.name) {
        // A geometry element where a property was expected (a geometry inside a group).
        geometry_value(n, None, false, n.name, at, report)
    } else if n.children.len() == 1 && GEOMETRY_ELEMENTS.contains(&n.children[0].name) {
        // The usual case: a property such as `ligging` wrapping one geometry.
        geometry_value(&n.children[0], n.srs.as_deref(), true, n.name, at, report)
    } else if is_bare_polygon(n) {
        geometry_value(n, None, false, n.name, at, report)
    } else if n.children.is_empty() {
        note_unused_srs(n, report);
        Value::Text(std::mem::take(&mut n.text))
    } else {
        note_unused_srs(n, report);
        Value::Elements(
            n.children
                .iter_mut()
                .map(|c| property(c, at, report, refs))
                .collect(),
        )
    };
    Property {
        name: n.name.to_string(),
        id: n.id.as_deref().map(str::to_string),
        uom: n.uom.as_deref().map(str::to_string),
        value,
    }
}

/// One feature element as a record.
pub(crate) fn feature<'a>(n: &mut Node<'a>, report: &mut Report, refs: &mut Refs<'a>) -> Feature {
    note_attributes(n, report);
    let class = n.name;
    let id = n.id.take();
    if let Some(i) = &id {
        refs.ids.push(i.clone());
    }
    let at = At {
        class,
        id: id.as_deref(),
    };
    let properties = n
        .children
        .iter_mut()
        .map(|c| property(c, &at, report, refs))
        .collect();
    *report.class_counts.entry(class.to_string()).or_default() += 1;
    Feature {
        class: class.to_string(),
        id: id.map(std::borrow::Cow::into_owned),
        properties,
    }
}

/// A reference to another feature of the levering, as opposed to a codelist value: a `gml:id`
/// is an XML name, which holds no `:` and no `/`, where a URL or URN always has one. An empty
/// reference refers to nothing, and is one too.
fn is_internal(href: &str) -> bool {
    // A codelist URL has its `:` within the first few bytes, so this stops early for those.
    // Attribute values are normalised, so the only whitespace left is a space.
    !href.bytes().any(|b| matches!(b, b':' | b'/' | b'#' | b' '))
}

/// Checks that the levering's references to its own features resolve: every `xlink:href` that
/// names a `gml:id` must name one the levering holds, and no `gml:id` may be held twice (a
/// reference to it would be ambiguous). The reader does not join anything; this only says
/// where a join would find nothing, so that a reader learns it from the report and not from a
/// missing line on the map.
pub(crate) fn check_references(
    features: &[Feature],
    collection_id: Option<&str>,
    refs: &Refs<'_>,
    report: &mut Report,
) {
    /// Where in a feature a reference sits, for the report: found only for those reported.
    fn path_to(props: &[Property], name: &str, href: &str) -> Option<String> {
        for p in props {
            match &p.value {
                Value::Href(h) if p.name == name && h == href => return Some(p.name.clone()),
                Value::Elements(e) => {
                    if let Some(rest) = path_to(e, name, href) {
                        return Some(format!("{}/{rest}", p.name));
                    }
                }
                _ => {}
            }
        }
        None
    }
    let mut known: HashMap<&str, u64> = HashMap::with_capacity(refs.ids.len() + 1);
    if let Some(c) = collection_id {
        known.insert(c, 1);
    }
    for id in &refs.ids {
        *known.entry(id.as_ref()).or_default() += 1;
    }
    for (id, n) in &known {
        if *n > 1 {
            report.duplicate_ids.insert((*id).to_string(), *n);
        }
    }
    for (href, name, at) in &refs.hrefs {
        if known.contains_key(href.as_ref()) {
            continue;
        }
        if let Some(f) = features.get(*at) {
            let path = path_to(&f.properties, name, href).unwrap_or_else(|| (*name).to_string());
            report.unresolved(&f.class, f.id.as_deref(), &path, href);
        }
    }
}

/// The IMKL version a `schemaLocation` names: the version directory of an IMKL schema
/// (`…/imkl2015/1.2.1/imkl2015-wion.xsd` is 1.2.1, `…/imkl/2.0.0/imkl-wibon.xsd` is 2.0.0), or the
/// number in the schema's file name (`imkl-wibon3.0.xsd` is 3.0).
pub(crate) fn version_of(schema_location: &str) -> Option<String> {
    let is_version = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_digit())
            && s.chars().all(|c| c.is_ascii_digit() || c == '.')
    };
    for url in schema_location.split_ascii_whitespace() {
        let lower = url.to_ascii_lowercase();
        if !lower.ends_with(".xsd") || !lower.contains("imkl") {
            continue;
        }
        let mut parts = url.rsplit('/');
        let file = parts.next().unwrap_or("");
        if let Some(dir) = parts.next()
            && is_version(dir)
        {
            return Some(dir.to_string());
        }
        let stem = file.trim_end_matches(".xsd");
        let tail: String = stem
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let tail = tail.trim_matches('.');
        if is_version(tail) {
            return Some(tail.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::{Item, for_each_feature};

    fn one(xml: &str) -> (Feature, Report) {
        let doc = format!("<r><gml:featureMember>{xml}</gml:featureMember></r>");
        let mut report = Report::default();
        let mut out = None;
        for_each_feature(&doc, |item| {
            if let Item::Feature(mut n) = item {
                out = Some(feature(&mut n, &mut report, &mut Refs::default()));
            }
        })
        .unwrap();
        (out.unwrap(), report)
    }

    #[test]
    fn every_child_is_kept_as_written() {
        let (f, report) = one(r##"<imkl:Waterleiding gml:id="nl.imkl-KL1.w1">
              <net:inspireId><base:Identifier><base:localId>w1</base:localId><base:namespace>nl.imkl-KL1</base:namespace></base:Identifier></net:inspireId>
              <net:inNetwork xlink:href="nl.imkl-KL1.net"/>
              <net:link xlink:href="#nl.imkl-KL1.ul1"/>
              <net:link xlink:href="nl.imkl-KL1.ul2"/>
              <us-net-common:currentStatus xlink:href="http://inspire.ec.europa.eu/codelist/ConditionOfFacilityValue/functional"/>
              <us-net-common:validTo xsi:nil="true" nilReason="unknown"/>
              <us-net-common:pipeDiameter uom="urn:ogc:def:uom:OGC::mm">110</us-net-common:pipeDiameter>
              <imkl:label codeSpace="x"></imkl:label>
            </imkl:Waterleiding>"##);
        assert_eq!(f.class, "Waterleiding");
        assert_eq!(f.id.as_deref(), Some("nl.imkl-KL1.w1"));
        let names: Vec<&str> = f.properties.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "inspireId",
                "inNetwork",
                "link",
                "link",
                "currentStatus",
                "validTo",
                "pipeDiameter",
                "label"
            ]
        );
        assert_eq!(
            f.path(&["inspireId", "Identifier", "localId"])
                .and_then(Property::text),
            Some("w1")
        );
        let links: Vec<&str> = f.all("link").filter_map(Property::href).collect();
        assert_eq!(links, ["nl.imkl-KL1.ul1", "nl.imkl-KL1.ul2"]);
        assert_eq!(
            f.get("validTo").unwrap().value,
            Value::Nil(Some("unknown".into()))
        );
        let d = f.get("pipeDiameter").unwrap();
        assert_eq!(
            (d.text(), d.uom.as_deref()),
            (Some("110"), Some("urn:ogc:def:uom:OGC::mm"))
        );
        assert_eq!(f.get("label").unwrap().value, Value::Text(String::new()));
        assert_eq!(report.attributes_not_kept.get("label@codeSpace"), Some(&1));
        assert_eq!(report.class_counts.get("Waterleiding"), Some(&1));
    }

    #[test]
    fn a_bad_geometry_keeps_the_feature_and_is_an_issue() {
        let (f, report) = one(
            r#"<imkl:Kast gml:id="k"><net:geometry><gml:Point srsName="EPSG:4326"><gml:pos>1 2</gml:pos></gml:Point></net:geometry><imkl:label>A</imkl:label></imkl:Kast>"#,
        );
        assert!(matches!(
            f.get("geometry").unwrap().value,
            Value::Unreadable(_)
        ));
        assert_eq!(f.get("label").and_then(Property::text), Some("A"));
        assert_eq!(report.issues_total, 1);
        assert_eq!(report.issues[0].id.as_deref(), Some("k"));
    }

    #[test]
    fn kadasters_rules_are_counted_and_doubtful_positions_listed() {
        // N1's case: heights without srsDimension. Kept as read, listed as doubtful, and not an
        // issue (it was read, and is drawn).
        let (f, report) = one(
            r#"<us-net-common:UtilityLink gml:id="u"><net:centrelineGeometry><gml:LineString srsName="urn:ogc:def:crs:EPSG::28992"><gml:posList>155000 463000 -1.5 155010 463010 -1.6</gml:posList></gml:LineString></net:centrelineGeometry></us-net-common:UtilityLink>"#,
        );
        assert!(matches!(
            f.get("centrelineGeometry").unwrap().value,
            Value::Geometry(_)
        ));
        assert_eq!(report.issues_total, 0);
        assert_eq!(report.doubtful_positions_total, 1);
        let d = &report.doubtful_positions[0];
        assert_eq!(
            (d.class.as_str(), d.id.as_deref()),
            ("UtilityLink", Some("u"))
        );
        assert!(
            d.message.starts_with("`centrelineGeometry`: three numbers"),
            "{}",
            d.message
        );
        for rule in ["heightsAsPositions", "outsideRd", "srsDimensionMissing"] {
            assert_eq!(report.geometry_rules[rule]["UtilityLink"], 1, "{rule}");
        }
        // A clockwise EV area breaks a rule and is no doubt: where it lies is not in question.
        let (_, report) = one(
            r#"<imkl:AanduidingEisVoorzorgsmaatregel gml:id="e"><imkl:geometrie><gml:Polygon srsName="EPSG:28992" srsDimension="2"><gml:exterior><gml:LinearRing><gml:posList>155000 463000 155000 463010 155010 463010 155000 463000</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon></imkl:geometrie></imkl:AanduidingEisVoorzorgsmaatregel>"#,
        );
        assert_eq!(report.doubtful_positions_total, 0);
        assert_eq!(
            report.geometry_rules.keys().collect::<Vec<_>>(),
            ["exteriorClockwise"]
        );
    }

    #[test]
    fn content_hidden_by_a_nil_or_a_reference_is_an_issue() {
        let (f, report) = one(
            r#"<imkl:A gml:id="a"><imkl:depth xsi:nil="true" nilReason="unknown">1.20</imkl:depth><imkl:ref xsi:nil="true" xlink:href="b"/><imkl:group xsi:nil="true"><imkl:inner>x</imkl:inner></imkl:group><imkl:thema xlink:href="http://x/Thema/water">40 bar</imkl:thema><imkl:empty xsi:nil="true">
            </imkl:empty></imkl:A>"#,
        );
        // The records are as before: the nil and the reference win.
        assert_eq!(
            f.get("depth").unwrap().value,
            Value::Nil(Some("unknown".into()))
        );
        assert_eq!(
            f.get("thema").and_then(Property::href),
            Some("http://x/Thema/water")
        );
        // But each is listed, with the feature it is in; whitespace alone is not content.
        let messages: Vec<&str> = report.issues.iter().map(|i| i.message.as_str()).collect();
        assert_eq!(report.issues_total, 4, "{messages:?}");
        assert!(messages[0].contains("`depth` is nil") && messages[0].contains("content"));
        assert!(messages[1].contains("`ref` is nil") && messages[1].contains("xlink:href"));
        assert!(messages[2].contains("`group` is nil"));
        assert!(messages[3].contains("`thema` has an xlink:href and content"));
        assert!(report.issues.iter().all(|i| i.id.as_deref() == Some("a")));
    }

    #[test]
    fn what_a_feature_element_itself_holds_is_reported() {
        let doc = r#"<r><gml:featureMember><imkl:A gml:id="a" xlink:href="elsewhere" uom="m" srsName="EPSG:28992">loose text</imkl:A></gml:featureMember><gml:featureMember><imkl:B gml:id="b" xsi:nil="true" nilReason="unknown"/></gml:featureMember></r>"#;
        let lev = crate::read_gml(doc).unwrap();
        let r = &lev.report;
        assert_eq!(lev.features.len(), 2);
        assert_eq!(r.text_not_kept.get("A"), Some(&1), "{:?}", r.text_not_kept);
        for key in ["A@href", "A@uom", "A@srsName", "B@nil", "B@nilReason"] {
            assert_eq!(
                r.attributes_not_kept.get(key),
                Some(&1),
                "{key}: {:?}",
                r.attributes_not_kept
            );
        }
    }

    #[test]
    fn nil_attributes_on_a_value_are_reported() {
        let (f, report) = one(
            r#"<imkl:A gml:id="a"><imkl:verticalPosition xsi:nil="false" nilReason="true">underground</imkl:verticalPosition></imkl:A>"#,
        );
        assert_eq!(
            f.get("verticalPosition").and_then(Property::text),
            Some("underground")
        );
        assert_eq!(
            report.attributes_not_kept.get("verticalPosition@nil"),
            Some(&1)
        );
        assert_eq!(
            report.attributes_not_kept.get("verticalPosition@nilReason"),
            Some(&1)
        );
    }

    #[test]
    fn a_bare_polygon_is_read_and_stray_srs_is_reported() {
        let (f, report) = one(
            r#"<lev:L><lev:Locatie srsName="epsg:28992" srsDimension="2" axisLabels="x y"><gml:exterior><gml:LinearRing><gml:posList>0 0 1 0 1 1 0 0</gml:posList></gml:LinearRing></gml:exterior></lev:Locatie><lev:Naam srsName="EPSG:28992">x</lev:Naam><lev:G><gml:Point><gml:name>p</gml:name><gml:pos>1 2</gml:pos></gml:Point></lev:G></lev:L>"#,
        );
        let s = f.get("Locatie").and_then(Property::shape).unwrap();
        assert_eq!(s.epsg, Some(28992));
        assert_eq!(s.geometry.type_name(), "Polygon");
        assert_eq!(
            report.attributes_not_kept.get("Locatie@axisLabels"),
            Some(&1)
        );
        assert_eq!(report.attributes_not_kept.get("Naam@srsName"), Some(&1));
        assert_eq!(report.elements_not_kept.get("Point/name"), Some(&1));
        assert_eq!(report.issues_total, 0);
    }

    #[test]
    fn versions_from_schema_locations() {
        assert_eq!(
            version_of("http://www.geostandaarden.nl/imkl/wibon http://register.geostandaarden.nl/gmlapplicatieschema/imkl/2.0.0/imkl-wibon.xsd").as_deref(),
            Some("2.0.0")
        );
        assert_eq!(
            version_of("http://www.geostandaarden.nl/imkl/2015/wion/1.2 http://register.geostandaarden.nl/gmlapplicatieschema/imkl2015/1.2.1/imkl2015-wion.xsd").as_deref(),
            Some("1.2.1")
        );
        assert_eq!(
            version_of("http://www.geostandaarden.nl/imkl/wibon http://example.org/schemas/imkl-wibon3.0.xsd").as_deref(),
            Some("3.0")
        );
        assert_eq!(
            version_of(
                "http://www.opengis.net/gml/3.2 http://schemas.opengis.net/gml/3.2.1/gml.xsd"
            ),
            None
        );
    }
}
