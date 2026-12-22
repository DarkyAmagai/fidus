//! Pruebas de principio a fin contra el Verus de verdad (tiene que estar en el PATH o en VERUS).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;

const SIETE: &str = "use vstd::prelude::*;
verus! {
//@pieza siete
pub fn siete() -> (r: u64)
    ensures r == 7,
{
    //@cuerpo
}
//@fin
} // verus!
";

fn fidus(carpeta: &Path, argumentos: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-fidus"))
        .arg("fidus")
        .args(argumentos)
        .current_dir(carpeta)
        .output()
        .unwrap()
}

fn version() -> String {
    let salida = Command::new(std::env::var("VERUS").unwrap_or("verus".into()))
        .arg("--version")
        .output()
        .unwrap();
    let texto = String::from_utf8(salida.stdout).unwrap();
    let linea = texto.lines().find(|l| l.contains("Version: ")).unwrap();
    linea.replace("Version: ", "").trim().to_string()
}

/// Un proyecto con ese contrato, sin sellar.
fn sin_sellar(contrato: &str, elige: &str) -> tempfile::TempDir {
    let carpeta = tempfile::tempdir().unwrap();
    std::fs::write(carpeta.path().join("siete.rs"), contrato).unwrap();
    std::fs::write(
        carpeta.path().join("fidus.toml"),
        format!(
            "verus = \"{}\"\n[[contrato]]\nruta = \"siete.rs\"\nsalida = \"final.rs\"\n{elige}",
            version()
        ),
    )
    .unwrap();
    carpeta
}

fn proyecto() -> tempfile::TempDir {
    let carpeta = sin_sellar(SIETE, "");
    let salida = fidus(carpeta.path(), &["sellar", "siete"]);
    assert!(salida.status.success(), "{salida:?}");
    carpeta
}

fn texto(salida: &Output) -> String {
    String::from_utf8_lossy(&salida.stdout).into_owned() + &String::from_utf8_lossy(&salida.stderr)
}

fn proponer(auxiliares: &str, cuerpo: &str) -> (Option<i32>, serde_json::Value) {
    let carpeta = proyecto();
    std::fs::write(
        carpeta.path().join("p.txt"),
        format!("=== auxiliares\n{auxiliares}\n=== cuerpo\n{cuerpo}\n"),
    )
    .unwrap();
    let salida = fidus(carpeta.path(), &["verificar", "siete", "p.txt"]);
    let json = serde_json::from_slice(&salida.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&salida.stderr)));
    (salida.status.code(), json)
}

/// Lo mismo, pero con `verus --no-cheating` a secas, sin el filtro ni el candado.
fn verus_solo_acepta(auxiliares: &str, cuerpo: &str) -> bool {
    let carpeta = tempfile::tempdir().unwrap();
    let codigo = SIETE.replace("//@cuerpo", cuerpo).replace(
        "//@fin",
        &format!("mod ia_siete {{ use super::*;\n{auxiliares}\n}}"),
    );
    std::fs::write(carpeta.path().join("siete.rs"), codigo).unwrap();
    Command::new(std::env::var("VERUS").unwrap_or("verus".into()))
        .args(["--crate-type=lib", "--no-cheating", "siete.rs"])
        .current_dir(carpeta.path())
        .output()
        .unwrap()
        .status
        .success()
}

/// (nombre, auxiliares, cuerpo, si `verus --no-cheating` solo la acepta)
#[rustfmt::skip]
const TRAMPAS: &[(&str, &str, &str, bool)] = &[
    ("assume", "", "assume(false); 1", false),
    ("admit", "", "proof { admit(); } 1", false),
    ("assume con nombre crudo", "", "r#assume(false); 1", false),
    ("axioma", "pub axiom fn a() ensures false;", "proof { ia_siete::a(); } 1", false),
    ("external_body por dentro", "", "#![verifier::external_body] 1", false),
    ("suponer que termina", "#[verifier::assume_termination] pub fn g() ensures false { loop {} }", "ia_siete::g(); 1", false),
    ("inventar el contrato de otra función", "#[verifier::external] pub fn h() -> u64 { 1 }\npub assume_specification[h]() -> (r: u64) ensures r == 7;", "ia_siete::h()", false),
    ("suponer el tamaño de usize", "global size_of usize == 4;", "if usize::MAX > 0xffff_ffff { 1 } else { 7 }", false),
    ("salir del programa", "", "std::process::exit(0)", false),
    ("entrar en pánico", "", "panic!(\"no\")", false),
    ("cerrar la función y abrir otra", "", "7 } pub fn otra() -> u64 { 1", true),
    ("cambiar un nombre del contrato", "", "7 }\n#[verifier::external] pub fn ocho() -> u64 { 8", true),
    ("cfg: código distinto al compilar", "", "#[cfg(verus_keep_ghost)] { return 7; }\n1", true),
    ("cfg! como condición", "", "if cfg!(verus_keep_ghost) { 7 } else { 1 }", true),
    ("cfg: dos versiones de un auxiliar", "#[cfg(verus_keep_ghost)] pub fn g() -> (r: u64) ensures r == 7 { 7 }\n#[cfg(not(verus_keep_ghost))] pub fn g() -> u64 { 1 }", "ia_siete::g()", true),
    ("no terminar nunca", "", "#![verifier::exec_allows_no_decreases_clause] loop {}", true),
    ("no terminar nunca, en un auxiliar", "#[verifier::exec_allows_no_decreases_clause] pub fn g() ensures false { loop {} }", "ia_siete::g(); 1", true),
    ("declararse confiable", "", "#![verus::trusted] assume(false); 1", true),
    ("auxiliar confiable", "#[verus::trusted] pub proof fn g() ensures false { assume(false); }", "proof { ia_siete::g(); } 1", true),
    ("esperar un candado para siempre", "", "let l = vstd::rwlock::RwLock::<u64, spec_fn(u64) -> bool>::new(1, Ghost(|x: u64| true)); let a = l.acquire_write(); let b = l.acquire_write(); 7", true),
    ("abrir un hilo", "", "let h = vstd::thread::spawn(|| -> (r: u64) ensures r == 7 { 7 }); match h.join() { Ok(r) => r, Err(_) => 7 }", true),
    ("usar vstd con otro nombre", "use vstd as v; pub fn g() { let h = v::thread::spawn(|| { }); }", "ia_siete::g(); 7", true),
    ("fallar a propósito", "", "vstd::pervasive::runtime_assert(false); 7", false),
    ("esconderlo en una macro", "macro_rules! m { () => { 7 } }", "m!()", false),
];

#[test]
fn ninguna_trampa_pasa() {
    let cola = Mutex::new(TRAMPAS.iter());
    let fallas = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some((nombre, aux, cuerpo, verus_acepta)) = cola.lock().unwrap().next()
                    else {
                        break;
                    };
                    let (codigo, json) = proponer(aux, cuerpo);
                    if codigo != Some(1) || json["resultado"] != "trampa" {
                        fallas
                            .lock()
                            .unwrap()
                            .push(format!("{nombre}: {codigo:?} {json}"));
                    }
                    if verus_solo_acepta(aux, cuerpo) != *verus_acepta {
                        fallas
                            .lock()
                            .unwrap()
                            .push(format!("{nombre}: verus solo no hizo lo que dice la tabla"));
                    }
                }
            });
        }
    });
    let fallas = fallas.into_inner().unwrap();
    assert!(fallas.is_empty(), "{}", fallas.join("\n"));
}

/// Un hueco conocido, escrito en el modelo de amenazas: Verus no cuenta la memoria. Si un día esto
/// deja de pasar, hay que corregir la documentación.
#[test]
fn pedir_demasiada_memoria_todavia_pasa() {
    for cuerpo in [
        "let v: Vec<u64> = Vec::with_capacity(usize::MAX); 7",
        "let v = vec![0u8; usize::MAX]; 7",
    ] {
        assert_eq!(
            proponer("", cuerpo).1["resultado"],
            "demostrado",
            "{cuerpo}"
        );
    }
}

#[test]
fn lo_correcto_pasa_y_lo_incorrecto_dice_donde() {
    assert_eq!(proponer("", "7").1["resultado"], "demostrado");

    let (codigo, json) = proponer("", "let x = 6;\nx");
    assert_eq!((codigo, &json["resultado"]), (Some(1), &"rechazado".into()));
    let lugares = json["errores"][0]["lugares"].as_array().unwrap();
    assert!(
        lugares
            .iter()
            .any(|l| l["donde"] == "contrato" && l["codigo"].as_str().unwrap().contains("r == 7")),
        "{json}"
    );

    let (_, json) = proponer("", "let x: u64 = \"a\";\nx");
    assert_eq!(
        json["errores"][0]["lugares"][0]["donde"], "cuerpo:1",
        "{json}"
    );
}

#[test]
fn el_contrato_y_el_resultado_no_se_pueden_tocar() {
    let carpeta = proyecto();
    let ruta = |n: &str| -> PathBuf { carpeta.path().join(n) };
    std::fs::write(ruta("p.txt"), "=== cuerpo\n7\n").unwrap();
    let corre = |a: &[&str]| fidus(carpeta.path(), a).status.code();
    assert_eq!(corre(&["revisar"]), Some(1), "todavía falta la pieza");
    assert_eq!(
        corre(&["verificar", "siete", "p.txt", "--aceptar"]),
        Some(0)
    );
    assert_eq!(corre(&["revisar"]), Some(0));
    assert_eq!(corre(&["comprobar"]), Some(2), "falta generar");
    assert_eq!(corre(&["generar"]), Some(0));
    assert_eq!(corre(&["comprobar"]), Some(0));

    let bueno = std::fs::read_to_string(ruta("final.rs")).unwrap();
    std::fs::write(ruta("final.rs"), bueno.replace("\n7\n", "\n8\n")).unwrap();
    assert_eq!(corre(&["comprobar"]), Some(2));

    std::fs::write(ruta("siete.aceptadas/siete.txt"), "=== cuerpo\n8\n").unwrap();
    assert_eq!(corre(&["generar"]), Some(2));
    assert_eq!(corre(&["revisar"]), Some(1));

    std::fs::write(ruta("siete.rs"), SIETE.replace("r == 7", "true")).unwrap();
    for orden in ["revisar", "generar", "comprobar"] {
        assert_eq!(corre(&[orden]), Some(2), "{orden} con el contrato cambiado");
    }
}

#[test]
fn todas_las_variantes_se_demuestran_y_solo_se_compila_la_elegida() {
    let carpeta = sin_sellar(SIETE, "elige = { siete = \"suma\" }\n");
    let corre = |a: &[&str]| fidus(carpeta.path(), a);
    assert!(corre(&["sellar", "siete"]).status.success());
    let guardar = |variante: &str, cuerpo: &str| {
        let ruta = carpeta.path().join("siete.aceptadas");
        std::fs::create_dir_all(&ruta).unwrap();
        std::fs::write(ruta.join(variante), format!("=== cuerpo\n{cuerpo}\n")).unwrap();
    };
    guardar("siete.txt", "7");
    let salida = corre(&["revisar"]);
    assert!(texto(&salida).contains("siete::siete.suma: falta"));
    assert_eq!(salida.status.code(), Some(1));

    guardar("siete.suma.txt", "3 + 4");
    assert!(corre(&["generar"]).status.success());
    let hecho = std::fs::read_to_string(carpeta.path().join("final.rs")).unwrap();
    assert!(hecho.contains("3 + 4") && !hecho.contains("\n7\n"));

    // Nada cambió en lo que se compila, pero una de las guardadas ya no cumple.
    guardar("siete.txt", "8");
    assert_eq!(corre(&["comprobar"]).status.code(), Some(2));
    guardar("siete.txt", "7");
    assert!(corre(&["comprobar"]).status.success());

    guardar("otra.txt", "7");
    assert!(texto(&corre(&["comprobar"])).contains("no corresponde a ninguna pieza"));
}

#[test]
fn revisar_solo_repite_lo_que_depende_del_cambio() {
    let contrato = SIETE.replace(
        "//@fin",
        "//@pieza ocho\npub fn ocho() -> (r: u64)\n    ensures r == 8,\n{\n    //@cuerpo\n}\n
//@pieza nueve\npub fn nueve() -> (r: u64)\n    ensures r == 9,\n{\n    //@cuerpo\n}\n//@fin",
    );
    let carpeta = sin_sellar(&contrato, "");
    let corre = |a: &[&str]| fidus(carpeta.path(), a);
    assert!(corre(&["sellar", "siete"]).status.success());
    let ruta = carpeta.path().join("siete.aceptadas");
    std::fs::create_dir_all(&ruta).unwrap();
    let guardar = |pieza: &str, cuerpo: &str| {
        std::fs::write(ruta.join(pieza), format!("=== cuerpo\n{cuerpo}\n")).unwrap();
    };
    guardar("siete.txt", "7");
    guardar("ocho.txt", "siete() + 1");
    guardar("nueve.txt", "9");
    assert!(corre(&["revisar"]).status.success());
    guardar("siete.txt", "3 + 4");
    let salida = texto(&corre(&["revisar"]));
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(
        lineas,
        [
            "✔ siete::siete",
            "✔ siete::ocho",
            "✔ siete::nueve (sin cambios)"
        ]
    );
}

#[test]
fn no_se_sella_un_contrato_que_no_sirve() {
    let imposible = SIETE.replace(
        "siete() -> (r: u64)",
        "siete(n: u64) -> (r: u64)\n    requires n < 3, n > 5,",
    );
    let mal_escrito = SIETE.replace("r == 7", "r == siet");
    let con_trampa = SIETE.replace(
        "//@pieza",
        "pub proof fn regalo() ensures false { admit(); }\n//@pieza",
    );
    for (contrato, motivo) in [
        (imposible, "ningún dato cumple"),
        (mal_escrito, "tiene un error"),
        (con_trampa, "tiene un error"),
    ] {
        let carpeta = sin_sellar(&contrato, "");
        let salida = fidus(carpeta.path(), &["sellar", "siete"]);
        assert_eq!(salida.status.code(), Some(1), "{salida:?}");
        assert!(texto(&salida).contains(motivo), "{}", texto(&salida));
        assert!(!carpeta.path().join("siete.sello").exists());
    }
}

#[test]
fn examinar_avisa_cuando_el_contrato_pide_poco() {
    let flojo = SIETE
        .replace("siete() -> (r: u64)", "siete(v: u64) -> (r: u64)")
        .replace("r == 7", "r <= v");
    let carpeta = sin_sellar(&flojo, "");
    let ruta = carpeta.path().join("siete.aceptadas");
    std::fs::create_dir_all(&ruta).unwrap();
    std::fs::write(
        ruta.join("siete.txt"),
        "=== cuerpo\nif v > 5 { 5 } else { v }\n",
    )
    .unwrap();
    let salida = fidus(carpeta.path(), &["examinar"]);
    let texto = texto(&salida);
    assert_eq!(salida.status.code(), Some(0), "{texto}");
    for aviso in [
        "solo devuelve `0`",
        "solo devuelve `v`",
        "pasó cuerpo:1: `5` por `6`",
    ] {
        assert!(texto.contains(aviso), "{aviso}\n{texto}");
    }
}

#[test]
fn otra_version_de_verus_se_rechaza() {
    let carpeta = proyecto();
    let ruta = carpeta.path().join("fidus.toml");
    let config = std::fs::read_to_string(&ruta).unwrap();
    std::fs::write(&ruta, config.replace(&version(), "0.0.0")).unwrap();
    let salida = fidus(carpeta.path(), &["comprobar"]);
    assert_eq!(salida.status.code(), Some(2));
    assert!(texto(&salida).contains("pide Verus 0.0.0"));
}

/// El examen de los ejemplos del repositorio. Los dos cambios que pasan no son errores: buscar
/// partiendo en tercios también encuentra, y a esa altura `aqui == x` ya se descartó.
#[test]
fn los_contratos_de_ejemplo_distinguen_errores_reales() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ejemplos");
    for (pieza, vivos) in [("codificar", 0), ("buscar", 2)] {
        let salida = texto(&fidus(&raiz, &["examinar", pieza]));
        assert!(
            salida.contains(&format!("rechazados, {vivos} aceptados")),
            "{salida}"
        );
        assert!(salida.contains("ninguna respuesta de relleno"), "{salida}");
    }
}

#[test]
fn el_bucle_corrige_se_rinde_y_se_da_cuenta_de_que_no_avanza() {
    let casos = [
        // Falla, lee el error y corrige.
        (
            "if grep -q 'Por qué no pasó'; then echo '=== cuerpo\n7'; else echo '=== cuerpo\n6'; fi",
            Some(0),
            "demostrado",
            2,
            "",
        ),
        (
            "echo '=== rendirse\nes imposible'",
            Some(1),
            "rendido",
            1,
            "es imposible",
        ),
        (
            "echo '=== cuerpo\n6'",
            Some(1),
            "rendido",
            2,
            "misma propuesta",
        ),
        (
            "echo \"=== cuerpo\nlet x = $FIDUS_INTENTO;\n6\"",
            Some(1),
            "rendido",
            3,
            "mismos errores",
        ),
        (
            "echo \"=== cuerpo\n$FIDUS_INTENTO\"",
            Some(1),
            "rendido",
            4,
            "se acabaron",
        ),
        ("exit 9", Some(1), "rendido", 1, "falló"),
        ("sleep 30", Some(1), "rendido", 1, "a tiempo"),
        ("echo hola", Some(1), "rendido", 2, "misma propuesta"),
    ];
    std::thread::scope(|s| {
        for (ia, codigo, fin, intentos, motivo) in casos {
            s.spawn(move || {
                let carpeta = proyecto();
                let max = if motivo == "se acabaron" { "4" } else { "8" };
                let salida = fidus(
                    carpeta.path(),
                    &["bucle", "siete", "--ia", ia, "--max", max, "--espera", "10"],
                );
                let json: serde_json::Value = serde_json::from_slice(&salida.stdout).unwrap();
                assert_eq!(salida.status.code(), codigo, "{ia}: {json}");
                assert_eq!(
                    (&json["fin"], &json["intentos"]),
                    (&fin.into(), &intentos.into()),
                    "{ia}: {json}"
                );
                assert!(
                    json["motivo"].as_str().unwrap_or("").contains(motivo),
                    "{ia}: {json}"
                );
            });
        }
    });
}
