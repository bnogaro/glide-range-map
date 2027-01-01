//! Puts a drawing over a page of a chart. The chart stays vector, so it prints as sharp as the original.

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::canvas::{Opacity, number};
use crate::fonts::Font;
use crate::messages::Error;
use crate::sites::file_name;

/// A chart page as a form that other pages can draw, already in the words of a PDF file.
///
/// Its objects are numbered from 1, so they can be the start of any file.
pub struct ChartForm {
    start: Vec<u8>,
    /// Where each object begins in the file.
    offsets: Vec<usize>,
    form: usize,
}

/// What tells whether a file changed.
#[derive(Clone, PartialEq)]
struct Stamp {
    path: PathBuf,
    modified: Option<SystemTime>,
    size: u64,
    page: usize,
}

/// Reading a chart takes longer than anything else here, and it rarely changes between two maps.
static LAST: Mutex<Option<(Stamp, Arc<ChartForm>)>> = Mutex::new(None);

impl ChartForm {
    /// Nothing, for a file without a chart.
    fn none() -> Self {
        Self { start: b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec(), offsets: Vec::new(), form: 0 }
    }

    /// The page of a chart file, remembered until another one is asked for.
    pub fn read(path: &Path, page: usize) -> Result<Arc<Self>, Error> {
        let status = std::fs::metadata(path).map_err(Error::on(path))?;
        let stamp = Stamp { path: path.to_owned(), modified: status.modified().ok(), size: status.len(), page };
        let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((known, form)) = &*last
            && *known == stamp
        {
            return Ok(Arc::clone(form));
        }
        let form = Arc::new(Self::load(path, page)?);
        *last = Some((stamp, Arc::clone(&form)));
        Ok(form)
    }

    fn load(path: &Path, page: usize) -> Result<Self, Error> {
        let mut document = open(path)?;
        let page = *document.get_pages().get(&(page as u32 + 1)).ok_or_else(|| not_a_pdf(path))?;
        let form = as_form(&document, page, Way::AsWritten).ok_or_else(|| not_a_pdf(path))?;
        let form = document.add_object(form);
        Ok(Self::write(&document, form))
    }

    /// Keep only what the form needs, under new numbers.
    fn write(document: &Document, form: ObjectId) -> Self {
        let mut forms = Self { form: 1, ..Self::none() };
        forms.append(document, form);
        forms
    }

    /// Add a form of another document. The number of its object.
    fn append(&mut self, document: &Document, form: ObjectId) -> usize {
        let Self { start, offsets, .. } = self;
        let first = offsets.len() + 1;
        let mut numbers: HashMap<ObjectId, usize> = HashMap::from([(form, first)]);
        let mut queue = VecDeque::from([form]);
        while let Some(id) = queue.pop_front() {
            offsets.push(start.len());
            let _ = writeln!(start, "{} 0 obj", offsets.len());
            let object = document.objects.get(&id).unwrap_or(&Object::Null);
            write_object(start, object, &mut |wanted| {
                let next = first + numbers.len();
                *numbers.entry(wanted).or_insert_with(|| {
                    queue.push_back(wanted);
                    next
                })
            });
            start.extend(b"\nendobj\n");
        }
        first
    }

    /// Add the page of a file that has only one, as [`Pages::extract`] makes them. The number of its object.
    fn append_page(&mut self, page: &[u8]) -> Option<usize> {
        let mut document = Document::load_mem(page).ok()?;
        let id = *document.get_pages().get(&1)?;
        let form = as_form(&document, id, Way::Upright)?;
        let form = document.add_object(form);
        Some(self.append(&document, form))
    }
}

fn not_a_pdf(path: &Path) -> Error {
    Error::new("{file}: not a PDF file", vec![("file", file_name(path).into())])
}

fn open(path: &Path) -> Result<Document, Error> {
    read(&std::fs::read(path).map_err(Error::on(path))?, path)
}

/// The document of these bytes. The path is only for the name of the file.
fn read(data: &[u8], path: &Path) -> Result<Document, Error> {
    let document = Document::load_mem(data).map_err(|_| not_a_pdf(path))?;
    if document.is_encrypted() || document.trailer.has(b"Encrypt") {
        let file = vec![("file", file_name(path).into())];
        return Err(Error::new("{file}: this PDF is protected by a password", file));
    }
    Ok(document)
}

/// The pages of a file, such as a chart that nobody has placed yet.
pub struct Pages {
    document: Document,
    ids: Vec<ObjectId>,
    /// Width and height in points of each page, as it is read.
    pub sizes: Vec<(f64, f64)>,
}

impl Pages {
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::read(&std::fs::read(path).map_err(Error::on(path))?, path)
    }

    /// The pages of these bytes. The path is only for the name of the file.
    pub fn read(data: &[u8], path: &Path) -> Result<Self, Error> {
        let document = read(data, path)?;
        let ids: Vec<ObjectId> = document.get_pages().into_values().collect();
        let sizes: Option<Vec<_>> = ids.iter().map(|page| Some(upright(&document, *page)?.0)).collect();
        match sizes {
            Some(sizes) if !sizes.is_empty() => Ok(Self { document, ids, sizes }),
            _ => Err(not_a_pdf(path)),
        }
    }

    /// One page on its own, upright and with its corner at 0, so that everyone measures it the same way.
    pub fn extract(&mut self, number: usize, title: &str) -> Option<Vec<u8>> {
        let form = as_form(&self.document, *self.ids.get(number)?, Way::Upright)?;
        let id = self.document.add_object(form);
        let form = ChartForm::write(&self.document, id);
        self.document.objects.remove(&id);
        Some(write_page(
            &form,
            &Sheet { title, size: self.sizes[number], under: "/Chart Do", drawing: b"", font: Font::Bold, back: None },
        ))
    }
}

/// How a page is turned into a form.
#[derive(Clone, Copy)]
enum Way {
    /// Only moved, because positions of known charts were measured so.
    AsWritten,
    /// As a reader shows it.
    Upright,
}

/// The size of a page as it is read, and the matrix that brings its box there.
fn upright(document: &Document, page: ObjectId) -> Option<((f64, f64), [f64; 6])> {
    let [x0, y0, x1, y1] = page_box(document, page)?;
    let unit = document.get_dictionary(page).ok()?.get(b"UserUnit").ok();
    let unit = unit.and_then(number_in).filter(|unit| *unit > 0.0).unwrap_or(1.0);
    let (width, height) = ((x1 - x0) * unit, (y1 - y0) * unit);
    if !(width > 0.0 && height > 0.0) {
        return None;
    }
    let turn = inherited(document, page, b"Rotate").and_then(number_in).unwrap_or(0.0);
    let (x, y) = (x0 * unit, y0 * unit);
    Some(match (turn / 90.0).round().rem_euclid(4.0) as u8 {
        1 => ((height, width), [0.0, -unit, unit, 0.0, -y, width + x]),
        2 => ((width, height), [-unit, 0.0, 0.0, -unit, width + x, height + y]),
        3 => ((height, width), [0.0, unit, -unit, 0.0, height + y, -x]),
        _ => ((width, height), [unit, 0.0, 0.0, unit, -x, -y]),
    })
}

fn number_in(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(number) => Some(*number as f64),
        Object::Real(number) => Some(*number),
        _ => None,
    }
}

/// A value of a page, which may be written on one of the nodes above it.
fn inherited<'a>(document: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    // Deeper than any real file, and an end for one that goes around in circles.
    const DEEPEST: usize = 50;
    let mut node = document.get_dictionary(page).ok()?;
    for _ in 0..DEEPEST {
        if let Ok(value) = node.get(key) {
            return document.dereference(value).ok().map(|(_, value)| value);
        }
        node = document.get_dictionary(node.get(b"Parent").ok()?.as_reference().ok()?).ok()?;
    }
    None
}

/// The box that is printed, in points: left, bottom, right and top.
fn page_box(document: &Document, page: ObjectId) -> Option<[f64; 4]> {
    let found = [&b"TrimBox"[..], b"CropBox", b"MediaBox"].iter().find_map(|key| inherited(document, page, key))?;
    let sides: Vec<f64> = found
        .as_array()
        .ok()?
        .iter()
        .map(|side| number_in(document.dereference(side).ok()?.1))
        .collect::<Option<_>>()?;
    let [x0, y0, x1, y1] = sides[..] else { return None };
    Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

fn as_form(document: &Document, page: ObjectId, way: Way) -> Option<Stream> {
    let sides = page_box(document, page)?;
    let dictionary = document.get_dictionary(page).ok()?;
    let parts = document.get_page_contents(page);
    let (mut form, content) = if let [only] = parts[..] {
        // The usual case: the instructions stay compressed as they are.
        let stream = document.get_object(only).ok()?.as_stream().ok()?;
        (stream.dict.clone(), stream.content.clone())
    } else {
        let mut content = Vec::new();
        for part in parts {
            let stream = document.get_object(part).ok()?.as_stream().ok()?;
            content.extend(stream.get_plain_content().ok()?);
            // Two parts never share a word.
            content.push(b'\n');
        }
        (Dictionary::new(), content)
    };
    form.set("Type", Object::Name(b"XObject".to_vec()));
    form.set("Subtype", Object::Name(b"Form".to_vec()));
    form.set("BBox", Object::Array(sides.into_iter().map(Object::Real).collect()));
    // The bottom left corner of the page is where the map expects it.
    let moves = match way {
        Way::AsWritten => [1.0, 0.0, 0.0, 1.0, -sides[0], -sides[1]],
        Way::Upright => upright(document, page)?.1,
    };
    form.set("Matrix", Object::Array(moves.into_iter().map(Object::Real).collect()));
    form.set("Resources", inherited(document, page, b"Resources")?.clone());
    if let Ok(group) = dictionary.get(b"Group") {
        form.set("Group", group.clone());
    }
    let mut stream = Stream::new(form, content);
    stream.allows_compression = false;
    Some(stream)
}

fn write_name(out: &mut Vec<u8>, name: &[u8]) {
    out.push(b'/');
    for &byte in name {
        if byte.is_ascii_graphic() && !b"()<>[]{}/%#".contains(&byte) {
            out.push(byte);
        } else {
            let _ = write!(out, "#{byte:02X}");
        }
    }
}

fn write_text(out: &mut Vec<u8>, text: &[u8]) {
    out.push(b'<');
    for byte in text {
        let _ = write!(out, "{byte:02X}");
    }
    out.push(b'>');
}

fn write_dictionary(out: &mut Vec<u8>, dictionary: &Dictionary, number_of: &mut impl FnMut(ObjectId) -> usize) {
    out.extend(b"<<");
    for (key, value) in dictionary {
        write_name(out, key);
        out.push(b' ');
        write_object(out, value, number_of);
    }
    out.extend(b">>");
}

fn write_object(out: &mut Vec<u8>, object: &Object, number_of: &mut impl FnMut(ObjectId) -> usize) {
    match object {
        Object::Null => out.extend(b"null"),
        Object::Boolean(value) => out.extend(if *value { &b"true"[..] } else { b"false" }),
        Object::Integer(value) => _ = write!(out, "{value}"),
        // Rust never writes an exponent here, which PDF would not understand.
        Object::Real(value) => _ = write!(out, "{value}"),
        Object::Name(name) => write_name(out, name),
        Object::String(text, _) => write_text(out, text),
        Object::Array(items) => {
            out.push(b'[');
            for item in items {
                write_object(out, item, number_of);
                out.push(b' ');
            }
            out.push(b']');
        }
        Object::Dictionary(dictionary) => write_dictionary(out, dictionary, number_of),
        Object::Stream(stream) => {
            let mut dictionary = stream.dict.clone();
            dictionary.set("Length", Object::Integer(stream.content.len() as i64));
            write_dictionary(out, &dictionary, number_of);
            out.extend(b"\nstream\n");
            out.extend(&stream.content);
            out.extend(b"\nendstream");
        }
        Object::Reference(id) => _ = write!(out, "{} 0 R", number_of(*id)),
    }
}

/// A page with a chart under a drawing.
pub struct Sheet<'a> {
    pub title: &'a str,
    pub size: (f64, f64),
    /// Instructions that draw `/Chart`, then those of the drawing.
    pub under: &'a str,
    pub drawing: &'a [u8],
    /// The font of the labels, besides those of the legend.
    pub font: Font,
    /// Instructions of a second page, for the back of the paper.
    pub back: Option<&'a [u8]>,
}

/// The objects of a font that goes inside the file: the font as the page names it, its measures, and its letters.
fn embedded_font(font: Font, first: usize) -> [Vec<u8>; 3] {
    let embedded = font.embedded();
    let name = font.name();
    let widths = font.widths().map(|width| width.to_string()).join(" ");
    let bounds = embedded.bounds.map(|side| side.to_string()).join(" ");
    let letters = packed(embedded.data);
    let mut file =
        format!("<</Filter /FlateDecode /Length {} /Length1 {}>>\nstream\n", letters.len(), embedded.data.len())
            .into_bytes();
    file.extend(letters);
    file.extend(b"\nendstream");
    [
        format!(
            "<</Type /Font /Subtype /TrueType /BaseFont /{name} /Encoding /WinAnsiEncoding /FirstChar 32 \
             /LastChar 255 /Widths [{widths}] /FontDescriptor {} 0 R>>",
            first + 1
        )
        .into_bytes(),
        // 32 is for a font with the usual letters.
        format!(
            "<</Type /FontDescriptor /FontName /{name} /Flags 32 /FontBBox [{bounds}] /ItalicAngle 0 /Ascent {} \
             /Descent {} /CapHeight {} /StemV 100 /FontFile2 {} 0 R>>",
            embedded.ascent,
            embedded.descent,
            embedded.capitals,
            first + 2
        )
        .into_bytes(),
        file,
    ]
}

fn packed(data: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    // Writing to memory does not fail.
    let _ = packed.write_all(data);
    packed.finish().unwrap_or_default()
}

/// The object of these instructions.
fn stream(instructions: &[u8]) -> Vec<u8> {
    let content = packed(instructions);
    let mut stream = format!("<</Filter /FlateDecode /Length {}>>\nstream\n", content.len()).into_bytes();
    stream.extend(content);
    stream.extend(b"\nendstream");
    stream
}

/// The whole file of a map: its page, and the back of that page if there is one.
pub fn write_page(chart: &ChartForm, sheet: &Sheet<'_>) -> Vec<u8> {
    let front = [sheet.under.as_bytes(), sheet.drawing].concat();
    let leaf = |stream| Leaf { size: sheet.size, cut: 0.0, streams: vec![stream] };
    let mut leaves = vec![leaf(0)];
    let mut streams = vec![front.as_slice()];
    if let Some(back) = sheet.back {
        leaves.push(leaf(1));
        streams.push(back);
    }
    // These have no page to add, so nothing can fail.
    let binding = Binding { title: sheet.title, fonts: &[sheet.font], added: &[], streams: &streams, leaves: &leaves };
    bind(chart, &binding).unwrap_or_default()
}

/// A file with one page and no chart.
pub fn write_drawing(title: &str, size: (f64, f64), drawing: &[u8]) -> Vec<u8> {
    let leaves = [Leaf { size, cut: 0.0, streams: vec![0] }];
    let binding = Binding { title, fonts: &[], added: &[], streams: &[drawing], leaves: &leaves };
    bind(&ChartForm::none(), &binding).unwrap_or_default()
}

/// Everything in a file with several pages.
pub struct Binding<'a> {
    pub title: &'a str,
    /// The fonts of the labels, besides those of the legend.
    pub fonts: &'a [Font],
    /// Files of one page each, as [`Pages::extract`] makes them, that the instructions draw as `/Page0`, `/Page1`...
    pub added: &'a [&'a [u8]],
    /// Instructions, which can also draw `/Chart`. Several pages can use the same ones.
    pub streams: &'a [&'a [u8]],
    pub leaves: &'a [Leaf],
}

/// A page, with the numbers of its instructions in their order.
pub struct Leaf {
    pub size: (f64, f64),
    /// What is cut off on each side after printing.
    pub cut: f64,
    pub streams: Vec<usize>,
}

/// The whole file, or None when an added page cannot be read.
pub fn bind(chart: &ChartForm, binding: &Binding<'_>) -> Option<Vec<u8>> {
    let mut forms = ChartForm { start: chart.start.clone(), offsets: chart.offsets.clone(), form: chart.form };
    let mut names = if chart.form == 0 { String::new() } else { format!("/Chart {} 0 R", chart.form) };
    for (n, page) in binding.added.iter().enumerate() {
        let form = forms.append_page(page)?;
        let _ = std::fmt::Write::write_fmt(&mut names, format_args!(" /Page{n} {form} 0 R"));
    }
    let ChartForm { start: mut file, mut offsets, .. } = forms;

    let first = offsets.len() + 1;
    let (catalogue, pages, resources, info) = (first, first + 1, first + 2, first + 3);
    let mut used = Font::LEGEND.to_vec();
    for font in binding.fonts {
        if !used.contains(font) {
            used.push(*font);
        }
    }
    // The numbers of their first objects are where the page finds them.
    let embedded: Vec<[Vec<u8>; 3]> =
        used.iter().enumerate().map(|(n, font)| embedded_font(*font, info + 1 + 3 * n)).collect();
    let stream_1 = info + 1 + 3 * embedded.len();
    let leaf_1 = stream_1 + binding.streams.len();
    let mut add = |body: &[u8]| {
        offsets.push(file.len());
        let _ = writeln!(file, "{} 0 obj", offsets.len());
        file.extend(body);
        file.extend(b"\nendobj\n");
    };

    let references = |numbers: &mut dyn Iterator<Item = usize>| {
        numbers.map(|number| format!("{number} 0 R")).collect::<Vec<_>>().join(" ")
    };
    add(format!("<</Type /Catalog /Pages {pages} 0 R>>").as_bytes());
    let count = binding.leaves.len();
    let kids = references(&mut (leaf_1..leaf_1 + count));
    add(format!("<</Type /Pages /Count {count} /Kids [{kids}]>>").as_bytes());
    let fonts: Vec<String> =
        used.iter().enumerate().map(|(n, font)| format!("/{} {} 0 R", font.name(), info + 1 + 3 * n)).collect();
    let fonts = fonts.join(" ");
    let opacities: String = Opacity::ALL
        .map(|opacity| format!("/{} <</CA {value} /ca {value}>>", opacity.name(), value = opacity.value()))
        .concat();
    add(format!("<</XObject <<{names}>> /Font <<{fonts}>> /ExtGState <<{opacities}>>>>").as_bytes());
    let mut title = b"<</Title ".to_vec();
    let letters: Vec<u8> =
        "\u{FEFF}".encode_utf16().chain(binding.title.encode_utf16()).flat_map(u16::to_be_bytes).collect();
    write_text(&mut title, &letters);
    title.extend(b" /Producer (glide-range-map)>>");
    add(&title);
    for object in embedded.iter().flatten() {
        add(object);
    }
    for instructions in binding.streams {
        add(&stream(instructions));
    }
    for leaf in binding.leaves {
        let (width, height) = (number(leaf.size.0), number(leaf.size.1));
        let contents = references(&mut leaf.streams.iter().map(|stream| stream_1 + stream));
        let trim = if leaf.cut > 0.0 {
            let ends = [leaf.cut, leaf.cut, leaf.size.0 - leaf.cut, leaf.size.1 - leaf.cut].map(number);
            format!("/BleedBox [0 0 {width} {height}] /TrimBox [{}] ", ends.join(" "))
        } else {
            String::new()
        };
        add(format!(
            "<</Type /Page /Parent {pages} 0 R /MediaBox [0 0 {width} {height}] {trim}/Contents [{contents}] \
             /Resources {resources} 0 R>>"
        )
        .as_bytes());
    }

    let table = file.len();
    let _ = write!(file, "xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for offset in &offsets {
        let _ = writeln!(file, "{offset:010} 00000 n ");
    }
    let _ = writeln!(
        file,
        "trailer\n<</Size {} /Root {catalogue} 0 R /Info {info} 0 R>>\nstartxref\n{table}\n%%EOF",
        offsets.len() + 1
    );
    Some(file)
}
