//! The chat. The answers come from the makers' own command line tools, `claude` and `agy`, signed in with the
//! account the user has there. Smooth starts them, hands over the question, and reads what they print; it never
//! sees a password, a token or a key.
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::state::{Help, What};
use crate::views::topic;
use smooth_core::chat::{read, Chore, Event, Line, LONGEST};
use smooth_core::config::Helper;
use smooth_core::i18n::tr;
use smooth_core::stash::StashKind;
use smooth_platform::util::{data_dir, run, thread};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// One line, without anything a command prompt could take for its own.
const MANNER: &str = "You answer in a small chat panel on the desktop of a Windows user. Answer in the language of the question, briefly and to the point. Use plain sentences, short lists and code blocks, never tables.";

/// The process that is answering, if any.
pub type Running = Arc<Mutex<Option<u32>>>;

/// Where the tool of this helper is. The search path is the one Smooth was started with, so the places
/// the installers use are looked at as well.
pub fn find(who: Helper) -> Option<PathBuf> {
    let names: &[&str] = match who {
        Helper::Claude => &["claude.exe", "claude.cmd"],
        Helper::Gemini => &["agy.exe"],
    };
    let own: &[(&str, &str)] = match who {
        Helper::Claude => &[("USERPROFILE", r".local\bin"), ("LOCALAPPDATA", r"Microsoft\WinGet\Links"), ("APPDATA", "npm")],
        Helper::Gemini => &[("LOCALAPPDATA", r"agy\bin"), ("LOCALAPPDATA", r"Microsoft\WinGet\Links")],
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = own.iter().filter_map(|(base, dir)| Some(PathBuf::from(std::env::var_os(base)?).join(dir)));
    // Never from a relative entry: that would be whatever folder Smooth happens to be in.
    let dirs: Vec<PathBuf> = dirs.chain(std::env::split_paths(&path)).filter(|d| d.is_absolute()).collect();
    dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

/// Get the tool, or sign in with it, in a window where the user sees what happens.
pub fn set_up(who: Helper) {
    let args = match (find(who), who) {
        (Some(p), Helper::Claude) => format!("/k \"\"{}\" auth login\"", p.display()),
        (Some(p), Helper::Gemini) => format!("/k \"\"{}\"\"", p.display()),
        (None, Helper::Claude) => "/k winget install -e --id Anthropic.ClaudeCode".into(),
        (None, Helper::Gemini) => "/k winget install -e --id Google.AntigravityCLI".into(),
    };
    thread("set up", move || {
        run("cmd.exe", &args, false);
    });
}

/// What to ask, and whom.
#[derive(Clone)]
struct Question {
    who: Helper,
    /// Empty: the tool's own choice.
    model: String,
    text: String,
    session: Option<String>,
    /// Something that stands alone, with an order of its own: nothing of it is kept, and nothing looked up.
    order: Option<String>,
}

fn command(q: &Question, exe: &PathBuf) -> Command {
    let mut c = Command::new(exe);
    let manner = q.order.as_deref().unwrap_or(MANNER);
    let model = Some(q.model.as_str()).filter(|m| !m.is_empty() && !m.starts_with('-'));
    match q.who {
        Helper::Claude => {
            // It can look things up on the web and nothing else: no files, no commands, none of the user's servers.
            c.args(["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]);
            c.args(["--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands"]);
            match q.order {
                Some(_) => c.args(["--tools", "", "--no-session-persistence"]),
                None => c.args(["--tools", "WebSearch", "--allowedTools", "WebSearch"]),
            };
            c.args(["--system-prompt", manner]);
            if let Some(s) = &q.session {
                c.args(["--resume", s]);
            }
            if let Some(m) = model {
                c.args(["--model", m]);
            }
            // With a key it would bill that instead of using the account.
            c.env_remove("ANTHROPIC_API_KEY").env_remove("ANTHROPIC_AUTH_TOKEN");
        }
        Helper::Gemini => {
            if let Some(s) = &q.session {
                c.args(["--conversation", s]);
            }
            if let Some(m) = model {
                c.args(["--model", m]);
            }
            // What would need a permission is refused, since nobody is there to give one.
            c.args(["--output-format", "stream-json", "--disable-slash-commands", "-p"]);
            c.arg(match (&q.order, &q.session) {
                (Some(o), _) => format!("{o}\n\nThe text:\n\n{}", q.text),
                (_, None) => format!("{MANNER}\n\n{}", q.text),
                (_, Some(_)) => format!("The user says: {}", q.text),
            });
        }
    }
    c
}

/// The models Antigravity offers to this account.
fn models(link: &Link) {
    let link = link.clone();
    thread("models", move || {
        let Some(exe) = find(Helper::Gemini) else { return };
        // It waits for the end of its input before it says anything.
        let out = Command::new(exe).args(["--output-format", "json", "models"]).stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output();
        let v = out.map(|o| smooth_core::chat::models(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
        if !v.is_empty() {
            link.send(Msg::Models(v));
        }
    });
}

/// Ask, and send back what is said, marked with `turn`.
fn ask(link: &Link, running: &Running, q: Question, turn: u64, wrap: fn(u64, Event) -> Msg) {
    let (link, running) = (link.clone(), running.clone());
    thread("chat", move || {
        let tell = |e| link.send(wrap(turn, e));
        if let Err(e) = answer(&tell, &running, &q) {
            tell(Event::Failed(e.to_string()));
        }
    });
}
fn answer(tell: &dyn Fn(Event), running: &Running, q: &Question) -> std::io::Result<()> {
    let who = q.who;
    let exe = find(who).ok_or(std::io::ErrorKind::NotFound)?;
    // An empty folder of its own, so there is nothing around it to read.
    let dir = data_dir().join("chat");
    std::fs::create_dir_all(&dir)?;
    let mut c = command(q, &exe);
    c.current_dir(&dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    let mut p = c.spawn()?;
    *running.lock().unwrap() = Some(p.id());
    if let (Some(mut i), Helper::Claude) = (p.stdin.take(), who) {
        let _ = i.write_all(q.text.as_bytes());
    }
    // Read next to the answer, or a tool that complains a lot would wait for ever.
    let err = p.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            let mut b = vec![];
            let _ = e.read_to_end(&mut b);
            String::from_utf8_lossy(&b).trim().to_string()
        })
    });
    let mut over = false;
    if let Some(o) = p.stdout.take() {
        let mut lines = BufReader::new(o);
        let (mut raw, mut kept, mut last) = (vec![], String::new(), Instant::now());
        while lines.read_until(b'\n', &mut raw)? > 0 {
            for e in read(who, &String::from_utf8_lossy(&raw)) {
                if let Event::More(t) = e {
                    // Twelve times a second is as good as at once, and much less to paint.
                    kept.push_str(&t);
                    if last.elapsed() > Duration::from_millis(80) {
                        tell(Event::More(std::mem::take(&mut kept)));
                        last = Instant::now();
                    }
                    continue;
                }
                if !kept.is_empty() {
                    tell(Event::More(std::mem::take(&mut kept)));
                }
                over |= matches!(e, Event::Done(_) | Event::Failed(_));
                tell(e);
            }
            raw.clear();
        }
    }
    // Another one may have taken its place already.
    {
        let mut now = running.lock().unwrap();
        if *now == Some(p.id()) {
            *now = None;
        }
    }
    p.wait()?;
    if !over {
        let said = err.and_then(|e| e.join().ok()).unwrap_or_default();
        tell(Event::Failed(said.lines().last().unwrap_or("").chars().take(300).collect()));
    }
    Ok(())
}
/// End the process and those it started.
fn stop(running: &Running) {
    if let Some(p) = running.lock().unwrap().take() {
        let _ = Command::new("taskkill").args(["/PID", &p.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn();
    }
}

impl App {
    /// A question for the chat, from its own field or from the search.
    pub fn ask(&mut self, text: String) {
        let c = &mut self.st.chat;
        if text.is_empty() || c.busy {
            return;
        }
        c.turn += 1;
        c.busy = true;
        c.trouble = None;
        c.lines.push(Line { mine: true, text: text.clone() });
        c.lines.push(Line::default());
        let cfg = &self.st.cfg.chat;
        let q = Question { who: cfg.who, model: cfg.model().into(), text, session: c.session.clone(), order: None };
        ask(&self.link, &self.answering, q, c.turn, Msg::Chat);
        self.dirty |= topic::CHAT;
    }
    pub fn answered(&mut self, turn: u64, e: Event) {
        let c = &mut self.st.chat;
        // Something that was stopped may still have a word to say.
        if turn != c.turn || !c.busy {
            return;
        }
        let Some(l) = c.lines.last_mut() else { return };
        match e {
            Event::Session(s) => c.session = Some(s),
            Event::More(t) => l.text.push_str(&t),
            Event::Part if !l.text.is_empty() => l.text += "\n\n",
            Event::Part => {}
            Event::Done(whole) => {
                if l.text.trim().is_empty() {
                    l.text = whole;
                }
                c.busy = false;
                let said = l.text.clone();
                if self.panel() == Some(&What::Chat) {
                    crate::uia::announce(self, &said);
                }
            }
            Event::Failed(why) => {
                c.busy = false;
                c.trouble = Some(why);
            }
        }
        self.dirty |= topic::CHAT;
    }
    /// Is the tool of the chosen assistant here, and what does it offer?
    pub fn look_for_helper(&mut self) {
        let who = self.st.cfg.chat.who;
        self.st.helper = find(who).is_some();
        if who == Helper::Gemini && self.st.helper && self.st.models.is_empty() {
            models(&self.link);
        }
    }

    // Something copied, in the hands of the assistant.

    pub fn help(&mut self, id: u64, task: Chore) {
        self.stop_help();
        let Some(StashKind::Text(text)) = self.st.stash.get(id).map(|i| i.kind.clone()) else { return };
        let long = text.chars().count() > LONGEST;
        self.st.helps += 1;
        let trouble = long.then(|| tr("That is too long for the assistant").to_string());
        self.st.help = Some(Help { id, task, text: String::new(), busy: !long, trouble });
        if !long {
            let cfg = &self.st.cfg.chat;
            let q = Question { who: cfg.who, model: cfg.model().into(), text, session: None, order: Some(task.order()) };
            ask(&self.link, &self.helping, q, self.st.helps, Msg::Help);
        }
        self.dirty |= topic::LISTS;
    }
    pub fn helped(&mut self, turn: u64, e: Event) {
        let Some(h) = self.st.help.as_mut().filter(|h| h.busy && turn == self.st.helps) else { return };
        match e {
            Event::More(t) => h.text.push_str(&t),
            Event::Done(whole) => {
                if h.text.trim().is_empty() {
                    h.text = whole;
                }
                h.text = h.text.trim().to_string();
                h.busy = false;
                let said = h.text.clone();
                crate::uia::announce(self, &said);
            }
            Event::Failed(why) => (h.busy, h.trouble) = (false, Some(why)),
            Event::Session(_) | Event::Part => {}
        }
        self.dirty |= topic::LISTS;
    }
    pub fn stop_help(&mut self) {
        stop(&self.helping);
        self.st.help = None;
        self.dirty |= topic::LISTS;
    }
    /// What came of it, once it is all there.
    pub fn help_done(&self) -> Option<String> {
        self.st.help.as_ref().filter(|h| !h.busy && h.trouble.is_none() && !h.text.is_empty()).map(|h| h.text.clone())
    }

    pub fn stop_chat(&mut self) {
        stop(&self.answering);
        self.st.chat.busy = false;
        self.dirty |= topic::CHAT;
    }
    pub fn new_chat(&mut self) {
        self.stop_chat();
        self.st.chat = crate::state::Chat { turn: self.st.chat.turn + 1, ..Default::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(q: &Question) -> Vec<String> {
        command(q, &PathBuf::from("x.exe")).get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }
    fn question(who: Helper, text: &str) -> Question {
        Question { who, model: String::new(), text: text.into(), session: None, order: None }
    }
    #[test]
    fn what_is_asked_never_becomes_an_option() {
        let evil = "--dangerously-skip-permissions";
        for order in [None, Some(Chore::Correct.order())] {
            for session in [None, Some("c1".to_string())] {
                let q = |who| Question { session: session.clone(), order: order.clone(), model: evil.into(), ..question(who, evil) };
                assert!(!args(&q(Helper::Claude)).iter().any(|a| a.contains(evil)));
                let a = args(&q(Helper::Gemini));
                assert_eq!(a[a.len() - 2], "-p");
                assert!(!a.iter().any(|a| a.starts_with(evil)));
            }
        }
    }
    #[test]
    fn the_model_and_the_conversation_are_passed_on() {
        let has = |a: &[String], k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        let q = Question { model: "sonnet".into(), session: Some("abc".into()), ..question(Helper::Claude, "") };
        assert!(has(&args(&q), "--model", "sonnet") && has(&args(&q), "--resume", "abc"));
        let q = Question { who: Helper::Gemini, ..q };
        assert!(has(&args(&q), "--model", "sonnet") && has(&args(&q), "--conversation", "abc"));
        assert!(!args(&question(Helper::Claude, "")).contains(&"--model".into()));
    }
    #[test]
    fn copied_texts_get_no_tools_and_leave_no_trace() {
        let a = args(&Question { order: Some(Chore::Explain.order()), ..question(Helper::Claude, "") });
        assert!(a.windows(2).any(|w| w[0] == "--tools" && w[1].is_empty()) && a.contains(&"--no-session-persistence".into()));
        assert!(!a.contains(&"WebSearch".into()));
    }
    #[test]
    fn the_account_is_used_and_not_a_key() {
        let c = command(&question(Helper::Claude, ""), &PathBuf::from("x.exe"));
        assert!(c.get_envs().any(|(k, v)| k == "ANTHROPIC_API_KEY" && v.is_none()));
        // Quotes and signs of the command prompt would not survive a claude.cmd.
        assert!(!MANNER.contains(['"', '%', '\n', '&', '|', '<', '>', '^', '!']));
    }
}
