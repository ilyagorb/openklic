//! A streaming reader that hands out one feature at a time as a small element tree.
//!
//! The delivery is up to 31 MB, so the whole document is never held as a tree: the reader walks
//! events and builds a [`Node`] tree only for the current `featureMember`, which the caller turns
//! into a record and drops. Every name, id and reference in a node borrows from the input
//! text, so building a tree allocates only its child vectors and the text of leaves.
//!
//! quick-xml hands out event data that borrows from the event, not from the input, so slices are
//! re-based onto the input by pointer offset (`rebase`). That is safe code: the offset is checked
//! against the input's bounds, and a slice that does not lie inside it is refused.
//!
//! A document that is not well-formed XML 1.0 is refused, not read as well as can be: end tags
//! that do not match, attributes that cannot be parsed or that repeat, entities XML does not
//! predefine, characters XML forbids, anything but comments, processing instructions and a DOCTYPE
//! outside the root element. Reading such a file would mean guessing what it meant
//! (`tests/robustness.rs` checks that it does not).
//! Values are what XML says they are: attribute values normalised (entities replaced, tabs and
//! line ends made spaces), line ends in text made `\n`.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeMap;

use quick_xml::XmlVersion;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::reader::Reader;

/// How deep elements may nest, from a feature down, before the document is refused. IMKL goes
/// about 12 deep with its deepest geometry. Each level is two levels of the JSON, and Rust's
/// serde_json reads at most 128, so 128 here made JSON its readers refuse (the robustness test
/// found it); 32 keeps the JSON under 70.
const MAX_DEPTH: usize = 32;

/// One element with the few attributes the importer reads.
#[derive(Debug, Default)]
pub(crate) struct Node<'a> {
    /// Local name, without prefix.
    pub name: &'a str,
    /// `gml:id`.
    pub id: Option<Cow<'a, str>>,
    /// `xlink:href`, with a leading `#` removed.
    pub href: Option<Cow<'a, str>>,
    /// `xsi:nil="true"`.
    pub nil: bool,
    /// `nilReason`, kept with a nil.
    pub nil_reason: Option<Cow<'a, str>>,
    /// An `xsi:nil` attribute was given, whatever its value (`xsi:nil="false"` is legal and
    /// says nothing; the report counts it when the element is not nil).
    pub nil_given: bool,
    pub uom: Option<Cow<'a, str>>,
    pub srs: Option<Cow<'a, str>>,
    pub dim: Option<Cow<'a, str>>,
    /// Local names of the attributes not read into a field above (namespace declarations aside),
    /// so that the report can say what was not kept.
    pub other_attributes: Vec<&'a str>,
    /// Text of a leaf, exactly as XML gives it (entities decoded, line ends `\n`). Empty for
    /// elements with children.
    pub text: String,
    /// Text other than whitespace beside child elements (mixed content, which IMKL does not
    /// use). It is not kept; the report counts the element.
    pub mixed_text: bool,
    /// Whitespace that came before anything else in the element, not yet copied: it is the
    /// indentation before a first child nearly always, and becomes `text` only if the element
    /// turns out to be a leaf. Copying it for every element cost a tenth of the parse.
    pending: &'a str,
    pub children: Vec<Node<'a>>,
    /// Set by the geometry reader on every element it reads, and on the coordinate system
    /// attributes it reads, so that what a geometry held and was not read can be reported.
    pub read: Cell<bool>,
    pub srs_read: Cell<bool>,
    pub dim_read: Cell<bool>,
}

impl<'a> Node<'a> {
    /// The first child with this local name.
    pub fn child(&self, name: &str) -> Option<&Node<'a>> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Every child with this local name, in order.
    pub fn children_named<'s>(&'s self, name: &'s str) -> impl Iterator<Item = &'s Node<'a>> + 's {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The text of the first child with this name, if it is a non-empty, non-nil leaf.
    #[cfg(test)]
    pub fn text_of(&self, name: &str) -> Option<&str> {
        let c = self.child(name)?;
        if c.nil || c.text.is_empty() {
            None
        } else {
            Some(c.text.as_str())
        }
    }

    /// The first element child that is not text: the geometry inside a `ligging`-style wrapper.
    pub fn first_child(&self) -> Option<&Node<'a>> {
        self.children.first()
    }
}

/// What the root element said about the document, and what around the features was not read.
#[derive(Debug, Default)]
pub(crate) struct RootInfo {
    /// `xsi:schemaLocation`, from which the IMKL version is read.
    pub schema_location: Option<String>,
    /// The collection's own `gml:id`.
    pub id: Option<String>,
    /// Attributes of the root and of the feature members other than these two (namespace
    /// declarations aside), as `element@attribute`: a feature member by reference
    /// (`featureMember@href`) is one.
    pub attributes_not_kept: BTreeMap<String, u64>,
    /// The root or a feature member with text beside its elements, by local name.
    pub text_not_kept: BTreeMap<String, u64>,
}

/// What [`for_each_feature`] hands out: a feature, the root's `boundedBy`, or another child of
/// the root the reader does not know.
pub(crate) enum Item<'a> {
    Feature(Node<'a>),
    BoundedBy(Node<'a>),
    /// A child of the root that is neither: its local name.
    Other(&'a str),
}

fn rebase<'a>(input: &'a str, s: &str) -> &'a str {
    let base = input.as_ptr() as usize;
    let p = s.as_ptr() as usize;
    if p >= base && p - base + s.len() <= input.len() {
        let off = p - base;
        // `get`: a slice that does not start and end on character boundaries cannot come from
        // quick-xml, but if it did it would be refused rather than panic.
        input.get(off..off + s.len()).unwrap_or("")
    } else {
        // Not borrowed from the input (an owned event): cannot be re-based. Never happens for a
        // string reader; an empty name is harmless (the element is ignored by every mapping).
        ""
    }
}

/// A character XML 1.0 allows (its production `Char`).
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// XML's whitespace: space, tab, line feed, carriage return.
fn is_whitespace(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

const WHITESPACE: [char; 4] = [' ', '\t', '\n', '\r'];

/// XML 1.0's `NameStartChar`.
fn is_name_start(c: char) -> bool {
    matches!(c, ':' | 'A'..='Z' | '_' | 'a'..='z' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}'
        | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}'
        | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}'
        | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}'
        | '\u{10000}'..='\u{EFFFF}')
}

/// XML 1.0's `NameChar`.
fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}

/// For each byte: 2 if it may start an ASCII `NCName` (an XML name without a colon), 1 if it may
/// only continue one, 0 otherwise (and for every byte of a non-ASCII character, which takes the
/// slow path).
const NCNAME_BYTES: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut b = 0;
    while b < 128 {
        let c = b as u8;
        t[b] = if c.is_ascii_alphabetic() || c == b'_' {
            2
        } else if c.is_ascii_digit() || c == b'-' || c == b'.' {
            1
        } else {
            0
        };
        b += 1;
    }
    t
};

/// An XML name without a colon.
fn is_ncname(s: &str) -> bool {
    // Nearly every name is ASCII letters, digits and `_-.`: decided by table, byte by byte,
    // without a branch per byte.
    let b = s.as_bytes();
    let all = b.iter().fold(1u8, |ok, c| {
        ok & u8::from(NCNAME_BYTES[usize::from(*c)] != 0)
    });
    if all == 1 {
        return b
            .first()
            .is_some_and(|c| NCNAME_BYTES[usize::from(*c)] == 2);
    }
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c != ':' && is_name_start(c))
        && chars.all(|c| c != ':' && is_name_char(c))
}

/// An element or attribute name must be a qualified name, as namespaced XML (GML is) requires:
/// a local part, with a prefix and one colon before it or not, each an XML name. quick-xml takes
/// whatever stands between `<` and the first space or `>`; the robustness test found `<</gm</gm`
/// read as an element, and `gml:-0id` and `srsDimensio:` as attributes.
fn check_name(kind: &str, name: &str) -> Result<(), String> {
    let valid = match name.split_once(':') {
        Some((prefix, local)) => is_ncname(prefix) && is_ncname(local),
        None => is_ncname(name),
    };
    if valid {
        Ok(())
    } else {
        Err(format!("`{name}` is not a valid XML {kind} name"))
    }
}

/// XML wants whitespace between a tag's name and an attribute, and between attributes;
/// quick-xml reads `a="1"b="2"` as two attributes (the robustness test found it). The key
/// borrows from the input, so the byte before it is at hand.
fn check_space_before(input: &str, key: &str, element: &str) -> Result<(), String> {
    let base = input.as_ptr() as usize;
    let at = key.as_ptr() as usize;
    if at > base && at <= base + input.len() {
        let before = input.as_bytes()[at - base - 1];
        if !matches!(before, b' ' | b'\t' | b'\n' | b'\r') {
            return Err(format!(
                "no space before the attribute `{key}` of `{element}`"
            ));
        }
    }
    Ok(())
}

/// A processing instruction's target must be a name, and not `xml` (which is reserved).
fn check_pi(target: &str) -> Result<(), String> {
    if is_ncname(target) && !target.eq_ignore_ascii_case("xml") {
        Ok(())
    } else {
        Err(format!(
            "`<?{target}` is not a valid processing instruction"
        ))
    }
}

/// One pseudo-attribute of the XML declaration, `name="value"` after whitespace, taken off the
/// front of `rest`.
fn pseudo_attribute<'s>(rest: &mut &'s str, name: &str) -> Option<&'s str> {
    let after_space = rest.trim_start_matches(WHITESPACE);
    if after_space.len() == rest.len() {
        return None;
    }
    let after_eq = after_space
        .strip_prefix(name)?
        .trim_start_matches(WHITESPACE)
        .strip_prefix('=')?
        .trim_start_matches(WHITESPACE);
    let quote = after_eq
        .chars()
        .next()
        .filter(|c| *c == '"' || *c == '\'')?;
    let body = &after_eq[1..];
    let end = body.find(quote)?;
    *rest = &body[end + 1..];
    Some(&body[..end])
}

/// The XML declaration as XML 1.0 writes it: `version`, then optionally `encoding` and
/// `standalone`, in that order, and nothing else. The reader reads UTF-8 only, so a declared
/// encoding other than UTF-8 is refused when the text holds anything beyond ASCII, where the
/// two would read differently.
fn check_declaration(content: &str, input: &str) -> Result<(), String> {
    let malformed = || format!("a malformed XML declaration `<?{content}?>`");
    let mut rest = content.strip_prefix("xml").ok_or_else(malformed)?;
    let version = pseudo_attribute(&mut rest, "version").ok_or_else(malformed)?;
    let digits = version.strip_prefix("1.").ok_or_else(malformed)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(malformed());
    }
    let encoding = pseudo_attribute(&mut rest, "encoding");
    if let Some(enc) = encoding {
        let mut b = enc.bytes();
        let valid = b.next().is_some_and(|c| c.is_ascii_alphabetic())
            && b.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'));
        if !valid {
            return Err(malformed());
        }
    }
    if let Some(s) = pseudo_attribute(&mut rest, "standalone")
        && s != "yes"
        && s != "no"
    {
        return Err(malformed());
    }
    if !rest.trim_start_matches(WHITESPACE).is_empty() {
        return Err(malformed());
    }
    if let Some(enc) = encoding
        && !enc.eq_ignore_ascii_case("utf-8")
        && !enc.eq_ignore_ascii_case("utf8")
        && !input.is_ascii()
    {
        return Err(format!(
            "the document declares the encoding `{enc}` and holds characters beyond ASCII; \
             only UTF-8 is read"
        ));
    }
    Ok(())
}

/// The first character XML 1.0 forbids anywhere in a document: the C0 controls other than tab,
/// line feed and carriage return, and U+FFFE and U+FFFF. (A Rust string cannot hold the
/// surrogates XML also forbids.) Checked once over the whole input, in chunks the compiler can
/// test many bytes at a time, since nearly every chunk is clean.
fn check_characters(input: &str) -> Result<(), String> {
    let bytes = input.as_bytes();
    const CHUNK: usize = 256;
    for (k, chunk) in bytes.chunks(CHUNK).enumerate() {
        // Byte arithmetic, no branch per byte, so that the compiler tests 16 bytes at a time.
        let mut suspect = 0u8;
        for &b in chunk {
            let control = u8::from(b < 0x20)
                & u8::from(b != b'\t')
                & u8::from(b != b'\n')
                & u8::from(b != b'\r');
            suspect |= control | u8::from(b == 0xEF);
        }
        if suspect == 0 {
            continue;
        }
        for (j, &b) in chunk.iter().enumerate() {
            let at = k * CHUNK + j;
            let bad = if b < 0x20 {
                (b != b'\t' && b != b'\n' && b != b'\r').then_some(u32::from(b))
            } else if b == 0xEF && bytes.get(at + 1) == Some(&0xBF) {
                match bytes.get(at + 2) {
                    Some(0xBE) => Some(0xFFFE),
                    Some(0xBF) => Some(0xFFFF),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(c) = bad {
                return Err(format!(
                    "a character XML does not allow (U+{c:04X}) at byte {at}"
                ));
            }
        }
    }
    Ok(())
}

/// A quick-xml reader that checks what this module promises: end tags match their start tags
/// (and none closes nothing), comments hold no `--`, every `&` starts a reference.
fn new_reader(input: &str) -> Reader<&[u8]> {
    let mut reader = Reader::from_str(input);
    let config = reader.config_mut();
    config.check_end_names = true;
    config.check_comments = true;
    config.allow_unmatched_ends = false;
    config.allow_dangling_amp = false;
    reader
}

fn next_event<'a>(reader: &mut Reader<&'a [u8]>) -> Result<Event<'a>, String> {
    reader
        .read_event()
        .map_err(|e| format!("{e} at byte {}", reader.buffer_position()))
}

/// An attribute's value as XML defines it: entities and character references replaced, tabs and
/// line ends made spaces. Borrowed from the input when it needs neither, which is nearly always.
fn attribute_value<'a>(
    input: &'a str,
    element: &str,
    a: &Attribute<'_>,
) -> Result<Cow<'a, str>, String> {
    let raw: &str = &a.value;
    let b = raw.as_bytes();
    let special = memchr::memchr3(b'&', b'<', b'\t', b).is_some()
        || memchr::memchr2(b'\n', b'\r', b).is_some();
    if !special {
        return Ok(Cow::Borrowed(rebase(input, raw)));
    }
    let key: &str = a.key.as_ref();
    if raw.contains('<') {
        return Err(format!(
            "the attribute `{key}` of `{element}` holds a `<`, which XML does not allow there"
        ));
    }
    let value = a
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(|e| format!("the attribute `{key}` of `{element}`: {e}"))?
        .into_owned();
    if let Some(c) = value.chars().find(|c| !is_xml_char(*c)) {
        return Err(format!(
            "the attribute `{key}` of `{element}` refers to a character XML does not allow (U+{:04X})",
            u32::from(c)
        ));
    }
    Ok(Cow::Owned(value))
}

/// The attribute names of one element so far, to refuse one given twice. quick-xml's own check
/// allocates for every element with an attribute, which cost a sixteenth of the parse; nearly
/// every element has at most three, compared here without allocating. Past eight a set takes
/// over, so that an element with a hundred thousand attributes is not quadratic.
#[derive(Default)]
struct SeenAttributes<'k> {
    few: [&'k str; 8],
    count: usize,
    many: Option<std::collections::HashSet<&'k str>>,
}

impl<'k> SeenAttributes<'k> {
    fn add(&mut self, key: &'k str, element: &str) -> Result<(), String> {
        let twice = || format!("the attribute `{key}` is given twice on `{element}`");
        if let Some(set) = &mut self.many {
            return if set.insert(key) {
                Ok(())
            } else {
                Err(twice())
            };
        }
        if self.few[..self.count].contains(&key) {
            return Err(twice());
        }
        if self.count < self.few.len() {
            self.few[self.count] = key;
            self.count += 1;
        } else {
            let mut set: std::collections::HashSet<&str> = self.few.iter().copied().collect();
            set.insert(key);
            self.many = Some(set);
        }
        Ok(())
    }
}

fn node_from_start<'a>(input: &'a str, e: &BytesStart<'_>) -> Result<Node<'a>, String> {
    check_name("element", e.name().into_inner())?;
    let mut node = Node {
        name: rebase(input, e.local_name().into_inner()),
        ..Node::default()
    };
    // Checked attributes: one that is malformed or given twice makes the document not
    // well-formed, and is an error rather than a value dropped or overwritten.
    let mut seen = SeenAttributes::default();
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(|er| format!("a malformed attribute on `{}`: {er}", node.name))?;
        check_name("attribute", a.key.into_inner())?;
        check_space_before(input, a.key.into_inner(), node.name)?;
        seen.add(a.key.into_inner(), node.name)?;
        let value = attribute_value(input, node.name, &a)?;
        if a.key.as_namespace_binding().is_some() {
            continue;
        }
        let key = a.key.local_name().into_inner();
        match key {
            "id" => node.id = Some(value),
            "href" => {
                node.href = Some(match value {
                    Cow::Borrowed(s) => Cow::Borrowed(s.strip_prefix('#').unwrap_or(s)),
                    Cow::Owned(s) => Cow::Owned(
                        s.strip_prefix('#')
                            .map_or_else(|| s.clone(), str::to_string),
                    ),
                });
            }
            "nil" => {
                node.nil_given = true;
                // xs:boolean, whose whitespace is collapsed.
                node.nil = matches!(value.trim(), "true" | "1");
            }
            "nilReason" => node.nil_reason = Some(value),
            "uom" => node.uom = Some(value),
            "srsName" => node.srs = Some(value),
            "srsDimension" => node.dim = Some(value),
            _ => node.other_attributes.push(rebase(input, key)),
        }
    }
    Ok(node)
}

/// Text as XML gives it: a line end written `\r\n` or `\r` is `\n` (XML 1.0, 2.11). `]]>` may
/// not appear in text.
fn push_text(text: &mut String, piece: &str) -> Result<(), String> {
    // One pass for the two rare bytes that need a closer look.
    if !piece.bytes().any(|b| b == b']' || b == b'\r') {
        text.push_str(piece);
        return Ok(());
    }
    if piece.contains("]]>") {
        return Err("`]]>` in text, which XML does not allow".into());
    }
    // A leaf's text is otherwise kept exactly: deliveries do pad labels (` 3.5`), and what that
    // means is the reader's call.
    if piece.contains('\r') {
        text.push_str(&piece.replace("\r\n", "\n").replace('\r', "\n"));
    } else {
        text.push_str(piece);
    }
    Ok(())
}

/// Text between child elements: it is not kept, and only whether it is more than whitespace
/// matters. Nearly always it is indentation, decided in one pass without copying it.
fn blank_between(piece: &str) -> Result<bool, String> {
    if is_whitespace(piece) {
        return Ok(true);
    }
    if piece.contains("]]>") {
        return Err("`]]>` in text, which XML does not allow".into());
    }
    Ok(false)
}

/// An element gets its first child: the text it held so far was not a leaf's after all. It is
/// not kept; if it was more than whitespace, the element is reported as having mixed content.
fn settle_text(n: &mut Node<'_>) {
    n.pending = "";
    if n.children.is_empty() && !n.text.is_empty() {
        n.mixed_text |= !is_whitespace(&n.text);
        n.text = String::new();
    }
}

/// Text inside an element that has no child element yet. Whitespace that comes first is only
/// noted (`pending`); anything else, or anything after it, is gathered into `text`.
fn leaf_text<'a>(n: &mut Node<'a>, input: &'a str, piece: &str) -> Result<(), String> {
    if n.text.is_empty() && n.pending.is_empty() && !piece.contains('\r') && is_whitespace(piece) {
        let borrowed = rebase(input, piece);
        if borrowed.len() == piece.len() {
            n.pending = borrowed;
            return Ok(());
        }
    }
    unpend(n);
    push_text(&mut n.text, piece)
}

/// Copies the pending whitespace into the text, before more text is added to it.
fn unpend(n: &mut Node<'_>) {
    if !n.pending.is_empty() {
        n.text.push_str(n.pending);
        n.pending = "";
    }
}

fn push_cdata(text: &mut String, piece: &str) {
    if piece.contains('\r') {
        text.push_str(&piece.replace("\r\n", "\n").replace('\r', "\n"));
    } else {
        text.push_str(piece);
    }
}

/// The text a reference stands for: a character XML allows, or one of XML's five predefined
/// entities. Any other entity would be defined in a DTD, which the reader does not read: an error,
/// rather than text that stands for something else.
fn push_reference(text: &mut String, r: &BytesRef<'_>) -> Result<(), String> {
    let name: &str = r;
    match r.resolve_char_ref() {
        Ok(Some(c)) if is_xml_char(c) => text.push(c),
        Ok(Some(c)) => {
            return Err(format!(
                "`&{name};` refers to a character XML does not allow (U+{:04X})",
                u32::from(c)
            ));
        }
        Err(e) => return Err(format!("`&{name};` is not a valid character reference: {e}")),
        Ok(None) => text.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            other => {
                return Err(format!(
                    "the entity `&{other};` is not one XML predefines (a DTD's entities are not read)"
                ));
            }
        }),
    }
    Ok(())
}

/// Reads the rest of the element that `first` opened, and returns it as a tree.
fn build_node<'a>(
    reader: &mut Reader<&'a [u8]>,
    input: &'a str,
    first: &BytesStart<'_>,
    empty: bool,
) -> Result<Node<'a>, String> {
    let root = node_from_start(input, first)?;
    if empty {
        return Ok(root);
    }
    let mut stack: Vec<Node<'a>> = vec![root];
    loop {
        let event = next_event(reader)?;
        let depth = stack.len();
        // The stack is never empty here: the loop returns when it pops the last element.
        let Some(top) = stack.last_mut() else {
            return Err("unbalanced end tag".into());
        };
        // Text is gathered while an element has no child elements, since it may be a leaf;
        // after its first child, text is only looked at (see `settle_text`).
        match event {
            Event::Start(e) => {
                if depth >= MAX_DEPTH {
                    return Err(format!("elements nest deeper than {MAX_DEPTH}"));
                }
                settle_text(top);
                stack.push(node_from_start(input, &e)?);
            }
            Event::Empty(e) => {
                let child = node_from_start(input, &e)?;
                settle_text(top);
                top.children.push(child);
            }
            Event::End(_) => {
                let Some(mut done) = stack.pop() else {
                    return Err("unbalanced end tag".into());
                };
                // A leaf whose text is only whitespace keeps it, as written.
                unpend(&mut done);
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => return Ok(done),
                }
            }
            Event::Text(t) if top.children.is_empty() => leaf_text(top, input, &t)?,
            Event::Text(t) => top.mixed_text |= !blank_between(&t)?,
            Event::CData(t) if top.children.is_empty() => {
                unpend(top);
                push_cdata(&mut top.text, &t);
            }
            Event::CData(t) => top.mixed_text |= !is_whitespace(&t),
            Event::GeneralRef(r) if top.children.is_empty() => {
                unpend(top);
                push_reference(&mut top.text, &r)?;
            }
            Event::GeneralRef(r) => {
                let mut s = String::new();
                push_reference(&mut s, &r)?;
                top.mixed_text |= !is_whitespace(&s);
            }
            Event::Decl(_) => return Err("an XML declaration inside an element".into()),
            Event::DocType(_) => return Err("a DOCTYPE inside an element".into()),
            Event::Eof => return Err("unexpected end of document inside an element".into()),
            Event::PI(p) => check_pi(p.target())?,
            Event::Comment(_) => {}
        }
    }
}

/// The root element's attributes into `info`.
fn read_root_attributes<'a>(
    input: &'a str,
    e: &BytesStart<'_>,
    info: &mut RootInfo,
) -> Result<&'a str, String> {
    check_name("element", e.name().into_inner())?;
    let name = rebase(input, e.local_name().into_inner());
    let mut seen = SeenAttributes::default();
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(|er| format!("a malformed attribute on `{name}`: {er}"))?;
        check_name("attribute", a.key.into_inner())?;
        check_space_before(input, a.key.into_inner(), name)?;
        seen.add(a.key.into_inner(), name)?;
        let value = attribute_value(input, name, &a)?;
        if a.key.as_namespace_binding().is_some() {
            continue;
        }
        match a.key.local_name().into_inner() {
            "schemaLocation" => info.schema_location = Some(value.into_owned()),
            "id" => info.id = Some(value.into_owned()),
            other => {
                *info
                    .attributes_not_kept
                    .entry(format!("{name}@{other}"))
                    .or_default() += 1;
            }
        }
    }
    Ok(name)
}

/// What sits outside the root element: whitespace, comments, processing instructions, a DOCTYPE
/// before the root, an XML declaration first of all. Anything else is an error.
fn outside_root(
    event: &Event<'_>,
    input: &str,
    first: bool,
    root_seen: bool,
) -> Result<(), String> {
    match event {
        Event::Text(t) if !is_whitespace(t) => Err("text outside the root element".into()),
        Event::CData(_) | Event::GeneralRef(_) => Err("text outside the root element".into()),
        Event::Decl(_) if !first => Err("an XML declaration that is not at the start".into()),
        Event::Decl(d) => check_declaration(d, input),
        Event::DocType(_) if root_seen => Err("a DOCTYPE after the root element".into()),
        Event::End(_) => Err("an end tag outside the root element".into()),
        Event::PI(p) => check_pi(p.target()),
        _ => Ok(()),
    }
}

/// Walks the document and calls `f` with each feature (the child of each `featureMember`, or of
/// `featureMembers`), without ever holding more than one feature as a tree.
pub(crate) fn for_each_feature<'a>(
    input: &'a str,
    mut f: impl FnMut(Item<'a>),
) -> Result<RootInfo, String> {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    check_characters(input)?;
    let mut reader = new_reader(input);
    let mut info = RootInfo::default();
    // 0 outside the root, 1 inside it, 2 inside a featureMember(s).
    let mut depth = 0usize;
    let mut root_name = "";
    let mut member_name = "";
    let mut root_seen = false;
    let mut first = true;
    let mut scratch = String::new();
    loop {
        let event = next_event(&mut reader)?;
        let was_first = std::mem::replace(&mut first, false);
        if depth == 0 {
            match &event {
                Event::Start(e) | Event::Empty(e) => {
                    if root_seen {
                        return Err("a second root element".into());
                    }
                    root_seen = true;
                    root_name = read_root_attributes(input, e, &mut info)?;
                    if matches!(event, Event::Start(_)) {
                        depth = 1;
                    }
                }
                Event::Eof => break,
                other => outside_root(other, input, was_first, root_seen)?,
            }
            continue;
        }
        match event {
            Event::Start(e) if depth == 1 => {
                let name = rebase(input, e.local_name().into_inner());
                if name == "featureMember" || name == "featureMembers" {
                    note_member_attributes(&node_from_start(input, &e)?, &mut info);
                    member_name = name;
                    depth = 2;
                } else if name == "boundedBy" {
                    f(Item::BoundedBy(build_node(&mut reader, input, &e, false)?));
                } else {
                    // Read in full, so that it is checked like the rest, then counted.
                    drop(build_node(&mut reader, input, &e, false)?);
                    f(Item::Other(name));
                }
            }
            Event::Empty(e) if depth == 1 => {
                let node = node_from_start(input, &e)?;
                match node.name {
                    "featureMember" | "featureMembers" => note_member_attributes(&node, &mut info),
                    "boundedBy" => f(Item::BoundedBy(node)),
                    other => f(Item::Other(other)),
                }
            }
            Event::Start(e) => f(Item::Feature(build_node(&mut reader, input, &e, false)?)),
            Event::Empty(e) => f(Item::Feature(build_node(&mut reader, input, &e, true)?)),
            Event::End(_) => depth -= 1,
            Event::Text(t) => {
                // The indentation between members is whitespace; anything else is not kept.
                scratch.clear();
                push_text(&mut scratch, &t)?;
                if !is_whitespace(&scratch) {
                    let at = if depth == 1 { root_name } else { member_name };
                    *info.text_not_kept.entry(at.to_string()).or_default() += 1;
                }
            }
            Event::CData(_) => {
                let at = if depth == 1 { root_name } else { member_name };
                *info.text_not_kept.entry(at.to_string()).or_default() += 1;
            }
            Event::GeneralRef(r) => {
                // Checked like any reference, then not kept like any text here.
                scratch.clear();
                push_reference(&mut scratch, &r)?;
                let at = if depth == 1 { root_name } else { member_name };
                *info.text_not_kept.entry(at.to_string()).or_default() += 1;
            }
            Event::Decl(_) => return Err("an XML declaration inside an element".into()),
            Event::DocType(_) => return Err("a DOCTYPE inside an element".into()),
            Event::Eof => break,
            Event::PI(p) => check_pi(p.target())?,
            Event::Comment(_) => {}
        }
    }
    if !root_seen {
        return Err("the document has no root element".into());
    }
    if depth != 0 {
        return Err("document ended before the root element closed".into());
    }
    Ok(info)
}

fn note_member_attributes(member: &Node<'_>, info: &mut RootInfo) {
    let present = [
        ("id", member.id.is_some()),
        ("href", member.href.is_some()),
        ("nil", member.nil_given),
        ("nilReason", member.nil_reason.is_some()),
        ("uom", member.uom.is_some()),
        ("srsName", member.srs.is_some()),
        ("srsDimension", member.dim.is_some()),
    ];
    for (attr, _) in present.iter().filter(|(_, p)| *p) {
        *info
            .attributes_not_kept
            .entry(format!("{}@{attr}", member.name))
            .or_default() += 1;
    }
    for a in &member.other_attributes {
        *info
            .attributes_not_kept
            .entry(format!("{}@{a}", member.name))
            .or_default() += 1;
    }
}

/// Reads a whole small document (the leveringsinformatie) as one tree: its root element.
pub(crate) fn whole_document(input: &str) -> Result<Node<'_>, String> {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    check_characters(input)?;
    let mut reader = new_reader(input);
    let mut root = None;
    let mut first = true;
    loop {
        let event = next_event(&mut reader)?;
        let was_first = std::mem::replace(&mut first, false);
        match event {
            Event::Start(_) | Event::Empty(_) if root.is_some() => {
                return Err("a second root element".into());
            }
            Event::Start(e) => root = Some(build_node(&mut reader, input, &e, false)?),
            Event::Empty(e) => root = Some(build_node(&mut reader, input, &e, true)?),
            Event::Eof => return root.ok_or_else(|| "the document has no root element".into()),
            other => outside_root(&other, input, was_first, root.is_some())?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_one_tree_per_feature() {
        let xml = r#"<?xml version="1.0"?>
<gml:FeatureCollection xmlns:gml="g" xsi:schemaLocation="a http://x/imkl/2.0.0/imkl-wibon.xsd">
  <gml:boundedBy><gml:Envelope><gml:lowerCorner>1 2</gml:lowerCorner></gml:Envelope></gml:boundedBy>
  <gml:featureMember>
    <imkl:Belang gml:id="nl.imkl-a">
      <imkl:omschrijving>Fish &amp; Chips &#65;</imkl:omschrijving>
      <imkl:thema xlink:href="http://d/Thema/water"/>
      <imkl:leeg xsi:nil="true"></imkl:leeg>
    </imkl:Belang>
  </gml:featureMember>
  <gml:featureMember><imkl:Beheerder gml:id="b"/></gml:featureMember>
</gml:FeatureCollection>"#;
        let mut seen = Vec::new();
        let info = for_each_feature(xml, |item| {
            let Item::Feature(n) = item else { return };
            seen.push((
                n.name.to_string(),
                n.id.as_deref().map(str::to_string),
                n.text_of("omschrijving").map(str::to_string),
                n.child("thema")
                    .and_then(|t| t.href.as_deref())
                    .map(str::to_string),
                n.child("leeg").map(|c| c.nil),
            ));
        })
        .unwrap();
        assert!(info.schema_location.unwrap().contains("imkl/2.0.0"));
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, "Belang");
        assert_eq!(seen[0].1.as_deref(), Some("nl.imkl-a"));
        assert_eq!(seen[0].2.as_deref(), Some("Fish & Chips A"));
        assert_eq!(seen[0].3.as_deref(), Some("http://d/Thema/water"));
        assert_eq!(seen[0].4, Some(true));
        assert_eq!(seen[1].0, "Beheerder");
    }

    #[test]
    fn a_truncated_document_is_an_error() {
        let xml = "<a><b><c>";
        assert!(for_each_feature(xml, |_| {}).is_err());
    }

    #[test]
    fn values_are_what_xml_says() {
        let xml = "<r><gml:featureMember><F a=\"x&amp;y\tz\" xlink:href=\"#&#65;b\">\
                   <t>one\r\ntwo\rthree</t><c><![CDATA[a\r\nb]]></c></F></gml:featureMember></r>";
        let mut out = None;
        for_each_feature(xml, |item| {
            if let Item::Feature(n) = item {
                out = Some((
                    n.href.as_deref().map(str::to_string),
                    n.children[0].text.clone(),
                    n.children[1].text.clone(),
                ));
            }
        })
        .unwrap();
        let (href, t, c) = out.unwrap();
        assert_eq!(href.as_deref(), Some("Ab"));
        assert_eq!(t, "one\ntwo\nthree");
        assert_eq!(c, "a\nb");
    }

    #[test]
    fn what_surrounds_the_features_is_reported() {
        let xml = "<r x=\"1\" gml:id=\"c\"><gml:featureMember xlink:href=\"other.xml#f\"/>\
                   stray<gml:featureMember>also<F/></gml:featureMember></r>";
        let mut features = 0;
        let info = for_each_feature(xml, |item| {
            if let Item::Feature(_) = item {
                features += 1;
            }
        })
        .unwrap();
        assert_eq!(features, 1);
        assert_eq!(info.id.as_deref(), Some("c"));
        assert_eq!(info.attributes_not_kept.get("r@x"), Some(&1));
        assert_eq!(info.attributes_not_kept.get("featureMember@href"), Some(&1));
        assert_eq!(info.text_not_kept.get("r"), Some(&1));
        assert_eq!(info.text_not_kept.get("featureMember"), Some(&1));
    }

    #[test]
    fn characters_xml_forbids_are_found() {
        assert!(check_characters("abc\t\n\r é \u{FFFD}").is_ok());
        let long = format!("{}\u{1}", "x".repeat(200));
        assert!(check_characters(&long).unwrap_err().contains("byte 200"));
        assert!(check_characters("a\u{FFFF}").is_err());
        assert!(check_characters("a\u{FFFE}").is_err());
    }
}
