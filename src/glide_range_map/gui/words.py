"""The interface in French, keyed by its English."""

from glide_range_map.messages import Message

FRENCH = {
    # Page
    "Glide range map": "Carte de finesse",
    "Files": "Fichiers",
    "Add site files (CUP or CUPX)": "Ajouter des fichiers de terrains (CUP ou CUPX)",
    "Choose the chart (PDF)": "Choisir la carte (PDF)",
    "Chart: {name}": "Carte : {name}",
    "Remove {name}": "Retirer {name}",
    "Map": "Carte",
    "Centre on a site": "Centrer sur un terrain",
    "Or click on the map to centre it there.": "Ou cliquez sur la carte pour la centrer à cet endroit.",
    "Paper": "Papier",
    "Landscape": "Paysage",
    "Portrait": "Portrait",
    "Scale": "Échelle",
    "Circles": "Cercles",
    "Every": "Tous les",
    "Chosen radii": "Rayons choisis",
    "Radii in km, Enter after each": "Rayons en km, Entrée après chacun",
    "Largest circle (km)": "Plus grand cercle (km)",
    "Glide ratio {number}": "Finesse {number}",
    "Margin above the field (m)": "Marge au-dessus du terrain (m)",
    "Metres": "Mètres",
    "Feet": "Pieds",
    "Circles of neighbouring sites": "Cercles des terrains voisins",
    "Overlap": "Superposés",
    "Stop at equal altitude": "Arrêtés à égale altitude",
    "Altitude for the whole area": "Altitude pour toute la zone",
    "Sites": "Terrains",
    "Grass airfields": "Aérodromes en herbe",
    "Outlanding fields": "Champs vachables",
    "Gliding airfields": "Terrains de vol à voile",
    "Paved airfields": "Aérodromes en dur",
    "{shown} of {total} sites on the map are drawn": "Terrains dessinés : {shown} sur {total} dans la carte",
    "Select all": "Tous",
    "Select none": "Aucun",
    "Elevation (m)": "Altitude (m)",
    "Download the PDF": "Télécharger le PDF",
    "Print it at 100%, without fitting it to the page.": "Imprimez-le à 100 %, sans l'ajuster à la page.",
    "Save the settings": "Enregistrer les réglages",
    "Open settings": "Ouvrir des réglages",
    "Drawing the map…": "Dessin de la carte…",
    "Add a chart and a site file to see the map.": "Ajoutez une carte et un fichier de terrains pour voir le résultat.",
    # Problems
    "{file}: lines that could not be read: {count}": "{file} : lignes illisibles : {count}",
    "{file}: no landing site found": "{file} : aucun terrain trouvé",
    "{file}: not a CUP or CUPX file": "{file} : ce n'est pas un fichier CUP ou CUPX",
    "{file}: this file is missing, add it again": "{file} : ce fichier manque, ajoutez-le à nouveau",
    "this is not a settings file": "ce n'est pas un fichier de réglages",
    "a circle cannot be larger than {largest} km": "un cercle ne peut pas dépasser {largest} km",
    "the margin is missing": "il manque la marge",
    "every radius must be a number": "chaque rayon doit être un nombre",
    "{file}: this chart or edition has not been positioned yet (known: {known})": (
        "{file} : cette carte ou cette édition n'est pas encore positionnée (connues : {known})"
    ),
    "at least one {label} is needed": "il faut au moins une valeur : {label}",
    "every {label} must be above zero": "chaque valeur doit être supérieure à zéro : {label}",
    "circle radius": "rayon de cercle",
    "glide ratio": "finesse",
    "the margin cannot be negative": "la marge ne peut pas être négative",
    "the spacing must be above zero and within the largest circle": (
        "l'espacement doit être supérieur à zéro et ne pas dépasser le plus grand cercle"
    ),
    "{file}: missing columns {columns}": "{file} : colonnes manquantes : {columns}",
    "{file}: not a valid CUPX file": "{file} : fichier CUPX invalide",
    "{file}: no POINTS.CUP inside": "{file} : ne contient pas POINTS.CUP",
    "{site}: elevations differ by {difference:.0f} m, using the higher one": (
        "{site} : les altitudes diffèrent de {difference:.0f} m, la plus haute est utilisée"
    ),
    "the chart does not cover the whole map: part of it is blank": (
        "la carte ne couvre pas toute la feuille : une partie reste blanche"
    ),
    "{site}: elevation unknown, no circles": "{site} : altitude inconnue, pas de cercles",
    "{site}: no room for the altitudes on the {radius:g} km circle": (
        "{site} : pas de place pour les altitudes sur le cercle de {radius:g} km"
    ),
    "{site}: no circles, because sites nearby need less altitude everywhere": (
        "{site} : pas de cercles, car des terrains voisins demandent moins d'altitude partout"
    ),
    "{site}: no room for its name, which may cover another label": (
        "{site} : pas de place pour son nom, qui peut cacher un autre texte"
    ),
}


def translate(text: str, language: str, **values: object) -> str:
    """Text of the interface in the chosen language. A message brings its own values."""
    template = text
    if isinstance(text, Message):
        template, values = text.template, text.values
    if language == "fr":
        template = FRENCH.get(template, template)
    said = {name: translate(v, language) if isinstance(v, Message) else v for name, v in values.items()}
    return template.format(**said)
