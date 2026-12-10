# Namaz — guide for AI agents

This file is for a future AI developer or coding agent working on Namaz.  It
documents the project invariants, the build and test flow, and the release
process.

> This file is public.  Never put a private key, a token, a passphrase, a
> personal file path or any other machine-specific detail into it.
> Maintainer-only secrets and access notes belong outside the repository.

## GitHub access

- Repository: `https://github.com/ikhlasulov/namaz`
- Remote: `origin` → the same URL (HTTPS)
- Account: `ikhlasulov`
- CLI: `gh` (authenticate with `gh auth login` if needed)

Check access with:

```bash
gh auth status
git ls-remote --heads origin main
```

Never print the token, write it into the repository, or add it to a workflow
file.  GitHub Actions receives it automatically as `GITHUB_TOKEN`.

## Release signing

The Flatpak repository is signed in CI with the repository secrets
`FLATPAK_GPG_PRIVATE_KEY` and `FLATPAK_GPG_KEY_ID`.  The private key is never
stored in this repository.

If the key is compromised, revoke it, generate a new key, update the secrets
and tell users to re-add the remote.  Never silently replace the key.

## Build and test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --lib --bins -- -D warnings
cargo test -p prayer-core -p namaz-core
cmake -S ui -B ui/build -DCMAKE_BUILD_TYPE=Debug -DBUILD_TESTING=ON -G Ninja
cmake --build ui/build -j"$(nproc)"
QT_QPA_PLATFORM=offscreen ctest --test-dir ui/build --output-on-failure
./scripts/ui-check.sh
./scripts/diff-itl.sh 1500
./scripts/check-pages-data.py
```

The helper scripts run locally by default.  Set `NAMAZ_CONTAINER` to run them
inside an existing Podman container.

Build artifacts are ignored: `target/`, `ui/build/`, `ui/build-release/`,
`dist/`, `.flatpak-builder/`, `build-appimage/`, `.cache/`.  Do not commit
them.

### Flatpak

```bash
flatpak run --share=network org.flatpak.Builder \
  --state-dir="$HOME/namaz-flatpak-state" --disable-rofiles-fuse \
  --user --install --force-clean --repo="$HOME/namaz-flatpak-repo" \
  "$HOME/namaz-flatpak-build" packaging/io.github.ikhlasulov.Namaz.yml
```

The manifest uses vendored Cargo sources (`packaging/cargo-sources.json`) and
needs no network during the build.  Regenerate that file after `Cargo.lock`
changes:

```bash
python3 flatpak-cargo-generator.py Cargo.lock -o packaging/cargo-sources.json
```

### Portable and AppImage

```bash
./scripts/build-portable.sh ui/build-release/namaz \
  ui/build-release/cargo/release/libnamaz_core.so
./scripts/build-appimage.sh ui/build-release/namaz \
  ui/build-release/cargo/release/libnamaz_core.so
```

The AppImage script downloads architecture-specific `linuxdeploy` tools into
`.cache/linuxdeploy` and sets `NO_STRIP=1` because the bundled strip cannot
read RELR sections.  CI smoke-tests the AppImage under Xvfb.

## Release flow

1. Add a `## [X.Y.Z]` section to `CHANGELOG.md`.
2. From a clean checkout run:

   ```bash
   ./scripts/release.sh X.Y.Z
   ```

3. `scripts/release.sh` updates `VERSION`, `Cargo.toml`, `Cargo.lock` and the
   AppStream metadata, commits, creates `vX.Y.Z` and pushes the branch and tag.
4. `.github/workflows/release.yml` builds Flatpak (x86_64 + aarch64), portable
   archives, AppImages, signs the OSTree repo, publishes the GitHub release
   and deploys GitHub Pages.
5. Verify:

   ```bash
   gh release view vX.Y.Z -R ikhlasulov/namaz
   curl -sI https://ikhlasulov.github.io/namaz/namaz.flatpakrepo
   flatpak remote-ls --user namaz
   flatpak install --user -y --reinstall namaz io.github.ikhlasulov.Namaz
   flatpak run io.github.ikhlasulov.Namaz --version
   ```

Do not move a published tag.  The early `v1.0.0` tag was moved while the
project was still being set up; future releases must be immutable.  If a
release is broken, publish the next patch version.

## Project site (GitHub Pages)

`packaging/pages/` is the whole site served at the root of
https://ikhlasulov.github.io/namaz/: the article, its comments and the
author's analysis.  There is no build step — the workflow copies
`packaging/pages/.` into the Pages artifact unchanged.

- `index.html` — the article.  Comments and the "?" buttons are rendered by
  JavaScript from the JSON files.
- `comments.json` — nested comment tree used by `assets/app.js`.
- `discussion.json` — flat copy of the same discussion for machine readers.
  It carries only the fields the page shows.
- `assets/author-commentary.json` — the text behind every "?" panel.  This is
  the source of truth for the analysis.
- `assets/app.js`, `assets/author-commentary.js`, `assets/styles.css` — the
  page logic and styles.

### Editing the analysis

Edit only `packaging/pages/assets/author-commentary.json`, then run:

```bash
./scripts/check-pages-data.py --write
```

The script copies the plain-text paragraphs into `discussion.json` (the
`analysis` field) and verifies that `comments.json`, `discussion.json` and
`author-commentary.json` agree.  The pages job runs the same script without
`--write` before deploying, so a forgotten sync fails the deploy instead of
publishing stale text.

The panels read the JSON at runtime, so nothing is compiled, but the site is
only updated by a deploy:

```bash
git add packaging/pages/assets/author-commentary.json \
        packaging/pages/discussion.json
git commit -m "polish: ..." && git push
gh workflow run release.yml -f pages_only=true
```

A push to `main` does not deploy: the workflow runs on a `v*` tag or on
`workflow_dispatch`.  GitHub Pages caches files for ten minutes
(`cache-control: max-age=600`), so a fresh deploy can take a few minutes to
appear.

### Site invariants

- The article is the site root; do not add an index or landing page.
- `packaging/pages/` is self-contained: the published files carry no
  provenance, archival or source metadata, and no links other than the ones
  the page itself displays.  Do not add them back.
- Comment ratings are curated values, not live counters.  They must not be
  recalculated or "normalised"; the page states that the votes were
  recalculated.
- `README/*.png` are copied to `pages/screenshots/` because the AppStream
  metadata references them; keep them.
- The "?" opens a side panel on click (never on hover) and shows only the
  analysis text: no headings, source labels or duplicated comment text.  The
  panel copies the article card's surface and typography, closes on the cross,
  Escape or a click on the backdrop, and locks the page behind it.

## Behaviour invariants (do not regress)

- **No stale adhan.** `EVENT_GRACE_SECONDS` in `crates/core/src/lib.rs` is
  deliberately `5` seconds.  Athan, iqama and reminders must only fire close
  to their scheduled time.  Do not restore the old 15-minute catch-up: it
  played the adhan when the app started ten minutes late or the machine woke
  from sleep.  The guard tests are `tick_plays_athan_on_time` and
  `tick_does_not_replay_stale_athan`.
- **Sunnah readings never cover the adhan.** The scheduled readings live in
  `[[sunnah_items]]` in `config.toml` and are checked by `tick_at` with a
  five-minute grace window (they may recover a short sleep, never replay
  hours later).  Each reading starts with the bundled
  `sunnah/ISTIADHA-BISMILLAH.mp3` once per event (and again when an interrupted
  reading resumes); later appends to the same reading do not repeat it.  An
  adhan interrupts a reading; the audio worker remembers the
  track and offset and the core resumes it after the prayer at
  `prayer + iqama + sunnah_resume_minutes`.  Tracks that become due while a
  reading plays are appended, never cut in.  The position is written to
  `sunnah-state.json` and resumed after a restart within
  `sunnah_continue_minutes`; the saved keys prevent duplicate appends, and the
  state is removed when the reading ends, is stopped or is disabled.  Guard
  tests: `sunnah_reading_starts_after_the_journal_confirmation`,
  `sunnah_reading_rejects_a_stale_start`, `friday_items_run_only_on_friday`,
  `saved_reading_roundtrips_and_validates`.
- **Post-prayer readings follow the journal confirmation.** The five readings
  after Fajr, Dhuhr, Asr, Maghrib and Ishaa carry
  `after_confirmation = true` (`sunnah_schedule_version = 2`; older configs
  are migrated).  Their offset counts from the moment the user presses
  Confirm, not from the adhan: `PrayerTracker::prayerConfirmed` calls
  `namaz_core_confirm_prayer`, the core queues the moment in
  `Core::sunnah_pending` and `process_pending_sunnah` starts it.  The queue is
  written to `$XDG_CONFIG_HOME/namaz/sunnah-pending.json` at confirmation
  time and restored by `Core::new`, so closing Namaz before the offset
  elapses does not lose the reading; the due moment is recomputed from the
  stored confirmation, the file is removed once the reading starts, expires
  or the master switch is turned off, and entries older than the grace window
  are never replayed.  If the offset would leave less than
  `CONFIRM_MIN_LEAD_SECONDS` before the next prayer the reading starts at
  once; a confirmation at or after the next prayer schedules nothing.  The
  sleep and Friday readings keep clock anchors: Al-Kahf is anchored to Dhuhr
  (30 minutes after the Friday prayer), not Fajr, because the Friday morning
  is usually spent asleep (`sunnah_schedule_version = 3` migrates the old
  anchor unless the user chose another one).  The Friday As-Sajda/Al-Insan
  reading shares the regular Fajr moment (`sunnah_schedule_version = 4`
  moves the old 20-minute preset to the Fajr offset): both items then become
  due in the same tick, the second one is appended to the reading that is
  already playing, and the group keeps one isti'adha/Bismillah.  Do not give
  the Friday item a later offset than the regular Fajr reading — a gap longer
  than the ~6-minute Fajr reading starts a second reading with a second intro.
  The schedule is edited on
  Preferences → Sunnah Reading; a single switch there (`SunnahAfterConfirmAll`)
  ticks the whole “After confirm” column at once, because ticking rows one by
  one is easy to forget, and it shows a partially checked state while some
  rows keep their clock anchor.  Guard tests:
  `late_confirmation_starts_immediately_before_the_next_prayer`,
  `old_sunnah_configs_move_the_prayer_readings_to_confirmation`,
  `a_custom_friday_anchor_is_not_migrated`, `friday_kahf_starts_after_dhuhr`,
  `friday_fajr_reading_joins_the_fajr_reading`,
  `the_old_friday_fajr_offset_joins_the_regular_reading`,
  `a_custom_friday_fajr_offset_is_not_migrated`,
  `a_confirmation_survives_a_restart`,
  `an_expired_confirmation_is_not_replayed_after_a_restart`.
- **Standard dialog buttons follow the interface language.** `main.cpp`
  installs the Namaz translation first and only then loads Qt's `qtbase`
  catalogue, searching the compiled-in path, `/usr/translations` (the Flatpak
  runtime), `/usr/share/qt6/translations` and the AppImage layout.  Qt's
  `QLibraryInfo::TranslationsPath` does not exist inside the Flatpak sandbox,
  so looking only there leaves OK/Apply/Cancel in the system language.  The
  dialogs additionally call `Ui::localizeStandardButtons()` (and
  `Ui::localizeMessageBox()` for Yes/No/Cancel/OK) to set those texts
  explicitly: the Flatpak platform theme does not necessarily use Qt's
  catalogues even when they are loaded.
- **Journal reminders never get lost.** The tracker reports the prayer that is
  currently due through `PrayerTracker::activeReminder()`; the UI decides how
  often to repeat it with `ReminderRepeat` (`repeat_minutes`, default 5, and
  `repeat_limit`, default 12, in `tracker.json`).  Repeats are deliberate:
  a popup closed with the cross, suppressed by Do-Not-Disturb or lost while the
  screen was off must come back, with a short ping from
  `namaz_core_play_reminder_ping()`.  Only the visual reminder repeats — the
  adhan audio must never be replayed, and `ping()` stays silent while anything
  is playing.  `notified` is informational and is set only after the
  notification daemon accepts the message, so it must not gate reminders.
  The tray blink is a one-shot visual hint: `flashTray()` ignores a blink that
  is already running, so repeats cannot extend it, and `stopReminderFlash()`
  ends it as soon as the reminder is confirmed, skipped or withdrawn.  The
  journal reminder flashes only on its first beat and only when
  `reminder_visual_flash` is on; the athan and core reminders keep their own
  bounded blink.
  Guard tests: `activeReminderTracksTheOpenWindow`,
  `lateStartInsideWindowRepeatsUntilConfirmed`, `reminderRepeatCadence`.
  Only the events that really own the single desktop notification slot (the
  athan and the core's own reminders) may close the journal reminder:
  `PrayerTracker::coreEventTakesNotificationSlot`.  A sunnah reading
  announcement is informational and must leave the reminder on screen, because
  the repeat budget may already be spent when the reading starts.  Guard test:
  `sunnahAnnouncementKeepsTheJournalReminder`.
- **A second launch restores the running window.** Namaz is single-instance
  over a per-user `QLocalSocket` (`io.github.ikhlasulov.Namaz-$USER`).  A
  launcher click passes no arguments, so `Ui::instanceCommand()` replaces an
  empty payload with the explicit `show` command: the socket must carry at
  least one byte, because the running instance only reacts to `readyRead` and
  an empty write looks like a dead icon.  Guard test:
  `secondLaunchRestoresTheRunningWindow`.
- **Flatpak icon theme.** The manifest must install
  `/usr/share/icons/hicolor/index.theme` as
  `/app/share/icons/hicolor/index.theme`.  Without it Qt cannot resolve
  `QIcon::fromTheme("io.github.ikhlasulov.Namaz")`, which leaves the window
  and tray icon empty.  `Ui::appIcon()` also falls back to the embedded PNG
  when a theme icon has no pixmaps.
- **Spaces in the project path.** The build must work from directories whose
  names contain spaces and non-ASCII characters.  `ui/CMakeLists.txt`
  generates `namaz_ru.qm` with a direct `lrelease` command instead of deferred
  `qt_add_translations()`.  Keep at least one test build in such a path.

## Project invariants

- Application ID: `io.github.ikhlasulov.Namaz`
- Binary: `namaz`
- Desktop file / icon name: `io.github.ikhlasulov.Namaz`
- D-Bus service: `io.github.ikhlasulov.Namaz`, object `/Namaz`
- Config: `$XDG_CONFIG_HOME/namaz/config.toml`
- Audio env: `NAMAZ_WAVE_DIR`
- Version: `VERSION` is the single source of truth; tag is `vX.Y.Z`
- Licence: GPL-3.0-or-later
- Free assets only:
  - audio: Quran recitation by Mishary Rashid Alafasy (Bismillah, Al-Ikhlas
    and the bundled sunnah surahs 18, 32, 67, 76, 112, 113 and 114), adhan by
    Ahmad bin Abdul-Aziz Al-Nufais (no licence stated)
  - cities: GeoNames `cities5000` (`assets/cities.json`, CC BY 4.0)
  - no Salaat Time executables, DLLs, WAVs, screenshots or city XML

## Useful URLs

- Repository: https://github.com/ikhlasulov/namaz
- Pages: https://ikhlasulov.github.io/namaz/
- Flatpak remote: https://ikhlasulov.github.io/namaz/namaz.flatpakrepo
- Releases: https://github.com/ikhlasulov/namaz/releases
