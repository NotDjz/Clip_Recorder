//! Guards on files no test can run: the installer, the build script, and code whose rule is
//! about where something happens (the real-time audio callback, the order of startup steps).
//! Each check reads code with its comments removed, so a rule mentioned in a comment can never
//! satisfy it.

fn read(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// Rust (or PowerShell, `marker` = "#") source without its line comments.
fn code(path: &str, marker: &str) -> String {
    read(path)
        .lines()
        .filter(|l| !l.trim_start().starts_with(marker) && !l.trim_start().starts_with("///"))
        .map(|l| l.split(" // ").next().unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// XML without its comments.
fn xml(path: &str) -> String {
    let text = read(path);
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        rest = rest[start..].find("-->").map_or("", |end| &rest[start + end + 3..]);
    }
    out + rest
}

/// The text between `from` and the first `to` after it.
fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let start = text.find(from).unwrap_or_else(|| panic!("{from:?} not found"));
    let len = text[start..]
        .find(to)
        .unwrap_or_else(|| panic!("{to:?} not found after {from:?}"));
    &text[start..start + len]
}

fn position(text: &str, needle: &str) -> usize {
    text.find(needle).unwrap_or_else(|| panic!("{needle:?} not found"))
}

/// The installing user starts with Windows through HKCU (HKLM's on/off needs admin), and the
/// MSI never sends WM_CLOSE to winit's hidden windows (a windowless process blocked upgrades).
#[test]
fn the_msi_writes_the_run_value_in_hkcu_and_never_closes_the_app_itself() {
    let wxs = xml("installer/main.wxs");
    let run = between(&wxs, "<RegistryValue", "/>");
    assert!(
        run.contains(r#"Root="HKCU""#) && run.contains(r"CurrentVersion\Run"),
        "{run}"
    );
    assert!(
        !wxs.contains("CloseApplication"),
        "util:CloseApplication blocks upgrades"
    );
    assert!(wxs.contains("<MajorUpgrade"), "an upgrade must replace the old install");
}

/// The shipped ffmpeg is the pinned one: checked before it is moved into place, an unverified
/// one deleted first, and the MSI never built after a failed cargo build (it once shipped the
/// previous exe).
#[test]
fn the_build_ships_only_a_verified_ffmpeg_and_a_fresh_exe() {
    let ps = code("build-msi.ps1", "#");
    assert!(
        read("build-msi.ps1").starts_with("#Requires -Version 7"),
        "PowerShell 5 stops before building"
    );
    let check = position(&ps, "if (-not (Test-Pinned $part))");
    assert!(
        check < position(&ps, "Move-Item $part $ffmpeg"),
        "moved before its hash was checked"
    );
    assert!(
        position(&ps, "Remove-Item $ffmpeg") < position(&ps, "Invoke-WebRequest"),
        "a stale exe stays where the build looks"
    );
    let built = position(&ps, "cargo build --release --locked");
    let stop = position(&ps, "if ($LASTEXITCODE) { exit $LASTEXITCODE }");
    assert!(
        built < stop && stop < position(&ps, "wix build"),
        "wix runs after a failed cargo build"
    );
}

/// Real-time code: no logging and no file access in the audio data callback, or WASAPI
/// delivery stalls and the gaps become silence in the clip.
#[test]
fn the_audio_callback_does_no_io() {
    let audio = code("src/bin/clip-recorder/audio.rs", "//");
    let callback = between(&audio, "move |data: &[T]", "move |err: cpal::Error|");
    for forbidden in ["log(", "std::fs", "File", "println", "eprintln"] {
        assert!(!callback.contains(forbidden), "{forbidden} in the audio callback");
    }
}

/// PlaySoundW refuses SND_ASYNC with SND_MEMORY, so the play is synchronous: on its own thread,
/// or the press chime stalls the UI thread.
#[test]
fn chimes_never_play_on_the_calling_thread() {
    let chimes = code("src/bin/clip-recorder/chimes.rs", "//");
    assert!(position(&chimes, "std::thread::spawn") < position(&chimes, "PlaySoundW("));
    assert_eq!(chimes.matches("PlaySoundW(").count(), 1);
}

/// The job is joined before any ffmpeg exists, the probes included, or a crash orphans them.
#[test]
fn the_job_is_joined_before_the_first_ffmpeg() {
    let capture = code("src/bin/clip-recorder/capture.rs", "//");
    let new_in = between(&capture, "fn new_in(", "\n    }");
    assert!(position(new_in, "ensure_kill_on_close()") < position(new_in, "pipeline("));
}

/// One health tick heals the audio whatever the capture does: a tick that returned early for
/// a dead ffmpeg stopped a dead loopback from ever coming back.
#[test]
fn the_health_tick_never_returns_before_healing_the_audio() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let tick = between(&main, "fn check_health()", "\n}");
    assert!(!tick.contains("return"), "{tick}");
    assert!(tick.contains("app.audio.heal()"));
}

/// Settings reads the device lists afresh on every open: one plugged in since launch must be
/// offered without a restart.
#[test]
fn settings_lists_devices_on_every_open() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let open = between(&main, "fn open_settings()", "\n}");
    assert!(open.contains("audio::list_devices()"));
}

/// Every capture (re)start reads the screens afresh, in one place: with the list read once at
/// launch, an unplugged screen restarted ffmpeg on it every 3 s until the app was restarted.
/// Settings lists them afresh too.
#[test]
fn the_screens_are_read_again_before_each_restart() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let start = between(&main, "fn start_capture(", "\n    }");
    assert!(
        position(start, "monitors::list()") < position(start, "self.capture."),
        "{start}"
    );
    let elsewhere = main.replace(start, "");
    for call in ["capture.start(", "capture.restart_video("] {
        assert!(!elsewhere.contains(call), "{call} outside start_capture");
    }
    let open = between(&main, "fn open_settings()", "\n}");
    assert!(open.contains("monitors::list()"), "{open}");
}

/// Each health tick lists the screens and moves the capture when the chosen one comes back or
/// goes: once moved to another screen, it never returned until Settings or a relaunch. The
/// screen it runs on is recorded where the capture starts.
#[test]
fn the_health_tick_moves_the_capture_to_the_chosen_screen() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let tick = between(&main, "fn check_health()", "\n}");
    assert!(
        position(tick, "monitors::list()") < position(tick, "screen_to_move_to("),
        "{tick}"
    );
    // Waited out: a sleeping DisplayPort screen must not cost the buffer twice.
    assert!(
        position(tick, "screen_to_move_to(") < position(tick, "app.screen_move.tick("),
        "{tick}"
    );
    assert!(tick.contains("start_capture(true)"), "{tick}");
    let start = between(&main, "fn start_capture(", "\n    }");
    assert!(start.contains("self.capturing_on ="), "{start}");
}

/// Save reads the form against the screens Settings showed, not the list a health tick may have
/// refreshed since: a screen unplugged while the window was open shifted the picked index onto
/// another screen.
#[test]
fn settings_reads_the_form_against_the_screens_it_showed() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let open = between(&main, "fn open_settings()", "\n}");
    assert!(
        position(open, "app.settings_shown =") < position(open, "settings_window::fill("),
        "{open}"
    );
    let apply = between(&main, "fn apply_settings()", "\n}");
    assert!(
        apply.contains("settings_window::read(&w, &app.config, &app.settings_shown)"),
        "{apply}"
    );
}

/// tests/regressions.md lists every fixed bug and its tests. A test it names must still exist:
/// deleting or renaming a guard has to update the registry in the same commit.
#[test]
fn every_fixed_bug_still_has_its_tests() {
    let registry = read("tests/regressions.md");
    let mut sources = String::new();
    for dir in ["src", "src/bin/clip-recorder", "tests"] {
        for entry in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(dir))
            .unwrap()
            .flatten()
        {
            if entry.path().extension().is_some_and(|e| e == "rs") {
                sources.push_str(&std::fs::read_to_string(entry.path()).unwrap());
            }
        }
    }
    let rows: Vec<&str> = registry.lines().filter(|l| l.starts_with("| R")).collect();
    assert!(rows.len() >= 60, "the registry lost rows: {}", rows.len());
    for row in rows {
        let column = row.trim_end_matches('|').rsplit('|').next().unwrap_or("");
        let tests: Vec<&str> = column.split('`').skip(1).step_by(2).collect();
        assert!(!tests.is_empty(), "no test for {row}");
        for test in tests {
            assert!(
                sources.contains(&format!("fn {test}()")),
                "{test} (registry row {}) no longer exists",
                &row[..5]
            );
        }
    }
}

/// Every third-party action is pinned to a full commit SHA (a tag can be moved under us), and
/// every workflow starts from a read-only token.
#[test]
fn workflows_pin_their_actions_and_start_read_only() {
    for workflow in [".github/workflows/ci.yml", ".github/workflows/release.yml"] {
        let text = code(workflow, "#");
        let uses: Vec<&str> = text.lines().filter_map(|l| l.trim().strip_prefix("- uses: ")).collect();
        assert!(!uses.is_empty(), "{workflow}");
        for action in uses {
            let sha = action
                .split('@')
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .unwrap_or("");
            assert!(
                sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()),
                "{workflow}: {action}"
            );
        }
        let top = text.split("\njobs:").next().unwrap();
        assert!(
            top.contains("permissions:\n  contents: read"),
            "{workflow} must default to a read-only token"
        );
        assert!(
            !text.contains("pull_request_target"),
            "{workflow} would run a fork's code with secrets"
        );
    }
}

/// The session window only asks the event loop to stop: process::exit inside a dispatched
/// message ran the UI's destructors mid-dispatch and crashed on the way out (0xC0000409).
#[test]
fn the_session_handler_leaves_through_main() {
    let session = code("src/bin/clip-recorder/session.rs", "//");
    assert!(
        !session.contains("process::exit"),
        "exit through main(), not from the handler"
    );
    assert!(session.contains("slint::quit_event_loop()"));
    // A modal loop (folder picker, message box) keeps main() from resuming: a deadline ends it.
    let handler = &session[session.find("WM_ENDSESSION").unwrap()..];
    assert!(
        handler.contains("TerminateProcess(GetCurrentProcess(), 0)"),
        "no deadline after the quit request"
    );
}

/// The classic SHBrowseForFolder built the whole shell tree before showing: when that took a
/// while, the user had moved on and it opened behind other windows, Settings disabled under it.
/// The modern picker opens at once, at the clip folder.
#[test]
fn the_folder_picker_opens_at_the_clip_folder() {
    let folders = code("src/bin/clip-recorder/folders.rs", "//");
    assert!(!folders.contains("SHBrowseForFolderW"), "the classic tree is back");
    assert!(folders.contains("FOS_PICKFOLDERS"), "not the modern folder picker");
    assert!(
        folders.contains(".SetFolder("),
        "the picker does not start at the clip folder"
    );
}

/// WDA_EXCLUDEFROMCAPTURE needs Windows 10 2004; where the call fails the banner is burnt into
/// every clip and nothing says so.
#[test]
fn a_banner_that_capture_can_see_is_logged() {
    let banner = code("src/bin/clip-recorder/banner.rs", "//");
    let new = between(&banner, "pub fn new()", "\n    }\n");
    assert!(
        new.contains("SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0"),
        "the affinity's result is ignored"
    );
}

/// adopt() runs on every Settings open and every Browse: each LoadImageW without LR_SHARED is
/// a new HICON, and the one WM_SETICON replaces must be destroyed, or every open leaks two.
#[test]
fn the_settings_icons_are_not_leaked() {
    let settings = code("src/bin/clip-recorder/settings_window.rs", "//");
    let adopt = between(&settings, "pub fn adopt(", "\n}\n");
    assert!(
        adopt.contains("DestroyIcon"),
        "two HICONs leak per Settings open and per Browse"
    );
}

/// The app quit with nothing on screen when its tray icon or its capture folder failed at launch
/// (at sign-in, from Start with Windows): the recorder just was not running. Every launch
/// failure that stops it says so, like a missing ffmpeg does.
#[test]
fn a_launch_that_stops_says_why() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let launch = between(&main, "fn main()", "slint::run_event_loop_until_quit");
    for failure in ["capture folder not created", "tray icon failed"] {
        let at = launch.find(failure).unwrap_or_else(|| panic!("{failure:?} not found"));
        let branch = &launch[at..at + launch[at..].find("return;").expect("no return")];
        assert!(
            branch.contains("error_box("),
            "{failure:?} stops the app with nothing on screen"
        );
    }
}

/// The 30 s reprobe ran up to four ffmpeg probes (10 s timeout each) on the UI thread: tray,
/// Settings and the hotkey froze up to 40 s after a GDI launch. The probe runs on a worker.
#[test]
fn the_reprobe_never_runs_on_the_ui_thread() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let timer = between(&main, "Timer::single_shot(Duration::from_secs(30)", "Timer::default()");
    let spawn = timer
        .find("std::thread::spawn")
        .expect("the reprobe runs on the UI thread");
    let probe = timer.find("pipeline(").expect("the reprobe does not probe");
    assert!(spawn < probe, "the probe runs before the worker starts");
    let capture = code("src/bin/clip-recorder/capture.rs", "//");
    assert_eq!(
        capture.matches("pipeline(&").count(),
        1,
        "a probe left in capture.rs besides the launch one"
    );
}

/// Windows silently removes a low-level hook whose callback once runs past LowLevelHooksTimeout:
/// installed once, the hotkey would stay dead in League of Legends (where RegisterHotKey is off)
/// until a restart. The thread puts it back every minute, and at once when a WM_HOTKEY arrives
/// (a live hook eats the press, so that message says the hook is gone).
#[test]
fn the_keyboard_hook_is_put_back_while_the_thread_runs() {
    let thread = code("src/bin/clip-recorder/hotkey_thread.rs", "//");
    let pump = between(&thread, "while GetMessageW", "UnhookWindowsHookEx(hook)");
    let press = between(pump, "if is_press(", "}");
    assert!(
        press.contains("rehook("),
        "a press RegisterHotKey caught leaves the hook gone"
    );
    assert!(
        pump.contains("WM_TIMER") && pump.matches("rehook(").count() >= 2,
        "never put back on a timer"
    );
    assert!(thread.contains("SetTimer("), "no timer to put the hook back");
}

/// "Check for updates" started the browser from inside our kill-on-close job: Brave joined it and
/// died, every tab, when the app quit. What the app opens for the user starts out of the job.
#[test]
fn what_the_app_opens_starts_out_of_its_job() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let page = between(&main, "fn open_page(", "\n}\n");
    assert!(
        page.contains("job::spawn_outside("),
        "open_page() starts the browser inside the job"
    );
    assert!(
        !page.contains("ShellExecute"),
        "ShellExecute starts the browser inside the job"
    );
}

/// Quitting (or Windows ending the session, which leaves through the same teardown) during a
/// save deleted its snapshots and killed its ffmpeg with our job: an empty clip stayed behind.
/// The teardown waits for the running saves before the capture's folder goes.
#[test]
fn the_teardown_waits_for_running_saves_before_the_cleanup() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let teardown = between(&main, "run_event_loop_until_quit", "Clip Recorder exiting");
    let wait = teardown
        .find("save::wait_until_idle(")
        .expect("the teardown does not wait for saves");
    let cleanup = teardown.find("capture.cleanup()").expect("no cleanup in the teardown");
    assert!(wait < cleanup, "the capture's folder goes before the saves end");
    // At the end of the session a watchdog ends the process after 5 s: it waits for them too.
    let session = code("src/bin/clip-recorder/session.rs", "//");
    let watchdog = between(&session, "WM_ENDSESSION && wparam", "return 0;");
    let wait = watchdog
        .find("save::wait_until_idle(")
        .expect("the session's watchdog kills a running save");
    let kill = watchdog.find("TerminateProcess(").expect("no watchdog");
    assert!(wait < kill, "the session's watchdog kills a running save");
}

/// League of Legends turns registered hotkeys off in game: a low-level keyboard hook catches the
/// press. That hook sees every key the user types, so it must stay a matcher, never a keylogger:
/// nothing in it logs, formats or keeps a key.
#[test]
fn the_hotkey_hook_records_no_keystroke() {
    let thread = code("src/bin/clip-recorder/hotkey_thread.rs", "//");
    assert!(thread.contains("SetWindowsHookExW(WH_KEYBOARD_LL"), "no keyboard hook");
    let hotkey = code("src/hotkey.rs", "//");
    let watch = between(&hotkey, "impl Watch {", "\n}\n");
    for (name, body) in [("on_key", between(&thread, "fn on_key(", "\n}\n")), ("Watch", watch)] {
        for sink in ["log", "format!", "write", "push", "File", "println", "insert", "Vec"] {
            assert!(!body.contains(sink), "the keyboard hook's {name} uses {sink:?}");
        }
    }
}

/// The code signing policy (team roles, privacy statement, linked from the home and download
/// pages, an installer that announces start with Windows). The policy, README and download page
/// say "not signed yet" exactly while release.yml has no signing step: the policy once claimed a
/// signature the releases never had.
#[test]
fn the_code_signing_policy_claims_only_what_the_release_does() {
    let policy = read("CODE_SIGNING_POLICY.md");
    let release = code(".github/workflows/release.yml", "#");
    let signs = release.contains("signtool") || release.contains("trusted-signing");
    for doc in ["CODE_SIGNING_POLICY.md", "README.md", "docs/index.html"] {
        let unsigned = read(doc).to_lowercase().contains("not signed yet");
        assert_eq!(
            unsigned, !signs,
            "{doc} says \"not signed yet\" = {unsigned}, release.yml signs = {signs}"
        );
    }
    for required in [
        "Committers and reviewers:",
        "Approvers:",
        "This program will not transfer any information to other networked systems unless specifically requested by the user",
    ] {
        assert!(policy.contains(required), "CODE_SIGNING_POLICY.md lacks: {required}");
    }
    for page in ["README.md", "docs/index.html", ".github/workflows/release.yml"] {
        assert!(
            read(page).contains("Code signing policy"),
            "{page} does not link the code signing policy"
        );
    }
    assert!(
        read("installer/license.rtf").contains("start with Windows"),
        "the MSI does not announce it"
    );
}

/// A panic in the windowed app (no console) must reach the log: the hook is installed before
/// anything else in main(), and it never blocks on the log lock the panicking thread may hold.
#[test]
fn panics_are_logged_from_the_first_line_of_main() {
    let main = code("src/bin/clip-recorder/main.rs", "//");
    let body = between(&main, "fn main() {", "\n}");
    let first = body.lines().nth(1).unwrap_or("").trim();
    assert_eq!(
        first, "logging::install_panic_hook();",
        "not the first statement of main()"
    );
    let logging = code("src/bin/clip-recorder/logging.rs", "//");
    assert!(between(&logging, "fn install_panic_hook()", "\n}").contains("write(&report, true)"));
    assert!(
        logging.contains("LOCK.try_lock()"),
        "the panic path waits on the log lock"
    );
}

/// Slint is used under its Royalty-free License 2.0, whose condition (section 2) is the
/// "Made with Slint" badge on a public page, preferably the download page: removing it breaks the
/// licence of every release.
#[test]
fn the_download_page_shows_the_made_with_slint_badge() {
    let page = read("docs/index.html");
    let download = &page[position(&page, "Download for Windows")..];
    assert!(download.contains("made-with-slint-light.svg") && download.contains("alt=\"Made with Slint\""));
    for badge in ["docs/made-with-slint-light.svg", "docs/made-with-slint-dark.svg"] {
        assert!(read(badge).contains("<svg"), "{badge} missing");
    }
}

/// Dependencies come from crates.io only, with no wildcard versions, and WiX, the one tool the
/// release installs from outside crates.io, is used only after its packages' published hashes match.
#[test]
fn the_supply_chain_is_pinned_and_verified() {
    let deny = code("deny.toml", "#");
    assert!(deny.contains("allow-git = []") && deny.contains("unknown-git = \"deny\""));
    assert!(deny.contains("wildcards = \"deny\""));
    let wix = code("scripts/install-wix.ps1", "#");
    assert!(
        position(&wix, "HashData") < position(&wix, "Expand-Archive"),
        "WiX unpacked before its hash was checked"
    );
    let release = code(".github/workflows/release.yml", "#");
    assert!(release.contains("./scripts/install-wix.ps1"));
    assert!(
        !release.contains("dotnet tool install"),
        "WiX installed unchecked from NuGet"
    );
    assert!(release.contains("actions/attest-sbom@"), "the SBOM is not attested");
    assert!(code(".github/workflows/ci.yml", "#").contains("cargo deny --locked check"));
}

/// The installer's life (install, upgrade with the app running, uninstall) is tested on a
/// disposable machine in CI, and again on the very MSI a release is about to publish.
#[test]
fn every_msi_goes_through_its_lifecycle_test() {
    for workflow in [".github/workflows/ci.yml", ".github/workflows/release.yml"] {
        let text = code(workflow, "#");
        assert!(
            text.contains("./tests/msi/lifecycle.ps1"),
            "{workflow} skips the MSI lifecycle test"
        );
        // One step per phase: in one step the runner lost its connection, logless, 3 runs in 4.
        for phase in ["install", "start", "upgrade", "relaunch", "uninstall", "report"] {
            assert!(
                text.contains(&format!("lifecycle.ps1 -Phase {phase} ")),
                "{workflow} runs the lifecycle phase {phase} in a shared step"
            );
        }
        assert!(
            text.contains("name: msi-lifecycle"),
            "{workflow} drops the lifecycle logs"
        );
    }
    let release = code(".github/workflows/release.yml", "#");
    assert!(
        position(&release, "./tests/msi/lifecycle.ps1") < position(&release, "actions/attest-build-provenance@"),
        "the release attests an MSI before testing it"
    );
    // /qn alone may reboot the machine when a file is in use.
    assert!(
        code("tests/msi/lifecycle.ps1", "#").contains("'/qn', '/norestart'"),
        "an msiexec in the lifecycle test may reboot the machine it runs on"
    );
    // Under ErrorActionPreference Continue, a check whose expression throws is skipped, not failed.
    assert!(
        code("tests/msi/lifecycle.ps1", "#").contains("trap { Check \"threw:"),
        "a check that throws vanishes from the lifecycle results"
    );
}

/// A/V sync, the most expensive bug of the project's history, needs real sound to measure: no
/// release is built until scripts/release-check.ps1 has measured the tagged commit at the computer.
#[test]
fn no_release_without_the_measured_av_sync() {
    let release = code(".github/workflows/release.yml", "#");
    let gate = between(&release, "av-sync:", "build:");
    assert!(
        gate.contains("release/av-sync") && gate.contains("exit 1"),
        "the release does not check the measurement"
    );
    assert!(
        between(&release, "build:", "steps:").contains("needs: av-sync"),
        "the build does not wait for it"
    );
    let check = code("scripts/release-check.ps1", "#");
    for fps in ["60", "120", "240"] {
        assert!(check.contains(fps), "release-check does not measure {fps} fps");
    }
    assert!(check.contains("context=release/av-sync"));
}

/// Release notes come from CHANGELOG.md (written by scripts/prepare-release.ps1 from the
/// Conventional Commits): a release whose version has no section there stops before publishing.
#[test]
fn release_notes_are_the_changelog_section() {
    let release = code(".github/workflows/release.yml", "#");
    assert!(
        release.contains("CHANGELOG.md has no section for"),
        "a release without its changelog section"
    );
    assert!(release.contains("--notes-file notes.md") && !release.contains("--generate-notes"));
    assert!(read("CHANGELOG.md").contains("## [2.0.1]"));
    // A merge of master into a branch is a conventional commit too: it never reaches the notes.
    assert!(
        code("cliff.toml", "#").contains("merge master', skip = true"),
        "merges of master end up in the notes"
    );
}

/// The PowerShell `run:` steps of a workflow, each `${{ … }}` replaced by a plain word. Both
/// workflows default to pwsh; a job or a step with `shell: bash` is left out.
fn pwsh_steps(workflow: &str) -> Vec<String> {
    fn flush(step: &mut Option<(String, bool)>, job_bash: bool, steps: &mut Vec<String>) {
        if let Some((script, false)) = step.take()
            && !job_bash
            && !script.is_empty()
        {
            steps.push(script);
        }
    }
    let text = read(workflow);
    let (mut steps, mut step, mut job_bash, mut block) = (Vec::new(), None::<(String, bool)>, false, None);
    for line in text.lines() {
        let (n, t) = (line.len() - line.trim_start().len(), line.trim());
        if let Some(k) = block {
            if t.is_empty() || n > k {
                if let Some((script, _)) = step.as_mut() {
                    script.push_str(line);
                    script.push('\n');
                }
                continue;
            }
            block = None;
        }
        let job_start = n == 2 && t.ends_with(':');
        if job_start || (n == 6 && t.starts_with("- ")) {
            flush(&mut step, job_bash, &mut steps);
            if job_start {
                job_bash = false;
            } else {
                step = Some((String::new(), false));
            }
        }
        let key = t.strip_prefix("- ").unwrap_or(t);
        if key == "shell: bash" {
            match step.as_mut() {
                Some(s) => s.1 = true,
                None => job_bash = true,
            }
        } else if let (Some(value), Some((script, _))) = (key.strip_prefix("run:"), step.as_mut()) {
            match value.trim() {
                "|" => block = Some(n),
                one => script.push_str(&format!("{one}\n")),
            }
        }
    }
    flush(&mut step, job_bash, &mut steps);
    steps
        .into_iter()
        .map(|mut s| {
            while let Some(start) = s.find("${{") {
                let end = s[start..].find("}}").map_or(s.len(), |e| start + e + 2);
                s.replace_range(start..end, "x");
            }
            s
        })
        .collect()
}

fn pwsh(command: &str) -> std::process::Output {
    std::process::Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-Command", command])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("pwsh 7 on PATH")
}

/// Every PowerShell script and workflow step goes through the PowerShell parser: a string check
/// passed on a release step that could not even parse (`"$version:"`).
#[test]
fn every_powershell_script_and_step_parses() {
    let dir = std::env::temp_dir().join(format!("ps-parse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut scripts = 0;
    for folder in ["", "scripts", "tests/msi"] {
        for entry in std::fs::read_dir(root.join(folder)).unwrap().flatten() {
            if entry.path().extension().is_some_and(|e| e == "ps1") {
                let name = format!("{}_{}", folder.replace('/', "_"), entry.file_name().to_string_lossy());
                std::fs::copy(entry.path(), dir.join(name)).unwrap();
                scripts += 1;
            }
        }
    }
    let mut steps = Vec::new();
    for workflow in ["ci", "release"] {
        for (i, step) in pwsh_steps(&format!(".github/workflows/{workflow}.yml"))
            .into_iter()
            .enumerate()
        {
            std::fs::write(dir.join(format!("{workflow}-step-{i}.ps1")), &step).unwrap();
            steps.push(step);
        }
    }
    assert!(scripts >= 8, "only {scripts} scripts found");
    assert!(
        steps.iter().any(|s| s.contains("CHANGELOG.md has no section")),
        "the release notes step was not read"
    );
    assert!(
        !steps.iter().any(|s| s.contains("gh release create")),
        "a bash step was read as PowerShell"
    );
    let out = pwsh(&format!(
        r#"Get-ChildItem -LiteralPath '{}' -Filter *.ps1 | ForEach-Object {{
            $errors = $null
            $null = [System.Management.Automation.Language.Parser]::ParseFile($_.FullName, [ref]$null, [ref]$errors)
            $errors | ForEach-Object {{ "$($_.Extent.File | Split-Path -Leaf):$($_.Extent.StartLineNumber): $($_.Message)" }}
        }}"#,
        dir.display()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && report.trim().is_empty(),
        "{report}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The A/V harness's analysis, checked without audio, a screen or the app: a clip opening on a
/// beep's last 0.14 s read as a missing beep and failed the verdict (120 fps, 2026-11-22).
#[test]
fn the_timecode_analysis_checks_itself() {
    // The repo runs the harness with the py launcher; CI's runner also has python on PATH.
    let run = |exe: &str, first: &[&str]| {
        std::process::Command::new(exe)
            .args(first)
            .args(["-I", "tests/timecode_sync_test.py", "--self-check"])
            .output()
    };
    let out = run("py", &["-3"])
        .or_else(|_| run("python", &[]))
        .expect("the py launcher or python on PATH");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The release gate's verdict runs on real result files: a string check passed on a
/// release-check.ps1 whose first measurement died on a parameter-binding error.
#[test]
fn the_av_sync_verdict_runs_on_measured_results() {
    let dir = std::env::temp_dir().join(format!("av-verdict-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = r#"{"rc":0,"decode_clean":true,"discontinuities":0,"beeps_expected":4,"median_offset_ms":10,
        "max_abs_offset_ms":20,"duration_diff_ms":10,"lost_before_press_s":0.87}"#;
    let cases = [
        ("good", Some(good.to_string()), ""),
        (
            "late",
            Some(good.replace(r#""median_offset_ms":10"#, r#""median_offset_ms":-40"#)),
            "median -40 ms",
        ),
        (
            "crackle",
            Some(good.replace(r#""discontinuities":0"#, r#""discontinuities":3"#)),
            "3 discontinuities",
        ),
        (
            "leak",
            Some(good.replace(r#""rc":0"#, r#""rc":0,"sound_leaks":2"#)),
            "2 sound(s) during scheduled silence",
        ),
        (
            "mic",
            Some(good.replace(r#""rc":0"#, r#""rc":0,"sound_leaks":0,"mic_leaks":1"#)),
            "1 mic sound(s) during scheduled silence",
        ),
        ("missing", None, "no result"),
    ];
    for (name, json, expected) in cases {
        let path = dir.join(format!("{name}.json"));
        if let Some(json) = json {
            std::fs::write(&path, json).unwrap();
        }
        let out = pwsh(&format!(
            "(& ./scripts/av-verdict.ps1 -Path '{}').Problems -join '; '",
            path.display()
        ));
        let problems = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(problems.trim(), expected, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    let check = code("scripts/release-check.ps1", "#");
    assert!(
        check.contains("./scripts/av-verdict.ps1 -Path"),
        "release-check judges on its own"
    );
}
