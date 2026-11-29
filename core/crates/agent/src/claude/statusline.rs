//! Status line payloads (`adapter.md` section 5.7): the live model, cost and context.
//!
//! Token fields of the status line describe the current context window only, so they are
//! never used for `tokens` (spike section 4).

use serde::Deserialize;

use super::hooks::{ModelField, Soft};
use crate::types::{MetadataSource, MetadataUpdate};

#[derive(Deserialize)]
struct Body {
    #[serde(default)]
    session_id: Soft<String>,
    #[serde(default)]
    transcript_path: Soft<String>,
    #[serde(default)]
    model: Soft<ModelField>,
    #[serde(default)]
    version: Soft<String>,
    #[serde(default)]
    cost: Option<Cost>,
    #[serde(default)]
    context_window: Option<Context>,
    #[serde(default)]
    rate_limits: Option<RateLimits>,
}

#[derive(Deserialize)]
struct Cost {
    #[serde(default)]
    total_cost_usd: Soft<f64>,
    #[serde(default)]
    total_duration_ms: Soft<f64>,
    #[serde(default)]
    total_api_duration_ms: Soft<f64>,
}

#[derive(Deserialize)]
struct Context {
    #[serde(default)]
    context_window_size: Soft<f64>,
    #[serde(default)]
    used_percentage: Soft<f64>,
}

#[derive(Deserialize)]
struct RateLimits {
    #[serde(default)]
    five_hour: Option<Window>,
    #[serde(default)]
    seven_day: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    #[serde(default)]
    used_percentage: Soft<f64>,
}

/// What a status line body carries. Small and owned; the body itself is dropped.
pub(crate) struct ParsedStatusLine {
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub update: MetadataUpdate,
}

fn whole(v: Option<f64>) -> Option<u64> {
    v.filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64)
}

/// `None` if the body is not a JSON object.
pub(crate) fn parse_status_line(body: &[u8]) -> Option<ParsedStatusLine> {
    if !super::hooks::is_json_object(body) {
        return None;
    }
    let b: Body = serde_json::from_slice(body).ok()?;
    let mut update = super::transcript::empty_update(MetadataSource::StatusLine);
    update.model = b.model.0.and_then(ModelField::into_info);
    update.cli_version = b.version.0.filter(|s| !s.is_empty());
    if let Some(c) = b.cost {
        update.cost_usd = c.total_cost_usd.0.filter(|n| n.is_finite());
        update.total_duration_ms = whole(c.total_duration_ms.0);
        update.api_duration_ms = whole(c.total_api_duration_ms.0);
    }
    if let Some(c) = b.context_window {
        update.context_window_size = whole(c.context_window_size.0);
        update.context_used_percentage = c.used_percentage.0.filter(|n| n.is_finite());
    }
    if let Some(r) = b.rate_limits {
        update.rate_limit_five_hour_pct = r
            .five_hour
            .and_then(|w| w.used_percentage.0)
            .filter(|n| n.is_finite());
        update.rate_limit_seven_day_pct = r
            .seven_day
            .and_then(|w| w.used_percentage.0)
            .filter(|n| n.is_finite());
    }
    Some(ParsedStatusLine {
        session_id: b.session_id.0,
        transcript_path: b.transcript_path.0,
        update,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_fields_of_the_contract_and_tolerates_nulls() {
        let p = parse_status_line(
            br#"{"session_id":"s","transcript_path":"/t.jsonl","model":{"id":"m1","display_name":"M 1"},
                "version":"2.1.326","cost":{"total_cost_usd":0.5,"total_duration_ms":1200,"total_api_duration_ms":300.0},
                "context_window":{"context_window_size":200000,"used_percentage":null},
                "rate_limits":{"five_hour":{"used_percentage":21},"seven_day":{"used_percentage":5.5}}}"#,
        )
        .unwrap();
        assert_eq!(p.session_id.as_deref(), Some("s"));
        assert_eq!(p.transcript_path.as_deref(), Some("/t.jsonl"));
        let u = p.update;
        assert_eq!(u.model.unwrap().display_name.as_deref(), Some("M 1"));
        assert_eq!(u.cli_version.as_deref(), Some("2.1.326"));
        assert_eq!(u.cost_usd, Some(0.5));
        assert!(!u.cost_final);
        assert_eq!(
            (u.total_duration_ms, u.api_duration_ms),
            (Some(1200), Some(300))
        );
        assert_eq!(u.context_window_size, Some(200_000));
        assert_eq!(u.context_used_percentage, None);
        assert_eq!(u.rate_limit_five_hour_pct, Some(21.0));
        assert_eq!(u.rate_limit_seven_day_pct, Some(5.5));
        assert!(u.tokens.is_none(), "status line tokens are not cumulative");
    }

    #[test]
    fn refuses_non_objects() {
        assert!(parse_status_line(b"[]").is_none());
        assert!(parse_status_line(b"nope").is_none());
    }
}
