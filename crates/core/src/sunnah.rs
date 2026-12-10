//! Scheduled sunnah recitations.
//!
//! The schedule is a list of items stored in `config.toml`.  Every item is
//! anchored to one prayer time (the astronomically computed time, not a fixed
//! clock time), so the readings follow the changing seasons.  Items may be
//! limited to Friday, carry a list of surahs and repeat individual tracks
//! (the three protective surahs are recited three times after Fajr and
//! Maghrib).
//!
//! Playback itself lives in `audio.rs` and `lib.rs`; this module only knows
//! about the data model, the default presets and how a track source maps to a
//! file in the user's Quran folder.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use chrono::{Duration as ChronoDuration, NaiveDateTime};
use serde::{Deserialize, Serialize};

pub const DAY_ANY: &str = "any";
pub const DAY_FRIDAY: &str = "friday";

/// Every surah has a number; 1..=114 is the whole Quran.
pub const MAX_SURAH: u32 = 114;
const MAX_ITEMS: usize = 64;
const MAX_TRACKS: usize = 32;
const MAX_REPEAT: u32 = 9;

/// Index into the six prayer times returned by the prayer engine.
pub fn anchor_index(anchor: &str) -> Option<usize> {
    match anchor {
        "fajr" => Some(0),
        "shuruq" => Some(1),
        "dhuhr" => Some(2),
        "asr" => Some(3),
        "maghrib" => Some(4),
        // The config uses "ishaa" to match the prayer label; accept the
        // transliteration without the doubled vowel as well.
        "ishaa" | "isha" => Some(5),
        _ => None,
    }
}

/// True when an item scheduled for `day` applies on a Friday/other day.
pub fn day_matches(day: &str, friday: bool) -> bool {
    match day {
        DAY_FRIDAY => friday,
        // Unknown values behave like "any" after sanitizing, but a manual
        // config edit must not hide the item completely.
        _ => true,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SunnahTrack {
    /// `surah:N` for a full surah.  Reserved for future sources, so unknown
    /// strings are ignored instead of failing the whole configuration.
    pub source: String,
    pub repeat: u32,
}

impl Default for SunnahTrack {
    fn default() -> Self {
        Self {
            source: String::new(),
            repeat: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SunnahItem {
    pub id: String,
    pub enabled: bool,
    pub anchor: String,
    /// Minutes from the prayer time; may be negative.
    pub offset: i32,
    pub day: String,
    /// Start the offset from the moment the user confirms the prayer in the
    /// journal instead of from the computed prayer time.  This is what makes
    /// the reading follow a prayer that was performed late but still inside
    /// its window.
    pub after_confirmation: bool,
    pub tracks: Vec<SunnahTrack>,
}

impl Default for SunnahItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            // A new item is useful as soon as it is added; the master switch
            // still gates playback.
            enabled: true,
            anchor: "fajr".to_string(),
            offset: 0,
            day: DAY_ANY.to_string(),
            after_confirmation: false,
            tracks: Vec::new(),
        }
    }
}

fn track(source: &str, repeat: u32) -> SunnahTrack {
    SunnahTrack {
        source: source.to_string(),
        repeat,
    }
}

fn item(
    id: &str,
    anchor: &str,
    offset: i32,
    day: &str,
    after_confirmation: bool,
    tracks: Vec<SunnahTrack>,
) -> SunnahItem {
    SunnahItem {
        id: id.to_string(),
        enabled: true,
        anchor: anchor.to_string(),
        offset,
        day: day.to_string(),
        after_confirmation,
        tracks,
    }
}

fn protective_surahs(repeat: u32) -> Vec<SunnahTrack> {
    vec![
        track("surah:112", repeat),
        track("surah:113", repeat),
        track("surah:114", repeat),
    ]
}

/// The presets shipped with Namaz.
///
/// Every item is enabled by default; whether anything is actually played is
/// controlled by the master switch and by the folder the user selects.
pub fn default_items() -> Vec<SunnahItem> {
    vec![
        // The readings after an obligatory prayer start from the journal
        // confirmation, not from the adhan.  A user who prays ten or forty
        // minutes after the adhan still gets the surahs at the intended
        // distance from the prayer.
        item("fajr", "fajr", 12, DAY_ANY, true, protective_surahs(3)),
        // Friday adds As-Sajda and Al-Insan to the usual Fajr reading.  The
        // offset deliberately matches `fajr`: both items then become due in
        // the same tick, the second one is appended to the reading that is
        // already playing, and the group keeps a single isti'adha/Bismillah
        // intro.  An offset that outlived the ~6-minute Fajr reading started
        // a second reading with a second intro (fixed in schedule version 4).
        item(
            "fajr_friday",
            "fajr",
            12,
            DAY_FRIDAY,
            true,
            vec![track("surah:32", 1), track("surah:76", 1)],
        ),
        item("dhuhr", "dhuhr", 10, DAY_ANY, true, protective_surahs(1)),
        item("asr", "asr", 10, DAY_ANY, true, protective_surahs(1)),
        item(
            "maghrib",
            "maghrib",
            12,
            DAY_ANY,
            true,
            protective_surahs(3),
        ),
        item("ishaa", "ishaa", 12, DAY_ANY, true, protective_surahs(1)),
        // Recited before sleep.  Enabled, but the reading is the user's own
        // decision; the app only offers the audio.  It keeps a clock anchor:
        // the time of going to bed is not a journal confirmation.
        item(
            "sleep",
            "ishaa",
            90,
            DAY_ANY,
            false,
            vec![track("surah:67", 1), track("surah:32", 1)],
        ),
        // Fixed anchor (not a flexible window): one predictable moment after
        // the Friday prayer.  The Friday morning is usually spent asleep, so
        // the reading follows Dhuhr, not Fajr.
        item(
            "friday_kahf",
            "dhuhr",
            30,
            DAY_FRIDAY,
            false,
            vec![track("surah:18", 1)],
        ),
    ]
}

/// Add presets that a config written by an older version does not know yet.
///
/// Existing items keep their enabled flag, offset and position; only missing
/// ids are appended.
pub fn merge_defaults(items: &mut Vec<SunnahItem>) {
    let mut known: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
    for preset in default_items() {
        if known.insert(preset.id.clone()) {
            items.push(preset);
        }
    }
}

/// Parse `surah:112` into 112.  Other sources are rejected for now.
pub fn track_surah(source: &str) -> Option<u32> {
    let number = source.strip_prefix("surah:")?.trim().parse::<u32>().ok()?;
    (1..=MAX_SURAH).contains(&number).then_some(number)
}

/// Clamp a schedule that came from the preferences JSON or a hand-edited file.
pub fn sanitize(items: Vec<SunnahItem>) -> Vec<SunnahItem> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for mut item in items.into_iter().take(MAX_ITEMS) {
        item.id = item.id.trim().to_string();
        if item.id.is_empty()
            || item.id.len() > 64
            || !item
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            continue;
        }
        if !seen.insert(item.id.clone()) {
            continue;
        }
        if anchor_index(&item.anchor).is_none() {
            item.anchor = "fajr".to_string();
        }
        // Sunrise has no confirmation in the journal.
        if item.anchor == "shuruq" {
            item.after_confirmation = false;
        }
        if item.day != DAY_ANY && item.day != DAY_FRIDAY {
            item.day = DAY_ANY.to_string();
        }
        item.offset = item.offset.clamp(-180, 180);
        item.tracks.retain(|t| track_surah(&t.source).is_some());
        item.tracks.truncate(MAX_TRACKS);
        for t in &mut item.tracks {
            t.repeat = t.repeat.clamp(1, MAX_REPEAT);
        }
        out.push(item);
    }
    out
}

/// Path of the bundled recording for a surah.
///
/// Namaz ships the recordings that the schedule can use, exactly like the
/// adhan: there is no folder to choose and no way to substitute a file.  The
/// layout inside the bundle is fixed:
/// `<wave dir>/sunnah/SURAH_018.mp3`.
pub fn surah_file(number: u32) -> Option<PathBuf> {
    if !(1..=MAX_SURAH).contains(&number) {
        return None;
    }
    let dir = crate::audio::sunnah_dir();
    for extension in crate::audio::AUDIO_EXTENSIONS {
        let path = dir.join(format!("SURAH_{number:03}.{extension}"));
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Every surah recording present in the bundle, keyed by surah number.
pub fn bundled_surah_files() -> BTreeMap<u32, PathBuf> {
    (1..=MAX_SURAH)
        .filter_map(|surah| surah_file(surah).map(|path| (surah, path)))
        .collect()
}

/// Result of turning track descriptors into files.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Expanded {
    pub paths: Vec<PathBuf>,
    /// Tracks that could not be resolved (missing surah or unknown source).
    pub missing: usize,
}

fn expand_from(files: &BTreeMap<u32, PathBuf>, tracks: &[SunnahTrack]) -> Expanded {
    let mut result = Expanded::default();
    for t in tracks {
        let Some(surah) = track_surah(&t.source) else {
            result.missing += 1;
            continue;
        };
        match files.get(&surah) {
            Some(path) => {
                let repeat = t.repeat.clamp(1, MAX_REPEAT);
                for _ in 0..repeat {
                    result.paths.push(path.clone());
                }
            }
            None => result.missing += 1,
        }
    }
    result
}

/// Expand the tracks of one item into the playlist that the audio worker
/// receives.  Missing surahs are skipped, so one absent file does not silence
/// the rest of the reading.
pub fn expand(tracks: &[SunnahTrack]) -> Expanded {
    // Resolve only the numbers this item uses instead of stat-ing all 114
    // bundled files on every due reading.
    let mut files = BTreeMap::new();
    for track in tracks {
        if let Some(surah) = track_surah(&track.source) {
            if let Some(path) = surah_file(surah) {
                files.entry(surah).or_insert(path);
            }
        }
    }
    expand_from(&files, tracks)
}

/// Moment at which an interrupted reading continues after the prayer.
///
/// `iqama` is the congregational delay (0 when the user prays at home) and
/// `after` leaves the prayer itself time to finish.  Both are minutes.
pub fn resume_seconds(prayer_seconds: i64, iqama: i32, after: i32) -> i64 {
    prayer_seconds + (iqama.max(0) as i64 + after.max(0) as i64) * 60
}

/// A reading must start at least this long before the next prayer to keep the
/// offset.  Otherwise it starts immediately after the confirmation: a prayer
/// performed near the end of its window must not swallow the recitation.
pub const CONFIRM_MIN_LEAD_SECONDS: i64 = 60;

/// Moment of a confirmation-anchored reading.
///
/// `confirmed_at` is when the user confirmed the prayer, `offset` is the item
/// offset in minutes and `next_prayer_at` is the beginning of the next
/// obligatory prayer (or `None` when the times are unavailable at this
/// latitude).  A negative offset cannot move the reading before the prayer,
/// so it behaves like zero.
pub fn after_confirmation_at(
    confirmed_at: NaiveDateTime,
    offset: i32,
    next_prayer_at: Option<NaiveDateTime>,
) -> Option<NaiveDateTime> {
    if next_prayer_at
        .map(|next| confirmed_at >= next)
        .unwrap_or(false)
    {
        return None;
    }
    let offset = offset.max(0) as i64;
    let candidate = confirmed_at + ChronoDuration::seconds(offset * 60);
    match next_prayer_at {
        Some(next) if next - candidate < ChronoDuration::seconds(CONFIRM_MIN_LEAD_SECONDS) => {
            Some(confirmed_at)
        }
        _ => Some(candidate),
    }
}

/// Position of a reading that can be continued after a restart.
///
/// This is runtime state, not a preference: it is written while a reading
/// plays (and while it waits for the prayer) and removed when the reading
/// ends, is stopped or expires.  `keys` holds the schedule keys that were
/// already consumed, so restarting cannot append the same item twice.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SavedReading {
    pub version: u32,
    /// Last schedule item that was appended to the reading.
    pub item: String,
    pub keys: Vec<String>,
    pub paths: Vec<String>,
    pub index: usize,
    pub offset_ms: u64,
    /// Unix time of the last heartbeat.
    pub saved_at: i64,
    /// Unix time before which a paused reading should not continue (the
    /// prayer is still going on).  Zero when the reading was not interrupted
    /// by an adhan.
    pub resume_after: i64,
}

pub const SAVED_READING_VERSION: u32 = 1;
const MAX_SAVED_PATHS: usize = 128;
const MAX_SAVED_MS: u64 = 24 * 60 * 60 * 1000;

pub fn state_path() -> PathBuf {
    crate::config_directory().join("sunnah-state.json")
}

/// Validate a state file before it is used.  A corrupt or hand-edited file
/// must never make Namaz play something unexpected.
pub fn sanitize_saved(mut saved: SavedReading) -> Option<SavedReading> {
    if saved.version != SAVED_READING_VERSION {
        return None;
    }
    if saved.paths.is_empty() || saved.paths.len() > MAX_SAVED_PATHS {
        return None;
    }
    if saved.index >= saved.paths.len() {
        return None;
    }
    saved.offset_ms = saved.offset_ms.min(MAX_SAVED_MS);
    saved.keys.truncate(MAX_SAVED_PATHS);
    saved.keys.retain(|key| !key.is_empty() && key.len() <= 160);
    Some(saved)
}

pub fn load_reading_from(path: &std::path::Path) -> Option<SavedReading> {
    let text = std::fs::read_to_string(path).ok()?;
    let saved = serde_json::from_str::<SavedReading>(&text).ok()?;
    sanitize_saved(saved)
}

pub fn save_reading_to(path: &std::path::Path, saved: &SavedReading) -> bool {
    let Some(saved) = sanitize_saved(saved.clone()) else {
        return false;
    };
    let Ok(text) = serde_json::to_string_pretty(&saved) else {
        return false;
    };
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, text).is_err() {
        return false;
    }
    if std::fs::rename(&temporary, path).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    true
}

pub fn load_reading() -> Option<SavedReading> {
    load_reading_from(&state_path())
}

pub fn save_reading(saved: &SavedReading) -> bool {
    save_reading_to(&state_path(), saved)
}

pub fn clear_reading() {
    let _ = std::fs::remove_file(state_path());
}

/// True when a saved reading is too old to be continued.
///
/// The window counts from the last heartbeat.  A reading that was paused for
/// the prayer stays valid until the pause itself is over (`resume_after`),
/// even if that is later than the ordinary window.
pub fn saved_reading_expired(saved: &SavedReading, now_epoch: i64, window_minutes: i32) -> bool {
    if saved.saved_at <= 0 {
        return true;
    }
    let window = window_minutes.max(1) as i64 * 60;
    let expires = saved
        .saved_at
        .saturating_add(window)
        .max(saved.resume_after.saturating_add(60));
    now_epoch > expires
}

/// True when a saved reading may be started at `now_epoch`.
pub fn saved_reading_due(saved: &SavedReading, now_epoch: i64, window_minutes: i32) -> bool {
    !saved_reading_expired(saved, now_epoch, window_minutes) && saved.resume_after <= now_epoch
}

/// A confirmation-anchored reading that has not started yet.
///
/// The journal confirmation itself belongs to the Qt tracker, but its result
/// must outlive the process: the user may confirm a prayer and close Namaz
/// before the offset elapses, or the machine may shut down during the prayer.
/// Without this file that confirmation is lost and the recitation never plays.
///
/// Only the confirmation moment is stored; the due time is recomputed from
/// the current schedule, so editing the offset or the item between the
/// confirmation and the restart is honoured.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PendingReading {
    /// Schedule item id (`fajr`, `dhuhr`, ...).
    pub item: String,
    /// Calendar date of the prayer as `YYYY-MM-DD` (Ishaa keeps the previous
    /// day even after midnight).
    pub date: String,
    /// Unix time of the journal confirmation.
    pub confirmed_at: i64,
    /// Schedule key; a restart cannot start the same item twice.
    pub key: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PendingState {
    pub version: u32,
    pub items: Vec<PendingReading>,
}

pub const PENDING_VERSION: u32 = 1;
const MAX_PENDING: usize = 16;
const MAX_KEY: usize = 160;

pub fn pending_path() -> PathBuf {
    crate::config_directory().join("sunnah-pending.json")
}

/// Validate a pending file before it is used.  A corrupt or hand-edited file
/// must never schedule a reading that the user did not confirm.
pub fn sanitize_pending(mut state: PendingState) -> Option<PendingState> {
    if state.version != PENDING_VERSION {
        return None;
    }
    state.items.truncate(MAX_PENDING);
    state.items.retain(|entry| {
        if entry.item.is_empty()
            || entry.item.len() > 64
            || !entry
                .item
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return false;
        }
        let Ok(date) = chrono::NaiveDate::parse_from_str(&entry.date, "%Y-%m-%d") else {
            return false;
        };
        if entry.confirmed_at <= 0 || entry.key.is_empty() || entry.key.len() > MAX_KEY {
            return false;
        }
        // The key is derived from the date and the item; an entry that does
        // not match its own key was not written by Namaz.
        let expected = format!("{date}:sunnah-confirm:{}:", entry.item);
        entry.key.starts_with(&expected)
    });
    if state.items.is_empty() {
        return None;
    }
    Some(state)
}

pub fn load_pending_from(path: &std::path::Path) -> Option<PendingState> {
    let text = std::fs::read_to_string(path).ok()?;
    let state = serde_json::from_str::<PendingState>(&text).ok()?;
    sanitize_pending(state)
}

pub fn save_pending_to(path: &std::path::Path, state: &PendingState) -> bool {
    let Some(state) = sanitize_pending(state.clone()) else {
        return false;
    };
    let Ok(text) = serde_json::to_string_pretty(&state) else {
        return false;
    };
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, text).is_err() {
        return false;
    }
    if std::fs::rename(&temporary, path).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    true
}

pub fn clear_pending_from(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_the_day() {
        let items = default_items();
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "fajr",
                "fajr_friday",
                "dhuhr",
                "asr",
                "maghrib",
                "ishaa",
                "sleep",
                "friday_kahf"
            ]
        );
        assert!(items.iter().all(|item| item.enabled));
        let fajr = &items[0];
        assert_eq!(fajr.offset, 12);
        assert_eq!(fajr.tracks.len(), 3);
        assert!(fajr.tracks.iter().all(|track| track.repeat == 3));
        // The five post-prayer readings follow the journal confirmation; the
        // sleep and Friday readings keep their clock anchors.
        assert!(fajr.after_confirmation);
        for id in ["fajr_friday", "dhuhr", "asr", "maghrib", "ishaa"] {
            assert!(
                items
                    .iter()
                    .find(|item| item.id == id)
                    .unwrap()
                    .after_confirmation,
                "{id} should follow the confirmation"
            );
        }
        for id in ["sleep", "friday_kahf"] {
            assert!(
                !items
                    .iter()
                    .find(|item| item.id == id)
                    .unwrap()
                    .after_confirmation,
                "{id} should keep its clock anchor"
            );
        }
        // Al-Kahf follows the Friday prayer, not the early morning.
        let kahf = items.iter().find(|item| item.id == "friday_kahf").unwrap();
        assert_eq!(kahf.anchor, "dhuhr");
        assert_eq!(kahf.offset, 30);
        // Friday's extra surahs join the regular Fajr reading: the same
        // moment means one reading and one isti'adha instead of two.
        let fajr_friday = items.iter().find(|item| item.id == "fajr_friday").unwrap();
        assert_eq!(fajr_friday.anchor, "fajr");
        assert_eq!(fajr_friday.offset, fajr.offset);
    }

    #[test]
    fn merge_defaults_keeps_user_edits() {
        let mut items = default_items();
        items[0].enabled = false;
        items[0].offset = 25;
        items.pop(); // simulate a config written before `friday_kahf`
        merge_defaults(&mut items);
        assert_eq!(items.len(), default_items().len());
        assert_eq!(items[0].offset, 25);
        assert!(!items[0].enabled);
        assert_eq!(items.last().unwrap().id, "friday_kahf");
    }

    #[test]
    fn sanitize_clamps_hostile_values() {
        let items = vec![
            SunnahItem {
                id: "fajr".into(),
                anchor: "noon".into(),
                offset: 9999,
                day: "Tuesday".into(),
                after_confirmation: true,
                tracks: vec![
                    track("surah:112", 99),
                    track("surah:999", 1),
                    track("file:/tmp/x", 1),
                ],
                enabled: true,
            },
            SunnahItem {
                id: "fajr".into(),
                ..Default::default()
            },
            SunnahItem {
                id: "../bad".into(),
                ..Default::default()
            },
        ];
        let clean = sanitize(items);
        assert_eq!(clean.len(), 1);
        assert_eq!(clean[0].anchor, "fajr");
        assert_eq!(clean[0].day, DAY_ANY);
        assert_eq!(clean[0].offset, 180);
        assert_eq!(clean[0].tracks.len(), 1);
        assert_eq!(clean[0].tracks[0].repeat, MAX_REPEAT);
    }

    #[test]
    fn bundled_recordings_cover_every_preset() {
        let files = bundled_surah_files();
        for item in default_items() {
            for track in &item.tracks {
                let surah = track_surah(&track.source).expect("valid preset source");
                assert!(
                    files.contains_key(&surah),
                    "surah {surah} is used by preset {} but is not bundled",
                    item.id
                );
            }
        }
    }

    #[test]
    fn expand_repeats_and_skips_missing_surahs() {
        let mut files = BTreeMap::new();
        files.insert(112u32, PathBuf::from("/quran/SURAH_112.mp3"));
        files.insert(113u32, PathBuf::from("/quran/SURAH_113.mp3"));
        let tracks = vec![track("surah:112", 3), track("surah:114", 1)];
        let expanded = expand_from(&files, &tracks);
        assert_eq!(expanded.paths.len(), 3);
        assert_eq!(expanded.missing, 1);
        assert!(expanded.paths[0].ends_with("SURAH_112.mp3"));
        // An unknown source is skipped, not played from a wrong file.
        let invalid = expand_from(&files, &[track("file:/tmp/x", 1)]);
        assert!(invalid.paths.is_empty());
        assert_eq!(invalid.missing, 1);
    }

    #[test]
    fn saved_reading_roundtrips_and_validates() {
        let dir = std::env::temp_dir().join(format!(
            "namaz-sunnah-state-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sunnah-state.json");
        let saved = SavedReading {
            version: SAVED_READING_VERSION,
            item: "fajr".into(),
            keys: vec!["2026-12-04:sunnah:fajr:123".into()],
            paths: vec!["/bundle/SURAH_112.mp3".into()],
            index: 0,
            offset_ms: 4200,
            saved_at: 100,
            resume_after: 0,
        };
        assert!(save_reading_to(&path, &saved));
        assert_eq!(load_reading_from(&path), Some(saved));
        // A stale version, a bad index and an empty playlist are rejected.
        let mut broken = SavedReading {
            version: 0,
            ..Default::default()
        };
        assert!(sanitize_saved(broken.clone()).is_none());
        broken.version = SAVED_READING_VERSION;
        assert!(sanitize_saved(broken.clone()).is_none());
        broken.paths = vec!["/x.mp3".into()];
        broken.index = 5;
        assert!(sanitize_saved(broken).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_state_roundtrips_and_rejects_bad_entries() {
        let dir = std::env::temp_dir().join(format!(
            "namaz-sunnah-pending-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sunnah-pending.json");
        let valid = PendingReading {
            item: "fajr".into(),
            date: "2026-12-04".into(),
            confirmed_at: 1_764_800_000,
            key: "2026-12-04:sunnah-confirm:fajr:1764800000".into(),
        };
        let state = PendingState {
            version: PENDING_VERSION,
            items: vec![
                valid.clone(),
                // A key that does not match the date and item was not
                // written by Namaz.
                PendingReading {
                    key: "2026-12-05:sunnah-confirm:fajr:1".into(),
                    ..valid.clone()
                },
                // An unparsable date cannot be scheduled.
                PendingReading {
                    date: "tomorrow".into(),
                    key: "x".into(),
                    ..valid.clone()
                },
                // A missing confirmation moment is useless.
                PendingReading {
                    confirmed_at: 0,
                    ..valid.clone()
                },
                // An item id with path separators must not reach the schedule.
                PendingReading {
                    item: "../../etc/passwd".into(),
                    key: "../..:sunnah-confirm:../../etc/passwd:1".into(),
                    ..valid.clone()
                },
            ],
        };
        assert!(save_pending_to(&path, &state));
        let loaded = load_pending_from(&path).expect("the valid entry survives");
        assert_eq!(loaded.version, PENDING_VERSION);
        assert_eq!(loaded.items, vec![valid.clone()]);

        // A stale or missing version is ignored completely.
        assert!(sanitize_pending(PendingState {
            version: 0,
            items: vec![valid.clone()],
        })
        .is_none());
        // A file with nothing valid left must not be created.
        assert!(sanitize_pending(PendingState {
            version: PENDING_VERSION,
            items: Vec::new(),
        })
        .is_none());
        // Garbage on disk is not a pending queue.
        std::fs::write(&path, "not json").unwrap();
        assert!(load_pending_from(&path).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_reading_expiry_handles_a_paused_window() {
        let saved = SavedReading {
            version: SAVED_READING_VERSION,
            item: "fajr".into(),
            keys: Vec::new(),
            paths: vec!["/bundle/SURAH_112.mp3".into()],
            index: 0,
            offset_ms: 0,
            saved_at: 1000,
            resume_after: 4000,
        };
        // The prayer is still going on: valid, but not due yet.
        assert!(!saved_reading_expired(&saved, 2000, 60));
        assert!(!saved_reading_due(&saved, 2000, 60));
        // After the pause it may continue even though a one-minute window
        // would have expired long ago.
        assert!(saved_reading_due(&saved, 4000, 1));
        // Hours later it is gone.
        assert!(saved_reading_expired(&saved, 100_000, 1));
        // A state without a heartbeat is never resumed.
        let empty = SavedReading::default();
        assert!(saved_reading_expired(&empty, 1, 60));
        assert!(!saved_reading_due(&empty, 1, 60));
    }

    #[test]
    fn resume_waits_for_the_prayer() {
        assert_eq!(resume_seconds(12 * 3600, 0, 10), 12 * 3600 + 600);
        assert_eq!(resume_seconds(12 * 3600, 20, 10), 12 * 3600 + 1800);
        // A negative value (manual config edit) behaves like zero.
        assert_eq!(resume_seconds(0, -5, -5), 0);
    }

    fn moment(hour: u32, minute: u32) -> NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 11, 8)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn confirmation_anchor_counts_from_the_confirmation() {
        let confirmed = moment(13, 0);
        let next = Some(moment(15, 0));
        assert_eq!(
            after_confirmation_at(confirmed, 12, next),
            Some(moment(13, 12))
        );
        // A negative offset cannot start before the prayer.
        assert_eq!(after_confirmation_at(confirmed, -30, next), Some(confirmed));
    }

    #[test]
    fn confirmation_anchor_compresses_a_late_offset() {
        // Confirmed ten minutes before the next prayer: a twelve-minute
        // offset would cross the adhan, so the reading starts at once.
        let confirmed = moment(14, 50);
        let next = Some(moment(15, 0));
        assert_eq!(after_confirmation_at(confirmed, 12, next), Some(confirmed));
        // A reading with less than a minute of lead also starts at once
        // instead of being swallowed by the next adhan.
        assert_eq!(
            after_confirmation_at(moment(14, 59), 1, next),
            Some(moment(14, 59))
        );
    }

    #[test]
    fn confirmation_anchor_rejects_a_confirmation_after_the_next_prayer() {
        assert_eq!(
            after_confirmation_at(moment(15, 1), 0, Some(moment(15, 0))),
            None
        );
        // Without computed times there is nothing to clamp against.
        assert_eq!(
            after_confirmation_at(moment(15, 1), 0, None),
            Some(moment(15, 1))
        );
    }
}
