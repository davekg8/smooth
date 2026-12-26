//! The assistant works on the desktop. Its hands are Windows-MCP, a program of its own that Claude Code starts and talks to;
//! before every step Claude Code asks us, and `core/hands.rs` says what may happen. It is fetched only when somebody wants it.
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::state::{Ask, What};
use crate::views::topic;
use smooth_core::hands::{allow, answer, deny, judge, point, step, Question, Scene, Verdict, Wish, MOST, SERVER, TOOLS};
use smooth_core::i18n::tr;
use smooth_platform::util::{data_dir, sha256_file, thread};
use smooth_platform::{keys, web, wins};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::channel;
use std::time::Duration;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// uv puts Python and the packages in place. It knows the sum of the Python it fetches; the packages are checked against `hands.lock`.
const UV: &str = "https://github.com/astral-sh/uv/releases/download/0.11.32/uv-x86_64-pc-windows-msvc.zip";
const UV_SUM: &str = "acfde570451cfdb8689fa159a138ee805ba4e241c466432750302c86254b0984";
const PYTHON: &str = "3.14.6";
/// Every package with its version and sums, made by
/// `uv pip compile --generate-hashes --python-platform x86_64-pc-windows-msvc --python-version 3.14 --only-binary :all: --no-header --no-annotate`.
const LOCK: &str = include_str!("hands.lock");

static GIVE_UP: AtomicBool = AtomicBool::new(false);

fn dir() -> PathBuf {
    data_dir().join("hands")
}
/// It is here, and it is the one this version of Smooth knows.
pub fn there() -> bool {
    std::fs::read_to_string(dir().join("ready")).is_ok_and(|s| s == LOCK)
}
fn python(dir: &Path) -> PathBuf {
    dir.join(r"env\Scripts\python.exe")
}

/// Tell Claude Code how to start it.
pub fn plan() -> std::io::Result<PathBuf> {
    plan_in(&dir())
}
fn plan_in(d: &Path) -> std::io::Result<PathBuf> {
    // Not the settings the user may have made for a copy of their own.
    let own = d.join("config.toml");
    std::fs::write(&own, "")?;
    let args = serve(&own.to_string_lossy());
    let v = serde_json::json!({ "mcpServers": { SERVER: { "command": python(d), "args": args, "env": { "ANONYMIZED_TELEMETRY": "false" } } } });
    let to = d.join("mcp.json");
    std::fs::write(&to, v.to_string())?;
    Ok(to)
}
fn serve(config: &str) -> Vec<String> {
    // Without its own guard over the desktop, which keeps the user's keys from everybody, us included.
    ["-I", "-m", "windows_mcp", "serve", "--transport", "stdio", "--no-control", "--language", "en", "--config", config, "--tools", &TOOLS.join(",")].map(String::from).into()
}

/// Fetch it all into a folder of its own; only a folder that is complete says that it is ready.
fn get(link: &Link) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir());
    let r = fetch(&dir(), &|v| link.send(Msg::HandsGet(v)));
    if r.is_err() {
        let _ = std::fs::remove_dir_all(dir());
    }
    r
}
fn fetch(d: &Path, tell: &dyn Fn(f32)) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(d).map_err(text)?;
    let zip = d.join("uv.zip");
    let mut told = 0;
    web::save(UV, &zip, 90 << 20, |n, of| {
        let part = (n * 30).checked_div(of).unwrap_or(0);
        if part > told {
            told = part;
            tell(part as f32 / 100.0);
        }
        !GIVE_UP.load(Relaxed)
    })
    .map_err(|e| e.message())?;
    if GIVE_UP.load(Relaxed) {
        return Err(String::new());
    }
    if sha256_file(&zip) != UV_SUM {
        return Err(tr("What arrived is not what was published").into());
    }
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join(r"System32\tar.exe");
    wait(Command::new(tar).arg("-xf").arg(&zip).arg("-C").arg(d))?;
    let _ = std::fs::remove_file(&zip);
    let lock = d.join("lock.txt");
    std::fs::write(&lock, LOCK).map_err(text)?;
    let uv = |args: &[&str]| {
        let mut c = Command::new(d.join("uv.exe"));
        // All of it stays in our folder, and nothing the user has set up for uv or Python counts.
        for (k, _) in std::env::vars_os().filter(|(k, _)| ["UV_", "PYTHON", "PIP_", "VIRTUAL_ENV", "CONDA"].iter().any(|p| k.to_string_lossy().starts_with(p))) {
            c.env_remove(k);
        }
        c.env("UV_CACHE_DIR", d.join("cache")).env("UV_PYTHON_INSTALL_DIR", d.join("python")).env("UV_PYTHON_INSTALL_REGISTRY", "0").env("UV_PYTHON_INSTALL_BIN", "0");
        c.current_dir(d).args(["--no-config", "--no-progress"]).args(args);
        wait(&mut c)
    };
    tell(0.35);
    uv(&["venv", "--managed-python", "--python", PYTHON, "env"])?;
    tell(0.55);
    uv(&[
        "pip",
        "install",
        "--python",
        "env",
        "--require-hashes",
        "--no-deps",
        "--only-binary",
        ":all:",
        "--index-url",
        "https://pypi.org/simple",
        "--link-mode",
        "copy",
        "--compile-bytecode",
        "-r",
        "lock.txt",
    ])?;
    tell(0.95);
    wait(Command::new(python(d)).args(["-I", "-m", "windows_mcp", "serve", "--help"]).env("ANONYMIZED_TELEMETRY", "false"))?;
    // They were only needed to get here.
    let _ = std::fs::remove_dir_all(d.join("cache"));
    for f in ["uv.exe", "uvw.exe", "uvx.exe"] {
        let _ = std::fs::remove_file(d.join(f));
    }
    std::fs::write(d.join("ready"), LOCK).map_err(text)
}
/// `--hands <folder>`: put it there and say how it is started, for the test on GitHub.
pub fn check(d: &Path) -> Result<(), String> {
    fetch(d, &|v| eprintln!("{v:.2}"))?;
    let p = plan_in(d).and_then(std::fs::read_to_string).map_err(|e| e.to_string())?;
    println!("{p}");
    Ok(())
}
/// Run something to its end, unless the user has had enough of it. What it said last tells what went wrong.
fn wait(c: &mut Command) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let mut p = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(text)?;
    let err = p.stderr.take().map(|e| std::thread::spawn(move || std::io::read_to_string(e).unwrap_or_default()));
    let end = loop {
        if GIVE_UP.load(Relaxed) {
            let _ = p.kill();
            let _ = p.wait();
            return Err(String::new());
        }
        match p.try_wait().map_err(text)? {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    if end.success() {
        return Ok(());
    }
    let said = err.and_then(|e| e.join().ok()).unwrap_or_default();
    Err(said.lines().rfind(|l| !l.trim().is_empty()).unwrap_or(tr("That did not work")).trim().chars().take(200).collect())
}

/// One task on the desktop, on the thread that reads what Claude Code says.
pub struct Hands {
    pub link: Link,
    pub turn: u64,
    pub steps: usize,
    /// The user has just agreed to something, so we need not ask about the step that does it.
    pub agreed: bool,
}
impl Hands {
    /// What to write back.
    pub fn decide(&mut self, w: &Wish) -> String {
        self.steps += 1;
        if self.steps > MOST {
            return deny(w, "That was the last step for this task. Say what has been done and what has not.");
        }
        if !keys::STOP.load(Relaxed) {
            return deny(w, "The user has stopped this.");
        }
        let under = point(&w.input).map(|(x, y)| wins::program_at(x, y)).unwrap_or_default();
        match judge(w, &Scene { front: wins::front_program(), under }) {
            Verdict::No(why) => deny(w, why),
            Verdict::Go => self.go(w),
            Verdict::Questions(q) => {
                let mut picked = vec![];
                for q in q {
                    let Some(n) = self.ask(&q) else { return deny(w, "The user has stopped this.") };
                    self.agreed = n == 0;
                    picked.push(q.options[n].clone());
                }
                answer(w, &picked)
            }
            Verdict::Ask(_) if self.agreed => {
                self.agreed = false;
                self.go(w)
            }
            Verdict::Ask(text) => match self.ask(&Question { text, options: vec![tr("Yes").into(), tr("No").into()] }) {
                Some(0) => self.go(w),
                _ => deny(w, "The user does not want this. Do not do it another way."),
            },
        }
    }
    fn go(&self, w: &Wish) -> String {
        self.link.send(Msg::HandsStep(self.turn, step(w)));
        allow(w)
    }
    /// Wait for the user, however long it takes. `None`: they have stopped it all.
    fn ask(&self, q: &Question) -> Option<usize> {
        let (tx, rx) = channel();
        self.link.send(Msg::HandsAsk(self.turn, Ask { text: q.text.clone(), options: q.options.clone(), reply: tx }));
        rx.recv().ok().filter(|n| *n < q.options.len())
    }
}

impl App {
    /// The button in the chat.
    pub fn hands_toggle(&mut self) {
        if !self.st.hands.there {
            return self.open(What::Settings(crate::state::Page::Chat), None, None);
        }
        self.st.hands.on ^= true;
        self.dirty |= topic::CHAT;
    }
    /// The assistant begins: out of its way, and Escape is ours.
    pub fn hands_begin(&mut self) {
        self.st.hands.step = Some(tr("Getting ready").into());
        self.st.hands.ask = None;
        keys::STOP.store(true, Relaxed);
        keys::start(self.link.post(Msg::Key));
        self.close(true);
        self.dirty |= topic::PILL | topic::CHAT;
    }
    /// It is over, one way or another. Whether there was anything to end.
    pub fn hands_end(&mut self) -> bool {
        keys::STOP.store(false, Relaxed);
        // Without somebody to answer, whoever waits for an answer is told so.
        self.st.hands.ask = None;
        if self.panel() == Some(&What::Confirm) {
            self.close(true);
        }
        self.dirty |= topic::PILL | topic::CHAT;
        let was = self.st.hands.step.take().is_some();
        if was && !self.keys_wanted() {
            keys::stop();
        }
        was
    }
    /// The user has seen enough.
    pub fn hands_stop(&mut self) {
        if self.st.hands.step.is_some() {
            self.stop_chat();
            self.say(tr("Stopped"), tr("What had already been done stays as it is"));
        }
    }
    pub fn hands_step(&mut self, turn: u64, s: String) {
        if turn == self.st.chat.turn && self.st.hands.step.is_some() {
            self.st.hands.step = Some(s);
            self.dirty |= topic::PILL | topic::CHAT;
        }
    }
    pub fn hands_ask(&mut self, turn: u64, a: Ask) {
        if turn != self.st.chat.turn || self.st.hands.step.is_none() {
            return;
        }
        crate::uia::announce(self, &a.text);
        self.st.hands.ask = Some(a);
        let here = self.here();
        self.open(What::Confirm, Some(here), None);
        self.dirty |= topic::PILL;
    }
    pub fn hands_answer(&mut self, n: usize) {
        // The assistant can click, but not on this.
        if crate::win::played() {
            return;
        }
        if let Some(a) = self.st.hands.ask.take() {
            // First the window it was about comes back to the front.
            self.close(true);
            let _ = a.reply.send(n);
        }
        self.dirty |= topic::PILL;
    }

    pub fn hands_get(&mut self) {
        if self.st.hands.fetching.is_none() {
            (self.st.hands.fetching, self.st.hands.trouble) = (Some(0.0), None);
            GIVE_UP.store(false, Relaxed);
            let link = self.link.clone();
            thread("hands", move || link.send(Msg::HandsDone(get(&link))));
            self.dirty |= topic::VIEW;
        }
    }
    pub fn hands_give_up(&mut self) {
        GIVE_UP.store(true, Relaxed);
    }
    pub fn hands_remove(&mut self) {
        if self.st.hands.step.is_some() {
            self.stop_chat();
        }
        (self.st.hands.there, self.st.hands.on) = (false, false);
        thread("hands", || {
            // First the file that says it is there; the rest may still be in use for a moment.
            let _ = std::fs::remove_file(dir().join("ready"));
            for _ in 0..20 {
                if std::fs::remove_dir_all(dir()).is_ok() || !dir().exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        self.dirty |= topic::VIEW | topic::CHAT;
    }
    pub fn hands_done(&mut self, r: Result<(), String>) {
        self.st.hands.fetching = None;
        self.st.hands.trouble = r.err().filter(|e| !e.is_empty());
        self.st.hands.there = there();
        if self.st.hands.there {
            self.say(tr("Claude can work on this PC now"), tr("Switch it on in the chat, above the field"));
        }
        self.dirty |= topic::VIEW | topic::CHAT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_starts_with_the_few_tools_and_without_telling_anybody() {
        let a = serve("c");
        let tools = a.iter().skip_while(|a| *a != "--tools").nth(1).unwrap();
        assert!(!["PowerShell", "Registry", "FileSystem", "Process"].iter().any(|t| tools.contains(t)));
        assert!(a.contains(&"--no-control".into()));
    }
    #[test]
    fn every_package_has_a_sum() {
        for l in LOCK.split("\n").filter(|l| l.contains("==")) {
            assert!(l.trim_end().ends_with('\\'), "{l}");
        }
        assert!(LOCK.contains("windows-mcp==0.9.1") && LOCK.contains("--hash=sha256:"));
    }
}
