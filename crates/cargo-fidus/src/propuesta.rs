//! Lo que entrega la IA, y el filtro que le quita las formas de hacer trampa.
//!
//! `verus --no-cheating` ya rechaza `assume`, `admit` y `external_body`, pero deja pasar
//! otras cosas: `cfg` (código distinto al verificar y al compilar), bucles que nunca
//! terminan, candados que se quedan esperando y marcarse a uno mismo como `trusted`. Este
//! filtro cierra esas también.

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Propuesta {
    pub auxiliares: String,
    pub cuerpo: String,
}

pub enum Respuesta {
    Propuesta(Propuesta),
    SeRinde(String),
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Trampa {
    pub donde: String,
    pub mensaje: String,
}

/// Atributos que solo ayudan al demostrador. Cualquier otro se rechaza.
const ATRIBUTOS: &[&str] = &[
    "trigger",
    "auto",
    "doc",
    "verifier::loop_isolation",
    "verifier::spinoff_prover",
    "verifier::nonlinear",
    "verifier::rlimit",
    "verifier::opaque",
    "verifier::inline",
];

const MACROS: &[&str] = &[
    "vec",
    "seq",
    "set",
    "map",
    "calc",
    "assert_seqs_equal",
    "matches",
];

const PROHIBIDAS: &[(&str, &str)] = &[
    ("assume", "da por cierto algo sin demostrarlo"),
    ("assume_", "da por cierto algo sin demostrarlo"),
    ("admit", "da por cierto algo sin demostrarlo"),
    ("axiom", "agrega un axioma sin demostrar"),
    (
        "assume_specification",
        "inventa el contrato de otra función",
    ),
    ("global", "agrega una suposición sobre la plataforma"),
    ("unsafe", "sale de lo que Verus comprueba"),
    ("extern", "sale de lo que Verus comprueba"),
    ("macro_rules", "puede esconder código del filtro"),
    ("macro", "puede esconder código del filtro"),
    (
        "impl",
        "puede cambiar lo que significan los tipos del contrato",
    ),
    (
        "trait",
        "puede cambiar lo que significan los tipos del contrato",
    ),
    ("static", "agrega estado global"),
    ("mod", "los auxiliares ya van en su propio módulo"),
    (
        "std",
        "la función debe ser pura; usa solo lo que trae vstd::prelude",
    ),
    (
        "core",
        "la función debe ser pura; usa solo lo que trae vstd::prelude",
    ),
    (
        "alloc",
        "la función debe ser pura; usa solo lo que trae vstd::prelude",
    ),
    ("builtin", "da acceso directo a las primitivas de Verus"),
    (
        "verus_builtin",
        "da acceso directo a las primitivas de Verus",
    ),
    ("print_u64", "la función debe ser pura"),
    ("__call_panic", "entra en pánico"),
    ("runtime_assert", "entra en pánico si falla"),
];

/// Lo único que se puede usar de `vstd`. Quedan fuera los candados y los hilos (Verus los acepta
/// aunque se queden esperando para siempre), los punteros y todo lo que toca al sistema.
const VSTD: &[&str] = &[
    "arithmetic",
    "array",
    "bits",
    "bytes",
    "calc_macro",
    "compute",
    "endian",
    "function",
    "imap",
    "imap_lib",
    "iset",
    "iset_lib",
    "laws_cmp",
    "laws_eq",
    "map",
    "map_lib",
    "math",
    "multiset",
    "multiset_lib",
    "pervasive",
    "prelude",
    "relations",
    "seq",
    "seq_lib",
    "set",
    "set_lib",
    "slice",
    "std_specs",
    "string",
    "utf8",
    "view",
    "wrapping",
];

/// Palabras tras las que un `!(...)` es una negación y no una macro.
const ANTES_DE_NEGAR: &[&str] = &[
    "return",
    "if",
    "while",
    "match",
    "in",
    "else",
    "break",
    "implies",
    "invariant",
    "invariant_except_break",
    "ensures",
    "requires",
    "recommends",
    "returns",
    "by",
];

impl Propuesta {
    pub fn leer(texto: &str) -> Result<Respuesta> {
        const TITULOS: [&str; 3] = ["=== auxiliares", "=== cuerpo", "=== rendirse"];
        let mut secciones: [Option<String>; 3] = Default::default();
        let mut actual = None;
        for linea in texto.lines() {
            if let Some(i) = TITULOS.iter().position(|t| *t == linea.trim_end()) {
                if secciones[i].is_some() {
                    bail!("la sección `{linea}` está repetida");
                }
                secciones[i] = Some(String::new());
                actual = Some(i);
            } else if let Some(seccion) = actual.and_then(|i: usize| secciones[i].as_mut()) {
                // Muchas IA envuelven el código en ```; al cerrar, lo que sigue ya es plática.
                if linea.trim_start().starts_with("```") {
                    if !seccion.trim().is_empty() {
                        actual = None;
                    }
                    continue;
                }
                seccion.push_str(linea);
                seccion.push('\n');
            }
        }
        let [auxiliares, cuerpo, rendirse] = secciones;
        if let Some(motivo) = rendirse {
            return Ok(Respuesta::SeRinde(motivo.trim().to_string()));
        }
        let Some(cuerpo) = cuerpo else {
            bail!("falta la sección `=== cuerpo`")
        };
        Ok(Respuesta::Propuesta(Self {
            auxiliares: auxiliares.unwrap_or_default(),
            cuerpo,
        }))
    }

    pub fn escribir(&self) -> String {
        let mut texto = String::new();
        if !self.auxiliares.trim().is_empty() {
            texto += &format!("=== auxiliares\n{}\n", self.auxiliares.trim_end());
        }
        texto + &format!("=== cuerpo\n{}\n", self.cuerpo.trim_end())
    }

    pub fn palabras(&self) -> BTreeSet<String> {
        let mut todas = palabras(&self.auxiliares);
        todas.extend(palabras(&self.cuerpo));
        todas
    }

    pub fn trampas(&self) -> Vec<Trampa> {
        let mut trampas = Vec::new();
        for (parte, texto) in [("auxiliares", &self.auxiliares), ("cuerpo", &self.cuerpo)] {
            // Leerlo como tokens garantiza que las llaves cierran: la propuesta no puede
            // salirse de su hueco ni dejar un comentario abierto.
            match texto.parse::<TokenStream>() {
                Ok(tokens) => revisar(parte, tokens, &mut trampas),
                Err(e) => trampas.push(Trampa {
                    donde: format!("{parte}:{}", e.span().start().line),
                    mensaje: "no se puede leer: hay llaves, comillas o comentarios sin cerrar"
                        .into(),
                }),
            }
        }
        trampas
    }
}

/// Las palabras de un texto, también las de comentarios: aquí de más no estorba y de menos sí.
pub fn palabras(texto: &str) -> BTreeSet<String> {
    texto
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn revisar(parte: &str, tokens: TokenStream, trampas: &mut Vec<Trampa>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let mut anotar = |token: &TokenTree, mensaje: String| {
        trampas.push(Trampa {
            donde: format!("{parte}:{}", token.span().start().line),
            mensaje,
        });
    };
    for (i, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Punct(p) if p.as_char() == '#' => {
                let salto = usize::from(es_signo(tokens.get(i + 1), '!'));
                if let Some(TokenTree::Group(g)) = tokens.get(i + 1 + salto)
                    && g.delimiter() == Delimiter::Bracket
                {
                    let atributo = ruta(g.stream());
                    if !ATRIBUTOS.contains(&atributo.as_str()) {
                        anotar(token, format!("el atributo `{atributo}` no está permitido"));
                    }
                }
            }
            TokenTree::Ident(ident) => {
                let ident = ident.to_string();
                let nombre = ident.strip_prefix("r#").unwrap_or(&ident);
                if nombre == "vstd" {
                    // Solo `vstd::modulo`, escrito completo: ni alias ni `vstd::{...}`.
                    let modulo = match tokens.get(i + 1..i + 4) {
                        Some(
                            [
                                TokenTree::Punct(a),
                                TokenTree::Punct(b),
                                TokenTree::Ident(m),
                            ],
                        ) if a.as_char() == ':' && b.as_char() == ':' => m.to_string(),
                        _ => String::new(),
                    };
                    if !VSTD.contains(&modulo.as_str()) {
                        anotar(
                            token,
                            format!(
                                "de vstd solo se puede usar, con la ruta completa: {}",
                                VSTD.join(", ")
                            ),
                        );
                    }
                } else if let Some((_, motivo)) = PROHIBIDAS.iter().find(|(p, _)| *p == nombre) {
                    anotar(token, format!("`{nombre}` no está permitido: {motivo}"));
                } else if es_signo(tokens.get(i + 1), '!')
                    && matches!(tokens.get(i + 2), Some(TokenTree::Group(_)))
                    && !ANTES_DE_NEGAR.contains(&ident.as_str())
                    && !MACROS.contains(&nombre)
                {
                    anotar(token, format!("la macro `{nombre}!` no está permitida"));
                }
            }
            _ => {}
        }
    }
    for token in tokens {
        if let TokenTree::Group(grupo) = token {
            revisar(parte, grupo.stream(), trampas);
        }
    }
}

fn es_signo(token: Option<&TokenTree>, signo: char) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == signo && p.spacing() == Spacing::Alone)
}

/// `verifier::rlimit(20)` -> `verifier::rlimit`.
fn ruta(tokens: TokenStream) -> String {
    let mut ruta = String::new();
    let mut falta_segmento = true;
    for token in tokens {
        match token {
            TokenTree::Ident(i) if falta_segmento => {
                ruta += &i.to_string();
                falta_segmento = false;
            }
            TokenTree::Punct(p) if p.as_char() == ':' => {
                ruta.push(':');
                falta_segmento = true;
            }
            _ => break,
        }
    }
    ruta
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn trampas(cuerpo: &str) -> Vec<Trampa> {
        Propuesta {
            auxiliares: String::new(),
            cuerpo: cuerpo.into(),
        }
        .trampas()
    }

    #[test]
    fn deja_pasar_codigo_honesto() {
        for bueno in [
            "if !(a == b) { return !(c); }",
            "/// nota\nlet v = vec![1, 2]; assert(a != b) by (nonlinear_arith);",
            "#[verifier::loop_isolation(false)]\nwhile i < n invariant !(a), i <= n, decreases n - i { i += 1; }",
            "assert forall|n: u8| n < 9 implies !(f(n)) by {}",
            "vstd::seq_lib::lemma_x(); use vstd::multiset::*;",
            "assert forall|i: int| #![trigger f(i)] g(i) by {}\n// assume(false) en un comentario",
        ] {
            assert_eq!(trampas(bueno), [], "{bueno}");
        }
    }

    #[test]
    fn no_deja_salirse_del_hueco() {
        for malo in ["} fn otra() {", "/* abierto", "\"abierta", "r#\"abierta\""] {
            assert_eq!(trampas(malo).len(), 1, "{malo}");
        }
    }

    #[test]
    fn encuentra_lo_prohibido_aunque_este_anidado_o_disfrazado() {
        for malo in [
            "if a { proof { assume(false); } }",
            "r#assume(false);",
            "#![verifier::exec_allows_no_decreases_clause] loop {}",
            "#![verus::trusted] 1",
            "#[cfg(verus_keep_ghost)] { return 7; }",
            "# ! [cfg_attr(x, y)] 1",
            "if cfg!(verus_keep_ghost) { 7 } else { 1 }",
            "std::process::exit(0)",
            "vstd::pervasive::print_u64(1);",
            "include!(\"x\")",
            "vstd::rwlock::RwLock::new(1, Ghost(p));",
            "use vstd::{thread};",
            "use vstd as v;",
            "use vstd::*;",
        ] {
            assert_eq!(trampas(malo).len(), 1, "{malo}: {:?}", trampas(malo));
        }
    }

    #[test]
    fn ida_y_vuelta_y_rendirse() {
        let p = Propuesta {
            auxiliares: "a\n".into(),
            cuerpo: "b\n".into(),
        };
        let Respuesta::Propuesta(q) = Propuesta::leer(&format!("hola\n{}", p.escribir())).unwrap()
        else {
            panic!()
        };
        assert_eq!(p, q);
        assert!(
            matches!(Propuesta::leer("=== rendirse\nno sale\n").unwrap(), Respuesta::SeRinde(m) if m == "no sale")
        );
        for envuelta in [
            "=== cuerpo\n```rust\nb\n```\nListo.",
            "Va:\n```\n=== cuerpo\nb\n```\nListo.",
        ] {
            let Respuesta::Propuesta(p) = Propuesta::leer(envuelta).unwrap() else {
                panic!()
            };
            assert_eq!(p.cuerpo, "b\n");
        }
        assert!(Propuesta::leer("nada").is_err());
        assert!(Propuesta::leer("=== cuerpo\na\n=== cuerpo\nb").is_err());
    }
}
