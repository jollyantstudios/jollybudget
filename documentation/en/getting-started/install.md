# Install or update Jolly Budget

Download the package for your device from the [Jolly Budget releases page](https://github.com/jollyantstudios/jollybudget/releases). Desktop and mobile have separate release versions, tagged `desktop-v…` and `mobile-v…`. Save a [budget backup](../sync-and-backup/backup.md) before replacing your app with a different build or moving to another device.

| Platform | Download |
| --- | --- |
| **macOS** | `Jolly-Budget-VERSION-macos-universal.dmg`, for Apple silicon and Intel Macs |
| **Windows** | The x64 `.msi` installer, or the portable `.zip` |
| **Linux** | The x86-64 `.deb` for Debian-based systems, or the `.rpm` for RPM-based systems |
| **Android** | `Jolly-Budget-VERSION-android-ABI.apk` for your phone’s processor |
| **iPhone and iPad** | A signed Apple build, when one is published for the release |

## macOS

Open the DMG and drag **Jolly Budget** to Applications. The DMG is not notarized by Apple, so macOS blocks it the first time you open it. When macOS says it cannot check the app, open **System Settings → Privacy & Security** and choose **Open Anyway**. You only need to do this once for each version. If you prefer the terminal, run:

```sh
xattr -dr com.apple.quarantine "/Applications/Jolly Budget.app"
```

To make Jolly Budget the default app for budgets, select a `.ynab4` package in Finder, choose **File → Get Info**, select **Jolly Budget** under **Open with**, then choose **Change All**.

## Windows

Run the MSI to install Jolly Budget in `Program Files\Jolly Budget` with a Start menu shortcut. Installing a newer MSI replaces the older version. For a portable copy, extract the complete ZIP and open `jb-cli.exe` from the extracted folder. Keep `jolly-budget-help.zip` beside the executable so the guide opens. Windows may warn that the publisher is unknown. Choose **More info**, check that the file came from the releases page, then choose **Run anyway**.

## Linux

Install the package with your system’s package manager so that it can add the graphics libraries Jolly Budget needs.

```sh
sudo apt install ./jolly-budget_VERSION_amd64.deb
sudo dnf install ./jolly-budget-VERSION-1.x86_64.rpm
```

Then launch **Jolly Budget** from the application menu, or run `jolly-budget-desktop`.

## Android

Choose the APK that matches your phone’s processor:

| APK | Devices |
| --- | --- |
| `arm64-v8a` | Most phones and tablets made since about 2017 |
| `armeabi-v7a` | Older 32-bit phones |
| `x86_64` | Emulators and some Chromebooks |

Open the APK on the phone and allow your browser or file manager to install unknown apps when Android asks. The `.aab` file on the releases page is for app stores and cannot be installed directly.

To update, install the newer APK over the current app. An update must be signed with the same key as the installed app. If Android refuses the update, export a backup ZIP and sync any queued transactions first. Then uninstall the old app and install the new one. Uninstalling removes the budgets saved inside the app and any unsent transactions.

## iPhone and iPad

Installation needs a build signed by Apple. If a release only has an unsigned build check, it cannot be installed as a normal app.

## Open the built-in guide

On desktop, open **Help → User Guide (English)** to read the help shipped with that copy. On Android, iPhone and iPad, open **Settings → User guide (English)** or use the same option on the initial budget setup screen.

## Command-line client

Desktop packages include Jolly Budget CLI, invoked as `jb-cli`.

- **Linux.** The DEB and RPM install `jb-cli` on your command path.
- **Windows.** `jb-cli.exe` is in the installation or portable folder. Run it from that folder or use its full path.
- **macOS.** `jb-cli` is inside the app. If Jolly Budget is in Applications, run:

```sh
"/Applications/Jolly Budget.app/Contents/MacOS/jb-cli" guide
```

To use `jb-cli` without the desktop app, download the standalone archive from a release tagged `cli-v…`: `jolly-budget-cli-VERSION-linux-x64.tar.gz`, `jolly-budget-cli-VERSION-macos-universal.tar.gz` or `jolly-budget-cli-VERSION-windows-x64.zip`. Each contains `jb-cli`, its guide and the licenses.

Use `jb-cli --version` and `jb-cli --help` to check your installation. See the [command-line guide](../command-line/jolly-budget.md) for examples.

## Licenses

Jolly Budget is free software, available under either the MIT or the Apache 2.0 license. Its font is distributed under the SIL Open Font License. Every package includes the license files.
