mod bucle;
mod cache;
mod config;
mod contrato;
mod examinar;
mod mutantes;
mod paralelo;
mod proceso;
mod propuesta;
mod proyecto;
mod verus;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use bucle::Fin;
use cache::Cache;
use config::{Blanco, Config};
use contrato::Pieza;
use examinar::{Defecto, Examen, Mesa};
use paralelo::repartir;
use propuesta::{Propuesta, Respuesta};
use proyecto::{Proyecto, Seleccion, etiqueta};
use verus::{Veredicto, Verus};

/// No da por bueno el código de una IA hasta que Verus demuestra que cumple su contrato.
///
/// Sale con 0 si quedó demostrado, 1 si se rechazó o la IA se rindió, y 2 si algo falló.
#[derive(Parser)]
#[command(name = "cargo fidus", bin_name = "cargo fidus", version)]
struct Cli {
    #[arg(long, global = true, default_value = "fidus.toml")]
    config: PathBuf,
    #[command(subcommand)]
    orden: Orden,
}

#[derive(Subcommand)]
enum Orden {
    /// Busca contratos imposibles o demasiado flojos, y errores que dejarían pasar.
    Examinar {
        /// `[contrato::]pieza`. Sin nada, todas.
        pieza: Option<String>,
        /// Cuántos errores a propósito probar en cada pieza ya demostrada.
        #[arg(long, default_value_t = 40)]
        mutantes: usize,
        #[command(flatten)]
        trabajo: Trabajo,
    },
    /// Aprueba el contrato tal como está. Lo corre una persona, después de leerlo.
    Sellar {
        /// Nombre del contrato, sin carpeta ni extensión.
        contrato: String,
        #[command(flatten)]
        trabajo: Trabajo,
    },
    /// Muestra lo que recibiría la IA para una pieza.
    Pedido {
        /// `[contrato::]pieza[.variante]`
        pieza: String,
        #[command(flatten)]
        nota: Nota,
    },
    /// Revisa una propuesta una sola vez y responde en JSON.
    Verificar {
        /// `[contrato::]pieza[.variante]`
        pieza: String,
        /// Archivo con la propuesta, o `-` para leerla de la entrada.
        propuesta: PathBuf,
        /// Si pasa, guárdala como aceptada.
        #[arg(long)]
        aceptar: bool,
        #[command(flatten)]
        limite: Limite,
    },
    /// Pide a la IA, verifica y le devuelve los errores hasta que pase o se rinda.
    Bucle {
        /// `[contrato::]pieza[.variante]`
        pieza: String,
        /// Comando que lee el pedido por la entrada y escribe la propuesta en la salida.
        #[arg(long)]
        ia: String,
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(1..))]
        max: u32,
        /// Segundos que se espera a la IA en cada intento.
        #[arg(long, default_value_t = 600)]
        espera: u64,
        /// Dónde anotar cada intento. Por defecto, `target/fidus-intentos.jsonl`.
        #[arg(long)]
        bitacora: Option<PathBuf>,
        #[command(flatten)]
        nota: Nota,
        #[command(flatten)]
        limite: Limite,
    },
    /// Revisa todas las piezas y variantes, solo lo que cambió. Para mientras trabajas.
    Revisar {
        #[command(flatten)]
        trabajo: Trabajo,
    },
    /// Demuestra todo desde cero y escribe los archivos que se compilan.
    Generar {
        #[command(flatten)]
        trabajo: Trabajo,
    },
    /// La compuerta para CI: demuestra todo desde cero y falla si un archivo no es lo demostrado.
    Comprobar {
        #[command(flatten)]
        trabajo: Trabajo,
    },
}

#[derive(Args)]
struct Nota {
    /// Algo más que decirle a la IA, por ejemplo qué algoritmo quieres. No cambia el contrato.
    #[arg(long)]
    nota: Option<String>,
}

#[derive(Args)]
struct Limite {
    /// Segundos que puede tardar Verus.
    #[arg(long, default_value_t = 60)]
    limite: u64,
}

#[derive(Args)]
struct Trabajo {
    /// Cuántos Verus a la vez.
    #[arg(long, default_value_t = paralelo::hilos_por_defecto())]
    hilos: usize,
    #[command(flatten)]
    limite: Limite,
}

fn main() -> ExitCode {
    // Cargo llama a `cargo-fidus fidus ...`.
    let argumentos = std::env::args_os()
        .enumerate()
        .filter(|(i, a)| !(*i == 1 && a == "fidus"))
        .map(|(_, a)| a);
    match correr(&Cli::parse_from(argumentos)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn abrir_verus(config: &Config, limite: &Limite) -> Result<Verus> {
    let verus = Verus::nuevo(Duration::from_secs(limite.limite))?;
    verus.exigir(&config.verus)?;
    Ok(verus)
}

fn correr(cli: &Cli) -> Result<bool> {
    let config = Config::leer(&cli.config)?;
    match &cli.orden {
        Orden::Examinar {
            pieza,
            mutantes,
            trabajo,
        } => examinar(&config, pieza.as_deref(), *mutantes, trabajo),
        Orden::Sellar { contrato, trabajo } => {
            let proyecto = config
                .proyectos
                .iter()
                .find(|p| p.nombre() == contrato)
                .with_context(|| format!("fidus.toml no tiene el contrato `{contrato}`"))?;
            sellar(&config, proyecto, trabajo)
        }
        Orden::Pedido { pieza, nota } => {
            let Blanco {
                proyecto, pieza, ..
            } = config.blanco(pieza)?;
            proyecto.contrato.exigir_sello()?;
            let aceptadas = proyecto.aceptadas()?;
            let sel = proyecto.seleccion(&aceptadas);
            print!(
                "{}",
                bucle::pedido(&proyecto.contrato, pieza, &sel, nota.nota.as_deref())
            );
            Ok(true)
        }
        Orden::Verificar {
            pieza,
            propuesta,
            aceptar,
            limite,
        } => {
            let Blanco {
                proyecto,
                pieza,
                variante,
            } = config.blanco(pieza)?;
            proyecto.contrato.exigir_sello()?;
            let verus = abrir_verus(&config, limite)?;
            let Respuesta::Propuesta(propuesta) = Propuesta::leer(&leer(propuesta)?)? else {
                bail!("la propuesta dice que se rinde");
            };
            let aceptadas = proyecto.aceptadas()?;
            let sel = proyecto.seleccion(&aceptadas);
            let veredicto = proyecto.evaluar(&verus, pieza, &propuesta, &sel)?;
            println!("{}", serde_json::to_string_pretty(&veredicto)?);
            let pasa = matches!(veredicto, Veredicto::Demostrado { .. });
            if pasa && *aceptar {
                proyecto.guardar(pieza, &variante, &propuesta)?;
            }
            Ok(pasa)
        }
        Orden::Bucle {
            pieza,
            ia,
            max,
            espera,
            bitacora,
            nota,
            limite,
        } => {
            let Blanco {
                proyecto,
                pieza,
                variante,
            } = config.blanco(pieza)?;
            proyecto.contrato.exigir_sello()?;
            let verus = abrir_verus(&config, limite)?;
            let aceptadas = proyecto.aceptadas()?;
            let opciones = bucle::Opciones {
                nombre: &etiqueta(&pieza.nombre, &variante),
                ia,
                nota: nota.nota.as_deref(),
                maximo: *max,
                limite_ia: Duration::from_secs(*espera),
                bitacora: &bitacora
                    .clone()
                    .unwrap_or_else(|| config.raiz.join("target/fidus-intentos.jsonl")),
            };
            let sel = proyecto.seleccion(&aceptadas);
            let fin = bucle::correr(proyecto, &verus, pieza, &sel, &opciones)?;
            println!("{}", serde_json::to_string_pretty(&fin)?);
            let Fin::Demostrado { propuesta, .. } = fin else {
                return Ok(false);
            };
            proyecto.guardar(pieza, &variante, &propuesta)?;
            Ok(true)
        }
        Orden::Revisar { trabajo } => revisar(&config, trabajo),
        Orden::Generar { trabajo } => cerrar(&config, trabajo, |proyecto, armado| {
            std::fs::write(&proyecto.salida, &armado.texto)
                .with_context(|| format!("no pude escribir {}", proyecto.salida.display()))
        }),
        Orden::Comprobar { trabajo } => cerrar(&config, trabajo, |proyecto, armado| {
            proyecto.comparar(armado)
        }),
    }
}

/// Solo se puede sellar un contrato que alguien podría cumplir.
fn sellar(config: &Config, proyecto: &Proyecto, trabajo: &Trabajo) -> Result<bool> {
    let verus = abrir_verus(config, &trabajo.limite)?;
    let mesa = Mesa {
        proyecto,
        verus: &verus,
        cache: &Cache::abrir(&config.raiz, &verus)?,
        hilos: trabajo.hilos,
    };
    let piezas: Vec<&Pieza> = proyecto.contrato.piezas.iter().collect();
    let sin_propuestas = Seleccion::new();
    let defectos = repartir(&piezas, trabajo.hilos, |p| mesa.defecto(p, &sin_propuestas))?;
    let mut sirve = true;
    for (pieza, defecto) in piezas.iter().zip(defectos) {
        if let Some(defecto) = defecto {
            sirve = false;
            println!("{}::{}", proyecto.nombre(), pieza.nombre);
            contar_defecto(&defecto)?;
        }
    }
    if sirve {
        println!("sellado en {}", proyecto.contrato.sellar()?.display());
    } else {
        println!("no se selló");
    }
    Ok(sirve)
}

fn revisar(config: &Config, trabajo: &Trabajo) -> Result<bool> {
    let verus = abrir_verus(config, &trabajo.limite)?;
    let cache = Cache::abrir(&config.raiz, &verus)?;
    let mut todo_bien = true;
    for proyecto in &config.proyectos {
        proyecto.contrato.exigir_sello()?;
        let aceptadas = proyecto.aceptadas()?;
        let sel = proyecto.seleccion(&aceptadas);
        let tareas = tareas(proyecto, &aceptadas);
        let veredictos = repartir(&tareas, trabajo.hilos, |(pieza, _, propuesta)| {
            let trampas = propuesta.trampas();
            if !trampas.is_empty() {
                return Ok((Veredicto::Trampa { errores: trampas }, false));
            }
            cache.verificar(&verus, &proyecto.armar_para(pieza, propuesta, &sel))
        })?;
        for ((pieza, variante, _), (veredicto, guardado)) in tareas.iter().zip(veredictos) {
            let nombre = format!(
                "{}::{}",
                proyecto.nombre(),
                etiqueta(&pieza.nombre, variante)
            );
            if matches!(veredicto, Veredicto::Demostrado { .. }) {
                let origen = if guardado { " (sin cambios)" } else { "" };
                println!("✔ {nombre}{origen}");
            } else {
                todo_bien = false;
                println!("✘ {nombre}\n{}", serde_json::to_string_pretty(&veredicto)?);
            }
        }
        for pieza in &proyecto.contrato.piezas {
            if !sel.contains_key(pieza.nombre.as_str()) {
                todo_bien = false;
                let falta = etiqueta(&pieza.nombre, proyecto.elegida(&pieza.nombre));
                println!("✘ {}::{falta}: falta", proyecto.nombre());
            }
        }
    }
    Ok(todo_bien)
}

fn tareas<'a>(
    proyecto: &'a Proyecto,
    aceptadas: &'a proyecto::Aceptadas,
) -> Vec<(&'a Pieza, &'a str, &'a Propuesta)> {
    proyecto
        .contrato
        .piezas
        .iter()
        .flat_map(|pieza| {
            aceptadas
                .get(&pieza.nombre)
                .into_iter()
                .flatten()
                .map(move |(variante, p)| (pieza, variante.as_str(), p))
        })
        .collect()
}

/// Demuestra desde cero cada archivo final y las variantes que no se eligieron. No usa la caché.
fn cerrar(
    config: &Config,
    trabajo: &Trabajo,
    terminar: impl Fn(&Proyecto, &contrato::Armado) -> Result<()>,
) -> Result<bool> {
    let verus = abrir_verus(config, &trabajo.limite)?;
    for proyecto in &config.proyectos {
        proyecto.contrato.exigir_sello()?;
        let aceptadas = proyecto.aceptadas()?;
        let (armado, funciones) = proyecto
            .armar_completo(&verus, &aceptadas)
            .with_context(|| format!("contrato `{}`", proyecto.nombre()))?;
        let sel = proyecto.seleccion(&aceptadas);
        let mut otras = tareas(proyecto, &aceptadas);
        otras.retain(|(pieza, variante, _)| *variante != proyecto.elegida(&pieza.nombre));
        repartir(
            &otras,
            trabajo.hilos,
            |(pieza, variante, propuesta)| match proyecto.evaluar(&verus, pieza, propuesta, &sel)? {
                Veredicto::Demostrado { .. } => Ok(()),
                otro => bail!(
                    "la variante `{}` no pasa: {}",
                    etiqueta(&pieza.nombre, variante),
                    serde_json::to_string_pretty(&otro)?
                ),
            },
        )?;
        terminar(proyecto, &armado)?;
        println!(
            "✔ {}: {funciones} demostraciones, 0 errores; además, {} variantes sin elegir",
            proyecto.salida.display(),
            otras.len()
        );
    }
    println!("Verus {}, sin axiomas propios", verus.version);
    Ok(true)
}

fn examinar(
    config: &Config,
    pieza: Option<&str>,
    mutantes: usize,
    trabajo: &Trabajo,
) -> Result<bool> {
    let verus = abrir_verus(config, &trabajo.limite)?;
    let cache = Cache::abrir(&config.raiz, &verus)?;
    let blancos: Vec<(&Proyecto, &Pieza)> = match pieza {
        Some(p) => {
            let b = config.blanco(p)?;
            vec![(b.proyecto, b.pieza)]
        }
        None => config
            .proyectos
            .iter()
            .flat_map(|p| p.contrato.piezas.iter().map(move |z| (p, z)))
            .collect(),
    };
    let mut posible = true;
    for (proyecto, pieza) in blancos {
        let aceptadas = proyecto.aceptadas()?;
        let mesa = Mesa {
            proyecto,
            verus: &verus,
            cache: &cache,
            hilos: trabajo.hilos,
        };
        let examen = mesa.examinar(pieza, &proyecto.seleccion(&aceptadas), mutantes)?;
        posible &= examen.defecto.is_none();
        contar(proyecto, &examen)?;
    }
    Ok(posible)
}

fn contar_defecto(defecto: &Defecto) -> Result<()> {
    match defecto {
        Defecto::Contradictorio => println!(
            "  ✘ ningún dato cumple el `requires`: así cualquier código quedaría demostrado"
        ),
        Defecto::NoCompila(errores) => println!(
            "  ✘ el contrato tiene un error:\n{}",
            serde_json::to_string_pretty(errores)?
        ),
    }
    Ok(())
}

fn contar(proyecto: &Proyecto, examen: &Examen) -> Result<()> {
    println!("{}::{}", proyecto.nombre(), examen.pieza);
    if let Some(defecto) = &examen.defecto {
        return contar_defecto(defecto);
    }
    for flojo in &examen.flojos {
        println!("  ! una función que solo devuelve `{flojo}` ya cumple el contrato");
    }
    if examen.flojos.is_empty() {
        println!("  ✔ ninguna respuesta de relleno lo cumple");
    }
    if let Some(m) = &examen.mutantes {
        println!(
            "  {} errores a propósito rechazados, {} aceptados, {} sin contar",
            m.rechazados,
            m.vivos.len(),
            m.sin_contar
        );
        for vivo in &m.vivos {
            println!("  ! pasó {vivo}");
        }
    }
    Ok(())
}

fn leer(ruta: &Path) -> Result<String> {
    if ruta == Path::new("-") {
        let mut texto = String::new();
        std::io::stdin().read_to_string(&mut texto)?;
        return Ok(texto);
    }
    std::fs::read_to_string(ruta).with_context(|| format!("no pude leer {}", ruta.display()))
}
