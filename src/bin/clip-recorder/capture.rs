//! The capture ffmpeg: started, watched, restarted, stopped. It writes 1 s MPEG-TS segments in a
//! %TEMP%\cliprec_* folder that save.rs picks clips from.

use crate::logging::log;
use crate::monitors::Screen;
use crate::orphans::{PID_FILE, SEGMENT_DIR_PREFIX};
use clip_recorder::clock::{self, ClockLine, Estimator, capture_pts};
use clip_recorder::config::Config;
use clip_recorder::ffmpeg_cmd::{self, Codec, Encoder, Grabber, Source};
use clip_recorder::restart;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// -debug_ts writes ~1.5 KB a frame, and ffmpeg stalls, capture included, whenever its stderr
/// pipe is full: the default 4 KB gave the reader ~11 ms at 240 fps. 1 MB is ~2.8 s.
const STDERR_PIPE_BYTES: u32 = 1 << 20;

/// ffmpeg.exe beside our exe, where the MSI puts it. CLIPREC_FFMPEG overrides it (tests, dev).
pub fn ffmpeg_path() -> PathBuf {
    if let Some(p) = std::env::var_os("CLIPREC_FFMPEG").filter(|p| !p.is_empty()) {
        return p.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("ffmpeg.exe")))
        .unwrap_or_else(|| "ffmpeg.exe".into())
}

/// Whether ffmpeg really encodes one frame from `input` with the capture's own NVENC settings.
/// Listing an encoder or ddagrab only says they were compiled in: without an NVIDIA GPU both are
/// listed and fail, and the capture died and restarted every two seconds (seen in Windows Sandbox).
fn works(ffmpeg: &Path, input: &[String], codec: Codec) -> Result<(), String> {
    let child = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error"])
        .args(input)
        .args(["-frames:v", "1"])
        .args(ffmpeg_cmd::probe_args(codec))
        .args(["-f", "null", "-"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = child.map_err(|e| format!("did not start: {e}"))?;
    // Read aside: a full pipe would stall the probe until its timeout.
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        // Bytes, not a String: a localized OS error in the ANSI code page (Accès refusé) is no
        // UTF-8, and read_to_string kept nothing at all of it.
        let mut bytes = Vec::new();
        if let Some(s) = stderr.as_mut() {
            let _ = std::io::Read::read_to_end(s, &mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let status = crate::winutil::wait_or_kill(&mut child, Duration::from_secs(10), Duration::from_millis(20));
    let said = reader.join().unwrap_or_default();
    match status {
        Some(s) if s.success() => Ok(()),
        Some(s) => Err(said
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map_or_else(|| s.to_string(), str::to_owned)),
        None => Err("timed out".into()),
    }
}

/// DXGI straight into the best NVENC codec that takes its frames (HEVC, else H.264 on a GTX 9 or
/// 10), else GDI into the best one that takes BGRA (gdigrab's frames). ddagrab hands over GPU
/// frames, which x264 cannot read, so without NVENC the capture goes through GDI (an AMD or Intel
/// GPU today).
pub fn pipeline(ffmpeg: &Path) -> (Encoder, Grabber) {
    let best = |input: &[String], from: &str| {
        [Codec::Hevc, Codec::H264].into_iter().find(|&c| {
            works(ffmpeg, input, c)
                .inspect_err(|why| log(&format!("probe: {c:?} from {from} failed: {why}")))
                .is_ok()
        })
    };
    // The capture's own ddagrab input: on the NVIDIA adapter, named explicitly.
    let dda = best(&ffmpeg_cmd::ddagrab_input(30, 0), "ddagrab");
    let bgra = ["-f", "lavfi", "-i", "color=c=black:s=256x256:d=1,format=bgra"].map(String::from);
    ffmpeg_cmd::choose(dda, dda.or_else(|| best(&bgra, "BGRA")))
}

/// One running ffmpeg with its own capture clock: a reader left over from a replaced process
/// can only ever write to its own.
struct Running {
    child: Child,
    clock: Arc<Mutex<Option<f64>>>,
    /// The last lines ffmpeg printed that were not -debug_ts traffic: why it died.
    last_words: Arc<Mutex<VecDeque<String>>>,
}

const LAST_WORDS: usize = 6;

pub struct Capture {
    ffmpeg: PathBuf,
    segment_dir: PathBuf,
    encoder: Encoder,
    grabber: Grabber,
    running: Option<Running>,
    /// Started and not stopped: a capture that failed to spawn still counts as one to restart.
    wanted: bool,
    /// The last stop was a death: the next start carries the streak on.
    died: bool,
    streak: u32,
    started_at: f64,
}

impl Capture {
    /// Joins the kill-on-close job first: before any ffmpeg exists, the probes included.
    pub fn new(ffmpeg: PathBuf) -> std::io::Result<Capture> {
        Capture::new_in(&clip_recorder::paths::segments_root(), ffmpeg)
    }

    fn new_in(root: &Path, ffmpeg: PathBuf) -> std::io::Result<Capture> {
        crate::job::ensure_kill_on_close();
        let segment_dir = root.join(format!(
            "{SEGMENT_DIR_PREFIX}{}_{}",
            std::process::id(),
            crate::winutil::random_hex()
        ));
        std::fs::create_dir_all(&segment_dir)?;
        let (encoder, grabber) = pipeline(&ffmpeg);
        log(&format!(
            "capture: encoder={encoder:?} grabber={grabber:?} dir={}",
            segment_dir.display()
        ));
        Ok(Capture {
            ffmpeg,
            segment_dir,
            encoder,
            grabber,
            running: None,
            wanted: false,
            died: false,
            streak: 0,
            started_at: 0.0,
        })
    }

    /// The ffmpeg to probe with again when launch settled for less than DXGI + NVENC: at sign-in
    /// the driver or DXGI may not be ready yet, and one failed probe must not leave the whole
    /// session on GDI. The probe itself (`pipeline`, up to 40 s) runs off the UI thread.
    pub fn reprobe_with(&self) -> Option<PathBuf> {
        (self.grabber != Grabber::Ddagrab).then(|| self.ffmpeg.clone())
    }

    /// Takes a later probe's pipeline when it is better. True when it changed (the caller
    /// restarts the video).
    pub fn adopt(&mut self, found: (Encoder, Grabber)) -> bool {
        let better = ffmpeg_cmd::better((self.encoder, self.grabber), found);
        if better {
            log(&format!(
                "capture: pipeline now encoder={:?} grabber={:?}",
                found.0, found.1
            ));
            (self.encoder, self.grabber) = found;
        }
        better
    }

    pub fn segment_dir(&self) -> &Path {
        &self.segment_dir
    }

    pub fn encoder(&self) -> Encoder {
        self.encoder
    }

    pub fn grabber(&self) -> Grabber {
        self.grabber
    }

    /// Wall-clock time the current ffmpeg started: tells "pressed too soon" from "broken".
    pub fn started_at(&self) -> f64 {
        self.started_at
    }

    /// The capture clock's zero, once the current ffmpeg has printed enough frames.
    pub fn clock_zero(&self) -> Option<f64> {
        self.running
            .as_ref()
            .and_then(|r| *r.clock.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn is_running(&mut self) -> bool {
        self.running
            .as_mut()
            .is_some_and(|r| matches!(r.child.try_wait(), Ok(None)))
    }

    /// Quick deaths in a row (`restart`): how long the next restart waits.
    pub fn streak(&self) -> u32 {
        self.streak
    }

    /// Dying at every start: a press says so rather than "not enough footage yet".
    pub fn is_down(&mut self) -> bool {
        let running_for = self.is_running().then(|| clock::now() - self.started_at);
        restart::down(self.streak, running_for)
    }

    /// True once when ffmpeg had been started and has since died: the health check schedules
    /// one restart, which may wait longer than its next tick.
    pub fn has_died(&mut self) -> bool {
        let died = self.wanted && !self.is_running();
        if !died {
            return false;
        }
        self.wanted = false;
        self.died = true;
        self.streak = restart::after_death(self.streak, clock::now() - self.started_at);
        if restart::logs(self.streak)
            && let Some(r) = &self.running
        {
            let words = r.last_words.lock().unwrap_or_else(|e| e.into_inner());
            log(&format!(
                "capture ffmpeg exited ({:?}, death {} in a row): {}",
                r.child.id(),
                self.streak,
                words.iter().cloned().collect::<Vec<_>>().join(" | ")
            ));
        }
        true
    }

    /// How each screen would be captured now: what the capture starts with and Settings shows.
    pub fn sources(&self, screens: &[Screen]) -> Vec<Source> {
        // Only a DXGI pipeline asks DXGI: where it cannot be asked (RDP, a basic display adapter)
        // GDI needs no answer, and a failure would be logged on every health restart.
        let outputs = match self.grabber {
            Grabber::Ddagrab => crate::monitors::dxgi_outputs(),
            Grabber::Gdigrab => Vec::new(),
        };
        screens
            .iter()
            .map(|s| ffmpeg_cmd::source(self.grabber, &outputs, s.rect))
            .collect()
    }

    pub fn start(&mut self, config: &Config, screens: &[Screen]) {
        if self.is_running() {
            return;
        }
        self.wanted = true;
        // Only a restart after a death carries the streak on: a chosen one starts it over.
        if !std::mem::take(&mut self.died) {
            self.streak = 0;
        }
        self.started_at = clock::now();
        let _ = std::fs::create_dir_all(&self.segment_dir);
        // A restart starts from an empty set: mixing a dead capture's segments (its last one
        // cut mid-write) with the new one put the restart gap inside a clip.
        self.wipe_segments();
        let index = clip_recorder::settings::screen_index(&config.monitor, screens.iter().map(|s| s.name.as_str()));
        let source = self.sources(screens)[index];
        let args = ffmpeg_cmd::capture_args(&ffmpeg_cmd::Capture {
            fps: config.fps,
            buffer_seconds: config.buffer_seconds,
            source,
            encoder: self.encoder,
            segment_dir: &self.segment_dir,
        });
        match self.spawn(&args, source.grabber().clock_line()) {
            Ok(running) => {
                let pid = running.child.id();
                // A later launch kills this pid if we die before stop() runs and the job missed it.
                let _ = std::fs::write(self.segment_dir.join(PID_FILE), pid.to_string());
                // A start with no death before it (streak 0) is always logged, like a first one.
                if restart::logs(self.streak.max(1)) {
                    log(&format!(
                        "capture started: pid={pid} in_job={} fps={} buffer={} monitor={index} source={source:?}",
                        crate::job::contains(crate::job::handle(), &running.child),
                        ffmpeg_cmd::effective_fps(config.fps, source.grabber()),
                        config.buffer_seconds
                    ));
                }
                self.running = Some(running);
            }
            Err(e) => {
                log(&format!("capture failed to start: {e}"));
                self.running = None;
            }
        }
    }

    fn spawn(&self, args: &[String], clock_line: ClockLine) -> std::io::Result<Running> {
        let (read, write) = stderr_pipe()?;
        let child = Command::new(&self.ffmpeg)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::from(write))
            .spawn()?;
        // The Command, and our copy of the write end with it, is gone here: otherwise the
        // reader would never see EOF.
        let clock = Arc::new(Mutex::new(None));
        let last_words = Arc::new(Mutex::new(VecDeque::new()));
        let (published, said) = (Arc::clone(&clock), Arc::clone(&last_words));
        std::thread::spawn(move || read_clock(read, clock_line, published, said));
        Ok(Running {
            child,
            clock,
            last_words,
        })
    }

    /// Stops ffmpeg cleanly ("q" lets it close the segment), then harder.
    pub fn stop(&mut self) {
        self.wanted = false;
        self.died = false;
        let Some(mut running) = self.running.take() else { return };
        if let Some(stdin) = running.child.stdin.as_mut() {
            let _ = stdin.write_all(b"q");
            let _ = stdin.flush();
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if !matches!(running.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = running.child.kill();
        let _ = running.child.wait();
    }

    /// Monitor, fps or buffer changed: the video process only. Restarting audio needlessly
    /// re-exposed the flaky loopback reopen that caused a desync.
    pub fn restart_video(&mut self, config: &Config, screens: &[Screen]) {
        self.stop();
        self.start(config, screens);
    }

    /// Only the live capture's files. Never a running save's snapshots, lists, WAVs or video,
    /// and never the PID file.
    fn wipe_segments(&self) {
        let Ok(entries) = std::fs::read_dir(&self.segment_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if ffmpeg_cmd::is_capture_file(&name) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    pub fn cleanup(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.segment_dir);
    }
}

fn stderr_pipe() -> std::io::Result<(std::fs::File, OwnedHandle)> {
    use windows_sys::Win32::System::Pipes::CreatePipe;
    let (mut read, mut write) = (std::ptr::null_mut(), std::ptr::null_mut());
    if unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), STDERR_PIPE_BYTES) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    unsafe {
        Ok((
            std::fs::File::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        ))
    }
}

/// Drains ffmpeg's stderr to EOF (a full pipe would stall the capture) and publishes the capture
/// clock as each window closes.
fn read_clock(
    stderr: std::fs::File,
    clock_line: ClockLine,
    published: Arc<Mutex<Option<f64>>>,
    last_words: Arc<Mutex<VecDeque<String>>>,
) {
    let mut estimator = Estimator::default();
    for line in BufReader::new(stderr).split(b'\n') {
        let Ok(line) = line else { break };
        if let Some(pts) = capture_pts(&line, clock_line) {
            if let Some(zero) = estimator.observe(clock::now(), pts) {
                *published.lock().unwrap_or_else(|e| e.into_inner()) = Some(zero);
            }
            continue;
        }
        let text = String::from_utf8_lossy(&line).trim().to_string();
        // -debug_ts prints every packet with an arrow; progress lines start with frame=.
        if text.is_empty() || text.contains(" -> ") || text.contains(" <- ") || text.starts_with("frame=") {
            continue;
        }
        let mut words = last_words.lock().unwrap_or_else(|e| e.into_inner());
        if words.len() == LAST_WORDS {
            // ddagrab's last line names its HRESULT, why the capture died: it stays.
            let kept = words.iter().rposition(|w| w.contains("ddagrab"));
            let oldest = (0..words.len()).find(|&i| Some(i) != kept).unwrap_or(0);
            words.remove(oldest);
        }
        words.push_back(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clip_recorder::ffmpeg_cmd::{Monitor, SEGMENT_LIST_FILE};

    #[test]
    fn stderr_gets_a_pipe_large_enough_for_debug_ts() {
        const {
            assert!(
                STDERR_PIPE_BYTES >= 1 << 20,
                "a small pipe stalls the capture at 240 fps"
            )
        };
    }

    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("crtest-capture-{}", crate::winutil::random_hex()))
    }

    fn screens() -> Vec<Screen> {
        vec![Screen {
            name: String::new(),
            rect: Monitor {
                x: 0,
                y: 0,
                w: 640,
                h: 480,
            },
            primary: true,
        }]
    }

    /// ping.exe stands in for ffmpeg: it starts, refuses ffmpeg's arguments and exits.
    fn fake_ffmpeg() -> PathBuf {
        PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\ping.exe")
    }

    #[test]
    fn without_a_working_encoder_the_capture_falls_back_to_x264_through_gdi() {
        let root = root();
        let capture = Capture::new_in(&root, fake_ffmpeg()).unwrap();
        assert_eq!(
            (capture.encoder(), capture.grabber()),
            (Encoder::X264, Grabber::Gdigrab)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The capture records its ffmpeg's pid (a later launch kills it if the job missed it), a
    /// restart wipes the dead capture's segments and list but not a save's files, and a capture
    /// that died is reported for restart.
    #[test]
    fn a_start_records_the_pid_wipes_the_old_segments_and_a_death_is_noticed() {
        let root = root();
        let mut capture = Capture::new_in(&root, fake_ffmpeg()).unwrap();
        let dir = capture.segment_dir().to_path_buf();
        for name in ["seg_000.ts", SEGMENT_LIST_FILE, "snap_ab_000.ts", "loopback_ab.wav"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        capture.start(&Config::default(), &screens());
        let pid: u32 = std::fs::read_to_string(dir.join(PID_FILE))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(Some(pid), capture.running.as_ref().map(|r| r.child.id()));
        assert!(!dir.join("seg_000.ts").exists() && !dir.join(SEGMENT_LIST_FILE).exists());
        assert!(
            dir.join("snap_ab_000.ts").exists() && dir.join("loopback_ab.wav").exists(),
            "a save's files were wiped"
        );
        let died = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            capture.has_died()
        });
        assert!(died, "a dead capture was not noticed");
        capture.cleanup();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A capture that runs again past "too soon" is no longer down, whatever its streak, and one
    /// that had lived long dies as a first death: the times come from the capture's own start.
    #[test]
    fn a_capture_is_down_only_while_it_keeps_dying() {
        let root = root();
        let mut capture = Capture::new_in(&root, fake_ffmpeg()).unwrap();
        assert!(!capture.is_down(), "never started");
        let alive = Command::new(fake_ffmpeg())
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        capture.running = Some(Running {
            child: alive,
            clock: Arc::new(Mutex::new(None)),
            last_words: Arc::new(Mutex::new(VecDeque::new())),
        });
        capture.streak = 5;
        capture.started_at = clock::now() - 1.0;
        assert!(capture.is_down(), "restarted a second ago, after five quick deaths");
        capture.started_at = clock::now() - 10.0;
        assert!(!capture.is_down(), "running for 10 s: it saves what it has");
        capture.stop();
        // A failed start that had lived a minute: its death starts a new streak.
        capture.wanted = true;
        capture.streak = 5;
        capture.started_at = clock::now() - 60.0;
        assert!(capture.has_died());
        assert_eq!(capture.streak(), 1, "a capture that had lived counted as a quick death");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A death is reported once (the restart waits longer than a health tick), counted in the
    /// streak, and the capture counts as down from the third; a restart that was not a death
    /// (Settings, a screen move) ends the streak.
    #[test]
    fn a_death_is_reported_once_and_counted_and_a_chosen_restart_ends_the_streak() {
        let root = root();
        let mut capture = Capture::new_in(&root, fake_ffmpeg()).unwrap();
        let die = |capture: &mut Capture| {
            capture.start(&Config::default(), &screens());
            let died = (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                capture.has_died()
            });
            assert!(died, "a dead capture was not noticed");
            assert!(!capture.has_died(), "the same death was reported twice");
        };
        for streak in 1..=3 {
            die(&mut capture);
            assert_eq!(capture.streak(), streak);
        }
        assert!(capture.is_down(), "three quick deaths and nothing running");
        capture.stop();
        capture.start(&Config::default(), &screens());
        assert_eq!(capture.streak(), 0, "a chosen restart is not a death");
        capture.cleanup();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A capture whose ffmpeg could not even be started is still one to restart: has_died used
    /// to need a process, so a failed spawn stopped the capture for good.
    #[test]
    fn a_capture_that_failed_to_spawn_is_retried() {
        let root = root();
        let mut capture = Capture::new_in(&root, root.join("no-such-ffmpeg.exe")).unwrap();
        capture.start(&Config::default(), &screens());
        assert!(capture.has_died());
        capture.stop();
        assert!(!capture.has_died(), "a stopped capture is not a dead one");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A later probe is taken only when it is better, and only a GDI launch probes again.
    #[test]
    fn a_later_probe_is_taken_only_when_better() {
        let root = root();
        let mut capture = Capture::new_in(&root, fake_ffmpeg()).unwrap();
        assert_eq!(
            (capture.encoder(), capture.grabber()),
            (Encoder::X264, Grabber::Gdigrab)
        );
        assert!(capture.reprobe_with().is_some(), "a GDI launch probes again");
        assert!(
            !capture.adopt((Encoder::X264, Grabber::Gdigrab)),
            "the same is no change"
        );
        assert!(capture.adopt((Encoder::Nvenc(Codec::Hevc), Grabber::Ddagrab)));
        assert_eq!(capture.grabber(), Grabber::Ddagrab);
        assert!(capture.reprobe_with().is_none(), "on DXGI there is nothing better");
        assert!(!capture.adopt((Encoder::X264, Grabber::Gdigrab)), "never a step down");
        assert_eq!(capture.grabber(), Grabber::Ddagrab);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A failed probe says why: its stderr was thrown away, so an NVENC that failed (an old
    /// driver, every session taken) dropped the capture to x264 + GDI with no reason in the log.
    #[test]
    fn a_failed_probe_says_why() {
        let root = root();
        std::fs::create_dir_all(&root).unwrap();
        let fake = crate::save::tests::fake_ffmpeg(&root, "ffmpeg-failprobe");
        let input = ["-f", "lavfi", "-i", "testsrc"].map(String::from);
        let reason = works(&fake, &input, Codec::Hevc).expect_err("a failing probe passed");
        // Its first line is in the ANSI code page, as a French Windows prints an OS error.
        assert!(reason.contains("refus"), "{reason:?}");
        let gone = root.join("no-such-ffmpeg.exe");
        assert!(works(&gone, &input, Codec::Hevc).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A capture's death keeps the line saying why ddagrab stopped (its HRESULT), however many
    /// lines ffmpeg prints after it: since -filter_complex it fell out of the last six.
    #[test]
    fn the_last_words_keep_the_ddagrab_error() {
        let (read, write) = stderr_pipe().unwrap();
        let writer = std::thread::spawn(move || {
            let mut out = std::fs::File::from(write);
            writeln!(out, "[Parsed_ddagrab_0 @ 0000] AcquireNextFrame failed: 887a0026").unwrap();
            for i in 0..8 {
                writeln!(out, "Error {i}").unwrap();
            }
        });
        let words = Arc::new(Mutex::new(VecDeque::new()));
        read_clock(read, ClockLine::Filter, Arc::new(Mutex::new(None)), Arc::clone(&words));
        writer.join().unwrap();
        let words: Vec<String> = words.lock().unwrap().iter().cloned().collect();
        assert_eq!(words.len(), LAST_WORDS);
        assert!(
            words[0].contains("887a0026"),
            "the ddagrab error was pushed out: {words:?}"
        );
        assert_eq!(words[LAST_WORDS - 1], "Error 7");
    }

    /// stderr is drained to its end: the capture clock comes from -debug_ts capture lines, and
    /// the last other lines are kept to say why ffmpeg died.
    #[test]
    fn the_stderr_reader_publishes_the_clock_and_keeps_the_last_words() {
        let (read, write) = stderr_pipe().unwrap();
        // Capture lines spread over more than the first 1 s window, as ffmpeg prints them.
        let writer = std::thread::spawn(move || {
            let mut out = std::fs::File::from(write);
            for i in 0..30 {
                writeln!(out, "[vist#0:0/wrapped_avframe] demuxer+ffmpeg -> ist_index:0:0 type:video pkt_pts:{i} pkt_pts_time:{} pkt_dts:{i}", i as f64 * 0.05).unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
            for i in 0..8 {
                writeln!(out, "Error {i}").unwrap();
            }
            // -debug_ts traffic in both directions, the progress line and blank lines come
            // last: none of them may push a real message out of the last six.
            writeln!(out, "decoder -> ist_index:0:0 type:video frame_pts:1").unwrap();
            writeln!(out, "muxer <- type:video pkt_pts:1").unwrap();
            writeln!(out, "frame=   10 fps=0.0 q=20.0 size=N/A").unwrap();
            writeln!(out).unwrap();
        });
        let clock = Arc::new(Mutex::new(None));
        let words = Arc::new(Mutex::new(VecDeque::new()));
        read_clock(read, ClockLine::Demuxer, Arc::clone(&clock), Arc::clone(&words));
        writer.join().unwrap();
        let zero = clock.lock().unwrap().expect("no capture clock published");
        assert!((clock::now() - zero).abs() < 10.0, "zero={zero}");
        let words: Vec<String> = words.lock().unwrap().iter().cloned().collect();
        assert_eq!(
            words,
            ["Error 2", "Error 3", "Error 4", "Error 5", "Error 6", "Error 7"],
            "the last six"
        );
    }
}
