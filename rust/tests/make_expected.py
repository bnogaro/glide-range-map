"""Write what the Python version draws for each scenario: every text and every long line, with their positions.

Usage, from the repository's folder: uv run python rust/tests/make_expected.py FOLDER_OF_PDFS
The folder holds the PDF of each scenario and answers.json, from the reference kit.
"""

import json
import math
import sys
from pathlib import Path

import pikepdf

LONG_LINE = 6
Matrix = pikepdf.Matrix


def drawn(path: Path) -> dict[str, list[list[object]]]:
    """Texts as [text, x, y, degrees], and lines as [number of points, first x, y, last x, y], in points."""
    texts: list[list[object]] = []
    lines: list[list[object]] = []
    with pikepdf.open(path) as pdf:
        stack: list[Matrix] = []
        place, text_place = Matrix(), Matrix()
        points: list[tuple[float, float]] = []
        for operands, operator in pikepdf.parse_content_stream(pdf.pages[0]):
            name = str(operator)
            if name == "q":
                stack.append(place)
            elif name == "Q":
                place = stack.pop()
            elif name == "cm":
                place = Matrix(*(float(value) for value in operands)) @ place
            elif name == "Tm":
                text_place = Matrix(*(float(value) for value in operands)) @ place
            elif name == "Tj":
                text = bytes(operands[0]).decode("cp1252")
                degrees = math.degrees(math.atan2(text_place.b, text_place.a))
                texts.append([text, *(round(value, 2) for value in (text_place.e, text_place.f, degrees))])
            elif name == "m":
                points = [(float(operands[0]), float(operands[1]))]
            elif name == "l":
                points.append((float(operands[0]), float(operands[1])))
            elif name in {"S", "s"} and len(points) >= LONG_LINE:
                ends = (*points[0], *points[-1])
                lines.append([len(points), *(round(value, 2) for value in ends)])
    return {"texts": texts, "lines": lines}


def main() -> None:
    """Read the folder and write one file."""
    folder = Path(sys.argv[1])
    answers = json.loads((folder / "answers.json").read_text(encoding="utf-8"))
    expected = {name: {**answer, **drawn(folder / f"{name}.pdf")} for name, answer in answers.items()}
    rows = (f"{json.dumps(name)}: {json.dumps(value, ensure_ascii=False)}" for name, value in expected.items())
    output = Path(__file__).parent / "expected" / "maps.json"
    output.write_text("{\n" + ",\n".join(rows) + "\n}\n", encoding="utf-8")


if __name__ == "__main__":
    main()
