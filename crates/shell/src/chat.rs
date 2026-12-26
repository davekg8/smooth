//! The chat. The answers come from the makers' own command line tools, `claude` and `agy`, signed in with the
//! account the user has there. Smooth starts them, hands over the question, and reads what they print; it never
//! sees a password, a token or a key.
use crate::app::{App, Tick};
use crate::hands::Hands;
use crate::jobs::{Link, Msg};
use crate::state::{Field, Help, What};
use crate::views::topic;
use smooth_core::chat::{forget, lost, message, read, remember, so_far, with_picture, Chore, Event, Line, Talk, LONGEST};
use smooth_core::config::Helper;
use smooth_core::hands;
use smooth_core::i18n::tr;
use smooth_core::stash::StashKind;
use smooth_platform::image;
use smooth_platform::util::{self, data_dir, run, thread};
use std::cell::Cell;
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
    /// What was said before, for when the assistant does not know it.
    before: Vec<Line>,
    picture: Option<PathBuf>,
    /// Something that stands alone, with an order of its own: nothing of it is kept, and nothing looked up.
    order: Option<String>,
    /// It may work on the desktop, with the hands this file tells of.
    hands: Option<PathBuf>,
}

fn command(q: &Question, exe: &PathBuf) -> Command {
    let mut c = Command::new(exe);
    let manner = q.order.as_deref().unwrap_or(if q.hands.is_some() { hands::MANNER } else { MANNER });
    let model = Some(q.model.as_str()).filter(|m| !m.is_empty() && !m.starts_with('-'));
    match q.who {
        Helper::Claude => {
            // It can look things up on the web and nothing else: no files, no commands, none of the user's servers.
            c.args(["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]);
            c.args(["--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands"]);
            match q.order {
                _ if q.hands.is_some() => c.args(["--tools", "AskUserQuestion,WebSearch", "--allowedTools", "WebSearch"]),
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
            if let Some(h) = &q.hands {
                // It asks us, on its output, before it uses any of them; we answer on its input.
                c.arg("--mcp-config").arg(h).args(["--permission-prompt-tool", "stdio"]);
                // The first start after Windows has started can take a while.
                c.env("MCP_TIMEOUT", "120000");
            }
            if q.picture.is_some() || q.hands.is_some() {
                c.args(["--input-format", "stream-json"]);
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
                (_, None) => format!("{MANNER}\n\n{}{}", look(q), told(q)),
                (_, Some(_)) => format!("{}The user says: {}", look(q), told(q)),
            });
        }
    }
    c
}

/// The words of a question, after what the assistant should know but does not.
fn told(q: &Question) -> String {
    if q.session.is_some() {
        q.text.clone()
    } else {
        so_far(&q.before, &q.text)
    }
}
/// Antigravity takes no pictures along, but may open what is in its own folder.
fn look(q: &Question) -> String {
    let name = q.picture.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    name.map_or(String::new(), |n| format!("The user has attached a picture: the file {n} in the current folder. Open it and look at it before you answer.\n\n"))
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
fn ask(link: &Link, running: &Running, mut q: Question, turn: u64, wrap: fn(u64, Event) -> Msg) {
    let (link, running) = (link.clone(), running.clone());
    thread("chat", move || {
        let send = |e| link.send(wrap(turn, e));
        if q.hands.is_some() {
            match crate::hands::plan() {
                Ok(p) => q.hands = Some(p),
                Err(e) => return send(Event::Failed(e.to_string())),
            }
        }
        let mut hands = Hands { link: link.clone(), turn, steps: 0, agreed: false };
        let again = Cell::new(false);
        let said = Cell::new(false);
        let tell = |e: Event| match e {
            // Their makers tidy up after some weeks. We still know what was said, so it is told once more.
            Event::Failed(why) if q.session.is_some() && !said.get() && lost(&why) => again.set(true),
            e => {
                said.set(said.get() || matches!(e, Event::More(_)));
                send(e)
            }
        };
        let r = answer(&tell, &running, &q, &mut hands);
        let r = if again.get() { answer(&send, &running, &Question { session: None, ..q.clone() }, &mut hands) } else { r };
        if let Err(e) = r {
            send(Event::Failed(e.to_string()));
        }
    });
}
fn answer(tell: &dyn Fn(Event), running: &Running, q: &Question, hands: &mut Hands) -> std::io::Result<()> {
    let who = q.who;
    let exe = find(who).ok_or(std::io::ErrorKind::NotFound)?;
    // An empty folder of its own, so there is nothing around it to read.
    let dir = data_dir().join("chat");
    std::fs::create_dir_all(&dir)?;
    let mut c = command(q, &exe);
    c.current_dir(&dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    let mut p = c.spawn()?;
    *running.lock().unwrap() = Some(p.id());
    let mut to = p.stdin.take().filter(|_| who == Helper::Claude);
    if let Some(i) = &mut to {
        let text = if q.order.is_some() { q.text.clone() } else { told(q) };
        let _ = match &q.picture {
            Some(p) => i.write_all(with_picture(&text, &std::fs::read(p)?).as_bytes()),
            None if q.hands.is_some() => i.write_all(message(&text).as_bytes()),
            None => i.write_all(text.as_bytes()),
        };
    }
    if q.hands.is_none() {
        // That was all.
        to = None;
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
                if let Event::May(w) = &e {
                    let answer = hands.decide(w);
                    if let Some(i) = &mut to {
                        let _ = i.write_all(answer.as_bytes()).and_then(|_| i.flush());
                    }
                    continue;
                }
                if matches!(e, Event::Done(_) | Event::Failed(_)) {
                    over = true;
                    to = None;
                }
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

/// Pictures of conversations that were not kept.
pub fn sweep(talks: &[Talk]) {
    let kept = |p: &std::path::Path| talks.iter().flat_map(|t| &t.lines).any(|l| l.picture.as_deref().is_some_and(|k| std::path::Path::new(k) == p));
    for f in std::fs::read_dir(data_dir().join("chat")).into_iter().flatten().flatten().map(|f| f.path()) {
        let ours = f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("picture-"));
        if ours && !kept(&f) {
            let _ = std::fs::remove_file(f);
        }
    }
}
/// A copy of a picture where the assistant may look, no larger than it can make use of.
fn stage(from: &str, now: i64) -> windows::core::Result<PathBuf> {
    let dir = data_dir().join("chat");
    let _ = std::fs::create_dir_all(&dir);
    let to = dir.join(format!("picture-{now}.png"));
    image::save_png(&to, &image::load(from, 2000)?)?;
    Ok(to)
}

impl App {
    /// A question for the chat, from its own field or from the search.
    pub fn ask(&mut self, text: String) {
        if text.is_empty() || self.st.chat.busy {
            return;
        }
        self.st.talks_open = false;
        let now = util::now();
        let picture = match self.st.chat.attached.take().map(|p| stage(&p, now)) {
            Some(Err(e)) => return self.say(tr("This file cannot be read"), &e.message()),
            p => p.and_then(|p| p.ok()),
        };
        let acts = self.st.acts();
        let c = &mut self.st.chat;
        if c.id == 0 {
            // Never the same twice, whatever the clock does.
            c.id = self.st.talks.iter().map(|t| t.id + 1).max().unwrap_or(0).max(now.max(1) as u64);
        }
        let before = c.lines.clone();
        c.turn += 1;
        c.busy = true;
        c.trouble = None;
        c.lines.push(Line { mine: true, text: text.clone(), picture: picture.as_ref().map(|p| p.to_string_lossy().into_owned()) });
        c.lines.push(Line::default());
        let cfg = &self.st.cfg.chat;
        let q = Question { who: cfg.who, model: cfg.model().into(), text, session: c.session.clone(), before, picture, order: None, hands: acts.then(PathBuf::new) };
        let turn = c.turn;
        if acts {
            self.hands_begin();
        }
        ask(&self.link, &self.answering, q, turn, Msg::Chat);
        self.keep_talk();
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
            Event::Part | Event::May(_) => {}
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
        if !self.st.chat.busy {
            self.keep_talk();
            // The chat made room for the work; now there is something to read.
            if self.hands_end() && self.panel().is_none() {
                let here = self.here();
                self.open(What::Chat, Some(here), None);
            }
        }
    }

    // What is remembered.

    fn keep_talk(&mut self) {
        let c = &self.st.chat;
        if !self.st.cfg.chat.keep || c.id == 0 {
            return;
        }
        let lines = c.lines.iter().filter(|l| l.mine || !l.text.trim().is_empty()).cloned().collect();
        let t = Talk { id: c.id, at: util::now(), who: self.st.cfg.chat.who, session: c.session.clone(), lines };
        let gone = remember(&mut self.st.talks, t);
        self.talks_changed(gone);
    }
    fn talks_changed(&mut self, gone: Vec<String>) {
        let ours = data_dir().join("chat");
        for p in gone.iter().map(std::path::Path::new).filter(|p| p.starts_with(&ours)) {
            let _ = std::fs::remove_file(p);
        }
        self.unsaved.talks = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::CHAT;
    }
    pub fn open_talk(&mut self, id: u64) {
        let Some(t) = self.st.talks.iter().find(|t| t.id == id).cloned() else { return };
        self.new_chat();
        // It goes on with the one who knows it.
        self.set(|c| c.chat.who = t.who);
        (self.st.chat.id, self.st.chat.session, self.st.chat.lines) = (t.id, t.session, t.lines);
        self.set_field(Some(Field::Chat));
    }
    pub fn delete_talk(&mut self, id: u64) {
        if self.st.chat.id == id {
            self.new_chat();
            self.st.talks_open = true;
        }
        let gone = forget(&mut self.st.talks, id);
        self.st.talks_open &= !self.st.talks.is_empty();
        self.talks_changed(gone);
    }
    pub fn clear_talks(&mut self) {
        while let Some(id) = self.st.talks.first().map(|t| t.id) {
            self.delete_talk(id);
        }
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
            let model = Some(cfg.texts()).filter(|m| !m.is_empty()).unwrap_or(cfg.model()).into();
            let q = Question { who: cfg.who, model, text, session: None, before: vec![], picture: None, order: Some(task.order()), hands: None };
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
            Event::Session(_) | Event::Part | Event::May(_) => {}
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
        self.hands_end();
        self.dirty |= topic::CHAT;
    }
    pub fn new_chat(&mut self) {
        self.stop_chat();
        self.st.talks_open = false;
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
        Question { who, model: String::new(), text: text.into(), session: None, before: vec![], picture: None, order: None, hands: None }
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
    fn pictures_go_the_way_each_of_them_knows() {
        let q = |who| Question { picture: Some(r"C:\x\chat\picture-1.png".into()), ..question(who, "What is it?") };
        assert!(args(&q(Helper::Claude)).windows(2).any(|w| w[0] == "--input-format" && w[1] == "stream-json"));
        assert!(!args(&question(Helper::Claude, "")).contains(&"--input-format".into()));
        let said = args(&q(Helper::Gemini)).pop().unwrap();
        assert!(said.contains("the file picture-1.png in the current folder") && !said.contains("C:"));
    }
    #[test]
    fn a_new_session_hears_what_was_said() {
        let before = vec![Line { mine: true, text: "My name is Ada".into(), picture: None }];
        let q = Question { before, ..question(Helper::Gemini, "What is my name?") };
        assert!(args(&q).pop().unwrap().contains("My name is Ada"));
        let q = Question { session: Some("c".into()), ..q };
        assert!(!args(&q).pop().unwrap().contains("My name is Ada"));
    }
    #[test]
    fn hands_come_with_questions_and_only_with_them() {
        let q = Question { hands: Some("plan.json".into()), ..question(Helper::Claude, "Open my mail") };
        let a = args(&q);
        let has = |x: &str, y: &str| a.windows(2).any(|w| w[0] == x && w[1] == y);
        assert!(has("--mcp-config", "plan.json") && has("--permission-prompt-tool", "stdio") && has("--input-format", "stream-json"));
        // Nothing of the desktop is allowed beforehand.
        assert!(has("--tools", "AskUserQuestion,WebSearch") && has("--allowedTools", "WebSearch"));
        let a = args(&question(Helper::Claude, ""));
        assert!(!a.iter().any(|a| a == "--mcp-config" || a == "--permission-prompt-tool"));
    }
    /// Needs Claude Code, the hands, a desktop, and somebody who plays Claude: see `.github/workflows/hands.yml`.
    #[test]
    #[ignore = "works on the desktop"]
    fn hands_work_for_real() {
        let (link, rx) = Link::new(0);
        smooth_platform::keys::STOP.store(true, std::sync::atomic::Ordering::Relaxed);
        let q = Question { hands: Some(PathBuf::new()), ..question(Helper::Claude, "Write a note") };
        ask(&link, &Running::default(), q, 1, Msg::Chat);
        let (mut steps, mut asked, mut said) = (vec![], vec![], String::new());
        loop {
            match rx.recv_timeout(Duration::from_secs(300)).expect("it went quiet") {
                Msg::HandsStep(1, s) => steps.push(s),
                Msg::HandsAsk(1, a) => {
                    asked.push(a.text.clone());
                    a.reply.send(0).unwrap();
                }
                Msg::Chat(1, Event::More(t)) => said += &t,
                Msg::Chat(1, Event::Done(_)) => break,
                Msg::Chat(1, Event::Failed(why)) => panic!("{why}; {steps:?}"),
                _ => {}
            }
        }
        println!("{steps:#?} {asked:?} {said}");
        assert_eq!(asked, ["Close it without saving?"]);
        assert!(steps.iter().any(|s| s.contains("Notepad")) && said.contains("All done"));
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
