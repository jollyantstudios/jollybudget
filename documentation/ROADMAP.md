# Documentation roadmap

The estimate below counts ten milestones equally. Translations are a follow-on effort because the target languages and review process for documentation have yet to be set.

- [x] Establish English guide navigation and topic paths.
- [x] Write and check first-pass guides for desktop, Android, iPhone, iPad and CLI.
- [x] Define release, translation and screenshot conventions.
- [x] Build and validate static HTML that works offline.
- [x] Produce plain-text CLI help and check the documentation build in CI.
- [ ] Capture and review the English screenshot set across desktop, Android, iPhone and tablet. macOS captures cover the budget, reports, register, pairing, settings, import, reconciliation, scheduling and backup workflows. The native File menu and budget picker complete the planned desktop screenshot set. Android captures cover budget setup and restore, monthly budgeting, transaction entry and register views, schedules, preferences, cloud settings and Wi-Fi pairing. iPhone and tablet capture remains pending.
- [ ] Package and open offline help from macOS, Windows and Linux builds. Packaging is wired for all three. A signed local macOS test bundle opened the guide through the native Help menu. Windows and Linux release installer checks are pending.
- [ ] Package and open offline help from Android, iPhone and iPad builds. The app includes the guide and release jobs check its presence. The Android debug APK built with the guide, but the phone rejected the update. iOS verification requires full Xcode and a signed build.
- [ ] Publish versioned website help and wire the CLI help file into distribution. `jb-cli guide` is included in the desktop package definitions and works locally. The versioned Pages workflow is ready for review. A live deployment is pending.
- [ ] Verify installed and hosted help against the release builds on the supported platforms.

Five of ten milestones have complete acceptance checks. The remaining milestones include screenshot capture, release validation and live deployment. The estimate tracks accepted milestones equally even when implementation for a remaining milestone has landed.
