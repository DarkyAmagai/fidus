//! Pone a prueba el contrato en vez del código. Verus dice si el código cumple lo que el contrato
//! pide; esto ayuda a ver si el contrato pide lo suficiente.

use anyhow::Result;
use serde::Serialize;

use crate::cache::Cache;
use crate::contrato::Pieza;
use crate::mutantes::{self, Mutante};
use crate::paralelo::repartir;
use crate::propuesta::Propuesta;
use crate::proyecto::{Proyecto, Seleccion};
use crate::verus::{Falla, Veredicto, Verus};

#[derive(Debug, Default, Serialize)]
pub struct Examen {
    pub pieza: String,
    pub defecto: Option<Defecto>,
    /// Cuerpos que no hacen nada y aun así cumplen.
    pub flojos: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mutantes: Option<Mutantes>,
}

/// Por qué un contrato no sirve, sin importar qué código se le ponga.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Defecto {
    /// Verus no lo puede leer.
    NoCompila(Vec<Falla>),
    /// Ningún dato cumple el `requires`, así que cualquier código quedaría demostrado.
    Contradictorio,
}

#[derive(Debug, Default, Serialize)]
pub struct Mutantes {
    pub rechazados: usize,
    /// No eran Rust válido o no se decidieron a tiempo: no cuentan ni a favor ni en contra.
    pub sin_contar: usize,
    pub vivos: Vec<String>,
}

pub struct Mesa<'a> {
    pub proyecto: &'a Proyecto,
    pub verus: &'a Verus,
    pub cache: &'a Cache,
    pub hilos: usize,
}

const FLOJOS: &[&str] = &[
    "",
    "0",
    "false",
    "true",
    "None",
    "Some(0)",
    "Vec::new()",
    "String::new()",
];

impl Mesa<'_> {
    pub fn examinar(&self, pieza: &Pieza, sel: &Seleccion, maximo: usize) -> Result<Examen> {
        let mut examen = Examen {
            pieza: pieza.nombre.clone(),
            ..Examen::default()
        };
        examen.defecto = self.defecto(pieza, sel)?;
        if examen.defecto.is_some() {
            return Ok(examen);
        }
        let mut flojos: Vec<String> = FLOJOS.iter().map(|f| f.to_string()).collect();
        for p in pieza.parametros() {
            flojos.push(p.clone());
            flojos.push(format!("*{p}"));
        }
        let pasan = repartir(&flojos, self.hilos, |f| self.pasa(pieza, sel, f))?;
        examen.flojos = flojos
            .into_iter()
            .zip(pasan)
            .filter(|(_, pasa)| *pasa)
            .map(|(f, _)| if f.is_empty() { "(nada)".into() } else { f })
            .collect();
        if let Some(propuesta) = sel.get(pieza.nombre.as_str())
            && maximo > 0
        {
            examen.mutantes = Some(self.mutar(pieza, propuesta, sel, maximo)?);
        }
        Ok(examen)
    }

    /// `unreached` sirve para cualquier tipo y exige `false`. Entonces, si no compila, el problema
    /// es del contrato; y si pasa, es que el `requires` no se puede cumplir.
    pub fn defecto(&self, pieza: &Pieza, sel: &Seleccion) -> Result<Option<Defecto>> {
        Ok(
            match self.probar(pieza, sel, "vstd::pervasive::unreached()")? {
                Veredicto::Demostrado { .. } => Some(Defecto::Contradictorio),
                Veredicto::Rechazado {
                    compila: false,
                    errores,
                } => Some(Defecto::NoCompila(errores)),
                _ => None,
            },
        )
    }

    fn pasa(&self, pieza: &Pieza, sel: &Seleccion, cuerpo: &str) -> Result<bool> {
        Ok(matches!(
            self.probar(pieza, sel, cuerpo)?,
            Veredicto::Demostrado { .. }
        ))
    }

    fn probar(&self, pieza: &Pieza, sel: &Seleccion, cuerpo: &str) -> Result<Veredicto> {
        let propuesta = Propuesta {
            auxiliares: String::new(),
            cuerpo: cuerpo.to_string(),
        };
        let armado = self.proyecto.armar_para(pieza, &propuesta, sel);
        Ok(self.cache.verificar(self.verus, &armado)?.0)
    }

    fn mutar(
        &self,
        pieza: &Pieza,
        propuesta: &Propuesta,
        sel: &Seleccion,
        maximo: usize,
    ) -> Result<Mutantes> {
        let todos = mutantes::mutar(propuesta)?;
        // Si son demasiados se toman salteados, siempre los mismos, a lo largo de todo el código.
        let paso = todos.len().div_ceil(maximo).max(1);
        let elegidos: Vec<&Mutante> = todos.iter().step_by(paso).collect();
        let veredictos = repartir(&elegidos, self.hilos, |m| {
            let armado = self.proyecto.armar_para(pieza, &m.propuesta, sel);
            Ok(self.cache.verificar(self.verus, &armado)?.0)
        })?;
        let mut cuenta = Mutantes::default();
        for (m, v) in elegidos.iter().zip(veredictos) {
            match v {
                Veredicto::Demostrado { .. } => {
                    cuenta.vivos.push(format!("{}: {}", m.donde, m.cambio));
                }
                Veredicto::Rechazado { compila: true, .. } => cuenta.rechazados += 1,
                _ => cuenta.sin_contar += 1,
            }
        }
        Ok(cuenta)
    }
}
