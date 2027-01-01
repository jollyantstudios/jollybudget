#!/usr/bin/env python3
"""Rebuild the desktop app's fonts from their open-licensed sources.

    pip install fonttools
    python3 scripts/build-fonts.py SOURCE_DIR

SOURCE_DIR holds the variable fonts: SourceSans3VF-Upright.ttf and SourceSans3VF-Italic.ttf
(github.com/adobe-fonts/source-sans) and NotoSans{Arabic,Hebrew,Devanagari,Bengali,Gurmukhi,Thai,
SC,TC,JP,KR}.ttf (github.com/google/fonts). Run it again after adding translations that use new
Chinese, Japanese or Korean characters; the desktop tests say when that is needed.
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

root = Path(__file__).resolve().parents[1]
source = Path(sys.argv[1])
out = root / "crates/ob-desktop/assets/fonts"
text = "".join(
    p.read_text()
    for p in [*sorted((root / "crates/ob-desktop/src").glob("*.tsv")),
              root / "localization/language-names.tsv"]
)


def span(*ranges):
    return {c for a, b in ranges for c in range(a, b + 1)}


def table(codec, first, last):
    """Every character of a two-byte national character set between two lead bytes."""
    found = set()
    for lead in range(first, last + 1):
        for trail in range(0x40, 0xFF):
            try:
                found.add(ord(bytes([lead, trail]).decode(codec)))
            except (UnicodeDecodeError, TypeError):
                pass
    return found


def build(name, target, axes, wanted, rename=None, features=("*",)):
    font = TTFont(source / f"{name}.ttf")
    font = instancer.instantiateVariableFont(font, axes, inplace=True)
    options = subset.Options()
    options.layout_features = list(features)
    options.name_IDs = ["*"]
    options.hinting = False
    options.notdef_outline = True
    options.drop_tables += ["DSIG", "STAT", "vhea", "vmtx", "VORG"]
    tool = subset.Subsetter(options)
    tool.populate(unicodes=wanted & set(font.getBestCmap()))
    tool.subset(font)
    if rename:
        # The line spacing the screens were laid out with.
        hhea, os2 = font["hhea"], font["OS/2"]
        hhea.ascent, hhea.descent, hhea.lineGap = 1024, -400, 0
        os2.sTypoAscender, os2.sTypoDescender, os2.sTypoLineGap = 1024, -400, 0
        os2.usWinAscent, os2.usWinDescent = 934, 288
        for record in list(font["name"].names):
            if record.nameID in (1, 3, 4, 6, 16, 25):
                value = rename.replace(" ", "") if record.nameID in (3, 6, 25) else rename
                font["name"].setName(value, record.nameID, record.platformID,
                                     record.platEncID, record.langID)
    font.save(out / f"{target}.ttf")
    print(f"{target}: {(out / f'{target}.ttf').stat().st_size // 1024} KB")


# Latin with Vietnamese, Greek and Cyrillic, punctuation, currency and arrows.
latin = span((0x20, 0x24F), (0x250, 0x36F), (0x370, 0x3FF), (0x400, 0x52F), (0x1E00, 0x1EFF),
             (0x2000, 0x206F), (0x2070, 0x209F), (0x20A0, 0x20CF), (0x2100, 0x214F),
             (0x2190, 0x21FF), (0x2200, 0x22FF), (0x25A0, 0x25FF), (0x2600, 0x27BF), (0xFB00, 0xFB06))
build("SourceSans3VF-Upright", "OBSans-Regular", {"wght": 400}, latin, "OB Sans")
build("SourceSans3VF-Upright", "OBSans-Semibold", {"wght": 600}, latin, "OB Sans")
build("SourceSans3VF-Italic", "OBSans-Italic", {"wght": 400}, latin, "OB Sans")

for name, ranges, axes in [
    ("Arabic", ((0x600, 0x6FF), (0x750, 0x77F), (0x200C, 0x200D), (0xFDFC, 0xFDFC)), {"wdth": 100}),
    ("Hebrew", ((0x590, 0x5FF), (0xFB1D, 0xFB4F)), {"wdth": 100}),
    ("Devanagari", ((0x900, 0x97F), (0x200C, 0x200D), (0x25CC, 0x25CC)), {"wdth": 100}),
    ("Bengali", ((0x980, 0x9FF), (0x964, 0x965), (0x200C, 0x200D), (0x25CC, 0x25CC)), {"wdth": 100}),
    ("Gurmukhi", ((0xA00, 0xA7F), (0x964, 0x965), (0x200C, 0x200D), (0x25CC, 0x25CC)), {"wdth": 100}),
    ("Thai", ((0xE00, 0xE7F), (0x25CC, 0x25CC)), {"wdth": 100}),
]:
    for style, weight in (("Regular", 400), ("Semibold", 600)):
        build(f"NotoSans{name}", f"NotoSans{name}-{style}", {**axes, "wght": weight}, span(*ranges))

# The everyday characters of each national standard, plus any our own text uses. Rarer ones in
# people's own names come from the system's fonts.
symbols = span((0x3000, 0x30FF), (0xFF00, 0xFFEF))
used = {ord(c) for c in text}
hangul = span((0xAC00, 0xD7A3))
for name, wanted in [
    ("SC", {c for c in table("gb2312", 0xB0, 0xD7) if c >= 0x4E00}),
    ("TC", {c for c in table("big5", 0xA4, 0xC6) if c >= 0x4E00}),
    ("JP", {ord(bytes([0x1B, 0x24, 0x42, a, b, 0x1B, 0x28, 0x42]).decode("iso2022_jp"))
            for a in range(0x30, 0x4F) for b in range(0x21, 0x7F)
            if not (a == 0x4F and b > 0x53)}),
    ("KR", {c for c in table("euc_kr", 0xB0, 0xC8)} & hangul),
]:
    build(f"NotoSans{name}", f"NotoSans{name}-Regular", {"wght": 400}, wanted | symbols | (used - span((0, 0x2FFF))),
          features=("ccmp", "locl", "kern"))
