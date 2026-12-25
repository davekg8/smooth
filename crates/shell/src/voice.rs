//! Talking to the assistant: hold a key or press the button, speak, and the words are in the chat. The recogniser is
//! fetched only when somebody wants it, and runs in a process of its own (`platform/hear.rs`).
use crate::app::{App, Tick};
use crate::jobs::{Link, Msg};
use crate::state::{Field, Speak, What};
use crate::views::topic;
use smooth_core::i18n::tr;
use smooth_platform::hear::{FILES, FLAG, RATE};
use smooth_platform::util::{data_dir, sha256_file, thread};
use smooth_platform::{keys, mic, web};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// A copy of sherpa-onnx and Parakeet that never changes, made by `.github/workflows/voice.yml`.
const URL: &str = "https://github.com/davekg8/smooth/releases/download/voice-1/voice.zip";
const LARGEST: usize = 900 << 20;
/// How long the recogniser stays in memory after it was needed.
const STAY: Duration = Duration::from_secs(600);
/// A press shorter than this belongs to a shortcut.
const HOLD: u64 = 220;

pub enum Cmd {
    /// Somebody has begun to talk, so it will be needed.
    Load,
    Hear(u64, Vec<f32>),
    Get,
    Remove,
}
static GIVE_UP: AtomicBool = AtomicBool::new(false);

fn dir() -> PathBuf {
    data_dir().join("voice")
}
pub fn there() -> bool {
    FILES.iter().all(|f| dir().join(f.0).is_file())
}

struct Ear {
    p: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
}
impl Ear {
    fn new() -> std::io::Result<Ear> {
        let exe = std::env::current_exe()?;
        let mut p = Command::new(exe).arg(FLAG).arg(dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn()?;
        let to = p.stdin.take();
        let from = BufReader::new(p.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?);
        let mut e = Ear { p, to, from };
        while e.line()? != "ready" {}
        Ok(e)
    }
    fn line(&mut self) -> std::io::Result<String> {
        let mut b = vec![];
        if self.from.read_until(b'\n', &mut b)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(String::from_utf8_lossy(&b).trim().to_string())
    }
    fn hear(&mut self, s: &[f32]) -> std::io::Result<String> {
        let to = self.to.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let mut b = Vec::with_capacity(s.len() * 4 + 4);
        b.extend_from_slice(&(s.len() as u32).to_le_bytes());
        s.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        to.write_all(&b)?;
        to.flush()?;
        loop {
            // The libraries may have something of their own to say.
            if let Some(t) = smooth_core::chat::said(&self.line()?) {
                return Ok(t);
            }
        }
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        // It ends with its input, but nobody waits for one that hangs.
        self.to = None;
        let _ = self.p.kill();
        let _ = self.p.wait();
    }
}

/// The thread that looks after the recogniser.
pub fn start(link: &Link) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let link = link.clone();
    thread("voice", move || {
        let mut ear: Option<Ear> = None;
        loop {
            let c = match rx.recv_timeout(if ear.is_some() { STAY } else { Duration::from_secs(1 << 30) }) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => {
                    ear = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            match c {
                Cmd::Load => {
                    if ear.is_none() {
                        ear = Ear::new().ok();
                    }
                }
                Cmd::Hear(turn, s) => {
                    let once = |ear: &mut Option<Ear>| {
                        if ear.is_none() {
                            *ear = Some(Ear::new()?);
                        }
                        ear.as_mut().unwrap().hear(&s)
                    };
                    let r = once(&mut ear).or_else(|_| {
                        // It may have died in the meantime.
                        ear = None;
                        once(&mut ear)
                    });
                    if r.is_err() {
                        ear = None;
                    }
                    link.send(Msg::Said(turn, r.map_err(|e| e.to_string())));
                }
                Cmd::Get => {
                    GIVE_UP.store(false, Relaxed);
                    let r = get(&link);
                    link.send(Msg::VoiceDone(r));
                }
                Cmd::Remove => {
                    ear = None;
                    let _ = std::fs::remove_dir_all(dir());
                    link.send(Msg::VoiceDone(Ok(())));
                }
            }
        }
    });
    tx
}

/// Fetch it, check every file, and only then put it in its place.
fn get(link: &Link) -> Result<(), String> {
    let new = dir().with_extension("new");
    let _ = std::fs::remove_dir_all(&new);
    let r = fetch(link, &new);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&new);
    }
    r
}
fn fetch(link: &Link, new: &Path) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(new).map_err(text)?;
    let zip = new.join("voice.zip");
    let mut told = 0;
    web::save(URL, &zip, LARGEST, |n, of| {
        let part = (n * 100).checked_div(of).unwrap_or(0);
        if part > told {
            told = part;
            link.send(Msg::VoiceGet(part as f32 / 100.0));
        }
        !GIVE_UP.load(Relaxed)
    })
    .map_err(|e| if web::missing(&e) { tr("It is not on GitHub yet; try again in a few minutes").to_string() } else { e.message() })?;
    if GIVE_UP.load(Relaxed) {
        return Err(String::new());
    }
    // Windows has brought this along since version 10.
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe");
    let ok = Command::new(tar).arg("-xf").arg(&zip).arg("-C").arg(new).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).status().map_err(text)?;
    let _ = std::fs::remove_file(&zip);
    if !ok.success() || !FILES.iter().all(|(f, sum)| sha256_file(&new.join(f)) == *sum) {
        return Err(tr("What arrived is not what was published").into());
    }
    let _ = std::fs::remove_dir_all(dir());
    std::fs::rename(new, dir()).map_err(text)
}

impl App {
    /// The key is down; whether it is a shortcut or the beginning of a sentence shows in a moment.
    pub fn talk_key(&mut self, k: keys::Key) {
        match k {
            keys::Key::Talk if self.st.voice.there && self.st.voice.speak == Speak::Off => self.later(Tick::Talk, HOLD),
            keys::Key::TalkEnd if self.st.voice.by_key => self.talk_end(),
            keys::Key::TalkOff if self.st.voice.by_key => self.talk_off(),
            _ => {}
        }
        if k != keys::Key::Talk {
            self.cancel(Tick::Talk);
        }
    }
    pub fn talk(&mut self, by_key: bool) {
        let v = &mut self.st.voice;
        if !v.there || v.speak != Speak::Off {
            return;
        }
        v.turn += 1;
        (v.speak, v.level, v.by_key) = (Speak::Listening, 0.0, by_key);
        let turn = v.turn;
        let _ = self.to.voice.send(Cmd::Load);
        let (a, b) = (self.link.shared(), self.link.shared());
        mic::start(Arc::new(move |l| a(Msg::Level(turn, l))), Arc::new(move |r: windows::core::Result<Vec<f32>>| b(Msg::Recorded(turn, r.map_err(|e| e.message())))));
        self.dirty |= topic::CHAT | topic::PILL;
    }
    pub fn talk_end(&mut self) {
        if self.st.voice.speak == Speak::Listening {
            mic::stop();
            self.st.voice.speak = Speak::Writing;
            self.dirty |= topic::CHAT | topic::PILL;
        }
    }
    /// Never mind.
    pub fn talk_off(&mut self) {
        if self.st.voice.speak != Speak::Off {
            mic::stop();
            self.st.voice.turn += 1;
            self.st.voice.speak = Speak::Off;
            self.dirty |= topic::CHAT | topic::PILL;
        }
    }
    pub fn level_heard(&mut self, turn: u64, l: f32) {
        let v = &mut self.st.voice;
        if turn != v.turn || v.speak != Speak::Listening {
            return;
        }
        v.level = if l > v.level { l } else { v.level * 0.7 + l * 0.3 };
        self.dirty |= topic::CHAT | topic::PILL;
        // The release may have gone to the lock screen or an administrator's window.
        if v.by_key && !keys::talking() {
            self.talk_end();
        }
    }
    pub fn recorded(&mut self, turn: u64, r: Result<Vec<f32>, String>) {
        if turn != self.st.voice.turn {
            return;
        }
        match r {
            Ok(s) if s.len() > RATE as usize / 3 => {
                self.st.voice.speak = Speak::Writing;
                let _ = self.to.voice.send(Cmd::Hear(turn, s));
            }
            Ok(_) => self.st.voice.speak = Speak::Off,
            Err(e) => {
                self.st.voice.speak = Speak::Off;
                self.say(tr("The microphone cannot be used"), &e);
            }
        }
        self.dirty |= topic::CHAT | topic::PILL;
    }
    pub fn said(&mut self, turn: u64, r: Result<String, String>) {
        if turn != self.st.voice.turn {
            return;
        }
        self.st.voice.speak = Speak::Off;
        self.dirty |= topic::CHAT | topic::PILL;
        let t = match r {
            Ok(t) if !t.is_empty() => t,
            Ok(_) => return self.say(tr("Nothing was understood"), ""),
            Err(e) => return self.say(tr("That did not work"), &e),
        };
        if self.panel() != Some(&What::Chat) {
            let here = self.here();
            self.open(What::Chat, Some(here), None);
        }
        let d = self.st.drafts.entry(Field::Chat).or_default();
        let gap = !d.is_empty() && !d.before(d.caret).ends_with(' ');
        d.insert(&if gap { format!(" {t}") } else { t });
        self.set_field(Some(Field::Chat));
        self.dirty |= topic::EDIT;
        if self.st.cfg.chat.send_voice {
            self.submit(Field::Chat);
        }
    }
    pub fn voice_get(&mut self) {
        if self.st.voice.fetching.is_none() {
            (self.st.voice.fetching, self.st.voice.trouble) = (Some(0.0), None);
            let _ = self.to.voice.send(Cmd::Get);
            self.dirty |= topic::VIEW;
        }
    }
    pub fn voice_give_up(&mut self) {
        GIVE_UP.store(true, Relaxed);
    }
    pub fn voice_remove(&mut self) {
        self.talk_off();
        self.st.voice.there = false;
        let _ = self.to.voice.send(Cmd::Remove);
        self.take_over();
        self.dirty |= topic::VIEW;
    }
    pub fn voice_done(&mut self, r: Result<(), String>) {
        let asked = self.st.voice.fetching.take().is_some();
        self.st.voice.trouble = r.err().filter(|e| !e.is_empty());
        self.st.voice.there = there();
        if asked && self.st.voice.there {
            self.say(tr("Voice is ready"), tr("Hold the key and speak"));
        }
        // The key counts only while there is something to hear it with.
        self.take_over();
        self.dirty |= topic::VIEW | topic::CHAT;
    }
}
