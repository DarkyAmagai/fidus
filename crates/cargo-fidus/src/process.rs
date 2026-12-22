//! Runs a program with a time limit and stops it along with its children (Verus starts Z3).

use std::io::{ErrorKind, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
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
}

/// `None` if it ran out of time.
pub fn run(mut command: Command, input: &str, timeout: Duration) -> Result<Option<Output>> {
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
    Ok(Some(Output {
        code: status.code(),
        stdout: collect(&stdout)?,
        stderr: collect(&stderr)?,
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

fn collect(chunks: &Receiver<std::io::Result<Vec<u8>>>) -> Result<String> {
    let deadline = Instant::now() + DRAIN;
    let mut bytes = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match chunks.recv_timeout(left) {
            Ok(chunk) => bytes.extend(chunk?),
            Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout) => break,
        }
        if left.is_zero() {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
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
            (s.code, s.stdout.as_str(), s.stderr.as_str()),
            (Some(3), "hello", "bad\n")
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
    const DAEMON: &str =
        "perl -MPOSIX -e 'exit if fork; POSIX::setsid(); sleep 20'; echo answer; echo note >&2";

    #[test]
    fn does_not_wait_for_a_daemon_that_keeps_the_pipes_open() {
        let start = Instant::now();
        let s = run(sh(DAEMON), "", Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert_eq!(
            (s.code, s.stdout.as_str(), s.stderr.as_str()),
            (Some(0), "answer\n", "note\n")
        );

        let script = format!("{DAEMON}; sleep 60");
        let late = run(sh(&script), "", Duration::from_millis(500)).unwrap();
        assert!(late.is_none());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn returns_a_long_output_whole() {
        let s = run(sh("seq 200000"), "", Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert!(s.stdout.ends_with("\n200000\n"));
        assert_eq!(s.stdout.lines().count(), 200_000);
    }
}
