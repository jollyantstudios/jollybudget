# Fonts

The desktop app carries its own fonts, so every language looks the same on macOS, Windows and Linux.
`scripts/build-fonts.py` makes all of them. **Run it again after adding or changing translations**: the
Chinese, Japanese and Korean fonts hold only common characters and the ones our translations use, and
the test `bundled_fonts_draw_every_translation` fails if one is missing. Rarer characters in a name or
memo come from the computer's own fonts.

## OB Sans

The main typeface, for Latin, Greek, Cyrillic and Vietnamese. YNAB 4 uses Myriad Pro, which is not
free; OB Sans is a close open alternative.

OB Sans is a Modified Version of **Source Sans 3** by Adobe (© Adobe, with Reserved Font Name
"Source"), licensed under the SIL Open Font License 1.1 (`OFL.txt`). It was made by fixing the variable
font's weight axis at 400 (Regular), 600 (Semibold) and Italic 400 with fontTools' `varLib.instancer`,
subsetting it, and renaming the family, as the licence requires of modified versions.

## Noto Sans

Subsets of **Noto Sans** cover the other scripts: Arabic, Hebrew, Devanagari, Bengali, Gurmukhi and
Thai in Regular and Semibold, and Simplified Chinese, Traditional Chinese, Japanese and Korean in
Regular. They are licensed under the same Open Font License.
