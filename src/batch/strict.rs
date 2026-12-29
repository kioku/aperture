use super::{BatchFile, BatchOperationResult, BatchProcessor, BatchResult};
use crate::engine::dispatch::{self, Dispatch};
use crate::error::Error;
use std::collections::HashSet;
use std::future::Future;
use std::sync::OnceLock;

pub(super) struct Receipt {
    id: String,
    dispatch: OnceLock<Dispatch>,
}

impl BatchProcessor {
    pub(crate) fn require_ids(&mut self, batch: &BatchFile) -> Result<(), Error> {
        if batch.operations.is_empty() {
            return Err(Error::validation_error(
                "Strict batches require at least one operation",
            ));
        }
        let mut ids = HashSet::new();
        for operation in &batch.operations {
            let id = operation.id.as_deref().unwrap_or_default();
            if id.trim().is_empty() || !ids.insert(id) {
                return Err(Error::validation_error(
                    "Strict batches require a unique, nonblank id on every operation",
                ));
            }
            self.receipts.push(Receipt {
                id: id.to_owned(),
                dispatch: OnceLock::new(),
            });
        }
        Ok(())
    }

    pub(super) async fn record_operation(
        &self,
        index: usize,
        operation: impl Future<Output = BatchOperationResult>,
    ) -> BatchOperationResult {
        let Some(receipt) = self.receipts.get(index) else {
            return operation.await;
        };
        let (result, state) = dispatch::observe(std::pin::pin!(operation)).await;
        let _ = receipt.dispatch.set(state);
        result
    }

    pub(crate) fn check_coverage(&self, result: &BatchResult) -> Result<(), Error> {
        if self.receipts.is_empty() {
            return Ok(());
        }
        let expected = self.receipts.iter().map(|r| Some(r.id.as_str()));
        let actual = result.results.iter().map(|r| r.operation.id.as_deref());
        if !actual.eq(expected) {
            return Err(Error::validation_error(
                "Incomplete batch results. Reconcile writes before retrying",
            ));
        }
        Ok(())
    }

    pub(crate) fn add_receipt(
        &self,
        index: usize,
        result: &BatchOperationResult,
        row: &mut serde_json::Value,
    ) {
        let Some(receipt) = self.receipts.get(index) else {
            return;
        };
        let observation = receipt.dispatch.get();
        let state = observation.copied().unwrap_or_default();
        let dispatch = match (state.attempts, state.status) {
            (0, _) => "not_sent",
            (_, Some(_)) => "responded",
            (_, None) => "unknown",
        };
        let outcome = match (observation, result.success, result.response.is_some()) {
            (None, _, _) => "skipped",
            (_, true, _) => "success",
            (_, false, true) => "capture_failed",
            _ if self.collections.contains_key(&receipt.id) => "incomplete",
            _ => "failed",
        };
        row["dispatch"] = dispatch.into();
        row["attempts"] = state.attempts.into();
        row["http_status"] = state.status.into();
        row["outcome"] = outcome.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_result_is_not_success() {
        let mut p = BatchProcessor::new(super::super::BatchConfig::default());
        let file = serde_json::from_str(r#"{"operations":[{"id":"a","args":["read"]}]}"#).unwrap();
        p.require_ids(&file).unwrap();
        let empty = BatchResult {
            results: vec![],
            total_duration: std::time::Duration::ZERO,
            success_count: 0,
            failure_count: 0,
        };
        assert!(p.check_coverage(&empty).is_err());
    }
}
