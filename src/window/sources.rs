//! Where the files that a map needs can be downloaded. The program itself never downloads anything.

use super::files::Role;

/// What the user has to know to find a kind of file, and the pages it is on.
pub struct Source {
    /// The question, which opens the tip.
    pub question: &'static str,
    pub tip: &'static str,
    /// The name of each page, and its address.
    pub pages: &'static [(&'static str, &'static str)],
}

const CHART: Source = Source {
    question: "Where to find a chart",
    tip: "The 1:250 000 charts are free in the shop of the SIA, as PDF files. An account, also free, is needed.",
    pages: &[(
        "SIA shop: 1:250 000 charts",
        "https://www.sia.aviation-civile.gouv.fr/produits-numeriques-en-libre-disposition/cartes-sia-1-250-000.html",
    )],
};

const SITES: Source = Source {
    question: "Where to find site files",
    tip: "For France: FR-WPT-National-XCSoar.cup. For the Alps, add guide_aires_securite.cup, the safety guide.",
    pages: &[
        ("XCSoar: sites by country", "https://download.xcsoar.org/content/waypoint/country/"),
        ("planeur.net: fields in the Alps", "https://github.com/planeur-net/outlanding"),
    ],
};

const TERRAIN: Source = Source {
    question: "Where to find the terrain",
    tip: "For France: FRA_FULL_HighRes.xcm. Prefer the HighRes files: the others are too low on sharp ridges.",
    pages: &[("XCSoar: maps by region", "https://download.xcsoar.org/source/map/region/")],
};

const AIRSPACE: Source = Source {
    question: "Where to find the airspace",
    tip: "For France: france.txt. If the browser shows it as text, save that page. It is updated often: take the \
          latest one.",
    pages: &[("planeur.net: airspace", "https://github.com/planeur-net/airspace")],
};

/// Settings are the only kind that is not downloaded.
pub fn source(role: Role) -> Option<&'static Source> {
    match role {
        Role::Chart => Some(&CHART),
        Role::Sites => Some(&SITES),
        Role::Terrain => Some(&TERRAIN),
        Role::Airspace => Some(&AIRSPACE),
        Role::Settings => None,
    }
}
