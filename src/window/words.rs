//! The window in French, keyed by its English.

use crate::messages::{Message, Value};
use crate::texts::Language;

/// The text of a message in the chosen language, with that of the messages inside it.
pub fn translate(message: &Message, language: Language) -> String {
    match language {
        Language::English => message.to_string(),
        Language::French => in_french(message).to_string(),
    }
}

fn in_french(message: &Message) -> Message {
    let values = message.values.iter().map(|(name, value)| match value {
        Value::Message(part) => (*name, in_french(part).into()),
        other => (*name, other.clone()),
    });
    Message { template: french(message.template).unwrap_or(message.template), values: values.collect() }
}

pub fn french(english: &str) -> Option<&'static str> {
    FRENCH.iter().find(|(known, _)| *known == english).map(|(_, french)| *french)
}

/// The name of an area, which comes from a list that can change. In English when it is not known here.
pub fn area(name: &str, language: Language) -> &str {
    match language {
        Language::English => name,
        Language::French => AREAS.iter().find(|(known, _)| *known == name).map_or(name, |(_, french)| french),
    }
}

/// The areas of Europe.
const AREAS: &[(&str, &str)] = &[
    ("Apennines, Italy", "Apennins, Italie"),
    ("Balearic Islands, Spain", "Baléares, Espagne"),
    ("Bulgaria", "Bulgarie"),
    ("Central Spain", "Espagne, centre"),
    ("Central Sweden", "Suède, centre"),
    ("Corsica, France", "Corse"),
    ("Czechia and Slovakia", "Tchéquie et Slovaquie"),
    ("Denmark", "Danemark"),
    ("Finland", "Finlande"),
    ("France", "France"),
    ("French Alps", "France, Alpes"),
    ("Germany", "Allemagne"),
    ("Hungary", "Hongrie"),
    ("Ireland", "Irlande"),
    ("Northern Norway", "Norvège, nord"),
    ("Northern Spain", "Espagne, nord"),
    ("Northern Sweden", "Suède, nord"),
    ("Poland", "Pologne"),
    ("Portugal", "Portugal"),
    ("Sardinia, Italy", "Sardaigne, Italie"),
    ("South-west France", "France, sud-ouest"),
    ("Southern Italy", "Italie, sud"),
    ("Southern Norway", "Norvège, sud"),
    ("Southern Spain", "Espagne, sud"),
    ("Southern Sweden", "Suède, sud"),
    ("Turkey", "Turquie"),
    ("Ukraine", "Ukraine"),
    ("United Kingdom", "Royaume-Uni"),
];

const FRENCH: &[(&str, &str)] = &[
    ("Glide range map", "Carte de finesse"),
    ("Files", "Fichiers"),
    ("Add site files (CUP or CUPX)…", "Ajouter des fichiers de terrains (CUP ou CUPX)…"),
    ("Choose the chart (PDF)…", "Choisir la carte (PDF)…"),
    ("Remove {name}", "Retirer {name}"),
    ("Map", "Carte"),
    ("Centre on a site", "Centrer sur un terrain"),
    ("Or click on the map to centre it there.", "Ou cliquez sur la carte pour la centrer à cet endroit."),
    ("Landscape", "Paysage"),
    ("Portrait", "Portrait"),
    ("Scale", "Échelle"),
    ("Circles", "Cercles"),
    ("Radii in km, separated by spaces", "Rayons en km, séparés par des espaces"),
    ("Largest circle (km)", "Plus grand cercle (km)"),
    ("Glide ratio {number}", "Finesse {number}"),
    ("Add the terrain (XCSoar map, XCM)…", "Ajouter le relief (carte XCSoar, XCM)…"),
    ("Clearance above the terrain (m)", "Hauteur minimale au-dessus du relief (m)"),
    ("the clearance above the ground is missing", "la hauteur minimale au-dessus du relief manque"),
    (
        "the clearance above the ground must be between zero and the margin",
        "la hauteur minimale au-dessus du relief doit être entre zéro et la marge",
    ),
    (
        "{file}: no terrain found, choose an XCSoar map file (.xcm)",
        "{file} : aucun relief trouvé, choisissez une carte XCSoar (.xcm)",
    ),
    (
        "{site}: the terrain file does not cover all of its circles, so they are cut there",
        "{site} : le fichier de relief ne couvre pas tous ses cercles, qui sont coupés à cet endroit",
    ),
    (
        "{site}: no circles, because of the terrain or of sites nearby that need less",
        "{site} : pas de cercles, à cause du relief ou de terrains voisins qui demandent moins",
    ),
    ("Add the airspace (OpenAir, TXT)…", "Ajouter les espaces aériens (OpenAir, TXT)…"),
    ("Airspace", "Espaces aériens"),
    ("Class {letter}", "Classe {letter}"),
    ("RMZ (radio)", "RMZ (radio)"),
    ("TMZ (transponder)", "TMZ (transpondeur)"),
    ("Parachuting and aerobatics", "Parachutage et voltige"),
    ("Glider sectors (club agreement)", "Secteurs vol à voile (accord du club)"),
    ("Danger areas (D)", "Zones dangereuses (D)"),
    ("Zones allowed one by one", "Zones autorisées une par une"),
    ("Pressure (QNH, hPa), for flight levels", "Pression (QNH, hPa), pour les niveaux de vol"),
    ("the pressure is missing", "la pression manque"),
    (
        "the pressure must be between {lowest} and {highest} hPa",
        "la pression doit être entre {lowest} et {highest} hPa",
    ),
    (
        "the airspace needs the terrain too: add an XCSoar map (XCM)",
        "les espaces aériens demandent aussi le relief : ajoutez une carte XCSoar (XCM)",
    ),
    (
        "{file}: the zone before line {number} cannot be read",
        "{file} : la zone avant la ligne {number} n'est pas lisible",
    ),
    (
        "{file}: no airspace found, choose a file in the OpenAir format",
        "{file} : aucun espace aérien trouvé, choisissez un fichier au format OpenAir",
    ),
    (
        "{site}: no circles. Blocked airspace close to it: {zones}",
        "{site} : pas de cercles. Espaces aériens non autorisés à proximité : {zones}",
    ),
    ("Margin above the field (m)", "Marge au-dessus du terrain (m)"),
    ("Metres", "Mètres"),
    ("Feet", "Pieds"),
    ("Circles of neighbouring sites", "Cercles des terrains voisins"),
    ("Overlap", "Superposés"),
    ("Altitude for the whole area", "Altitude pour toute la zone"),
    ("Sites", "Terrains"),
    ("Grass airfields", "Aérodromes en herbe"),
    ("Outlanding fields", "Champs vachables"),
    ("Gliding airfields", "Terrains de vol à voile"),
    ("Paved airfields", "Aérodromes en dur"),
    ("{shown} of {total} drawn", "{shown} sur {total} dessinés"),
    ("Select all", "Tous"),
    ("Select none", "Aucun"),
    ("Elevation of {name} (m)", "Altitude de {name} (m)"),
    ("Save the PDF…", "Enregistrer le PDF…"),
    ("Print it at 100%, without fitting it to the page.", "Imprimez-le à 100 %, sans l'ajuster à la page."),
    ("Save the settings…", "Enregistrer les réglages…"),
    ("Open settings…", "Ouvrir des réglages…"),
    ("Version {number}", "Version {number}"),
    ("Drawing the map…", "Dessin de la carte…"),
    (
        "Add a chart and a site file to see the map.",
        "Ajoutez une carte et un fichier de terrains pour voir le résultat.",
    ),
    ("Place the chart", "Placer la carte"),
    ("Cancel", "Annuler"),
    (
        "This chart is new here. Show at least {count} places on it, far from each other.",
        "Cette carte n'est pas encore connue. Montrez-y au moins {count} lieux, éloignés les uns des autres.",
    ),
    (
        "Choose a site, click near it on the chart, then click exactly on its symbol.",
        "Choisissez un terrain, cliquez près de lui sur la carte, puis exactement sur son symbole.",
    ),
    ("Name of the chart, with its edition", "Nom de la carte, avec son édition"),
    ("Page {number}", "Page {number}"),
    (
        "Add a site file to choose places by name.",
        "Ajoutez un fichier de terrains pour choisir les lieux par leur nom.",
    ),
    ("Site to find on the chart", "Terrain à trouver sur la carte"),
    ("or a point of the grid:", "ou un point du quadrillage :"),
    ("Latitude", "Latitude"),
    ("Longitude", "Longitude"),
    ("Use this point", "Utiliser ce point"),
    ("Now click near {name} on the chart.", "Cliquez maintenant près de {name} sur la carte."),
    ("{name} should be outside this chart", "{name} devrait être en dehors de cette carte"),
    ("Choose a site first", "Choisissez d'abord un terrain"),
    ("Reading the chart…", "Lecture de la carte…"),
    ("Click exactly on the middle of the symbol of {name}.", "Cliquez exactement au milieu du symbole de {name}."),
    ("It is not here", "Il n'est pas ici"),
    ("{error} mm off", "écart de {error} mm"),
    (
        "Scale found: 1:{scale}. Compare it with the one printed on the chart.",
        "Échelle trouvée : 1:{scale}. Comparez-la avec celle imprimée sur la carte.",
    ),
    ("Use this chart", "Utiliser cette carte"),
    ("points still needed: {count}", "points encore nécessaires : {count}"),
    (
        "a point is more than {limit} mm from where the others put it: check them, or add more",
        "un point est à plus de {limit} mm de l'endroit indiqué par les autres : vérifiez-les ou ajoutez-en",
    ),
    (
        "the points are too close together: add one near another corner of the chart",
        "les points sont trop proches les uns des autres : ajoutez-en un vers un autre coin de la carte",
    ),
    (
        "{text}: not a position, write for example 43°30' or 43.5",
        "{text} : ce n'est pas une position, écrivez par exemple 43°30' ou 43,5",
    ),
    ("{file}: this PDF is protected by a password", "{file} : ce PDF est protégé par un mot de passe"),
    ("{file}: not a PDF file", "{file} : ce n'est pas un fichier PDF"),
    ("{file}: lines that could not be read: {count}", "{file} : lignes illisibles : {count}"),
    ("{file}: no landing site found", "{file} : aucun terrain trouvé"),
    ("{file}: not a CUP or CUPX file", "{file} : ce n'est pas un fichier CUP ou CUPX"),
    ("{file}: this file is missing, add it again", "{file} : ce fichier manque, ajoutez-le à nouveau"),
    ("this is not a settings file", "ce n'est pas un fichier de réglages"),
    ("a circle cannot be larger than {largest} km", "un cercle ne peut pas dépasser {largest} km"),
    ("the margin is missing", "il manque la marge"),
    ("every radius must be a number", "chaque rayon doit être un nombre"),
    (
        "{file}: this chart or edition has not been positioned yet (known: {known})",
        "{file} : cette carte ou cette édition n'est pas encore positionnée (connues : {known})",
    ),
    ("at least one {label} is needed", "il faut au moins une valeur : {label}"),
    ("every {label} must be above zero", "chaque valeur doit être supérieure à zéro : {label}"),
    ("circle radius", "rayon de cercle"),
    ("glide ratio", "finesse"),
    ("the margin cannot be negative", "la marge ne peut pas être négative"),
    (
        "the spacing must be above zero and within the largest circle",
        "l'espacement doit être supérieur à zéro et ne pas dépasser le plus grand cercle",
    ),
    ("{file}: missing columns {columns}", "{file} : colonnes manquantes : {columns}"),
    ("{file}: not a valid CUPX file", "{file} : fichier CUPX invalide"),
    ("{file}: no POINTS.CUP inside", "{file} : ne contient pas POINTS.CUP"),
    (
        "{site}: elevations differ by {difference:.0f} m, using the higher one",
        "{site} : les altitudes diffèrent de {difference:.0f} m, la plus haute est utilisée",
    ),
    (
        "the chart does not cover the whole map: part of it is blank",
        "la carte ne couvre pas toute la feuille : une partie reste blanche",
    ),
    ("{site}: elevation unknown, no circles", "{site} : altitude inconnue, pas de cercles"),
    (
        "{site}: no room for the altitudes on the {radius:g} km circle",
        "{site} : pas de place pour les altitudes sur le cercle de {radius:g} km",
    ),
    (
        "{site}: no circles, because sites nearby need less altitude everywhere",
        "{site} : pas de cercles, car des terrains voisins demandent moins d'altitude partout",
    ),
    (
        "{site}: no room for its name, which may cover another label",
        "{site} : pas de place pour son nom, qui peut cacher un autre texte",
    ),
    ("Type to search", "Tapez pour chercher"),
    ("Saved: {file}", "Enregistré : {file}"),
    ("Close", "Fermer"),
    ("Nothing found", "Aucun résultat"),
    ("{file}: this kind of file is not used here", "{file} : ce type de fichier n'est pas utilisé ici"),
    (
        "something went wrong with these files: please report it",
        "un problème est survenu avec ces fichiers : merci de le signaler",
    ),
    ("the picture of the map could not be drawn", "l'image de la carte n'a pas pu être dessinée"),
    ("no site to put at the centre of the map", "aucun terrain à mettre au centre de la carte"),
    ("a map shows at most {count} glide ratios", "une carte montre au plus {count} finesses"),
    ("the scale must be above zero", "l'échelle doit être supérieure à zéro"),
    ("{name}: unknown map projection", "{name} : projection inconnue"),
    ("You can also drop files on this window.", "Vous pouvez aussi déposer des fichiers sur cette fenêtre."),
    ("Language, units and saved settings", "Langue, unités et réglages enregistrés"),
    ("Language", "Langue"),
    ("Altitudes on the map", "Altitudes sur la carte"),
    ("Settings", "Réglages"),
    ("A chart and a site file are needed", "Il faut une carte et des terrains"),
    ("{count} files", "{count} fichiers"),
    ("A margin and a glide ratio are needed", "Il faut une marge et une finesse"),
    ("Margin {margin} m, glide ratio {ratios}", "Marge {margin} m, finesse {ratios}"),
    ("Not taken into account", "Non pris en compte"),
    ("Nothing allowed", "Rien d'autorisé"),
    ("Allowed: {names}", "Autorisés : {names}"),
    ("D areas", "zones D"),
    ("parachuting", "parachutage"),
    ("glider sectors", "secteurs planeur"),
    ("Chart", "Carte"),
    ("Terrain", "Relief"),
    ("Add…", "Ajouter…"),
    ("Replace…", "Changer…"),
    ("Where to find it?", "Où trouver ?"),
    ("Where to find a chart", "Où trouver une carte"),
    (
        "The 1:250 000 charts are free in the shop of the SIA, as PDF files. An account, also free, is needed.",
        "Les cartes au 1:250 000 sont gratuites dans la boutique du SIA, en PDF. Il faut un compte, gratuit aussi.",
    ),
    ("SIA shop: 1:250 000 charts", "Boutique du SIA : cartes au 1:250 000"),
    ("Where to find site files", "Où trouver des fichiers de terrains"),
    (
        "For France: FR-WPT-National-XCSoar.cup. For the Alps, add guide_aires_securite.cup, the safety guide. \
         Elsewhere, openAIP also has the airfields of each country, as de_apt.cup for Germany, but not the fields.",
        "Pour la France : FR-WPT-National-XCSoar.cup. Pour les Alpes, ajoutez guide_aires_securite.cup, le guide des \
         aires de sécurité. Ailleurs, openAIP a aussi les aérodromes de chaque pays, comme de_apt.cup pour \
         l'Allemagne, mais pas les champs.",
    ),
    ("XCSoar: sites by country", "XCSoar : terrains par pays"),
    ("planeur.net: fields in the Alps", "planeur.net : champs des Alpes"),
    ("Where to find the terrain", "Où trouver le relief"),
    (
        "For France: FRA_FULL_HighRes.xcm. Prefer the HighRes files: the others are too low on sharp ridges.",
        "Pour la France : FRA_FULL_HighRes.xcm. Préférez les fichiers HighRes : les autres sont trop bas sur les \
         crêtes étroites.",
    ),
    ("XCSoar: maps by region", "XCSoar : cartes par région"),
    ("Where to find the airspace", "Où trouver les espaces aériens"),
    (
        "For France: france.txt, made for gliders. Elsewhere, openAIP: the file of the country in OpenAIR Version 2, \
         as de_asp_v2.txt for Germany. If the browser shows text, save that page. Take the latest file each time.",
        "Pour la France : france.txt, fait pour les planeurs. Ailleurs, openAIP : le fichier du pays en OpenAIR \
         Version 2, comme de_asp_v2.txt pour l'Allemagne. Si le navigateur affiche du texte, enregistrez cette page. \
         Prenez chaque fois le dernier fichier.",
    ),
    ("openAIP: every country", "openAIP : tous les pays"),
    (
        "{file}: this version of openAIP's file hides what some zones are, take the one in _asp_v2.txt",
        "{file} : cette version du fichier d'openAIP cache la nature de certaines zones, prenez celle en _asp_v2.txt",
    ),
    ("planeur.net: airspace", "planeur.net : espaces aériens"),
    ("Download the files of an area…", "Télécharger les fichiers d'une région…"),
    ("Files of an area", "Fichiers d'une région"),
    ("Choose an area…", "Choisir une région…"),
    ("Reading the list of areas…", "Lecture de la liste des régions…"),
    ("Downloading file {file} of {files}: {done} MB", "Fichier {file} sur {files} : {done} Mo"),
    ("Cancel the download", "Annuler le téléchargement"),
    ("Files added: {area}", "Fichiers ajoutés : {area}"),
    (
        "The sites, terrain and airspace, from XCSoar, planeur.net and openAIP (CC BY-NC 4.0). Not the chart.",
        "Les terrains, le relief et les espaces aériens, de XCSoar, planeur.net et openAIP (CC BY-NC 4.0). Pas la \
         carte.",
    ),
    (
        "the list of areas cannot be read, add the files one by one",
        "la liste des régions n'est pas lisible, ajoutez les fichiers un par un",
    ),
    ("{address} could not be downloaded: {reason}", "{address} n'a pas pu être téléchargé : {reason}"),
    ("Needed", "Nécessaire"),
    ("Optional", "Facultatif"),
    ("Paper", "Papier"),
    ("Glide ratios", "Finesses"),
    ("A circle every", "Un cercle tous les"),
    ("Other", "Autre"),
    ("Up to", "Jusqu'à"),
    ("Safety margins", "Marges de sécurité"),
    ("Above the field", "Au-dessus du terrain"),
    ("Above the terrain", "Au-dessus du relief"),
    ("Separate", "Séparés"),
    ("They stop at equal altitude.", "Ils s'arrêtent à égale altitude."),
    (
        "Add an airspace file to stop the circles where the glide would enter a zone.",
        "Ajoutez un fichier d'espaces aériens pour arrêter les cercles là où le vol entrerait dans une zone.",
    ),
    ("The glide may cross", "Le vol peut traverser"),
    ("Circles stop where it would enter anything else.", "Les cercles s'arrêtent là où il entrerait dans autre chose."),
    ("Pressure (QNH)", "Pression (QNH)"),
    ("Gliding", "Vol à voile"),
    ("Grass", "Herbe"),
    ("Paved", "Dur"),
    ("Outlanding", "Champs"),
    ("Find a site on the map", "Chercher un terrain sur la carte"),
    ("elevation?", "altitude ?"),
    ("no circles", "sans cercles"),
    ("Zoom out", "Réduire"),
    ("Fit", "Ajuster"),
    ("Zoom in", "Agrandir"),
    ("No map yet", "Pas encore de carte"),
    ("Map up to date", "Carte à jour"),
    ("Remarks: {count}", "Remarques : {count}"),
    ("Sites without circles: {count}", "Terrains sans cercles : {count}"),
    (
        "Sites without circles: {count}, other remarks: {others}",
        "Terrains sans cercles : {count}, autres remarques : {others}",
    ),
    ("Sites without circles", "Terrains sans cercles"),
    ("Other remarks", "Autres remarques"),
    ("Add a zone…", "Ajouter une zone…"),
    (
        "Not with an airspace file: a part of the area could be in a blocked zone.",
        "Pas avec un fichier d'espaces aériens : une partie de la zone pourrait être non autorisée.",
    ),
];
