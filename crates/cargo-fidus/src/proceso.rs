//! Corre un programa con límite de tiempo y lo termina con todo y sus hijos (Verus abre Z3).

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

pub struct Salida {
    pub codigo: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// `None` si se acabó el tiempo.
pub fn correr(mut comando: Command, entrada: &str, limite: Duration) -> Result<Option<Salida>> {
    let nombre = comando.get_program().to_string_lossy().into_owned();
    let mut hijo = comando
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("no pude correr `{nombre}`"))?;
    let grupo = Pid::from_raw(hijo.id().try_into()?);

    let mut stdin = hijo.stdin.take().context("sin stdin")?;
    let entrada = entrada.to_string();
    // Si el programa no lee su entrada, escribirla falla; no es un error nuestro.
    thread::spawn(move || drop(stdin.write_all(entrada.as_bytes())));
    let stdout = leer(hijo.stdout.take().context("sin stdout")?);
    let stderr = leer(hijo.stderr.take().context("sin stderr")?);

    let inicio = Instant::now();
    let estado = loop {
        if let Some(estado) = hijo.try_wait()? {
            break Some(estado);
        }
        if inicio.elapsed() >= limite {
            break None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    // También cuando acabó solo: así no quedan hijos con las tuberías abiertas.
    let _ = killpg(grupo, Signal::SIGKILL);
    hijo.wait()?;
    let stdout = stdout.join().expect("el lector no entra en pánico")?;
    let stderr = stderr.join().expect("el lector no entra en pánico")?;
    Ok(estado.map(|e| Salida {
        codigo: e.code(),
        stdout,
        stderr,
    }))
}

fn leer(mut tuberia: impl Read + Send + 'static) -> thread::JoinHandle<std::io::Result<String>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        tuberia.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn sh(guion: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", guion]);
        c
    }

    #[test]
    fn pasa_la_entrada_y_devuelve_la_salida() {
        let s = correr(
            sh("cat; echo mal >&2; exit 3"),
            "hola",
            Duration::from_secs(5),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (s.codigo, s.stdout.as_str(), s.stderr.as_str()),
            (Some(3), "hola", "mal\n")
        );
    }

    #[test]
    fn corta_a_los_nietos_que_no_acaban() {
        let inicio = Instant::now();
        assert!(
            correr(sh("sleep 60 & sleep 60"), "", Duration::from_millis(200))
                .unwrap()
                .is_none()
        );
        assert!(inicio.elapsed() < Duration::from_secs(5));
    }
}
