#!/usr/bin/env python3
"""Sets the next version of Jolly Budget's desktop app, mobile app and command-line tool.

    scripts/bump-version.py              asks for each one, with the next version filled in:
                                         Enter accepts it, "-" leaves that product alone
    scripts/bump-version.py --yes        takes every suggestion without asking
    scripts/bump-version.py --mobile 0.18.0 --desktop 0.2.0
                                         sets only the products named

The suggestion is the next patch version. A version that has no release tag yet is suggested as
it is. The mobile build number, which the app stores need to grow, goes up with the version. This
changes Cargo.toml, crates/ob-cli/Cargo.toml, Cargo.lock and mobile/pubspec.yaml. It doesn't
commit or tag: it prints the commands for that.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO = ROOT / "Cargo.toml"
CLI = ROOT / "crates/ob-cli/Cargo.toml"
LOCK = ROOT / "Cargo.lock"
PUBSPEC = ROOT / "mobile/pubspec.yaml"
NAMES = {"desktop": "Desktop", "mobile": "Mobile", "cli": "Command line"}
CARGO_VERSION = re.compile(r'^version = "([^"]+)"', re.M)
PUBSPEC_VERSION = re.compile(r"^version: ([0-9.]+)\+([0-9]+)$", re.M)


def parts(version):
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}", version):
        raise ValueError(f"{version} is not a version like 1.2.3.")
    return tuple(int(part) for part in version.split("."))


def replace(text, pattern, value, where):
    changed, count = pattern.subn(lambda _: value, text, count=1)
    if count != 1:
        sys.exit(f"Could not find the version in {where}.")
    return changed


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    for product in NAMES:
        parser.add_argument(f"--{product}", metavar="VERSION")
    parser.add_argument("--build", type=int, metavar="NUMBER", help="with --mobile: its build number")
    parser.add_argument("--yes", action="store_true", help="take the suggestions")
    options = parser.parse_args()
    if options.build is not None and not options.mobile:
        parser.error("--build goes with --mobile.")

    tags = set(
        subprocess.run(
            ["git", "tag"], cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True
        ).stdout.split()
    )
    text = {path: path.read_text() for path in (CARGO, CLI, LOCK, PUBSPEC)}
    mobile, build = PUBSPEC_VERSION.search(text[PUBSPEC]).groups()
    build = int(build)
    current = {
        "desktop": CARGO_VERSION.search(text[CARGO])[1],
        "mobile": mobile,
        "cli": CARGO_VERSION.search(text[CLI])[1],
    }

    def released(product, version):
        return f"{product}-v{version}" in tags

    def problem(product, version):
        try:
            if parts(version) < parts(current[product]):
                return f"{version} is older than {current[product]}."
        except ValueError as error:
            return str(error)
        if released(product, version):
            return f"{product}-v{version} is already tagged."
        return None

    named = {product: getattr(options, product) for product in NAMES}
    chosen = {}
    for product, name in NAMES.items():
        old = current[product]
        if any(named.values()):
            if not named[product]:
                continue
            version = named[product]
        else:
            major, minor, patch = parts(old)
            version = f"{major}.{minor}.{patch + 1}" if released(product, old) else old
            while not options.yes:
                answer = input(f"{name}, now {old}. Next version [{version}]: ").strip()
                if answer == "-":
                    version = None
                elif answer and problem(product, answer):
                    print(f"  {problem(product, answer)}")
                    continue
                else:
                    version = answer or version
                break
        if version is None:
            continue
        if wrong := problem(product, version):
            sys.exit(wrong)
        chosen[product] = version

    next_build = build
    if "mobile" in chosen:
        next_build = build + (chosen["mobile"] != mobile)
        if options.build is not None:
            next_build = options.build
        elif not options.yes and not any(named.values()):
            while True:
                answer = input(f"Mobile build number, now {build} [{next_build}]: ").strip()
                if not answer or answer.isdigit() and int(answer) >= build:
                    next_build = int(answer or next_build)
                    break
                print(f"  Enter a number from {build}.")
        if next_build < build:
            sys.exit(f"The build number can't go down from {build}.")

    # Every crate but the command line shares the desktop version.
    lock = text[LOCK]
    for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        product = "cli" if manifest == CLI else "desktop"
        if product in chosen:
            crate = manifest.parent.name
            entry = re.compile(rf'^name = "{re.escape(crate)}"\nversion = "[^"]+"', re.M)
            lock = replace(
                lock, entry, f'name = "{crate}"\nversion = "{chosen[product]}"', f"Cargo.lock ({crate})"
            )
    updated = {**text, LOCK: lock}
    for product, path in (("desktop", CARGO), ("cli", CLI)):
        if product in chosen:
            updated[path] = replace(
                text[path], CARGO_VERSION, f'version = "{chosen[product]}"', path.name
            )
    if "mobile" in chosen:
        updated[PUBSPEC] = replace(
            text[PUBSPEC], PUBSPEC_VERSION, f"version: {chosen['mobile']}+{next_build}", "pubspec.yaml"
        )
    changed = [path for path in updated if updated[path] != text[path]]
    for path in changed:
        path.write_text(updated[path])

    if not chosen:
        print("Nothing changed.")
        return
    print()
    for product, version in chosen.items():
        line = f"{NAMES[product]}: {current[product]} -> {version}"
        if product == "mobile":
            line += f", build {build} -> {next_build}"
        print(line)
    if not changed:
        print("The files already have these versions.")
    names = [f"{product}-v{version}" for product, version in chosen.items()]
    print("\nWhen everything for the release is in, commit and tag it:\n")
    print("  git add -A")
    print(f'  git commit -m "Release {", ".join(names)}"')
    print("".join(f"  git tag {name}\n" for name in names), end="")
    print(f"  git push origin HEAD {' '.join(names)}")


if __name__ == "__main__":
    try:
        main()
    except (KeyboardInterrupt, EOFError):
        sys.exit("\nNothing changed.")
