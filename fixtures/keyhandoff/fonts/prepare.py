"""Export static weight instances for GPUI 0.2.2's Linux font matcher."""

import argparse
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("keyhandoff", type=Path)
args = parser.parse_args()
packages = args.keyhandoff / "node_modules/@fontsource-variable"
destination = Path(__file__).resolve().parent
for family, weights in (("geist", (400, 500, 600)), ("geist-mono", (400, 500))):
    path = packages / f"{family}/files/{family}-latin-wght-normal.woff2"
    for weight in weights:
        with TTFont(path, recalcTimestamp=False) as variable:
            face = instantiateVariableFont(
                variable, {"wght": weight}, updateFontNames=True, static=True,
            )
            face.save(destination / f"{family}-{weight}.woff2")
