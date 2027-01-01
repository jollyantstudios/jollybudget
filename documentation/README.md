# Jolly Budget documentation

[Read the English user guide](en/README.md).

## Build and preview

With Python 3.9 or later and Pandoc installed, run from the repository root.

```sh
python3 scripts/build-documentation.py target/help-desktop --version desktop-v0.1.0
```

Open `target/help-desktop/en/index.html` directly in a browser. Keep the complete output directory together when moving it. The build validates local links, section references, images and image alt text. The same output directory can be hosted as a static site or copied into a release. The plain-text CLI guide is under `en/command-line/jolly-budget.txt`. For a translated tree, pass its language tag with `--locale`. Choose a new destination on each build. CI checks the English build and attaches it as a downloadable artifact.

## Offline app help

A local Cargo build embeds the guide when Python and Pandoc are available. For a desktop installer or portable package, generate the archive before packaging.

```sh
python3 scripts/build-documentation.py target/help-desktop --version desktop-v0.1.0 --archive target/jolly-budget-help.zip
```

Use the version you are packaging. Desktop release jobs generate that archive before packaging it. In the app, open **Help → User Guide (English)**. The guide opens as local files in the default browser.

The Flutter app includes a generated English guide. Regenerate it after editing the source guides or screenshots.

```sh
python3 scripts/build-documentation.py target/help-mobile --version mobile-v0.17.0 --mobile-asset mobile/assets/help.json
```

Android and iOS release jobs regenerate the asset from their release revision. On mobile, open **Settings → User guide (English)** or choose it from the initial budget setup screen. The packaged CLI includes the guide through `jb-cli guide`. Desktop distributions install the CLI alongside Jolly Budget. On macOS it is inside `Jolly Budget.app/Contents/MacOS/jb-cli`.

## Versioned website

The **Versioned help website** workflow builds a preview artifact by default. It builds versioned guides from published desktop and mobile release tags that contain the documentation build script. Its manual publishing option targets the repository’s GitHub Pages site once GitHub Actions is configured as the Pages source. A versioned release guide comes from that release’s source tree.

See the [documentation roadmap](ROADMAP.md) for what is ready and what still needs verification.

## Publishing and translation

English Markdown is the source for both the website and offline help. The directory under each language uses the same topic paths. For example, `sync-and-backup/wifi.md` identifies the same topic in every language. Keep filenames and explicit section IDs stable. Use relative links and local images in all guides. Translate the prose, titles, link text and image descriptions. The **Woz says** notes are part of the guide’s voice, so translate them too, keeping them short and in a quote block. Keep command names, options, provider names and filenames as they appear in the product. Use the translated app for menu labels.

Build the website and offline help from the source revision for the app release. Desktop and mobile releases have independent version numbers. A published version should name its product and release, and describe any older behavior only when verified for that version. Copy the screenshot tree into the help output and render Markdown links as local HTML links. Package fonts, styles and screenshots with the app help. For the CLI, the same reference can be distributed as text or a man page, with `jb-cli --help` providing the installed version's command list. The website workflow and app packaging use the same Markdown source.

See the [screenshot capture plan](screenshots.md) for asset paths, accessibility and capture requirements.
