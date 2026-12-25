// Turn Voices: reads text aloud into WAV files with the Kokoro voices.
// Copyright (C) 2026 GeniusGram, LLC
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License as published by the Free
// Software Foundation, either version 3 of the License, or (at your option)
// any later version. It comes with ABSOLUTELY NO WARRANTY. See LICENSE.

//! Two ways to run it:
//!
//! * `turn-voices --model DIR --text "Hello." --out hello.wav` speaks one line.
//! * `turn-voices --model DIR --serve` loads the model once, then reads one
//!   JSON request per line from standard input and answers each with one JSON
//!   line on standard output. It ends when standard input closes.
//!
//! README.md describes the requests and answers.

use serde::{Deserialize, Serialize};
use sherpa_onnx::{GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsModelConfig};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

const USAGE: &str = "\
Turn Voices: reads text aloud into WAV files with the Kokoro voices.

  turn-voices --model DIR --text TEXT --out FILE [--voice N] [--speed X]
  turn-voices --model DIR --serve

  --model DIR   folder of the unpacked kokoro-multi-lang-v1_0 model
  --voice N     speaker number (default 3)
  --speed X     0.5 to 2.0 (default 1.0)
  --threads N   processor threads for each line (default 4)
  --serve       answer JSON requests on standard input until it closes
  --version     show the version

Free software under the GNU GPL, version 3 or later. No warranty.";

/// One line to speak.
#[derive(Deserialize)]
struct Request {
    /// Returned with the answer, so answers can arrive in any order.
    id: u64,
    text: String,
    voice: i32,
    #[serde(default = "normal_speed")]
    speed: f32,
    /// Where to write the WAV. Its folder must exist.
    out: PathBuf,
}

fn normal_speed() -> f32 {
    1.0
}

#[derive(Serialize)]
struct Ready {
    ready: bool,
    version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
struct Answer {
    id: u64,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

struct Options {
    model: PathBuf,
    threads: i32,
    job: Job,
}

enum Job {
    Serve,
    Speak { text: String, voice: i32, speed: f32, out: PathBuf },
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let (mut model, mut text, mut out) = (None, None, None);
    let (mut voice, mut speed, mut threads, mut serve) = (3, 1.0, 4, false);
    let mut args = args;
    while let Some(flag) = args.next() {
        if flag == "--serve" {
            serve = true;
            continue;
        }
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let number = |_| format!("{flag} needs a number, not “{value}”");
        match flag.as_str() {
            "--model" => model = Some(PathBuf::from(value)),
            "--text" => text = Some(value),
            "--out" => out = Some(PathBuf::from(value)),
            "--voice" => voice = value.parse().map_err(|e: std::num::ParseIntError| number(e.to_string()))?,
            "--threads" => threads = value.parse().map_err(|e: std::num::ParseIntError| number(e.to_string()))?,
            "--speed" => speed = value.parse().map_err(|e: std::num::ParseFloatError| number(e.to_string()))?,
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    let job = match (serve, text, out) {
        (true, None, None) => Job::Serve,
        (true, _, _) => return Err("--serve takes its text from standard input".into()),
        (false, Some(text), Some(out)) => Job::Speak { text, voice, speed, out },
        _ => return Err("give both --text and --out, or --serve".into()),
    };
    Ok(Options { model: model.ok_or("--model is missing")?, threads, job })
}

fn load(dir: &Path, threads: i32) -> Result<OfflineTts, String> {
    let path = |f: &str| dir.join(f).display().to_string();
    for file in ["model.onnx", "voices.bin", "tokens.txt", "espeak-ng-data", "dict", "lexicon-us-en.txt", "lexicon-zh.txt"] {
        // The engine ends the process on some missing files, so look first.
        if !dir.join(file).exists() {
            return Err(format!("the voice model is missing {file}"));
        }
    }
    let mut model = OfflineTtsModelConfig::default();
    model.kokoro.model = Some(path("model.onnx"));
    model.kokoro.voices = Some(path("voices.bin"));
    model.kokoro.tokens = Some(path("tokens.txt"));
    model.kokoro.data_dir = Some(path("espeak-ng-data"));
    model.kokoro.dict_dir = Some(path("dict"));
    model.kokoro.lexicon = Some(format!("{},{}", path("lexicon-us-en.txt"), path("lexicon-zh.txt")));
    model.num_threads = threads.clamp(1, 64);
    OfflineTts::create(&OfflineTtsConfig { model, max_num_sentences: 1, ..Default::default() })
        .ok_or_else(|| "the voice model could not be loaded".into())
}

fn speak(tts: &OfflineTts, text: &str, voice: i32, speed: f32, out: &Path) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("there is no text to read".into());
    }
    if !(0..tts.num_speakers()).contains(&voice) {
        return Err(format!("there is no voice {voice}"));
    }
    let config = GenerationConfig { sid: voice, speed: speed.clamp(0.5, 2.0), ..Default::default() };
    let audio = tts
        .generate_with_config::<fn(&[f32], f32) -> bool>(text, &config, None)
        .filter(|a| !a.samples().is_empty())
        .ok_or("the voice engine produced no audio")?;
    if !audio.save(&out.display().to_string()) {
        let _ = std::fs::remove_file(out);
        return Err("could not write the audio file".into());
    }
    Ok(())
}

/// One JSON line, flushed. A failure means nobody is listening any more.
fn say(message: &impl Serialize) {
    let mut line = serde_json::to_string(message).expect("plain data");
    line.push('\n');
    let mut out = std::io::stdout().lock();
    if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
        std::process::exit(0);
    }
}

/// Each request runs on its own thread: lines rendered side by side finish
/// far sooner than one after another. The caller decides how many to send.
fn serve(tts: OfflineTts) {
    let tts = Arc::new(tts);
    say(&Ready { ready: true, version: env!("CARGO_PKG_VERSION"), error: None });
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                say(&Answer { id: 0, ok: false, error: Some(format!("not a request: {e}")) });
                continue;
            }
        };
        let tts = tts.clone();
        std::thread::spawn(move || {
            let result = speak(&tts, &request.text, request.voice, request.speed, &request.out);
            say(&Answer { id: request.id, ok: result.is_ok(), error: result.err() });
        });
    }
    // Standard input closed: the caller has gone. Don't finish work for it.
    std::process::exit(0);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("--help" | "-h") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("--version") => {
            println!("turn-voices {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let result = parse(args.into_iter()).and_then(|o| {
        let tts = load(&o.model, o.threads).inspect_err(|e| {
            if matches!(o.job, Job::Serve) {
                say(&Ready { ready: false, version: env!("CARGO_PKG_VERSION"), error: Some(e.clone()) });
            }
        })?;
        match o.job {
            Job::Serve => {
                serve(tts);
                Ok(())
            }
            Job::Speak { text, voice, speed, out } => speak(&tts, &text, voice, speed, &out),
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("turn-voices: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Options, String> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn reads_both_ways_of_running() {
        assert!(matches!(args("--model m --serve").unwrap().job, Job::Serve));
        let o = args("--model m --text hi --out a.wav --voice 26 --speed 1.5 --threads 2").unwrap();
        assert_eq!(o.threads, 2);
        let Job::Speak { text, voice, speed, out } = o.job else { panic!("not a single line") };
        assert_eq!((text.as_str(), voice, speed, out), ("hi", 26, 1.5, PathBuf::from("a.wav")));
    }

    #[test]
    fn says_what_is_wrong_with_the_options() {
        for (line, about) in [
            ("--serve", "--model"),
            ("--model m", "--text"),
            ("--model m --text hi", "--out"),
            ("--model m --serve --text hi", "--serve"),
            ("--model m --serve --voice x", "--voice"),
            ("--model", "--model"),
            ("--colour red", "--colour"),
        ] {
            let error = args(line).err().unwrap_or_else(|| panic!("accepted {line}"));
            assert!(error.contains(about), "{line}: {error}");
        }
    }

    #[test]
    fn a_request_may_leave_out_the_speed() {
        let r: Request = serde_json::from_str(r#"{"id":7,"text":"Hi","voice":3,"out":"a.wav"}"#).unwrap();
        assert_eq!((r.id, r.speed), (7, 1.0));
    }

    #[test]
    fn a_missing_model_is_an_error_not_a_crash() {
        assert!(load(Path::new("no-such-folder"), 1).err().unwrap().contains("model.onnx"));
    }
}
