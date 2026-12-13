//! dms-record: starts and stops wf-recorder with sane defaults and audio sources.
//! One source of audio is handed to wf-recorder directly. System sound plus microphone is
//! captured by ffmpeg next to the video, mixed, and muxed when you stop.
//! No dependencies, no daemon: state is a small file under $XDG_RUNTIME_DIR.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq)]
struct Opts {
    area: String,          // region | screen | output:NAME
    audio: String,         // none | system | mic | both
    fps: u32,
    quality: String,       // low | medium | high
    codec: String,         // h264 | h265 | vp9
    encoder: String,       // software | vaapi
    container: String,     // mp4 | mkv | webm
    mic_gain: f32,
    system_gain: f32,
    countdown: u64,
    dir: Option<PathBuf>,
    notify: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { area: "screen".into(), audio: "none".into(), fps: 30, quality: "medium".into(), codec: "h264".into(), encoder: "software".into(), container: "mp4".into(), mic_gain: 1.0, system_gain: 1.0, countdown: 0, dir: None, notify: true }
    }
}

/// The settings field takes "~/Videos": no shell expands it for us.
fn expand_home(path: &str) -> PathBuf {
    let home = env::var("HOME").unwrap_or_default();
    match path.strip_prefix('~') {
        Some("") => PathBuf::from(home),
        Some(rest) if rest.starts_with('/') => PathBuf::from(format!("{home}{rest}")),
        _ => PathBuf::from(path),
    }
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut i = 0;
    while i < args.len() {
        let val = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("{} needs a value", args[*i - 1]))
        };
        match args[i].as_str() {
            "--area" => o.area = val(&mut i)?,
            "--audio" => o.audio = val(&mut i)?,
            "--fps" => o.fps = val(&mut i)?.parse().map_err(|_| "bad --fps")?,
            "--quality" => o.quality = val(&mut i)?,
            "--codec" => o.codec = val(&mut i)?,
            "--encoder" => o.encoder = val(&mut i)?,
            "--container" => o.container = val(&mut i)?,
            "--mic-gain" => o.mic_gain = val(&mut i)?.parse().map_err(|_| "bad --mic-gain")?,
            "--system-gain" => o.system_gain = val(&mut i)?.parse().map_err(|_| "bad --system-gain")?,
            "--countdown" => o.countdown = val(&mut i)?.parse().map_err(|_| "bad --countdown")?,
            "--dir" => o.dir = Some(expand_home(&val(&mut i)?)),
            "--no-notify" => o.notify = false,
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }
    let ok = |v: &str, set: &[&str]| set.contains(&v);
    if !(o.area == "region" || o.area == "screen" || o.area.starts_with("output:")) { return Err(format!("bad --area '{}'", o.area)); }
    if !ok(&o.audio, &["none", "system", "mic", "both"]) { return Err(format!("bad --audio '{}'", o.audio)); }
    if !ok(&o.quality, &["low", "medium", "high"]) { return Err(format!("bad --quality '{}'", o.quality)); }
    if !ok(&o.codec, &["h264", "h265", "vp9"]) { return Err(format!("bad --codec '{}'", o.codec)); }
    if !ok(&o.encoder, &["software", "vaapi"]) { return Err(format!("bad --encoder '{}'", o.encoder)); }
    if !ok(&o.container, &["mp4", "mkv", "webm"]) { return Err(format!("bad --container '{}'", o.container)); }
    if o.codec == "vp9" && o.container != "webm" && o.container != "mkv" { o.container = "webm".into(); }
    if o.container == "webm" && o.codec != "vp9" { return Err("webm needs --codec vp9".into()); }
    if !(5..=144).contains(&o.fps) { return Err("--fps must be 5..144".into()); }
    if !(0.0..=4.0).contains(&o.mic_gain) || !(0.0..=4.0).contains(&o.system_gain) { return Err("gains must be 0..4".into()); }
    if o.countdown > 30 { return Err("--countdown is at most 30".into()); }
    Ok(o)
}

fn crf(quality: &str) -> u32 { match quality { "low" => 30, "high" => 20, _ => 25 } }

/// wf-recorder arguments for a video file. `audio_device` is set only when wf-recorder records sound itself.
fn recorder_args(o: &Opts, file: &Path, geometry: Option<&str>, output: Option<&str>, audio_device: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = vec!["-f".into(), file.display().to_string(), "-r".into(), o.fps.to_string()];
    if let Some(g) = geometry { a.push("-g".into()); a.push(g.into()); }
    if let Some(n) = output { a.push("-o".into()); a.push(n.into()); }
    let c = crf(&o.quality);
    if o.encoder == "vaapi" {
        let name = match o.codec.as_str() { "h265" => "hevc_vaapi", _ => "h264_vaapi" };
        a.extend(["-c".into(), name.into(), "-d".into(), "/dev/dri/renderD128".into(), "-p".into(), format!("qp={c}")]);
    } else {
        match o.codec.as_str() {
            "h265" => a.extend(["-c".into(), "libx265".into(), "-p".into(), format!("crf={c}"), "-p".into(), "preset=ultrafast".into(), "-p".into(), "tune=zerolatency".into(), "-x".into(), "yuv420p".into()]),
            "vp9" => a.extend(["-c".into(), "libvpx-vp9".into(), "-p".into(), format!("crf={}", c + 5), "-p".into(), "b=0".into(), "-p".into(), "deadline=realtime".into(), "-p".into(), "cpu-used=8".into()]),
            _ => a.extend(["-c".into(), "libx264".into(), "-p".into(), format!("crf={c}"), "-p".into(), "preset=veryfast".into(), "-x".into(), "yuv420p".into()]),
        }
    }
    if let Some(d) = audio_device { a.push(format!("--audio={d}")); }
    a
}

/// ffmpeg arguments that record system sound and/or the microphone into one AAC file.
fn audio_args(system: Option<&str>, mic: Option<&str>, system_gain: f32, mic_gain: f32, file: &Path) -> Vec<String> {
    let mut a: Vec<String> = vec!["-y".into(), "-loglevel".into(), "error".into()];
    let mut inputs = 0;
    for dev in [system, mic].into_iter().flatten() {
        a.extend(["-f".into(), "pulse".into(), "-i".into(), dev.into()]);
        inputs += 1;
    }
    if inputs == 2 {
        a.extend(["-filter_complex".into(), format!("[0:a]volume={system_gain}[s];[1:a]volume={mic_gain}[m];[s][m]amix=inputs=2:duration=longest:normalize=0[out]"), "-map".into(), "[out]".into()]);
    }
    a.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "160k".into(), file.display().to_string()]);
    a
}

fn mux_args(video: &Path, audio: &Path, out: &Path, container: &str) -> Vec<String> {
    let acodec = if container == "webm" { "libopus" } else { "aac" };
    vec!["-y".into(), "-loglevel".into(), "error".into(), "-i".into(), video.display().to_string(), "-i".into(), audio.display().to_string(), "-c:v".into(), "copy".into(), "-c:a".into(), acodec.into(), "-shortest".into(), out.display().to_string()]
}

// ── State ──
#[derive(Debug, Default, PartialEq, Clone)]
struct State { map: BTreeMap<String, String> }

impl State {
    fn parse(text: &str) -> State {
        State { map: text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }
    fn render(&self) -> String { self.map.iter().map(|(k, v)| format!("{k}={v}\n")).collect() }
    fn get(&self, k: &str) -> &str { self.map.get(k).map(String::as_str).unwrap_or("") }
    fn num(&self, k: &str) -> u64 { self.get(k).parse().unwrap_or(0) }
}

fn state_path() -> PathBuf {
    let base = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    Path::new(&base).join("dms-record").join("state")
}

fn read_state() -> Option<State> { fs::read_to_string(state_path()).ok().map(|t| State::parse(&t)) }

fn alive(pid: u64) -> bool {
    if pid == 0 { return false; }
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(s) => s.rsplit(')').next().map(|r| !r.trim_start().starts_with('Z')).unwrap_or(false),
        Err(_) => false,
    }
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn text(cmd: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(cmd).args(args).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    env::var("PATH").ok()?.split(':').map(|d| Path::new(d).join(name)).find(|p| p.is_file())
}

fn recorder_bin() -> Result<String, String> {
    if let Ok(p) = env::var("DMS_RECORD_BIN") { return Ok(p); }
    find_in_path("wf-recorder").map(|p| p.display().to_string()).ok_or_else(|| "wf-recorder is not installed (Arch: sudo pacman -S wf-recorder)".to_string())
}

fn notify(on: bool, title: &str, body: &str, file: Option<&Path>) {
    if !on { return; }
    let mut c = Command::new("dms");
    c.args(["notify", "-a", "Record", title, body]);
    if let Some(f) = file { c.args(["--file", &f.display().to_string()]); }
    let _ = c.stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn videos_dir(o: &Opts) -> PathBuf {
    o.dir.clone().unwrap_or_else(|| Path::new(&env::var("HOME").unwrap_or_default()).join("Videos").join("Recordings"))
}

fn stamp() -> String { text("date", &["+%Y-%m-%d_%H-%M-%S"]).unwrap_or_else(|| now().to_string()) }

fn first_output() -> Option<String> {
    text("dms", &["screenshot", "list"])?.lines().next().and_then(|l| l.split(':').next()).map(str::to_string)
}

fn start(args: &[String]) -> Result<(), String> {
    let o = parse(args)?;
    if let Some(s) = read_state() { if alive(s.num("pid")) { return Err("already recording".into()); } }
    let bin = recorder_bin()?;
    if o.audio != "none" && find_in_path("pactl").is_none() { return Err("pactl is needed for audio".into()); }
    if o.audio == "both" && find_in_path("ffmpeg").is_none() { return Err("ffmpeg is needed to mix system sound and microphone".into()); }

    let (geometry, output) = match o.area.as_str() {
        "region" => {
            let g = text("slurp", &["-f", "%x,%y %wx%h"]).filter(|g| !g.is_empty()).ok_or("selection cancelled")?;
            (Some(g), None)
        }
        "screen" => (None, first_output()),
        other => (None, other.strip_prefix("output:").map(str::to_string)),
    };

    let dir = videos_dir(&o);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let final_file = dir.join(format!("recording_{}.{}", stamp(), o.container));
    let sys_dev = text("pactl", &["get-default-sink"]).map(|s| format!("{s}.monitor"));
    let mic_dev = text("pactl", &["get-default-source"]);
    let mixed = o.audio == "both";
    let video_file = if mixed { final_file.with_extension(format!("video.{}", o.container)) } else { final_file.clone() };
    let direct_audio = match o.audio.as_str() { "system" => sys_dev.clone(), "mic" => mic_dev.clone(), _ => None };
    if (o.audio == "system" && sys_dev.is_none()) || (o.audio == "mic" && mic_dev.is_none()) || (mixed && (sys_dev.is_none() || mic_dev.is_none())) {
        return Err("no audio device found".into());
    }

    if o.countdown > 0 {
        notify(o.notify, "Recording starts", &format!("in {} s", o.countdown), None);
        sleep(Duration::from_secs(o.countdown));
    }

    let run_dir = state_path().parent().map(Path::to_path_buf).unwrap_or_default();
    fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
    let log = fs::File::create(run_dir.join("recorder.log")).map_err(|e| e.to_string())?;
    let rec_args = recorder_args(&o, &video_file, geometry.as_deref(), output.as_deref(), direct_audio.as_deref());
    let child = Command::new(&bin).args(&rec_args).stdin(Stdio::null()).stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?)).stderr(Stdio::from(log)).spawn().map_err(|e| format!("{bin}: {e}"))?;
    let pid = child.id() as u64;

    let mut st = State::default();
    st.map.insert("pid".into(), pid.to_string());
    st.map.insert("started".into(), now().to_string());
    st.map.insert("file".into(), final_file.display().to_string());
    st.map.insert("video".into(), video_file.display().to_string());
    st.map.insert("container".into(), o.container.clone());
    st.map.insert("notify".into(), o.notify.to_string());

    if mixed {
        let audio_file = final_file.with_extension("audio.m4a");
        let a = audio_args(sys_dev.as_deref(), mic_dev.as_deref(), o.system_gain, o.mic_gain, &audio_file);
        let ac = match Command::new("ffmpeg").args(&a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => c,
            Err(e) => {
                signal("KILL", pid);
                let _ = fs::remove_file(&video_file);
                return Err(format!("ffmpeg: {e}"));
            }
        };
        st.map.insert("audio_pid".into(), ac.id().to_string());
        st.map.insert("audio".into(), audio_file.display().to_string());
    }
    fs::write(state_path(), st.render()).map_err(|e| e.to_string())?;
    // Give the recorder a moment: a bad option makes it exit at once, and the user should hear why.
    sleep(Duration::from_millis(700));
    if !alive(pid) {
        let _ = fs::remove_file(state_path());
        let log_text = fs::read_to_string(run_dir.join("recorder.log")).unwrap_or_default();
        let reason = log_text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("recorder exited").to_string();
        return Err(reason);
    }
    println!("{{\"status\":\"started\",\"file\":{}}}", json_str(&final_file.display().to_string()));
    Ok(())
}

fn signal(sig: &str, pid: u64) { let _ = Command::new("kill").args([&format!("-{sig}"), &pid.to_string()]).status(); }

fn wait_exit(pid: u64, secs: u64) -> bool {
    for _ in 0..secs * 10 { if !alive(pid) { return true; } sleep(Duration::from_millis(100)); }
    !alive(pid)
}

/// Stops the audio side and produces the final file. Also used when the recorder died on its own.
fn finish(st: &State) -> PathBuf {
    let audio_pid = st.num("audio_pid");
    if audio_pid > 0 && alive(audio_pid) { signal("INT", audio_pid); wait_exit(audio_pid, 5); }
    let file = PathBuf::from(st.get("file"));
    if !st.get("audio").is_empty() {
        let video = PathBuf::from(st.get("video"));
        let audio = PathBuf::from(st.get("audio"));
        let a = mux_args(&video, &audio, &file, st.get("container"));
        let ok = Command::new("ffmpeg").args(&a).stdin(Stdio::null()).stdout(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        if ok { let _ = fs::remove_file(&video); let _ = fs::remove_file(&audio); }
        else { let _ = fs::rename(&video, &file); }
    }
    let _ = fs::remove_file(state_path());
    file
}

fn stop() -> Result<(), String> {
    let st = read_state().ok_or("not recording")?;
    let pid = st.num("pid");
    if !alive(pid) { finish(&st); return Err("not recording".into()); }
    let notify_on = st.get("notify") != "false";
    signal("INT", pid);
    if !wait_exit(pid, 15) { signal("KILL", pid); }
    let file = finish(&st);
    let secs = now().saturating_sub(st.num("started"));
    if !file.exists() {
        notify(notify_on, "Recording failed", "No file was written", None);
        return Err("no file was written".into());
    }
    notify(notify_on, "Recording saved", &clock(secs), Some(&file));
    println!("{{\"status\":\"stopped\",\"file\":{},\"seconds\":{secs}}}", json_str(&file.display().to_string()));
    Ok(())
}

fn status() {
    match read_state() {
        Some(s) if alive(s.num("pid")) => {
            let secs = now().saturating_sub(s.num("started"));
            println!("{{\"recording\":true,\"seconds\":{secs},\"clock\":{},\"file\":{}}}", json_str(&clock(secs)), json_str(s.get("file")));
        }
        stale => {
            // The recorder died on its own: stop the audio capture and keep what was recorded.
            if let Some(s) = stale { finish(&s); }
            println!("{{\"recording\":false,\"recorder\":{}}}", if recorder_bin().is_ok() { "true" } else { "false" });
        }
    }
}

fn devices() {
    let list = |kind: &str| -> Vec<String> {
        text("pactl", &["list", "short", kind]).unwrap_or_default().lines().filter_map(|l| l.split('\t').nth(1)).map(str::to_string).collect()
    };
    let def_src = text("pactl", &["get-default-source"]).unwrap_or_default();
    let def_sink = text("pactl", &["get-default-sink"]).unwrap_or_default();
    let sources: Vec<String> = list("sources").into_iter().map(|n| format!("{{\"name\":{},\"monitor\":{},\"default\":{}}}", json_str(&n), n.ends_with(".monitor"), n == def_src)).collect();
    println!("{{\"sources\":[{}],\"defaultSink\":{},\"defaultSource\":{}}}", sources.join(","), json_str(&def_sink), json_str(&def_src));
}

fn list(args: &[String]) -> Result<(), String> {
    let mut o = Opts::default();
    let mut limit = 8usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => { i += 1; o.dir = Some(expand_home(args.get(i).ok_or("--dir needs a value")?)); }
            "--limit" => { i += 1; limit = args.get(i).and_then(|v| v.parse().ok()).ok_or("bad --limit")?; }
            x => return Err(format!("unknown option '{x}'")),
        }
        i += 1;
    }
    let mut items: Vec<(u64, PathBuf, u64)> = fs::read_dir(videos_dir(&o)).map(|rd| rd.filter_map(|e| e.ok()).collect::<Vec<_>>()).unwrap_or_default().into_iter()
        .filter(|e| matches!(e.path().extension().and_then(|x| x.to_str()), Some("mp4" | "mkv" | "webm")))
        .filter(|e| !e.file_name().to_string_lossy().contains(".video.") && !e.file_name().to_string_lossy().contains(".audio."))
        .filter_map(|e| { let m = e.metadata().ok()?; Some((m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs(), e.path(), m.len())) }).collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.0));
    let rows: Vec<String> = items.into_iter().take(limit).map(|(t, p, n)| format!("{{\"path\":{},\"name\":{},\"bytes\":{n},\"modified\":{t}}}", json_str(&p.display().to_string()), json_str(&p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()))).collect();
    println!("[{}]", rows.join(","));
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    let res = match args.first().map(String::as_str) {
        Some("start") => start(rest),
        Some("stop") => stop(),
        Some("toggle") => match read_state() { Some(s) if alive(s.num("pid")) => stop(), _ => start(rest) },
        Some("status") => { status(); Ok(()) }
        Some("devices") => { devices(); Ok(()) }
        Some("list") => list(rest),
        _ => {
            eprintln!("usage: dms-record start|stop|toggle|status|devices|list\n  start [--area region|screen|output:NAME] [--audio none|system|mic|both] [--fps N]\n        [--quality low|medium|high] [--codec h264|h265|vp9] [--encoder software|vaapi]\n        [--container mp4|mkv|webm] [--mic-gain G] [--system-gain G] [--countdown S] [--dir D] [--no-notify]");
            std::process::exit(2)
        }
    };
    if let Err(e) = res {
        println!("{{\"status\":\"error\",\"error\":{}}}", json_str(&e));
        eprintln!("dms-record: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn defaults_are_sane() {
        let o = parse(&[]).unwrap();
        assert_eq!((o.area.as_str(), o.audio.as_str(), o.fps, o.codec.as_str(), o.container.as_str()), ("screen", "none", 30, "h264", "mp4"));
    }
    #[test]
    fn parses_flags() {
        let o = parse(&v(&["--area", "region", "--audio", "both", "--fps", "60", "--quality", "high", "--countdown", "3", "--mic-gain", "1.5"])).unwrap();
        assert_eq!((o.area.as_str(), o.audio.as_str(), o.fps, o.quality.as_str(), o.countdown, o.mic_gain), ("region", "both", 60, "high", 3, 1.5));
    }
    #[test]
    fn rejects_bad_values() {
        for bad in [vec!["--area", "nowhere"], vec!["--audio", "loud"], vec!["--fps", "1"], vec!["--fps", "x"], vec!["--codec", "mpeg"], vec!["--countdown", "99"], vec!["--mic-gain", "9"], vec!["--wat"], vec!["--fps"], vec!["--container", "webm", "--codec", "h264"]] {
            assert!(parse(&v(&bad)).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn tilde_in_dir_is_expanded() {
        let home = env::var("HOME").unwrap_or_default();
        assert_eq!(parse(&v(&["--dir", "~/Videos"])).unwrap().dir.unwrap(), PathBuf::from(format!("{home}/Videos")));
        assert_eq!(expand_home("/a/~b"), PathBuf::from("/a/~b"));
        assert_eq!(expand_home("~other/x"), PathBuf::from("~other/x"));
    }
    #[test]
    fn vp9_switches_to_webm() { assert_eq!(parse(&v(&["--codec", "vp9"])).unwrap().container, "webm"); }
    #[test]
    fn output_area_is_accepted() { assert!(parse(&v(&["--area", "output:DP-1"])).is_ok()); }

    #[test]
    fn software_h264_args() {
        let o = parse(&[]).unwrap();
        let a = recorder_args(&o, Path::new("/v/a.mp4"), None, Some("eDP-1"), None);
        assert_eq!(&a[..4], ["-f", "/v/a.mp4", "-r", "30"]);
        assert!(a.windows(2).any(|w| w == ["-c", "libx264"]) && a.contains(&"crf=25".to_string()) && a.windows(2).any(|w| w == ["-o", "eDP-1"]));
        assert!(!a.iter().any(|x| x.starts_with("--audio")));
    }
    #[test]
    fn region_and_audio_args() {
        let o = parse(&v(&["--quality", "high"])).unwrap();
        let a = recorder_args(&o, Path::new("x.mp4"), Some("10,20 800x600"), None, Some("sink.monitor"));
        assert!(a.windows(2).any(|w| w == ["-g", "10,20 800x600"]) && a.contains(&"--audio=sink.monitor".to_string()) && a.contains(&"crf=20".to_string()));
    }
    #[test]
    fn vaapi_and_vp9_args() {
        let o = parse(&v(&["--encoder", "vaapi", "--codec", "h265"])).unwrap();
        assert!(recorder_args(&o, Path::new("x.mp4"), None, None, None).windows(2).any(|w| w == ["-c", "hevc_vaapi"]));
        let o = parse(&v(&["--codec", "vp9"])).unwrap();
        assert!(recorder_args(&o, Path::new("x.webm"), None, None, None).windows(2).any(|w| w == ["-c", "libvpx-vp9"]));
    }
    #[test]
    fn mix_filter_uses_both_gains() {
        let a = audio_args(Some("s.monitor"), Some("mic"), 0.8, 1.5, Path::new("a.m4a"));
        let f = a.iter().find(|x| x.contains("amix")).unwrap();
        assert!(f.contains("volume=0.8") && f.contains("volume=1.5"));
        assert_eq!(a.iter().filter(|x| *x == "-i").count(), 2);
    }
    #[test]
    fn single_audio_input_has_no_filter() {
        let a = audio_args(Some("s.monitor"), None, 1.0, 1.0, Path::new("a.m4a"));
        assert!(!a.iter().any(|x| x.contains("amix")));
    }
    #[test]
    fn mux_copies_video() {
        let a = mux_args(Path::new("v.mp4"), Path::new("a.m4a"), Path::new("o.mp4"), "mp4");
        assert!(a.windows(2).any(|w| w == ["-c:v", "copy"]) && a.contains(&"-shortest".to_string()) && a.last().unwrap() == "o.mp4");
        assert!(mux_args(Path::new("v.webm"), Path::new("a.m4a"), Path::new("o.webm"), "webm").contains(&"libopus".to_string()));
    }
    #[test]
    fn state_roundtrip() {
        let mut s = State::default();
        s.map.insert("pid".into(), "42".into());
        s.map.insert("file".into(), "/a b/c.mp4".into());
        let back = State::parse(&s.render());
        assert_eq!(back, s);
        assert_eq!(back.num("pid"), 42);
        assert_eq!(back.num("missing"), 0);
    }
    #[test]
    fn formats_clock() { assert_eq!((clock(5), clock(65), clock(3725)), ("0:05".into(), "1:05".into(), "1:02:05".into())); }
    #[test]
    fn dead_pids_are_not_alive() { assert!(!alive(0)); assert!(!alive(4_000_000_000)); assert!(alive(std::process::id() as u64)); }
}
