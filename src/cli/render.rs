//! Rendering layer for [`ExecutionResult`](crate::invocation::ExecutionResult) values.
//!
//! Converts structured execution results into user-facing output
//! (stdout) in the requested format (JSON, YAML, table). This module
//! owns API response rendering writes.

use crate::cache::models::CachedCommand;
use crate::cli::OutputFormat;
use crate::constants;
use crate::engine::executor::apply_jq_filter_with_diagnostics;
use crate::error::Error;
use crate::invocation::ExecutionResult;
use crate::output::write_stdout_line;
use crate::utils::to_kebab_case;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::io::Write as _;
use tabled::{Table, Tabled};

/// Maximum number of rows to display in table format to prevent memory exhaustion.
const MAX_TABLE_ROWS: usize = 1000;

// Table structures for tabled crate
struct TableRow {
    key: String,
    value: String,
}

impl Tabled for TableRow {
    const LENGTH: usize = 2;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        vec![Cow::Borrowed(&self.key), Cow::Borrowed(&self.value)]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![Cow::Borrowed("Key"), Cow::Borrowed("Value")]
    }
}

struct KeyValue {
    key: String,
    value: String,
}

impl Tabled for KeyValue {
    const LENGTH: usize = 2;

    fn fields(&self) -> Vec<Cow<'_, str>> {
        vec![Cow::Borrowed(&self.key), Cow::Borrowed(&self.value)]
    }

    fn headers() -> Vec<Cow<'static, str>> {
        vec![Cow::Borrowed("Key"), Cow::Borrowed("Value")]
    }
}

/// Renders an [`ExecutionResult`] to stdout in the given format.
///
/// # Errors
///
/// Returns an error if JQ filtering or serialization fails.
pub fn render_result(
    result: &ExecutionResult,
    format: &OutputFormat,
    jq_filter: Option<&str>,
) -> Result<(), Error> {
    render_result_with_binary_destination(result, format, jq_filter, None)
}

/// Renders text normally or writes a binary result to its explicit destination.
///
/// # Errors
///
/// Returns an error for incompatible binary options, formatting failures, or output I/O failures.
pub fn render_result_with_binary_destination(
    result: &ExecutionResult,
    format: &OutputFormat,
    jq_filter: Option<&str>,
    output_file: Option<&str>,
) -> Result<(), Error> {
    match result {
        ExecutionResult::Success {
            body,
            diagnostics_sensitive,
            ..
        }
        | ExecutionResult::Cached {
            body,
            diagnostics_sensitive,
            ..
        } => {
            render_text_body(body, format, jq_filter, *diagnostics_sensitive)?;
        }
        ExecutionResult::Binary { body, .. } => {
            write_binary_response(body, output_file)?;
        }
        ExecutionResult::DryRun { request_info } => {
            render_dry_run(request_info)?;
        }
        ExecutionResult::Empty => {}
    }
    Ok(())
}

fn render_text_body(
    body: &str,
    format: &OutputFormat,
    jq_filter: Option<&str>,
    diagnostics_sensitive: bool,
) -> Result<(), Error> {
    if body.is_empty() {
        return Ok(());
    }
    format_and_print(body, format, jq_filter, false, diagnostics_sensitive).map(|_| ())
}

fn render_dry_run(request_info: &Value) -> Result<(), Error> {
    let output = serde_json::to_string_pretty(request_info).map_err(|e| {
        Error::serialization_error(format!("Failed to serialize dry run info: {e}"))
    })?;
    write_stdout_line(&output)
}

fn write_binary_response(body: &[u8], output_file: Option<&str>) -> Result<(), Error> {
    let destination = output_file.ok_or_else(|| {
        Error::validation_error("Binary responses require --output-file PATH or --output-file -")
    })?;
    if destination == "-" {
        let mut stdout = std::io::stdout().lock();
        return stdout
            .write_all(body)
            .and_then(|()| stdout.flush())
            .map_err(|error| binary_output_error(&error, "stdout"));
    }

    crate::atomic::atomic_write_sync(std::path::Path::new(destination), body)
        .map_err(|error| binary_output_error(&error, "output file"))
}

/// Destinations and wrapped I/O displays are untrusted operation diagnostics.
/// Preserve the finite OS error category, not a filename or arbitrary error text.
fn binary_output_error(error: &std::io::Error, target: &'static str) -> Error {
    Error::io_error(format!(
        "Failed to write binary response to {target} ({:?}; destination omitted)",
        error.kind()
    ))
    .with_suggestion("Check the output destination, parent directory and write permissions.")
}

/// Renders an [`ExecutionResult`] to a `String` instead of stdout.
///
/// Used by the batch processor when capturing output.
///
/// # Errors
///
/// Returns an error if JQ filtering or serialization fails.
pub fn render_result_to_string(
    result: &ExecutionResult,
    format: &OutputFormat,
    jq_filter: Option<&str>,
) -> Result<Option<String>, Error> {
    match result {
        ExecutionResult::Success {
            body,
            diagnostics_sensitive,
            ..
        }
        | ExecutionResult::Cached {
            body,
            diagnostics_sensitive,
            ..
        } => {
            if body.is_empty() {
                return Ok(None);
            }
            format_and_print(body, format, jq_filter, true, *diagnostics_sensitive)
        }
        ExecutionResult::Binary { .. } => Err(Error::validation_error(
            "Binary responses cannot be rendered or captured as text",
        )),
        ExecutionResult::DryRun { request_info } => {
            let output = serde_json::to_string_pretty(request_info).map_err(|e| {
                Error::serialization_error(format!("Failed to serialize dry run info: {e}"))
            })?;
            Ok(Some(output))
        }
        ExecutionResult::Empty => Ok(None),
    }
}

pub(crate) fn render_batch_execution_result(
    result: &ExecutionResult,
    output_format: &OutputFormat,
    jq_filter: Option<&str>,
    suppress_output: bool,
    operation: &crate::batch::BatchOperation,
) -> Result<String, Error> {
    if suppress_output {
        let output = render_result_to_string(result, output_format, jq_filter)?;
        return Ok(output.unwrap_or_default());
    }

    render_result(result, output_format, jq_filter)?;

    Ok(format!(
        "Successfully executed operation: {}",
        operation
            .id
            .as_deref()
            .unwrap_or(crate::constants::DEFAULT_OPERATION_NAME)
    ))
}

/// Renders extended examples for a command to stdout.
///
/// # Errors
///
/// Returns an error when writing to stdout fails for a reason other than a
/// broken pipe.
pub fn render_examples(api_name: &str, operation: &CachedCommand) -> Result<(), Error> {
    let operation_name = crate::docs::DocumentationGenerator::effective_operation(operation);
    let examples = crate::docs::DocumentationGenerator::canonical_examples(api_name, operation);
    let mut output = String::new();

    writeln!(&mut output, "Command: {operation_name}\n").expect("writing to String cannot fail");

    if let Some(ref summary) = operation.summary {
        writeln!(&mut output, "Description: {summary}\n").expect("writing to String cannot fail");
    }

    writeln!(
        &mut output,
        "Method: {} {}\n",
        operation.method, operation.path
    )
    .expect("writing to String cannot fail");

    writeln!(&mut output, "Examples:\n").expect("writing to String cannot fail");
    for (i, example) in examples.iter().enumerate() {
        writeln!(&mut output, "{}. {}", i + 1, example.description)
            .expect("writing to String cannot fail");
        writeln!(&mut output, "   {}", example.command_line)
            .expect("writing to String cannot fail");
        if let Some(ref explanation) = example.explanation {
            writeln!(&mut output, "   {explanation}").expect("writing to String cannot fail");
        }
        writeln!(&mut output).expect("writing to String cannot fail");
    }

    // Additional helpful information
    if operation.parameters.is_empty() {
        return write_stdout_line(output.trim_end());
    }

    writeln!(&mut output, "Parameters:").expect("writing to String cannot fail");
    for param in &operation.parameters {
        let required = if param.required { " (required)" } else { "" };
        let param_type = param.schema_type.as_deref().unwrap_or("string");
        writeln!(
            &mut output,
            "  --{}{} [{}]",
            to_kebab_case(&param.name),
            required,
            param_type
        )
        .expect("writing to String cannot fail");

        let Some(ref desc) = param.description else {
            continue;
        };
        writeln!(&mut output, "      {desc}").expect("writing to String cannot fail");
    }
    writeln!(&mut output).expect("writing to String cannot fail");

    if operation.request_body.is_some() {
        writeln!(&mut output, "Request Body:").expect("writing to String cannot fail");
        writeln!(&mut output, "  --body JSON (required)").expect("writing to String cannot fail");
        writeln!(&mut output, "      JSON data to send in the request body")
            .expect("writing to String cannot fail");
    }

    write_stdout_line(output.trim_end())
}

// ── Internal helpers ────────────────────────────────────────────────

/// Core formatting logic shared by `render_result` and `render_result_to_string`.
fn render_json_output(processed_text: &str, capture_output: bool) -> Result<Option<String>, Error> {
    let output = crate::response_json::parse_optional(processed_text)?
        .and_then(|json_value| serde_json::to_string_pretty(&json_value).ok())
        .unwrap_or_else(|| processed_text.to_string());

    if capture_output {
        return Ok(Some(output));
    }

    write_stdout_line(&output)?;
    Ok(None)
}

fn render_yaml_output(processed_text: &str, capture_output: bool) -> Result<Option<String>, Error> {
    let output = crate::response_json::parse_optional(processed_text)?
        .and_then(|json_value| serde_yaml::to_string(&json_value).ok())
        .unwrap_or_else(|| processed_text.to_string());

    if capture_output {
        return Ok(Some(output));
    }

    write_stdout_line(&output)?;
    Ok(None)
}

fn render_table_output(
    processed_text: &str,
    capture_output: bool,
) -> Result<Option<String>, Error> {
    let Some(json_value) = crate::response_json::parse_optional(processed_text)? else {
        return output_or_capture(processed_text, capture_output);
    };

    print_as_table(&json_value, capture_output)
}

fn format_and_print(
    response_text: &str,
    output_format: &OutputFormat,
    jq_filter: Option<&str>,
    capture_output: bool,
    diagnostics_sensitive: bool,
) -> Result<Option<String>, Error> {
    let processed_text = if let Some(filter) = jq_filter {
        apply_jq_filter_with_diagnostics(response_text, filter, diagnostics_sensitive)?
    } else {
        response_text.to_string()
    };

    match output_format {
        OutputFormat::Json => render_json_output(&processed_text, capture_output),
        OutputFormat::Yaml => render_yaml_output(&processed_text, capture_output),
        OutputFormat::Table => render_table_output(&processed_text, capture_output),
    }
}

/// Prints items as a numbered list.
fn print_numbered_list(items: &[Value], capture_output: bool) -> Result<Option<String>, Error> {
    if capture_output {
        let mut output = String::new();
        for (i, item) in items.iter().enumerate() {
            writeln!(&mut output, "{}: {}", i, format_value_for_table(item))
                .expect("writing to String cannot fail");
        }
        return Ok(Some(output.trim_end().to_string()));
    }

    for (i, item) in items.iter().enumerate() {
        write_stdout_line(&format!("{}: {}", i, format_value_for_table(item)))?;
    }
    Ok(None)
}

/// Helper to output or capture a message.
fn output_or_capture(message: &str, capture_output: bool) -> Result<Option<String>, Error> {
    if capture_output {
        return Ok(Some(message.to_string()));
    }
    write_stdout_line(message)?;
    Ok(None)
}

/// Prints JSON data as a formatted table.
#[allow(clippy::unnecessary_wraps, clippy::too_many_lines)]
fn print_as_table(json_value: &Value, capture_output: bool) -> Result<Option<String>, Error> {
    match json_value {
        Value::Array(items) => render_array_as_table(items, capture_output),
        Value::Object(obj) => render_object_as_table(obj, capture_output),
        _ => {
            let formatted = format_value_for_table(json_value);
            output_or_capture(&formatted, capture_output)
        }
    }
}

fn render_array_as_table(items: &[Value], capture_output: bool) -> Result<Option<String>, Error> {
    if items.is_empty() {
        return output_or_capture(constants::EMPTY_ARRAY, capture_output);
    }

    if items.len() > MAX_TABLE_ROWS {
        return output_or_capture(
            &format_large_collection_message("Array", items.len()),
            capture_output,
        );
    }

    let Some(Value::Object(_)) = items.first() else {
        return print_numbered_list(items, capture_output);
    };

    let table_data = collect_table_data(items);
    if table_data.is_empty() {
        return print_numbered_list(items, capture_output);
    }

    let rows = build_table_rows(&table_data);
    let table = Table::new(&rows);
    output_or_capture(&table.to_string(), capture_output)
}

fn render_object_as_table(
    obj: &serde_json::Map<String, Value>,
    capture_output: bool,
) -> Result<Option<String>, Error> {
    if obj.len() > MAX_TABLE_ROWS {
        return output_or_capture(
            &format_large_collection_message("Object", obj.len()),
            capture_output,
        );
    }

    let rows: Vec<KeyValue> = obj
        .iter()
        .map(|(key, value)| KeyValue {
            key: key.clone(),
            value: format_value_for_table(value),
        })
        .collect();

    let table = Table::new(&rows);
    output_or_capture(&table.to_string(), capture_output)
}

fn collect_table_data(items: &[Value]) -> Vec<BTreeMap<String, String>> {
    let mut table_data: Vec<BTreeMap<String, String>> = Vec::new();

    for item in items {
        let Value::Object(obj) = item else {
            continue;
        };
        let mut row = BTreeMap::new();
        for (key, value) in obj {
            row.insert(key.clone(), format_value_for_table(value));
        }
        table_data.push(row);
    }

    table_data
}

fn build_table_rows(table_data: &[BTreeMap<String, String>]) -> Vec<TableRow> {
    let mut rows = Vec::new();
    for (i, row) in table_data.iter().enumerate() {
        if i > 0 {
            rows.push(TableRow {
                key: "---".to_string(),
                value: "---".to_string(),
            });
        }
        for (key, value) in row {
            rows.push(TableRow {
                key: key.clone(),
                value: value.clone(),
            });
        }
    }
    rows
}

fn format_large_collection_message(kind: &str, size: usize) -> String {
    format!(
        "{kind} too large: {size} {} (max {} for table display)\nUse --format json or --jq to process the full data",
        if kind == "Array" { "items" } else { "fields" },
        MAX_TABLE_ROWS
    )
}

/// Formats a JSON value for display in a table cell.
fn format_value_for_table(value: &Value) -> String {
    match value {
        Value::Null => constants::NULL_VALUE.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => {
            if arr.len() <= 3 {
                format!(
                    "[{}]",
                    arr.iter()
                        .map(format_value_for_table)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            } else {
                format!("[{} items]", arr.len())
            }
        }
        Value::Object(obj) => {
            if obj.len() <= 2 {
                format!(
                    "{{{}}}",
                    obj.iter()
                        .map(|(k, v)| format!("{}: {}", k, format_value_for_table(v)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            } else {
                format!("{{object with {} fields}}", obj.len())
            }
        }
    }
}
