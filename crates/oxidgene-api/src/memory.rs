//! Handing back to the system, after a burst of requests, the free memory
//! they left in the allocator's arenas (see `oxidgene_service::memory` for
//! the allocator settings and the release after a background job).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use oxidgene_service::memory::release_free_memory;

/// The requests the process is serving.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
/// The requests the process has started serving.
static STARTED: AtomicU64 = AtomicU64::new(0);
/// The releases [`release_when_idle`] has made, for its test.
static RELEASES: AtomicU64 = AtomicU64::new(0);

/// How long the process serves no request before [`release_when_idle`]
/// hands back what the last ones freed.
pub const IDLE_RELEASE_DELAY: Duration = Duration::from_millis(500);

/// Middleware handing back to the system, once the process has served no
/// request for [`IDLE_RELEASE_DELAY`], the free memory requests left in the
/// allocator's arenas.
///
/// A request reading a whole tree — the statistics, the anomalies, the
/// duplicates, a deep pedigree — decodes every projection, tens of megabytes
/// in allocations far below
/// [`MMAP_THRESHOLD`](oxidgene_service::memory::MMAP_THRESHOLD), spread over
/// the arenas of the threads that served it. Freed, they stay in those arenas: on a tree of
/// 10,000 persons the server held some 100 MB more after a statistics page
/// than before it, and kept it, each tree-wide page adding its own share.
/// One release after a burst of requests gives it back, a walk over the
/// arenas costing milliseconds, and never runs while requests keep coming.
pub async fn release_when_idle(request: Request, next: Next) -> Response {
    let _serving = Serving::start();
    next.run(request).await
}

/// One request being served, counted until it is answered or dropped — a
/// client gone before the answer must not leave the process busy forever.
struct Serving;

impl Serving {
    fn start() -> Self {
        STARTED.fetch_add(1, Ordering::AcqRel);
        IN_FLIGHT.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if IN_FLIGHT.fetch_sub(1, Ordering::AcqRel) != 1 {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let started = STARTED.load(Ordering::Acquire);
        runtime.spawn(async move {
            tokio::time::sleep(IDLE_RELEASE_DELAY).await;
            let idle = IN_FLIGHT.load(Ordering::Acquire) == 0
                && STARTED.load(Ordering::Acquire) == started;
            if idle {
                RELEASES.fetch_add(1, Ordering::AcqRel);
                // A failed join is a panic of the release itself, which has
                // nothing to report.
                let _ = tokio::task::spawn_blocking(release_free_memory).await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use axum::Router;
    use axum::body::Body;
    use axum::routing::get;
    use tower::ServiceExt as _;

    /// The idle releases since `before`, once a quiet period has passed.
    async fn releases_after_quiet(before: u64) -> u64 {
        tokio::time::sleep(IDLE_RELEASE_DELAY * 3).await;
        RELEASES.load(Ordering::Acquire) - before
    }

    #[tokio::test]
    async fn a_burst_of_requests_ends_in_one_release_and_none_runs_while_requests_come() {
        let app = Router::new()
            .route("/", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(release_when_idle));
        let request = || Request::builder().uri("/").body(Body::empty()).unwrap();
        let before = RELEASES.load(Ordering::Acquire);
        for _ in 0..5 {
            app.clone().oneshot(request()).await.unwrap();
            tokio::time::sleep(IDLE_RELEASE_DELAY / 10).await;
        }
        assert_eq!(
            RELEASES.load(Ordering::Acquire),
            before,
            "released mid-burst"
        );
        assert_eq!(releases_after_quiet(before).await, 1);
    }
}
