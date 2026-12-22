//! Runs a program with a time limit and stops it along with its children (Verus starts Z3).

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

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
    let stdout = stdout.join().expect("the reader does not panic")?;
    let stderr = stderr.join().expect("the reader does not panic")?;
    Ok(status.map(|e| Output {
        code: e.code(),
        stdout,
        stderr,
    }))
}

fn read(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<std::io::Result<String>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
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
}
