//! Escribir, verificar, corregir, y repetir hasta que pase o haya un motivo claro para parar.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::json;

use crate::contrato::{Contrato, Pieza};
use crate::proceso;
use crate::propuesta::{Propuesta, Respuesta};
use crate::proyecto::{Proyecto, Seleccion};
use crate::verus::{Veredicto, Verus};

const GUIA: &str = include_str!("../guia.md");
/// Tantas veces seguidas con los mismos errores se toma como que ya no avanza.
const SIN_AVANCE: u32 = 3;

pub struct Opciones<'a> {
    /// Cómo se anota en la bitácora: la pieza y su variante.
    pub nombre: &'a str,
    pub ia: &'a str,
    pub nota: Option<&'a str>,
    pub maximo: u32,
    pub limite_ia: Duration,
    pub bitacora: &'a Path,
}

#[derive(Debug, Serialize)]
#[serde(tag = "fin", rename_all = "snake_case")]
pub enum Fin {
    Demostrado { intentos: u32, propuesta: Propuesta },
    Rendido { intentos: u32, motivo: String },
}

struct Anterior {
    propuesta: String,
    respuesta: String,
}

pub fn correr(
    proyecto: &Proyecto,
    verus: &Verus,
    pieza: &Pieza,
    sel: &Seleccion,
    opciones: &Opciones,
) -> Result<Fin> {
    let contrato = &proyecto.contrato;
    let mut bitacora = abrir(opciones.bitacora)?;
    let mut anterior: Option<Anterior> = None;
    let mut iguales = 0;

    for intento in 1..=opciones.maximo {
        let rendido = |motivo: String| Fin::Rendido {
            intentos: intento,
            motivo,
        };
        let pedido = redactar(contrato, pieza, sel, opciones.nota, anterior.as_ref());
        let mut comando = Command::new("sh");
        comando
            .args(["-c", opciones.ia])
            .env("FIDUS_INTENTO", intento.to_string());
        let Some(salida) = proceso::correr(comando, &pedido, opciones.limite_ia)? else {
            return Ok(rendido("la IA no respondió a tiempo".into()));
        };
        if salida.codigo != Some(0) {
            return Ok(rendido(format!(
                "el comando de la IA falló: {}",
                salida.stderr.trim()
            )));
        }

        let inicio = Instant::now();
        let (texto, respuesta, demostrada) = match Propuesta::leer(&salida.stdout) {
            Err(e) => (
                salida.stdout,
                json!({"resultado": "formato", "errores": [e.to_string()]}),
                None,
            ),
            Ok(Respuesta::SeRinde(motivo)) => {
                anotar(
                    &mut bitacora,
                    contrato,
                    opciones.nombre,
                    intento,
                    "",
                    &json!({"resultado": "se_rinde", "motivo": motivo}),
                    0,
                )?;
                return Ok(rendido(format!("la IA se rindió: {motivo}")));
            }
            Ok(Respuesta::Propuesta(p)) => {
                let veredicto = proyecto.evaluar(verus, pieza, &p, sel)?;
                let demostrada = matches!(veredicto, Veredicto::Demostrado { .. });
                (
                    p.escribir(),
                    serde_json::to_value(veredicto)?,
                    demostrada.then_some(p),
                )
            }
        };
        let ms = inicio.elapsed().as_millis();
        anotar(
            &mut bitacora,
            contrato,
            opciones.nombre,
            intento,
            &texto,
            &respuesta,
            ms,
        )?;
        eprintln!(
            "intento {intento}: {} ({ms} ms)",
            respuesta["resultado"].as_str().unwrap_or("?")
        );
        if let Some(p) = demostrada {
            return Ok(Fin::Demostrado {
                intentos: intento,
                propuesta: p,
            });
        }

        let respuesta = serde_json::to_string_pretty(&respuesta)?;
        if let Some(a) = &anterior {
            if a.propuesta == texto {
                return Ok(rendido(
                    "la IA repitió exactamente la misma propuesta".into(),
                ));
            }
            iguales = if a.respuesta == respuesta {
                iguales + 1
            } else {
                0
            };
            if iguales + 1 >= SIN_AVANCE {
                return Ok(rendido(format!(
                    "{SIN_AVANCE} intentos seguidos con los mismos errores:\n{respuesta}"
                )));
            }
        }
        anterior = Some(Anterior {
            propuesta: texto,
            respuesta,
        });
    }
    let ultimo = anterior.map(|a| a.respuesta).unwrap_or_default();
    Ok(Fin::Rendido {
        intentos: opciones.maximo,
        motivo: format!("se acabaron los intentos; lo último que falló:\n{ultimo}"),
    })
}

/// Lo que recibe la IA: la guía, el contrato y, si ya hubo un intento, qué falló.
pub fn pedido(contrato: &Contrato, pieza: &Pieza, sel: &Seleccion, nota: Option<&str>) -> String {
    redactar(contrato, pieza, sel, nota, None)
}

fn redactar(
    contrato: &Contrato,
    pieza: &Pieza,
    sel: &Seleccion,
    nota: Option<&str>,
    anterior: Option<&Anterior>,
) -> String {
    let mut texto = GUIA.to_string();
    texto += "\n## Contrato (no lo puedes cambiar)\n\n```rust\n";
    texto += &contrato.preambulo;
    for otra in contrato
        .piezas
        .iter()
        .take_while(|p| p.nombre != pieza.nombre)
    {
        if sel.contains_key(otra.nombre.as_str()) {
            texto += "\n// Ya demostrada, la puedes llamar:\n";
            texto += &contrato.enunciado(otra);
        }
    }
    texto += &format!("```\n\n## Lo que te toca: `{}`\n\n```rust\n", pieza.nombre);
    texto += &contrato.enunciado(pieza);
    texto += "```\n";
    if let Some(nota) = nota {
        texto += &format!("\n## Además\n\n{nota}\n");
    }
    if let Some(a) = anterior {
        texto += "\n## Tu intento anterior\n\n```\n";
        texto += &a.propuesta;
        texto += "```\n\n## Por qué no pasó\n\n```json\n";
        texto += &a.respuesta;
        texto += "\n```\n";
    }
    texto
}

fn abrir(ruta: &Path) -> Result<File> {
    if let Some(carpeta) = ruta.parent() {
        std::fs::create_dir_all(carpeta)?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(ruta)
        .with_context(|| format!("no pude abrir la bitácora {}", ruta.display()))
}

fn anotar(
    bitacora: &mut File,
    contrato: &Contrato,
    nombre: &str,
    intento: u32,
    propuesta: &str,
    respuesta: &serde_json::Value,
    ms: u128,
) -> Result<()> {
    let linea = json!({
        "contrato": contrato.huella,
        "pieza": nombre,
        "intento": intento,
        "ms_verificar": u64::try_from(ms)?,
        "propuesta": propuesta,
        "respuesta": respuesta,
    });
    writeln!(bitacora, "{linea}")?;
    Ok(())
}
