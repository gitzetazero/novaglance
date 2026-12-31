//! The languages, and which one is in use. The phrases live in `lang/*.txt`.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
#[cfg(windows)]
use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

pub struct Language {
    /// As Windows calls it, such as "pt-BR".
    pub tag: &'static str,
    /// In the language itself.
    pub name: &'static str,
    /// Where Windows' standard font would pick the wrong shapes.
    pub font: Option<&'static [u16]>,
    /// Written from right to left.
    pub rtl: bool,
    pub words: Words,
}

include!(concat!(env!("OUT_DIR"), "/languages.rs"));

#[cfg(not(test))]
static IN_USE: AtomicUsize = AtomicUsize::new(0);

// Tests run side by side, and each may pick its own language.
#[cfg(test)]
std::thread_local! {
    static IN_USE: AtomicUsize = const { AtomicUsize::new(0) };
}

#[cfg(not(test))]
fn in_use<T>(work: impl FnOnce(&AtomicUsize) -> T) -> T {
    work(&IN_USE)
}

#[cfg(test)]
fn in_use<T>(work: impl FnOnce(&AtomicUsize) -> T) -> T {
    IN_USE.with(work)
}

pub fn now() -> &'static Language {
    &ALL[in_use(|index| index.load(Relaxed))]
}

pub fn words() -> &'static Words {
    &now().words
}

/// Switches to an entry of `ALL`.
pub fn choose(index: usize) {
    in_use(|used| used.store(index.min(ALL.len() - 1), Relaxed));
}

/// The best match for a Windows language tag; English if there is none.
pub fn find(tag: &str) -> usize {
    let base = |tag: &str| tag.split('-').next().unwrap_or("").len();
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let language = &tag[..base(tag)];
    let wanted = match language {
        "zh" => {
            let traditional = tag
                .split('-')
                .any(|part| ["Hant", "TW", "HK", "MO"].iter().any(|t| same(t, part)));
            if traditional { "zh-TW" } else { "zh-CN" }
        }
        "pt" if !same(tag, "pt-BR") => "pt-PT",
        "no" | "nn" => "nb",
        "tl" => "fil",
        _ => tag,
    };
    ALL.iter()
        .position(|l| same(l.tag, wanted))
        .or_else(|| ALL.iter().position(|l| same(l.tag, language)))
        .unwrap_or(0)
}

/// The language Windows itself is shown in.
#[cfg(windows)]
pub fn of_windows() -> usize {
    let mut units = [0u16; 85];
    let mut tag = [0u8; 85];
    // SAFETY: the buffer's length is passed along.
    let len = unsafe {
        LCIDToLocaleName(
            GetUserDefaultUILanguage().into(),
            units.as_mut_ptr(),
            units.len() as i32,
            0,
        )
    };
    let len = (len.max(1) - 1) as usize;
    // Tags are plain ASCII.
    for (to, &from) in tag.iter_mut().zip(&units[..len]) {
        *to = from as u8;
    }
    find(core::str::from_utf8(&tag[..len]).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_language_of_any_windows() {
        let tag = |t| ALL[find(t)].tag;
        assert_eq!(tag("es-ES"), "es");
        assert_eq!(tag("es-MX"), "es");
        assert_eq!(tag("pt-BR"), "pt-BR");
        assert_eq!(tag("pt-PT"), "pt-PT");
        assert_eq!(tag("pt-AO"), "pt-PT");
        assert_eq!(tag("zh-Hans-CN"), "zh-CN");
        assert_eq!(tag("zh-SG"), "zh-CN");
        assert_eq!(tag("zh-HK"), "zh-TW");
        assert_eq!(tag("nn-NO"), "nb");
        assert_eq!(tag("fil-PH"), "fil");
        assert_eq!(tag("de-CH"), "de");
        assert_eq!(tag("xx-YY"), "en");
        assert_eq!(tag(""), "en");
    }

    #[test]
    fn english_comes_first_and_tags_are_unique() {
        assert_eq!(ALL[0].tag, "en");
        let tags: std::collections::HashSet<_> = ALL.iter().map(|l| l.tag).collect();
        assert_eq!(tags.len(), ALL.len());
        #[cfg(windows)]
        assert!(ALL[of_windows()].words.quit.len() > 1);
    }
}
