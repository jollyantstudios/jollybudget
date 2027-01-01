"""Package the desktop translation catalogs for the Flutter app."""

import argparse
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1]
desktop = root / "crates/ob-desktop/src"
shared = root / "localization"
catalogs = {
    path.stem: dict(line.split("\t", 1) for line in path.read_text().splitlines())
    for path in sorted(desktop.glob("*.tsv"))
}
mobile_codes = "es fr de pt zh ru id ar ur ja tr ko vi".split()
for line in (root / "mobile/assets/mobile_labels.tsv").read_text().splitlines():
    key, values = line.split("\t", 1)
    for code, value in zip(mobile_codes, values.split("|"), strict=True):
        catalogs[code][key] = value
for code, catalog in catalogs.items():
    path = root / f"mobile/assets/{code}.tsv"
    if path.is_file():
        catalog.update(line.split("\t", 1) for line in path.read_text().splitlines())
settings_keys = (
    "Use your device screen lock or biometrics to reopen Jolly Budget.",
    "Cloud sync for this budget",
    "Linked budget",
    "Pull changes",
    "Push changes",
    "Push saves a recovery copy of your budget and queued transactions.",
    "Import a budget from this provider to pull its changes.",
)
for line in (root / "mobile/assets/sync_settings_labels.tsv").read_text().splitlines():
    code, values = line.split("\t", 1)
    catalogs[code].update(zip(settings_keys, values.split("|"), strict=True))
standard = dict(
    line.split("\t", 1)
    for line in (shared / "standard-categories.tsv").read_text().splitlines()
)
language_names = {}
for line in (shared / "language-names.tsv").read_text().splitlines():
    target, current, label = line.split("\t", 2)
    language_names.setdefault(target, {})[current] = label

path = root / "mobile/assets/localizations.json"
generated = json.dumps(
    {"catalogs": catalogs, "standardCategories": standard, "languageNames": language_names},
    ensure_ascii=False, separators=(",", ":"), sort_keys=True,
) + "\n"

categories_path = root / "mobile/assets/new_budget_categories.json"
categories = (root / "crates/ob-app/src/new_budget_categories.json").read_bytes()

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check", action="store_true", help="Verify the generated asset is current")
if parser.parse_args().check:
    if (not path.is_file() or path.read_bytes() != generated.encode()
            or not categories_path.is_file() or categories_path.read_bytes() != categories):
        parser.exit(1, "Mobile localizations are stale. Run scripts/generate_mobile_localizations.py.\n")
else:
    path.write_bytes(generated.encode())
    categories_path.write_bytes(categories)
