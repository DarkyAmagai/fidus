//! Errores de programación metidos a propósito en código que ya quedó demostrado.
//!
//! Si uno pasa, o el contrato no distingue ese error o el cambio no altera nada. Solo se toca el
//! código que se ejecuta: cambiar una prueba no dice nada del contrato.

use std::ops::Range;

use anyhow::{Result, anyhow};
use proc_macro2::{Delimiter, Group, Spacing, TokenStream, TokenTree};

use crate::propuesta::Propuesta;

pub struct Mutante {
    /// `cuerpo:3` o `auxiliares:12`.
    pub donde: String,
    pub cambio: String,
    pub propuesta: Propuesta,
}

struct Cambio {
    tramo: Range<usize>,
    linea: usize,
    nuevo: String,
}

/// Lo que sigue a estas palabras, hasta el bloque del bucle o de la función, es especificación.
const CLAUSULAS: &[&str] = &[
    "invariant",
    "invariant_except_break",
    "invariant_ensures",
    "requires",
    "ensures",
    "decreases",
    "recommends",
    "returns",
];

pub fn mutar(propuesta: &Propuesta) -> Result<Vec<Mutante>> {
    let mut mutantes = Vec::new();
    for (parte, texto) in [
        ("auxiliares", &propuesta.auxiliares),
        ("cuerpo", &propuesta.cuerpo),
    ] {
        let tokens: TokenStream = texto.parse().map_err(|e| anyhow!("{parte}: {e}"))?;
        let mut cambios = Vec::new();
        if parte == "cuerpo" {
            codigo(&lista(tokens), &mut cambios);
        } else {
            items(&lista(tokens), &mut cambios);
        }
        for c in cambios {
            let viejo = &texto[c.tramo.clone()];
            let mutado = format!(
                "{}{}{}",
                &texto[..c.tramo.start],
                c.nuevo,
                &texto[c.tramo.end..]
            );
            let mut nueva = propuesta.clone();
            if parte == "cuerpo" {
                nueva.cuerpo = mutado;
            } else {
                nueva.auxiliares = mutado;
            }
            mutantes.push(Mutante {
                donde: format!("{parte}:{}", c.linea),
                cambio: if c.nuevo.is_empty() {
                    format!("quitar `{viejo}`")
                } else {
                    format!("`{viejo}` por `{}`", c.nuevo)
                },
                propuesta: nueva,
            });
        }
    }
    Ok(mutantes)
}

fn lista(tokens: TokenStream) -> Vec<TokenTree> {
    tokens.into_iter().collect()
}

fn palabra(token: Option<&TokenTree>) -> String {
    match token {
        Some(TokenTree::Ident(i)) => i.to_string(),
        _ => String::new(),
    }
}

fn signo(token: Option<&TokenTree>) -> char {
    match token {
        Some(TokenTree::Punct(p)) => p.as_char(),
        _ => ' ',
    }
}

/// El bloque `{ }` que cierra una lista de cláusulas: el primero al que no le sigue un operador
/// ni una coma, que serían parte de una expresión como `match`.
fn bloque(tokens: &[TokenTree], desde: usize) -> Option<(usize, &Group)> {
    (desde..tokens.len()).find_map(|i| match &tokens[i] {
        TokenTree::Group(g)
            if g.delimiter() == Delimiter::Brace
                && !matches!(signo(tokens.get(i + 1)), ',' | '&' | '=' | '<' | '>' | '+') =>
        {
            Some((i, g))
        }
        _ => None,
    })
}

/// En los auxiliares solo interesan las funciones que se ejecutan, no `proof fn` ni `spec fn`.
fn items(tokens: &[TokenTree], cambios: &mut Vec<Cambio>) {
    let mut i = 0;
    let mut prueba = false;
    while i < tokens.len() {
        match palabra(tokens.get(i)).as_str() {
            "proof" | "spec" | "broadcast" => prueba = true,
            "fn" => {
                let Some((fin, cuerpo)) = bloque(tokens, i) else {
                    return;
                };
                if !prueba {
                    codigo(&lista(cuerpo.stream()), cambios);
                }
                prueba = false;
                i = fin;
            }
            _ => {}
        }
        i += 1;
    }
}

fn hasta_punto_y_coma(tokens: &[TokenTree], desde: usize) -> usize {
    (desde..tokens.len())
        .find(|&i| signo(tokens.get(i)) == ';')
        .unwrap_or(tokens.len())
}

fn codigo(tokens: &[TokenTree], cambios: &mut Vec<Cambio>) {
    let mut i = 0;
    let mut inicio_de_sentencia = true;
    while i < tokens.len() {
        let aqui = palabra(tokens.get(i));
        let empieza = std::mem::replace(&mut inicio_de_sentencia, false);
        match aqui.as_str() {
            "proof" => {
                i = bloque(tokens, i).map_or(tokens.len(), |(f, _)| f) + 1;
                inicio_de_sentencia = true;
                continue;
            }
            // `assert(..) by { .. }` puede no llevar punto y coma.
            "assert" | "calc" | "reveal" | "broadcast" | "use" => {
                let punto = hasta_punto_y_coma(tokens, i);
                let llave = bloque(tokens, i).map_or(tokens.len(), |(f, _)| f);
                i = punto.min(llave) + 1;
                inicio_de_sentencia = true;
                continue;
            }
            "let" if matches!(palabra(tokens.get(i + 1)).as_str(), "ghost" | "tracked") => {
                i = hasta_punto_y_coma(tokens, i) + 1;
                inicio_de_sentencia = true;
                continue;
            }
            // El tipo de un `let` no es código.
            "let" => {
                let igual = (i..tokens.len()).find(|&j| signo(tokens.get(j)) == '=');
                i = igual.unwrap_or(tokens.len()) + 1;
                continue;
            }
            "Ghost" | "Tracked" => {
                i += 2;
                continue;
            }
            c if CLAUSULAS.contains(&c) => {
                let Some((fin, _)) = bloque(tokens, i) else {
                    return;
                };
                i = fin;
                continue;
            }
            "true" | "false" => {
                cambiar(&tokens[i], &tokens[i], negado(&aqui), cambios);
            }
            _ => {}
        }
        if empieza && !aqui.is_empty() {
            quitar(tokens, i, cambios);
        }
        match &tokens[i] {
            TokenTree::Group(g) => {
                codigo(&lista(g.stream()), cambios);
                inicio_de_sentencia = g.delimiter() == Delimiter::Brace;
            }
            TokenTree::Literal(l) => {
                let texto = l.to_string();
                let digitos = texto.trim_end_matches(|c: char| !c.is_ascii_digit());
                if let Ok(n) = digitos.parse::<u64>()
                    && let Some(mas) = n.checked_add(1)
                {
                    cambiar(&tokens[i], &tokens[i], &mas.to_string(), cambios);
                }
            }
            TokenTree::Punct(p) if p.as_char() == ';' => inicio_de_sentencia = true,
            TokenTree::Punct(_) => i = operador(tokens, i, cambios),
            TokenTree::Ident(_) => {}
        }
        i += 1;
    }
}

fn negado(b: &str) -> &'static str {
    if b == "true" { "false" } else { "true" }
}

/// Junta los signos de un operador y lo cambia por su vecino. Devuelve su último signo.
fn operador(tokens: &[TokenTree], i: usize, cambios: &mut Vec<Cambio>) -> usize {
    let mut texto = String::new();
    let mut fin = i;
    while let Some(TokenTree::Punct(p)) = tokens.get(fin) {
        texto.push(p.as_char());
        if p.spacing() == Spacing::Alone {
            break;
        }
        fin += 1;
    }
    let fin = fin.min(tokens.len() - 1);
    // `Vec::<u8>` y `&'a` no son operadores.
    let generico = i >= 1 && signo(tokens.get(i - 1)) == ':' || texto.starts_with("::");
    let nuevo = match texto.as_str() {
        _ if generico => return fin,
        "<" => "<=",
        "<=" => "<",
        ">" => ">=",
        ">=" => ">",
        "==" => "!=",
        "!=" => "==",
        "&&" => "||",
        "||" => "&&",
        "+" => "-",
        "-" => "+",
        "+=" => "-=",
        "-=" => "+=",
        "/" => "*",
        "%" => "/",
        "|" => "&",
        "<<" => ">>",
        ">>" => "<<",
        _ => return fin,
    };
    cambiar(&tokens[i], &tokens[fin], nuevo, cambios);
    fin
}

/// `x = ..;` y `a.b(..);` se pueden quitar y el programa sigue teniendo sentido.
fn quitar(tokens: &[TokenTree], i: usize, cambios: &mut Vec<Cambio>) {
    const NO: &[&str] = &[
        "return", "break", "continue", "if", "while", "match", "loop", "for", "fn",
    ];
    let fin = hasta_punto_y_coma(tokens, i);
    if fin == tokens.len() || NO.contains(&palabra(tokens.get(i)).as_str()) {
        return;
    }
    let bloques = tokens[i..fin]
        .iter()
        .any(|t| matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace));
    if !bloques {
        cambiar(&tokens[i], &tokens[fin], "", cambios);
    }
}

fn cambiar(desde: &TokenTree, hasta: &TokenTree, nuevo: &str, cambios: &mut Vec<Cambio>) {
    cambios.push(Cambio {
        tramo: desde.span().byte_range().start..hasta.span().byte_range().end,
        linea: desde.span().start().line,
        nuevo: nuevo.to_string(),
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn cambios(auxiliares: &str, cuerpo: &str) -> Vec<String> {
        let p = Propuesta {
            auxiliares: auxiliares.into(),
            cuerpo: cuerpo.into(),
        };
        mutar(&p).unwrap().into_iter().map(|m| m.cambio).collect()
    }

    #[test]
    fn toca_el_codigo_y_no_la_prueba() {
        let cuerpo = "let mut i: usize = 0;
while i < n
    invariant i <= n, match x { Some(a) => a < 1, None => true },
    decreases n - i,
{
    proof { assert(i + 1 > 0); }
    assert(i < 9) by { lema(3); }
    let ghost g = 5;
    v.push(i);
    i += 1;
}
Vec::<u8>::new()";
        assert_eq!(
            cambios("", cuerpo),
            [
                "`0` por `1`",
                "`<` por `<=`",
                "quitar `v.push(i);`",
                "quitar `i += 1;`",
                "`+=` por `-=`",
                "`1` por `2`",
            ]
        );
    }

    #[test]
    fn de_los_auxiliares_solo_las_funciones_que_se_ejecutan() {
        let aux = "pub proof fn a() ensures 1 < 2 { b(3); }
pub fn c(x: u8) -> (r: bool) requires x < 4, ensures r == true { x == 5 }";
        assert_eq!(cambios(aux, ""), ["`==` por `!=`", "`5` por `6`"]);
    }

    #[test]
    fn el_cambio_queda_en_su_sitio_tambien_con_acentos() {
        let p = Propuesta {
            auxiliares: String::new(),
            cuerpo: "// año\na && b".into(),
        };
        let m = &mutar(&p).unwrap()[0];
        assert_eq!(
            (m.propuesta.cuerpo.as_str(), m.donde.as_str()),
            ("// año\na || b", "cuerpo:2")
        );
    }
}
