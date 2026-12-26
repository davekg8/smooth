//! The chat: what was said, and the field for the next question.
use crate::state::*;
use crate::ui::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::chat::{blocks, signed_out, Block};
use smooth_core::config::{Config, Helper};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

const PAD: f32 = 18.0;
const SIZE: f32 = 13.5;
const GAP: f32 = 20.0;
/// Room for the letters around what the user wrote.
const BUBBLE: f32 = 13.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    (600.0f32.min(ctx.w - 24.0), 620.0f32.min(ctx.h - 90.0))
}

/// Choosing who answers begins a new conversation, since they do not know each other's.
pub fn choices(st: &State) -> Vec<(String, bool, Act)> {
    [Helper::Claude, Helper::Gemini].map(|h| (h.name().to_string(), st.cfg.chat.who == h, Act::Set(Rc::new(move |c: &mut Config| c.chat.who = h)))).into()
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let chat = &st.chat;
    let who = st.cfg.chat.who.name();
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(36.0);
    ui.segments(top.cut_left(190.0), &choices(st));
    for (gl, l, act) in [
        (g::CLOSE, tr("Close"), Act::Close),
        (g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Chat))),
        (g::CLOCK, tr("Conversations"), Act::Talks),
        (g::ADD, tr("New conversation"), Act::ChatNew),
    ] {
        if gl == g::ADD && chat.lines.is_empty() && !st.talks_open || gl == g::CLOCK && st.talks.is_empty() {
            continue;
        }
        ui.icon_button(top.cut_right(38.0).center(34.0, 34.0), gl, l, act).tip = Some(l.into());
    }
    if st.helper {
        top.cut_left(8.0);
        let name = st.model();
        let w = (ui.p.measure(&name, 12.5, 600) + 44.0).min(top.w);
        let r = top.cut_left(w).center(w, 32.0);
        ui.p.fill(r, 12.0, c.well);
        ui.text(&name, rect(r.x + 13.0, r.y, r.w - 40.0, r.h), 12.5, 600, c.dim);
        ui.p.icon(g::DOWN, rect(r.right() - 28.0, r.y, 20.0, r.h), 9.0, c.dim);
        ui.spot(r, &format!("{}: {name}", tr("Model")), 12.0, Act::Open(What::Menu(Menu::Model)));
    }
    a.cut_top(12.0);
    if !st.helper {
        ui.empty(rect(a.x, a.y, a.w, a.h - 60.0), g::CHAT, &tr("{} is not on this PC yet").replace("{}", who), tr("It answers with your own account, without a key"));
        ui.button(rect(a.cx() - 90.0, a.cy() + 22.0, 180.0, 34.0), None, tr("Set it up"), Kind::Primary, Act::ChatSetUp);
        return;
    }
    if st.talks_open {
        ui.out.body = Some((a, st.talks.len() as f32 * ROW));
        return;
    }
    let mut foot = a.cut_bottom(46.0);
    a.cut_bottom(12.0);
    if let Some(p) = &chat.attached {
        let mut r = a.cut_bottom(66.0);
        a.cut_bottom(10.0);
        ui.p.fill(r, 14.0, c.well);
        r = r.inset(7.0, 7.0);
        picture(ui, p, r.cut_left(84.0), 9.0);
        r.cut_left(12.0);
        ui.icon_button(r.cut_right(36.0).center(32.0, 32.0), g::CLOSE, tr("Leave it out"), Act::Detach);
        ui.text(tr("Ask about this picture"), r, 13.0, 600, c.text);
    }
    if st.cfg.chat.who == Helper::Claude {
        let on = st.acts();
        let l = tr("Work on this PC");
        let mut r = a.cut_bottom(30.0);
        a.cut_bottom(10.0);
        let w = ui.p.measure(l, 12.5, 600) + 50.0;
        let q = r.cut_left(w);
        ui.p.fill(q, 12.0, if on { c.accent } else { c.well });
        let ink = if on { c.on_accent } else { c.dim };
        ui.p.icon(g::HAND, rect(q.x + 9.0, q.y, 22.0, q.h), 13.0, ink);
        ui.text(l, rect(q.x + 35.0, q.y, q.w - 40.0, q.h), 12.5, 600, ink);
        ui.spot(q, l, 12.0, Act::Hands).role = Role::Toggle(on);
        r.cut_left(12.0);
        if on {
            ui.text(tr("Claude sees your screen and uses your mouse. Stay nearby."), r, 12.0, 400, c.dim);
        }
    }
    let b = foot.cut_right(46.0);
    foot.cut_right(8.0);
    let hint = match st.voice.speak {
        Speak::Off => tr("Ask {}").replace("{}", who),
        Speak::Listening => tr("Listening…").into(),
        Speak::Writing => tr("Writing it down…").into(),
    };
    ui.field(foot, Field::Chat, &hint, None, 14.0);
    if st.voice.there {
        // It lies on the field, whose text ends before it.
        let on = st.voice.speak == Speak::Listening;
        let r = rect(foot.right() - 44.0, foot.y, 40.0, foot.h);
        ui.p.fill(r.center(38.0, 38.0), 12.0, c.raised);
        if on {
            ui.p.circle(r.cx(), r.cy(), 10.0 + 8.0 * st.voice.level, c.accent.alpha(0.3));
        }
        ui.p.icon(g::MIC, r, 16.0, if on { c.accent } else { c.dim });
        let l = if on { tr("Stop listening") } else { tr("Speak") };
        ui.spot(r.center(36.0, 36.0), l, 12.0, Act::Talk).tip = Some(l.into());
    }
    let (gl, l, act) = if chat.busy { (g::STOP, tr("Stop"), Act::ChatStop) } else { (g::SEND, tr("Send"), Act::Submit(Field::Chat)) };
    ui.p.fill(b, 14.0, c.accent);
    ui.p.icon(gl, b, 16.0, c.on_accent);
    ui.spot(b, l, 14.0, act);
    if chat.lines.is_empty() {
        if chat.attached.is_some() {
            return;
        }
        return ui.empty(a, g::CHAT, tr("What would you like to know?"), tr("You can also type a question in Start"));
    }
    let h = places(ui, a.w).1;
    ui.out.body = Some((a, h));
    // A new question is always worth seeing; after that whoever reads further up is left there.
    ui.out.end = Some(chat.busy && chat.lines.last().is_some_and(|l| l.text.is_empty()));
}

const CONFIRM_W: f32 = 420.0;
/// Two short answers stand side by side.
fn side_by_side(o: &[String]) -> bool {
    o.len() == 2 && o.iter().all(|o| o.chars().count() < 22)
}
pub fn confirm_size(st: &State, sh: &smooth_compose::painter::Shared, ctx: Ctx) -> (f32, f32) {
    let w = CONFIRM_W.min(ctx.w - 24.0);
    let Some(a) = &st.hands.ask else { return (w, 120.0) };
    let text = sh.measure(&a.text, 14.0, 600, Some(w - 2.0 * PAD)).1.ceil();
    let rows = if side_by_side(&a.options) { 1 } else { a.options.len() } as f32;
    (w, (2.0 * PAD + 26.0 + text + 14.0 + rows * 44.0 - 8.0 + 26.0).min(ctx.h - 90.0))
}
/// The assistant wants to know something before it goes on.
pub fn confirm(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(q) = &st.hands.ask else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut top = a.cut_top(18.0);
    ui.p.icon(g::HAND, top.cut_left(18.0), 13.0, c.accent);
    top.cut_left(8.0);
    ui.text(tr("Claude asks before it goes on"), top, 12.0, 600, c.dim);
    a.cut_top(8.0);
    ui.text(tr("Esc stops everything"), a.cut_bottom(16.0), 11.5, 400, c.dim);
    a.cut_bottom(10.0);
    let two = side_by_side(&q.options);
    let rows = if two { 1 } else { q.options.len() } as f32;
    let mut foot = a.cut_bottom(rows * 44.0 - 8.0);
    a.cut_bottom(14.0);
    ui.p.text(&q.text, a, TextStyle { size: 14.0, weight: 600, align: Align::Left, color: c.text, wrap: true });
    let half = (foot.w - 8.0) / 2.0;
    for (n, o) in q.options.iter().enumerate() {
        let r = if two { foot.cut_left(half) } else { foot.cut_top(36.0) };
        if two {
            foot.cut_left(8.0);
        } else {
            foot.cut_top(8.0);
        }
        ui.button(r, None, o, if n == 0 { Kind::Primary } else { Kind::Normal }, Act::HandsAnswer(n));
    }
}

/// A line in the list of conversations.
const ROW: f32 = 54.0;

fn talks(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    for t in &st.talks {
        let q = a.cut_top(ROW).inset(1.0, 2.0);
        let title = t.title();
        if t.id == st.chat.id {
            ui.p.fill(q, 14.0, c.card);
        }
        ui.spot(q, &title, 14.0, Act::TalkOpen(t.id));
        let mut r = q.inset(12.0, 0.0);
        ui.icon_button(r.cut_right(30.0).center(30.0, 30.0), g::DELETE, tr("Delete"), Act::TalkDelete(t.id)).detail = title.clone();
        r.cut_right(8.0);
        ui.text(&title, rect(r.x, r.y + 7.0, r.w, 20.0), 13.5, 600, c.text);
        ui.text(&format!("{} · {}", t.who.name(), super::home::ago(st, t.at)), rect(r.x, r.y + 27.0, r.w, 17.0), 11.5, 400, c.dim);
    }
}

/// A picture that fills its place, or the place alone until it is there.
fn picture(ui: &Ui, path: &str, r: Rect, radius: f32) {
    if !ui.p.sees(r) {
        return;
    }
    match ui.st.icon(&format!("preview:{path}")) {
        Some(b) => {
            let k = (r.w / b.w as f32).min(r.h / b.h as f32);
            ui.p.image(&b, r.center(b.w as f32 * k, b.h as f32 * k), radius, 1.0);
        }
        None => {
            ui.p.fill(r, radius, ui.c.track);
            ui.p.icon(g::PICTURE, r, 18.0, ui.c.dim);
        }
    }
}

enum Part {
    Picture(String),
    Mine(String),
    Block(Block),
    Copy(usize),
    Wait,
    Trouble(String),
    SignIn,
}

/// How tall a wrapped text is. The same ones are asked for again and again while an answer grows.
fn height(ui: &Ui, s: &str, size: f32, weight: u16, w: f32) -> f32 {
    thread_local!(static KNOWN: RefCell<HashMap<u64, f32>> = RefCell::default());
    let mut k = DefaultHasher::new();
    (s, size.to_bits(), weight, w.to_bits(), &ui.st.cfg.look.font).hash(&mut k);
    let k = k.finish();
    if let Some(h) = KNOWN.with_borrow(|m| m.get(&k).copied()) {
        return h;
    }
    let h = ui.p.shared().measure(s, size, weight, Some(w)).1.ceil();
    KNOWN.with_borrow_mut(|m| {
        if m.len() > 4000 {
            m.clear();
        }
        m.insert(k, h);
    });
    h
}

/// Everything in the list with its place in a column of this width, and the height of it all.
fn places(ui: &Ui, w: f32) -> (Vec<(Part, Rect)>, f32) {
    let chat = &ui.st.chat;
    let mut out = vec![];
    let mut y = 4.0;
    for (n, l) in chat.lines.iter().enumerate() {
        let last = n + 1 == chat.lines.len();
        if n > 0 {
            y += GAP;
        }
        if l.mine {
            if let Some(p) = &l.picture {
                out.push((Part::Picture(p.clone()), rect(w - 8.0 - 220.0, y, 220.0, 130.0)));
                y += 136.0;
            }
            let most = w * 0.8 - 2.0 * BUBBLE;
            let wide = ui.p.shared().measure(&l.text, SIZE, 400, None).0.ceil() + 1.0;
            let tw = wide.min(most);
            let h = height(ui, &l.text, SIZE, 400, tw) + 18.0;
            out.push((Part::Mine(l.text.clone()), rect(w - tw - 2.0 * BUBBLE - 8.0, y, tw + 2.0 * BUBBLE, h)));
            y += h;
            continue;
        }
        let w = w - 14.0;
        for (i, b) in blocks(&l.text).into_iter().enumerate() {
            let (x, h, gap) = match &b {
                Block::Head(t) => (0.0, height(ui, t, 15.0, 600, w), 16.0),
                Block::Text(t) => (0.0, height(ui, t, SIZE, 400, w), 10.0),
                Block::Item(_, t) => (22.0, height(ui, t, SIZE, 400, w - 22.0), 6.0),
                Block::Code(t) => (0.0, height(ui, t, 12.5, 400, w - 28.0) + 22.0, 10.0),
            };
            y += if i > 0 { gap } else { 0.0 };
            out.push((Part::Block(b), rect(x, y, w - x, h)));
            y += h;
        }
        if last && chat.busy && l.text.trim().is_empty() {
            out.push((Part::Wait, rect(0.0, y, w, 20.0)));
            y += 20.0;
        } else if !(l.text.trim().is_empty() || last && chat.busy) {
            y += 6.0;
            out.push((Part::Copy(n), rect(-6.0, y, 28.0, 26.0)));
            y += 26.0;
        }
        if let Some(t) = chat.trouble.as_ref().filter(|_| last) {
            let t = if t.is_empty() { tr("That did not work").to_string() } else { t.clone() };
            let h = height(ui, &t, SIZE, 400, w);
            let ask = signed_out(&t);
            out.push((Part::Trouble(t), rect(0.0, y, w, h)));
            y += h;
            if ask {
                out.push((Part::SignIn, rect(0.0, y + 12.0, 120.0, 32.0)));
                y += 44.0;
            }
        }
    }
    (out, y + 8.0)
}

pub fn body(ui: &mut Ui) {
    if ui.st.talks_open {
        return talks(ui);
    }
    let c = ui.c;
    let w = ui.p.area().w;
    let wrap = |size, weight, color| TextStyle { size, weight, align: Align::Left, color, wrap: true };
    for (part, r) in places(ui, w).0 {
        let seen = ui.p.sees(r);
        // One more unit, so that rounding never costs the last line.
        let room = |r: Rect| rect(r.x, r.y, r.w, r.h + 1.0);
        match part {
            // A place that can be clicked has to be named even out of sight.
            Part::Copy(n) => {
                let r = rect(r.x.max(0.0), r.y, r.w, r.h);
                ui.p.icon(g::COPY, r, 13.0, c.faint);
                ui.spot(r, tr("Copy the answer"), 9.0, Act::ChatCopy(n));
            }
            Part::SignIn => drop(ui.button(r, None, tr("Sign in"), Kind::Primary, Act::ChatSetUp)),
            Part::Picture(p) => {
                picture(ui, &p, r, 12.0);
                ui.spot(r, tr("Open"), 12.0, Act::Url(p));
            }
            _ if !seen => {}
            Part::Mine(t) => {
                ui.p.fill(r, 15.0, c.accent);
                ui.p.text(&t, room(rect(r.x + BUBBLE, r.y + 9.0, r.w - 2.0 * BUBBLE, r.h - 18.0)), wrap(SIZE, 400, c.on_accent));
            }
            Part::Block(Block::Head(t)) => ui.p.text(&t, room(r), wrap(15.0, 600, c.text)),
            Part::Block(Block::Text(t)) => ui.p.text(&t, room(r), wrap(SIZE, 400, c.text)),
            Part::Block(Block::Item(m, t)) => {
                ui.text(&m, rect(r.x - 18.0, r.y, 18.0, 18.0), SIZE, 400, c.dim);
                ui.p.text(&t, room(r), wrap(SIZE, 400, c.text));
            }
            Part::Block(Block::Code(t)) => {
                ui.p.fill(r, 12.0, c.well);
                ui.p.text(&t, room(rect(r.x + 14.0, r.y + 11.0, r.w - 28.0, r.h - 22.0)), wrap(12.5, 400, c.text));
            }
            Part::Wait => ui.text(tr("Thinking…"), r, SIZE, 400, c.dim),
            Part::Trouble(t) => ui.p.text(&t, room(r), wrap(SIZE, 400, c.bad)),
        }
    }
}
