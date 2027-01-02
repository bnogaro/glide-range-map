//! The folder where added files are kept, so that the next start finds them again.

use std::path::{Path, PathBuf};

use jiff::civil::Date;
use serde_json::{Value, json};

use crate::charts::{ChartSheet, digest};
use crate::form::Form;
use crate::geo::Projection;
use crate::messages::Error;
use crate::placement::ControlPoint;
use crate::sites::file_name;

/// Where files are kept: in the user's data folder, or elsewhere for tests.
#[derive(Clone, Debug)]
pub struct Library {
    folder: PathBuf,
}

impl Library {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The folder of this user for the data of this program.
    pub fn of_user() -> Option<Self> {
        Some(Self::new(dirs::data_local_dir()?.join("glide-range-map")))
    }

    /// Where a file of this name is kept. A name from a settings file never leads out of the folder.
    pub fn file_path(&self, name: &str) -> PathBuf {
        self.place("files", name)
    }

    /// Where a checklist is kept: apart from the charts, which are PDF files too and could have the same name.
    pub fn checklist_path(&self, name: &str) -> PathBuf {
        self.place("checklists", name)
    }

    /// The folder of the downloaded VAC charts and cards of microlight fields.
    pub fn vac(&self) -> PathBuf {
        self.folder.join("vac")
    }

    fn place(&self, kind: &str, name: &str) -> PathBuf {
        let last = name.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("");
        let last = if matches!(last, "" | "." | "..") { "unnamed" } else { last };
        self.folder.join(kind).join(last)
    }

    /// Copy a file here, for the next start. The name it is kept under.
    pub fn keep(&self, source: &Path) -> Result<String, Error> {
        keep_as(source, &self.file_path(&file_name(source)))
    }

    pub fn keep_checklist(&self, source: &Path) -> Result<String, Error> {
        keep_as(source, &self.checklist_path(&file_name(source)))
    }

    /// Where the problems are written, for whoever repairs this program.
    pub fn log_path(&self) -> PathBuf {
        self.folder.join("log.txt")
    }

    /// Write a problem there, with the time and the version. The oldest are forgotten.
    pub fn log(&self, problem: &str) {
        const LONGEST: usize = 100_000;
        let now = jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S");
        let entry = format!("{now}, version {}, {}: {problem}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS);
        let before = std::fs::read(self.log_path()).unwrap_or_default();
        let kept = String::from_utf8_lossy(&before[before.len().saturating_sub(LONGEST)..]).into_owned();
        // A problem that cannot be written down is still shown.
        let _ = write_whole(&self.log_path(), (kept + &entry).as_bytes());
    }

    /// The day when a file was added.
    pub fn added_on(&self, name: &str) -> Option<Date> {
        let time = std::fs::metadata(self.file_path(name)).and_then(|status| status.modified()).ok()?;
        Some(jiff::Timestamp::try_from(time).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system()).date())
    }

    /// The settings of the last map, or None when there are none that can be read.
    pub fn read_last(&self) -> Option<Form> {
        Form::load(&serde_json::from_slice(&std::fs::read(self.last()).ok()?).ok()?).ok()
    }

    pub fn write_last(&self, form: &Form) -> Result<(), Error> {
        write_json(&self.last(), &form.save())
    }

    fn last(&self) -> PathBuf {
        self.folder.join("last.json")
    }
}

fn keep_as(source: &Path, target: &Path) -> Result<String, Error> {
    let is_there = source.canonicalize().is_ok_and(|source| target.canonicalize().is_ok_and(|kept| kept == source));
    if !is_there {
        replace(target, |partial| {
            std::fs::copy(source, partial)?;
            // Some systems copy the date too, and here it says when the file was added. Only that is lost without it.
            let _ = std::fs::File::options()
                .write(true)
                .open(partial)
                .and_then(|file| file.set_modified(std::time::SystemTime::now()));
            Ok(())
        })?;
    }
    Ok(file_name(target))
}

/// Keep a chart that the user placed, with its position beside it.
pub fn keep_placed(library: &Library, page: &[u8], name: &str, placed: &Placed<'_>) -> Result<(), Error> {
    let target = library.file_path(name);
    let sheet = &placed.sheet;
    // The points are kept too: they show how a placement was made.
    let points: Vec<Value> = placed
        .points
        .iter()
        .map(|point| json!({"name": point.name, "lon": point.lon, "lat": point.lat, "x": point.x, "y": point.y}))
        .collect();
    let position = json!({
        "digest": digest(page),
        "sheet": {
            "title": sheet.title, "valid_from": null, "credit": sheet.credit, "page": sheet.page,
            "width_pt": sheet.width_pt, "height_pt": sheet.height_pt, "scale": sheet.scale, "crs": placed.crs,
            "east": sheet.east, "north": sheet.north, "turn": sheet.turn,
        },
        "points": points,
    });
    write_whole(&target, page)?;
    write_json(&position_path(&target), &position)
}

/// Where a chart lies, and how that was found.
pub struct Placed<'a> {
    pub sheet: ChartSheet,
    pub crs: &'a str,
    pub points: &'a [ControlPoint],
}

fn position_path(chart: &Path) -> PathBuf {
    let mut name = chart.file_name().unwrap_or_default().to_owned();
    name.push(".position.json");
    chart.with_file_name(name)
}

fn write_json(path: &Path, data: &Value) -> Result<(), Error> {
    write_whole(path, format!("{data:#}").as_bytes())
}

/// Replaced whole, so that a crash never leaves half a file.
pub fn write_whole(path: &Path, data: &[u8]) -> Result<(), Error> {
    replace(path, |partial| std::fs::write(partial, data))
}

fn replace(path: &Path, write: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<(), Error> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let partial = path.with_file_name(name);
    let done = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| write(&partial))
        .and_then(|()| std::fs::rename(&partial, path));
    done.map_err(|error| {
        // Whatever was written is of no use, and may be large.
        let _ = std::fs::remove_file(&partial);
        Error::on(path)(error)
    })
}

/// The position the user gave to exactly this file, or None. A position for another file would mislead.
pub fn read_placed(chart: &Path, digest: &str) -> Option<ChartSheet> {
    let data: Value = serde_json::from_slice(&std::fs::read(position_path(chart)).ok()?).ok()?;
    let sheet = data.get("sheet")?;
    let number = |key: &str| sheet.get(key)?.as_f64().filter(|value| value.is_finite());
    let text = |key: &str| sheet.get(key)?.as_str();
    let valid_from = match sheet.get("valid_from")? {
        Value::Null => None,
        date => Some(date.as_str()?.parse::<Date>().ok()?),
    };
    let sheet = ChartSheet {
        title: text("title")?.to_owned(),
        valid_from,
        credit: text("credit")?.to_owned(),
        page: usize::try_from(sheet.get("page")?.as_u64()?).ok()?,
        width_pt: number("width_pt")?,
        height_pt: number("height_pt")?,
        beside: (0.0, 0.0),
        panels: Vec::new(),
        scale: number("scale").filter(|scale| *scale > 0.0)?,
        projection: Projection::parse(text("crs")?).ok()?,
        east: number("east")?,
        north: number("north")?,
        turn: number("turn").unwrap_or(0.0),
        back: None,
    };
    (data.get("digest")?.as_str()? == digest).then_some(sheet)
}
