//! Reparte trabajos entre varios hilos y devuelve los resultados en el orden original.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;

pub fn repartir<T: Sync, R: Send>(
    trabajos: &[T],
    hilos: usize,
    hacer: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let siguiente = AtomicUsize::new(0);
    let hechos: Mutex<Vec<(usize, Result<R>)>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..hilos.clamp(1, trabajos.len().max(1)) {
            s.spawn(|| {
                loop {
                    let i = siguiente.fetch_add(1, Ordering::Relaxed);
                    let Some(trabajo) = trabajos.get(i) else {
                        break;
                    };
                    let r = hacer(trabajo);
                    hechos
                        .lock()
                        .expect("ningún hilo entra en pánico")
                        .push((i, r));
                }
            });
        }
    });
    let mut hechos = hechos.into_inner().expect("ningún hilo entra en pánico");
    hechos.sort_by_key(|(i, _)| *i);
    hechos.into_iter().map(|(_, r)| r).collect()
}

pub fn hilos_por_defecto() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}
