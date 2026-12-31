//! Which version is the newest, and what to say about it. How to ask is up to
//! each system; nothing is ever downloaded or installed by itself.

use crate::alerts::Notice;

/// Leads to the page of the newest version, whose address names it.
pub const PAGE: &str = "https://github.com/gitzetazero/novaglance/releases/latest";
const TAG: &[u8] = b"/releases/tag/v";

pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// Leaves the start to more important things.
pub const FIRST_MS: u64 = 2 * 60 * 1000;
/// How soon to try again when there was no answer.
pub const RETRY_MS: u64 = 60 * 60 * 1000;

/// Three numbers of one byte each.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(pub u32);

impl Version {
    pub const NONE: Version = Version(0);
    pub const CURRENT: Version = match Version::parse(env!("CARGO_PKG_VERSION").as_bytes()) {
        Some(version) => version,
        None => panic!("the version must be three numbers up to 255"),
    };

    /// Reads "1.2.3" up to the first other character.
    const fn parse(text: &[u8]) -> Option<Self> {
        let (mut all, mut part, mut digits, mut parts) = (0, 0, 0, 1);
        let mut at = 0;
        while at < text.len() {
            match text[at] {
                digit @ b'0'..=b'9' => {
                    part = part * 10 + (digit - b'0') as u32;
                    digits += 1;
                    if part > 255 {
                        return None;
                    }
                }
                b'.' if digits > 0 && parts < 3 => {
                    all = all << 8 | part;
                    (part, digits, parts) = (0, 0, parts + 1);
                }
                _ => break,
            }
            at += 1;
        }
        if digits > 0 && parts == 3 {
            Some(Version(all << 8 | part))
        } else {
            None
        }
    }

    /// Finds the version in the address that `PAGE` leads to.
    pub fn find(text: &[u8]) -> Option<Self> {
        let at = text.windows(TAG.len()).position(|part| part == TAG)?;
        Self::parse(&text[at + TAG.len()..])
    }

    pub fn parts(self) -> [u8; 3] {
        let [_, major, minor, patch] = self.0.to_be_bytes();
        [major, minor, patch]
    }
}

/// What is known about new versions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Update {
    Unknown,
    Checking,
    Latest,
    Newer(Version),
    Failed,
}

impl Update {
    /// Takes in an answer, `None` if there was none. `asked` is whether the
    /// user is waiting for it, and `told` the last version they were told of.
    pub fn answered(
        self,
        answer: Option<Version>,
        asked: bool,
        told: Version,
    ) -> (Self, Option<Notice>) {
        let now = match answer {
            None if !asked => return (self, None),
            None => Update::Failed,
            Some(version) if version > Version::CURRENT => Update::Newer(version),
            Some(_) => Update::Latest,
        };
        let notice = match now {
            Update::Newer(version) => (asked || version > told).then_some(Notice::Update(version)),
            Update::Failed => Some(Notice::NotChecked),
            _ => asked.then_some(Notice::UpToDate),
        };
        (now, notice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEXT: Version = Version(Version::CURRENT.0 + 1);

    #[test]
    fn reads_versions() {
        let find = |text: &str| Version::find(text.as_bytes()).map(Version::parts);
        let page = "https://github.com/gitzetazero/novaglance/releases/tag/v";
        assert_eq!(find(&format!("{page}0.10.2")), Some([0, 10, 2]));
        assert_eq!(
            find(&format!("  Location: {page}1.2.3\r\n")),
            Some([1, 2, 3])
        );
        for wrong in ["", "1.2", "1..2", "x", "1.2.300", "1.2."] {
            assert_eq!(find(&format!("{page}{wrong}")), None, "{wrong}");
        }
        assert_eq!(find("https://github.com/login"), None);
        assert!(Version(0x000A00) > Version(0x000900));
    }

    #[test]
    fn a_new_version_is_told_once_unless_asked() {
        let found = Update::Newer(NEXT);
        let answer = |asked, told| Update::Unknown.answered(Some(NEXT), asked, told);
        let notice = Some(Notice::Update(NEXT));
        assert_eq!(answer(false, Version::NONE), (found, notice));
        assert_eq!(answer(false, NEXT), (found, None));
        assert_eq!(answer(true, NEXT), (found, notice));
    }

    #[test]
    fn checks_nobody_asked_for_stay_quiet() {
        let now = Update::Newer(NEXT);
        let told = Version::NONE;
        assert_eq!(now.answered(None, false, told), (now, None));
        let same = Some(Version::CURRENT);
        assert_eq!(
            Update::Unknown.answered(same, false, told),
            (Update::Latest, None)
        );
        let asked = Update::Checking;
        assert_eq!(
            asked.answered(same, true, told),
            (Update::Latest, Some(Notice::UpToDate))
        );
        assert_eq!(
            asked.answered(None, true, told),
            (Update::Failed, Some(Notice::NotChecked))
        );
    }
}
