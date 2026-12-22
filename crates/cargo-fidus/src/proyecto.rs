//! Un contrato con sus propuestas aceptadas, y el archivo final que se arma con ellas.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};

use crate::contrato::{Armado, Contrato, Pieza, nombre_valido};
use crate::propuesta::{Propuesta, Respuesta, palabras};
use crate::verus::{Veredicto, Verus};

pub struct Proyecto {
    pub contrato: Contrato,
    pub salida: PathBuf,
    pub elige: BTreeMap<String, String>,
}

/// De cada pieza, sus variantes. La que no tiene nombre es `""`.
pub type Aceptadas = BTreeMap<String, BTreeMap<String, Propuesta>>;

/// La propuesta que se usa de cada pieza.
pub type Seleccion<'a> = BTreeMap<&'a str, &'a Propuesta>;

pub fn etiqueta(pieza: &str, variante: &str) -> String {
    if variante.is_empty() {
        pieza.to_string()
    } else {
        format!("{pieza}.{variante}")
    }
}

impl Proyecto {
    pub fn nombre(&self) -> &str {
        self.contrato.nombre()
    }

    fn carpeta(&self) -> PathBuf {
        self.contrato.ruta.with_extension("aceptadas")
    }

    /// Lee las propuestas guardadas. Un archivo que no corresponde a ninguna pieza es un error:
    /// si se ignorara, alguien podría creer que está demostrado.
    pub fn aceptadas(&self) -> Result<Aceptadas> {
        let mut todas = Aceptadas::new();
        let carpeta = self.carpeta();
        if !carpeta.exists() {
            return Ok(todas);
        }
        for archivo in std::fs::read_dir(&carpeta)? {
            let ruta = archivo?.path();
            let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
            let conocido = nombre.strip_suffix(".txt").and_then(|n| {
                let (pieza, variante) = n.split_once('.').unwrap_or((n, ""));
                let sirve =
                    self.contrato.pieza(pieza).is_ok() && (n == pieza || nombre_valido(variante));
                sirve.then_some((pieza, variante))
            });
            let Some((pieza, variante)) = conocido else {
                bail!("{} no corresponde a ninguna pieza", ruta.display());
            };
            let texto = std::fs::read_to_string(&ruta)?;
            let Respuesta::Propuesta(p) =
                Propuesta::leer(&texto).with_context(|| format!("en {}", ruta.display()))?
            else {
                bail!("{} no es una propuesta", ruta.display());
            };
            todas
                .entry(pieza.to_string())
                .or_default()
                .insert(variante.to_string(), p);
        }
        Ok(todas)
    }

    pub fn elegida(&self, pieza: &str) -> &str {
        self.elige.get(pieza).map_or("", String::as_str)
    }

    /// La variante elegida de cada pieza que ya la tiene.
    pub fn seleccion<'a>(&'a self, aceptadas: &'a Aceptadas) -> Seleccion<'a> {
        self.contrato
            .piezas
            .iter()
            .filter_map(|p| {
                let variantes = aceptadas.get(&p.nombre)?;
                Some((p.nombre.as_str(), variantes.get(self.elegida(&p.nombre))?))
            })
            .collect()
    }

    /// El archivo mínimo para juzgar una propuesta: ella y las piezas anteriores que menciona,
    /// directa o indirectamente. Así, cambiar una pieza no obliga a revisar las que no la usan.
    /// Si faltara alguna, Verus no encontraría el nombre y la rechazaría.
    pub fn armar_para(&self, pieza: &Pieza, propuesta: &Propuesta, sel: &Seleccion) -> Armado {
        let anteriores: Vec<&Pieza> = self
            .contrato
            .piezas
            .iter()
            .take_while(|p| p.nombre != pieza.nombre)
            .filter(|p| sel.contains_key(p.nombre.as_str()))
            .collect();
        let mut mencionadas = self.contrato.palabras_comunes();
        mencionadas.extend(palabras(&self.contrato.enunciado(pieza)));
        mencionadas.extend(propuesta.palabras());
        let mut usa = BTreeSet::new();
        // De atrás hacia adelante basta una pasada: cada pieza solo puede usar las anteriores.
        for otra in anteriores.iter().rev() {
            if mencionadas.contains(&otra.nombre)
                || mencionadas.contains(&format!("ia_{}", otra.nombre))
            {
                usa.insert(otra.nombre.as_str());
                mencionadas.extend(palabras(&self.contrato.enunciado(otra)));
                mencionadas.extend(sel[otra.nombre.as_str()].palabras());
            }
        }
        self.contrato.armar(
            |n| {
                if n == pieza.nombre {
                    Some(propuesta)
                } else {
                    usa.contains(n).then(|| sel[n])
                }
            },
            &pieza.nombre,
        )
    }

    /// Pasa el filtro y luego Verus.
    pub fn evaluar(
        &self,
        verus: &Verus,
        pieza: &Pieza,
        propuesta: &Propuesta,
        sel: &Seleccion,
    ) -> Result<Veredicto> {
        let trampas = propuesta.trampas();
        if !trampas.is_empty() {
            return Ok(Veredicto::Trampa { errores: trampas });
        }
        verus.verificar(&self.armar_para(pieza, propuesta, sel))
    }

    pub fn guardar(&self, pieza: &Pieza, variante: &str, propuesta: &Propuesta) -> Result<PathBuf> {
        std::fs::create_dir_all(self.carpeta())?;
        let ruta = self
            .carpeta()
            .join(format!("{}.txt", etiqueta(&pieza.nombre, variante)));
        std::fs::write(&ruta, propuesta.escribir())?;
        Ok(ruta)
    }

    /// Vuelve a demostrar el archivo completo desde el contrato y las propuestas, sin confiar en
    /// nada guardado.
    pub fn armar_completo(&self, verus: &Verus, aceptadas: &Aceptadas) -> Result<(Armado, u64)> {
        let sel = self.seleccion(aceptadas);
        for pieza in &self.contrato.piezas {
            let nombre = pieza.nombre.as_str();
            let propuesta = sel.get(nombre).with_context(|| {
                format!(
                    "falta demostrar `{}`",
                    etiqueta(nombre, self.elegida(nombre))
                )
            })?;
            let trampas = propuesta.trampas();
            ensure!(trampas.is_empty(), "trampa en `{nombre}`: {trampas:?}");
        }
        let mut armado = self.contrato.armar(|n| sel.get(n).copied(), "");
        let variantes: String = self
            .elige
            .iter()
            .map(|(p, v)| format!("// Variante de {p}: {v}\n"))
            .collect();
        armado.texto.insert_str(
            0,
            &format!(
                "// Generado por fidus. No lo edites: cambia el contrato o la propuesta.\n\
                 // Contrato: {}\n// Verus: {}\n{variantes}",
                self.contrato.huella, verus.version
            ),
        );
        match verus.verificar(&armado)? {
            Veredicto::Demostrado { funciones } => Ok((armado, funciones)),
            otro => bail!(
                "el conjunto no pasa: {}",
                serde_json::to_string_pretty(&otro)?
            ),
        }
    }

    pub fn comparar(&self, armado: &Armado) -> Result<()> {
        let actual = std::fs::read_to_string(&self.salida)
            .with_context(|| format!("no pude leer {}", self.salida.display()))?;
        ensure!(
            actual == armado.texto,
            "{} no es lo que se demostró; alguien lo editó o falta generarlo de nuevo",
            self.salida.display()
        );
        Ok(())
    }
}
