//! Observe only transport state, never request or response content.
use std::cell::Cell;
use std::future::Future;

#[derive(Clone, Copy, Default)]
pub struct Dispatch {
    pub attempts: u32,
    pub status: Option<u16>,
}

// Scope to each operation future. Concurrent batch operations can share a task,
// client pool and thread without sharing their observations.
tokio::task_local! { static CURRENT: Cell<Dispatch>; }

pub async fn observe<T>(operation: impl Future<Output = T>) -> (T, Dispatch) {
    CURRENT
        .scope(Cell::default(), async {
            let result = operation.await;
            (result, CURRENT.with(Cell::get))
        })
        .await
}

pub(super) fn started() {
    let _ = CURRENT.try_with(|cell| {
        cell.set(Dispatch {
            attempts: cell.get().attempts.saturating_add(1),
            status: None,
        });
    });
}

pub(super) fn responded(status: u16) {
    let _ = CURRENT.try_with(|cell| {
        cell.set(Dispatch {
            status: Some(status),
            ..cell.get()
        });
    });
}
