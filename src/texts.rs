//! What a map says, in each language.

/// Languages that a map can be written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    French,
    English,
}

impl Language {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "fr" => Some(Self::French),
            "en" => Some(Self::English),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::French => "fr",
            Self::English => "en",
        }
    }

    pub fn texts(self) -> &'static Texts {
        match self {
            Self::French => &FRENCH,
            Self::English => &ENGLISH,
        }
    }
}

/// Texts of the map, with values in braces.
pub struct Texts {
    pub title: &'static str,
    pub ratio: &'static str,
    pub altitude: &'static str,
    pub between: &'static str,
    pub line: &'static str,
    pub switch: &'static str,
    pub ruler: &'static str,
    pub switch_ruler: &'static str,
    pub whole: &'static str,
    pub beyond: &'static str,
    pub margin: &'static str,
    pub warning: &'static str,
    pub warning_with_ground: &'static str,
    pub ground: &'static str,
    pub warning_with_airspace: &'static str,
    pub airspace: &'static str,
    pub chart: &'static str,
    pub placed: &'static str,
    pub sites: &'static str,
}

static FRENCH: Texts = Texts {
    title: "Carte de finesse",
    ratio: "finesse",
    altitude: "Altitude minimale sur chaque cercle, en {unit} (QNH) :",
    between: "Entre deux cercles, lire le cercle extérieur.",
    line: "Pour changer de terrain, altitude en {unit} sur la ligne (finesse {ratio:g}), jusqu'à :",
    switch: "Ligne colorée : à cet endroit, l'altitude de la couleur permet de rejoindre l'un ou l'autre des \
        deux terrains. Points noirs : l'altitude à ce point précis, au plus bas et aux bouts de la \
        ligne.",
    ruler: "Pour changer de terrain, altitude sur la ligne (finesse {ratio:g}) : une barre à chaque multiple \
        de {step} {unit}, une longue à chaque multiple de {long} {unit}",
    switch_ruler: "Ligne graduée : l'altitude permet de rejoindre l'un ou l'autre des deux terrains. Depuis un point \
        noir, compter les barres : elle augmente en s'éloignant du point le plus bas. Entre deux barres, lire la plus \
        haute.",
    whole: "toute la zone",
    beyond: "Au-delà du dernier cercle visible, il faut plus haut.",
    margin: "Marge de {margin:g} m au-dessus du terrain. Cercles à {radii} km.",
    warning: "Les cercles ignorent le relief, le vent et les espaces aériens. Ne remplace pas la carte \
        officielle en vigueur.",
    warning_with_ground: "Les cercles ignorent le vent et les espaces aériens. Ne remplace pas la carte officielle en \
        vigueur.",
    ground: "Cercles coupés où un vol droit à cette altitude passerait à moins de {clearance:g} m du sol \
        ({file}). Pointillés : seulement pour les finesses écrites. Plus haut, un autre chemin peut \
        exister.",
    warning_with_airspace: "Les cercles ignorent le vent, et les espaces aériens au-dessus de leur altitude. Ne remplace \
        pas la carte officielle en vigueur.",
    airspace: "Cercles coupés aussi où ce vol entrerait dans un espace aérien autre que {allowed} ({file}, QNH \
        {qnh:g} hPa). Toutes les zones sont comptées actives.",
    chart: "Fond : {credit}, {title}, en vigueur le {date:%d/%m/%Y}.",
    placed: "Fond : {title}, positionné à la main. Vérifiez les cercles sur les terrains imprimés.",
    sites: "Terrains : {sources}. Carte créée le {date:%d/%m/%Y}.",
};

static ENGLISH: Texts = Texts {
    title: "Glide range map",
    ratio: "glide ratio",
    altitude: "Lowest altitude on each circle, in {unit} (QNH):",
    between: "Between two circles, read the outer one.",
    line: "To change field, altitude in {unit} on the line (glide ratio {ratio:g}), up to:",
    switch: "Coloured line: from there, the altitude of the colour is enough to reach either field. Black \
        dots: the altitude at that very dot, at the lowest point and the ends of the line.",
    ruler: "To change field, altitude on the line (glide ratio {ratio:g}): a bar at each multiple of \
        {step} {unit}, a long one at each multiple of {long} {unit}",
    switch_ruler: "Line with bars: the altitude is enough to reach either field. Count the bars from a black dot: it \
        rises away from the lowest point. Between two bars, read the higher one.",
    whole: "whole area",
    beyond: "Beyond the last visible circle, more altitude is needed.",
    margin: "Margin of {margin:g} m above the field. Circles at {radii} km.",
    warning: "Circles ignore terrain, wind and airspace. This map does not replace the current official \
        chart.",
    warning_with_ground: "Circles ignore wind and airspace. This map does not replace the current official chart.",
    ground: "Circles are cut where a straight glide from that altitude would pass within {clearance:g} m of \
        the ground ({file}). Dotted: only for the glide ratios written. Another way may exist from \
        higher up.",
    warning_with_airspace: "Circles ignore wind, and the airspace above their altitude. This map does not replace the \
        current official chart.",
    airspace: "Circles are also cut where that glide would enter airspace other than {allowed} ({file}, QNH \
        {qnh:g} hPa). Every zone counts as active.",
    chart: "Chart: {credit}, {title}, in force from {date:%Y-%m-%d}.",
    placed: "Chart: {title}, placed by hand. Check the circles against the printed airfields.",
    sites: "Sites: {sources}. Map created on {date:%Y-%m-%d}.",
};
