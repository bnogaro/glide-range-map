//! Where the files that a map needs can be downloaded by hand.

use super::files::Role;

/// What the user has to know to find a kind of file, and the pages it is on.
pub struct Source {
    /// The question, which opens the tip.
    pub question: &'static str,
    pub tip: &'static str,
    /// The name of each page, and its address.
    pub pages: &'static [(&'static str, &'static str)],
}

/// The whole world, but not made for gliding.
const OPENAIP: (&str, &str) = ("openAIP: every country", "https://www.openaip.net/data/exports");

const CHART: Source = Source {
    question: "Where to find a chart",
    tip: "The 1:250 000 charts are free in the shop of the SIA, as PDF files. It needs an account, also free, and an order \
          of 0 €. The 2nd edition of 2026 is recognised by itself.",
    pages: &[(
        "SIA shop: 1:250 000 charts",
        "https://www.sia.aviation-civile.gouv.fr/produits-numeriques-en-libre-disposition/cartes-sia-1-250-000.html",
    )],
};

const SITES: Source = Source {
    question: "Where to find site files",
    tip: "For France: FR-WPT-National-XCSoar.cup. For the Alps, add guide_aires_securite.cup, the safety guide. \
          Elsewhere, openAIP also has the airfields of each country, as de_apt.cup for Germany, but not the fields.",
    pages: &[
        ("XCSoar: sites by country", "https://download.xcsoar.org/content/waypoint/country/"),
        ("planeur.net: fields in the Alps", "https://github.com/planeur-net/outlanding"),
        OPENAIP,
    ],
};

const TERRAIN: Source = Source {
    question: "Where to find the terrain",
    tip: "For France: FRA_FULL_HighRes.xcm. Prefer the HighRes files: the others are too low on sharp ridges.",
    pages: &[("XCSoar: maps by region", "https://download.xcsoar.org/source/map/region/")],
};

const AIRSPACE: Source = Source {
    question: "Where to find the airspace",
    tip: "For France: france.txt, made for gliders. Elsewhere, openAIP: the file of the country in OpenAIR Version 2, \
          as de_asp_v2.txt for Germany. If the browser shows text, save that page. Take the latest file each time.",
    pages: &[("planeur.net: airspace", "https://github.com/planeur-net/airspace"), OPENAIP],
};

/// Settings and checklists are those of the user.
pub fn source(role: Role) -> Option<&'static Source> {
    match role {
        Role::Chart => Some(&CHART),
        Role::Sites => Some(&SITES),
        Role::Terrain => Some(&TERRAIN),
        Role::Airspace => Some(&AIRSPACE),
        Role::Settings | Role::Checklist => None,
    }
}
