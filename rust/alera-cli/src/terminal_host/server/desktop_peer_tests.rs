use super::*;
use std::collections::HashMap;

struct Fake(HashMap<u32, Result<Seen, String>>);

impl Processes for Fake {
    fn process(&mut self, pid: u32) -> Result<Option<Seen>, String> {
        self.0.get(&pid).cloned().transpose()
    }
}

/// The number is also when it was created.
fn seen(pid: u32, parent: u32, name: &str) -> (u32, Result<Seen, String>) {
    let seen = Seen {
        parent,
        name: name.to_owned(),
        created: u64::from(pid),
        flutter: false,
        grouped: false,
    };
    (pid, Ok(seen))
}

fn flutter(mut row: (u32, Result<Seen, String>)) -> (u32, Result<Seen, String>) {
    row.1.as_mut().unwrap().flutter = true;
    row
}

fn grouped(mut row: (u32, Result<Seen, String>)) -> (u32, Result<Seen, String>) {
    row.1.as_mut().unwrap().grouped = true;
    row
}

fn check(rows: Vec<(u32, Result<Seen, String>)>, peer: u32) -> Result<bool, String> {
    is_desktop_app(&mut Fake(rows.into_iter().collect()), peer)
}

#[test]
fn both_desktop_apps_pass_wherever_they_lie() {
    let classic = vec![seen(1, 0, "explorer.exe"), flutter(seen(2, 1, "alera.exe"))];
    assert_eq!(check(classic, 2), Ok(true));
    let native = vec![
        seen(1, 0, "explorer.exe"),
        seen(2, 1, "aleranative.exe"),
        seen(3, 2, "alera.exe"),
    ];
    assert_eq!(check(native, 3), Ok(true));
}

#[test]
fn an_app_of_the_same_name_started_in_a_terminal_does_not_pass() {
    let in_a_group = vec![grouped(flutter(seen(2, 1, "alera.exe")))];
    assert_eq!(check(in_a_group, 2), Ok(false));
    let below_a_worker = vec![
        seen(1, 0, "alera.exe"),
        seen(2, 1, "cmd.exe"),
        flutter(seen(3, 2, "alera.exe")),
    ];
    assert_eq!(check(below_a_worker, 3), Ok(false));
    let command_line = vec![seen(1, 0, "cmd.exe"), seen(2, 1, "alera.exe")];
    assert_eq!(check(command_line, 2), Ok(false));
}

#[test]
fn what_cannot_be_read_is_no_desktop_app() {
    let unreadable = vec![(2, Err("access denied".to_owned()))];
    assert!(check(unreadable, 2).is_err());
    assert_eq!(check(Vec::new(), 2), Ok(false));
    let parent_gone = vec![seen(3, 2, "alera.exe")];
    assert_eq!(check(parent_gone, 3), Ok(false));
}
