//! Athan playback.  Uses rodio on top of cpal/PipeWire/ALSA.
//!
//! A dedicated worker thread keeps the output stream alive and makes
//! "Stop Audio" reliable even while a long recitation is playing.  Audio is
//! queued as a playlist so consecutive files play without a gap.
//!
//! rodio is built with its `tracing` feature on purpose: without it, every
//! ALSA stream error is printed to stderr directly from the audio thread, so a
//! single dead device floods the terminal with identical lines.  Namaz has no
//! tracing subscriber, so those events are dropped and the watchdog below
//! reports the failure once.
//!
//! cpal is vendored in `third_party/cpal` because 0.15.3 retries a failed
//! ALSA write forever.  The patched worker backs off and exits after repeated
//! write errors, so `Stop`/`Drop` can join it and the sink position stops
//! advancing, which lets the watchdog below recover the device.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use rodio::source::{SineWave, Zero};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

/// Device loss (Bluetooth headset unplugged, PipeWire restarted, resume from
/// suspend) surfaces as a stream error: cpal keeps polling the dead ALSA
/// descriptor and the sink stops draining.  Without a watchdog the playback
/// flag would stay set forever, the current recitation would be lost silently
/// and the UI would keep showing "playing".  Watch the playback position and
/// tear the stream down once it stops moving; the next Play reopens the
/// device.
const STALL_TIMEOUT: Duration = Duration::from_secs(3);

/// Unit tests must never touch the real output device: a test run would
/// otherwise play long surahs, and the result would depend on the machine's
/// speakers.  The queue functions still report success so the scheduling
/// logic is exercised without producing sound.
#[cfg(test)]
const REAL_AUDIO: bool = false;
#[cfg(not(test))]
const REAL_AUDIO: bool = true;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Preview, startup sound, reminder: anything that is not an adhan and is
    /// not an automatic sunnah reading.
    Other,
    Athan,
    Sunnah,
}

enum Command {
    Play(Vec<PathBuf>, f32, Kind),
    /// Extend the sunnah reading that is currently playing (or waiting to
    /// resume after the prayer) instead of cutting it off.
    Append(Vec<PathBuf>),
    /// Continue a reading that was interrupted by an adhan.
    Resume,
    /// Continue a reading loaded from the restart state file.
    ResumeAt(Vec<PathBuf>, usize, Duration),
    /// Short two-tone beep that asks for attention without touching the
    /// adhan flag.  Used when the journal reminder is repeated.
    Ping(f32),
    Stop,
    SetVolume(f32),
}

/// A sunnah reading interrupted by the adhan.
///
/// The output device is closed when playback stops (that is what lets Namaz
/// recover from a dead PipeWire/Bluetooth device), so the position cannot be
/// preserved by keeping a paused sink around.  Instead the playlist, the
/// current track and the offset inside it are remembered and the source is
/// rebuilt with `skip_duration` when the reading continues.
struct PausedSunnah {
    paths: Vec<PathBuf>,
    index: usize,
    offset: Duration,
}

/// Current position of a reading, for the restart state file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub paths: Vec<PathBuf>,
    pub index: usize,
    pub offset: Duration,
}

static TX: OnceLock<Mutex<Sender<Command>>> = OnceLock::new();
static WAVE_DIR: OnceLock<PathBuf> = OnceLock::new();
static PROGRESS: OnceLock<Mutex<Option<Progress>>> = OnceLock::new();
static PLAYING: AtomicBool = AtomicBool::new(false);
/// True from the moment an adhan is queued until playback ends or fails.
/// The frontend uses it to show the journal reminder after the adhan instead
/// of covering the beginning of the recitation.
static ATHAN: AtomicBool = AtomicBool::new(false);
/// True while an automatic sunnah reading owns the output.
static SUNNAH: AtomicBool = AtomicBool::new(false);
static PAUSED: OnceLock<Mutex<Option<PausedSunnah>>> = OnceLock::new();
static VOLUME: AtomicU32 = AtomicU32::new(90);

fn paused_sunnah() -> &'static Mutex<Option<PausedSunnah>> {
    PAUSED.get_or_init(|| Mutex::new(None))
}

fn progress_slot() -> &'static Mutex<Option<Progress>> {
    PROGRESS.get_or_init(|| Mutex::new(None))
}

fn store_progress(paths: &[PathBuf], index: usize, offset: Duration) {
    if paths.is_empty() {
        clear_progress();
        return;
    }
    let index = index.min(paths.len() - 1);
    if let Ok(mut slot) = progress_slot().lock() {
        *slot = Some(Progress {
            paths: paths.to_vec(),
            index,
            offset,
        });
    }
}

fn clear_progress() {
    if let Ok(mut slot) = progress_slot().lock() {
        *slot = None;
    }
}

/// Position to save for the restart state.
///
/// While the intro plays, `intro_resume` holds the first surah and its offset;
/// using it keeps the saved position at the start of the recitation even
/// though the intro itself is several seconds in.  Without the intro the
/// current track and its absolute offset are saved.
fn saved_position(
    intro_resume: Option<(usize, Duration)>,
    track_index: usize,
    position_base: Duration,
    position: Duration,
) -> (usize, Duration) {
    intro_resume.unwrap_or((track_index, position_base + position))
}

/// Position of the reading that is playing right now.
pub fn sunnah_progress() -> Option<Progress> {
    progress_slot().lock().ok().and_then(|slot| slot.clone())
}

/// Position of the reading that waits for the prayer to end.
pub fn paused_progress() -> Option<Progress> {
    paused_sunnah().lock().ok().and_then(|slot| {
        slot.as_ref().map(|paused| Progress {
            paths: paused.paths.clone(),
            index: paused.index,
            offset: paused.offset,
        })
    })
}

fn remember_paused(paths: &[PathBuf], index: usize, offset: Duration) {
    if paths.is_empty() {
        return;
    }
    let index = index.min(paths.len() - 1);
    if let Ok(mut slot) = paused_sunnah().lock() {
        *slot = Some(PausedSunnah {
            paths: paths.to_vec(),
            index,
            offset,
        });
    }
}

fn clear_paused() {
    if let Ok(mut slot) = paused_sunnah().lock() {
        *slot = None;
    }
}

/// Audio shipped with Namaz.  The public build includes one adhan, one
/// Bismillah and one short surah; users can add their own recordings through
/// the preferences dialog.
pub const ATHAN_SOUNDS: &[&str] = &["ADHAN"];
pub const QURAN_SOUNDS: &[&str] = &["ALIHLAS"];
pub const IQAMA_SOUNDS: &[&str] = &[];
pub const BISMILLAH_SOUNDS: &[&str] = &["BISMILLAH"];

/// Isti'adha and Bismillah that introduce a group of sunnah surahs.
///
/// It is part of the bundled sunnah set and is played once before the first
/// surah of a reading, not before every surah in the group.  An interrupted
/// reading starts with it again, so the listener always hears it before the
/// continuation as well.
pub const SUNNAH_INTRO: &str = "ISTIADHA-BISMILLAH";

pub const AUDIO_EXTENSIONS: &[&str] = &["wav", "ogg", "mp3", "flac"];

/// Directory that holds the bundled recordings (and `sunnah/` inside it).
pub(crate) fn wave_dir() -> PathBuf {
    WAVE_DIR.get_or_init(resolve_wave_dir).clone()
}

fn resolve_wave_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NAMAZ_WAVE_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let p = PathBuf::from(&home).join(".local/share/namaz/wave");
        if p.is_dir() {
            return p;
        }
    }
    if Path::new("/app/share/namaz/wave").is_dir() {
        return PathBuf::from("/app/share/namaz/wave");
    }

    // Portable/development layouts: look next to the executable first, then
    // relative to the manifest, then the current working directory.
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("../share/namaz/wave"));
            candidates.push(dir.join("share/namaz/wave"));
            candidates.push(dir.join("assets/audio"));
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest.join("../../assets/audio"));
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets/audio"));
        candidates.push(cwd.join("share/namaz/wave"));
    }
    for candidate in candidates {
        if candidate.is_dir() {
            return candidate;
        }
    }
    // Development fallback: the bundled recordings live next to the project.
    manifest.join("../../assets/audio")
}

/// Directory with the surah recordings that ship with Namaz.
///
/// These are part of the package, exactly like the adhan, so they must not be
/// looked up in the user-writable wave directory only: an older user install
/// can shadow it and would silently hide the bundled set.  The candidates
/// mirror `resolve_wave_dir`, but always point at a `sunnah` folder.
pub(crate) fn sunnah_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let mut candidates = Vec::new();
        if let Some(dir) = std::env::var_os("NAMAZ_WAVE_DIR") {
            candidates.push(PathBuf::from(dir).join("sunnah"));
        }
        candidates.push(PathBuf::from("/app/share/namaz/wave/sunnah"));
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("../share/namaz/wave/sunnah"));
                candidates.push(dir.join("share/namaz/wave/sunnah"));
                candidates.push(dir.join("assets/audio/sunnah"));
            }
        }
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        candidates.push(manifest.join("../../assets/audio/sunnah"));
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("assets/audio/sunnah"));
            candidates.push(cwd.join("share/namaz/wave/sunnah"));
        }
        candidates
            .into_iter()
            .find(|candidate| candidate.is_dir())
            .unwrap_or_else(|| wave_dir().join("sunnah"))
    })
    .clone()
}

fn find_audio_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    for extension in AUDIO_EXTENSIONS {
        let candidate = dir.join(format!("{name}.{extension}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn sound_path(name: &str) -> Option<PathBuf> {
    find_audio_file(&wave_dir(), name)
}

/// Recording of the isti'adha and Bismillah that introduces a reading.
///
/// It lives next to the bundled surahs, so it is resolved from the sunnah
/// directory and not from the user-writable wave folder.
fn sunnah_intro_path() -> Option<PathBuf> {
    find_audio_file(&sunnah_dir(), SUNNAH_INTRO)
}

pub fn sound_available(name: &str) -> bool {
    sound_path(name).is_some()
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(extension))
        })
        .unwrap_or(false)
}

/// Opens the output device and a fresh sink for one playback.
///
/// Every playback reopens the device: PipeWire, Bluetooth and USB devices come
/// and go, and a cached `OutputStream` would keep writing to a dead device and
/// stay silent until the application was restarted.  On failure the caller
/// clears the playback flags and the next command retries.
fn open_sink(
    stream: &mut Option<OutputStream>,
    handle: &mut Option<OutputStreamHandle>,
    volume: f32,
) -> Option<Sink> {
    *stream = None;
    // Drop the previous device handle as well; on failure `handle` stays None.
    let _ = handle.take();
    *handle = match OutputStream::try_default() {
        Ok((new_stream, stream_handle)) => {
            *stream = Some(new_stream);
            Some(stream_handle)
        }
        Err(err) => {
            eprintln!("audio: no output device: {err}");
            return None;
        }
    };
    let sink = Sink::try_new(handle.as_ref()?).ok()?;
    sink.set_volume(volume.clamp(0.0, 2.0));
    Some(sink)
}

/// Append every readable file to `sink` and report which entries were
/// queued, so a caller can tell whether the first entry (the intro) actually
/// started.  A file that cannot be opened or decoded is skipped without
/// silencing the rest of the playlist.
fn append_tracks_reporting(sink: &Sink, paths: &[PathBuf]) -> (usize, Vec<bool>) {
    let mut appended = 0;
    let mut queued = Vec::with_capacity(paths.len());
    for path in paths {
        let success = match File::open(path) {
            Ok(file) => match Decoder::new(BufReader::new(file)) {
                Ok(source) => {
                    sink.append(source);
                    appended += 1;
                    true
                }
                Err(err) => {
                    eprintln!("audio decode {}: {err}", path.display());
                    false
                }
            },
            Err(_) => false,
        };
        queued.push(success);
    }
    (appended, queued)
}

/// Append every readable file to `sink` and return how many were queued.
fn append_tracks(sink: &Sink, paths: &[PathBuf]) -> usize {
    append_tracks_reporting(sink, paths).0
}

/// Files appended for a fresh sunnah reading: the isti'adha/Bismillah intro
/// (when present) followed by the surahs.
///
/// A fresh reading is the only moment the intro is added.  Appending another
/// item to a reading that is already playing must not repeat it, and a new
/// item after the first never starts with a second intro.
fn fresh_reading_queue(paths: &[PathBuf], intro: Option<&Path>) -> Vec<PathBuf> {
    let mut queue = Vec::with_capacity(paths.len() + usize::from(intro.is_some()));
    if let Some(intro) = intro {
        queue.push(intro.to_path_buf());
    }
    queue.extend_from_slice(paths);
    queue
}

/// Files appended when a paused reading continues: the intro first, then the
/// remaining tracks starting at the saved index.  The intro therefore opens
/// the continuation as well, while the saved surah position stays untouched.
fn resume_reading_queue(snapshot: &PausedSunnah, intro: Option<&Path>) -> Vec<PathBuf> {
    let mut queue = Vec::with_capacity(
        snapshot.paths.len().saturating_sub(snapshot.index) + usize::from(intro.is_some()),
    );
    if let Some(intro) = intro {
        queue.push(intro.to_path_buf());
    }
    queue.extend(snapshot.paths.iter().skip(snapshot.index).cloned());
    queue
}

/// Build a sink that continues `snapshot` at its saved track and offset.
///
/// `try_seek` is used instead of decoding and discarding the skipped part:
/// resuming a 40-minute surah near its end must not take seconds of CPU.
///
/// `intro` is the isti'adha/Bismillah that introduces the continuation.  It is
/// queued before the resumed track; the returned flag tells the worker whether
/// it actually started, so the saved position stays untouched while it plays.
fn start_resumed_sink(
    stream: &mut Option<OutputStream>,
    handle: &mut Option<OutputStreamHandle>,
    snapshot: &PausedSunnah,
    intro: Option<&Path>,
) -> Option<(Sink, usize, Duration, bool)> {
    let volume = VOLUME.load(Ordering::Relaxed) as f32 / 100.0;
    let sink = open_sink(stream, handle, volume)?;
    let queue = resume_reading_queue(snapshot, intro);
    let intro_count = usize::from(intro.is_some());
    let (_, queued) = append_tracks_reporting(&sink, &queue[..intro_count]);
    let intro_played = intro_count == 1 && queued.first().copied().unwrap_or(false);
    let mut first = true;
    let mut resumed = false;
    let mut new_index = snapshot.index;
    let mut base = Duration::ZERO;
    for (position, path) in queue.iter().enumerate().skip(intro_count) {
        let index = snapshot.index + (position - intro_count);
        let Ok(file) = File::open(path) else {
            continue;
        };
        let Ok(mut source) = Decoder::new(BufReader::new(file)) else {
            continue;
        };
        if first {
            first = false;
            // The interruption may have happened between two tracks; skip a
            // source that is already over instead of resuming it.
            if source
                .total_duration()
                .map(|duration| snapshot.offset >= duration)
                .unwrap_or(false)
            {
                continue;
            }
            if snapshot.offset > Duration::ZERO && source.try_seek(snapshot.offset).is_err() {
                // Exotic format without seek support: play the track from
                // its start rather than inserting silence.
                eprintln!(
                    "audio: cannot seek {} to {:?}",
                    path.display(),
                    snapshot.offset
                );
            }
            // `get_pos` counts from zero after the seek, so the worker keeps
            // this offset separately to store an absolute position.
            base = snapshot.offset;
        }
        sink.append(source);
        if !resumed {
            new_index = index;
            resumed = true;
        }
    }
    if !resumed {
        sink.stop();
        return None;
    }
    Some((sink, new_index, base, intro_played))
}

fn sender() -> &'static Mutex<Sender<Command>> {
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Command>();
        thread::spawn(move || {
            // The output device is opened lazily and retried for every Play
            // command.  A missing device at startup must not disable audio for
            // the rest of the session.
            let mut _stream: Option<OutputStream> = None;
            let mut handle: Option<OutputStreamHandle> = None;
            let mut sink: Option<Sink> = None;
            let mut last_position = Duration::ZERO;
            let mut last_progress = Instant::now();
            // Playlist of the current sink and the index of the track that is
            // playing.  rodio reports the position inside the current source,
            // so a jump back to zero means the next track started.  This is
            // what lets the worker remember exactly where a reading was
            // interrupted by the adhan.
            let mut playlist: Vec<PathBuf> = Vec::new();
            let mut track_index: usize = 0;
            // Absolute offset of the current track when it was resumed with a
            // seek.  `Sink::get_pos` counts from zero after the seek, so the
            // absolute position is `position_base + get_pos()`.
            let mut position_base = Duration::ZERO;
            // While the isti'adha/Bismillah intro plays, this holds the
            // position at which the surahs continue.  The intro therefore
            // never advances the saved reading: an interruption during the
            // intro replays the intro and continues from the same place.
            let mut intro_resume: Option<(usize, Duration)> = None;
            loop {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(Command::Play(paths, volume, kind)) => {
                        // The adhan takes priority, but the reading continues
                        // after the prayer.  Remember the exact position
                        // before the sink is replaced.
                        if kind == Kind::Athan && SUNNAH.load(Ordering::Relaxed) {
                            let (index, offset) = match intro_resume {
                                Some((index, offset)) => (index, offset),
                                None => match sink.as_ref() {
                                    Some(current) => {
                                        let position = current.get_pos();
                                        // The track may have changed since the last
                                        // poll; treat a jump back to zero as the
                                        // next file so a boundary does not replay
                                        // the previous surah.
                                        if position < last_position {
                                            let index = (track_index + 1)
                                                .min(playlist.len().saturating_sub(1));
                                            (index, position)
                                        } else {
                                            (track_index, position_base + position)
                                        }
                                    }
                                    None => (track_index, position_base + last_position),
                                },
                            };
                            remember_paused(&playlist, index, offset);
                        }
                        if kind != Kind::Sunnah {
                            clear_progress();
                        }
                        last_position = Duration::ZERO;
                        last_progress = Instant::now();
                        if let Some(current) = sink.take() {
                            current.stop();
                        }
                        SUNNAH.store(false, Ordering::Relaxed);
                        intro_resume = None;
                        let Some(new_sink) = open_sink(&mut _stream, &mut handle, volume) else {
                            PLAYING.store(false, Ordering::Relaxed);
                            ATHAN.store(false, Ordering::Relaxed);
                            clear_progress();
                            continue;
                        };
                        // The intro introduces a fresh group of surahs and is
                        // never prepended to later appends.
                        let intro = if kind == Kind::Sunnah {
                            sunnah_intro_path()
                        } else {
                            None
                        };
                        let queue = fresh_reading_queue(&paths, intro.as_deref());
                        let intro_count = usize::from(intro.is_some());
                        let (_, queued) = append_tracks_reporting(&new_sink, &queue);
                        let intro_played =
                            intro_count == 1 && queued.first().copied().unwrap_or(false);
                        // Only the surahs count as a started reading: an
                        // intro that plays while every surah failed must not
                        // leave a silent reading behind.
                        let appended = queued.iter().skip(intro_count).filter(|ok| **ok).count();
                        if appended > 0 {
                            sink = Some(new_sink);
                            playlist = paths;
                            track_index = 0;
                            position_base = Duration::ZERO;
                            PLAYING.store(true, Ordering::Relaxed);
                            ATHAN.store(kind == Kind::Athan, Ordering::Relaxed);
                            SUNNAH.store(kind == Kind::Sunnah, Ordering::Relaxed);
                            if kind == Kind::Sunnah {
                                if intro_played {
                                    intro_resume = Some((0, Duration::ZERO));
                                }
                                store_progress(&playlist, 0, Duration::ZERO);
                            }
                        } else {
                            new_sink.stop();
                            PLAYING.store(false, Ordering::Relaxed);
                            ATHAN.store(false, Ordering::Relaxed);
                            clear_progress();
                        }
                    }
                    Ok(Command::Append(paths)) => {
                        if SUNNAH.load(Ordering::Relaxed) {
                            if let Some(current) = sink.as_ref() {
                                let appended = append_tracks(current, &paths);
                                if appended > 0 {
                                    // Keep the saved playlist in step so a
                                    // later interruption resumes the whole
                                    // queue.
                                    playlist.extend(paths);
                                    last_progress = Instant::now();
                                    let (index, offset) = saved_position(
                                        intro_resume,
                                        track_index,
                                        position_base,
                                        last_position,
                                    );
                                    store_progress(&playlist, index, offset);
                                }
                            }
                        } else if let Ok(mut slot) = paused_sunnah().lock() {
                            // The reading is waiting for the prayer to end:
                            // append to the queue that will be resumed.
                            if let Some(paused) = slot.as_mut() {
                                paused.paths.extend(paths);
                            }
                        }
                    }
                    Ok(Command::Resume) => {
                        let Some(snapshot) =
                            paused_sunnah().lock().ok().and_then(|mut slot| slot.take())
                        else {
                            continue;
                        };
                        if let Some(current) = sink.take() {
                            current.stop();
                        }
                        last_position = Duration::ZERO;
                        last_progress = Instant::now();
                        SUNNAH.store(false, Ordering::Relaxed);
                        PLAYING.store(false, Ordering::Relaxed);
                        ATHAN.store(false, Ordering::Relaxed);
                        clear_progress();
                        intro_resume = None;
                        let intro = sunnah_intro_path();
                        if let Some((new_sink, index, base, intro_played)) = start_resumed_sink(
                            &mut _stream,
                            &mut handle,
                            &snapshot,
                            intro.as_deref(),
                        ) {
                            sink = Some(new_sink);
                            playlist = snapshot.paths;
                            track_index = index;
                            position_base = base;
                            intro_resume = intro_played.then_some((index, base));
                            PLAYING.store(true, Ordering::Relaxed);
                            SUNNAH.store(true, Ordering::Relaxed);
                            store_progress(&playlist, track_index, position_base);
                        }
                    }
                    Ok(Command::ResumeAt(paths, index, offset)) => {
                        if paths.is_empty() {
                            continue;
                        }
                        let index = index.min(paths.len() - 1);
                        let snapshot = PausedSunnah {
                            paths,
                            index,
                            offset,
                        };
                        if let Some(current) = sink.take() {
                            current.stop();
                        }
                        last_position = Duration::ZERO;
                        last_progress = Instant::now();
                        SUNNAH.store(false, Ordering::Relaxed);
                        PLAYING.store(false, Ordering::Relaxed);
                        ATHAN.store(false, Ordering::Relaxed);
                        clear_progress();
                        intro_resume = None;
                        let intro = sunnah_intro_path();
                        if let Some((new_sink, index, base, intro_played)) = start_resumed_sink(
                            &mut _stream,
                            &mut handle,
                            &snapshot,
                            intro.as_deref(),
                        ) {
                            sink = Some(new_sink);
                            playlist = snapshot.paths;
                            track_index = index;
                            position_base = base;
                            intro_resume = intro_played.then_some((index, base));
                            PLAYING.store(true, Ordering::Relaxed);
                            SUNNAH.store(true, Ordering::Relaxed);
                            store_progress(&playlist, track_index, position_base);
                        }
                    }
                    Ok(Command::Ping(volume)) => {
                        last_position = Duration::ZERO;
                        last_progress = Instant::now();
                        if let Some(current) = sink.take() {
                            current.stop();
                        }
                        SUNNAH.store(false, Ordering::Relaxed);
                        clear_progress();
                        intro_resume = None;
                        let Some(new_sink) = open_sink(&mut _stream, &mut handle, volume) else {
                            PLAYING.store(false, Ordering::Relaxed);
                            continue;
                        };
                        // Two short tones: audible from across the room without
                        // being an alarm.  A ping is never an adhan, so the
                        // flag stays clear.
                        new_sink.append(
                            SineWave::new(880.0)
                                .take_duration(Duration::from_millis(140))
                                .amplify(0.3),
                        );
                        new_sink.append(
                            Zero::<f32>::new(1, 48_000).take_duration(Duration::from_millis(90)),
                        );
                        new_sink.append(
                            SineWave::new(1174.7)
                                .take_duration(Duration::from_millis(180))
                                .amplify(0.3),
                        );
                        sink = Some(new_sink);
                        PLAYING.store(true, Ordering::Relaxed);
                        ATHAN.store(false, Ordering::Relaxed);
                        SUNNAH.store(false, Ordering::Relaxed);
                    }
                    Ok(Command::Stop) => {
                        if let Some(current) = sink.take() {
                            current.stop();
                        }
                        PLAYING.store(false, Ordering::Relaxed);
                        ATHAN.store(false, Ordering::Relaxed);
                        SUNNAH.store(false, Ordering::Relaxed);
                        clear_progress();
                        clear_paused();
                        playlist.clear();
                        track_index = 0;
                        position_base = Duration::ZERO;
                        intro_resume = None;
                        // cpal keeps an idle ALSA stream polling its file
                        // descriptor.  Release the device together with the
                        // sink so a device that disappears while nothing is
                        // playing cannot spin in its error callback.
                        handle = None;
                        _stream = None;
                    }
                    Ok(Command::SetVolume(volume)) => {
                        if let Some(current) = sink.as_ref() {
                            current.set_volume(volume.clamp(0.0, 2.0));
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        let mut finished = false;
                        let mut stalled = false;
                        match sink.as_ref() {
                            None => finished = true,
                            Some(current) if current.empty() => finished = true,
                            Some(current) => {
                                let position = current.get_pos();
                                if position < last_position {
                                    if let Some((index, offset)) = intro_resume.take() {
                                        // The intro ended: the surahs continue
                                        // at the position saved for them.
                                        track_index = index.min(playlist.len().saturating_sub(1));
                                        position_base = offset;
                                    } else if track_index + 1 < playlist.len() {
                                        // The source restarted: rodio is now
                                        // playing the next file in the queue.
                                        track_index += 1;
                                        position_base = Duration::ZERO;
                                    }
                                }
                                if SUNNAH.load(Ordering::Relaxed) {
                                    let (index, offset) = saved_position(
                                        intro_resume,
                                        track_index,
                                        position_base,
                                        position,
                                    );
                                    store_progress(&playlist, index, offset);
                                }
                                if position != last_position {
                                    last_position = position;
                                    last_progress = Instant::now();
                                } else if !current.is_paused()
                                    && last_progress.elapsed() >= STALL_TIMEOUT
                                {
                                    stalled = true;
                                }
                            }
                        }
                        if stalled {
                            // rodio's error callback only emits a tracing
                            // event, which Namaz does not subscribe to.  Report
                            // the recovery once instead of on every poll
                            // iteration.
                            eprintln!(
                                "audio: output stream stalled, closing it until the next playback"
                            );
                            sink = None;
                            handle = None;
                            _stream = None;
                            PLAYING.store(false, Ordering::Relaxed);
                            ATHAN.store(false, Ordering::Relaxed);
                            SUNNAH.store(false, Ordering::Relaxed);
                            clear_progress();
                            playlist.clear();
                            track_index = 0;
                            position_base = Duration::ZERO;
                            intro_resume = None;
                        } else if finished {
                            PLAYING.store(false, Ordering::Relaxed);
                            ATHAN.store(false, Ordering::Relaxed);
                            SUNNAH.store(false, Ordering::Relaxed);
                            clear_progress();
                            playlist.clear();
                            track_index = 0;
                            position_base = Duration::ZERO;
                            intro_resume = None;
                            sink = None;
                            // Close the device when playback ends.  cpal's
                            // ALSA worker keeps polling even with an empty
                            // sink, and a sink-only watchdog cannot see a
                            // device that is lost while idle: the worker then
                            // spins on POLLERR forever and burns CPU without
                            // printing anything.  Play reopens the device.
                            handle = None;
                            _stream = None;
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Mutex::new(tx)
    })
}

fn volume_factor(volume: f32) -> f32 {
    let master = VOLUME.load(Ordering::Relaxed) as f32 / 100.0;
    if volume > 0.0 {
        (master * volume).clamp(0.0, 2.0)
    } else {
        master.clamp(0.0, 2.0)
    }
}

fn play_paths(paths: Vec<PathBuf>, volume: f32, kind: Kind) -> bool {
    if paths.is_empty() {
        return false;
    }
    if !REAL_AUDIO {
        // Test build: accept the queue without opening a device.
        let _ = (paths, volume, kind);
        return true;
    }
    let is_athan = kind == Kind::Athan;
    match sender().lock() {
        Ok(tx) => {
            let sent = tx
                .send(Command::Play(paths, volume_factor(volume), kind))
                .is_ok();
            // Mark the request immediately: the worker may not have opened
            // the device yet when the frontend asks whether the adhan is
            // still running.
            if sent {
                ATHAN.store(is_athan, Ordering::Relaxed);
                SUNNAH.store(kind == Kind::Sunnah, Ordering::Relaxed);
                if kind == Kind::Sunnah {
                    // A fresh reading supersedes anything that was waiting to
                    // resume.
                    clear_paused();
                }
            }
            sent
        }
        Err(_) => false,
    }
}

/// Play a WAV.  Returns false if the file is absent.
pub fn play_path(path: &Path, volume: f32) -> bool {
    if !path.is_file() {
        return false;
    }
    play_paths(vec![path.to_path_buf()], volume, Kind::Other)
}

pub fn play(name: &str, volume: f32) -> bool {
    let Some(path) = sound_path(name) else {
        return false;
    };
    play_path(&path, volume)
}

/// Play an adhan playlist and keep `is_athan_active()` true until it ends.
pub fn play_athan_paths_sequence(paths: &[PathBuf], volume: f32) -> bool {
    play_paths(paths.to_vec(), volume, Kind::Athan)
}

/// Start an automatic sunnah reading.  The master volume applies because the
/// reading is background audio, not an alarm.
pub fn play_sunnah_paths(paths: &[PathBuf]) -> bool {
    play_paths(paths.to_vec(), 0.0, Kind::Sunnah)
}

/// Queue more tracks behind the reading that is playing or waiting for the
/// prayer to end.  Returns false when there is nothing to append to; the
/// caller then starts a fresh playlist.
pub fn append_sunnah_paths(paths: &[PathBuf]) -> bool {
    if paths.is_empty() {
        return false;
    }
    if let Ok(mut slot) = paused_sunnah().lock() {
        if let Some(paused) = slot.as_mut() {
            paused.paths.extend(paths.iter().cloned());
            return true;
        }
    }
    if !SUNNAH.load(Ordering::Relaxed) {
        return false;
    }
    match sender().lock() {
        Ok(tx) => tx.send(Command::Append(paths.to_vec())).is_ok(),
        Err(_) => false,
    }
}

/// Continue a reading that an adhan interrupted.
pub fn resume_sunnah() -> bool {
    if !has_paused_sunnah() {
        return false;
    }
    match sender().lock() {
        Ok(tx) => tx.send(Command::Resume).is_ok(),
        Err(_) => false,
    }
}

/// Continue a reading loaded from the restart state file.
pub fn resume_saved_sunnah(paths: &[PathBuf], index: usize, offset: Duration) -> bool {
    if paths.is_empty() {
        return false;
    }
    if !REAL_AUDIO {
        return true;
    }
    match sender().lock() {
        Ok(tx) => tx
            .send(Command::ResumeAt(paths.to_vec(), index, offset))
            .is_ok(),
        Err(_) => false,
    }
}

/// Forget the interrupted reading (feature disabled, user pressed stop, the
/// resume window expired).
pub fn discard_sunnah_resume() {
    clear_paused();
}

pub fn has_paused_sunnah() -> bool {
    paused_sunnah()
        .lock()
        .map(|slot| slot.is_some())
        .unwrap_or(false)
}

/// Short attention beep for a repeated journal reminder.
///
/// Silent while something else is playing: a recitation or an adhan must never
/// be cut off by a reminder ping.  The beep is quieter than the master volume
/// because it repeats every few minutes.
pub fn ping() -> bool {
    if PLAYING.load(Ordering::Relaxed) {
        return false;
    }
    if !REAL_AUDIO {
        return true;
    }
    let volume = (VOLUME.load(Ordering::Relaxed) as f32 / 100.0 * 0.6).clamp(0.0, 2.0);
    match sender().lock() {
        Ok(tx) => tx.send(Command::Ping(volume)).is_ok(),
        Err(_) => false,
    }
}

pub fn play_quran_random(volume: f32, seed: u64) -> bool {
    if QURAN_SOUNDS.is_empty() {
        return false;
    }
    let index = seed as usize % QURAN_SOUNDS.len();
    play(QURAN_SOUNDS[index], volume)
}

pub fn play_iqama(volume: f32, seed: u64) -> bool {
    if IQAMA_SOUNDS.is_empty() {
        return false;
    }
    let index = seed as usize % IQAMA_SOUNDS.len();
    play(IQAMA_SOUNDS[index], volume)
}

pub fn play_bismillah_random(volume: f32, seed: u64) -> bool {
    if BISMILLAH_SOUNDS.is_empty() {
        return false;
    }
    let index = seed as usize % BISMILLAH_SOUNDS.len();
    play(BISMILLAH_SOUNDS[index], volume)
}

pub fn stop() {
    if let Ok(tx) = sender().lock() {
        let _ = tx.send(Command::Stop);
    }
}

pub fn set_volume(percent: i32) {
    let percent = percent.clamp(0, 200) as u32;
    VOLUME.store(percent, Ordering::Relaxed);
    if let Ok(tx) = sender().lock() {
        let _ = tx.send(Command::SetVolume(percent as f32 / 100.0));
    }
}

pub fn volume() -> i32 {
    VOLUME.load(Ordering::Relaxed) as i32
}

pub fn is_playing() -> bool {
    PLAYING.load(Ordering::Relaxed)
}

/// True while the adhan queued by the core is playing (or about to start).
pub fn is_athan_active() -> bool {
    ATHAN.load(Ordering::Relaxed)
}

/// True while an automatic sunnah reading is playing.
pub fn is_sunnah_active() -> bool {
    SUNNAH.load(Ordering::Relaxed)
}

pub fn available_sounds() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(dir) = std::fs::read_dir(wave_dir()) {
        for entry in dir.flatten() {
            let path = entry.path();
            if is_audio_file(&path) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if !out.iter().any(|name| name == stem) {
                        out.push(stem.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out
}

pub fn pick_from_folder(folder: &str) -> Option<PathBuf> {
    if folder.trim().is_empty() {
        return None;
    }
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_audio_file(p))
        .collect();
    if files.is_empty() {
        return None;
    }
    files.sort();
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(0);
    Some(files[seed % files.len()].clone())
}

pub fn available_athan_sounds() -> Vec<String> {
    ATHAN_SOUNDS
        .iter()
        .filter(|name| sound_path(name).is_some())
        .map(|name| (*name).to_string())
        .collect()
}

pub fn pick_random_athan(seed: u64) -> Option<PathBuf> {
    let names = available_athan_sounds();
    if names.is_empty() {
        return None;
    }
    sound_path(&names[seed as usize % names.len()])
}

pub fn athan_for(_prayer_index: usize) -> &'static str {
    "ADHAN"
}

pub fn play_bismillah() {
    let _ = play("BISMILLAH", 0.7);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intro() -> PathBuf {
        PathBuf::from("/sunnah/ISTIADHA-BISMILLAH.mp3")
    }

    fn surahs() -> Vec<PathBuf> {
        vec![
            PathBuf::from("/sunnah/SURAH_112.mp3"),
            PathBuf::from("/sunnah/SURAH_113.mp3"),
            PathBuf::from("/sunnah/SURAH_114.mp3"),
        ]
    }

    #[test]
    fn bundled_sunnah_intro_is_present_and_decodable() {
        let path = sunnah_intro_path().expect("bundled ISTIADHA-BISMILLAH.mp3");
        assert!(path.is_file());
        assert!(path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .starts_with(SUNNAH_INTRO));

        // The recording must still be a real audio file, not an empty or
        // truncated placeholder that would make the intro disappear silently.
        let file = File::open(&path).expect("open the intro");
        let source = Decoder::new(BufReader::new(file)).expect("decode the intro");
        assert!(source.sample_rate() > 0, "the intro has no sample rate");
        let duration = source.total_duration().expect("the intro has a duration");
        assert!(
            duration > Duration::from_secs(5),
            "the intro is suspiciously short: {duration:?}"
        );
    }

    #[test]
    fn fresh_reading_starts_with_the_intro_exactly_once() {
        let paths = surahs();
        let queue = fresh_reading_queue(&paths, Some(&intro()));
        assert_eq!(queue.len(), paths.len() + 1);
        assert_eq!(queue[0], intro(), "the intro must open the reading");
        assert_eq!(&queue[1..], paths.as_slice());
        assert_eq!(
            queue.iter().filter(|path| **path == intro()).count(),
            1,
            "the intro must not be repeated before every surah"
        );
        // The input playlist is not mutated: appends and the saved progress
        // still refer to the surahs only.
        assert_eq!(paths, surahs());
    }

    #[test]
    fn fresh_reading_without_an_intro_keeps_every_surah() {
        let paths = surahs();
        let queue = fresh_reading_queue(&paths, None);
        assert_eq!(queue, paths);
    }

    #[test]
    fn resuming_a_reading_reopens_with_the_intro() {
        let paths = surahs();
        let snapshot = PausedSunnah {
            paths: paths.clone(),
            index: 1,
            offset: Duration::from_secs(42),
        };
        let queue = resume_reading_queue(&snapshot, Some(&intro()));
        assert_eq!(queue[0], intro(), "the continuation must hear the intro");
        assert_eq!(
            &queue[1..],
            &paths[1..],
            "the saved track and its offset must be kept"
        );
        assert_eq!(
            queue.iter().filter(|path| **path == intro()).count(),
            1,
            "the continuation gets one intro, not one per track"
        );
    }

    #[test]
    fn resuming_without_an_intro_keeps_the_saved_position() {
        let paths = surahs();
        let snapshot = PausedSunnah {
            paths: paths.clone(),
            index: 2,
            offset: Duration::from_secs(7),
        };
        let queue = resume_reading_queue(&snapshot, None);
        assert_eq!(queue, vec![paths[2].clone()]);
    }

    #[test]
    fn progress_during_the_intro_stays_at_the_first_surah() {
        // Nine seconds into the intro: the saved surah position must not
        // advance, otherwise an adhan during the intro would skip the opening
        // of the first surah when the reading resumes.
        assert_eq!(
            saved_position(
                Some((0, Duration::ZERO)),
                0,
                Duration::ZERO,
                Duration::from_secs(9)
            ),
            (0, Duration::ZERO)
        );
        // Once the intro is over, the current track and its absolute offset
        // are saved as before.
        assert_eq!(
            saved_position(None, 2, Duration::from_secs(10), Duration::from_secs(3)),
            (2, Duration::from_secs(13))
        );
    }

    #[test]
    fn bundled_sunnah_recordings_decode() {
        for (surah, path) in crate::sunnah::bundled_surah_files() {
            let file = File::open(&path)
                .unwrap_or_else(|err| panic!("surah {surah} cannot be opened: {err}"));
            let source = Decoder::new(BufReader::new(file))
                .unwrap_or_else(|err| panic!("surah {surah} does not decode: {err}"));
            assert!(source.sample_rate() > 0, "surah {surah} has no sample rate");
        }
    }
}
