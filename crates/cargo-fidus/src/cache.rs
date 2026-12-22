//! Memoria de lo que ya se demostró en esta máquina, para no repetirlo mientras se trabaja.
//!
//! La clave resume todo lo que decide el resultado, así que un acierto dice lo mismo que diría
//! Verus. Lo que no puede es defenderse de alguien que escriba en la carpeta: por eso `generar`
//! y `comprobar` nunca la leen.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::contrato::{Armado, huella};
use crate::verus::{Veredicto, Verus};

pub struct Cache {
    carpeta: PathBuf,
    base: String,
}

impl Cache {
    pub fn abrir(raiz: &Path, verus: &Verus) -> Result<Self> {
        let carpeta = raiz.join("target/fidus");
        std::fs::create_dir_all(&carpeta)
            .with_context(|| format!("no pude crear {}", carpeta.display()))?;
        Ok(Self {
            carpeta,
            base: verus.huella()?,
        })
    }

    /// Solo recuerda éxitos: un rechazo o un tiempo agotado siempre se vuelve a intentar.
    pub fn verificar(&self, verus: &Verus, armado: &Armado) -> Result<(Veredicto, bool)> {
        let clave = huella(&format!("{}\0{}", self.base, armado.texto));
        let ruta = self.carpeta.join(&clave);
        if let Some(funciones) = std::fs::read_to_string(&ruta)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return Ok((Veredicto::Demostrado { funciones }, true));
        }
        let veredicto = verus.verificar(armado)?;
        if let Veredicto::Demostrado { funciones } = veredicto {
            // Escribir aparte y renombrar evita dejar una entrada a medias.
            let temporal = tempfile::NamedTempFile::new_in(&self.carpeta)?;
            std::fs::write(temporal.path(), funciones.to_string())?;
            temporal.persist(&ruta)?;
        }
        Ok((veredicto, false))
    }
}
