//! Asks GitHub for the newest version with a program that the system already
//! has, so nothing of it stays in memory.

use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

use crate::engine::Message;
use crate::update::{PAGE, Version};

/// The first one that gives an answer is used. Both only ask where the page
/// is, without going there, and print the address.
const PROGRAMS: [&[&str]; 2] = [
    &["curl", "--silent", "--head", "--max-time", "20"],
    &[
        "wget",
        "--spider",
        "--server-response",
        "--max-redirect=0",
        "--timeout=20",
        "--tries=1",
    ],
];

#[cfg(target_os = "macos")]
const OPENER: &str = "/usr/bin/open";
#[cfg(not(target_os = "macos"))]
const OPENER: &str = "xdg-open";

pub fn look(answer: Sender<Message>) {
    std::thread::spawn(move || {
        // Fails only while the program is ending.
        let _ = answer.send(Message::Checked(PROGRAMS.into_iter().find_map(ask)));
    });
}

fn ask(program: &[&str]) -> Option<Version> {
    let mut command = Command::new(program[0]);
    command.args(&program[1..]).arg(PAGE).stdin(Stdio::null());
    // wget prints it as an error, since it was told not to go there.
    let output = command.output().ok()?;
    Version::find(&output.stdout).or_else(|| Version::find(&output.stderr))
}

pub fn open_page() {
    std::thread::spawn(|| {
        let mut command = Command::new(OPENER);
        command.arg(PAGE).stdin(Stdio::null());
        let done = command.stdout(Stdio::null()).stderr(Stdio::null()).status();
        if !done.is_ok_and(|status| status.success()) {
            eprintln!("NovaGlance cannot open {PAGE}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks GitHub"]
    fn finds_the_newest_version() {
        for program in PROGRAMS {
            println!("{}: {:?}", program[0], ask(program).map(Version::parts));
        }
    }
}
