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
    pub whole: &'static str,
    pub beyond: &'static str,
    pub off_map: &'static str,
    pub away: &'static str,
    pub margin: &'static str,
    pub back: &'static str,
    pub before: &'static str,
    /// How a map is called when another one has its scale, and what comes before a text that is not about all maps.
    pub map_number: &'static str,
    pub of_map: &'static str,
    pub of_scale: &'static str,
    pub of_maps: &'static str,
    pub contents: &'static str,
    pub vac: &'static str,
    pub vac_first: &'static str,
    pub cards: &'static str,
    pub cards_front: &'static str,
    pub warning: &'static str,
    pub warning_with_ground: &'static str,
    pub ground: &'static str,
    pub warning_with_airspace: &'static str,
    pub airspace: &'static str,
    pub chart: &'static str,
    pub placed: &'static str,
    pub sites: &'static str,
    /// Before the address of this program.
    pub download: &'static str,
    pub detours: DetourTexts,
    /// Of the glide ratio rulers, which are apart from the maps.
    pub ruler: &'static str,
    pub ruler_ratio: &'static str,
    pub ruler_lost: &'static str,
    pub ruler_ignores: &'static str,
    pub ruler_print: &'static str,
    pub ruler_use: &'static str,
}

/// What replaces the texts about circles, when glides make detours.
pub struct DetourTexts {
    pub altitude: &'static str,
    pub between: &'static str,
    pub beyond: &'static str,
    pub margin: &'static str,
    pub warning_with_ground: &'static str,
    pub ground: &'static str,
    pub warning_with_airspace: &'static str,
    pub airspace: &'static str,
}

static FRENCH: Texts = Texts {
    title: "Carte de finesse",
    ratio: "finesse",
    altitude: "Altitude minimale sur chaque cercle, en {unit} (QNH) :",
    between: "Entre deux cercles, lire le cercle extérieur.",
    line: "Pour changer de terrain, altitude sur la ligne (finesse {ratio:g}) : une barre à chaque multiple \
        de {step} {unit}, une longue à chaque multiple de {long} {unit}",
    switch: "Sur la ligne, l'altitude suffit pour l'un ou l'autre des deux terrains. Elle monte depuis le point le plus \
        bas : compter les barres. Entre deux barres, lire la plus haute.",
    whole: "toute la zone",
    beyond: "Au-delà du dernier cercle visible, il faut plus haut.",
    off_map: "Flèche au bord : terrain hors de la carte, dans cette direction et à cette distance de la flèche.",
    away: "à {distance} km",
    margin: "Marge de {margin:g} m au-dessus du terrain. Cercles à {radii}.",
    back: "Explications au dos : à lire avant d'utiliser la carte.",
    before: "Explications en page {page} : à lire avant d'utiliser la carte.",
    map_number: "carte {number}",
    of_map: "Carte {names} : {text}",
    of_scale: "Carte au {names} : {text}",
    of_maps: "Cartes {names} : {text}",
    contents: "Sommaire",
    vac: "Cartes VAC : SIA, en vigueur du {from:%d/%m/%Y} au {until:%d/%m/%Y}. Sur la carte, le numéro devant \
        un terrain est celui de sa carte VAC. Consulter les NOTAM et les SUP AIP avant le vol.",
    vac_first: "Seule la première carte d'atterrissage de chaque terrain est ici, sans les consignes.",
    cards: "Fiches des terrains ULM : BASULM, Fédération Française d'ULM, téléchargées le {date:%d/%m/%Y}. Sur la carte, \
        le numéro devant un terrain ULM est celui de sa fiche. Elles ne remplacent pas la documentation officielle, et \
        beaucoup de ces terrains demandent une autorisation.",
    cards_front: "Le verso, avec le contact et les observations, n'est pas ici.",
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
    download: "Programme gratuit pour faire sa carte :",
    detours: DetourTexts {
        altitude: "Altitude minimale sur chaque ligne, en {unit} (QNH) :",
        between: "Entre deux lignes, lire la plus haute.",
        beyond: "Au-delà de la dernière ligne visible, il faut plus haut.",
        margin: "Marge de {margin:g} m au-dessus du terrain. Lignes à {radii} de vol.",
        warning_with_ground: "Les lignes ignorent le vent et les espaces aériens. Ne remplace pas la carte officielle \
            en vigueur.",
        ground: "Chaque ligne compte avec les détours : le vol passe à côté ou au-dessus du relief, à {clearance:g} m du \
            sol au moins ({file}), et le chemin n'est pas dessiné. Traits fins : flancs plus hauts que la ligne.",
        warning_with_airspace: "Les lignes ignorent le vent, et les espaces aériens au-dessus de leur altitude. Ne \
            remplace pas la carte officielle en vigueur.",
        airspace: "Ce vol évite aussi les espaces aériens autres que {allowed} ({file}, QNH {qnh:g} hPa), et les lignes \
            sont coupées là où leur altitude est dans l'un d'eux. Toutes les zones sont comptées actives.",
    },
    ruler: "Règle de finesse",
    ruler_ratio: "finesse {ratio:g}",
    ruler_lost: "Altitude perdue, en {unit}",
    ruler_ignores: "sans vent ni marge",
    ruler_print: "Imprimer à 100 %, puis découper le long des pointillés. Contrôle : au 1:{scale}, 10 km font {length:g} mm.",
    ruler_use: "Poser le 0 sur un point de la carte et lire à l'autre, sur la règle de la même échelle. Entre deux repères \
        d'altitude, prendre le plus haut. Ajouter l'altitude du terrain, la marge et l'effet du vent.",
};

static ENGLISH: Texts = Texts {
    title: "Glide range map",
    ratio: "glide ratio",
    altitude: "Lowest altitude on each circle, in {unit} (QNH):",
    between: "Between two circles, read the outer one.",
    line: "To change field, altitude on the line (glide ratio {ratio:g}): a bar at each multiple of \
        {step} {unit}, a long one at each multiple of {long} {unit}",
    switch: "On the line, the altitude is enough for either field. It rises from the lowest point: count the bars. \
        Between two bars, read the higher one.",
    whole: "whole area",
    beyond: "Beyond the last visible circle, more altitude is needed.",
    off_map: "Arrow at the edge: a site outside the map, in that direction and at that distance from the arrow.",
    away: "{distance} km away",
    margin: "Margin of {margin:g} m above the field. Circles at {radii}.",
    back: "Explanations on the back: read them before you use the map.",
    before: "Explanations on page {page}: read them before you use the map.",
    map_number: "map {number}",
    of_map: "Map {names}: {text}",
    of_scale: "Map at {names}: {text}",
    of_maps: "Maps {names}: {text}",
    contents: "Contents",
    vac: "VAC charts: SIA, in force from {from:%Y-%m-%d} to {until:%Y-%m-%d}. On the map, the number before \
        an airfield is that of its VAC chart. Read the NOTAM and the SUP AIP before the flight.",
    vac_first: "Only the first landing chart of each airfield is here, without its instructions.",
    cards: "Cards of the microlight fields: BASULM, Fédération Française d'ULM, downloaded on {date:%Y-%m-%d}. On the map, \
        the number before a microlight field is that of its card. They do not replace the official documents, and many \
        of these fields need a permission.",
    cards_front: "The back, with the contact and the remarks, is not here.",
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
    download: "Free program to make your own map:",
    detours: DetourTexts {
        altitude: "Lowest altitude on each line, in {unit} (QNH):",
        between: "Between two lines, read the higher one.",
        beyond: "Beyond the last visible line, more altitude is needed.",
        margin: "Margin of {margin:g} m above the field. Lines at {radii} of glide.",
        warning_with_ground: "Lines ignore wind and airspace. This map does not replace the current official chart.",
        ground: "Each line counts with detours: the glide passes beside or above the terrain, at least {clearance:g} m \
            from the ground ({file}), and its way is not drawn. Thin lines: slopes higher than the line.",
        warning_with_airspace: "Lines ignore wind, and the airspace above their altitude. This map does not replace the \
            current official chart.",
        airspace: "That glide also avoids airspace other than {allowed} ({file}, QNH {qnh:g} hPa), and lines are cut \
            where their altitude is inside it. Every zone counts as active.",
    },
    ruler: "Glide ratio ruler",
    ruler_ratio: "glide ratio {ratio:g}",
    ruler_lost: "Altitude lost, in {unit}",
    ruler_ignores: "without wind or margin",
    ruler_print: "Print at 100%, then cut along the dashes. Check: at 1:{scale}, 10 km are {length:g} mm.",
    ruler_use: "Put the 0 on a point of the map and read at the other one, on the ruler of the same scale. Between two marks \
        of altitude, take the higher one. Add the elevation of the field, the margin and the effect of the wind.",
};
