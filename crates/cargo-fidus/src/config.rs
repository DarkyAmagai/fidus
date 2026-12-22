//! `fidus.toml`: qué contratos hay, a dónde va lo que se genera y con qué Verus se demuestra.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::contrato::{Contrato, Pieza, nombre_valido};
use crate::proyecto::Proyecto;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archivo {
    verus: String,
    contrato: Vec<Seccion>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seccion {
    ruta: PathBuf,
    salida: PathBuf,
    /// Qué variante de cada pieza se compila. Las demás también tienen que quedar demostradas.
    #[serde(default)]
    elige: BTreeMap<String, String>,
}

pub struct Config {
    /// La única versión de Verus que se acepta: es parte de aquello en lo que se confía.
    pub verus: String,
    /// La carpeta de `fidus.toml`; las rutas de adentro parten de ahí.
    pub raiz: PathBuf,
    pub proyectos: Vec<Proyecto>,
}

/// `[contrato::]pieza[.variante]`
pub struct Blanco<'a> {
    pub proyecto: &'a Proyecto,
    pub pieza: &'a Pieza,
    pub variante: String,
}

impl Config {
    pub fn leer(ruta: &Path) -> Result<Self> {
        let texto = std::fs::read_to_string(ruta)
            .with_context(|| format!("no pude leer {}", ruta.display()))?;
        let archivo: Archivo =
            toml::from_str(&texto).with_context(|| format!("en {}", ruta.display()))?;
        let raiz = match ruta.parent() {
            Some(p) if p != Path::new("") => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let mut proyectos: Vec<Proyecto> = Vec::new();
        for seccion in archivo.contrato {
            let contrato = Contrato::leer(&raiz.join(&seccion.ruta))?;
            for (pieza, variante) in &seccion.elige {
                contrato.pieza(pieza)?;
                ensure!(
                    nombre_valido(variante),
                    "`{variante}` no sirve como nombre de variante"
                );
            }
            ensure!(
                proyectos.iter().all(|p| p.nombre() != contrato.nombre()),
                "hay dos contratos que se llaman `{}`",
                contrato.nombre()
            );
            proyectos.push(Proyecto {
                contrato,
                salida: raiz.join(seccion.salida),
                elige: seccion.elige,
            });
        }
        ensure!(!proyectos.is_empty(), "fidus.toml no tiene contratos");
        Ok(Self {
            verus: archivo.verus,
            raiz,
            proyectos,
        })
    }

    pub fn blanco(&self, texto: &str) -> Result<Blanco<'_>> {
        let (contrato, resto) = match texto.split_once("::") {
            Some((c, r)) => (Some(c), r),
            None => (None, texto),
        };
        let (pieza, variante) = resto.split_once('.').unwrap_or((resto, ""));
        ensure!(
            variante.is_empty() || nombre_valido(variante),
            "`{variante}` no sirve como nombre de variante"
        );
        let hallados: Vec<Blanco> = self
            .proyectos
            .iter()
            .filter(|p| contrato.is_none_or(|c| c == p.nombre()))
            .filter_map(|proyecto| {
                let pieza = proyecto.contrato.pieza(pieza).ok()?;
                Some(Blanco {
                    proyecto,
                    pieza,
                    variante: variante.to_string(),
                })
            })
            .collect();
        match <[Blanco; 1]>::try_from(hallados) {
            Ok([blanco]) => Ok(blanco),
            Err(v) if v.is_empty() => {
                let hay: Vec<String> = self
                    .proyectos
                    .iter()
                    .flat_map(|p| {
                        p.contrato
                            .piezas
                            .iter()
                            .map(|z| format!("{}::{}", p.nombre(), z.nombre))
                    })
                    .collect();
                bail!("no existe la pieza `{texto}`; hay: {}", hay.join(", "))
            }
            Err(_) => {
                bail!("`{pieza}` está en más de un contrato; escribe `contrato::{pieza}`")
            }
        }
    }
}
