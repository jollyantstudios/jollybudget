# Language, formatting and appearance

Jolly Budget uses your device’s language by default. Choose a different display language when you want menus and app messages in another language. Budget formatting controls how amounts and dates appear. Account names, custom category names, payees and memos remain part of the budget.

Jolly Budget is available in the same languages on computers, phones and tablets: Afrikaans, Arabic, Bengali, Bulgarian, Catalan, Chinese (Simplified and Traditional), Croatian, Czech, Danish, Dutch, English, Estonian, Filipino, Finnish, French, Galician, German, Greek, Hebrew, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean, Latvian, Lithuanian, Malay, Norwegian, Persian, Polish, Portuguese (Brazil and Portugal), Punjabi, Romanian, Russian, Serbian, Slovak, Slovenian, Spanish, Swedish, Thai, Turkish, Ukrainian, Urdu and Vietnamese. This guide is in English.

## Desktop

- Use **File → Budget Properties…** to review the budget’s currency, number format, date format, time format and language. Check the preview before saving.
- Use the **Appearance** menu to change how Jolly Budget looks on this computer:
  - **Light**, **Dark** or **High Contrast**.
  - An accent color: **Blue**, **Forest**, **Plum**, **Orange**, **Rose**, **Gold**, **Turquoise**, **Indigo** or **Graphite**. Graphite has almost no color at all. Choose **Custom accent…** to enter your own six-digit hex color.
  - **Language**, to choose a display language or return to **Use system language**.

![Desktop Budget Properties dialog showing currency, number and date formats, and computer-specific preferences.](../../assets/screenshots/en/desktop/budget-properties.png)

## Mobile

Open **Settings** to change:

- **Language**. Choose a language or **Use system language**. The setup screen also offers a language selector.
- **Appearance**. Choose one of the desktop app’s accent colors, or **Custom accent…** for your own hex color. **Light Sidebar** is Blue with a pale navigation menu.
- **Theme**. Choose **System default** to follow your device’s light or dark setting, or always use **Light** or **Dark**.
- **App lock**. Require your device’s screen lock or biometrics when reopening Jolly Budget.
- **Saved payee locations**. Remove a location that you saved for a payee.

![Android Settings showing the language, appearance, theme and app lock controls.](../../assets/screenshots/en/android/settings.png)

> **Woz says:** I switch to Dark when I balance my books after sunset. The rest of the colony is asleep, and my antennae appreciate it too.

## Accessibility {#accessibility}

The desktop app works with your computer’s screen reader, such as VoiceOver on macOS, Narrator or NVDA on Windows, and Orca on Linux. Buttons, month tabs, switches, expandable category groups, text fields and the amounts in the budget and register are announced with their names and states. **High Contrast** in the **Appearance** menu makes text and borders stand out more. Every accent color, including your own, keeps at least the contrast of the default Blue.

Use these keyboard shortcuts on desktop. On macOS, use Command instead of Ctrl.

| Shortcut | Action |
| --- | --- |
| Ctrl+B | Go to Budget |
| Ctrl+T | Go to Accounts |
| Ctrl+R | Go to Reports |
| Ctrl+Y | Go to Payee Settings |
| Ctrl+F | Search the register |
| Ctrl+O | Open a budget |
| Ctrl+S | Save a version of the budget |
| Ctrl+I | Import transactions |
| Ctrl+W | Pair with mobile over Wi-Fi |

On mobile, use your device’s own accessibility settings, such as TalkBack on Android or VoiceOver on iPhone and iPad. Choose **Settings → Theme** if you want Jolly Budget to stay light or dark regardless of the device setting.

## Command line

Run `jb-cli set-locales --help` to see how to set a budget’s formatting. Use `jb-cli new-budget --locale` to choose the starting locale when creating a package.
