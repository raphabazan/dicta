//! No content is stored here. Monetary amounts are integer billionths of USD.
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PRICE_VERSION: &str = "openai-standard-2026-12-19";
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageRecord {
    pub request_id: String,
    pub provider_request_id: Option<String>,
    pub source_id: Option<String>,
    pub timestamp: i64,
    pub stage: String,
    pub model: String,
    pub status: u16,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub cache_write_tokens: i64,
    pub output_tokens: i64,
    pub reasoning_tokens: i64,
    pub audio_ms: i64,
    pub characters: i64,
    pub search_calls: i64,
    pub cost_nanos: Option<i64>,
    pub basis: String,
    pub price_version: String,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct UsageSummary {
    pub requests: i64,
    pub failed_requests: i64,
    pub unknown_requests: i64,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub audio_ms: i64,
    pub characters: i64,
    pub search_calls: i64,
    pub cost_nanos: i64,
    pub legacy_entries: i64,
    pub by_stage: Vec<UsageStage>,
    pub recent: Vec<UsageRecord>,
}
#[derive(Clone, Debug, Serialize)]
pub struct UsageStage {
    pub stage: String,
    pub requests: i64,
    pub cost_nanos: i64,
    pub unknown_requests: i64,
}

fn number(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0).max(0)
}

fn cache_writes(details: &Value, total: i64) -> Option<(i64, i64)> {
    if details.is_null() {
        // Dicta requests the provider's default 30-minute cache lifetime.
        return Some((total, 0));
    }
    let short = details["ttl_30m_tokens"].as_i64()?;
    let long = details["ttl_12h_tokens"].as_i64()?;
    (short >= 0 && long >= 0 && short.checked_add(long) == Some(total)).then_some((short, long))
}

pub fn reported_model<'a>(value: &'a Value, requested: &str) -> Option<&'a str> {
    let model = value["model"].as_str()?;
    let suffix = model.strip_prefix(requested)?;
    let date_snapshot = suffix.len() == 11
        && suffix.bytes().enumerate().all(|(index, byte)| {
            if [0, 5, 8].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
    (suffix.is_empty() || date_snapshot).then_some(model)
}
pub fn record(
    model: &str,
    stage: &str,
    status: u16,
    request_id: Option<String>,
    source: Option<&str>,
) -> UsageRecord {
    UsageRecord {
        model: model.into(),
        stage: stage.into(),
        status,
        request_id: request_id.unwrap_or_else(crate::dictation::new_id),
        source_id: source.map(str::to_string),
        timestamp: crate::now_ms(),
        price_version: PRICE_VERSION.into(),
        basis: "unknown".into(),
        ..UsageRecord::default()
    }
}

pub fn response(mut row: UsageRecord, value: &Value) -> UsageRecord {
    let usage = &value["usage"];
    row.input_tokens = number(&usage["input_tokens"]);
    row.cached_tokens = number(&usage["input_tokens_details"]["cached_tokens"]);
    row.cache_write_tokens = number(&usage["input_tokens_details"]["cache_write_tokens"]);
    row.output_tokens = number(&usage["output_tokens"]);
    row.reasoning_tokens = number(&usage["output_tokens_details"]["reasoning_tokens"]);
    row.search_calls = value["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|v| v["type"] == "web_search_call")
        .count() as i64;
    let valid = [
        &usage["input_tokens"],
        &usage["output_tokens"],
        &usage["input_tokens_details"]["cached_tokens"],
        &usage["input_tokens_details"]["cache_write_tokens"],
    ]
    .iter()
    .all(|v| v.as_i64().is_some_and(|n| n >= 0));
    let uncached = row
        .input_tokens
        .checked_sub(row.cached_tokens)
        .and_then(|tokens| tokens.checked_sub(row.cache_write_tokens));
    if let Some(uncached) = uncached.filter(|&tokens| valid && tokens >= 0) {
        row.basis = "provider_tokens_unpriced".into();
        let rates = match row.model.as_str() {
            "gpt-6.1-sol" => Some((2000, 100, 2500, 5000, 10000)),
            "gpt-6-luna" => Some((100, 10, 125, 250, 500)),
            _ => None,
        };
        if !value["model"].is_null() && reported_model(value, &row.model).is_none() {
            return row;
        }
        let Some((short, long)) = cache_writes(
            &usage["input_tokens_details"]["cache_write_tokens_details"],
            row.cache_write_tokens,
        ) else {
            return row;
        };
        // The app requests Standard processing. A different returned tier is explicit unknown.
        let tier = &value["service_tier"];
        let standard_tier = tier.is_null() || matches!(tier.as_str(), Some("default" | "standard"));
        if let Some((mut input, mut cached, mut write_short, mut write_long, mut output)) =
            rates.filter(|_| standard_tier)
        {
            if row.input_tokens > 272_000 {
                input *= 2;
                cached *= 2;
                write_short *= 2;
                write_long *= 2;
                output = output * 3 / 2;
            }
            let total = i128::from(uncached) * input
                + i128::from(row.cached_tokens) * cached
                + i128::from(short) * write_short
                + i128::from(long) * write_long
                + i128::from(row.output_tokens) * output
                + i128::from(row.search_calls) * 10_000_000;
            if let Ok(cost) = i64::try_from(total) {
                row.cost_nanos = Some(cost);
                row.basis = "provider_tokens".into();
            }
        }
    }
    row
}
pub fn audio(mut row: UsageRecord, milliseconds: i64, value: &Value) -> UsageRecord {
    row.audio_ms = milliseconds.max(0);
    if !(200..300).contains(&row.status) {
        return row;
    }
    let rate = match row.model.as_str() {
        "whisper-1" => 100,
        "gpt-transcribe" => 75,
        _ => return row,
    };
    if value.get("model").is_some_and(|model| model != &row.model) {
        return row;
    }
    let basis = if let Some(receipt) = value.get("usage") {
        let Some(seconds) = receipt["seconds"].as_f64() else {
            return row;
        };
        let reported_ms = (seconds * 1000.0).round();
        if receipt["type"] != "duration" || seconds < 0.0 || reported_ms >= (i64::MAX / rate) as f64
        {
            return row;
        }
        row.audio_ms = reported_ms as i64;
        "provider_audio_duration"
    } else {
        "audio_duration"
    };
    row.cost_nanos = row.audio_ms.checked_mul(rate);
    if row.cost_nanos.is_some() {
        row.basis = basis.into();
    }
    row
}
#[cfg(test)]
fn speech(mut row: UsageRecord, text: &str) -> UsageRecord {
    row.characters = text.chars().count() as i64;
    if (200..300).contains(&row.status) && row.model == "tts-1" {
        row.cost_nanos = Some(row.characters * 15_000);
        row.basis = "characters".into();
    }
    row
}

pub fn realtime_speech(mut row: UsageRecord, response: &Value) -> UsageRecord {
    let usage = &response["usage"];
    let input = &usage["input_token_details"];
    let output = &usage["output_token_details"];
    let counts = [
        &usage["input_tokens"],
        &usage["output_tokens"],
        &input["text_tokens"],
        &input["cached_tokens"],
        &output["text_tokens"],
        &output["audio_tokens"],
    ];
    if let [Some(input_total), Some(output_total), Some(text_in), Some(cached), Some(text_out), Some(audio_out)] =
        counts.map(|value| {
            value
                .as_i64()
                .filter(|&count| (0..=1_000_000).contains(&count))
        })
    {
        row.input_tokens = input_total;
        row.output_tokens = output_total;
        row.cached_tokens = cached;
        row.reasoning_tokens = number(&output["reasoning_tokens"]);
        if text_in == input_total && cached <= text_in && text_out + audio_out == output_total {
            row.cost_nanos =
                Some((text_in - cached) * 600 + cached * 60 + text_out * 2400 + audio_out * 20_000);
            row.basis = "provider_tokens".into();
            row.price_version = PRICE_VERSION.into();
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_reports_known_model_ids_from_provider_receipts() {
        let speech = crate::models::SPEECH;
        let transcription = crate::models::FILE_TRANSCRIPTION;
        assert_eq!(reported_model(&json!({}), speech), None);
        assert_eq!(
            reported_model(&json!({"model": speech}), transcription),
            None
        );
        assert_eq!(
            reported_model(&json!({"model": transcription}), transcription),
            Some(transcription)
        );
    }
    #[test]
    fn counts_full_input_cache_output_and_search_without_double_counting_reasoning() {
        let row = response(
            record("gpt-6.1-sol", "command", 200, None, None),
            &json!({"usage":{"input_tokens":1000,"input_tokens_details":{"cached_tokens":400,"cache_write_tokens":0},"output_tokens":100,"output_tokens_details":{"reasoning_tokens":50}},"output":[{"type":"web_search_call"}]}),
        );
        assert_eq!(row.cost_nanos, Some(12_240_000));
        assert_eq!(row.reasoning_tokens, 50);
    }
    #[test]
    fn long_context_prices_apply_to_the_entire_request() {
        let row = response(
            record("gpt-6-luna", "command", 200, None, None),
            &json!({"usage":{"input_tokens":300000,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens":1000}}),
        );
        assert_eq!(row.cost_nanos, Some(60_750_000));
    }
    #[test]
    fn tiny_luna_requests_do_not_round_down_to_zero() {
        let row = response(
            record("gpt-6-luna", "command", 200, None, None),
            &json!({"usage":{"input_tokens":1,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens":1}}),
        );
        assert_eq!(row.cost_nanos, Some(600));
    }
    #[test]
    fn missing_usage_and_unknown_tiers_are_not_zero_cost() {
        assert_eq!(
            response(record("gpt-6-luna", "command", 200, None, None), &json!({})).cost_nanos,
            None
        );
        assert_eq!(
            response(
                record("gpt-6-luna", "command", 200, None, None),
                &json!({"service_tier":"priority","usage":{"input_tokens":100,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens":10}})
            )
            .cost_nanos,
            None
        );
    }
    #[test]
    fn audio_without_receipt_estimates_each_uploaded_millisecond_including_overlap() {
        assert_eq!(
            audio(
                record("whisper-1", "asr", 200, None, None),
                60_500,
                &json!({})
            )
            .cost_nanos,
            Some(6_050_000)
        );
        let estimate = audio(
            record("gpt-transcribe", "asr", 200, None, None),
            60_000,
            &json!({}),
        );
        assert_eq!(estimate.cost_nanos, Some(4_500_000));
        assert_eq!(estimate.basis, "audio_duration");
    }
    #[test]
    fn transcription_uses_provider_duration_and_keeps_invalid_receipts_unpriced() {
        let row = record("gpt-transcribe", "asr", 200, None, None);
        let receipt = json!({"usage": {"type": "duration", "seconds": 5.125}});
        let measured = audio(row.clone(), 4500, &receipt);
        assert_eq!(measured.audio_ms, 5125);
        assert_eq!(measured.cost_nanos, Some(384_375));
        assert_eq!(measured.basis, "provider_audio_duration");
        for value in [
            json!({"usage": {"type": "duration", "seconds": -0.0001}}),
            json!({"usage": {"type": "duration", "seconds": "5"}}),
            json!({"usage": {"type": "duration", "seconds": 1e25}}),
            json!({"usage": {"type": "duration", "seconds": 1e15}}),
            json!({"usage": {"type": "tokens", "seconds": 5}}),
            json!({"model": "unexpected", "usage": receipt["usage"]}),
            json!({"usage": null}),
        ] {
            let unpriced = audio(row.clone(), 4500, &value);
            assert_eq!(unpriced.audio_ms, 4500);
            assert_eq!(unpriced.cost_nanos, None);
            assert_eq!(unpriced.basis, "unknown");
        }
        assert_eq!(
            audio(
                record("gpt-transcribe", "asr", 503, None, None),
                4500,
                &receipt
            )
            .cost_nanos,
            None
        );
    }
    #[test]
    fn speech_uses_unicode_characters_instead_of_utf8_bytes() {
        assert_eq!(
            speech(record("tts-1", "tts", 200, None, None), "Olá 🎙").cost_nanos,
            Some(75_000)
        );
    }
    #[test]
    fn cache_writes_are_priced_separately_and_invalid_usage_stays_unknown() {
        let mut value = json!({"usage":{"input_tokens":100,"input_tokens_details":{"cached_tokens":30,"cache_write_tokens":20},"output_tokens":10}});
        assert_eq!(
            response(record("gpt-6.1-sol", "command", 200, None, None), &value).cost_nanos,
            Some(253_000)
        );
        for details in [
            json!({"cached_tokens":30}),
            json!({"cached_tokens":-1,"cache_write_tokens":0}),
            json!({"cached_tokens":99,"cache_write_tokens":20}),
        ] {
            value["usage"]["input_tokens_details"] = details;
            assert_eq!(
                response(record("gpt-6.1-sol", "command", 200, None, None), &value).cost_nanos,
                None
            );
        }
    }

    #[test]
    fn splits_cache_writes_by_the_reported_lifetime() {
        let mut value = json!({
            "model": "gpt-6.1-sol-2026-12-01",
            "usage": {"input_tokens":100,"input_tokens_details":{
                "cached_tokens":30,"cache_write_tokens":20,
                "cache_write_tokens_details":{"ttl_30m_tokens":8,"ttl_12h_tokens":12}
            },"output_tokens":10}
        });
        let quoted =
            |value: &Value| response(record("gpt-6.1-sol", "command", 200, None, None), value);
        assert_eq!(quoted(&value).cost_nanos, Some(283_000));
        assert_eq!(quoted(&value).price_version, PRICE_VERSION);
        assert_eq!(
            reported_model(&value, "gpt-6.1-sol"),
            Some("gpt-6.1-sol-2026-12-01")
        );
        value["usage"]["input_tokens_details"]["cache_write_tokens_details"]["ttl_12h_tokens"] =
            json!(13);
        assert_eq!(quoted(&value).cost_nanos, None);
    }

    #[test]
    fn does_not_price_unexpected_models_or_overflowing_receipts() {
        let mut value = json!({"model":"unknown","usage":{"input_tokens":20,
            "input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens":10}});
        let quoted =
            |value: &Value| response(record("gpt-6-luna", "command", 200, None, None), value);
        assert_eq!(quoted(&value).cost_nanos, None);
        assert_eq!(reported_model(&value, "gpt-6-luna"), None);
        value["model"] = json!("gpt-6-luna");
        value["usage"]["input_tokens"] = json!(i64::MAX);
        assert_eq!(quoted(&value).cost_nanos, None);
    }
}
