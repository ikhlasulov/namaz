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

fn item(id: &str, anchor: &str, offset: i32, day: &str, tracks: Vec<SunnahTrack>) -> SunnahItem {
    SunnahItem {
        id: id.to_string(),
        enabled: true,
        anchor: anchor.to_string(),
        offset,
        day: day.to_string(),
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
        item("fajr", "fajr", 12, DAY_ANY, protective_surahs(3)),
        item(
            "fajr_friday",
            "fajr",
            20,
            DAY_FRIDAY,
            vec![track("surah:32", 1), track("surah:76", 1)],
        ),
        item("dhuhr", "dhuhr", 10, DAY_ANY, protective_surahs(1)),
        item("asr", "asr", 10, DAY_ANY, protective_surahs(1)),
        item("maghrib", "maghrib", 12, DAY_ANY, protective_surahs(3)),
        item("ishaa", "ishaa", 12, DAY_ANY, protective_surahs(1)),
        // Recited before sleep.  Enabled, but the reading is the user's own
        // decision; the app only offers the audio.
        item(
            "sleep",
            "ishaa",
            90,
            DAY_ANY,
            vec![track("surah:67", 1), track("surah:32", 1)],
        ),
        // Fixed anchor (not a flexible window): one predictable moment, the
        // remaining Friday morning belongs to the user.
        item(
            "friday_kahf",
            "fajr",
            30,
            DAY_FRIDAY,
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
    fn resume_waits_for_the_prayer() {
        assert_eq!(resume_seconds(12 * 3600, 0, 10), 12 * 3600 + 600);
        assert_eq!(resume_seconds(12 * 3600, 20, 10), 12 * 3600 + 1800);
        // A negative value (manual config edit) behaves like zero.
        assert_eq!(resume_seconds(0, -5, -5), 0);
    }
}
