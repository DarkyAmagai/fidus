//! Corre Verus sobre el archivo armado y traduce su respuesta a algo que una IA pueda usar.

use std::ffi::OsStr;
use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::contrato::Armado;
use crate::proceso::{self, Salida};
use crate::propuesta::Trampa;

#[derive(Debug, Serialize)]
#[serde(tag = "resultado", rename_all = "snake_case")]
pub enum Veredicto {
    /// Verus demostró todo, sin suposiciones.
    Demostrado { funciones: u64 },
    /// El código no cumple, no compila, o la prueba está incompleta.
    Rechazado {
        /// `true` si es Rust válido y lo que falla es la demostración.
        compila: bool,
        errores: Vec<Falla>,
    },
    /// La propuesta usa algo que permitiría saltarse la prueba. No se llegó a correr Verus.
    Trampa { errores: Vec<Trampa> },
    /// Verus no acabó a tiempo.
    SinTiempo { segundos: u64 },
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Falla {
    pub mensaje: String,
    pub lugares: Vec<Lugar>,
    /// La condición que falló, partida: ✔ lo que sí se cumple, ✘ lo que no.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub partes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notas: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Lugar {
    /// "cuerpo:3", "auxiliares:1" o "contrato", que la IA no puede cambiar.
    pub donde: String,
    pub codigo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nota: Option<String>,
}

#[derive(Deserialize)]
struct Diagnostico {
    message: String,
    level: String,
    #[serde(default)]
    spans: Vec<Tramo>,
    #[serde(default)]
    children: Vec<Diagnostico>,
}

#[derive(Deserialize)]
struct Tramo {
    file_name: String,
    line_start: usize,
    label: Option<String>,
    #[serde(default)]
    text: Vec<Linea>,
}

#[derive(Deserialize)]
struct Linea {
    text: String,
}

/// El Verus con el que se trabaja y cuánto se le espera.
pub struct Verus {
    programa: PathBuf,
    pub version: String,
    limite: Duration,
}

const OPCIONES: &[&str] = &[
    "--crate-type=lib",
    "--no-cheating",
    "--expand-errors",
    "--output-json",
    "--error-format=json",
];

impl Verus {
    pub fn nuevo(limite: Duration) -> Result<Self> {
        let pedido = std::env::var_os("VERUS").unwrap_or_else(|| "verus".into());
        let programa = localizar(&pedido).with_context(|| {
            format!(
                "no encontré `{}`; ponlo en el PATH o su ruta en VERUS",
                pedido.display()
            )
        })?;
        let salida = Command::new(&programa)
            .arg("--version")
            .output()
            .with_context(|| format!("no pude correr `{}`", programa.display()))?;
        let version = String::from_utf8_lossy(&salida.stdout)
            .lines()
            .find_map(|l| l.trim().strip_prefix("Version: ").map(str::to_string))
            .with_context(|| {
                format!(
                    "`verus --version` no dijo su versión:\n{}",
                    String::from_utf8_lossy(&salida.stderr)
                )
            })?;
        Ok(Self {
            programa,
            version,
            limite,
        })
    }

    pub fn exigir(&self, version: &str) -> Result<()> {
        ensure!(
            self.version == version,
            "fidus.toml pide Verus {version} y aquí está el {}",
            self.version
        );
        Ok(())
    }

    /// Resume todo lo que decide un veredicto además del archivo: Verus con Z3 y vstd, byte por
    /// byte, las opciones y este mismo programa.
    pub fn huella(&self) -> Result<String> {
        let mut suma = Sha256::new();
        suma.update(OPCIONES.join("\0"));
        let carpeta = self.programa.parent().context("verus no tiene carpeta")?;
        let mut archivos: Vec<PathBuf> = std::fs::read_dir(carpeta)?
            .map(|a| a.map(|a| a.path()))
            .collect::<std::io::Result<_>>()?;
        archivos.retain(|a| a.is_file());
        archivos.push(std::env::current_exe()?);
        archivos.sort();
        for archivo in archivos {
            suma.update(archivo.as_os_str().as_encoded_bytes());
            suma.update([0]);
            let mut parte = Sha256::new();
            std::io::copy(&mut File::open(&archivo)?, &mut parte)?;
            suma.update(parte.finalize());
        }
        Ok(suma.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Verifica el archivo completo.
    pub fn verificar(&self, armado: &Armado) -> Result<Veredicto> {
        let carpeta = tempfile::tempdir()?;
        std::fs::write(carpeta.path().join("nucleo.rs"), &armado.texto)?;
        // `untrusted` en la raíz impide que algo de adentro se declare confiable.
        std::fs::write(
            carpeta.path().join("raiz.rs"),
            "#![cfg_attr(verus_keep_ghost, verus::untrusted)]\nmod nucleo;\n",
        )?;
        let mut comando = Command::new(&self.programa);
        comando
            .args(OPCIONES)
            .arg("raiz.rs")
            .current_dir(carpeta.path());
        let Some(Salida {
            codigo,
            stdout,
            stderr,
        }) = proceso::correr(comando, "", self.limite)?
        else {
            return Ok(Veredicto::SinTiempo {
                segundos: self.limite.as_secs(),
            });
        };

        let errores = leer_fallas(&stderr, armado);
        let informe: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_default();
        let resumen = &informe["verification-results"];
        let limpio = codigo == Some(0)
            && resumen["success"] == true
            && resumen["errors"] == 0
            && resumen["encountered-error"] == false
            && resumen["is-verifying-entire-crate"] == true;
        if !limpio {
            ensure!(
                !errores.is_empty(),
                "Verus falló sin explicar por qué:\n{stderr}\n{stdout}"
            );
            // Si contó errores de demostración, el código compiló y lo que falla es la prueba.
            let compila = resumen["errors"].as_u64().is_some_and(|n| n > 0);
            return Ok(Veredicto::Rechazado { compila, errores });
        }
        ensure!(
            errores.is_empty(),
            "Verus dijo que todo bien, pero también dio errores:\n{stderr}"
        );
        for pieza in &armado.piezas {
            ensure!(
                informe["func-details"]
                    .get(format!("raiz::nucleo::{pieza}"))
                    .is_some(),
                "Verus no revisó `{pieza}`"
            );
        }
        let funciones = resumen["verified"]
            .as_u64()
            .context("Verus no dijo cuántas verificó")?;
        Ok(Veredicto::Demostrado { funciones })
    }
}

fn localizar(pedido: &OsStr) -> Option<PathBuf> {
    let candidatos: Vec<PathBuf> = if Path::new(pedido).components().count() > 1 {
        vec![pedido.into()]
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|c| c.join(pedido))
            .collect()
    };
    // Se resuelven los enlaces para que la huella cubra la carpeta donde de verdad vive Verus.
    candidatos
        .into_iter()
        .filter(|c| c.is_file())
        .find_map(|c| c.canonicalize().ok())
}

fn leer_fallas(stderr: &str, armado: &Armado) -> Vec<Falla> {
    let mut fallas: Vec<Falla> = Vec::new();
    for d in stderr
        .lines()
        .filter_map(|l| serde_json::from_str::<Diagnostico>(l).ok())
    {
        if d.level == "note" && d.message.starts_with("diagnostics via expansion") {
            // Llega aparte, después del error que explica: dice qué parte sí y qué parte no.
            if let Some(falla) = fallas.last_mut() {
                falla.partes = d.message.lines().skip(1).map(str::to_string).collect();
                falla.partes.retain(|l| !l.trim().is_empty());
            }
        } else if d.level == "error" && !d.message.starts_with("aborting due to") {
            fallas.push(Falla {
                mensaje: d.message,
                lugares: d.spans.iter().map(|t| ubicar(t, armado)).collect(),
                partes: Vec::new(),
                notas: d
                    .children
                    .into_iter()
                    .map(|h| h.message)
                    .filter(|m| !m.is_empty())
                    .collect(),
            });
        }
    }
    fallas
}

fn ubicar(tramo: &Tramo, armado: &Armado) -> Lugar {
    let en = |rango: &Range<usize>| rango.contains(&tramo.line_start);
    let linea = |rango: &Range<usize>| tramo.line_start - rango.start + 1;
    let donde = if Path::new(&tramo.file_name) != Path::new("nucleo.rs") {
        "biblioteca".to_string()
    } else if en(&armado.cuerpo) {
        format!("cuerpo:{}", linea(&armado.cuerpo))
    } else if en(&armado.auxiliares) {
        format!("auxiliares:{}", linea(&armado.auxiliares))
    } else {
        "contrato".to_string()
    };
    let codigo: Vec<&str> = tramo.text.iter().take(6).map(|l| l.text.trim()).collect();
    Lugar {
        donde,
        codigo: codigo.join("\n"),
        nota: tramo.label.clone(),
    }
}
