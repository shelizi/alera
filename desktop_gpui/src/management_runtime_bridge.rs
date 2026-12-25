//! Persistent, bounded pipe to the desktop App-authenticated management CLI.
//! All requests run off the UI thread. Never automatically retry mutations.
use alera_core::child_process::windowless_command;
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Stdio},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

const MAX_FRAME: usize = 2 * 1024 * 1024;
#[derive(Clone)]
pub struct ManagementRelay {
    executable: PathBuf,
    runtime_dir: PathBuf,
    process: Arc<Mutex<Option<RelayProcess>>>,
}
struct RelayProcess {
    child: Child,
    stdin: ChildStdin,
    responses: mpsc::Receiver<io::Result<Value>>,
    next: u64,
}
impl Drop for RelayProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn read_frame(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut bytes = Vec::new();
    let read = reader
        .take((MAX_FRAME + 1) as u64)
        .read_until(b'\n', &mut bytes)?;
    if read == 0 {
        return Ok(None);
    }
    if bytes.len() > MAX_FRAME || bytes.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid management response frame",
        ));
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(io::Error::other)
}
fn response_value(response: Value, id: u64) -> io::Result<Value> {
    if response["id"].as_u64() != Some(id) || response.get("error").is_some() {
        return Err(io::Error::other(
            "Management request failed or outcome unknown; refresh before retrying",
        ));
    }
    response
        .get("result")
        .filter(|v| v.is_object())
        .cloned()
        .ok_or_else(|| io::Error::other("Missing management response"))
}
impl RelayProcess {
    fn spawn(executable: &Path, runtime_dir: &Path) -> io::Result<Self> {
        let mut child = windowless_command(executable)
            .arg("native-management-bridge")
            .arg("--runtime-dir")
            .arg(runtime_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Management CLI pipes unavailable"));
        };
        let (tx, responses) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                match read_frame(&mut reader) {
                    Ok(Some(value)) => {
                        if tx.send(Ok(value)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let _ = tx.send(Err(error));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            responses,
            next: 1,
        })
    }
    fn request(&mut self, method: &str, payload: &Value) -> io::Result<Value> {
        let id = self.next;
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Management request ID exhausted"))?;
        let mut frame = serde_json::to_vec(&json!({"id":id,"method":method,"payload":payload}))
            .map_err(io::Error::other)?;
        if frame.len() > 1024 * 1024 {
            return Err(io::Error::other("Management request exceeded limit"));
        }
        frame.push(b'\n');
        self.stdin.write_all(&frame)?;
        self.stdin.flush()?;
        let timeout = match method {
            "actionDecision" => Duration::from_secs(190),
            "usageProfiles" => Duration::from_secs(100),
            "startRoomWorker" => Duration::from_secs(70),
            _ => Duration::from_secs(20),
        };
        let response = self
            .responses
            .recv_timeout(timeout)
            .map_err(|_| io::Error::other("Management relay disconnected or timed out"))??;
        response_value(response, id)
    }
}
impl ManagementRelay {
    pub fn new(executable: PathBuf, runtime_dir: PathBuf) -> Self {
        Self {
            executable,
            runtime_dir,
            process: Arc::new(Mutex::new(None)),
        }
    }
    pub fn matches(&self, executable: &Path, runtime_dir: &Path) -> bool {
        self.executable == executable && self.runtime_dir == runtime_dir
    }
    pub fn request(&self, method: &str, payload: Value) -> io::Result<Value> {
        let mut guard = self
            .process
            .lock()
            .map_err(|_| io::Error::other("Management relay lock failed"))?;
        if guard.is_none() {
            *guard = Some(RelayProcess::spawn(&self.executable, &self.runtime_dir)?);
        }
        let result = guard
            .as_mut()
            .expect("relay present")
            .request(method, &payload);
        if result.is_err() {
            guard.take();
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn management_relay_frames_are_bounded_and_exact() {
        let mut reader = io::Cursor::new(b"{\"id\":1,\"result\":{}}\n".to_vec());
        let response = read_frame(&mut reader).unwrap().unwrap();
        assert_eq!(response_value(response.clone(), 1).unwrap(), json!({}));
        assert!(response_value(response, 2).is_err());
        assert!(response_value(json!({"id":1,"error":"unknown"}), 1).is_err());
        assert!(read_frame(&mut io::Cursor::new(b"{}")).is_err());
        assert!(read_frame(&mut io::Cursor::new(vec![b'a'; MAX_FRAME + 1])).is_err());
    }
}
