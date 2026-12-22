//! El contrato: un archivo de Verus que escribe una persona, con un hueco por función.
//!
//! La IA nunca entrega el archivo completo, solo lo que va en el hueco. Así no hay
//! forma de que cambie una firma, un `requires` o un `ensures`.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use sha2::{Digest, Sha256};

use crate::propuesta::{Propuesta, palabras};

const HUECO: &str = "//@cuerpo";

pub struct Pieza {
    pub nombre: String,
    antes: String,
    despues: String,
}

pub struct Contrato {
    pub ruta: PathBuf,
    pub preambulo: String,
    pub piezas: Vec<Pieza>,
    epilogo: String,
    pub huella: String,
}

/// Qué parte del archivo armado escribió la IA en este intento.
pub struct Armado {
    pub texto: String,
    pub cuerpo: Range<usize>,
    pub auxiliares: Range<usize>,
    /// Las funciones que Verus tiene que decir que revisó.
    pub piezas: Vec<String>,
}

pub fn nombre_valido(nombre: &str) -> bool {
    !nombre.is_empty()
        && nombre
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn huella(texto: &str) -> String {
    Sha256::digest(texto.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Pieza {
    /// Los nombres de los parámetros, según la firma.
    pub fn parametros(&self) -> Vec<String> {
        // `antes` termina con la llave abierta de la función; sin cerrarla no se puede leer.
        let Ok(tokens) = format!("{}}}", self.antes).parse::<TokenStream>() else {
            return Vec::new();
        };
        let Some(grupo) = tokens
            .into_iter()
            .skip_while(|t| !matches!(t, TokenTree::Ident(i) if *i == self.nombre))
            .find_map(|t| match t {
                TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => Some(g),
                _ => None,
            })
        else {
            return Vec::new();
        };
        let tokens: Vec<TokenTree> = grupo.stream().into_iter().collect();
        tokens
            .windows(2)
            .filter_map(|par| match par {
                [TokenTree::Ident(i), TokenTree::Punct(p)]
                    if p.as_char() == ':' && p.spacing() == Spacing::Alone =>
                {
                    Some(i.to_string())
                }
                _ => None,
            })
            .collect()
    }
}

impl Contrato {
    pub fn leer(ruta: &Path) -> Result<Self> {
        let texto = std::fs::read_to_string(ruta)
            .with_context(|| format!("no pude leer el contrato {}", ruta.display()))?;
        Self::analizar(ruta, &texto).with_context(|| format!("contrato {}", ruta.display()))
    }

    fn analizar(ruta: &Path, texto: &str) -> Result<Self> {
        let (resto, epilogo) = texto
            .split_once("\n//@fin\n")
            .context("falta la línea `//@fin` antes del cierre")?;
        let mut trozos = resto.split("\n//@pieza ");
        let preambulo = trozos.next().unwrap_or_default().to_string() + "\n";
        ensure!(
            !preambulo.lines().any(|l| l.trim() == HUECO),
            "hay un `{HUECO}` antes de la primera pieza"
        );

        let mut piezas: Vec<Pieza> = Vec::new();
        for trozo in trozos {
            let (nombre, codigo) = trozo.split_once('\n').context("hay una pieza vacía")?;
            let nombre = nombre.trim();
            ensure!(
                nombre_valido(nombre),
                "`{nombre}` no sirve como nombre de pieza"
            );
            ensure!(
                piezas.iter().all(|p| p.nombre != nombre),
                "la pieza `{nombre}` está repetida"
            );
            ensure!(
                codigo.contains(&format!("fn {nombre}")),
                "la pieza `{nombre}` no contiene `fn {nombre}`"
            );
            let lineas: Vec<&str> = codigo.lines().collect();
            let huecos: Vec<usize> = (0..lineas.len())
                .filter(|&i| lineas[i].trim() == HUECO)
                .collect();
            let &[hueco] = huecos.as_slice() else {
                bail!("la pieza `{nombre}` necesita exactamente un `{HUECO}`, solo en su línea");
            };
            piezas.push(Pieza {
                nombre: nombre.to_string(),
                antes: lineas[..hueco].join("\n") + "\n",
                despues: lineas[hueco + 1..].join("\n").trim_end().to_string() + "\n",
            });
        }
        ensure!(!piezas.is_empty(), "no hay ninguna `//@pieza`");
        Ok(Self {
            ruta: ruta.to_path_buf(),
            preambulo,
            piezas,
            epilogo: epilogo.to_string(),
            huella: huella(texto),
        })
    }

    /// El nombre del archivo sin la extensión.
    pub fn nombre(&self) -> &str {
        self.ruta.file_stem().and_then(|n| n.to_str()).unwrap_or("")
    }

    /// Las palabras de lo que siempre se incluye: el preámbulo y el cierre.
    pub fn palabras_comunes(&self) -> BTreeSet<String> {
        let mut todas = palabras(&self.preambulo);
        todas.extend(palabras(&self.epilogo));
        todas
    }

    pub fn pieza(&self, nombre: &str) -> Result<&Pieza> {
        self.piezas
            .iter()
            .find(|p| p.nombre == nombre)
            .with_context(|| {
                let hay: Vec<&str> = self.piezas.iter().map(|p| p.nombre.as_str()).collect();
                format!("no existe la pieza `{nombre}`; hay: {}", hay.join(", "))
            })
    }

    fn ruta_sello(&self) -> PathBuf {
        self.ruta.with_extension("sello")
    }

    pub fn sellar(&self) -> Result<PathBuf> {
        let ruta = self.ruta_sello();
        std::fs::write(&ruta, format!("{}\n", self.huella))?;
        Ok(ruta)
    }

    /// Se niega a seguir si el contrato cambió desde que una persona lo selló.
    pub fn exigir_sello(&self) -> Result<()> {
        let sello = std::fs::read_to_string(self.ruta_sello())
            .context("el contrato no está sellado: revísalo y corre `cargo fidus sellar`")?;
        ensure!(
            sello.trim() == self.huella,
            "el contrato cambió después de sellarse; revisa el cambio y vuelve a sellarlo tú"
        );
        Ok(())
    }

    /// El texto de la pieza con su hueco, como se le enseña a la IA.
    pub fn enunciado(&self, pieza: &Pieza) -> String {
        format!("{}    {HUECO}\n{}", pieza.antes, pieza.despues)
    }

    /// Junta el contrato con las propuestas. Las piezas sin propuesta se omiten.
    /// Los rangos de líneas (base 1) son los de `objetivo`.
    pub fn armar<'a>(
        &self,
        propuesta_de: impl Fn(&str) -> Option<&'a Propuesta>,
        objetivo: &str,
    ) -> Armado {
        let mut texto = self.preambulo.clone();
        let (mut cuerpo, mut auxiliares) = (0..0, 0..0);
        let mut piezas = Vec::new();
        for pieza in &self.piezas {
            let Some(propuesta) = propuesta_de(&pieza.nombre) else {
                continue;
            };
            piezas.push(pieza.nombre.clone());
            texto += "\n";
            texto += &pieza.antes;
            let lineas_cuerpo = agregar(&mut texto, &propuesta.cuerpo);
            texto += &pieza.despues;
            let mut lineas_aux = 0..0;
            if !propuesta.auxiliares.trim().is_empty() {
                texto += &format!(
                    "\nmod ia_{} {{\n#[allow(unused_imports)]\nuse super::*;\n",
                    pieza.nombre
                );
                lineas_aux = agregar(&mut texto, &propuesta.auxiliares);
                texto += "}\n";
            }
            if pieza.nombre == objetivo {
                cuerpo = lineas_cuerpo;
                auxiliares = lineas_aux;
            }
        }
        texto += "\n";
        texto += &self.epilogo;
        Armado {
            texto,
            cuerpo,
            auxiliares,
            piezas,
        }
    }
}

fn agregar(texto: &mut String, parte: &str) -> Range<usize> {
    let inicio = texto.lines().count() + 1;
    // El salto de línea final evita que un `//` de la IA se coma el código que sigue.
    *texto += parte.trim_end_matches('\n');
    *texto += "\n";
    inicio..texto.lines().count() + 1
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const TEXTO: &str = "pre\n//@pieza a\nfn a()\n{\n    //@cuerpo\n}\n\n//@pieza b\nfn b()\n{\n    //@cuerpo\n}\n\n//@fin\n}\n";

    #[test]
    fn arma_y_ubica_las_lineas_de_la_ia() {
        let c = Contrato::analizar(Path::new("x.rs"), TEXTO).unwrap();
        let p = Propuesta {
            auxiliares: "fn h() {}".into(),
            cuerpo: "uno\ndos // fin".into(),
        };
        let armado = c.armar(|n| (n == "b").then_some(&p), "b");
        let lineas: Vec<&str> = armado.texto.lines().collect();
        assert_eq!(
            &lineas[armado.cuerpo.start - 1..armado.cuerpo.end - 1],
            ["uno", "dos // fin"]
        );
        assert_eq!(
            &lineas[armado.auxiliares.start - 1..armado.auxiliares.end - 1],
            ["fn h() {}"]
        );
        assert!(!armado.texto.contains("fn a()"));
        assert!(armado.texto.ends_with("}\n"));
    }

    #[test]
    fn saca_los_parametros_de_la_firma() {
        let texto = TEXTO.replace(
            "fn b()",
            "pub fn b<'a>(v: &'a Vec<std::vec::Vec<u8>>, mut n: u8) -> (r: u8)\n    ensures f(r: 1)",
        );
        let c = Contrato::analizar(Path::new("x.rs"), &texto).unwrap();
        assert_eq!(c.pieza("b").unwrap().parametros(), ["v", "n"]);
    }

    #[test]
    fn rechaza_contratos_mal_formados() {
        for malo in [
            TEXTO.replace("//@fin", ""),
            TEXTO.replace("//@pieza b", "//@pieza a"),
            TEXTO.replacen("    //@cuerpo\n", "", 1),
            TEXTO.replacen("    //@cuerpo\n", "    //@cuerpo\n    //@cuerpo\n", 1),
        ] {
            assert!(
                Contrato::analizar(Path::new("x.rs"), &malo).is_err(),
                "{malo}"
            );
        }
    }
}
