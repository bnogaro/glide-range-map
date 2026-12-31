//! Downloads what a map of an area needs, except its chart, from the sites that publish it.
//!
//! The index that `XCSoar` publishes for its own downloads says which files there are and where they lie.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use super::files::Role;
use crate::airspace::read_airspace;
use crate::internet::{Internet, Progress, copy};
use crate::messages::Error;
use crate::sites::decode;

const INDEX: &str = "https://download.xcsoar.org/repository";
/// An index that names any other is not followed.
const HOSTS: [&str; 3] = ["download.xcsoar.org", "planeur-net.github.io", "storage.openaip.net"];
/// A place in the Alps, which the French safety guide covers.
const IN_THE_ALPS: (f64, f64) = (6.5, 45.0);
/// The boxes of these countries go around the world, or nearly. Their only neighbours with a map.
const WIDE: [(&str, &[&str]); 3] = [("US", &["CA", "MX"]), ("RU", &["FI", "NO", "PL", "UA"]), ("GL", &[])];

/// West, south, east and north.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds([f64; 4]);

impl Bounds {
    fn parse(text: &str) -> Option<Self> {
        let sides: Vec<f64> = text.split(',').map(|side| side.trim().parse().ok()).collect::<Option<_>>()?;
        sides.try_into().ok().map(Self)
    }

    fn meets(self, other: Self) -> bool {
        let ([west, south, east, north], [left, bottom, right, top]) = (self.0, other.0);
        left < east && west < right && bottom < north && south < top
    }

    fn has(self, (lon, lat): (f64, f64)) -> bool {
        self.meets(Self([lon, lat, lon, lat]))
    }
}

/// A part of the world with a terrain map, and the addresses of its files.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    /// In English, as in the index.
    pub name: String,
    code: String,
    terrain: String,
    sites: Vec<String>,
    /// Of its country first, then of those around: a glide may cross the border.
    airspace: Vec<String>,
}

/// The areas to choose from.
pub fn read_areas(internet: &dyn Internet) -> Result<Vec<Area>, Error> {
    let mut index = Vec::new();
    copy(internet, INDEX, &mut index, &Progress::default())?;
    let areas = areas(&decode(&index));
    if areas.is_empty() {
        return Err(Error::plain("the list of areas cannot be read, add the files one by one"));
    }
    Ok(areas)
}

fn areas(index: &str) -> Vec<Area> {
    let entries: Vec<HashMap<&str, &str>> = index
        .split("\n\n")
        .map(|entry| entry.lines().filter_map(|line| line.split_once('=')).collect::<HashMap<_, _>>())
        .collect();
    let named: HashMap<&str, &HashMap<&str, &str>> =
        entries.iter().filter_map(|entry| Some((*entry.get("name")?, entry))).collect();
    let address = |name: &str| named.get(name).and_then(|entry| secure(entry.get("uri")?));
    let countries: Vec<(&str, Bounds)> = named
        .iter()
        .filter_map(|(name, entry)| {
            Some((name.strip_suffix("-ASP-National-OpenAIP.txt")?, Bounds::parse(entry.get("bbox")?)?))
        })
        .collect();
    // The one made for gliders, where there is one.
    let airspace = |country: &str| {
        address(&format!("{country}-ASP-National-PlaneurNet.txt"))
            .or_else(|| address(&format!("{country}-ASP-National-OpenAIP.txt")))
    };

    let mut areas: Vec<Area> = entries
        .iter()
        .filter_map(|entry| {
            // The other maps are too low on sharp ridges. Those of several countries name none.
            let code = entry.get("name")?.strip_suffix("_HighRes.xcm")?;
            let country = entry.get("area")?.to_uppercase();
            let bounds = Bounds::parse(entry.get("bbox")?)?;
            let name = entry.get("description")?.trim_start_matches("Map of ").trim_start_matches("the ");

            let national = address(&format!("{country}-WPT-National-XCSoar.cup"))
                .or_else(|| address(&format!("{country}-WPT-National-OpenAIP.cup")))?;
            let guide = (country == "FR" && bounds.has(IN_THE_ALPS))
                .then(|| address("FR-WPT-guide-des-aires-de-securite-Alps.cup"))
                .flatten();

            let mut around: Vec<&str> = countries
                .iter()
                .filter(|(other, box_)| *other != country && box_.meets(bounds) && is_near(other, &country))
                .map(|(other, _)| *other)
                .collect();
            around.sort_unstable();
            // Without that of the country itself, the map would look as if it had been taken into account.
            let airspace = airspace(&country).map_or_else(Vec::new, |own| {
                std::iter::once(own).chain(around.into_iter().filter_map(airspace)).collect()
            });
            Some(Area {
                name: capitalised(name),
                code: code.to_owned(),
                terrain: secure(entry.get("uri")?)?,
                sites: std::iter::once(national).chain(guide).collect(),
                airspace,
            })
        })
        .collect();
    areas.sort_by(|one, other| one.name.cmp(&other.name));
    areas
}

fn is_near(other: &str, country: &str) -> bool {
    WIDE.iter().find(|(wide, _)| *wide == other).is_none_or(|(_, near)| near.contains(&country))
}

fn capitalised(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// The same address over https, when it is on a site that is known and ends in a plain file name.
fn secure(address: &str) -> Option<String> {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    let name = path.rsplit('/').next()?;
    let is_plain = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    (HOSTS.contains(&host) && is_plain).then(|| format!("https://{rest}"))
}

/// Download the files of an area to a folder: all of them, or an error.
pub fn fetch(
    area: &Area,
    internet: &dyn Internet,
    folder: &Path,
    progress: &Progress,
) -> Result<Vec<(Role, PathBuf)>, Error> {
    progress.files.store(area.airspace.len() + area.sites.len() + 1, Ordering::Relaxed);
    let download = |address: &String| {
        let path = folder.join(address.rsplit('/').next().unwrap_or_default());
        progress.bytes.store(0, Ordering::Relaxed);
        progress.file.fetch_add(1, Ordering::Relaxed);
        let mut file = std::fs::File::create(&path).map_err(Error::on(&path))?;
        copy(internet, address, &mut file, progress)?;
        Ok(path)
    };

    let mut files = Vec::new();
    let mut zones = String::new();
    for address in &area.airspace {
        let path = download(address)?;
        // Checked one by one, so that an error names the right file.
        read_airspace(&path)?;
        zones += &decode(&std::fs::read(&path).map_err(Error::on(&path))?);
        zones.push('\n');
    }
    if !zones.is_empty() {
        // The map prints this name, which is how it credits them.
        let credit: String = [("planeur-net", "-planeur.net"), ("openaip", "-openAIP")]
            .iter()
            .filter(|(host, _)| area.airspace.iter().any(|address| address.contains(host)))
            .map(|(_, name)| *name)
            .collect();
        let path = folder.join(format!("airspace-{}{credit}.txt", area.code));
        std::fs::write(&path, zones).map_err(Error::on(&path))?;
        files.push((Role::Airspace, path));
    }
    for address in &area.sites {
        files.push((Role::Sites, download(address)?));
    }
    files.push((Role::Terrain, download(&area.terrain)?));
    Ok(files)
}
