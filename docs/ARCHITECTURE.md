# Architecture

Namaz is split into a UI-independent Rust core and a Qt 6 Widgets frontend.
The C++ side talks to Rust through a small C ABI; complex state is exchanged
as JSON.

```text
crates/prayer-core   pure prayer-time and astronomy engine (ITL port)
crates/core          config, calendars, Hijri, Qibla, audio, reminders, C ABI
ui/src               Qt 6 Widgets: main window, views, dialogs, tray, D-Bus
ui/tests             Qt Test suite
assets/              audio, GeoNames city database, icons
packaging/           Flatpak, desktop entry, AppStream, Pages landing page
scripts/             build, release, smoke tests
third_party/itl      original LGPL ITL C sources (test reference)
```

## Prayer engine

`crates/prayer-core` is a direct port of the Islamic Times Library.  The
original C sources stay in `third_party/itl` so `scripts/diff-itl.sh` can
compare both implementations over random locations, dates and methods.

## State core

`crates/core` owns:

- configuration in `XDG_CONFIG_HOME/namaz/config.toml`,
- day/month/year JSON consumed by the UI,
- Hijri conversion, Qibla bearing and city lookup,
- audio playback through `rodio` (PipeWire/PulseAudio/ALSA),
- reminders, iqama scheduling and D-Bus notifications.  Events use a strict
  five-second grace window: starting the application late or waking from
  sleep must not replay a stale adhan.

The C ABI is declared in `ui/src/Core.h` and implemented at the bottom of
`crates/core/src/lib.rs`.  Every returned string must be freed with
`namaz_core_free_string`.

## Frontend

`MainWindow` (`ui/src/Widgets.cpp`) builds the menu, toolbar, tray, shortcuts
and status bar.  `Views.cpp` contains Day/Month/Year views and the Masjid
window; `Dialogs.cpp` contains Prayer Settings and Preferences (with the
Journal page).  `DBusService` exports the session-bus API.  `UpdateChecker`
performs the optional GitHub Releases request.

## Prayer journal

The journal is a Qt Widgets tracker for the five obligatory prayers and Witr,
inspired by Dosage (GPL-3.0-only; re-implemented, no code reused).  It lives
in four modules:

- `Tracker.{h,cpp}` — `PrayerTracker`, the model.  It persists to
  `$XDG_DATA_HOME/namaz/tracker.json` through `QSaveFile` (atomic replace,
  schema `version` field), keeps a snapshot of every prayer window (`epoch`,
  notification moment, deadline) so later city or method changes never
  rewrite history, converts pending records to missed/auto at their deadline,
  counts the qada debt (a done make-up record −1, `missed` +1, `skip` and
  the user-set "made up" status neutral) and provides history search,
  editing, pruning and CSV export.  The clock and the prayer-time source are
  injected, which keeps `ui/tests/tst_tracker.cpp` deterministic.
- `TrackerView.{h,cpp}` — the fourth main-window tab (Ctrl+4) with the
  Today and History subpages in plain Breeze Qt widgets.  A one-second timer
  rebuilds the Today page when a prayer window starts or ends; the page is
  also refreshed whenever the tab becomes visible.
- `TrackerDialogs.{h,cpp}` — the "make up a missed prayer" (qada) dialog and
  the history-record editor.
- `TrackerNotifications.{h,cpp}` — `org.freedesktop.Notifications` via Qt
  DBus with Confirm/Skip actions; without a capable daemon the window falls
  back to its own banner and a tray flash.  Prayer reminders are posted with
  `urgency = critical` because they behave like alarms (the adhan audio is
  already playing); Plasma 6 suppresses normal-urgency popups while a
  fullscreen window is focused or Do-Not-Disturb is enabled, but critical
  notifications are delivered in both cases.

Witr has no core time index; the core exposes it as a `witr` object in the
day JSON (`epoch`, `deadline_epoch`, `available`, calendar date), computed as
the last third of the night Maghrib → Fajr(D+1).  Every core time also gains
an absolute `epoch`.  Witr is opt-in: the journal stores records for it only
when `witr` (or one of its reminder switches) is enabled in the Journal
preferences, and shows the last third of the night rather than Ishaa's start.
Journal reminders replace each other.  Namaz also keeps a single
notification slot across both components: a new reminder or prayer-time
message closes the previous one, so the countdown for a past prayer cannot
pile up next to the current reminder.  A prayer window that closes without
confirmation is recorded as missed in the journal, but no notification is
shown for it: the notification area shows only the regular prayer reminders.
On quit the tracker closes the notifications it still owns and the core
closes the ones it posted through `notify-rust`; otherwise they would stay on
screen after the application has exited.  While
the tracker is enabled, `namaz_core_set_tracker_mask` silences the plain core
notification for the tracked prayers so only the tracker reminds; adhan, iqama
and reminder audio are untouched.  `namaz_core_is_athan_playing` lets the
frontend hold the journal reminder until the adhan has finished, so the
Confirm/Skip notification is not lost at the start of the recitation.  The
reminder itself is not tied to the core's five-second window: a pending record
is announced as soon as Namaz sees it, so a machine that was off for the adhan
still gets the Confirm/Skip notification while the prayer window is open.  The
mark is persisted, so the reminder is shown once per record, survives a
restart without repeating, and a closed window stays silent.

## Sunnah readings

`crates/core/src/sunnah.rs` owns the schedule.  Items live in `config.toml` as
`[[sunnah_items]]` (id, enabled, anchor, offset in minutes, day,
`after_confirmation` and a list of `{ source = "surah:N", repeat }` tracks);
`sunnah::default_items()` ships the presets and `migrate_config` appends
presets that an older config does not know yet.  Anchors are the six computed
prayer times, never fixed clock times, so the schedule follows the seasons.
`tick_at` checks the same yesterday/today/tomorrow loop as the adhan and uses
a five-minute grace window: a reading missed during a short sleep still
starts, a reading missed hours ago is not replayed.

The five readings after the obligatory prayers use `after_confirmation = true`
(introduced in schedule version 2; older configs are migrated).  Their offset is
counted from the moment the user presses Confirm in the journal, not from the
adhan.  The tracker emits `PrayerTracker::prayerConfirmed` and the frontend
calls `namaz_core_confirm_prayer`, so a prayer performed ten or forty minutes
after the adhan still gets the surahs at the intended distance.  A negative
offset behaves like zero.  If the offset would leave less than a minute before
the next obligatory prayer (Fajr looks at Dhuhr, Ishaa at the next Fajr), the
reading starts immediately after the confirmation instead of being swallowed
by the next adhan.  Confirmation is only emitted for a manual confirm, never
for an automatic confirmation at the end of the window.  The sleep and Friday
Al-Kahf readings keep `after_confirmation = false`: going to bed is not a
journal event, and Al-Kahf is a daytime reading.  Al-Kahf is anchored to Dhuhr
(30 minutes after the Friday prayer), not to Fajr, because the Friday morning
is usually spent asleep; `sunnah_schedule_version = 3` migrates the old
anchor unless the user chose a different one.  The Friday As-Sajda/Al-Insan
reading shares the regular Fajr moment (`sunnah_schedule_version = 4` moves
the old 20-minute preset to the Fajr offset, which is 12 minutes): both items
then become due in the same tick, so the audio worker appends the Friday
tracks to the reading that is already playing and the group keeps a single
isti'adha/Bismillah.  A later offset would outlive the ~6-minute Fajr reading
and start a second reading with a second intro.  A short normal-urgency
notification announces a reading that starts.

A reading never covers the adhan.  When an adhan is queued while a reading
plays, the audio worker remembers the playlist, the current track and the
offset inside it, then closes the output as usual.  The core schedules a
continuation for `prayer + iqama + sunnah_resume_minutes` (10 by default) and
calls `audio::resume_sunnah` once the adhan is over and nothing else owns the
speakers; `Decoder::skip_duration` rebuilds the source at the saved offset.
Tracks that become due while a reading is playing (the Friday Fajr queue) are
appended instead of cutting it.  `Stop`, `stop_audio_on_prayer` and a disabled
master switch discard the saved position.

Files are resolved from a fixed bundled set, exactly like the adhan:
`<wave dir>/sunnah/SURAH_<NNN>.mp3`.  There is no folder setting and no way to
substitute a recording.  `sunnah::surah_file` builds the name for a surah
number and `namaz_core_sunnah_files_json` exposes the same resolver to the
preferences dialog (a ✓ in the Files column).  The Flatpak, portable, AppImage,
CMake install and user-install paths all copy `assets/audio/sunnah` into
`share/namaz/wave/sunnah`; `audio::sunnah_dir` also looks next to the
executable and in the source tree so a development build works without an
install.

A reading also survives a shutdown.  While it plays, the core writes
`sunnah-state.json` in the config directory every five seconds (every second
while it waits for the prayer) with the playlist, the track index, the offset,
the schedule keys already consumed and the moment of the write.  `Core::new`
loads that file and `tick_at` resumes the position as soon as the output is
free, provided the age is within `sunnah_continue_minutes` (60 by default; the
option is `sunnah_continue_after_restart`).  The state is removed when the
reading ends, is stopped, is replaced by another sound, or when the option or
the master switch is turned off.  Keeping the consumed keys in the state is
what prevents the same schedule item from being appended twice after the
restart.

## Configuration

The config directory is `$XDG_CONFIG_HOME/namaz/config.toml` (or
`~/.config/namaz/config.toml`).  QSettings stores the window geometry,
selected tab and update preferences under the `io.github.ikhlasulov` /
`Namaz` organization and application names.

## Packaging

- Flatpak is the primary distribution and bundles Qt, the app and the core.
- Portable archives and AppImage builds are produced from the same CMake
  release build.
- The Flatpak manifest uses vendored Cargo sources and needs no network during
  the build.
