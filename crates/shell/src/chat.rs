//! The chat. The answers come from the makers' own command line tools, `claude` and `agy`, signed in with the
//! account the user has there. Smooth starts them, hands over the question, and reads what they print; it never
//! sees a password, a token or a key.
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::state::What;
use crate::views::topic;
use smooth_core::chat::{read, Event, Line};
use smooth_core::config::Helper;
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

fn command(who: Helper, exe: &PathBuf, text: &str, session: Option<&str>) -> Command {
    let mut c = Command::new(exe);
    match who {
        Helper::Claude => {
            // It can look things up on the web and nothing else: no files, no commands, none of the user's servers.
            c.args(["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]);
            c.args(["--tools", "WebSearch", "--allowedTools", "WebSearch", "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands"]);
            c.args(["--system-prompt", MANNER]);
            if let Some(s) = session {
                c.args(["--resume", s]);
            }
            // With a key it would bill that instead of using the account.
            c.env_remove("ANTHROPIC_API_KEY").env_remove("ANTHROPIC_AUTH_TOKEN");
        }
        Helper::Gemini => {
            if let Some(s) = session {
                c.args(["--conversation", s]);
            }
            // What would need a permission is refused, since nobody is there to give one.
            c.args(["--output-format", "stream-json", "--disable-slash-commands", "-p"]);
            c.arg(if session.is_none() { format!("{MANNER}\n\n{text}") } else { format!("The user says: {text}") });
        }
    }
    c
}

/// Ask, and send back what is said, marked with `turn`.
fn ask(link: &Link, running: &Running, who: Helper, text: String, session: Option<String>, turn: u64) {
    let (link, running) = (link.clone(), running.clone());
    thread("chat", move || {
        let tell = |e| link.send(Msg::Chat(turn, e));
        if let Err(e) = answer(&tell, &running, who, &text, session.as_deref()) {
            tell(Event::Failed(e.to_string()));
        }
    });
}
fn answer(tell: &dyn Fn(Event), running: &Running, who: Helper, text: &str, session: Option<&str>) -> std::io::Result<()> {
    let exe = find(who).ok_or(std::io::ErrorKind::NotFound)?;
    // An empty folder of its own, so there is nothing around it to read.
    let dir = data_dir().join("chat");
    std::fs::create_dir_all(&dir)?;
    let mut c = command(who, &exe, text, session);
    c.current_dir(&dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    let mut p = c.spawn()?;
    *running.lock().unwrap() = Some(p.id());
    if let (Some(mut i), Helper::Claude) = (p.stdin.take(), who) {
        let _ = i.write_all(text.as_bytes());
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
    *running.lock().unwrap() = None;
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
        ask(&self.link, &self.answering, self.st.cfg.chat.who, text, c.session.clone(), c.turn);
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
    fn args(c: &Command) -> Vec<String> {
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }
    #[test]
    fn what_is_asked_never_becomes_an_option() {
        let exe = PathBuf::from("x.exe");
        let evil = "--dangerously-skip-permissions";
        assert!(!args(&command(Helper::Claude, &exe, evil, None)).iter().any(|a| a.contains(evil)));
        for s in [None, Some("c1")] {
            let a = args(&command(Helper::Gemini, &exe, evil, s));
            assert_eq!(a[a.len() - 2], "-p");
            assert!(!a.iter().any(|a| a.starts_with(evil)));
        }
        assert!(args(&command(Helper::Claude, &exe, "", Some("abc"))).ends_with(&["--resume".into(), "abc".into()]));
    }
    #[test]
    fn the_account_is_used_and_not_a_key() {
        let c = command(Helper::Claude, &PathBuf::from("x.exe"), "", None);
        assert!(c.get_envs().any(|(k, v)| k == "ANTHROPIC_API_KEY" && v.is_none()));
        // Quotes and signs of the command prompt would not survive a claude.cmd.
        assert!(!MANNER.contains(['"', '%', '\n', '&', '|', '<', '>', '^', '!']));
    }
}
