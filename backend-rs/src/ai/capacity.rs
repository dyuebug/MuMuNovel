//! 模型请求进入网络前取得名额。流关闭、超时及取消都通过 Drop 归还。
use crate::ai::types::AIRequestError;
use crate::tasks::capacity::limits;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicU64, Ordering::Relaxed},
    OnceLock,
};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

#[cfg(feature = "postgres")]
pub mod shared;

#[derive(Clone, Copy)]
pub enum Provider {
    OpenAi = 0,
    Anthropic = 1,
    Gemini = 2,
}

struct Gate {
    providers: [Semaphore; 3],
    total: Semaphore,
    queue: Semaphore,
}

static GATE: OnceLock<Gate> = OnceLock::new();
static IN_FLIGHT: AtomicU64 = AtomicU64::new(0);
static UNAVAILABLE: AtomicU64 = AtomicU64::new(0);
struct Active;
impl Drop for Active {
    fn drop(&mut self) {
        IN_FLIGHT.fetch_sub(1, Relaxed);
    }
}

#[cfg(feature = "postgres")]
fn unavailable() -> AIRequestError {
    UNAVAILABLE.fetch_add(1, Relaxed);
    AIRequestError::new("model_capacity_unavailable")
}

static REJECTED: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicU64 = AtomicU64::new(0);
static FINISHED: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);
static ELAPSED_MS: AtomicU64 = AtomicU64::new(0);

impl Gate {
    fn new(total: usize, provider: usize, queue: usize) -> Self {
        Self {
            providers: std::array::from_fn(|_| Semaphore::new(provider)),
            total: Semaphore::new(total),
            queue: Semaphore::new(queue),
        }
    }

    async fn run<T>(
        &self,
        provider: Provider,
        request: impl std::future::Future<Output = Result<T, AIRequestError>>,
    ) -> Result<T, AIRequestError> {
        let waiting = self.queue.try_acquire().map_err(|_| busy())?;
        let acquire = async {
            let family = self.providers[provider as usize]
                .acquire()
                .await
                .map_err(|_| busy())?;
            let global = self.total.acquire().await.map_err(|_| busy())?;
            #[cfg(feature = "postgres")]
            let shared = shared::acquire(provider as i32).await?;
            #[cfg(not(feature = "postgres"))]
            let shared = ();
            Ok::<_, AIRequestError>((family, global, shared))
        };
        let (_family, _global, _shared) =
            tokio::time::timeout(Duration::from_secs(limits().wait_seconds as u64), acquire)
                .await
                .map_err(|_| busy())??;
        drop(waiting);
        IN_FLIGHT.fetch_add(1, Relaxed);
        let _active = Active;
        STARTED.fetch_add(1, Relaxed);
        let start = Instant::now();
        #[cfg(feature = "postgres")]
        let result = match _shared {
            Some(mut permit) => tokio::select! {
                result = request => result,
                error = permit.lost() => Err(error),
            },
            None => request.await,
        };
        #[cfg(not(feature = "postgres"))]
        let result = request.await;
        ELAPSED_MS.fetch_add(start.elapsed().as_millis() as u64, Relaxed);
        FINISHED.fetch_add(1, Relaxed);
        if result.is_err() {
            ERRORS.fetch_add(1, Relaxed);
        }
        result
    }
}

fn busy() -> AIRequestError {
    REJECTED.fetch_add(1, Relaxed);
    AIRequestError::new("model_capacity_exceeded")
}

fn gate() -> &'static Gate {
    GATE.get_or_init(|| Gate::new(limits().model, limits().provider, limits().queue))
}

pub async fn run<T>(
    provider: Provider,
    request: impl std::future::Future<Output = Result<T, AIRequestError>>,
) -> Result<T, AIRequestError> {
    gate().run(provider, request).await
}

pub fn snapshot() -> Value {
    let g = gate();
    #[cfg(feature = "postgres")]
    let cluster = shared::enabled();
    #[cfg(not(feature = "postgres"))]
    let cluster = false;
    json!({"in_flight":IN_FLIGHT.load(Relaxed),
        "shared_quota":cluster,"unavailable":UNAVAILABLE.load(Relaxed),
        "waiting":limits().queue-g.queue.available_permits(),
        "rejected":REJECTED.load(Relaxed),"started":STARTED.load(Relaxed),
        "finished":FINISHED.load(Relaxed),"errors":ERRORS.load(Relaxed),
        "elapsed_ms":ELAPSED_MS.load(Relaxed)})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn queue_is_bounded_and_cancellation_releases_capacity() {
        let gate = Gate::new(2, 1, 1);
        {
            let mut running = Box::pin(gate.run::<()>(Provider::OpenAi, std::future::pending()));
            assert!(futures::poll!(&mut running).is_pending());
            let mut queued = Box::pin(gate.run::<()>(Provider::OpenAi, std::future::pending()));
            assert!(futures::poll!(&mut queued).is_pending());
            assert!(gate.run(Provider::OpenAi, async { Ok(()) }).await.is_err());
            assert_eq!(gate.total.available_permits(), 1);
        }
        assert_eq!(gate.total.available_permits(), 2);
        assert!(gate.run(Provider::OpenAi, async { Ok(()) }).await.is_ok());
    }
}
