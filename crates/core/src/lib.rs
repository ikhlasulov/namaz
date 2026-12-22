//! UI-independent state for the Namaz Linux port.
//!
//! The C++ Qt Widgets frontend talks to this crate through the small C ABI at
//! the bottom of the file.  Complex state is serialized as JSON; the frontend
//! parses it with QJsonDocument.  This keeps the FFI surface tiny and stable
//! while all prayer-time and calendar logic stays in Rust.

#![allow(clippy::not_unsafe_ptr_arg_deref)]
#![allow(clippy::collapsible_match)]

mod audio;
mod cities;
mod sunnah;

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::{Mutex, OnceLock};

use chrono::{
    Datelike, Duration as ChronoDuration, FixedOffset, NaiveDate, NaiveDateTime, Offset, TimeZone,
    Timelike, Utc,
};
use prayer_core::{get_method, get_north_qibla, get_prayer_times, Date, Location, Method};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const HIJRI_MONTHS: [&str; 12] = [
    "Muharram",
    "Safar",
    "Rabi' I",
    "Rabi' II",
    "Jumada I",
    "Jumada II",
    "Rajab",
    "Sha'ban",
    "Ramadan",
    "Shawwal",
    "Dhu al-Qi'dah",
    "Dhu al-Hijjah",
];

const PRAYER_LABELS: [&str; 6] = ["Fajr", "Shuruq", "Dhuhr", "Asr", "Maghrib", "Ishaa"];

fn all_cities() -> &'static [cities::City] {
    static CITIES: OnceLock<Vec<cities::City>> = OnceLock::new();
    CITIES.get_or_init(cities::load)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub city: String,
    pub province: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: f64,
    pub timezone_name: String,
    pub dst_mode: i32,
    pub dst_manual: i32,
    pub method: i32,
    pub mathhab: i32,
    pub round: i32,
    pub extreme: i32,
    pub fajr_angle: f64,
    pub ishaa_angle: f64,
    pub adjust: [i32; 6],
    pub dhuhr_minutes: i32,
    pub maghrib_minutes: i32,
    pub athan_enabled: bool,
    pub notifications_enabled: bool,
    pub athan_visual_main: bool,
    pub athan_visual_flash: bool,
    pub hijri_offset: i32,
    pub time_format: i32,
    pub always_on_top: bool,
    pub hide_on_close: bool,
    pub launch_minimized: bool,
    pub launch_on_startup: bool,
    pub locale: String,
    pub sounds: [String; 6],
    pub athan_modes: [i32; 6],
    pub sound_files: [String; 6],
    pub athan_folder: String,
    pub athan_folders: [String; 6],
    pub volume: i32,
    pub startup_mode: i32,
    pub startup_file: String,
    pub startup_folder: String,
    pub stop_audio_on_prayer: bool,
    pub reminders_before: [i32; 6],
    pub reminders_after: [i32; 6],
    pub reminders_before_on: [bool; 6],
    pub reminders_after_on: [bool; 6],
    pub reminders_before_fixed: [i32; 6],
    pub reminders_fixed_on: [bool; 6],
    pub custom_sound_folder: String,
    pub iqama: [i32; 6],
    pub iqama_on: [bool; 6],
    pub reminder_visual_notification: bool,
    pub reminder_visual_main: bool,
    pub reminder_visual_flash: bool,
    pub reminder_audio_mode: i32,
    pub reminder_sound: String,
    pub reminder_folder: String,
    pub qibla_clockwise: bool,
    pub lock_on_pray_now: bool,
    pub screensaver_on_pray_now: bool,
    pub show_splash: bool,
    pub dbus_enabled: bool,
    pub dbus_interval: i32,
    pub masjid_screen: i32,
    pub show_qiblah: bool,
    pub hijri_calendar: bool,
    /// Automatic sunnah readings: master switch, how long to wait after the
    /// iqama before continuing an interrupted reading, and the schedule
    /// itself.  The recordings ship with Namaz; there is no folder setting.
    pub sunnah_enabled: bool,
    pub sunnah_resume_minutes: i32,
    /// Continue a reading that was interrupted by a shutdown or reboot.
    pub sunnah_continue_after_restart: bool,
    /// How long after the last heartbeat a saved reading may be resumed.
    pub sunnah_continue_minutes: i32,
    /// Schema version of the sunnah schedule.  Version 2 moved the readings
    /// after the obligatory prayers to the journal confirmation time; version
    /// 3 moved the Friday Al-Kahf reading from Fajr to Dhuhr; version 4 moved
    /// the Friday As-Sajda/Al-Insan reading onto the regular Fajr moment so
    /// both form one reading with a single isti'adha.
    pub sunnah_schedule_version: u32,
    pub sunnah_items: Vec<sunnah::SunnahItem>,
}

fn default_sounds() -> [String; 6] {
    [
        "ADHAN".into(),
        String::new(), // Shuruq is sunrise, not an athan.
        "ADHAN".into(),
        "ADHAN".into(),
        "ADHAN".into(),
        "ADHAN".into(),
    ]
}

impl Default for Config {
    fn default() -> Self {
        Self {
            city: "Palembang | (ID25), Indonesia".into(),
            province: String::new(),
            latitude: -2.9055,
            longitude: 104.7612,
            timezone: 7.0,
            timezone_name: String::new(),
            dst_mode: 0,
            dst_manual: 0,
            method: 1,
            mathhab: 1,
            round: 2,
            extreme: 5,
            fajr_angle: 20.0,
            ishaa_angle: 18.0,
            adjust: [0; 6],
            dhuhr_minutes: 2,
            maghrib_minutes: 2,
            athan_enabled: true,
            notifications_enabled: true,
            athan_visual_main: false,
            athan_visual_flash: false,
            hijri_offset: 0,
            time_format: 0,
            always_on_top: true,
            hide_on_close: false,
            launch_minimized: false,
            launch_on_startup: false,
            locale: "system".into(),
            sounds: default_sounds(),
            athan_modes: [1, 0, 1, 1, 1, 1],
            sound_files: Default::default(),
            athan_folder: String::new(),
            athan_folders: Default::default(),
            volume: 90,
            startup_mode: 1,
            startup_file: String::new(),
            startup_folder: String::new(),
            stop_audio_on_prayer: false,
            reminders_before: [0; 6],
            reminders_after: [0; 6],
            reminders_before_on: [false; 6],
            reminders_after_on: [false; 6],
            reminders_before_fixed: [0; 6],
            reminders_fixed_on: [false; 6],
            custom_sound_folder: String::new(),
            iqama: [0; 6],
            iqama_on: [false; 6],
            reminder_visual_notification: true,
            reminder_visual_main: false,
            reminder_visual_flash: false,
            reminder_audio_mode: 0,
            reminder_sound: String::new(),
            reminder_folder: String::new(),
            qibla_clockwise: true,
            lock_on_pray_now: false,
            screensaver_on_pray_now: false,
            show_splash: false,
            dbus_enabled: true,
            dbus_interval: 60,
            masjid_screen: 0,
            show_qiblah: true,
            hijri_calendar: true,
            sunnah_enabled: true,
            sunnah_resume_minutes: 10,
            sunnah_continue_after_restart: true,
            sunnah_continue_minutes: 60,
            sunnah_schedule_version: 4,
            sunnah_items: sunnah::default_items(),
        }
    }
}

/// Resolve the configuration file the same way the desktop does.
///
/// `XDG_CONFIG_HOME` is what Flatpak redirects to the per-application,
/// persistent `~/.var/app/<id>/config`.  Ignoring it made the Flatpak build
/// write its settings into an ephemeral `$HOME/.config` tmpfs, so every
/// preference was lost on exit.
fn config_path_in(
    xdg_config_home: Option<&std::path::Path>,
    home: Option<&std::path::Path>,
) -> std::path::PathBuf {
    if let Some(dir) = xdg_config_home {
        if dir.is_absolute() {
            return dir.join("namaz").join("config.toml");
        }
    }
    home.unwrap_or_else(|| std::path::Path::new("."))
        .join(".config")
        .join("namaz")
        .join("config.toml")
}

fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(std::path::PathBuf::from)
}

fn config_path() -> std::path::PathBuf {
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from);
    config_path_in(xdg.as_deref(), home_dir().as_deref())
}

/// Directory that holds `config.toml` and the runtime state files.
pub(crate) fn config_directory() -> std::path::PathBuf {
    config_path()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

/// Keep settings written by older versions meaningful after a schema change.
fn migrate_config(cfg: &mut Config) {
    // The first UI used 1..4 for the extreme-latitude combo, but those values
    // are different ITL methods.  Map the old labels to the methods they
    // actually meant; the next save writes the canonical values.
    cfg.extreme = match cfg.extreme {
        1 => 10, // Middle of the night, always
        2 => 11, // Middle of the night, invalid only
        3 => 6,  // One-seventh of the night, always
        4 => 7,  // One-seventh of the night, invalid only
        other => other,
    };
    // There is no athan or iqama at sunrise.  Old defaults pointed at a
    // nonexistent SHURUQ.wav and could schedule an iqama after sunrise.
    if cfg.sounds.get(1).map(|s| s == "SHURUQ").unwrap_or(false) {
        cfg.sounds[1].clear();
        if cfg.athan_modes.get(1).copied() == Some(1) {
            cfg.athan_modes[1] = 0;
        }
    }
    cfg.iqama[1] = 0;
    cfg.iqama_on[1] = false;
    // Presets added by a newer version appear in an existing config without
    // touching the items the user already has.
    sunnah::merge_defaults(&mut cfg.sunnah_items);
    // Version 1 anchored the post-prayer readings to the computed prayer time.
    // That silently skipped the surahs when the prayer itself was performed
    // later.  Version 2 counts the offset from the journal confirmation.
    if cfg.sunnah_schedule_version < 2 {
        for item in &mut cfg.sunnah_items {
            if matches!(
                item.id.as_str(),
                "fajr" | "fajr_friday" | "dhuhr" | "asr" | "maghrib" | "ishaa"
            ) {
                item.after_confirmation = true;
            }
        }
        cfg.sunnah_schedule_version = 2;
    }
    // Version 3 moved the Friday Al-Kahf reading from Fajr to Dhuhr: the
    // Friday morning is usually spent asleep.  Only the untouched preset is
    // moved; an anchor the user chose is left alone.
    if cfg.sunnah_schedule_version < 3 {
        for item in &mut cfg.sunnah_items {
            if item.id == "friday_kahf" && item.anchor == "fajr" {
                item.anchor = "dhuhr".to_string();
            }
        }
        cfg.sunnah_schedule_version = 3;
    }
    // Version 4 made the Friday As-Sajda/Al-Insan reading share the regular
    // Fajr moment.  The old preset waited 20 minutes from the confirmation,
    // which outlived the ~6-minute Fajr reading; the second item then started
    // its own reading and repeated the isti'adha/Bismillah.  Only the
    // untouched preset value is moved.
    if cfg.sunnah_schedule_version < 4 {
        for item in &mut cfg.sunnah_items {
            if item.id == "fajr_friday" && item.offset == 20 {
                item.offset = 12;
            }
        }
        cfg.sunnah_schedule_version = 4;
    }
    cfg.sunnah_items = sunnah::sanitize(std::mem::take(&mut cfg.sunnah_items));
    cfg.sunnah_resume_minutes = cfg.sunnah_resume_minutes.clamp(0, 180);
    cfg.sunnah_continue_minutes = cfg.sunnah_continue_minutes.clamp(1, 1440);
}

fn load_config_from(path: &std::path::Path) -> Config {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                eprintln!("config: cannot read {}: {err}", path.display());
            }
            return Config::default();
        }
    };
    match toml::from_str::<Config>(&text) {
        Ok(mut cfg) => {
            migrate_config(&mut cfg);
            cfg
        }
        Err(err) => {
            eprintln!("config: cannot parse {}: {err}", path.display());
            // Keep the broken file for the user instead of silently deleting
            // it, then start from defaults so the application still runs.
            let backup = path.with_extension("toml.broken");
            let _ = std::fs::copy(path, &backup);
            Config::default()
        }
    }
}

fn load_config() -> Config {
    load_config_from(&config_path())
}

fn save_config_to(cfg: &Config, path: &std::path::Path) -> bool {
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let Ok(text) = toml::to_string_pretty(cfg) else {
        return false;
    };
    // Write atomically so an interrupted save cannot destroy the config.
    let temporary = path.with_extension("toml.tmp");
    if std::fs::write(&temporary, text).is_err() {
        return false;
    }
    if std::fs::rename(&temporary, path).is_err() {
        let _ = std::fs::remove_file(&temporary);
        return false;
    }
    true
}

fn save_config(cfg: &Config) -> bool {
    save_config_to(cfg, &config_path())
}

fn app_method(index: i32, cfg: &Config) -> Method {
    let mut m = get_method(0);
    m.extreme = cfg.extreme;
    m.mathhab = cfg.mathhab;
    m.round = cfg.round;
    match index {
        0 => {
            m.fajr_ang = cfg.fajr_angle;
            m.ishaa_ang = cfg.ishaa_angle;
        }
        1 => {
            m.fajr_ang = 19.5;
            m.ishaa_ang = 17.5;
        }
        2 => {
            m.fajr_ang = 18.0;
            m.ishaa_ang = 18.0;
        }
        3 => {
            m.fajr_ang = 18.0;
            m.ishaa_ang = 18.0;
            m.mathhab = 2;
        }
        4 => {
            m.fajr_ang = 15.0;
            m.ishaa_ang = 15.0;
        }
        5 => {
            m.fajr_ang = 18.0;
            m.ishaa_ang = 17.0;
        }
        6 => {
            // Official Umm al-Qura: Fajr at 18.5° and Ishaa 90 minutes after
            // Maghrib.  The 15° value that used to be here (ISNA's angle)
            // started Fajr about twenty minutes too late in Makkah.
            m.fajr_ang = 18.5;
            m.ishaa_ang = 0.0;
            m.ishaa_inv = 90;
        }
        7 => {
            m.fajr_ang = 19.0;
            m.ishaa_ang = 0.0;
            m.ishaa_inv = 90;
        }
        8 => {
            m.fajr_ang = 19.5;
            m.ishaa_ang = 17.5;
        }
        9 => {
            // Kemenag (Indonesia) and MUIS (Singapore).
            m.fajr_ang = 20.0;
            m.ishaa_ang = 18.0;
        }
        _ => {}
    }
    m
}

fn timezone(cfg: &Config) -> Option<chrono_tz::Tz> {
    if cfg.timezone_name.trim().is_empty() {
        return None;
    }
    cfg.timezone_name.parse::<chrono_tz::Tz>().ok()
}

fn effective_offset(cfg: &Config, date: NaiveDate) -> f64 {
    if cfg.dst_mode == 1 {
        if let Some(tz) = timezone(cfg) {
            // Use the offset in effect in the middle of the day, not at
            // 00:00: on a DST transition day the whole day's prayer times
            // must use the new offset (transitions happen at night).
            if let Some(noon) = date.and_hms_opt(12, 0, 0) {
                let local = tz.offset_from_local_datetime(&noon);
                if let Some(offset) = local.earliest().or_else(|| local.latest()) {
                    return offset.fix().local_minus_utc() as f64 / 3600.0;
                }
            }
        }
    }
    cfg.timezone
        + if cfg.dst_mode == 2 {
            cfg.dst_manual.clamp(0, 1) as f64
        } else {
            0.0
        }
}

/// Absolute UTC timestamp of a local time-of-day on `date`.
///
/// The prayer engine returns seconds since local midnight; the tracker needs
/// an absolute instant so deadlines across midnight and DST changes stay
/// correct.
fn epoch_for(cfg: &Config, date: NaiveDate, seconds: i64) -> i64 {
    let offset = (effective_offset(cfg, date) * 3600.0).round() as i64;
    let naive =
        date.and_hms_opt(0, 0, 0).expect("valid midnight") + ChronoDuration::seconds(seconds);
    naive.and_utc().timestamp() - offset
}

/// Witr window for the night that starts with this day's Maghrib.
///
/// The prayer itself may be performed from Ishaa until the next Fajr, and the
/// reminder fires at the beginning of the last third of that night.
fn witr_json(cfg: &Config, date: NaiveDate, secs: &[Option<u32>; 6]) -> Value {
    let unavailable = json!({
        "available": false,
        "epoch": Value::Null,
        "start_epoch": Value::Null,
        "deadline_epoch": Value::Null,
        "date": Value::Null,
    });
    let (Some(maghrib), Some(isha)) = (secs[4], secs[5]) else {
        return unavailable;
    };
    let next = date + ChronoDuration::days(1);
    let next_times = get_prayer_times(
        &location(cfg, next),
        &method(cfg),
        &Date::new(next.year(), next.month() as i32, next.day() as i32),
    );
    let Some(fajr) = next_times[0].seconds_of_day() else {
        return unavailable;
    };
    let night_start = epoch_for(cfg, date, maghrib as i64);
    let night_end = epoch_for(cfg, next, fajr as i64);
    if night_end <= night_start {
        return unavailable;
    }
    let last_third = night_end - (night_end - night_start) / 3;
    let offset = (effective_offset(cfg, next) * 3600.0).round() as i64;
    let date_text = chrono::DateTime::from_timestamp(last_third + offset, 0)
        .map(|value| value.date_naive().format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| next.format("%Y-%m-%d").to_string());
    json!({
        "available": true,
        "epoch": last_third,
        "start_epoch": epoch_for(cfg, date, isha as i64),
        "deadline_epoch": night_end,
        "date": date_text,
    })
}

fn local_now(cfg: &Config) -> chrono::DateTime<FixedOffset> {
    let utc = Utc::now();
    if cfg.dst_mode == 1 {
        if let Some(tz) = timezone(cfg) {
            return utc.with_timezone(&tz).fixed_offset();
        }
    }
    let seconds = (effective_offset(cfg, utc.date_naive()) * 3600.0).round() as i32;
    let offset = FixedOffset::east_opt(seconds)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset"));
    utc.with_timezone(&offset)
}

fn location(cfg: &Config, date: NaiveDate) -> Location {
    Location {
        degree_lat: cfg.latitude,
        degree_long: cfg.longitude,
        gmt_diff: effective_offset(cfg, date),
        dst: 0,
        sea_level: 0.0,
        pressure: 1010.0,
        temperature: 10.0,
    }
}

fn method(cfg: &Config) -> Method {
    let mut conf = app_method(cfg.method, cfg);
    conf.offset = 1;
    for i in 0..6 {
        conf.off_list[i] = cfg.adjust[i] as f64;
    }
    conf.off_list[2] += cfg.dhuhr_minutes as f64;
    conf.off_list[4] += cfg.maghrib_minutes as f64;
    conf
}

fn format_original_time(seconds: u32) -> String {
    let seconds = seconds % (24 * 3600);
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    let suffix = if h < 12 { "AM" } else { "PM" };
    let hour = match h % 12 {
        0 => 12,
        value => value,
    };
    format!("{hour}:{m:02}:{s:02} {suffix}")
}

/// Format a compass bearing (clockwise from true north) as cardinal text.
fn qibla_cardinal(bearing: f64) -> String {
    let bearing = bearing.rem_euclid(360.0);
    if bearing < 90.0 {
        format!("North {bearing:.2}° East")
    } else if bearing < 180.0 {
        format!("East {:.2}° South", bearing - 90.0)
    } else if bearing < 270.0 {
        format!("South {:.2}° West", bearing - 180.0)
    } else {
        format!("West {:.2}° North", 360.0 - bearing)
    }
}

fn format_date_long(date: NaiveDate) -> String {
    format!(
        "{}, {} {}, {}",
        date.format("%A"),
        MONTHS_EN[(date.month() - 1) as usize],
        date.day(),
        date.year()
    )
}

fn is_russian(cfg: &Config) -> bool {
    if cfg.locale.starts_with("ru") {
        return true;
    }
    if cfg.locale == "system" {
        // POSIX precedence: LC_ALL overrides LC_MESSAGES, which overrides LANG.
        let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|key| std::env::var(key).ok())
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        return lang.starts_with("ru");
    }
    false
}

fn localized_prayer(cfg: &Config, index: usize) -> String {
    if is_russian(cfg) {
        ["Фаджр", "Шурук", "Зухр", "Аср", "Магриб", "Иша"]
            .get(index)
            .unwrap_or(&"")
            .to_string()
    } else {
        PRAYER_LABELS.get(index).unwrap_or(&"").to_string()
    }
}

fn reminder_title(cfg: &Config, key: &str) -> String {
    if is_russian(cfg) {
        match key {
            "reminder" => "Напоминание Namaz".to_string(),
            _ => "Namaz".to_string(),
        }
    } else {
        match key {
            "reminder" => "Namaz Reminder".to_string(),
            _ => "Namaz".to_string(),
        }
    }
}

/// Handles of the desktop notifications posted by the core.  The frontend
/// asks the core to close them on quit; otherwise a notification with an
/// outdated prayer time would stay on screen after Namaz has exited.
fn shown_notifications() -> &'static Mutex<Vec<notify_rust::NotificationHandle>> {
    static SHOWN: OnceLock<Mutex<Vec<notify_rust::NotificationHandle>>> = OnceLock::new();
    SHOWN.get_or_init(|| Mutex::new(Vec::new()))
}

/// Critical urgency: prayer reminders behave like alarms (the adhan audio is
/// already playing).  Plasma 6 suppresses normal-urgency popups while a
/// fullscreen window is focused or Do-Not-Disturb is enabled; critical
/// notifications are delivered in both cases.
///
/// Namaz keeps a single notification slot.  The daemon leaves a critical
/// notification on screen until it is dismissed, so every new reminder has to
/// close the previous one; otherwise the countdown for each past prayer piles
/// up next to the current one.  The frontend closes the journal notification
/// around its own calls for the same reason.
fn show_notification(title: &str, body: &str) {
    close_notifications();
    let handle = notify_rust::Notification::new()
        .appname("Namaz")
        .icon("io.github.ikhlasulov.Namaz")
        .summary(title)
        .body(body)
        .hint(notify_rust::Hint::Urgency(notify_rust::Urgency::Critical))
        .show();
    if let Ok(handle) = handle {
        if let Ok(mut shown) = shown_notifications().lock() {
            shown.push(handle);
        }
    }
}

/// Informational notification for the start of a sunnah reading.
///
/// It does not replace a prayer notification and uses normal urgency: the
/// recitation is background audio, not an alarm.  The handle still lives in
/// the same list, so quitting Namaz or closing the journal reminder cannot
/// leave it on screen.
fn show_reading_notification(title: &str, body: &str) {
    let handle = notify_rust::Notification::new()
        .appname("Namaz")
        .icon("io.github.ikhlasulov.Namaz")
        .summary(title)
        .body(body)
        .hint(notify_rust::Hint::Urgency(notify_rust::Urgency::Normal))
        .show();
    if let Ok(handle) = handle {
        if let Ok(mut shown) = shown_notifications().lock() {
            shown.push(handle);
        }
    }
}

/// Close every notification this process posted through `show_notification`.
pub fn close_notifications() {
    if let Ok(mut shown) = shown_notifications().lock() {
        for handle in shown.drain(..) {
            handle.close();
        }
    }
}

fn push_reminder_event(
    events: &mut Vec<Value>,
    title: &str,
    body: String,
    visual: bool,
    notifications_enabled: bool,
) {
    if visual && notifications_enabled {
        show_notification(title, &body);
    }
    events.push(json!({
        "type": "reminder",
        "title": title,
        "body": body,
    }));
}

/// How late an event may still be delivered.
///
/// A muadhdhin does not start the adhan ten minutes after the prayer time, so
/// Namaz uses a strict few-second window.  This absorbs normal timer jitter
/// and a short UI stall, but never replays a stale athan, iqama or reminder
/// when the application starts late or the machine wakes from sleep.
const EVENT_GRACE_SECONDS: i64 = 5;

/// How late an automatic sunnah reading may still start.
///
/// A reading is not an alarm: when the machine wakes from a short sleep or the
/// UI stalls for a moment, the recitation should still happen.  Five minutes
/// is short enough that a reading missed hours ago is never replayed, which is
/// the same rule the athan follows.
const SUNNAH_GRACE_SECONDS: i64 = 300;

/// How long the core keeps trying to resume an interrupted reading when
/// something else (a reminder sound, a preview) is still playing.
const SUNNAH_RESUME_RETRY_SECONDS: i64 = 600;

fn event_time(date: NaiveDate, seconds: i64) -> NaiveDateTime {
    date.and_hms_opt(0, 0, 0)
        .unwrap_or_else(|| date.and_hms_opt(12, 0, 0).expect("valid noon"))
        + ChronoDuration::seconds(seconds)
}

/// Convert a wall-clock time in the current offset to a Unix timestamp.
fn epoch_of_local(now: &chrono::DateTime<FixedOffset>, at: NaiveDateTime) -> i64 {
    at.and_utc().timestamp() - now.offset().local_minus_utc() as i64
}

/// Convert a Unix timestamp back to wall-clock time in the current offset.
fn local_naive_from_epoch(
    now: &chrono::DateTime<FixedOffset>,
    epoch: i64,
) -> Option<NaiveDateTime> {
    chrono::DateTime::<Utc>::from_timestamp(epoch, 0)
        .map(|utc| utc.naive_utc() + ChronoDuration::seconds(now.offset().local_minus_utc() as i64))
}

/// Beginning of the next obligatory prayer after `index` on `date`.
///
/// Fajr's next prayer is Dhuhr, not sunrise: a reading may legitimately
/// continue into the morning.  Ishaa belongs to `date` and looks at the
/// next day's Fajr.
fn next_prayer_time(cfg: &Config, date: NaiveDate, index: usize) -> Option<NaiveDateTime> {
    let (target_date, target_index) = match index {
        0 => (date, 2),                           // Fajr -> Dhuhr
        2 => (date, 3),                           // Dhuhr -> Asr
        3 => (date, 4),                           // Asr -> Maghrib
        4 => (date, 5),                           // Maghrib -> Ishaa
        5 => (date + ChronoDuration::days(1), 0), // Ishaa -> Fajr
        _ => return None,
    };
    let times = get_prayer_times(
        &location(cfg, target_date),
        &method(cfg),
        &Date::new(
            target_date.year(),
            target_date.month() as i32,
            target_date.day() as i32,
        ),
    );
    let seconds = times[target_index].seconds_of_day()? as i64;
    Some(event_time(target_date, seconds))
}

/// Absolute (not time-of-day) due check.  This is what makes events that
/// cross midnight, and events missed while the machine was asleep, reliable.
fn due_at(now: NaiveDateTime, at: NaiveDateTime, grace_seconds: i64) -> bool {
    let diff = (now - at).num_seconds();
    diff >= 0 && diff <= grace_seconds.max(0)
}

/// Index of the prayer that is currently in effect.
///
/// Between midnight and Fajr the previous day's Ishaa is still the current
/// prayer, hence the default 5.  When Ishaa is unavailable (polar day or
/// night) there is no current prayer at all.
fn current_prayer_index(secs: &[Option<u32>; 6], now_sec: i64) -> i32 {
    let mut index: i32 = if secs[5].is_some() { 5 } else { -1 };
    for i in [0usize, 2, 3, 4, 5] {
        if let Some(s) = secs[i] {
            if (s as i64) <= now_sec {
                index = i as i32;
            }
        }
    }
    index
}

fn hijri_for(date: NaiveDate, offset: i32) -> (i32, u32, u32) {
    let shifted = date + ChronoDuration::days(offset as i64);
    let g = hijridate::Gregorian::new(shifted.year(), shifted.month() as u8, shifted.day() as u8);
    match g {
        Ok(g) => {
            let h = g.to_hijri();
            (h.year(), u32::from(h.month()), u32::from(h.day()))
        }
        Err(_) => (0, 0, 0),
    }
}

fn hijri_month_bounds(year: i32, month: u32) -> Option<(NaiveDate, u32)> {
    let h = hijridate::Hijri::new(year, month as u8, 1).ok()?;
    let g = h.to_gregorian();
    Some((
        NaiveDate::from_ymd_opt(g.year(), u32::from(g.month()), u32::from(g.day()))?,
        u32::from(h.month_length()),
    ))
}

fn hijri_text(date: NaiveDate, offset: i32) -> String {
    let (hy, hm, hd) = hijri_for(date, offset);
    let month = HIJRI_MONTHS[(hm.saturating_sub(1) as usize).min(11)];
    format!("{}, {} {}, {}", date.format("%A"), month, hd, hy)
}

fn month_cells(start: NaiveDate, days: u32, selected: NaiveDate, today: NaiveDate) -> Vec<Value> {
    let first_wd = start.weekday().num_days_from_sunday() as i32;
    let weeks = ((first_wd + days as i32 + 6) / 7).max(4);
    let mut cells = Vec::with_capacity((weeks * 7) as usize);
    for i in 0..weeks * 7 {
        let day = i - first_wd + 1;
        let in_month = day >= 1 && day <= days as i32;
        let date = if in_month {
            Some(start + ChronoDuration::days((day - 1) as i64))
        } else {
            None
        };
        cells.push(json!({
            "day": if in_month { day } else { 0 },
            "inMonth": in_month,
            "selected": date.map(|d| d == selected).unwrap_or(false),
            "today": date.map(|d| d == today).unwrap_or(false),
            "iso": date.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
        }));
    }
    cells
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|next| {
            NaiveDate::from_ymd_opt(year, month, 1)
                .map(|first| next.signed_duration_since(first).num_days() as u32)
        })
        .unwrap_or(30)
}

fn days_in_year(year: i32) -> u32 {
    NaiveDate::from_ymd_opt(year, 12, 31)
        .map(|date| date.ordinal())
        .unwrap_or(365)
}

fn hijri_iso(date: NaiveDate, offset: i32) -> String {
    let (year, month, day) = hijri_for(date, offset);
    if year == 0 {
        String::new()
    } else {
        format!("{year:04}-{month:02}-{day:02}")
    }
}

fn csv_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

/// A reading that waits for its offset after a journal confirmation.
///
/// The confirmation itself is owned by the Qt tracker; the core only keeps
/// the resulting moments.  The queue is written to `sunnah-pending.json` so a
/// confirmation is not lost when Namaz closes before the offset elapses.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingSunnah {
    item: String,
    /// Calendar date of the prayer (Ishaa keeps the previous day).
    date: NaiveDate,
    due: NaiveDateTime,
    /// Unix time of the journal confirmation.
    confirmed_at: i64,
    key: String,
}

/// Rebuild the pending queue from the state file.
///
/// The due moment is recomputed from the stored confirmation and the current
/// schedule: an edited offset applies, a disabled item is dropped, and a
/// confirmation whose prayer window is already over schedules nothing.
fn restore_pending(
    cfg: &Config,
    state: sunnah::PendingState,
    now: &chrono::DateTime<FixedOffset>,
) -> Vec<PendingSunnah> {
    let today = now.date_naive();
    let now_naive = now.naive_local();
    let mut out = Vec::new();
    for entry in state.items {
        let Ok(date) = NaiveDate::parse_from_str(&entry.date, "%Y-%m-%d") else {
            continue;
        };
        // A confirmation belongs to today or to yesterday's Ishaa.  Anything
        // else is a stale file that must not fire.
        let age = (today - date).num_days();
        if !(0..=1).contains(&age) {
            continue;
        }
        let Some(confirmed_at) = local_naive_from_epoch(now, entry.confirmed_at) else {
            continue;
        };
        let Some(item) = cfg.sunnah_items.iter().find(|item| item.id == entry.item) else {
            continue;
        };
        let Some(index) = sunnah::anchor_index(&item.anchor) else {
            continue;
        };
        let friday = date.weekday() == chrono::Weekday::Fri;
        if !item.enabled || !item.after_confirmation || !sunnah::day_matches(&item.day, friday) {
            continue;
        }
        let Some(due) = sunnah::after_confirmation_at(
            confirmed_at,
            item.offset,
            next_prayer_time(cfg, date, index),
        ) else {
            continue;
        };
        // A due moment far in the future cannot come from a real
        // confirmation; do not let a hand-edited file schedule a reading days
        // from now.
        if due > now_naive + ChronoDuration::days(1) {
            continue;
        }
        // Already past the grace window: the reading would be stale, exactly
        // like an adhan missed hours ago.
        if due < now_naive - ChronoDuration::seconds(SUNNAH_GRACE_SECONDS) {
            continue;
        }
        out.push(PendingSunnah {
            item: item.id.clone(),
            date,
            due,
            confirmed_at: entry.confirmed_at,
            key: entry.key,
        });
    }
    out.sort_by(|a, b| (a.date, a.item.as_str(), a.due).cmp(&(b.date, b.item.as_str(), b.due)));
    out.dedup_by(|a, b| a.item == b.item && a.date == b.date);
    out
}

/// State file representation of the pending queue.
fn pending_state(pending: &[PendingSunnah]) -> sunnah::PendingState {
    sunnah::PendingState {
        version: sunnah::PENDING_VERSION,
        items: pending
            .iter()
            .map(|pending| sunnah::PendingReading {
                item: pending.item.clone(),
                date: pending.date.format("%Y-%m-%d").to_string(),
                confirmed_at: pending.confirmed_at,
                key: pending.key.clone(),
            })
            .collect(),
    }
}

/// Path of the pending queue file.  Tests point it at their own directory so
/// they never touch the user's `config.toml` directory.
fn pending_state_path(state_dir: Option<&std::path::Path>) -> std::path::PathBuf {
    match state_dir {
        Some(dir) => dir.join("sunnah-pending.json"),
        None => sunnah::pending_path(),
    }
}

pub struct Core {
    pub cfg: Config,
    pub selected: NaiveDate,
    pub view: i32,
    seen_events: std::collections::HashSet<String>,
    last_date: NaiveDate,
    /// Bit `i` suppresses the core's plain prayer notification for time index
    /// `i` while the tracker shows its own notification with Confirm/Skip.
    /// Runtime only: never written to `config.toml`.
    tracker_mask: u32,
    /// When an interrupted sunnah reading continues after the prayer.
    /// Runtime only; never written to `config.toml`.
    sunnah_resume_at: Option<NaiveDateTime>,
    /// Reading loaded from the restart state file, waiting for the
    /// speakers to be free.
    sunnah_saved: Option<sunnah::SavedReading>,
    /// True while a state file exists and should be removed when the
    /// reading ends or the feature is disabled.
    sunnah_have_state: bool,
    /// Last heartbeat (Unix time) written to the state file.
    sunnah_last_save: Option<i64>,
    /// Schedule keys consumed by the current reading, so a restart cannot
    /// append the same item twice.
    sunnah_current_keys: Vec<String>,
    /// Last schedule item appended to the current reading.
    sunnah_current_item: String,
    /// Confirmation-anchored readings waiting for their offset.
    sunnah_pending: Vec<PendingSunnah>,
    /// True when `sunnah_pending` differs from `sunnah-pending.json` and must
    /// be written on the next tick.
    sunnah_pending_dirty: bool,
    /// Directory for runtime state files.  `None` means the user's config
    /// directory; unit tests point it at a temporary directory.
    state_dir: Option<std::path::PathBuf>,
}

impl Core {
    pub fn new() -> Self {
        let cfg = load_config();
        let now = local_now(&cfg);
        let today = now.date_naive();
        let continuation_allowed =
            cfg.sunnah_enabled && cfg.athan_enabled && cfg.sunnah_continue_after_restart;
        let saved = if continuation_allowed {
            sunnah::load_reading().filter(|saved| {
                cfg.sunnah_items
                    .iter()
                    .find(|item| item.id == saved.item)
                    .map(|item| item.enabled)
                    .unwrap_or(false)
            })
        } else {
            None
        };
        // A state file that cannot be continued is useless; drop it so an old
        // position is never replayed days later.
        if saved.is_none() {
            sunnah::clear_reading();
        }
        let have_state = saved.is_some();
        // A confirmed prayer whose offset did not elapse before the restart
        // is still owed its reading.  The file is reconciled below: entries
        // that expire, disappear from the schedule or were already played are
        // dropped on the first tick.
        let pending_allowed = cfg.sunnah_enabled && cfg.athan_enabled;
        let pending_file = pending_state_path(None);
        let mut pending_dirty = false;
        let pending = if pending_allowed && pending_file.is_file() {
            pending_dirty = true;
            sunnah::load_pending_from(&pending_file)
                .map(|state| restore_pending(&cfg, state, &now))
                .unwrap_or_default()
        } else {
            if !pending_allowed {
                sunnah::clear_pending_from(&pending_file);
            }
            Vec::new()
        };
        Self {
            cfg,
            selected: today,
            view: 0,
            seen_events: std::collections::HashSet::new(),
            last_date: today,
            tracker_mask: 0,
            sunnah_resume_at: None,
            sunnah_saved: saved,
            sunnah_have_state: have_state,
            sunnah_last_save: None,
            sunnah_current_keys: Vec::new(),
            sunnah_current_item: String::new(),
            sunnah_pending: pending,
            sunnah_pending_dirty: pending_dirty,
            state_dir: None,
        }
    }

    fn now(&self) -> chrono::DateTime<FixedOffset> {
        local_now(&self.cfg)
    }

    pub fn day_json(&self) -> Value {
        self.day_json_for(self.selected, self.now())
    }

    /// Today's state, regardless of the date currently selected in the UI.
    /// The tray icon must keep showing the real next prayer while the user is
    /// browsing another day in the calendar.
    pub fn today_json(&self) -> Value {
        let now = self.now();
        self.day_json_for(now.date_naive(), now)
    }

    /// Times for an arbitrary date without changing the date selected in the
    /// UI.  The tracker uses this for `Fajr(D+1)` deadlines and for backfilling
    /// days when the application was closed.
    pub fn day_json_for_date(&self, date: NaiveDate) -> Value {
        self.day_json_for(date, self.now())
    }

    /// True when the tracker owns the notification for this time index.
    pub fn tracker_notification_masked(&self, index: usize) -> bool {
        (self.tracker_mask & (1u32 << index)) != 0
    }

    fn day_json_for(&self, selected: NaiveDate, now: chrono::DateTime<FixedOffset>) -> Value {
        let today = now.date_naive();
        let cfg = &self.cfg;
        let loc = location(cfg, selected);
        let conf = method(cfg);
        let date = Date::new(
            selected.year(),
            selected.month() as i32,
            selected.day() as i32,
        );
        let times = get_prayer_times(&loc, &conf, &date);
        let secs: [Option<u32>; 6] = [
            times[0].seconds_of_day(),
            times[1].seconds_of_day(),
            times[2].seconds_of_day(),
            times[3].seconds_of_day(),
            times[4].seconds_of_day(),
            times[5].seconds_of_day(),
        ];

        let mut time_values = Vec::with_capacity(6);
        for seconds in secs {
            time_values.push(json!({
                "text": seconds.map(format_original_time).unwrap_or_else(|| "N/A".into()),
                "short": seconds.map(|s| format!("{:02}:{:02}", s / 3600, (s % 3600) / 60))
                    .unwrap_or_else(|| "N/A".into()),
                "seconds": seconds,
                // Absolute UTC instant, so the tracker does not have to repeat
                // the DST/offset logic of the prayer engine.
                "epoch": seconds.map(|s| epoch_for(cfg, selected, s as i64)),
            }));
        }

        let now_sec = now.time().num_seconds_from_midnight() as i64;
        let is_today = selected == today;
        let mut next_at: Option<(i32, i64, String, NaiveDateTime)> = None;
        if is_today {
            for i in [0usize, 2, 3, 4, 5] {
                if let Some(s) = secs[i] {
                    if (s as i64) > now_sec {
                        next_at = Some((
                            i as i32,
                            s as i64,
                            PRAYER_LABELS[i].to_string(),
                            event_time(selected, s as i64),
                        ));
                        break;
                    }
                }
            }
            if next_at.is_none() {
                // Tomorrow's Fajr may be on the other side of a DST change,
                // so compute it from that date instead of reusing today's
                // Location.
                let next_date = selected + ChronoDuration::days(1);
                let next_times = get_prayer_times(
                    &location(cfg, next_date),
                    &conf,
                    &Date::new(
                        next_date.year(),
                        next_date.month() as i32,
                        next_date.day() as i32,
                    ),
                );
                if let Some(seconds) = next_times[0].seconds_of_day() {
                    next_at = Some((
                        0,
                        seconds as i64,
                        "Fajr".to_string(),
                        event_time(next_date, seconds as i64),
                    ));
                }
            }
        }
        let (next_idx, next_sec, next_name, next_diff) = match next_at {
            // Absolute difference, so the countdown stays correct when the
            // next prayer is on the other side of a DST transition.
            Some((index, seconds, name, at)) => {
                (index, seconds, name, (at - now.naive_local()).num_seconds())
            }
            None => (-1, 0, String::new(), -1),
        };

        let current_idx = if is_today {
            current_prayer_index(&secs, now_sec)
        } else {
            -1
        };
        let prev_sec = if current_idx >= 0 {
            secs[current_idx as usize].unwrap_or(0) as i64
        } else {
            0
        };
        let total = (next_sec - prev_sec).rem_euclid(24 * 3600).max(1);
        let elapsed = (now_sec - prev_sec).rem_euclid(24 * 3600);
        let remaining = if is_today && next_idx >= 0 {
            1.0 - (elapsed as f64 / total as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let q = get_north_qibla(&loc);
        // ITL returns a signed angle where positive values point west of true
        // north.  The compass bearing (clockwise from north) is 360 - q.
        // The JSON always carries the compass bearing; the UI chooses whether
        // to render it as a number or as cardinal text.
        let compass = (360.0 - q).rem_euclid(360.0);
        let bearing = compass;
        let current_name = if current_idx >= 0 {
            PRAYER_LABELS[current_idx as usize]
        } else {
            ""
        };
        let window_title = if current_idx >= 0 {
            format!("Namaz - Current Prayer is {current_name}")
        } else {
            "Namaz".to_string()
        };
        let (hijri_year, hijri_month, hijri_day) = hijri_for(selected, cfg.hijri_offset);
        let hijri = hijri_text(selected, cfg.hijri_offset);
        let date_text = format_date_long(selected);
        let date_line = if cfg.hijri_calendar {
            format!("{date_text} / {hijri}")
        } else {
            date_text.clone()
        };

        json!({
            "ok": true,
            "date": {
                "iso": selected.format("%Y-%m-%d").to_string(),
                "text": date_text,
                "hijri": hijri,
                "hijriYear": hijri_year,
                "hijriMonth": hijri_month,
                "hijriDay": hijri_day,
                "showHijri": cfg.hijri_calendar,
                "line": date_line,
                "friday": selected.weekday() == chrono::Weekday::Fri,
                "today": is_today,
            },
            "now": {
                "text": format_original_time(now_sec as u32),
                "seconds": now_sec,
            },
            "times": time_values,
            "witr": witr_json(cfg, selected, &secs),
            "next": {
                "index": next_idx,
                "name": next_name,
                "seconds": if is_today && next_idx >= 0 { next_sec } else { -1 },
                "time": if is_today && next_idx >= 0 { format_original_time(next_sec as u32) } else { String::new() },
                "countdown": if is_today && next_idx >= 0 { format!("{}h{:02}m{:02}s", next_diff / 3600, (next_diff % 3600) / 60, next_diff % 60) } else { String::new() },
                "remaining": if is_today && next_idx >= 0 { next_diff } else { -1 },
                "progress": if is_today && next_idx >= 0 { remaining } else { 0.0 },
            },
            "current": {
                "index": current_idx,
                "name": current_name,
                "windowTitle": window_title,
            },
            "qibla": {
                "bearing": bearing,
                "text": format!("{bearing:.2}°"),
                "compass": compass,
                "compassText": format!("{compass:.2}°"),
                // Cardinal text is always expressed as a compass bearing so
                // it stays correct when the numeric representation changes.
                "cardinal": qibla_cardinal(compass),
                "clockwise": cfg.qibla_clockwise,
            },
            "iqama": cfg.iqama,
            "iqamaOn": cfg.iqama_on,
            "city": cfg.city.replace(" | ", ", "),
            "showQiblah": cfg.show_qiblah,
            "view": self.view,
        })
    }

    pub fn month_json(&self) -> Value {
        let selected = self.selected;
        let today = self.now().date_naive();
        let (hy, hm, _) = hijri_for(selected, self.cfg.hijri_offset);
        let start =
            NaiveDate::from_ymd_opt(selected.year(), selected.month(), 1).expect("valid month");
        let cells_g = month_cells(
            start,
            days_in_month(selected.year(), selected.month()),
            selected,
            today,
        );
        let (cells_h, title_h) = if let Some((hstart_actual, hdays)) = hijri_month_bounds(hy, hm) {
            // `hijri_for` shifts the Gregorian date by hijri_offset, so the
            // grid must shift the month start back by the same amount.
            let hstart = hstart_actual - ChronoDuration::days(self.cfg.hijri_offset as i64);
            (
                month_cells(hstart, hdays, selected, today),
                format!(
                    "{} {}",
                    HIJRI_MONTHS[(hm.saturating_sub(1) as usize).min(11)],
                    hy
                ),
            )
        } else {
            (cells_g.clone(), String::new())
        };
        json!({
            "titleG": format!("{} {}", MONTHS_EN[(selected.month() - 1) as usize], selected.year()),
            "titleH": title_h,
            "selectedLabel": selected.format("%b %-d").to_string(),
            "selectedIso": selected.format("%Y-%m-%d").to_string(),
            "month": selected.month(),
            "year": selected.year(),
            "hijriYear": hy,
            "hijriMonth": hm,
            "cellsG": cells_g,
            "cellsH": cells_h,
        })
    }

    pub fn year_json(&self) -> Value {
        let selected = self.selected;
        let today = self.now().date_naive();
        let conf = method(&self.cfg);
        let mut rows = Vec::with_capacity(365);
        for i in 0..365 {
            let d = selected + ChronoDuration::days(i);
            let date = Date::new(d.year(), d.month() as i32, d.day() as i32);
            let loc = location(&self.cfg, d);
            let t = get_prayer_times(&loc, &conf, &date);
            let mut row = json!({
                "date": d.format("%b %-d").to_string(),
                "iso": d.format("%Y-%m-%d").to_string(),
                "current": d == today,
            });
            for (idx, name) in PRAYER_LABELS.iter().enumerate() {
                row[name.to_lowercase()] = json!(t[idx]
                    .seconds_of_day()
                    .map(|s| format!("{:02}:{:02}", s / 3600, (s % 3600) / 60))
                    .unwrap_or_else(|| "N/A".into()));
            }
            rows.push(row);
        }
        json!({
            "title": format!(
                "{} - {}",
                format_date_long(selected),
                format_date_long(selected + ChronoDuration::days(364))
            ),
            "startIso": selected.format("%Y-%m-%d").to_string(),
            // The table has 365 rows: start .. start+364.  Keep the displayed
            // end date in sync with the last row.
            "endIso": (selected + ChronoDuration::days(364)).format("%Y-%m-%d").to_string(),
            "rows": rows,
        })
    }

    /// Called once per second by the frontend.  Fires athan/reminders exactly
    /// once when their second is crossed.  The returned list describes the
    /// events so the UI can show the main window or flash the tray icon.
    pub fn tick(&mut self) -> Value {
        self.tick_at(self.now())
    }

    /// Testable variant of `tick` with an injected local time.
    pub fn tick_at(&mut self, now: chrono::DateTime<FixedOffset>) -> Value {
        let now_naive = now.naive_local();
        let today = now_naive.date();
        if today != self.last_date {
            let yesterday = (today - ChronoDuration::days(1))
                .format("%Y-%m-%d")
                .to_string();
            let today_key = today.format("%Y-%m-%d").to_string();
            self.seen_events
                .retain(|key| key.starts_with(&yesterday) || key.starts_with(&today_key));
            // If the user was looking at "today" when the date changed, follow
            // the new day.  Otherwise a long-running window would keep the old
            // date selected and show no next prayer until "Today" is pressed.
            if self.selected == self.last_date {
                self.selected = today;
            }
            self.last_date = today;
        }
        // A reading saved before a shutdown continues as soon as the output
        // is free.  It runs before the schedule so its keys are already
        // consumed and the same item cannot be appended twice.
        self.resume_saved_reading(&now);
        let mut events = Vec::new();
        let seed = (now_naive.time().num_seconds_from_midnight() as u64)
            ^ (today.num_days_from_ce() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);

        // Continue a reading that an adhan interrupted, but only after the
        // prayer itself and only while nothing else owns the speakers.
        if let Some(at) = self.sunnah_resume_at {
            let allowed = self.cfg.sunnah_enabled && self.cfg.athan_enabled;
            if !allowed {
                audio::discard_sunnah_resume();
                self.sunnah_resume_at = None;
            } else if now_naive >= at {
                if !audio::has_paused_sunnah() {
                    self.sunnah_resume_at = None;
                } else if !audio::is_athan_active() && !audio::is_playing() {
                    audio::resume_sunnah();
                    self.sunnah_resume_at = None;
                } else if (now_naive - at).num_seconds() > SUNNAH_RESUME_RETRY_SECONDS {
                    audio::discard_sunnah_resume();
                    self.sunnah_resume_at = None;
                }
            }
        }

        // Check yesterday/today/tomorrow so a reminder just before Fajr or an
        // iqama after Ishaa is handled even when it belongs to an adjacent
        // calendar day.  Events are only delivered inside the strict grace
        // window, never as a stale catch-up.
        for offset in [-1i64, 0, 1] {
            let schedule = today + ChronoDuration::days(offset);
            let date = Date::new(
                schedule.year(),
                schedule.month() as i32,
                schedule.day() as i32,
            );
            let times = get_prayer_times(&location(&self.cfg, schedule), &method(&self.cfg), &date);
            let day_key = schedule.format("%Y-%m-%d").to_string();

            for i in 0usize..6 {
                let Some(seconds) = times[i].seconds_of_day() else {
                    continue;
                };
                let seconds = seconds as i64;

                if self.cfg.reminders_before_on[i] {
                    let minutes = self.cfg.reminders_before[i];
                    if minutes > 0 {
                        let at_seconds = seconds - minutes as i64 * 60;
                        let key = format!("{day_key}:before:{i}:{at_seconds}");
                        if due_at(
                            now_naive,
                            event_time(schedule, at_seconds),
                            EVENT_GRACE_SECONDS,
                        ) && self.seen_events.insert(key)
                        {
                            let prayer = localized_prayer(&self.cfg, i);
                            let body = if is_russian(&self.cfg) {
                                format!("До молитвы {prayer} осталось {minutes} мин.")
                            } else {
                                format!("There remains {minutes} minutes until {prayer}.")
                            };
                            push_reminder_event(
                                &mut events,
                                &reminder_title(&self.cfg, "reminder"),
                                body,
                                self.cfg.reminder_visual_notification,
                                self.cfg.notifications_enabled,
                            );
                            if self.cfg.athan_enabled {
                                self.play_reminder_audio(seed);
                            }
                        }
                    }
                }

                if self.cfg.reminders_fixed_on[i] {
                    let at_seconds = self.cfg.reminders_before_fixed[i] as i64 * 60;
                    let key = format!("{day_key}:fixed:{i}:{at_seconds}");
                    if due_at(
                        now_naive,
                        event_time(schedule, at_seconds),
                        EVENT_GRACE_SECONDS,
                    ) && self.seen_events.insert(key)
                    {
                        let prayer = localized_prayer(&self.cfg, i);
                        let at_text = if is_russian(&self.cfg) {
                            format!(
                                "{:02}:{:02}",
                                (at_seconds / 3600) % 24,
                                (at_seconds % 3600) / 60
                            )
                        } else {
                            format_original_time(at_seconds as u32)
                        };
                        let body = if is_russian(&self.cfg) {
                            format!("Фиксированное напоминание для {prayer} в {at_text}.")
                        } else {
                            format!("Fixed reminder for {prayer} at {at_text}.")
                        };
                        push_reminder_event(
                            &mut events,
                            &reminder_title(&self.cfg, "reminder"),
                            body,
                            self.cfg.reminder_visual_notification,
                            self.cfg.notifications_enabled,
                        );
                        if self.cfg.athan_enabled {
                            self.play_reminder_audio(seed);
                        }
                    }
                }

                if self.cfg.reminders_after_on[i] {
                    let minutes = self.cfg.reminders_after[i];
                    if minutes > 0 {
                        let at_seconds = seconds + minutes as i64 * 60;
                        let key = format!("{day_key}:after:{i}:{at_seconds}");
                        if due_at(
                            now_naive,
                            event_time(schedule, at_seconds),
                            EVENT_GRACE_SECONDS,
                        ) && self.seen_events.insert(key)
                        {
                            let prayer = localized_prayer(&self.cfg, i);
                            let body = if is_russian(&self.cfg) {
                                format!("С момента молитвы {prayer} прошло {minutes} мин.")
                            } else {
                                format!("It has been {minutes} minutes since {prayer}.")
                            };
                            push_reminder_event(
                                &mut events,
                                &reminder_title(&self.cfg, "reminder"),
                                body,
                                self.cfg.reminder_visual_notification,
                                self.cfg.notifications_enabled,
                            );
                            if self.cfg.athan_enabled {
                                self.play_reminder_audio(seed);
                            }
                        }
                    }
                }

                // Sunrise (index 1) has no iqama or athan.
                if i != 1 && self.cfg.iqama_on[i] && self.cfg.iqama[i] > 0 {
                    let at_seconds = seconds + self.cfg.iqama[i] as i64 * 60;
                    let key = format!("{day_key}:iqama:{i}:{at_seconds}");
                    if due_at(
                        now_naive,
                        event_time(schedule, at_seconds),
                        EVENT_GRACE_SECONDS,
                    ) && self.seen_events.insert(key)
                    {
                        let prayer = localized_prayer(&self.cfg, i);
                        let body = if is_russian(&self.cfg) {
                            format!("Икама для молитвы {prayer}.")
                        } else {
                            format!("Iqama for {prayer}.")
                        };
                        push_reminder_event(
                            &mut events,
                            &reminder_title(&self.cfg, "namaz"),
                            body,
                            self.cfg.reminder_visual_notification,
                            self.cfg.notifications_enabled,
                        );
                        if self.cfg.athan_enabled {
                            self.play_reminder_audio(seed);
                        }
                    }
                }

                if i == 1 {
                    continue;
                }
                let key = format!("{day_key}:athan:{i}:{seconds}");
                if due_at(
                    now_naive,
                    event_time(schedule, seconds),
                    EVENT_GRACE_SECONDS,
                ) && self.seen_events.insert(key)
                {
                    // Read the flag before the adhan replaces the sink, but
                    // only schedule a resume when the reading was not stopped
                    // on purpose.
                    let was_sunnah = audio::is_sunnah_active();
                    if self.cfg.stop_audio_on_prayer {
                        audio::stop();
                    }
                    if self.cfg.athan_enabled {
                        self.play_athan_audio(i);
                    }
                    if was_sunnah && !self.cfg.stop_audio_on_prayer && self.cfg.sunnah_enabled {
                        let iqama = if self.cfg.iqama_on[i] {
                            self.cfg.iqama[i].max(0) as i64
                        } else {
                            0
                        };
                        let resume = sunnah::resume_seconds(
                            seconds,
                            iqama as i32,
                            self.cfg.sunnah_resume_minutes,
                        );
                        self.sunnah_resume_at = Some(event_time(schedule, resume));
                        // Save the paused position immediately; a shutdown
                        // during the prayer must not lose it.
                        self.sunnah_last_save = None;
                    }
                    if self.cfg.notifications_enabled && !self.tracker_notification_masked(i) {
                        if is_russian(&self.cfg) {
                            show_notification(
                                "Namaz",
                                &format!("Время молитвы {}.", localized_prayer(&self.cfg, i)),
                            );
                        } else {
                            show_notification(
                                "Namaz",
                                &format!("It is time to pray {}.", PRAYER_LABELS[i]),
                            );
                        }
                    }
                    events.push(json!({
                        "type": "athan",
                        "prayer": i,
                        "name": PRAYER_LABELS[i],
                    }));
                }
            }

            // Clock-anchored sunnah readings (the sleep and Friday-morning
            // items).  Confirmation-anchored items are queued by
            // `confirm_prayer` and processed below.  They share the event
            // loop with the athan, so an athan that is due in the same second
            // always starts first and a reading never covers it.  A saved
            // reading that is still waiting for the speakers keeps the
            // schedule quiet so the two cannot overlap.
            if self.cfg.sunnah_enabled && self.cfg.athan_enabled && self.sunnah_saved.is_none() {
                let friday = schedule.weekday() == chrono::Weekday::Fri;
                let mut due = Vec::new();
                for item in &self.cfg.sunnah_items {
                    if item.after_confirmation
                        || !item.enabled
                        || !sunnah::day_matches(&item.day, friday)
                    {
                        continue;
                    }
                    let Some(index) = sunnah::anchor_index(&item.anchor) else {
                        continue;
                    };
                    let Some(anchor_seconds) = times[index].seconds_of_day() else {
                        continue;
                    };
                    let at_seconds = anchor_seconds as i64 + item.offset as i64 * 60;
                    if !due_at(
                        now_naive,
                        event_time(schedule, at_seconds),
                        SUNNAH_GRACE_SECONDS,
                    ) {
                        continue;
                    }
                    let key = format!("{day_key}:sunnah:{}:{at_seconds}", item.id);
                    if !self.seen_events.insert(key.clone()) {
                        continue;
                    }
                    due.push((item.id.clone(), item.tracks.clone(), key));
                }
                for (id, tracks, key) in due {
                    self.start_sunnah_reading(&id, &tracks, &key, &mut events);
                }
            }
        }

        // Confirmation-anchored readings become due independently of the
        // calendar-day loop: their confirmation may belong to yesterday
        // (Ishaa after midnight).
        self.process_pending_sunnah(now_naive, &mut events);
        self.persist_pending_state();
        self.persist_sunnah_state(&now);
        json!(events)
    }

    /// Queue the sunnah readings that follow a journal confirmation.
    ///
    /// Called by the Qt frontend when the user confirms a prayer.  `date` is
    /// the tracker's date for the prayer (Ishaa after midnight keeps the
    /// previous day) and `confirmed_epoch` is the confirmation moment, so a
    /// delayed signal still uses the real moment.
    pub fn confirm_prayer(&mut self, index: usize, date: NaiveDate, confirmed_epoch: i64) {
        let now = self.now();
        self.confirm_prayer_at(index, date, confirmed_epoch, now);
    }

    fn confirm_prayer_at(
        &mut self,
        index: usize,
        date: NaiveDate,
        confirmed_epoch: i64,
        now: chrono::DateTime<FixedOffset>,
    ) {
        if !self.cfg.sunnah_enabled || !self.cfg.athan_enabled {
            return;
        }
        // Sunrise has no journal confirmation.
        if index >= 6 || index == 1 {
            return;
        }
        let confirmed_at = if confirmed_epoch > 0 {
            local_naive_from_epoch(&now, confirmed_epoch).unwrap_or_else(|| now.naive_local())
        } else {
            now.naive_local()
        };
        let next_prayer = self.next_prayer_time(date, index);
        let friday = date.weekday() == chrono::Weekday::Fri;
        let day_key = date.format("%Y-%m-%d").to_string();
        let stamp = if confirmed_epoch > 0 {
            confirmed_epoch
        } else {
            now.timestamp()
        };

        let mut scheduled = Vec::new();
        for item in &self.cfg.sunnah_items {
            if !item.enabled
                || !item.after_confirmation
                || !sunnah::day_matches(&item.day, friday)
                || sunnah::anchor_index(&item.anchor) != Some(index)
            {
                continue;
            }
            let Some(due) = sunnah::after_confirmation_at(confirmed_at, item.offset, next_prayer)
            else {
                continue;
            };
            scheduled.push(PendingSunnah {
                item: item.id.clone(),
                date,
                due,
                confirmed_at: stamp,
                key: format!("{day_key}:sunnah-confirm:{}:{stamp}", item.id),
            });
        }

        for pending in scheduled {
            // A repeated signal for the same prayer must not queue the item
            // twice.  A new confirmation of the same item on another day is
            // a separate reading.
            self.sunnah_pending
                .retain(|queued| !(queued.item == pending.item && queued.date == pending.date));
            self.sunnah_pending.push(pending);
        }
        // Write the queue at once: the machine may shut down between the
        // confirmation and the offset.
        self.sunnah_pending_dirty = true;
        self.persist_pending_state();
    }

    /// Write or remove `sunnah-pending.json` when the queue changed.
    fn persist_pending_state(&mut self) {
        if !self.sunnah_pending_dirty {
            return;
        }
        self.sunnah_pending_dirty = false;
        let path = pending_state_path(self.state_dir.as_deref());
        if self.sunnah_pending.is_empty() {
            sunnah::clear_pending_from(&path);
            return;
        }
        let state = pending_state(&self.sunnah_pending);
        if !sunnah::save_pending_to(&path, &state) {
            // A failed write must not be forgotten: retry on the next tick.
            self.sunnah_pending_dirty = true;
        }
    }

    /// Beginning of the next obligatory prayer after `index` on `date`.
    ///
    /// Fajr's next prayer is Dhuhr, not sunrise: a reading may legitimately
    /// continue into the morning.  Ishaa belongs to `date` and looks at the
    /// next day's Fajr.
    fn next_prayer_time(&self, date: NaiveDate, index: usize) -> Option<NaiveDateTime> {
        next_prayer_time(&self.cfg, date, index)
    }

    /// Start a reading, appending it to one that is already playing.
    ///
    /// Returns false when there is nothing to play.  The caller owns the
    /// schedule key because a failed start must not mark the item consumed.
    fn start_sunnah_reading(
        &mut self,
        id: &str,
        tracks: &[sunnah::SunnahTrack],
        key: &str,
        events: &mut Vec<Value>,
    ) -> bool {
        let expanded = sunnah::expand(tracks);
        if expanded.paths.is_empty() {
            if expanded.missing > 0 {
                eprintln!(
                    "sunnah: {} has no bundled recording ({} missing)",
                    id, expanded.missing
                );
            }
            events.push(json!({
                "type": "sunnah",
                "id": id,
                "tracks": 0,
                "started": false,
            }));
            return false;
        }
        let appending = audio::is_sunnah_active() || audio::has_paused_sunnah();
        let mut fresh = false;
        let started = if appending {
            // The previous reading (or the one waiting for the prayer to
            // end) gets the new tracks appended, so a long surah is never cut
            // by the next item.
            let appended = audio::append_sunnah_paths(&expanded.paths);
            if !appended && !audio::is_athan_active() {
                // The reading ended between the check and the append; start
                // the new one instead of losing it.
                fresh = true;
                audio::play_sunnah_paths(&expanded.paths)
            } else {
                appended
            }
        } else if audio::is_athan_active() {
            false
        } else {
            fresh = true;
            audio::play_sunnah_paths(&expanded.paths)
        };
        if started {
            if fresh {
                self.sunnah_current_keys.clear();
            }
            self.sunnah_current_keys.push(key.to_string());
            self.sunnah_current_item = id.to_string();
            self.sunnah_last_save = None;
            if fresh {
                self.notify_sunnah_started(id);
            }
        }
        events.push(json!({
            "type": "sunnah",
            "id": id,
            "tracks": expanded.paths.len(),
            "started": started,
        }));
        started
    }

    fn notify_sunnah_started(&self, id: &str) {
        if !self.cfg.notifications_enabled {
            return;
        }
        let label = self.sunnah_item_label(id);
        if is_russian(&self.cfg) {
            show_reading_notification("Namaz", &format!("Начинается чтение сунны: {label}."));
        } else {
            show_reading_notification("Namaz", &format!("Sunnah reading started: {label}."));
        }
    }

    fn sunnah_item_label(&self, id: &str) -> String {
        // The Friday Fajr item is a separate schedule row from the regular
        // Fajr reading, so it must not announce itself as plain "Fajr".
        if id == "fajr_friday" {
            return if is_russian(&self.cfg) {
                "пятничный фаджр".to_string()
            } else {
                "Friday Fajr".to_string()
            };
        }
        let prayer = match id {
            "fajr" => Some(0),
            "dhuhr" => Some(2),
            "asr" => Some(3),
            "maghrib" => Some(4),
            "ishaa" => Some(5),
            _ => None,
        };
        if let Some(index) = prayer {
            return localized_prayer(&self.cfg, index);
        }
        match id {
            "sleep" => {
                if is_russian(&self.cfg) {
                    "перед сном".to_string()
                } else {
                    "before sleep".to_string()
                }
            }
            "friday_kahf" => {
                if is_russian(&self.cfg) {
                    "Аль-Кахф".to_string()
                } else {
                    "Al-Kahf".to_string()
                }
            }
            other => other.to_string(),
        }
    }

    /// Start confirmation-anchored readings whose offset has elapsed.
    fn process_pending_sunnah(&mut self, now: NaiveDateTime, events: &mut Vec<Value>) {
        if self.sunnah_pending.is_empty() {
            return;
        }
        if !self.cfg.sunnah_enabled || !self.cfg.athan_enabled {
            self.sunnah_pending.clear();
            self.sunnah_pending_dirty = true;
            return;
        }
        let pending = std::mem::take(&mut self.sunnah_pending);
        let original = pending.clone();
        let mut keep = Vec::new();
        for entry in pending {
            if now < entry.due {
                keep.push(entry);
                continue;
            }
            // A reading whose moment was missed while the machine was asleep
            // is not replayed hours later, exactly like the adhan.
            if !due_at(now, entry.due, SUNNAH_GRACE_SECONDS) {
                continue;
            }
            if self.sunnah_saved.is_some() {
                // A restored reading is waiting for the speakers; try again
                // while this item's grace window is still open.
                keep.push(entry);
                continue;
            }
            if self.seen_events.contains(&entry.key) {
                continue;
            }
            let friday = entry.date.weekday() == chrono::Weekday::Fri;
            let Some((id, tracks)) = self
                .cfg
                .sunnah_items
                .iter()
                .find(|item| {
                    item.id == entry.item && item.enabled && sunnah::day_matches(&item.day, friday)
                })
                .map(|item| (item.id.clone(), item.tracks.clone()))
            else {
                continue;
            };
            if audio::is_athan_active() {
                keep.push(entry);
                continue;
            }
            if self.start_sunnah_reading(&id, &tracks, &entry.key, events) {
                self.seen_events.insert(entry.key);
            }
            // A missing file or a refused output is not retried every second.
        }
        self.sunnah_pending = keep;
        // Remove the entries that fired or expired from the state file too,
        // so a restart cannot replay them.
        if self.sunnah_pending != original {
            self.sunnah_pending_dirty = true;
        }
    }

    /// Continue a saved reading once the speakers are free.
    fn resume_saved_reading(&mut self, now: &chrono::DateTime<FixedOffset>) {
        let Some(saved) = self.sunnah_saved.clone() else {
            return;
        };
        let allowed = self.cfg.sunnah_enabled
            && self.cfg.athan_enabled
            && self.cfg.sunnah_continue_after_restart;
        let window_minutes = self.cfg.sunnah_continue_minutes.max(1);
        let now_epoch = now.timestamp();
        // A reading that was paused for the prayer may be older than the
        // window; it is still valid until the prayer window itself is over.
        if !allowed || sunnah::saved_reading_expired(&saved, now_epoch, window_minutes) {
            sunnah::clear_reading();
            self.sunnah_have_state = false;
            self.sunnah_saved = None;
            return;
        }
        if !sunnah::saved_reading_due(&saved, now_epoch, window_minutes) {
            return;
        }
        if audio::is_athan_active() || audio::is_playing() {
            return;
        }
        let paths: Vec<std::path::PathBuf> =
            saved.paths.iter().map(std::path::PathBuf::from).collect();
        let offset = std::time::Duration::from_millis(saved.offset_ms);
        if audio::resume_saved_sunnah(&paths, saved.index, offset) {
            for key in &saved.keys {
                self.seen_events.insert(key.clone());
            }
            self.sunnah_current_keys = saved.keys;
            self.sunnah_current_item = saved.item;
            self.sunnah_last_save = Some(now_epoch);
            self.sunnah_saved = None;
        } else {
            // The files are gone or the output device refused to open; do not
            // keep retrying a position that cannot be played.
            sunnah::clear_reading();
            self.sunnah_have_state = false;
            self.sunnah_saved = None;
        }
    }

    /// Write the current reading position for a later restart.
    fn persist_sunnah_state(&mut self, now: &chrono::DateTime<FixedOffset>) {
        // The resume slot is only meaningful while the worker still holds the
        // interrupted reading.  A manual stop clears that snapshot; forget the
        // slot too, otherwise the saved position would survive a stop.
        if self.sunnah_resume_at.is_some()
            && !audio::has_paused_sunnah()
            && !audio::is_sunnah_active()
        {
            self.sunnah_resume_at = None;
        }
        let enabled = self.cfg.sunnah_enabled
            && self.cfg.athan_enabled
            && self.cfg.sunnah_continue_after_restart;
        if !enabled {
            if self.sunnah_have_state {
                sunnah::clear_reading();
                self.sunnah_have_state = false;
            }
            self.sunnah_saved = None;
            self.sunnah_resume_at = None;
            self.sunnah_last_save = None;
            self.sunnah_current_keys.clear();
            self.sunnah_current_item.clear();
            return;
        }
        let progress = if audio::is_sunnah_active() {
            audio::sunnah_progress()
        } else if audio::has_paused_sunnah() {
            audio::paused_progress()
        } else {
            None
        };
        let Some(progress) = progress else {
            // Nothing is playing or waiting: the reading ended, was stopped
            // or was replaced by another sound.  Give a just-resumed reading a
            // moment to reach the worker before deleting its state.
            let recently_saved = self
                .sunnah_last_save
                .map(|last| now.timestamp() - last < 10)
                .unwrap_or(false);
            if self.sunnah_saved.is_none()
                && self.sunnah_resume_at.is_none()
                && self.sunnah_have_state
                && !recently_saved
            {
                sunnah::clear_reading();
                self.sunnah_have_state = false;
                self.sunnah_last_save = None;
                self.sunnah_current_keys.clear();
                self.sunnah_current_item.clear();
            }
            return;
        };
        if self.sunnah_saved.is_some() {
            return;
        }
        let now_epoch = now.timestamp();
        // While the reading plays a heartbeat every five seconds is enough;
        // a paused reading writes immediately so a shutdown during the prayer
        // keeps the exact position.
        let interval = if audio::has_paused_sunnah() { 1 } else { 5 };
        if self
            .sunnah_last_save
            .map(|last| now_epoch - last < interval)
            .unwrap_or(false)
        {
            return;
        }
        let saved = sunnah::SavedReading {
            version: sunnah::SAVED_READING_VERSION,
            item: self.sunnah_current_item.clone(),
            keys: self.sunnah_current_keys.clone(),
            paths: progress
                .paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect(),
            index: progress.index,
            offset_ms: progress.offset.as_millis() as u64,
            saved_at: now_epoch,
            resume_after: self
                .sunnah_resume_at
                .map(|at| epoch_of_local(now, at))
                .unwrap_or(0),
        };
        if sunnah::save_reading(&saved) {
            self.sunnah_have_state = true;
            self.sunnah_last_save = Some(now_epoch);
        }
    }

    fn athan_paths(&self, index: usize, seed: u64) -> Vec<std::path::PathBuf> {
        let mut paths = Vec::new();
        let mode = self.cfg.athan_modes.get(index).copied().unwrap_or(1);
        match mode {
            0 => {
                return paths;
            }
            2 => {
                let path = std::path::PathBuf::from(&self.cfg.sound_files[index]);
                if path.is_file() {
                    paths.push(path);
                }
            }
            3 => {
                let folder = if !self.cfg.athan_folders[index].trim().is_empty() {
                    &self.cfg.athan_folders[index]
                } else if self.cfg.athan_folder.trim().is_empty() {
                    &self.cfg.custom_sound_folder
                } else {
                    &self.cfg.athan_folder
                };
                if let Some(path) = audio::pick_from_folder(folder) {
                    paths.push(path);
                }
            }
            _ => {
                let name = &self.cfg.sounds[index];
                if name == "<random>" {
                    if let Some(path) = audio::pick_random_athan(seed) {
                        paths.push(path);
                    }
                } else if name.is_empty() {
                    // Fall through to the default athan for this prayer.
                } else if name.starts_with('/') {
                    let path = std::path::PathBuf::from(name);
                    if path.is_file() {
                        paths.push(path);
                    }
                } else if let Some(path) = audio::sound_path(name) {
                    paths.push(path);
                }
                if paths.is_empty() {
                    if let Some(path) = audio::sound_path(audio::athan_for(index)) {
                        paths.push(path);
                    }
                }
            }
        }
        // A custom file/folder that is missing must stay silent instead of
        // quietly playing the built-in athan the user did not select.
        if paths.is_empty() {
            return paths;
        }
        paths
    }

    fn play_athan_audio(&self, index: usize) {
        let now = self.now();
        let seed = (now.time().num_seconds_from_midnight() as u64)
            ^ (now.date_naive().num_days_from_ce() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let paths = self.athan_paths(index, seed);
        audio::play_athan_paths_sequence(&paths, 0.0);
    }

    fn play_reminder_audio(&self, seed: u64) {
        match self.cfg.reminder_audio_mode {
            1 => {
                audio::play_iqama(0.0, seed);
            }
            2 => {
                audio::play_bismillah_random(0.0, seed);
            }
            3 => {
                audio::play_quran_random(0.0, seed);
            }
            4 => {
                let path = std::path::Path::new(&self.cfg.reminder_sound);
                audio::play_path(path, 0.0);
            }
            5 => {
                if let Some(path) = audio::pick_from_folder(&self.cfg.reminder_folder) {
                    audio::play_path(&path, 0.0);
                }
            }
            _ => {}
        }
    }

    pub fn startup(&self) {
        if !self.cfg.athan_enabled {
            return;
        }
        let seed = self.now().time().num_seconds_from_midnight() as u64;
        match self.cfg.startup_mode {
            0 => {}
            1 => {
                // The bundled adhan already contains the dua; startup mode 1
                // means the built-in Bismillah recording.
                audio::play_bismillah_random(0.7, seed);
            }
            2 => {
                audio::play_quran_random(0.0, seed);
            }
            3 => {
                audio::play_path(std::path::Path::new(&self.cfg.startup_file), 0.0);
            }
            4 => {
                if let Some(path) = audio::pick_from_folder(&self.cfg.startup_folder) {
                    audio::play_path(&path, 0.0);
                }
            }
            _ => {
                audio::play_bismillah();
            }
        }
    }

    fn csv_rows(&self, days: impl Iterator<Item = NaiveDate>) -> String {
        let conf = method(&self.cfg);
        let mut out = String::from("Date,Fajr,Shuruq,Dhuhr,Asr,Maghrib,Ishaa\n");
        for d in days {
            let date = Date::new(d.year(), d.month() as i32, d.day() as i32);
            let loc = location(&self.cfg, d);
            let t = get_prayer_times(&loc, &conf, &date);
            out.push_str(&d.format("%Y-%m-%d").to_string());
            for prayer in &t {
                out.push(',');
                match prayer.seconds_of_day() {
                    Some(s) => out.push_str(&format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)),
                    None => out.push_str("N/A"),
                }
            }
            out.push('\n');
        }
        out
    }

    fn csv_hijri_rows(&self, days: impl Iterator<Item = NaiveDate>) -> String {
        let conf = method(&self.cfg);
        let mut out =
            String::from("Hijri Date,Gregorian Date,Fajr,Shuruq,Dhuhr,Asr,Maghrib,Ishaa\n");
        for d in days {
            let date = Date::new(d.year(), d.month() as i32, d.day() as i32);
            let loc = location(&self.cfg, d);
            let t = get_prayer_times(&loc, &conf, &date);
            out.push_str(&hijri_iso(d, self.cfg.hijri_offset));
            out.push(',');
            out.push_str(&d.format("%Y-%m-%d").to_string());
            for prayer in &t {
                out.push(',');
                match prayer.seconds_of_day() {
                    Some(s) => out.push_str(&format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)),
                    None => out.push_str("N/A"),
                }
            }
            out.push('\n');
        }
        out
    }

    fn csv_outlook_rows(&self, days: impl Iterator<Item = NaiveDate>) -> String {
        let conf = method(&self.cfg);
        let location_name = self.cfg.city.replace(" | ", ", ");
        let mut out = String::from(
            "Subject,Start Date,Start Time,End Date,End Time,All day event,\
             Reminder on/off,Reminder Date,Reminder Time,Categories,Description,\
             Location,Private\n",
        );
        for d in days {
            let date = Date::new(d.year(), d.month() as i32, d.day() as i32);
            let loc = location(&self.cfg, d);
            let t = get_prayer_times(&loc, &conf, &date);
            let date_text = d.format("%m/%d/%Y").to_string();
            for (index, prayer) in t.iter().enumerate() {
                let Some(seconds) = prayer.seconds_of_day() else {
                    continue;
                };
                let hour24 = seconds / 3600;
                let minute = (seconds % 3600) / 60;
                let suffix = if hour24 < 12 { "AM" } else { "PM" };
                let hour12 = match hour24 % 12 {
                    0 => 12,
                    hour => hour,
                };
                let time_text = format!("{hour12}:{minute:02} {suffix}");
                out.push_str(&format!(
                    "{},{},{},{},{},False,False,,,{},,{},False\n",
                    csv_quote(PRAYER_LABELS[index]),
                    csv_quote(&date_text),
                    csv_quote(&time_text),
                    csv_quote(&date_text),
                    csv_quote(&time_text),
                    csv_quote("Namaz"),
                    csv_quote(&location_name),
                ));
            }
        }
        out
    }

    pub fn csv_month(&self, year: i32, month: u32) -> String {
        let start = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(self.selected);
        let days = days_in_month(year, month);
        self.csv_rows((0..days).map(move |d| start + ChronoDuration::days(d as i64)))
    }

    pub fn csv_year(&self, year: i32) -> String {
        let start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(self.selected);
        self.csv_rows((0..days_in_year(year)).map(move |d| start + ChronoDuration::days(d as i64)))
    }

    pub fn csv_hijri_month(&self, year: i32, month: u32) -> String {
        let start = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(self.selected);
        let days = days_in_month(year, month);
        self.csv_hijri_rows((0..days).map(move |d| start + ChronoDuration::days(d as i64)))
    }

    pub fn csv_hijri_year(&self, year: i32) -> String {
        let start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(self.selected);
        self.csv_hijri_rows(
            (0..days_in_year(year)).map(move |d| start + ChronoDuration::days(d as i64)),
        )
    }

    /// CSV for a real Hijri month (not a Gregorian month with a Hijri column).
    pub fn csv_hijri_month_by_hijri(&self, hijri_year: i32, hijri_month: u32) -> String {
        let Some((start_actual, days)) = hijri_month_bounds(hijri_year, hijri_month) else {
            return String::new();
        };
        let start = start_actual - ChronoDuration::days(self.cfg.hijri_offset as i64);
        self.csv_hijri_rows((0..days).map(move |d| start + ChronoDuration::days(d as i64)))
    }

    /// CSV for a complete Hijri year (Muharram 1 through the end of Dhu al-Hijjah).
    pub fn csv_hijri_year_by_hijri(&self, hijri_year: i32) -> String {
        let Some((start_actual, _)) = hijri_month_bounds(hijri_year, 1) else {
            return String::new();
        };
        let Some((last_actual, last_days)) = hijri_month_bounds(hijri_year, 12) else {
            return String::new();
        };
        let offset = ChronoDuration::days(self.cfg.hijri_offset as i64);
        let start = start_actual - offset;
        let end = last_actual + ChronoDuration::days(last_days as i64) - offset;
        let days = (end - start).num_days();
        if days <= 0 {
            return String::new();
        }
        self.csv_hijri_rows((0..days).map(move |d| start + ChronoDuration::days(d)))
    }

    pub fn csv_outlook_month(&self, year: i32, month: u32) -> String {
        let start = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(self.selected);
        let days = days_in_month(year, month);
        self.csv_outlook_rows((0..days).map(move |d| start + ChronoDuration::days(d as i64)))
    }

    pub fn csv_outlook_year(&self, year: i32) -> String {
        let start = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(self.selected);
        self.csv_outlook_rows(
            (0..days_in_year(year)).map(move |d| start + ChronoDuration::days(d as i64)),
        )
    }

    pub fn csv_month_calendar(&self, year: i32, month: u32, calendar: i32) -> String {
        match calendar {
            1 => self.csv_hijri_month(year, month),
            2 => self.csv_outlook_month(year, month),
            _ => self.csv_month(year, month),
        }
    }

    pub fn csv_year_calendar(&self, year: i32, calendar: i32) -> String {
        match calendar {
            1 => self.csv_hijri_year(year),
            2 => self.csv_outlook_year(year),
            _ => self.csv_year(year),
        }
    }

    pub fn set_date(&mut self, date: NaiveDate) {
        self.selected = date;
    }

    pub fn shift_day(&mut self, days: i64) {
        self.selected += ChronoDuration::days(days);
    }

    pub fn shift_month(&mut self, months: i32) {
        let mut year = self.selected.year();
        let mut month = self.selected.month() as i32 + months;
        while month < 1 {
            month += 12;
            year -= 1;
        }
        while month > 12 {
            month -= 12;
            year += 1;
        }
        let day = self.selected.day().min(days_in_month(year, month as u32));
        self.selected = NaiveDate::from_ymd_opt(year, month as u32, day).unwrap_or(self.selected);
    }

    pub fn shift_year(&mut self, years: i32) {
        let year = self.selected.year() + years;
        let month = self.selected.month();
        let day = self.selected.day().min(days_in_month(year, month));
        self.selected = NaiveDate::from_ymd_opt(year, month, day).unwrap_or(self.selected);
    }

    pub fn go_today(&mut self) {
        self.selected = self.now().date_naive();
    }

    pub fn set_view(&mut self, view: i32) {
        self.view = view.clamp(0, 3);
    }

    pub fn save(&self) -> bool {
        save_config(&self.cfg)
    }
}

impl Default for Core {
    fn default() -> Self {
        Self::new()
    }
}

fn into_c_string(value: Value) -> *mut c_char {
    match CString::new(value.to_string()) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

unsafe fn c_str(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok().map(str::to_owned)
}

#[no_mangle]
pub extern "C" fn namaz_core_new() -> *mut Core {
    Box::into_raw(Box::new(Core::new()))
}

#[no_mangle]
pub extern "C" fn namaz_core_free(core: *mut Core) {
    if !core.is_null() {
        unsafe { drop(Box::from_raw(core)) };
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_free_string(value: *mut c_char) {
    if !value.is_null() {
        unsafe { drop(CString::from_raw(value)) };
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_day_json(core: *mut Core) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    into_c_string(core.day_json())
}

#[no_mangle]
pub extern "C" fn namaz_core_today_json(core: *mut Core) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    into_c_string(core.today_json())
}

/// Prayer times for one calendar date (`YYYY-MM-DD`) without touching the
/// date selected in the UI.  Returns NULL for an invalid date.
#[no_mangle]
pub extern "C" fn namaz_core_day_json_for_date(
    core: *mut Core,
    iso_date: *const c_char,
) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let Some(text) = (unsafe { c_str(iso_date) }) else {
        return std::ptr::null_mut();
    };
    match NaiveDate::parse_from_str(&text, "%Y-%m-%d") {
        Ok(date) => {
            let core = unsafe { &*core };
            into_c_string(core.day_json_for_date(date))
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_set_tracker_mask(core: *mut Core, mask: u32) {
    if core.is_null() {
        return;
    }
    unsafe { (&mut *core).tracker_mask = mask };
}

/// Tell the core that the user confirmed a prayer in the journal.
///
/// `index` uses the core's time indices (Fajr 0, Dhuhr 2, Asr 3, Maghrib 4,
/// Ishaa 5), `iso_date` is the tracker's date for the prayer and
/// `confirmed_epoch` is the confirmation moment (0 means now).
#[no_mangle]
pub extern "C" fn namaz_core_confirm_prayer(
    core: *mut Core,
    index: i32,
    iso_date: *const c_char,
    confirmed_epoch: i64,
) {
    if core.is_null() {
        return;
    }
    let Some(text) = (unsafe { c_str(iso_date) }) else {
        return;
    };
    let Ok(date) = NaiveDate::parse_from_str(&text, "%Y-%m-%d") else {
        return;
    };
    let core = unsafe { &mut *core };
    core.confirm_prayer(index.max(0) as usize, date, confirmed_epoch);
}

#[no_mangle]
pub extern "C" fn namaz_core_month_json(core: *mut Core) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    into_c_string(core.month_json())
}

#[no_mangle]
pub extern "C" fn namaz_core_year_json(core: *mut Core) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    into_c_string(core.year_json())
}

#[no_mangle]
pub extern "C" fn namaz_core_csv_month(core: *mut Core, year: i32, month: i32) -> *mut c_char {
    if core.is_null() || !(1..=12).contains(&month) {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    match CString::new(core.csv_month(year, month as u32)) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_csv_year(core: *mut Core, year: i32) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    match CString::new(core.csv_year(year)) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_csv_month_calendar(
    core: *mut Core,
    year: i32,
    month: i32,
    calendar: i32,
) -> *mut c_char {
    if core.is_null() || !(1..=12).contains(&month) {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    match CString::new(core.csv_month_calendar(year, month as u32, calendar)) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_csv_year_calendar(
    core: *mut Core,
    year: i32,
    calendar: i32,
) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    match CString::new(core.csv_year_calendar(year, calendar)) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_csv_hijri_month(
    core: *mut Core,
    hijri_year: i32,
    hijri_month: i32,
) -> *mut c_char {
    if core.is_null() || !(1..=12).contains(&hijri_month) {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    match CString::new(core.csv_hijri_month_by_hijri(hijri_year, hijri_month as u32)) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_csv_hijri_year(core: *mut Core, hijri_year: i32) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    match CString::new(core.csv_hijri_year_by_hijri(hijri_year)) {
        Ok(text) => text.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_tick(core: *mut Core) {
    if !core.is_null() {
        let _ = unsafe { &mut *core }.tick();
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_tick_events(core: *mut Core) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    into_c_string(unsafe { &mut *core }.tick())
}

#[no_mangle]
pub extern "C" fn namaz_core_startup(core: *mut Core) {
    if core.is_null() {
        return;
    }
    unsafe { &*core }.startup();
}

#[no_mangle]
pub extern "C" fn namaz_core_shift_day(core: *mut Core, days: i32) {
    if !core.is_null() {
        unsafe { &mut *core }.shift_day(days as i64);
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_shift_month(core: *mut Core, months: i32) {
    if !core.is_null() {
        unsafe { &mut *core }.shift_month(months);
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_shift_year(core: *mut Core, years: i32) {
    if !core.is_null() {
        unsafe { &mut *core }.shift_year(years);
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_go_today(core: *mut Core) {
    if !core.is_null() {
        unsafe { &mut *core }.go_today();
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_set_date(core: *mut Core, iso_date: *const c_char) {
    if core.is_null() {
        return;
    }
    let Some(text) = (unsafe { c_str(iso_date) }) else {
        return;
    };
    if let Ok(date) = NaiveDate::parse_from_str(&text, "%Y-%m-%d") {
        unsafe { &mut *core }.set_date(date);
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_set_view(core: *mut Core, view: i32) {
    if !core.is_null() {
        unsafe { &mut *core }.set_view(view);
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_set_location(
    core: *mut Core,
    latitude: f64,
    longitude: f64,
    timezone: f64,
    city: *const c_char,
) {
    if core.is_null() {
        return;
    }
    let core = unsafe { &mut *core };
    let old_today = core.now().date_naive();
    let followed_today = core.selected == old_today;
    core.cfg.latitude = latitude;
    core.cfg.longitude = longitude;
    core.cfg.timezone = timezone;
    if let Some(city) = unsafe { c_str(city) } {
        core.cfg.city = city;
    }
    if followed_today {
        core.selected = core.now().date_naive();
        core.last_date = core.selected;
    }
    core.save();
}

#[no_mangle]
pub extern "C" fn namaz_core_set_hijri_offset(core: *mut Core, offset: i32) {
    if !core.is_null() {
        let core = unsafe { &mut *core };
        core.cfg.hijri_offset = offset.clamp(-3, 3);
        core.save();
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_config_json(core: *mut Core) -> *mut c_char {
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let core = unsafe { &*core };
    into_c_string(json!(core.cfg))
}

#[no_mangle]
pub extern "C" fn namaz_core_default_config_json() -> *mut c_char {
    into_c_string(json!(Config::default()))
}

#[no_mangle]
pub extern "C" fn namaz_core_countries_json() -> *mut c_char {
    let mut names: Vec<String> = all_cities().iter().map(|c| c.country.clone()).collect();
    names.sort();
    names.dedup();
    into_c_string(json!(names))
}

#[no_mangle]
pub extern "C" fn namaz_core_country_cities_json(country: *const c_char) -> *mut c_char {
    let Some(country) = (unsafe { c_str(country) }) else {
        return into_c_string(json!([]));
    };
    let values: Vec<Value> = all_cities()
        .iter()
        .filter(|c| c.country == country)
        .map(|c| {
            json!({
                "name": c.name,
                "state": c.state,
                "lat": c.lat,
                "lon": c.lon,
                "tz": c.tz,
                "tz_name": cities::timezone_name(c.lon, c.lat).unwrap_or_default(),
            })
        })
        .collect();
    into_c_string(json!(values))
}

#[no_mangle]
pub extern "C" fn namaz_core_find_city_json(
    country: *const c_char,
    city: *const c_char,
) -> *mut c_char {
    let (Some(country), Some(city)) = (unsafe { c_str(country) }, unsafe { c_str(city) }) else {
        return into_c_string(Value::Null);
    };
    let found = all_cities()
        .iter()
        .find(|c| c.country == country && c.name == city);
    match found {
        Some(c) => into_c_string(json!({
            "name": c.name,
            "state": c.state,
            "lat": c.lat,
            "lon": c.lon,
            "tz": c.tz,
            "tz_name": cities::timezone_name(c.lon, c.lat).unwrap_or_default(),
        })),
        None => into_c_string(Value::Null),
    }
}

fn json_f64(value: &Value, key: &str, current: f64) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(current)
}

fn json_i32(value: &Value, key: &str, current: i32) -> i32 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .unwrap_or(current as i64) as i32
}

fn json_bool(value: &Value, key: &str, current: bool) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(current)
}

fn json_string(value: &Value, key: &str, current: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(current)
        .to_string()
}

fn json_i32_array(value: &Value, key: &str, current: [i32; 6]) -> [i32; 6] {
    let mut result = current;
    if let Some(items) = value.get(key).and_then(Value::as_array) {
        for (index, item) in items.iter().take(6).enumerate() {
            result[index] = item.as_i64().unwrap_or(result[index] as i64) as i32;
        }
    }
    result
}

fn json_bool_array(value: &Value, key: &str, current: [bool; 6]) -> [bool; 6] {
    let mut result = current;
    if let Some(items) = value.get(key).and_then(Value::as_array) {
        for (index, item) in items.iter().take(6).enumerate() {
            result[index] = item.as_bool().unwrap_or(result[index]);
        }
    }
    result
}

fn json_string_array(value: &Value, key: &str, current: [String; 6]) -> [String; 6] {
    let mut result = current;
    if let Some(items) = value.get(key).and_then(Value::as_array) {
        for (index, item) in items.iter().take(6).enumerate() {
            if let Some(text) = item.as_str() {
                result[index] = text.to_string();
            }
        }
    }
    result
}

#[no_mangle]
pub extern "C" fn namaz_core_apply_settings_json(core: *mut Core, json_ptr: *const c_char) -> i32 {
    if core.is_null() {
        return 0;
    }
    let Some(text) = (unsafe { c_str(json_ptr) }) else {
        return 0;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return 0;
    };
    let core = unsafe { &mut *core };
    let old_today = core.now().date_naive();
    let followed_today = core.selected == old_today;
    core.cfg.latitude = json_f64(&value, "latitude", core.cfg.latitude).clamp(-90.0, 90.0);
    core.cfg.longitude = json_f64(&value, "longitude", core.cfg.longitude).clamp(-180.0, 180.0);
    core.cfg.timezone = json_f64(&value, "timezone", core.cfg.timezone).clamp(-12.0, 14.0);
    core.cfg.timezone_name = json_string(&value, "timezone_name", &core.cfg.timezone_name);
    core.cfg.dst_mode = json_i32(&value, "dst_mode", core.cfg.dst_mode).clamp(0, 2);
    core.cfg.dst_manual = json_i32(&value, "dst_manual", core.cfg.dst_manual).clamp(0, 1);
    core.cfg.city = json_string(&value, "city", &core.cfg.city);
    core.cfg.province = json_string(&value, "province", &core.cfg.province);
    core.cfg.method = json_i32(&value, "method", core.cfg.method).clamp(0, 9);
    core.cfg.mathhab = if json_i32(&value, "mathhab", core.cfg.mathhab) == 2 {
        2
    } else {
        1
    };
    core.cfg.round = json_i32(&value, "round", core.cfg.round).clamp(0, 3);
    core.cfg.extreme = json_i32(&value, "extreme", core.cfg.extreme).clamp(0, 15);
    core.cfg.fajr_angle = json_f64(&value, "fajr_angle", core.cfg.fajr_angle).clamp(0.0, 30.0);
    core.cfg.ishaa_angle = json_f64(&value, "ishaa_angle", core.cfg.ishaa_angle).clamp(0.0, 30.0);
    core.cfg.dhuhr_minutes = json_i32(&value, "dhuhr_minutes", core.cfg.dhuhr_minutes).clamp(0, 60);
    core.cfg.maghrib_minutes =
        json_i32(&value, "maghrib_minutes", core.cfg.maghrib_minutes).clamp(0, 60);
    if let Some(adjust) = value.get("adjust").and_then(Value::as_array) {
        for (i, item) in adjust.iter().take(6).enumerate() {
            core.cfg.adjust[i] = item.as_i64().unwrap_or(0).clamp(-60, 60) as i32;
        }
    }
    if followed_today {
        core.selected = core.now().date_naive();
        core.last_date = core.selected;
    }
    if core.save() {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_apply_preferences_json(
    core: *mut Core,
    json_ptr: *const c_char,
) -> i32 {
    if core.is_null() {
        return 0;
    }
    let Some(text) = (unsafe { c_str(json_ptr) }) else {
        return 0;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return 0;
    };
    let core = unsafe { &mut *core };
    core.cfg.athan_enabled = json_bool(&value, "athan_enabled", core.cfg.athan_enabled);
    core.cfg.notifications_enabled = json_bool(
        &value,
        "notifications_enabled",
        core.cfg.notifications_enabled,
    );
    core.cfg.athan_visual_main = json_bool(&value, "athan_visual_main", core.cfg.athan_visual_main);
    core.cfg.athan_visual_flash =
        json_bool(&value, "athan_visual_flash", core.cfg.athan_visual_flash);
    core.cfg.always_on_top = json_bool(&value, "always_on_top", core.cfg.always_on_top);
    core.cfg.hide_on_close = json_bool(&value, "hide_on_close", core.cfg.hide_on_close);
    core.cfg.launch_minimized = json_bool(&value, "launch_minimized", core.cfg.launch_minimized);
    core.cfg.launch_on_startup = json_bool(&value, "launch_on_startup", core.cfg.launch_on_startup);
    core.cfg.hijri_calendar = json_bool(&value, "hijri_calendar", core.cfg.hijri_calendar);
    core.cfg.show_qiblah = json_bool(&value, "show_qiblah", core.cfg.show_qiblah);
    core.cfg.hijri_offset = json_i32(&value, "hijri_offset", core.cfg.hijri_offset).clamp(-3, 3);
    core.cfg.time_format = json_i32(&value, "time_format", core.cfg.time_format).clamp(0, 3);
    core.cfg.locale = json_string(&value, "locale", &core.cfg.locale);
    core.cfg.dbus_enabled = json_bool(&value, "dbus_enabled", core.cfg.dbus_enabled);
    core.cfg.dbus_interval =
        json_i32(&value, "dbus_interval", core.cfg.dbus_interval).clamp(5, 3600);
    core.cfg.masjid_screen =
        json_i32(&value, "masjid_screen", core.cfg.masjid_screen).clamp(-1, 32);
    core.cfg.qibla_clockwise = json_bool(&value, "qibla_clockwise", core.cfg.qibla_clockwise);
    core.cfg.lock_on_pray_now = json_bool(&value, "lock_on_pray_now", core.cfg.lock_on_pray_now);
    core.cfg.screensaver_on_pray_now = json_bool(
        &value,
        "screensaver_on_pray_now",
        core.cfg.screensaver_on_pray_now,
    );
    core.cfg.show_splash = json_bool(&value, "show_splash", core.cfg.show_splash);
    core.cfg.stop_audio_on_prayer = json_bool(
        &value,
        "stop_audio_on_prayer",
        core.cfg.stop_audio_on_prayer,
    );
    core.cfg.reminder_visual_notification = json_bool(
        &value,
        "reminder_visual_notification",
        core.cfg.reminder_visual_notification,
    );
    core.cfg.reminder_visual_main = json_bool(
        &value,
        "reminder_visual_main",
        core.cfg.reminder_visual_main,
    );
    core.cfg.reminder_visual_flash = json_bool(
        &value,
        "reminder_visual_flash",
        core.cfg.reminder_visual_flash,
    );
    core.cfg.reminder_audio_mode =
        json_i32(&value, "reminder_audio_mode", core.cfg.reminder_audio_mode).clamp(0, 5);
    core.cfg.reminder_sound = json_string(&value, "reminder_sound", &core.cfg.reminder_sound);
    core.cfg.reminder_folder = json_string(&value, "reminder_folder", &core.cfg.reminder_folder);
    core.cfg.volume = json_i32(&value, "volume", core.cfg.volume).clamp(0, 200);
    audio::set_volume(core.cfg.volume);
    core.cfg.startup_mode = json_i32(&value, "startup_mode", core.cfg.startup_mode).clamp(0, 4);
    core.cfg.startup_file = json_string(&value, "startup_file", &core.cfg.startup_file);
    core.cfg.startup_folder = json_string(&value, "startup_folder", &core.cfg.startup_folder);
    core.cfg.custom_sound_folder =
        json_string(&value, "custom_sound_folder", &core.cfg.custom_sound_folder);
    core.cfg.athan_folder = json_string(&value, "athan_folder", &core.cfg.athan_folder);
    core.cfg.athan_folders =
        json_string_array(&value, "athan_folders", core.cfg.athan_folders.clone());
    core.cfg.athan_modes = json_i32_array(&value, "athan_modes", core.cfg.athan_modes);
    core.cfg.sound_files = json_string_array(&value, "sound_files", core.cfg.sound_files.clone());
    core.cfg.reminders_before =
        json_i32_array(&value, "reminders_before", core.cfg.reminders_before);
    core.cfg.reminders_after = json_i32_array(&value, "reminders_after", core.cfg.reminders_after);
    core.cfg.reminders_before_on =
        json_bool_array(&value, "reminders_before_on", core.cfg.reminders_before_on);
    core.cfg.reminders_after_on =
        json_bool_array(&value, "reminders_after_on", core.cfg.reminders_after_on);
    core.cfg.reminders_before_fixed = json_i32_array(
        &value,
        "reminders_before_fixed",
        core.cfg.reminders_before_fixed,
    );
    core.cfg.reminders_fixed_on =
        json_bool_array(&value, "reminders_fixed_on", core.cfg.reminders_fixed_on);
    core.cfg.iqama = json_i32_array(&value, "iqama", core.cfg.iqama);
    core.cfg.iqama_on = json_bool_array(&value, "iqama_on", core.cfg.iqama_on);
    core.cfg.sounds = json_string_array(&value, "sounds", core.cfg.sounds.clone());
    core.cfg.sunnah_enabled = json_bool(&value, "sunnah_enabled", core.cfg.sunnah_enabled);
    core.cfg.sunnah_resume_minutes = json_i32(
        &value,
        "sunnah_resume_minutes",
        core.cfg.sunnah_resume_minutes,
    )
    .clamp(0, 180);
    core.cfg.sunnah_continue_after_restart = json_bool(
        &value,
        "sunnah_continue_after_restart",
        core.cfg.sunnah_continue_after_restart,
    );
    core.cfg.sunnah_continue_minutes = json_i32(
        &value,
        "sunnah_continue_minutes",
        core.cfg.sunnah_continue_minutes,
    )
    .clamp(1, 1440);
    if let Some(items) = value.get("sunnah_items") {
        if let Ok(parsed) = serde_json::from_value::<Vec<sunnah::SunnahItem>>(items.clone()) {
            core.cfg.sunnah_items = sunnah::sanitize(parsed);
        }
    }
    if !core.cfg.sunnah_enabled
        || !core.cfg.athan_enabled
        || !core.cfg.sunnah_continue_after_restart
    {
        audio::discard_sunnah_resume();
        sunnah::clear_reading();
        core.sunnah_have_state = false;
        core.sunnah_saved = None;
        core.sunnah_resume_at = None;
        core.sunnah_current_keys.clear();
        core.sunnah_current_item.clear();
    }
    // The pending queue follows the two master switches only: it is a reading
    // that was never started, not a continuation of one.
    if !core.cfg.sunnah_enabled || !core.cfg.athan_enabled {
        core.sunnah_pending.clear();
        core.sunnah_pending_dirty = false;
        sunnah::clear_pending_from(&pending_state_path(core.state_dir.as_deref()));
    }
    // Sunrise is not a congregational prayer.
    core.cfg.iqama[1] = 0;
    core.cfg.iqama_on[1] = false;
    core.cfg.athan_modes[1] = 0;
    core.cfg.sounds[1].clear();
    if core.save() {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_set_flag(core: *mut Core, key: *const c_char, value: i32) {
    if core.is_null() {
        return;
    }
    let core = unsafe { &mut *core };
    let Some(key) = (unsafe { c_str(key) }) else {
        return;
    };
    let on = value != 0;
    match key.as_str() {
        "always_on_top" => core.cfg.always_on_top = on,
        "hide_on_close" => core.cfg.hide_on_close = on,
        "launch_minimized" => core.cfg.launch_minimized = on,
        "launch_on_startup" => core.cfg.launch_on_startup = on,
        "hijri_calendar" => core.cfg.hijri_calendar = on,
        "athan_enabled" => core.cfg.athan_enabled = on,
        "notifications_enabled" => core.cfg.notifications_enabled = on,
        "athan_visual_main" => core.cfg.athan_visual_main = on,
        "athan_visual_flash" => core.cfg.athan_visual_flash = on,
        "show_qiblah" => core.cfg.show_qiblah = on,
        "qibla_clockwise" => core.cfg.qibla_clockwise = on,
        "stop_audio_on_prayer" => core.cfg.stop_audio_on_prayer = on,
        "reminder_visual_notification" => core.cfg.reminder_visual_notification = on,
        "reminder_visual_main" => core.cfg.reminder_visual_main = on,
        "reminder_visual_flash" => core.cfg.reminder_visual_flash = on,
        "lock_on_pray_now" => core.cfg.lock_on_pray_now = on,
        "screensaver_on_pray_now" => core.cfg.screensaver_on_pray_now = on,
        "dbus_enabled" => core.cfg.dbus_enabled = on,
        "show_splash" => core.cfg.show_splash = on,
        _ => return,
    }
    core.save();
}

#[no_mangle]
pub extern "C" fn namaz_core_play_sound(name: *const c_char) -> i32 {
    match unsafe { c_str(name) } {
        Some(name) if !name.trim().is_empty() && audio::play(&name, 0.9) => 1,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_play_path(path: *const c_char) -> i32 {
    match unsafe { c_str(path) } {
        Some(path) if audio::play_path(std::path::Path::new(&path), 0.9) => 1,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_play_folder(folder: *const c_char) -> i32 {
    let Some(folder) = (unsafe { c_str(folder) }) else {
        return 0;
    };
    match audio::pick_from_folder(&folder) {
        Some(path) if audio::play_path(&path, 0.9) => 1,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_play_quran_random() -> i32 {
    let seed = Utc::now().timestamp_subsec_nanos() as u64;
    if audio::play_quran_random(0.9, seed) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_play_random_athan() -> i32 {
    let seed = Utc::now().timestamp_subsec_nanos() as u64;
    match audio::pick_random_athan(seed) {
        Some(path) if audio::play_path(&path, 0.9) => 1,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_play_iqama_random() -> i32 {
    let seed = Utc::now().timestamp_subsec_nanos() as u64;
    if audio::play_iqama(0.9, seed) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn namaz_core_set_volume(volume: i32) {
    audio::set_volume(volume);
}

#[no_mangle]
pub extern "C" fn namaz_core_volume() -> i32 {
    audio::volume()
}

#[no_mangle]
pub extern "C" fn namaz_core_is_playing() -> i32 {
    if audio::is_playing() {
        1
    } else {
        0
    }
}

/// True while the adhan started by `tick` is still playing.  The frontend
/// holds the journal reminder until this becomes false.
#[no_mangle]
pub extern "C" fn namaz_core_is_athan_playing() -> i32 {
    i32::from(audio::is_athan_active())
}

#[no_mangle]
pub extern "C" fn namaz_core_stop_audio() {
    audio::stop();
}

/// Two-tone attention beep for a repeated journal reminder.  Returns 0 when
/// something else (a recitation or the adhan) is already playing.
#[no_mangle]
pub extern "C" fn namaz_core_play_reminder_ping() -> i32 {
    i32::from(audio::ping())
}

#[no_mangle]
pub extern "C" fn namaz_core_close_notifications() {
    close_notifications();
}

#[no_mangle]
pub extern "C" fn namaz_core_available_sounds_json() -> *mut c_char {
    into_c_string(json!(audio::available_sounds()))
}

#[no_mangle]
pub extern "C" fn namaz_core_athan_sounds_json() -> *mut c_char {
    into_c_string(json!(audio::available_athan_sounds()))
}

/// Surah recordings bundled with Namaz, keyed by surah number.
///
/// The preferences dialog uses this to show that a schedule item is complete.
/// The same resolver is used when the reading starts, so the indicator cannot
/// disagree with what is played.
#[no_mangle]
pub extern "C" fn namaz_core_sunnah_files_json() -> *mut c_char {
    let mut map = serde_json::Map::new();
    for (surah, path) in sunnah::bundled_surah_files() {
        map.insert(surah.to_string(), json!(path.to_string_lossy()));
    }
    into_c_string(Value::Object(map))
}

#[no_mangle]
pub extern "C" fn namaz_core_sound_exists(name: *const c_char) -> i32 {
    match unsafe { c_str(name) } {
        Some(name) if audio::sound_available(&name) => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clean directory for runtime state files so tests never touch the
    /// user's real `config.toml` directory.
    fn state_dir() -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join("namaz-core-tests")
            .join(std::process::id().to_string())
            .join(n.to_string());
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create the test state directory");
        dir
    }

    fn test_core(cfg: Config, selected: NaiveDate) -> Core {
        Core {
            cfg,
            selected,
            view: 0,
            seen_events: std::collections::HashSet::new(),
            last_date: selected,
            tracker_mask: 0,
            sunnah_resume_at: None,
            sunnah_saved: None,
            sunnah_have_state: false,
            sunnah_last_save: None,
            sunnah_current_keys: Vec::new(),
            sunnah_current_item: String::new(),
            sunnah_pending: Vec::new(),
            sunnah_pending_dirty: false,
            state_dir: Some(state_dir()),
        }
    }

    fn berlin_config() -> Config {
        let mut cfg = Config::default();
        cfg.city = "Berlin, DE".into();
        cfg.latitude = 52.52;
        cfg.longitude = 13.405;
        cfg.timezone = 1.0;
        cfg.timezone_name = "Europe/Berlin".into();
        cfg.dst_mode = 1;
        cfg.method = 5;
        cfg
    }

    fn berlin_manual_config() -> Config {
        let mut cfg = berlin_config();
        cfg.timezone_name.clear();
        cfg.dst_mode = 0;
        cfg.timezone = 2.0;
        cfg
    }

    #[test]
    fn day_json_has_all_prayers() {
        let core = Core::new();
        let value = core.day_json();
        assert_eq!(value["times"].as_array().unwrap().len(), 6);
        assert!(value["qibla"]["bearing"].as_f64().is_some());
    }

    #[test]
    fn set_view_keeps_the_journal_view() {
        let mut core = test_core(
            berlin_config(),
            NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
        );
        core.set_view(3);
        assert_eq!(core.view, 3);
        assert_eq!(core.day_json()["view"], 3);
        core.set_view(4);
        assert_eq!(core.view, 3);
        core.set_view(-1);
        assert_eq!(core.view, 0);
    }

    #[test]
    fn times_carry_absolute_epoch() {
        let core = test_core(
            berlin_config(),
            NaiveDate::from_ymd_opt(2026, 7, 1).unwrap(),
        );
        let value = core.day_json();
        let times = value["times"].as_array().unwrap();
        for (index, item) in times.iter().enumerate() {
            let seconds = item["seconds"].as_u64().unwrap() as i64;
            let epoch = item["epoch"].as_i64().unwrap();
            let offset = (effective_offset(&core.cfg, core.selected) * 3600.0).round() as i64;
            let expected = core
                .selected
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
                + seconds
                - offset;
            assert_eq!(epoch, expected, "time index {index}");
        }
    }

    #[test]
    fn witr_is_last_third_of_the_night() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        let core = test_core(berlin_config(), date);
        let value = core.day_json();
        let witr = &value["witr"];
        assert_eq!(witr["available"].as_bool(), Some(true));
        let next = date + ChronoDuration::days(1);
        let night_start = value["times"][4]["epoch"].as_i64().unwrap();
        let next_core = test_core(berlin_config(), next);
        let night_end = next_core.day_json()["times"][0]["epoch"].as_i64().unwrap();
        assert_eq!(witr["deadline_epoch"].as_i64(), Some(night_end));
        assert_eq!(
            witr["epoch"].as_i64(),
            Some(night_end - (night_end - night_start) / 3)
        );
        let isha = value["times"][5]["epoch"].as_i64().unwrap();
        assert_eq!(witr["start_epoch"].as_i64(), Some(isha));
        assert!(witr["epoch"].as_i64().unwrap() > isha);
        // The night date is either the current day or the next one.
        let night_date = witr["date"].as_str().unwrap();
        assert!(night_date == "2026-11-18" || night_date == "2026-11-19");
    }

    #[test]
    fn witr_deadline_uses_next_day_offset_on_dst_change() {
        // Berlin switches to summer time on 2026-03-29 at 02:00.
        let date = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap();
        let core = test_core(berlin_config(), date);
        let value = core.day_json();
        let witr = &value["witr"];
        assert_eq!(witr["available"].as_bool(), Some(true));

        let next = date + ChronoDuration::days(1);
        let next_core = test_core(berlin_config(), next);
        let next_value = next_core.day_json();
        let next_fajr_seconds = next_value["times"][0]["seconds"].as_u64().unwrap() as i64;
        let next_offset = (effective_offset(&next_core.cfg, next) * 3600.0).round() as i64;
        let expected_deadline = next.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
            + next_fajr_seconds
            - next_offset;
        assert_eq!(
            witr["deadline_epoch"].as_i64(),
            Some(expected_deadline),
            "the deadline must be the next day's Fajr in the next day's offset"
        );
    }

    #[test]
    fn day_json_for_date_keeps_selection() {
        let selected = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
        let core = test_core(berlin_config(), selected);
        let value = core.day_json_for_date(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
        assert_eq!(value["date"]["iso"], "2026-12-25");
        assert_eq!(core.selected, selected);
    }

    #[test]
    fn tracker_mask_suppresses_only_plain_notification() {
        let mut cfg = berlin_manual_config();
        cfg.notifications_enabled = true;
        let date = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
        let mut core = test_core(cfg, date);
        let times = core.day_json()["times"].as_array().unwrap().clone();
        let fajr = times[0]["seconds"].as_u64().unwrap() as i64;
        let seconds = (effective_offset(&core.cfg, date) * 3600.0).round() as i32;
        let offset = FixedOffset::east_opt(seconds).unwrap();
        let now = offset
            .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            .unwrap();
        let at = now + ChronoDuration::seconds(fajr) + ChronoDuration::seconds(1);
        core.tracker_mask = 1 << 0;
        assert!(core.tracker_notification_masked(0));
        let events = core.tick_at(at);
        // The athan still fires; only the duplicate desktop notification is
        // suppressed.
        assert!(events
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "athan" && event["prayer"] == 0));
    }

    #[test]
    fn month_has_cells() {
        let core = Core::new();
        let value = core.month_json();
        assert!(value["cellsG"].as_array().unwrap().len() >= 28);
    }

    #[test]
    fn automatic_dst_matches_manual_offset_in_summer() {
        let date = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap();
        let auto = test_core(berlin_config(), date);
        let manual = test_core(berlin_manual_config(), date);
        let auto_times = auto.day_json()["times"].as_array().unwrap().clone();
        let manual_times = manual.day_json()["times"].as_array().unwrap().clone();
        for (a, m) in auto_times.iter().zip(manual_times.iter()) {
            assert_eq!(a["short"], m["short"]);
        }
    }

    #[test]
    fn automatic_dst_uses_winter_offset() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 7).unwrap();
        let auto = test_core(berlin_config(), date);
        let manual = test_core(berlin_manual_config(), date);
        let auto_times = auto.day_json()["times"].as_array().unwrap().clone();
        let manual_times = manual.day_json()["times"].as_array().unwrap().clone();
        // CET (+1) is one hour earlier than the summer offset (+2).
        assert_ne!(auto_times[0]["short"], manual_times[0]["short"]);
    }

    #[test]
    fn hijri_csv_has_header_and_rows() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2026, 11, 7).unwrap(),
        );
        let csv = core.csv_hijri_month(2026, 11);
        let lines: Vec<&str> = csv.lines().collect();
        assert!(lines[0].starts_with("Hijri Date,Gregorian Date"));
        assert_eq!(lines.len(), 31);
        assert!(lines[1].contains("2026-11-01"));
    }

    #[test]
    fn outlook_csv_has_calendar_events() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2026, 11, 7).unwrap(),
        );
        let csv = core.csv_outlook_month(2026, 11);
        let lines: Vec<&str> = csv.lines().collect();
        assert!(lines[0].starts_with("Subject,Start Date,Start Time"));
        assert!(lines.len() > 30);
        assert!(lines[1].starts_with("\"Fajr\""));
    }

    #[test]
    fn csv_year_handles_leap_year() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
        );
        let csv = core.csv_year(2024);
        assert_eq!(csv.lines().count(), 367);
        let csv = core.csv_year(2025);
        assert_eq!(csv.lines().count(), 366);
    }

    #[test]
    fn qibla_cardinal_uses_compass_bearings() {
        assert_eq!(qibla_cardinal(294.526907), "West 65.47° North");
        assert_eq!(qibla_cardinal(91.691723), "East 1.69° South");
        assert_eq!(qibla_cardinal(118.99), "East 28.99° South");
        assert_eq!(qibla_cardinal(135.0), "East 45.00° South");
        assert_eq!(qibla_cardinal(0.0), "North 0.00° East");
        assert_eq!(qibla_cardinal(180.0), "South 0.00° West");
    }

    #[test]
    fn config_path_honors_xdg_config_home() {
        let xdg = std::path::Path::new("/tmp/xdg-config");
        let home = std::path::Path::new("/home/user");
        assert_eq!(
            config_path_in(Some(xdg), Some(home)),
            xdg.join("namaz").join("config.toml")
        );
        assert_eq!(
            config_path_in(None, Some(home)),
            home.join(".config").join("namaz").join("config.toml")
        );
        // A relative XDG_CONFIG_HOME is invalid per the XDG base directory
        // specification and must fall back to $HOME.
        assert_eq!(
            config_path_in(Some(std::path::Path::new("relative")), Some(home)),
            home.join(".config").join("namaz").join("config.toml")
        );
    }

    #[test]
    fn dst_transition_days_use_the_new_offset() {
        // Europe/Berlin switches to CEST on 2026-03-29 and back to CET on
        // 2026-10-25.  Fajr must use the offset in effect after the change.
        let mut core = test_core(
            berlin_config(),
            NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
        );
        let times = core.day_json()["times"].as_array().unwrap().clone();
        let spring = times[0]["seconds"].as_u64().unwrap();
        assert!(
            (4 * 3600 + 30 * 60..5 * 3600).contains(&spring),
            "spring Fajr {spring}"
        );

        core.selected = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
        let times = core.day_json()["times"].as_array().unwrap().clone();
        let autumn = times[0]["seconds"].as_u64().unwrap();
        assert!(
            (4 * 3600 + 30 * 60..5 * 3600).contains(&autumn),
            "autumn Fajr {autumn}"
        );
    }

    #[test]
    fn current_prayer_index_handles_missing_ishaa() {
        let normal = [
            Some(100),
            Some(200),
            Some(300),
            Some(400),
            Some(500),
            Some(600),
        ];
        // Before Fajr the previous day's Ishaa is still the current prayer.
        assert_eq!(current_prayer_index(&normal, 50), 5);
        assert_eq!(current_prayer_index(&normal, 350), 2);
        assert_eq!(current_prayer_index(&normal, 700), 5);

        // A polar day with no Ishaa has no current prayer before Dhuhr.
        let polar = [None, None, Some(300), None, None, None];
        assert_eq!(current_prayer_index(&polar, 100), -1);
        assert_eq!(current_prayer_index(&polar, 350), 2);
        assert_eq!(current_prayer_index(&[None; 6], 350), -1);
    }

    #[test]
    fn custom_athan_without_file_stays_silent() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let mut cfg = Config::default();
        cfg.athan_modes[0] = 2;
        cfg.sound_files[0] = "/nonexistent/namaz-custom-athan.wav".into();
        let core = test_core(cfg.clone(), date);
        assert!(core.athan_paths(0, 0).is_empty());

        cfg.athan_modes[0] = 3;
        cfg.athan_folders[0] = "/nonexistent/namaz-custom-folder".into();
        let core = test_core(cfg.clone(), date);
        assert!(core.athan_paths(0, 0).is_empty());

        // The selected/default mode still falls back to the built-in athan.
        cfg.athan_modes[0] = 1;
        cfg.sounds[0].clear();
        let core = test_core(cfg, date);
        assert!(!core.athan_paths(0, 0).is_empty());
    }

    #[test]
    fn qibla_bearing_is_a_stable_compass_bearing() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 7).unwrap();
        let mut cfg = Config::default();
        cfg.qibla_clockwise = true;
        let mut core = test_core(cfg, date);
        let clockwise = core.day_json();
        core.cfg.qibla_clockwise = false;
        let counter = core.day_json();
        assert_eq!(clockwise["qibla"]["bearing"], counter["qibla"]["bearing"]);
        assert_eq!(clockwise["qibla"]["compass"], counter["qibla"]["compass"]);
        assert_eq!(clockwise["qibla"]["cardinal"], counter["qibla"]["cardinal"]);
        assert_eq!(clockwise["qibla"]["clockwise"], true);
        assert_eq!(counter["qibla"]["clockwise"], false);
    }

    #[test]
    fn set_date_updates_selected_day() {
        let mut core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2026, 11, 7).unwrap(),
        );
        core.set_date(NaiveDate::from_ymd_opt(2026, 12, 25).unwrap());
        assert_eq!(core.day_json()["date"]["iso"], "2026-12-25");
    }

    #[test]
    fn due_window_uses_absolute_times() {
        let base = NaiveDate::from_ymd_opt(2026, 11, 7)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap();
        assert!(due_at(base, base, 2));
        assert!(due_at(base + ChronoDuration::seconds(2), base, 2));
        assert!(!due_at(base + ChronoDuration::seconds(3), base, 2));
        assert!(!due_at(base - ChronoDuration::seconds(1), base, 2));
        // A missing event just before midnight is still found after midnight.
        let late = NaiveDate::from_ymd_opt(2026, 11, 8)
            .unwrap()
            .and_hms_opt(0, 0, 30)
            .unwrap();
        let event = NaiveDate::from_ymd_opt(2026, 11, 7)
            .unwrap()
            .and_hms_opt(23, 59, 45)
            .unwrap();
        assert!(due_at(late, event, 120));
    }

    #[test]
    fn legacy_extreme_values_are_migrated() {
        for (legacy, expected) in [(1, 10), (2, 11), (3, 6), (4, 7), (5, 5), (0, 0), (15, 15)] {
            let mut cfg = Config::default();
            cfg.extreme = legacy;
            cfg.sounds[1] = "SHURUQ".into();
            cfg.athan_modes[1] = 1;
            cfg.iqama[1] = 12;
            cfg.iqama_on[1] = true;
            migrate_config(&mut cfg);
            assert_eq!(cfg.extreme, expected, "legacy extreme {legacy}");
            assert!(cfg.sounds[1].is_empty());
            assert_eq!(cfg.athan_modes[1], 0);
            assert_eq!(cfg.iqama[1], 0);
            assert!(!cfg.iqama_on[1]);
        }
    }

    #[test]
    fn original_method_angles_are_preserved() {
        let cfg = Config::default();
        let egypt = app_method(1, &cfg);
        assert_eq!((egypt.fajr_ang, egypt.ishaa_ang), (19.5, 17.5));
        let isna = app_method(4, &cfg);
        assert_eq!((isna.fajr_ang, isna.ishaa_ang), (15.0, 15.0));
        let mwl = app_method(5, &cfg);
        assert_eq!((mwl.fajr_ang, mwl.ishaa_ang), (18.0, 17.0));
        let umm = app_method(6, &cfg);
        assert_eq!(
            (umm.fajr_ang, umm.ishaa_ang, umm.ishaa_inv),
            (18.5, 0.0, 90)
        );
        let kemenag = app_method(9, &cfg);
        assert_eq!((kemenag.fajr_ang, kemenag.ishaa_ang), (20.0, 18.0));
    }

    #[test]
    fn umm_al_qura_uses_the_official_twilight_angles() {
        let mut cfg = Config::default();
        cfg.city = "Makkah, SA".into();
        cfg.latitude = 21.423333;
        cfg.longitude = 39.823333;
        cfg.timezone = 3.0;
        cfg.timezone_name.clear();
        cfg.dst_mode = 0;
        cfg.method = 6;
        cfg.adjust = [0; 6];
        cfg.dhuhr_minutes = 0;
        cfg.maghrib_minutes = 0;
        let date = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let times = get_prayer_times(
            &location(&cfg, date),
            &method(&cfg),
            &Date::new(2026, 11, 6),
        );
        let fajr = times[0].seconds_of_day().unwrap();
        let maghrib = times[4].seconds_of_day().unwrap();
        let ishaa = times[5].seconds_of_day().unwrap();
        // Ishaa is a fixed interval, not a twilight angle.
        assert_eq!(ishaa - maghrib, 90 * 60);

        // The official 18.5° Fajr begins before the old ISNA-style 15°.
        cfg.method = 0;
        cfg.fajr_angle = 15.0;
        let old = get_prayer_times(
            &location(&cfg, date),
            &method(&cfg),
            &Date::new(2026, 11, 6),
        )[0]
        .seconds_of_day()
        .unwrap();
        assert!(
            fajr < old,
            "18.5° Fajr {fajr} must start before the old 15° value {old}"
        );
        assert!(old - fajr >= 15 * 60, "difference was {}s", old - fajr);
    }

    #[test]
    fn year_end_matches_last_row() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2026, 11, 8).unwrap(),
        );
        let value = core.year_json();
        let rows = value["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 365);
        assert_eq!(value["endIso"], rows.last().unwrap()["iso"]);
    }

    #[test]
    fn polar_day_without_fajr_never_uses_fajr_as_next() {
        let mut cfg = Config::default();
        cfg.latitude = 89.0;
        cfg.longitude = 0.0;
        cfg.timezone = 0.0;
        cfg.timezone_name.clear();
        cfg.dst_mode = 0;
        cfg.extreme = 0;
        let today = local_now(&cfg).date_naive();
        let core = test_core(cfg, today);
        let value = core.day_json();
        assert_eq!(value["times"][0]["seconds"], Value::Null);
        // Dhuhr is still defined during a polar night, so the next prayer may
        // legitimately be Dhuhr.  What must never happen is Fajr being chosen
        // when its time is invalid.
        let next = value["next"]["index"].as_i64().unwrap();
        assert_ne!(next, 0);
        if next < 0 {
            assert_eq!(value["next"]["remaining"], -1);
            assert_eq!(value["next"]["countdown"], "");
        } else {
            assert!(value["next"]["remaining"].as_i64().unwrap() >= 0);
        }
    }

    #[test]
    fn non_today_day_has_no_current_prayer() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
        );
        let value = core.day_json();
        assert_eq!(value["current"]["index"], -1);
        assert_eq!(value["current"]["name"], "");
        assert_eq!(value["current"]["windowTitle"], "Namaz");
        assert_eq!(value["next"]["index"], -1);
    }

    #[test]
    fn today_json_has_next_prayer_while_another_date_is_selected() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
        );
        let selected = core.day_json();
        assert_eq!(selected["next"]["index"], -1);

        // The tray must keep showing the real next prayer even when the user
        // has navigated away from today in the calendar.
        let today = core.today_json();
        assert_eq!(today["date"]["today"], true);
        assert!(today["next"]["index"].as_i64().unwrap() >= 0);
    }

    #[test]
    fn tick_advances_selected_date_when_following_today() {
        let mut cfg = Config::default();
        cfg.athan_enabled = false;
        cfg.notifications_enabled = false;
        cfg.reminder_visual_notification = false;
        let offset = FixedOffset::east_opt(7 * 3600).unwrap();
        let mut core = test_core(cfg, NaiveDate::from_ymd_opt(2026, 11, 8).unwrap());
        let now = offset
            .with_ymd_and_hms(2026, 11, 9, 0, 0, 30)
            .single()
            .unwrap();
        core.tick_at(now);
        assert_eq!(core.selected, NaiveDate::from_ymd_opt(2026, 11, 9).unwrap());
    }

    #[test]
    fn tick_keeps_manually_selected_date_after_midnight() {
        let mut cfg = Config::default();
        cfg.athan_enabled = false;
        cfg.notifications_enabled = false;
        cfg.reminder_visual_notification = false;
        let offset = FixedOffset::east_opt(7 * 3600).unwrap();
        let mut core = test_core(cfg, NaiveDate::from_ymd_opt(2026, 11, 8).unwrap());
        let browsing = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        core.set_date(browsing);
        let now = offset
            .with_ymd_and_hms(2026, 11, 9, 0, 0, 30)
            .single()
            .unwrap();
        core.tick_at(now);
        assert_eq!(core.selected, browsing);
    }

    #[test]
    fn hijri_grid_respects_offset() {
        for offset in [-1, 0, 1] {
            let mut cfg = Config::default();
            cfg.hijri_offset = offset;
            let selected = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
            let core = test_core(cfg, selected);
            let day = core.day_json();
            let month = core.month_json();
            let hijri_day = day["date"]["hijriDay"].as_i64().unwrap();
            let selected_cells: Vec<_> = month["cellsH"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|cell| cell["selected"].as_bool().unwrap_or(false))
                .collect();
            assert_eq!(selected_cells.len(), 1, "offset {offset}");
            assert_eq!(selected_cells[0]["day"].as_i64(), Some(hijri_day));
            assert_eq!(selected_cells[0]["iso"], "2026-11-05");
        }
    }

    #[test]
    fn hijri_csv_uses_a_real_hijri_month() {
        let core = test_core(
            Config::default(),
            NaiveDate::from_ymd_opt(2026, 11, 5).unwrap(),
        );
        let csv = core.csv_hijri_month_by_hijri(1448, 5);
        let lines: Vec<&str> = csv.lines().collect();
        assert!(lines[0].starts_with("Hijri Date,Gregorian Date"));
        assert!(
            lines.len() == 30 || lines.len() == 31,
            "rows: {}",
            lines.len()
        );
        assert!(lines[1].starts_with("1448-05-01"));
        assert!(lines.last().unwrap().starts_with("1448-05-"));
    }

    #[test]
    fn tick_delivers_iqama_after_midnight() {
        let mut cfg = Config::default();
        cfg.city = "Palembang".into();
        cfg.latitude = -2.9055;
        cfg.longitude = 104.7612;
        cfg.timezone = 7.0;
        cfg.athan_enabled = false;
        cfg.notifications_enabled = false;
        cfg.reminder_visual_notification = false;
        cfg.iqama_on = [false; 6];
        cfg.iqama = [0; 6];
        // Make the Ishaa iqama cross midnight.
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let times = get_prayer_times(
            &location(&cfg, date),
            &method(&cfg),
            &Date::new(2026, 11, 8),
        );
        let ishaa = times[5].seconds_of_day().unwrap() as i64;
        let minutes = ((24 * 3600 - ishaa) / 60 + 10) as i32;
        cfg.iqama[5] = minutes;
        cfg.iqama_on[5] = true;
        let mut core = test_core(cfg, date);
        let offset = FixedOffset::east_opt(7 * 3600).unwrap();
        let now = offset
            .with_ymd_and_hms(2026, 11, 9, 0, 10, 5)
            .single()
            .unwrap();
        let events = core.tick_at(now);
        let events = events.as_array().unwrap();
        assert_eq!(events.len(), 1, "events: {events:?}");
        assert_eq!(events[0]["type"], "reminder");
        assert!(events[0]["body"].as_str().unwrap().contains("Iqama"));
        // The same event must not fire twice.
        let again = core.tick_at(now + ChronoDuration::seconds(1));
        assert!(again.as_array().unwrap().is_empty());
    }

    fn athan_test_core() -> (Core, i64, FixedOffset) {
        let mut cfg = Config::default();
        cfg.city = "Palembang".into();
        cfg.latitude = -2.9055;
        cfg.longitude = 104.7612;
        cfg.timezone = 7.0;
        cfg.athan_enabled = false;
        cfg.notifications_enabled = false;
        cfg.reminder_visual_notification = false;
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let times = get_prayer_times(
            &location(&cfg, date),
            &method(&cfg),
            &Date::new(2026, 11, 8),
        );
        let fajr = times[0].seconds_of_day().unwrap() as i64;
        let offset = FixedOffset::east_opt(7 * 3600).unwrap();
        (test_core(cfg, date), fajr, offset)
    }

    #[test]
    fn tick_plays_athan_on_time() {
        let (mut core, fajr, offset) = athan_test_core();
        let now = offset
            .with_ymd_and_hms(2026, 11, 8, 0, 0, 0)
            .single()
            .unwrap()
            + ChronoDuration::seconds(fajr + 2);
        let events = core.tick_at(now);
        assert!(events
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "athan"));
    }

    #[test]
    fn tick_does_not_replay_stale_athan() {
        let (mut core, fajr, offset) = athan_test_core();
        let now = offset
            .with_ymd_and_hms(2026, 11, 8, 0, 0, 0)
            .single()
            .unwrap()
            + ChronoDuration::seconds(fajr + 10 * 60);
        let events = core.tick_at(now);
        assert!(!events
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "athan"));
    }

    #[test]
    fn athan_sound_list_contains_only_athans() {
        let sounds = audio::available_athan_sounds();
        // The test binary is not installed, so the bundled audio directory is
        // the source of truth.  It must expose the adhan and nothing else.
        if !sounds.is_empty() {
            assert!(sounds.contains(&"ADHAN".to_string()));
        }
        assert!(!sounds.iter().any(|name| name.starts_with("IQAMA")));
        assert!(!sounds.iter().any(|name| name.starts_with("DUA")));
        assert!(!sounds.iter().any(|name| name == "ALIHLAS"));
    }

    #[test]
    fn config_roundtrip_and_corrupt_backup() {
        let dir = std::env::temp_dir().join(format!(
            "namaz-core-test-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let mut cfg = Config::default();
        cfg.city = "Roundtrip".into();
        cfg.hijri_offset = 2;
        cfg.extreme = 10;
        assert!(save_config_to(&cfg, &path));
        let loaded = load_config_from(&path);
        assert_eq!(loaded.city, "Roundtrip");
        assert_eq!(loaded.hijri_offset, 2);
        assert_eq!(loaded.extreme, 10);

        std::fs::write(&path, "this is not toml [[[").unwrap();
        let fallback = load_config_from(&path);
        assert_eq!(fallback.city, Config::default().city);
        assert!(path.with_extension("toml.broken").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sunnah_test_core(date: NaiveDate) -> (Core, i64, FixedOffset) {
        let mut cfg = Config::default();
        cfg.city = "Palembang".into();
        cfg.latitude = -2.9055;
        cfg.longitude = 104.7612;
        cfg.timezone = 7.0;
        cfg.athan_enabled = true;
        // Keep the test away from the real output device.  The athan event is
        // still emitted; only its audio is skipped.
        cfg.athan_modes = [0; 6];
        cfg.notifications_enabled = false;
        cfg.reminder_visual_notification = false;
        cfg.sunnah_enabled = true;
        let times = get_prayer_times(
            &location(&cfg, date),
            &method(&cfg),
            &Date::new(date.year(), date.month() as i32, date.day() as i32),
        );
        let fajr = times[0].seconds_of_day().unwrap() as i64;
        let offset = FixedOffset::east_opt(7 * 3600).unwrap();
        (test_core(cfg, date), fajr, offset)
    }

    fn at_seconds(
        offset: FixedOffset,
        date: NaiveDate,
        seconds: i64,
    ) -> chrono::DateTime<FixedOffset> {
        offset
            .with_ymd_and_hms(date.year(), date.month(), date.day(), 0, 0, 0)
            .single()
            .unwrap()
            + ChronoDuration::seconds(seconds)
    }

    fn prayer_seconds(core: &Core, date: NaiveDate, index: usize) -> i64 {
        let times = get_prayer_times(
            &location(&core.cfg, date),
            &method(&core.cfg),
            &Date::new(date.year(), date.month() as i32, date.day() as i32),
        );
        times[index].seconds_of_day().unwrap() as i64
    }

    /// Shipped offset of a schedule item, so tests do not repeat the preset.
    fn sunnah_offset(core: &Core, id: &str) -> i64 {
        core.cfg
            .sunnah_items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.offset as i64)
            .unwrap_or_else(|| panic!("schedule item {id} is missing"))
    }

    /// A reading counts only when the core actually queued it.  A `sunnah`
    /// event with `started: false` means the files were missing or the audio
    /// output refused, which is exactly the failure these tests must catch.
    fn has_sunnah_event(value: &Value, id: &str) -> bool {
        value
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "sunnah" && event["id"] == id && event["started"] == true)
    }

    /// The five obligatory prayers whose readings follow the journal
    /// confirmation, with the offset from the shipped presets.
    const POST_PRAYER_READINGS: [(usize, &str, i64); 5] = [
        (0, "fajr", 12),
        (2, "dhuhr", 10),
        (3, "asr", 10),
        (4, "maghrib", 12),
        (5, "ishaa", 12),
    ];

    #[test]
    fn sunnah_reading_starts_after_the_journal_confirmation() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, fajr, offset) = sunnah_test_core(date);

        // The old prayer-time anchor no longer starts the reading.
        let old_anchor = at_seconds(offset, date, fajr + 12 * 60 + 1);
        assert!(!has_sunnah_event(&core.tick_at(old_anchor), "fajr"));

        // The user prays ten minutes after the adhan and confirms.
        let confirmed = at_seconds(offset, date, fajr + 10 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        assert!(!has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::seconds(1)),
            "fajr"
        ));
        let due = confirmed + ChronoDuration::minutes(12);
        assert!(has_sunnah_event(
            &core.tick_at(due + ChronoDuration::seconds(1)),
            "fajr"
        ));
        assert!(!has_sunnah_event(
            &core.tick_at(due + ChronoDuration::seconds(2)),
            "fajr"
        ));
    }

    #[test]
    fn sunnah_reading_rejects_a_stale_start() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, fajr, offset) = sunnah_test_core(date);
        let confirmed = at_seconds(offset, date, fajr + 10 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        // Inside the five-minute grace the reading still happens.
        let inside = confirmed + ChronoDuration::minutes(12 + 4);
        assert!(has_sunnah_event(&core.tick_at(inside), "fajr"));

        // Hours later it must not be replayed, like the athan.
        let (mut late, _, _) = sunnah_test_core(date);
        late.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        let after = confirmed + ChronoDuration::minutes(12 + 60);
        assert!(!has_sunnah_event(&late.tick_at(after), "fajr"));
    }

    #[test]
    fn late_confirmation_starts_immediately_before_the_next_prayer() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, offset) = sunnah_test_core(date);
        let times = get_prayer_times(
            &location(&core.cfg, date),
            &method(&core.cfg),
            &Date::new(date.year(), date.month() as i32, date.day() as i32),
        );
        let asr = times[3].seconds_of_day().unwrap() as i64;
        // Dhuhr is confirmed five minutes before Asr; its ten-minute offset
        // would cross the next adhan, so the reading starts at once.
        let confirmed = at_seconds(offset, date, asr - 5 * 60);
        core.confirm_prayer_at(2, date, confirmed.timestamp(), confirmed);
        assert!(has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::seconds(1)),
            "dhuhr"
        ));
    }

    #[test]
    fn sunnah_reading_honors_the_master_switch() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, fajr, offset) = sunnah_test_core(date);
        core.cfg.sunnah_enabled = false;
        let confirmed = at_seconds(offset, date, fajr + 10 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        assert!(!has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::minutes(12)),
            "fajr"
        ));

        // A disabled item stays silent while the others still run.
        let (mut core, _, _) = sunnah_test_core(date);
        for item in &mut core.cfg.sunnah_items {
            if item.id == "fajr" {
                item.enabled = false;
            }
        }
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        assert!(!has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::minutes(12)),
            "fajr"
        ));
    }

    #[test]
    fn adhan_alone_never_starts_a_post_prayer_reading() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        for (index, id, offset) in POST_PRAYER_READINGS {
            let (mut core, _, off) = sunnah_test_core(date);
            let seconds = prayer_seconds(&core, date, index);

            // The adhan itself must not queue a reading.
            let events = core.tick_at(at_seconds(off, date, seconds + 1));
            assert!(
                !has_sunnah_event(&events, id),
                "{id} started from the adhan alone"
            );

            // Neither does the old clock anchor, even minutes after the
            // prayer.  Only the journal confirmation may start it.
            let events = core.tick_at(at_seconds(off, date, seconds + offset * 60 + 1));
            assert!(
                !has_sunnah_event(&events, id),
                "{id} started from the clock without a confirmation"
            );
        }
    }

    #[test]
    fn every_post_prayer_reading_waits_for_its_own_confirmation() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        for (index, id, offset) in POST_PRAYER_READINGS {
            let (mut core, _, off) = sunnah_test_core(date);
            let seconds = prayer_seconds(&core, date, index);
            let confirmed = at_seconds(off, date, seconds + 5 * 60);
            core.confirm_prayer_at(index, date, confirmed.timestamp(), confirmed);
            let due = confirmed + ChronoDuration::minutes(offset);

            assert!(
                !has_sunnah_event(&core.tick_at(due - ChronoDuration::seconds(1)), id),
                "{id} started before its offset elapsed"
            );
            assert!(
                has_sunnah_event(&core.tick_at(due + ChronoDuration::seconds(1)), id),
                "{id} did not start after its confirmation"
            );
            assert!(
                !has_sunnah_event(&core.tick_at(due + ChronoDuration::seconds(2)), id),
                "{id} started twice"
            );
        }
    }

    #[test]
    fn a_confirmation_only_starts_the_reading_of_that_prayer() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        assert!(has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::minutes(12) + ChronoDuration::seconds(1)),
            "fajr"
        ));

        // Confirming Fajr must not arm Dhuhr, Asr, Maghrib or Ishaa.
        for (index, id, offset) in POST_PRAYER_READINGS {
            if index == 0 {
                continue;
            }
            let seconds = prayer_seconds(&core, date, index);
            let events = core.tick_at(at_seconds(off, date, seconds + offset * 60 + 1));
            assert!(
                !has_sunnah_event(&events, id),
                "{id} started without its own confirmation"
            );
        }
    }

    #[test]
    fn repeated_confirmations_queue_one_reading() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let first = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, first.timestamp(), first);
        // A duplicate signal from the UI (or a second Confirm press) must
        // replace the queued item instead of queueing another reading.
        let second = first + ChronoDuration::seconds(10);
        core.confirm_prayer_at(0, date, second.timestamp(), second);
        let events =
            core.tick_at(second + ChronoDuration::minutes(12) + ChronoDuration::seconds(1));
        let count = events
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| {
                event["type"] == "sunnah" && event["id"] == "fajr" && event["started"] == true
            })
            .count();
        assert_eq!(count, 1, "a repeated confirmation queued two readings");
    }

    #[test]
    fn a_confirmation_survives_a_restart() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);

        // The confirmation reaches the disk immediately: the machine may shut
        // down before the offset elapses.
        let path = pending_state_path(core.state_dir.as_deref());
        let saved = sunnah::load_pending_from(&path).expect("the confirmation was written");
        assert_eq!(saved.items.len(), 1);

        // A fresh process restores the queue and plays without a second
        // confirmation signal.
        let mut restarted = test_core(core.cfg.clone(), date);
        restarted.sunnah_pending = restore_pending(&restarted.cfg, saved, &confirmed);
        assert_eq!(restarted.sunnah_pending.len(), 1);
        let due = confirmed + ChronoDuration::minutes(12);
        assert_eq!(restarted.sunnah_pending[0].due, due.naive_local());

        let events = restarted.tick_at(due + ChronoDuration::seconds(1));
        assert!(has_sunnah_event(&events, "fajr"));
        // The queue is emptied and its file removed, so another restart cannot
        // replay the reading.
        assert!(restarted.sunnah_pending.is_empty());
        assert!(
            !pending_state_path(restarted.state_dir.as_deref()).exists(),
            "the pending file survived the started reading"
        );
    }

    #[test]
    fn a_restored_confirmation_respects_an_edited_offset() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        let state = pending_state(&core.sunnah_pending);

        // The user changes the offset while Namaz is closed.  The due moment
        // is recomputed from the stored confirmation, not replayed stale.
        let mut cfg = core.cfg.clone();
        cfg.sunnah_items
            .iter_mut()
            .find(|item| item.id == "fajr")
            .unwrap()
            .offset = 0;
        let mut restarted = test_core(cfg, date);
        restarted.sunnah_pending = restore_pending(&restarted.cfg, state, &confirmed);
        assert_eq!(restarted.sunnah_pending.len(), 1);
        assert_eq!(
            restarted.sunnah_pending[0].due,
            confirmed.naive_local(),
            "the edited offset was ignored"
        );
        assert!(has_sunnah_event(
            &restarted.tick_at(confirmed + ChronoDuration::seconds(1)),
            "fajr"
        ));
    }

    #[test]
    fn an_expired_confirmation_is_not_replayed_after_a_restart() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        let state = pending_state(&core.sunnah_pending);

        // The machine was off for ten minutes after the due moment, which is
        // beyond the sunnah grace window.
        let late = confirmed + ChronoDuration::minutes(12 + 10);
        let mut restarted = test_core(core.cfg.clone(), date);
        restarted.sunnah_pending = restore_pending(&restarted.cfg, state, &late);
        let events = restarted.tick_at(late);
        assert!(
            !has_sunnah_event(&events, "fajr"),
            "a stale confirmation replayed hours late"
        );
        assert!(restarted.sunnah_pending.is_empty());
    }

    #[test]
    fn a_confirmation_for_a_disabled_item_is_not_restored() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        let state = pending_state(&core.sunnah_pending);

        let mut cfg = core.cfg.clone();
        cfg.sunnah_items
            .iter_mut()
            .find(|item| item.id == "fajr")
            .unwrap()
            .enabled = false;
        assert!(restore_pending(&cfg, state, &confirmed).is_empty());
    }

    #[test]
    fn a_confirmation_from_another_day_is_not_restored() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        let state = pending_state(&core.sunnah_pending);

        // Two days later the file is stale; a confirmation belongs to today
        // or to yesterday's Ishaa only.
        let later = confirmed + ChronoDuration::days(2);
        assert!(restore_pending(&core.cfg, state, &later).is_empty());
    }

    #[test]
    fn a_confirmation_after_its_prayer_window_is_not_restored() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let dhuhr = prayer_seconds(&core, date, 2);
        let confirmed = at_seconds(off, date, dhuhr + 5 * 60);
        core.confirm_prayer_at(2, date, confirmed.timestamp(), confirmed);
        let state = pending_state(&core.sunnah_pending);

        // Restarting after Asr began leaves no room for a Dhuhr reading.
        let asr = prayer_seconds(&core, date, 3);
        let later = at_seconds(off, date, asr + 60);
        assert!(restore_pending(&core.cfg, state, &later).is_empty());
    }

    #[test]
    fn disabling_sunnah_removes_the_pending_file() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let fajr = prayer_seconds(&core, date, 0);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
        let path = pending_state_path(core.state_dir.as_deref());
        assert!(path.is_file());

        core.cfg.sunnah_enabled = false;
        core.tick_at(confirmed + ChronoDuration::seconds(1));
        assert!(core.sunnah_pending.is_empty());
        assert!(
            !path.is_file(),
            "the pending file outlived the disabled feature"
        );
    }

    #[test]
    fn disabling_the_feature_drops_a_pending_reading() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        for switch in ["sunnah", "audio"] {
            let (mut core, _, off) = sunnah_test_core(date);
            let fajr = prayer_seconds(&core, date, 0);
            let confirmed = at_seconds(off, date, fajr + 5 * 60);
            core.confirm_prayer_at(0, date, confirmed.timestamp(), confirmed);
            if switch == "sunnah" {
                core.cfg.sunnah_enabled = false;
            } else {
                core.cfg.athan_enabled = false;
            }
            let due = confirmed + ChronoDuration::minutes(12) + ChronoDuration::seconds(1);
            assert!(
                !has_sunnah_event(&core.tick_at(due), "fajr"),
                "{switch} disabled but the reading still started"
            );
            if switch == "sunnah" {
                core.cfg.sunnah_enabled = true;
            } else {
                core.cfg.athan_enabled = true;
            }
            assert!(
                !has_sunnah_event(&core.tick_at(due + ChronoDuration::seconds(1)), "fajr"),
                "re-enabling {switch} resurrected a dropped reading"
            );
        }
    }

    #[test]
    fn clock_anchored_readings_do_not_need_a_confirmation() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let ishaa = prayer_seconds(&core, date, 5);
        assert!(
            has_sunnah_event(
                &core.tick_at(at_seconds(off, date, ishaa + 90 * 60 + 1)),
                "sleep"
            ),
            "the before-sleep reading is anchored to the clock"
        );
    }

    #[test]
    fn an_ishaa_confirmation_after_midnight_keeps_the_previous_date() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        // Ishaa belongs to Sunday even when the confirmation is close to
        // midnight; its offset crosses into Monday.
        let confirmed = at_seconds(off, date, 23 * 3600 + 55 * 60);
        core.confirm_prayer_at(5, date, confirmed.timestamp(), confirmed);
        let due = confirmed + ChronoDuration::minutes(12);
        assert_eq!(due.date_naive(), date + ChronoDuration::days(1));
        assert!(!has_sunnah_event(
            &core.tick_at(due - ChronoDuration::seconds(1)),
            "ishaa"
        ));
        assert!(has_sunnah_event(
            &core.tick_at(due + ChronoDuration::seconds(1)),
            "ishaa"
        ));
    }

    #[test]
    fn a_confirmation_at_the_next_prayer_schedules_nothing() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let asr = prayer_seconds(&core, date, 3);
        // Confirming Dhuhr exactly when Asr begins leaves no window for a
        // reading; the next adhan owns that second.
        let confirmed = at_seconds(off, date, asr);
        core.confirm_prayer_at(2, date, confirmed.timestamp(), confirmed);
        assert!(!has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::seconds(1)),
            "dhuhr"
        ));
    }

    #[test]
    fn confirmations_without_a_journal_entry_are_ignored() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, fajr, off) = sunnah_test_core(date);
        let confirmed = at_seconds(off, date, fajr + 5 * 60);
        // Sunrise has no journal entry, and an out-of-range index cannot be a
        // prayer at all.
        core.confirm_prayer_at(1, date, confirmed.timestamp(), confirmed);
        core.confirm_prayer_at(6, date, confirmed.timestamp(), confirmed);
        core.confirm_prayer_at(usize::MAX, date, confirmed.timestamp(), confirmed);
        assert!(core.sunnah_pending.is_empty());
    }

    #[test]
    fn a_confirmation_without_a_timestamp_uses_now() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, fajr, off) = sunnah_test_core(date);
        let now = at_seconds(off, date, fajr + 5 * 60);
        // The C ABI documents 0 as "use the current moment"; a missing
        // timestamp must not silently drop the reading.
        core.confirm_prayer_at(0, date, 0, now);
        assert_eq!(core.sunnah_pending.len(), 1);
        assert_eq!(
            core.sunnah_pending[0].due,
            now.naive_local() + ChronoDuration::minutes(12)
        );
    }

    #[test]
    fn confirming_a_prayer_does_not_arm_clock_anchored_items() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        let ishaa = prayer_seconds(&core, date, 5);
        let confirmed = at_seconds(off, date, ishaa + 5 * 60);
        core.confirm_prayer_at(5, date, confirmed.timestamp(), confirmed);
        // Ishaa's post-prayer reading is queued; the before-sleep reading is
        // anchored to Ishaa but keeps its clock, so it must not be armed here.
        assert_eq!(core.sunnah_pending.len(), 1);
        assert_eq!(core.sunnah_pending[0].item, "ishaa");
    }

    #[test]
    fn sunrise_has_no_confirmation_reading() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, _, off) = sunnah_test_core(date);
        core.cfg.sunnah_items.push(sunnah::SunnahItem {
            id: "shuruq_test".into(),
            anchor: "shuruq".into(),
            after_confirmation: true,
            tracks: vec![sunnah::SunnahTrack {
                source: "surah:112".into(),
                repeat: 1,
            }],
            ..Default::default()
        });

        let shuruq = prayer_seconds(&core, date, 1);
        let confirmed = at_seconds(off, date, shuruq + 60);
        core.confirm_prayer_at(1, date, confirmed.timestamp(), confirmed);
        assert!(!has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::seconds(1)),
            "shuruq_test"
        ));
    }

    #[test]
    fn friday_fajr_reading_also_waits_for_the_confirmation() {
        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let (mut core, fajr, off) = sunnah_test_core(friday);
        let minutes = sunnah_offset(&core, "fajr_friday");
        // The old clock anchor stays silent without a journal confirmation.
        assert!(!has_sunnah_event(
            &core.tick_at(at_seconds(off, friday, fajr + minutes * 60 + 1)),
            "fajr_friday"
        ));
        let confirmed = at_seconds(off, friday, fajr + 5 * 60);
        core.confirm_prayer_at(0, friday, confirmed.timestamp(), confirmed);
        assert!(has_sunnah_event(
            &core
                .tick_at(confirmed + ChronoDuration::minutes(minutes) + ChronoDuration::seconds(1)),
            "fajr_friday"
        ));
    }

    #[test]
    fn friday_fajr_reading_joins_the_fajr_reading() {
        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let (mut core, fajr, off) = sunnah_test_core(friday);
        let confirmed = at_seconds(off, friday, fajr + 5 * 60);
        core.confirm_prayer_at(0, friday, confirmed.timestamp(), confirmed);
        // Both readings must wait for the same moment: the audio worker then
        // appends the Friday tracks to the reading that is already playing,
        // and the group keeps one isti'adha/Bismillah instead of two.
        let mut dues: Vec<(String, NaiveDateTime)> = core
            .sunnah_pending
            .iter()
            .map(|pending| (pending.item.clone(), pending.due))
            .collect();
        dues.sort_by(|left, right| left.0.cmp(&right.0));
        assert_eq!(dues.len(), 2, "both Fajr items should be queued");
        assert_eq!(dues[0].0, "fajr");
        assert_eq!(dues[1].0, "fajr_friday");
        assert_eq!(
            dues[0].1, dues[1].1,
            "the Friday reading must share the Fajr moment"
        );

        let events =
            core.tick_at(dues[0].1.and_local_timezone(off).unwrap() + ChronoDuration::seconds(1));
        assert!(has_sunnah_event(&events, "fajr"));
        assert!(has_sunnah_event(&events, "fajr_friday"));
    }

    #[test]
    fn friday_items_run_only_on_friday() {
        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        assert_eq!(friday.weekday(), chrono::Weekday::Fri);
        let (mut core, fajr, offset) = sunnah_test_core(friday);
        let minutes = sunnah_offset(&core, "fajr_friday");
        let confirmed = at_seconds(offset, friday, fajr + 10 * 60);
        core.confirm_prayer_at(0, friday, confirmed.timestamp(), confirmed);
        assert!(has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::minutes(minutes)),
            "fajr_friday"
        ));

        let sunday = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
        let (mut core, fajr, offset) = sunnah_test_core(sunday);
        let minutes = sunnah_offset(&core, "fajr_friday");
        let confirmed = at_seconds(offset, sunday, fajr + 10 * 60);
        core.confirm_prayer_at(0, sunday, confirmed.timestamp(), confirmed);
        assert!(!has_sunnah_event(
            &core.tick_at(confirmed + ChronoDuration::minutes(minutes)),
            "fajr_friday"
        ));
    }

    #[test]
    fn friday_kahf_starts_after_dhuhr() {
        let friday = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let (mut core, fajr, offset) = sunnah_test_core(friday);
        let times = get_prayer_times(
            &location(&core.cfg, friday),
            &method(&core.cfg),
            &Date::new(friday.year(), friday.month() as i32, friday.day() as i32),
        );
        let dhuhr = times[2].seconds_of_day().unwrap() as i64;

        // The old Fajr anchor no longer starts the reading.
        assert!(!has_sunnah_event(
            &core.tick_at(at_seconds(offset, friday, fajr + 30 * 60 + 1)),
            "friday_kahf"
        ));

        let (mut core, _, _) = sunnah_test_core(friday);
        assert!(has_sunnah_event(
            &core.tick_at(at_seconds(offset, friday, dhuhr + 30 * 60 + 1)),
            "friday_kahf"
        ));
    }

    #[test]
    fn sunnah_schedule_survives_the_config_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "namaz-sunnah-config-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let mut cfg = Config::default();
        let fajr = cfg
            .sunnah_items
            .iter_mut()
            .find(|item| item.id == "fajr")
            .unwrap();
        fajr.enabled = false;
        fajr.offset = 33;
        fajr.after_confirmation = false;
        cfg.sunnah_continue_after_restart = false;
        cfg.sunnah_continue_minutes = 25;
        assert!(save_config_to(&cfg, &path));
        let loaded = load_config_from(&path);
        assert_eq!(loaded.sunnah_items.len(), sunnah::default_items().len());
        assert!(!loaded.sunnah_continue_after_restart);
        assert_eq!(loaded.sunnah_continue_minutes, 25);
        let fajr = loaded
            .sunnah_items
            .iter()
            .find(|item| item.id == "fajr")
            .unwrap();
        assert!(!fajr.enabled);
        assert_eq!(fajr.offset, 33);
        assert!(!fajr.after_confirmation);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_sunnah_configs_move_the_prayer_readings_to_confirmation() {
        let mut cfg = Config::default();
        cfg.sunnah_schedule_version = 0;
        for item in &mut cfg.sunnah_items {
            item.after_confirmation = false;
        }
        // The old preset anchored Al-Kahf to Fajr.
        for item in &mut cfg.sunnah_items {
            if item.id == "friday_kahf" {
                item.anchor = "fajr".to_string();
            }
        }
        migrate_config(&mut cfg);
        assert_eq!(cfg.sunnah_schedule_version, 4);
        for item in &cfg.sunnah_items {
            let post_prayer = matches!(
                item.id.as_str(),
                "fajr" | "fajr_friday" | "dhuhr" | "asr" | "maghrib" | "ishaa"
            );
            assert_eq!(
                item.after_confirmation, post_prayer,
                "unexpected trigger for {}",
                item.id
            );
            if item.id == "friday_kahf" {
                assert_eq!(item.anchor, "dhuhr", "Al-Kahf should follow Dhuhr");
            }
        }
    }

    #[test]
    fn the_old_friday_fajr_offset_joins_the_regular_reading() {
        let mut cfg = Config::default();
        cfg.sunnah_schedule_version = 3;
        for item in &mut cfg.sunnah_items {
            if item.id == "fajr_friday" {
                item.offset = 20;
            }
        }
        migrate_config(&mut cfg);
        assert_eq!(cfg.sunnah_schedule_version, 4);
        let fajr = cfg
            .sunnah_items
            .iter()
            .find(|item| item.id == "fajr")
            .unwrap();
        let friday = cfg
            .sunnah_items
            .iter()
            .find(|item| item.id == "fajr_friday")
            .unwrap();
        assert_eq!(
            friday.offset, fajr.offset,
            "the Friday reading must share the Fajr moment"
        );
    }

    #[test]
    fn a_custom_friday_fajr_offset_is_not_migrated() {
        let mut cfg = Config::default();
        cfg.sunnah_schedule_version = 3;
        for item in &mut cfg.sunnah_items {
            if item.id == "fajr_friday" {
                item.offset = 45;
            }
        }
        migrate_config(&mut cfg);
        assert_eq!(cfg.sunnah_schedule_version, 4);
        let friday = cfg
            .sunnah_items
            .iter()
            .find(|item| item.id == "fajr_friday")
            .unwrap();
        assert_eq!(friday.offset, 45);
    }

    #[test]
    fn a_custom_friday_anchor_is_not_migrated() {
        let mut cfg = Config::default();
        cfg.sunnah_schedule_version = 2;
        for item in &mut cfg.sunnah_items {
            if item.id == "friday_kahf" {
                item.anchor = "asr".to_string();
            }
        }
        migrate_config(&mut cfg);
        assert_eq!(cfg.sunnah_schedule_version, 4);
        let kahf = cfg
            .sunnah_items
            .iter()
            .find(|item| item.id == "friday_kahf")
            .unwrap();
        assert_eq!(kahf.anchor, "asr");
    }
}
