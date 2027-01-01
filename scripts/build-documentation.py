"""Build and validate an offline HTML help bundle using Pandoc."""

import argparse
import base64
import json
import mimetypes
from html.parser import HTMLParser
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory
from urllib.parse import unquote, urlsplit
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1] / "documentation"
THEME = ROOT / "build"


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.ids = set()
        self.references = []
        self.feed(path.read_text(encoding="utf-8"))

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            self.ids.add(attrs["id"])
        attribute = {"a": "href", "img": "src", "link": "href"}.get(tag)
        if attribute in attrs:
            self.references.append((tag, attrs[attribute]))
        if tag == "img" and not attrs.get("alt", "").strip():
            raise ValueError("A help image is missing alt text")


def validate(bundle):
    pages = {path: Page(path) for path in bundle.rglob("*.html")}
    for source, page in pages.items():
        for tag, reference in page.references:
            url = urlsplit(reference)
            if url.scheme in {"https", "http", "mailto"} and tag == "a" and url.scheme:
                continue
            if url.scheme or url.netloc or url.path.startswith("/"):
                raise ValueError(f"{source.name}: expected a relative URL: {reference}")
            target = (source.parent / unquote(url.path)).resolve() if url.path else source
            if not target.is_relative_to(bundle) or not target.is_file():
                raise ValueError(f"{source.name}: missing local target: {reference}")
            if target in pages and url.fragment and unquote(url.fragment) not in pages[target].ids:
                raise ValueError(f"{source.name}: missing section: {reference}")
    return len(pages)


def no_highlight(pandoc):
    """Pandoc 3.8 renamed --no-highlight; Ubuntu's older Pandoc only knows the old name."""
    first = subprocess.run([pandoc, "--version"], capture_output=True, text=True).stdout
    version = tuple(int(part) for part in first.split()[1].split(".")[:2] if part.isdigit())
    return "--syntax-highlighting=none" if version >= (3, 8) else "--no-highlight"


def build(bundle, locale, version, pandoc):
    source = ROOT / locale
    destination = bundle / locale
    assets = ROOT / "assets"
    if assets.is_dir():
        shutil.copytree(assets, bundle / "assets")
    shutil.copyfile(THEME / "help.css", bundle / "help.css")
    highlight = no_highlight(pandoc)
    for path in sorted(source.rglob("*.md")):
        relative = path.relative_to(source)
        filename = "index.html" if path.name == "README.md" else path.with_suffix(".html").name
        output = destination / relative.with_name(filename)
        output.parent.mkdir(parents=True, exist_ok=True)
        title = path.read_text(encoding="utf-8").splitlines()[0].removeprefix("# ").strip()
        subprocess.run(
            [
                pandoc, "--from=gfm+attributes-raw_html", "--to=html5", highlight,
                f"--template={THEME / 'page.html'}", f"--lua-filter={THEME / 'links.lua'}",
                f"--metadata=lang:{locale}", f"--metadata=pagetitle:{title}",
                f"--variable=stylesheet:{os.path.relpath(bundle / 'help.css', output.parent)}",
                f"--variable=guidehome:{os.path.relpath(destination / 'index.html', output.parent)}",
                f"--variable=release:{version}", f"--output={output}", str(path),
            ],
            check=True,
        )
    cli = source / "command-line" / "jolly-budget.md"
    if cli.is_file():
        subprocess.run(
            [pandoc, "--from=gfm", "--to=plain", "--wrap=none",
             f"--output={destination / 'command-line' / 'jolly-budget.txt'}", str(cli)],
            check=True,
        )


def write_mobile(bundle, output, locale):
    stylesheet = (bundle / "help.css").read_text(encoding="utf-8")
    pages = {}
    for path in sorted((bundle / locale).rglob("*.html")):
        html = path.read_text(encoding="utf-8")
        policy = "default-src 'none'; img-src data:; style-src 'unsafe-inline'"
        html = html.replace("<head>", f'<head>\n  <meta http-equiv="Content-Security-Policy" content="{policy}">', 1)
        html = re.sub(r'<link rel="stylesheet" href="[^"]+">', lambda _: f"<style>{stylesheet}</style>", html)

        def embed_image(match):
            img = (path.parent / unquote(match[1])).resolve()
            media_type, _ = mimetypes.guess_type(img.name)
            encoded = base64.b64encode(img.read_bytes()).decode("ascii")
            return f'src="data:{media_type};base64,{encoded}"'

        html = re.sub(r'src="([^"]+)"', embed_image, html)
        pages[path.relative_to(bundle).as_posix()] = html
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent) as temporary:
        staging = Path(temporary) / "help.json"
        staging.write_text(json.dumps(pages, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
        staging.replace(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="New directory for the help bundle")
    parser.add_argument("--locale", default="en")
    parser.add_argument("--version", required=True, help="Release tag or development version")
    parser.add_argument("--mobile-asset", type=Path, help="Also write the Flutter offline help asset")
    parser.add_argument("--archive", type=Path, help="Also write a ZIP containing the portable help directory")
    args = parser.parse_args()
    if not re.fullmatch(r"[a-z]{2,3}(?:-[A-Za-z0-9]{2,8})*", args.locale):
        parser.error("invalid locale")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9.+_-]*", args.version):
        parser.error("invalid version")
    if not (ROOT / args.locale / "README.md").is_file():
        parser.error(f"no guide for locale {args.locale}")
    output = args.destination.resolve()
    if output.exists():
        parser.error("destination already exists")
    pandoc = shutil.which("pandoc")
    if pandoc is None:
        parser.error("Pandoc is required to build the help")
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent) as temporary:
        bundle = Path(temporary).resolve() / "help"
        bundle.mkdir()
        build(bundle, args.locale, args.version, pandoc)
        count = validate(bundle)
        if args.mobile_asset:
            write_mobile(bundle, args.mobile_asset, args.locale)
        if args.archive:
            args.archive.parent.mkdir(parents=True, exist_ok=True)
            with TemporaryDirectory(dir=args.archive.parent) as staging:
                temporary_archive = Path(staging) / "help.zip"
                with ZipFile(temporary_archive, "w", ZIP_DEFLATED) as archive:
                    for path in sorted(bundle.rglob("*")):
                        if path.is_file():
                            archive.write(path, path.relative_to(bundle).as_posix())
                temporary_archive.replace(args.archive)
        bundle.rename(output)
    print(f"Built {count} help pages at {output / args.locale / 'index.html'}")


if __name__ == "__main__":
    main()
