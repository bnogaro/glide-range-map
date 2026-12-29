//! The folder where added files are kept, so that the next start finds them again.

use std::path::{Path, PathBuf};

use jiff::civil::Date;
use serde_json::Value;

use crate::charts::ChartSheet;
use crate::geo::Projection;

/// Where files are kept: in the user's data folder, or elsewhere for tests.
#[derive(Clone, Debug)]
pub struct Library {
    folder: PathBuf,
}

impl Library {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The same folder as the Python version has.
    pub fn of_user() -> Option<Self> {
        Some(Self::new(dirs::data_local_dir()?.join("glide-range-map")))
    }

    /// Where a file of this name is kept. A name from a browser or a settings file never leads out of the folder.
    pub fn file_path(&self, name: &str) -> PathBuf {
        let last = name.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("");
        let last = if matches!(last, "" | "." | "..") { "unnamed" } else { last };
        self.folder.join("files").join(last)
    }
}

/// The position the user gave to exactly this file, or None. A position for another file would mislead.
pub fn read_placed(chart: &Path, digest: &str) -> Option<ChartSheet> {
    let mut name = chart.file_name()?.to_owned();
    name.push(".position.json");
    let data: Value = serde_json::from_slice(&std::fs::read(chart.with_file_name(name)).ok()?).ok()?;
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
        scale: number("scale").filter(|scale| *scale > 0.0)?,
        projection: Projection::parse(text("crs")?).ok()?,
        east: number("east")?,
        north: number("north")?,
        turn: number("turn").unwrap_or(0.0),
    };
    (data.get("digest")?.as_str()? == digest).then_some(sheet)
}
