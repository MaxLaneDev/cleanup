use rayon::{ThreadPool, ThreadPoolBuilder, prelude::*};
use std::sync::LazyLock;

pub(crate) const LIMIT: usize = 4;

pub(crate) fn pool() -> Option<&'static ThreadPool> {
    static POOL: LazyLock<Option<ThreadPool>> = LazyLock::new(|| {
        ThreadPoolBuilder::new()
            .num_threads(std::thread::available_parallelism().map_or(2, |n| n.get().min(LIMIT)))
            .thread_name(|i| format!("cleanup-io-{i}"))
            .build()
            .ok()
    });
    POOL.as_ref()
}

// Indexed collection keeps results in preview order, not completion order.
pub(crate) fn map<T: Send, R: Send, I>(
    enabled: bool,
    input: I,
    job: impl Fn(T) -> R + Sync + Send,
) -> Vec<R>
where
    I: IntoIterator<Item = T> + IntoParallelIterator<Item = T> + Send,
    <I as IntoParallelIterator>::Iter: IndexedParallelIterator,
{
    if enabled && let Some(pool) = pool() {
        pool.install(|| input.into_par_iter().map(job).collect())
    } else {
        input.into_iter().map(job).collect()
    }
}
