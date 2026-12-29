//! Puts a drawing over a page of a chart. The chart stays vector, so it prints as sharp as the original.

use std::collections::{HashMap, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::canvas::{Font, Opacity, number};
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
        let data = std::fs::read(path).map_err(Error::on(path))?;
        let file = || vec![("file", file_name(path).into())];
        let not_a_pdf = || Error::new("{file}: not a PDF file", file());
        let mut document = Document::load_mem(&data).map_err(|_| not_a_pdf())?;
        drop(data);
        if document.is_encrypted() || document.trailer.has(b"Encrypt") {
            return Err(Error::new("{file}: this PDF is protected by a password", file()));
        }
        let page = *document.get_pages().get(&(page as u32 + 1)).ok_or_else(not_a_pdf)?;
        let form = as_form(&document, page).ok_or_else(not_a_pdf)?;
        let form = document.add_object(form);
        Ok(Self::write(&document, form))
    }

    /// Keep only what the form needs, under new numbers.
    fn write(document: &Document, form: ObjectId) -> Self {
        let mut numbers: HashMap<ObjectId, usize> = HashMap::from([(form, 1)]);
        let mut queue = VecDeque::from([form]);
        let mut start = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        while let Some(id) = queue.pop_front() {
            offsets.push(start.len());
            let _ = writeln!(start, "{} 0 obj", offsets.len());
            let object = document.objects.get(&id).unwrap_or(&Object::Null);
            write_object(&mut start, object, &mut |wanted| {
                let next = numbers.len() + 1;
                *numbers.entry(wanted).or_insert_with(|| {
                    queue.push_back(wanted);
                    next
                })
            });
            start.extend(b"\nendobj\n");
        }
        Self { start, offsets, form: 1 }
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
        .map(|side| match document.dereference(side).ok()?.1 {
            Object::Integer(side) => Some(*side as f64),
            Object::Real(side) => Some(*side),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let [x0, y0, x1, y1] = sides[..] else { return None };
    Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

fn as_form(document: &Document, page: ObjectId) -> Option<Stream> {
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
    let moves = [1.0, 0.0, 0.0, 1.0, -sides[0], -sides[1]];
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
}

/// The whole file.
pub fn write_page(chart: &ChartForm, sheet: &Sheet<'_>) -> Vec<u8> {
    let mut content = Vec::with_capacity(sheet.under.len() + sheet.drawing.len());
    content.extend(sheet.under.as_bytes());
    content.extend(sheet.drawing);
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    // Writing to memory does not fail.
    let _ = packed.write_all(&content);
    let content = packed.finish().unwrap_or_default();

    let mut file = Vec::with_capacity(chart.start.len() + content.len() + 20 * chart.offsets.len() + 4096);
    file.extend(&chart.start);
    let mut offsets = chart.offsets.clone();
    let first = offsets.len() + 1;
    let (catalogue, pages, page, contents, info) = (first, first + 1, first + 2, first + 3, first + 4);
    let mut add = |body: &[u8]| {
        offsets.push(file.len());
        let _ = writeln!(file, "{} 0 obj", offsets.len());
        file.extend(body);
        file.extend(b"\nendobj\n");
    };

    add(format!("<</Type /Catalog /Pages {pages} 0 R>>").as_bytes());
    add(format!("<</Type /Pages /Count 1 /Kids [{page} 0 R]>>").as_bytes());
    let fonts: String = Font::ALL
        .map(|font| {
            let name = font.name();
            format!("/{name} <</Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding>>")
        })
        .concat();
    let opacities: String = Opacity::ALL
        .map(|opacity| format!("/{} <</CA {value} /ca {value}>>", opacity.name(), value = opacity.value()))
        .concat();
    let (width, height) = (number(sheet.size.0), number(sheet.size.1));
    add(format!(
        "<</Type /Page /Parent {pages} 0 R /MediaBox [0 0 {width} {height}] /Contents {contents} 0 R \
         /Resources <</XObject <</Chart {form} 0 R>> /Font <<{fonts}>> /ExtGState <<{opacities}>>>>>>",
        form = chart.form,
    )
    .as_bytes());
    let mut stream = format!("<</Filter /FlateDecode /Length {}>>\nstream\n", content.len()).into_bytes();
    stream.extend(content);
    stream.extend(b"\nendstream");
    add(&stream);
    let mut title = b"<</Title ".to_vec();
    let letters: Vec<u8> =
        "\u{FEFF}".encode_utf16().chain(sheet.title.encode_utf16()).flat_map(u16::to_be_bytes).collect();
    write_text(&mut title, &letters);
    title.extend(b" /Producer (glide-range-map)>>");
    add(&title);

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
    file
}
