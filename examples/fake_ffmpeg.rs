//! A stand-in for ffmpeg in the save tests (built by `cargo test --examples`, never shipped).
//! It writes its arguments into its output file (the last argument) and exits 0, so a test can
//! read which inputs a step was given. Copied under another name it misbehaves on purpose:
//! `ffmpeg-failmix` fails the mix, `ffmpeg-failmux` writes a partial file then fails the mux,
//! `ffmpeg-empty` writes an empty output, `ffmpeg-slowmux` takes 3 s over the mux (a slow drive),
//! `ffmpeg-failprobe` fails at once with an NVENC error on stderr (a pipeline probe that fails).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let step = if args.iter().any(|a| a == "concat") {
        "concat"
    } else if args.iter().any(|a| a.contains("amix")) {
        "mix"
    } else {
        "mux"
    };
    // No arguments: `cargo test --examples` running it as a test. Nothing to do.
    let Some(out) = args.last() else { return };
    if name.ends_with("failprobe") {
        use std::io::Write;
        // A localized OS error in the ANSI code page first, as a French Windows prints it.
        let _ = std::io::stderr().write_all(b"Acc\xe8s refus\xe9.\n");
        eprintln!();
        eprintln!("[hevc_nvenc @ 000001] OpenEncodeSessionEx failed: no encode device (1): (no details)");
        eprintln!("Error while opening encoder - maybe incorrect parameters");
        std::process::exit(1);
    }
    if name.ends_with("failmix") && step == "mix" {
        std::process::exit(1); // nothing written
    }
    if name.ends_with("slowmux") && step == "mux" {
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    let content = if name.ends_with("empty") {
        String::new()
    } else {
        format!("{step}: {}", args.join(" "))
    };
    std::fs::write(out, content).unwrap();
    // failmux: a partial file, then a failure.
    std::process::exit(if name.ends_with("failmux") && step == "mux" {
        1
    } else {
        0
    });
}
