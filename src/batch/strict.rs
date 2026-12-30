use super::{BatchFile, BatchOperationResult, BatchProcessor, BatchResult};
use crate::engine::dispatch::{self, Dispatch};
use crate::error::Error;
use std::collections::HashSet;
use std::future::Future;
use std::sync::OnceLock;

pub(super) struct Receipt {
    id: String,
    pub(super) blocked: OnceLock<()>,
    dispatch: OnceLock<(Dispatch, bool)>,
}

const fn dispatch_label(state: Dispatch) -> &'static str {
    match (state.attempts, state.status) {
        (0, _) => "not_sent",
        (_, Some(_)) => "responded",
        (_, None) => "unknown",
    }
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
                blocked: OnceLock::new(),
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
        let mut result = if let Some(receipt) = self.receipts.get(index) {
            let (result, state) = dispatch::observe(std::pin::pin!(operation)).await;
            self.check_guards(&receipt.id, result.response.as_deref());
            let _ = receipt.dispatch.set((state, result.response.is_some()));
            result
        } else {
            operation.await
        };
        // Captures and receipt metadata are complete before releasing the body.
        if self.summary_only {
            result.response = None;
        }
        result
    }

    pub(crate) const fn summary_only(mut self, enabled: bool) -> Self {
        self.summary_only = enabled;
        self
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
        let (state, had_response) = observation.copied().unwrap_or_default();
        let dispatch = dispatch_label(state);
        let outcome = match (observation, result.success, had_response) {
            (None, _, _) if result.error.as_deref() == Some(super::guard::FAILED) => "guard_failed",
            (None, _, _) => "skipped",
            (_, true, _) => "success",
            (_, false, true) => "capture_failed",
            _ if self.collections.contains_key(&receipt.id)
                || self.projection.reads.contains_key(&receipt.id) =>
            {
                "incomplete"
            }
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
    #[tokio::test]
    async fn only_summary_mode_releases_responses_after_capture() {
        for summary in [false, true] {
            let mut processor =
                BatchProcessor::new(super::super::BatchConfig::default()).summary_only(summary);
            let batch: BatchFile =
                serde_json::from_str(r#"{"operations":[{"id":"a","args":["read"]}]}"#).unwrap();
            processor.require_ids(&batch).unwrap();
            let result = processor
                .record_operation(0, async {
                    BatchOperationResult {
                        operation: batch.operations[0].clone(),
                        success: false,
                        error: Some("capture failed".into()),
                        response: Some("body".into()),
                        duration: std::time::Duration::ZERO,
                    }
                })
                .await;
            assert_eq!(result.response.as_deref(), (!summary).then_some("body"));
            let mut row = serde_json::json!({});
            processor.add_receipt(0, &result, &mut row);
            assert_eq!(row["outcome"], "capture_failed");
        }
    }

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
