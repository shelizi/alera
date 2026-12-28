"""Cuts the fonts of the web client down to what it draws.

Run it again after using a Lucide icon that `test/web_fonts_test.dart` reports
as missing, or after updating one of the fonts:

    pip install fonttools
    python web_app/tool/subset_fonts.py --lucide <package> [--iosevka <folder>]

`--lucide` is the folder of the lucide_icons_flutter package in the pub cache.
`--iosevka` is a folder with IosevkaTerm-Regular.ttf and IosevkaTerm-Bold.ttf of
https://github.com/be5invis/Iosevka/releases (PkgTTF-IosevkaTerm). The text
fonts are only written again with it, since they do not depend on the sources.
"""

import argparse
import base64
import re
import textwrap
from io import BytesIO
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

ROOT = Path(__file__).resolve().parents[2]
FONTS = ROOT / "web_app/assets/fonts"
BASIC = ROOT / "web_app/lib/src/app/fonts/basic_terminal_font.dart"

LATIN = "0020-024F,02B0-036F,1E00-1EFF,2000-20BF,2100-22FF,2300-23FF,2460-24FF,FFFD"
TERMINAL = LATIN + ",0250-02AF,0370-04FF,2500-28FF,2900-297F,2B00-2BFF,E0A0-E0D7,1FB00-1FBFF"
BASICS = "0020-007E,00A0-00FF,2010-2026,2190-2193,25CF,276F,2713,FFFD"


def codepoints(ranges):
    found = set()
    for part in ranges.split(","):
        first, _, last = part.partition("-")
        found.update(range(int(first, 16), int(last or first, 16) + 1))
    return found


def cut(font, wanted, features=()):
    options = subset.Options()
    options.hinting = False
    options.layout_features = list(features)
    options.name_IDs = ["*"]
    options.notdef_outline = True
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=wanted)
    cutter.subset(font)
    return font


def lucide(package):
    used = set()
    for folder in ("web_app/lib", "packages", "mobile/lib"):
        for source in (ROOT / folder).rglob("*.dart"):
            used.update(re.findall(r"LucideIcons\.(\w+)", source.read_text("utf8")))
    declared = dict(
        re.findall(
            r"IconData (\w+) = const IconData\((\d+)",
            (package / "lib/lucide_icons.dart").read_text("utf8"),
        )
    )
    wanted = {int(declared[name]) for name in used if name in declared}
    font = cut(TTFont(package / "assets/lucide.ttf"), wanted)
    font.save(FONTS / "Lucide-Used.ttf")


def text_fonts(iosevka):
    inter = TTFont(ROOT / "mobile/assets/fonts/Inter-Variable.ttf")
    pinned = BytesIO()
    instancer.instantiateVariableFont(inter, {"opsz": 14}).save(pinned)
    inter = TTFont(pinned)
    features = ("kern", "mark", "mkmk", "ccmp", "calt", "tnum")
    cut(inter, codepoints(LATIN), features).save(FONTS / "Inter-Latin.ttf")
    for face in ("Regular", "Bold"):
        source = iosevka / f"IosevkaTerm-{face}.ttf"
        cut(TTFont(source), codepoints(TERMINAL), ("ccmp", "mark", "mkmk")).save(
            FONTS / f"IosevkaTerm-{face}.ttf"
        )
    basic = BytesIO()
    cut(TTFont(iosevka / "IosevkaTerm-Regular.ttf"), codepoints(BASICS)).save(basic)
    encoded = textwrap.wrap(base64.b64encode(basic.getvalue()).decode(), 4000)
    BASIC.write_text(
        "// Written by tool/subset_fonts.py from Iosevka Term. The license is in\n"
        "// assets/fonts/IosevkaTerm-OFL.md.\n\n"
        "/// Letters, digits and punctuation of the terminal font. They are part of\n"
        "/// the program, so a terminal keeps its columns while no font arrives.\n"
        "const basicTerminalFont =\n"
        + "\n".join(f"    '{line}'" for line in encoded)
        + ";\n",
        "utf8",
        newline="\n",
    )


arguments = argparse.ArgumentParser()
arguments.add_argument("--lucide", type=Path, required=True)
arguments.add_argument("--iosevka", type=Path)
chosen = arguments.parse_args()
lucide(chosen.lucide)
if chosen.iosevka:
    text_fonts(chosen.iosevka)
