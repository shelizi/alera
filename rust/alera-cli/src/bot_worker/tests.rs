use super::{process::Patience, *};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

/// Answers every line with what it got, and more when asked to.
const PROGRAM: &str = r#"
const lines = require('readline').createInterface({input: process.stdin});
const say = value => process.stdout.write(JSON.stringify(value) + '\n');
say({started: process.pid});
lines.on('line', line => {
  const ask = JSON.parse(line);
  if (ask.count) for (let i = 1; i <= ask.count; i++) say({n: i, pad: 'x'.repeat(ask.pad || 0)});
  if (ask.noise) process.stdout.write('no json\n');
  if (ask.later) setTimeout(() => say({later: ask.later}), ask.later);
  if (ask.exit !== undefined) { say({last: true}); process.exitCode = ask.exit; lines.close(); process.stdin.destroy(); }
  if (ask.echo) say({echo: ask.echo});
});
lines.on('close', () => { if (process.exitCode === undefined) say({closed: true}); });
"#;

type Links = std::sync::Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>;
static LINKS: std::sync::LazyLock<Links> = std::sync::LazyLock::new(Default::default);

pub(super) fn abandonable(session: &str) -> Arc<AtomicBool> {
    let link = Arc::new(AtomicBool::new(false));
    let mut links = LINKS.lock().unwrap();
    links.insert(session.to_owned(), Arc::clone(&link));
    link
}

/// The newest link says nothing any more, as when its Host is killed.
pub(crate) fn abandon(session: &str) {
    LINKS.lock().unwrap()[session].store(true, Ordering::Release);
}

fn node() -> Option<PathBuf> {
    crate::management_agent::find_installed_program("node", &std::env::var_os("PATH")?)
}

fn program(folder: &Path) -> Option<ProgramLaunch> {
    let script = folder.join("program.cjs");
    std::fs::write(&script, PROGRAM).unwrap();
    Some(ProgramLaunch {
        executable: node()?,
        arguments: vec![script.to_str().unwrap().into()],
        cwd: folder.to_owned(),
        app: None,
    })
}

pub(super) async fn serve_on_a_thread(start: Start, patience: Patience) -> io::Result<()> {
    let (ready, started) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(process::serve(start, patience, || {
                let _ = ready.send(());
            }))
            .unwrap();
    });
    started.await.map_err(io::Error::other)
}

async fn next(link: &mut WorkerLink) -> (u64, Value) {
    let line = tokio::time::timeout(Duration::from_secs(20), link.lines.recv()).await;
    match line.unwrap().unwrap() {
        FromProgram::Line(number, value) => (number, value),
        FromProgram::Skipped(number) => (number, Value::Null),
        FromProgram::Ended(code) => (0, json!({"ended":code})),
    }
}

fn line(value: Value) -> Vec<u8> {
    format!("{value}\n").into_bytes()
}

fn session() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[tokio::test]
async fn the_next_host_goes_on_where_the_last_one_ended() {
    let folder = tempfile::tempdir().unwrap();
    let (runtime, id) = (folder.path(), session());
    let Some(program) = program(runtime) else { return };
    let mut host = launch(runtime, &id, program).await.unwrap();
    let (first, started) = next(&mut host).await;
    host.sender.commit(Commit {
        through: first,
        busy: true,
        snapshot: b"one".to_vec(),
        input: line(json!({"count":3,"noise":true})),
    });
    assert_eq!(next(&mut host).await, (2, json!({"n":1,"pad":""})));
    // Read, but not part of what was kept.
    assert_eq!(next(&mut host).await.0, 3);
    abandon(&id);
    drop(host);
    tokio::time::sleep(Duration::from_millis(200)).await;

    let record = surviving(runtime).pop().unwrap();
    assert_eq!(record.session_id, id);
    assert_eq!(json!(record.program_pid), started["started"]);
    let next_host = attach(runtime, &id).await.unwrap().unwrap();
    assert_eq!((next_host.through, next_host.snapshot.as_slice()), (1, &b"one"[..]));
    let mut host = next_host.link;
    for number in 2..=4 {
        assert_eq!(next(&mut host).await, (number, json!({"n":number - 1,"pad":""})));
    }
    assert_eq!(next(&mut host).await, (5, Value::Null));
    host.sender.commit(Commit {
        through: 5,
        snapshot: b"two".to_vec(),
        input: line(json!({"echo":"hello"})),
        ..Commit::default()
    });
    assert_eq!(next(&mut host).await, (6, json!({"echo":"hello"})));
    // It ends normally, and nothing is left to be found.
    host.sender.close_input();
    assert_eq!(next(&mut host).await.1, json!({"closed":true}));
    assert_eq!(next(&mut host).await.1, json!({"ended":0}));
    drop(host);
    for _ in 0..100 {
        if surviving(runtime).is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the record was left behind");
}

#[tokio::test]
async fn what_a_program_says_while_nobody_listens_is_complete() {
    let folder = tempfile::tempdir().unwrap();
    let (runtime, id) = (folder.path(), session());
    let Some(program) = program(runtime) else { return };
    let mut host = launch(runtime, &id, program).await.unwrap();
    next(&mut host).await;
    // More than the Worker holds, so the program has to wait for a Host.
    host.sender.commit(Commit {
        through: 1,
        input: line(json!({"count":1500,"pad":64 * 1024,"exit":3})),
        ..Commit::default()
    });
    abandon(&id);
    drop(host);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let mut host = attach(runtime, &id).await.unwrap().unwrap().link;
    for number in 1..=1500u64 {
        let (at, said) = next(&mut host).await;
        assert_eq!((at, said["n"].as_u64()), (number + 1, Some(number)));
        if number % 100 == 0 {
            host.sender.commit(Commit {
                through: at,
                ..Commit::default()
            });
        }
    }
    assert_eq!(next(&mut host).await.1, json!({"last":true}));
    assert_eq!(next(&mut host).await.1, json!({"ended":3}));
}

#[tokio::test]
async fn only_the_newest_host_speaks_and_a_stranger_never_does() {
    let folder = tempfile::tempdir().unwrap();
    let (runtime, id) = (folder.path(), session());
    let Some(program) = program(runtime) else { return };
    let mut old = launch(runtime, &id, program).await.unwrap();
    next(&mut old).await;
    let path = record_path(runtime, &id);
    let genuine = std::fs::read(&path).unwrap();
    let mut forged: Value = serde_json::from_slice(&genuine).unwrap();
    forged["token"] = json!(uuid::Uuid::new_v4().to_string());
    std::fs::write(&path, forged.to_string()).unwrap();
    assert!(attach(runtime, &id).await.is_err());
    std::fs::write(&path, genuine).unwrap();
    let mut new = attach(runtime, &id).await.unwrap().unwrap().link;
    assert_eq!(next(&mut new).await.0, 1);
    assert_eq!(next(&mut old).await.1, json!({"ended":null}));
    old.sender.write(line(json!({"echo":"old"})));
    drop(old);
    new.sender.write(line(json!({"echo":"new"})));
    assert_eq!(next(&mut new).await.1, json!({"echo":"new"}));
}

#[tokio::test]
async fn a_program_nobody_comes_back_to_ends_but_not_while_it_works() {
    let folder = tempfile::tempdir().unwrap();
    let runtime = folder.path();
    let patience = Patience {
        idle: Duration::from_millis(700),
        busy: Duration::from_secs(60),
        closing: Duration::from_secs(10),
    };
    let mut ids = Vec::new();
    for busy in [false, true] {
        let id = session();
        let Some(program) = program(runtime) else { return };
        let start = Start {
            runtime_dir: runtime.to_owned(),
            session_id: id.clone(),
            program,
        };
        serve_on_a_thread(start, patience).await.unwrap();
        let mut host = attach(runtime, &id).await.unwrap().unwrap().link;
        next(&mut host).await;
        host.sender.commit(Commit {
            through: 1,
            busy,
            ..Commit::default()
        });
        abandon(&id);
    drop(host);
        ids.push(id);
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    let left: Vec<_> = surviving(runtime).into_iter().map(|r| r.session_id).collect();
    assert_eq!(left, [ids[1].clone()]);
    drop(attach(runtime, &ids[1]).await.unwrap());
}
