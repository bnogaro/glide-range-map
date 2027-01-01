//! The cards of microlight fields that the French microlight federation publishes, in its base BASULM.

use std::path::Path;
use std::sync::LazyLock;

use jiff::civil::Date;
use regex::Regex;

use crate::internet::{Internet, Shelf};
use crate::messages::Error;
use crate::pdf::Pages;
use crate::sites::{LandingSite, decode};

const BASULM: &str = "https://basulm.ffplum.fr/PDF";
/// How the folder of each day starts.
const FOLDER: &str = "basulm_";
/// For a field without a card, the site shows its map of all the fields instead. This is in that page.
const MAP_PAGE: &str = "carte-des-terrains";

/// LF, the department, and a number in it: LF3468, or LF2A51 in Corsica.
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bLF[0-9][0-9AB][0-9]{2}\b").unwrap());

/// The cards as they are on one day. They change at any time, so they are not kept longer.
#[derive(Clone, Copy)]
pub struct Cards<'a> {
    pub internet: &'a dyn Internet,
    /// Where they are kept, so that each one is downloaded once.
    pub kept: Option<&'a Path>,
    pub day: Date,
}

impl Cards<'_> {
    fn shelf(&self) -> Shelf<'_> {
        Shelf::new(self.internet, self.kept, &format!("{FOLDER}{}", self.day))
    }

    pub fn forget_others(self) {
        self.shelf().forget_others(FOLDER);
    }

    /// The card of a field, by its code, or None when it has none.
    pub fn read_card(self, code: &str) -> Result<Option<Pages>, Error> {
        let name = format!("{code}.pdf");
        let parse = |data: &[u8]| {
            // Any other page, such as one about works on the site, is an error.
            if !data.starts_with(b"%PDF") && decode(data).contains(MAP_PAGE) {
                return Ok(None);
            }
            Pages::read(data, Path::new(&name)).map(Some)
        };
        match self.shelf().read(&format!("{BASULM}/{name}"), parse) {
            Err(Error::NotPublished(_)) => Ok(None),
            read => read,
        }
    }
}

/// The code of a field in the base. Some files have a number of their own as the code, and this one in the name.
pub fn code_of(site: &LandingSite) -> Option<&str> {
    [&site.code, &site.name].into_iter().find_map(|text| CODE.find(text)).map(|code| code.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::parse_cup;

    #[test]
    fn a_field_is_known_by_its_code_or_its_name() {
        for (name, code, wanted) in [
            ("La Trancliere", "LF0121", Some("LF0121")),
            ("#14 Cereste LF8421", "#14", Some("LF8421")),
            ("Corsica", "LF2A51", Some("LF2A51")),
            ("LFMG Montagne Noire", "LFMG", None),
            ("Field", "LF34681", None),
            ("Field", "", None),
        ] {
            let line = format!("\"{name}\",\"{code}\",FR,4324.383N,00159.350E,447m,2,,,,");
            let sites = parse_cup(&line, "a.cup").unwrap().sites;
            assert_eq!(code_of(&sites[0]), wanted, "{name}");
        }
    }
}
