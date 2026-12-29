//! An authenticated response may select a local diagnostic, never supply its text.
use crate::{
    config::models::{ApiConfig, ErrorReasonContract},
    error::Error,
    logging::SecretContext,
};

pub(super) struct Response<'a> {
    pub url: &'a str,
    pub operation: &'a str,
    pub status: reqwest::StatusCode,
    pub content_type: Option<&'a str>,
    pub body: &'a [u8],
}

impl Response<'_> {
    pub fn annotate(
        &self,
        error: &mut Error,
        config: Option<&ApiConfig>,
        secrets: &SecretContext,
        binary: bool,
    ) {
        if binary || !self.status.is_client_error() || !secrets.is_authenticated() {
            return;
        }
        let Some((code, message)) = config.and_then(|api| self.reason(&api.error_reasons)) else {
            return;
        };
        let text = format!("{code} - {message}");
        if secrets.redact_secrets_in_text(&text) != text
            || secrets.is_secret(code)
            || secrets.is_secret(message)
        {
            return;
        }
        let Error::Internal {
            message: summary,
            context: Some(context),
            ..
        } = error
        else {
            return;
        };
        *summary = format!("{summary} ({text})").into();
        if let Some(details) = &mut context.details {
            details["reason_code"] = code.into();
            details["reason_message"] = message.into();
        }
    }

    fn reason<'a>(&self, contracts: &'a [ErrorReasonContract]) -> Option<(&'a str, &'a str)> {
        if contracts.is_empty() || self.body.len() > 4096 || !is_json(self.content_type?) {
            return None;
        }
        let contract = self.contract(contracts)?;
        let key = reason_key(self.body, &contract.pointer)?;
        let (code, message) = contract.codes.get_key_value(&key)?;
        valid_reason(code, message).then_some((code, message))
    }

    fn contract<'a>(
        &self,
        contracts: &'a [ErrorReasonContract],
    ) -> Option<&'a ErrorReasonContract> {
        let origin = reqwest::Url::parse(self.url)
            .ok()?
            .origin()
            .ascii_serialization();
        let mut matches = contracts.iter().filter(|c| {
            c.origin == origin
                && c.operation_id == self.operation
                && c.status == self.status.as_u16()
        });
        let contract = matches.next()?;
        if matches.next().is_some() || !contract.pointer.starts_with('/') {
            return None;
        }
        Some(contract)
    }
}

fn reason_key(body: &[u8], pointer: &str) -> Option<String> {
    let json = crate::response_json::parse(std::str::from_utf8(body).ok()?).ok()?;
    json.as_object()?;
    Some(json.pointer(pointer)?.as_str()?.to_owned())
}

fn valid_reason(code: &str, message: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && !message.trim().is_empty()
        && message.len() <= 160
        && !message.chars().any(char::is_control)
}

fn is_json(value: &str) -> bool {
    let (media, parameter) = value
        .split_once(';')
        .map_or((value, None), |(m, p)| (m, Some(p.trim())));
    media.trim().eq_ignore_ascii_case("application/json")
        && parameter.is_none_or(|p| p.eq_ignore_ascii_case("charset=utf-8"))
}
