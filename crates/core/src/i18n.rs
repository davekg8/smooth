//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tongue {
    #[default]
    English,
    Polish,
    French,
}
static NOW: AtomicU8 = AtomicU8::new(0);

pub fn set(t: Tongue) {
    NOW.store(t as u8, Ordering::Relaxed);
}
pub fn tongue() -> Tongue {
    match NOW.load(Ordering::Relaxed) {
        1 => Tongue::Polish,
        2 => Tongue::French,
        _ => Tongue::English,
    }
}
/// A number with its point the way it is written here.
pub fn number(s: String) -> String {
    if tongue() == Tongue::English {
        s
    } else {
        s.replace('.', ",")
    }
}

type Table = HashMap<&'static str, &'static str>;
fn table(t: Tongue) -> Option<&'static Table> {
    static T: [OnceLock<Table>; 2] = [OnceLock::new(), OnceLock::new()];
    let (n, text) = match t {
        Tongue::English => return None,
        Tongue::Polish => (0, include_str!("pl.txt")),
        Tongue::French => (1, include_str!("fr.txt")),
    };
    Some(T[n].get_or_init(|| text.lines().filter_map(|l| l.split_once(" = ")).collect()))
}

pub fn tr(en: &'static str) -> &'static str {
    table(tongue()).and_then(|t| t.get(en).copied()).unwrap_or(en)
}
/// Whether there is a translation into every language.
pub fn known(en: &str) -> bool {
    [Tongue::Polish, Tongue::French].into_iter().all(|t| table(t).is_some_and(|t| t.contains_key(en)))
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// The French ones are in the table, under the English ones.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let word = match tongue() {
        Tongue::Polish => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        Tongue::French => {
            let word = if n < 2 { one } else { many };
            table(Tongue::French).and_then(|t| t.get(word).copied()).unwrap_or(word)
        }
        Tongue::English if n == 1 => one,
        Tongue::English => many,
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const MONTHS_FR_NOM: [&str; 12] = ["Janvier", "Février", "Mars", "Avril", "Mai", "Juin", "Juillet", "Août", "Septembre", "Octobre", "Novembre", "Décembre"];
const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

pub fn weekday(w: usize) -> &'static str {
    match tongue() {
        Tongue::English => DAYS[w % 7],
        Tongue::Polish => DAYS_PL[w % 7],
        Tongue::French => DAYS_FR[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match tongue() {
        Tongue::English => &DAYS[w % 7][..3],
        Tongue::Polish => SHORT_PL[w % 7],
        Tongue::French => SHORT_FR[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match tongue() {
        Tongue::English => MONTHS[i],
        Tongue::Polish => MONTHS_PL_NOM[i],
        Tongue::French => MONTHS_FR_NOM[i],
    }
}
/// Polish and French names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `jeudi 24 décembre`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match tongue() {
        Tongue::English => format!("{day}, {} {}", MONTHS[i], d.d),
        Tongue::Polish => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Tongue::French if d.d == 1 => format!("{day} 1er {}", MONTHS_FR[i]),
        Tongue::French => format!("{day} {} {}", d.d, MONTHS_FR[i]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set(Tongue::Polish);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set(Tongue::French);
        let d = crate::date::Date::new(2026, 12, 24);
        assert_eq!((long_date(d), long_date(d.add(8))), ("jeudi 24 décembre".into(), "vendredi 1er janvier".into()));
        assert_eq!([0, 1, 2].map(|n| plural(n, "window", "windows", p)), ["0 fenêtre", "1 fenêtre", "2 fenêtres"].map(String::from));
        assert_eq!((number("1.5".into()).as_str(), month(8)), ("1,5", "Août"));
        set(Tongue::English);
        assert_eq!(long_date(d), "Thursday, December 24");
        assert_eq!(number("1.5".into()), "1.5");
    }
    #[test]
    fn the_tables_are_sound() {
        let keys = |t| {
            let mut v: Vec<&str> = table(t).unwrap().keys().copied().collect();
            v.sort_unstable();
            v
        };
        for (t, text) in [(Tongue::Polish, include_str!("pl.txt")), (Tongue::French, include_str!("fr.txt"))] {
            for l in text.lines() {
                let (en, own) = l.split_once(" = ").expect(l);
                assert_eq!(en.matches("{}").count(), own.matches("{}").count(), "{l}");
                assert!(!own.trim().is_empty() && own.trim() == own, "{l}");
            }
            assert_eq!(text.lines().count(), keys(t).len(), "something is in there twice");
        }
        let (pl, fr) = (keys(Tongue::Polish), keys(Tongue::French));
        let missing: Vec<_> = pl.iter().filter(|k| !fr.contains(k)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
