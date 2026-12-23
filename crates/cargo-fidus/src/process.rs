//! Runs a program with a time limit and stops it along with its children (Verus starts Z3).

use std::io::{ErrorKind, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

/// How long to wait for the last of the output once the program is done. It is already in the pipe;
/// only a process that left the group, such as a daemon, can hold the pipe open for longer.
const DRAIN: Duration = Duration::from_secs(2);

pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// True if a pipe stayed open past the drain limit, so the output may be cut off.
    pub incomplete: bool,
}

/// `None` if it ran out of time.
pub fn run(command: Command, input: &str, timeout: Duration) -> Result<Option<Output>> {
    run_with_drain(command, input, timeout, DRAIN)
}

fn run_with_drain(
    mut command: Command,
    input: &str,
    timeout: Duration,
    drain: Duration,
) -> Result<Option<Output>> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("could not run `{name}`"))?;
    let group = Pid::from_raw(child.id().try_into()?);

    let mut stdin = child.stdin.take().context("no stdin")?;
    let input = input.to_string();
    // If the program does not read its input, writing it fails; that is not our error.
    thread::spawn(move || drop(stdin.write_all(input.as_bytes())));
    let stdout = read(child.stdout.take().context("no stdout")?);
    let stderr = read(child.stderr.take().context("no stderr")?);

    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        if start.elapsed() >= timeout {
            break None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    // Even when it finished by itself, so no child is left holding the pipes open.
    let _ = killpg(group, Signal::SIGKILL);
    child.wait()?;
    let Some(status) = status else {
        return Ok(None);
    };
    let (stdout, stderr) = thread::scope(|s| {
        let out = s.spawn(move || collect(&stdout, drain));
        let err = s.spawn(move || collect(&stderr, drain));
        (
            out.join().expect("the collector does not panic"),
            err.join().expect("the collector does not panic"),
        )
    });
    let (stdout, out_cut) = stdout?;
    let (stderr, err_cut) = stderr?;
    Ok(Some(Output {
        code: status.code(),
        stdout,
        stderr,
        incomplete: out_cut || err_cut,
    }))
}

/// The channel closes when the pipe does.
fn read(mut pipe: impl Read + Send + 'static) -> Receiver<std::io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let chunk = match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => Ok(buffer[..n].to_vec()),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => Err(e),
            };
            let failed = chunk.is_err();
            if sender.send(chunk).is_err() || failed {
                break;
            }
        }
    });
    receiver
}

/// Drains everything already queued without cutting it off, then waits up to `drain` for EOF.
/// Returns `(text, incomplete)`.
fn collect(chunks: &Receiver<std::io::Result<Vec<u8>>>, drain: Duration) -> Result<(String, bool)> {
    let mut bytes = Vec::new();
    let mut deadline: Option<Instant> = None;
    let incomplete = loop {
        match chunks.try_recv() {
            Ok(chunk) => {
                bytes.extend(chunk?);
                continue;
            }
            Err(TryRecvError::Disconnected) => break false,
            Err(TryRecvError::Empty) => {}
        }
        let end = *deadline.get_or_insert_with(|| Instant::now() + drain);
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break true;
        }
        match chunks.recv_timeout(left) {
            Ok(chunk) => bytes.extend(chunk?),
            Err(RecvTimeoutError::Disconnected) => break false,
            Err(RecvTimeoutError::Timeout) => break true,
        }
    };
    Ok((String::from_utf8_lossy(&bytes).into_owned(), incomplete))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", script]);
        c
    }

    #[test]
    fn passes_the_input_and_returns_the_output() {
        let s = run(
            sh("cat; echo bad >&2; exit 3"),
            "hello",
            Duration::from_secs(5),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (s.code, s.stdout.as_str(), s.stderr.as_str(), s.incomplete),
            (Some(3), "hello", "bad\n", false)
        );
    }

    #[test]
    fn kills_grandchildren_that_never_finish() {
        let start = Instant::now();
        assert!(
            run(sh("sleep 60 & sleep 60"), "", Duration::from_millis(200))
                .unwrap()
                .is_none()
        );
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    /// A daemon leaves the group, so it cannot be killed with it, and keeps the pipes open.
    const DAEMON: &str = "set -m; sleep 20 & echo answer; echo note >&2";

    fn bash(script: &str) -> Command {
        let mut c = Command::new("bash");
        c.args(["-c", script]);
        c
    }

    #[test]
    fn does_not_wait_for_a_daemon_that_keeps_the_pipes_open() {
        let start = Instant::now();
        let s = run(bash(DAEMON), "", Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert_eq!(
            (s.code, s.stdout.as_str(), s.stderr.as_str(), s.incomplete),
            (Some(0), "answer\n", "note\n", true)
        );

        let script = format!("{DAEMON}; sleep 60");
        let late = run(bash(&script), "", Duration::from_millis(500)).unwrap();
        assert!(late.is_none());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn returns_a_long_output_whole() {
        let s = run(sh("seq 200000"), "", Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert!(!s.incomplete);
        assert!(s.stdout.ends_with("\n200000\n"));
        assert_eq!(s.stdout.lines().count(), 200_000);
    }

    #[test]
    fn drains_queued_chunks_without_truncating_even_with_zero_margin() {
        let (tx, rx) = mpsc::channel();
        for i in 0..100 {
            tx.send(Ok(format!("{i}\n").into_bytes())).unwrap();
        }
        drop(tx);
        let (text, incomplete) = collect(&rx, Duration::ZERO).unwrap();
        assert!(!incomplete);
        assert_eq!(text.lines().count(), 100);
        assert!(text.ends_with("99\n"));

        // If the pipe is still open after draining queued chunks, it says so instead of hiding it.
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(b"part".to_vec())).unwrap();
        let (text, incomplete) = collect(&rx, Duration::ZERO).unwrap();
        assert_eq!((text.as_str(), incomplete), ("part", true));
        drop(tx);
    }
}
