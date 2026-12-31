//! What the window does with files. All of this can take seconds, so none of it runs where the window is drawn.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::airspace::read_airspace;
use crate::charts::{ChartSheet, file_digest, identify_chart};
use crate::form::Form;
use crate::library::Library;
use crate::messages::{Error, Message};
use crate::pdf::Pages;
use crate::preview::known_chart;
use crate::sites::{file_name, read_sites};
use crate::terrain::check_terrain;

/// What a file is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Chart,
    Sites,
    Terrain,
    Airspace,
    Settings,
    /// For the end of a booklet.
    Checklist,
}

impl Role {
    /// A file dropped on the window is for the first that takes its kind.
    const ALL: [Self; 5] = [Self::Chart, Self::Sites, Self::Terrain, Self::Airspace, Self::Settings];

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Chart | Self::Checklist => &["pdf"],
            Self::Sites => &["cup", "cupx"],
            Self::Terrain => &["xcm"],
            Self::Airspace => &["txt", "air"],
            Self::Settings => &["json"],
        }
    }

    /// Of a file dropped on the window.
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_string_lossy().to_lowercase();
        Self::ALL.into_iter().find(|role| role.extensions().contains(&extension.as_str()))
    }
}

/// Asks the user for files. The tests answer in the place of the user.
pub trait Dialogs: Send + Sync {
    fn open(&self, role: Role) -> Vec<PathBuf>;
    fn save(&self, name: &str) -> Option<PathBuf>;
}

/// The dialogs of the system.
pub struct SystemDialogs;

impl Dialogs for SystemDialogs {
    fn open(&self, role: Role) -> Vec<PathBuf> {
        // Some systems tell capitals apart in the filter.
        let capitals = role.extensions().iter().map(|extension| extension.to_uppercase());
        let extensions: Vec<String> = role.extensions().iter().map(ToString::to_string).chain(capitals).collect();
        let dialog = rfd::FileDialog::new().add_filter(role.extensions().join(", ").to_uppercase(), &extensions);
        if matches!(role, Role::Sites | Role::Checklist) {
            dialog.pick_files().unwrap_or_default()
        } else {
            dialog.pick_file().into_iter().collect()
        }
    }

    fn save(&self, name: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_file_name(name).save_file()
    }
}

/// A file that proved usable.
pub enum Added {
    Chart(Chart),
    /// A chart that nobody has placed yet.
    Unknown {
        source: PathBuf,
        pages: Box<Pages>,
    },
    Sites(String),
    Terrain(String),
    Airspace(String),
    Settings(Box<Form>),
    Checklist(String),
}

/// A chart that is kept, with its position.
pub struct Chart {
    pub name: String,
    pub sheet: Arc<ChartSheet>,
}

impl Chart {
    pub fn kept(library: &Library, name: String) -> Result<Self, Error> {
        let sheet = known_chart(&library.file_path(&name))?;
        Ok(Self { name, sheet })
    }
}

/// Check a file, then keep it for the next start. A refused file changes nothing.
pub fn add(role: Role, path: &Path, library: &Library) -> Result<Added, Error> {
    match role {
        Role::Chart => match identify_chart(path, &file_digest(path)?) {
            Ok(_) => Chart::kept(library, library.keep(path)?).map(Added::Chart),
            Err(Error::UnknownChart(_)) => {
                Ok(Added::Unknown { source: path.to_owned(), pages: Box::new(Pages::open(path)?) })
            }
            Err(error) => Err(error),
        },
        Role::Sites => {
            if read_sites(path)?.sites.is_empty() {
                return Err(Error::new("{file}: no landing site found", vec![("file", file_name(path).into())]));
            }
            library.keep(path).map(Added::Sites)
        }
        Role::Terrain => check_terrain(path).and_then(|()| library.keep(path)).map(Added::Terrain),
        Role::Airspace => read_airspace(path).and_then(|_| library.keep(path)).map(Added::Airspace),
        Role::Checklist => Pages::open(path).and_then(|_| library.keep_checklist(path)).map(Added::Checklist),
        Role::Settings => {
            let data = std::fs::read(path).map_err(Error::on(path))?;
            let data = serde_json::from_slice(&data).map_err(|_| Error::plain("this is not a settings file"))?;
            Ok(Added::Settings(Box::new(Form::load(&data)?)))
        }
    }
}

/// Ask where to save, and do it. None when the user changed their mind.
pub fn save(dialogs: &dyn Dialogs, name: &str, data: &[u8]) -> Option<Result<Message, Error>> {
    let path = dialogs.save(name)?;
    let done = std::fs::write(&path, data).map_err(Error::on(&path));
    Some(done.map(|()| Message::new("Saved: {file}", vec![("file", path.display().to_string().into())])))
}
