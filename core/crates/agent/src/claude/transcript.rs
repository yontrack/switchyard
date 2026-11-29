//! Transcript records and tailing (`adapter.md` section 5.6).
//!
//! Read-only. Only `user`, `assistant` and `cost-state` records are looked at, and only the
//! fields the contract lists. A record is never copied, stored or logged; the
//! `session-owner` record and every other type are dropped unread. Each complete line, parsed
//! or skipped, counts towards `transcriptActivity`, which reveals nothing of its content.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use switchyard_model::{ModelInfo, TokenCounts, TokenSource};
use switchyard_state::{EpochMs, MachineEvent};

use super::hooks::Soft;
use crate::types::{AdapterNotice, AdapterOutput, MetadataSource, MetadataUpdate, SessionEvidence};

/// Lines longer than this are skipped without being parsed (`adapter.md` section 5.6).
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
/// After this long without the file, `transcriptUnavailable` is raised.
pub const UNAVAILABLE_AFTER_MS: i64 = 30_000;
/// At most one `transcriptActivity` per this many milliseconds.
pub const ACTIVITY_MIN_GAP_MS: i64 = 1_000;
/// Bytes read per `poll`, so one poll stays within a few milliseconds.
const READ_BUDGET: usize = 1024 * 1024;

const INTERRUPT_MARKER: &str = "[Request interrupted by user";
const USER_REJECTED_RESULT: &str = "\"User rejected tool use\"";

// ----- records -----

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_creation: u64,
    pub thinking: Option<u64>,
}

impl Usage {
    fn add(&mut self, other: &Usage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_creation += other.cache_creation;
        self.thinking = match (self.thinking, other.thinking) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
    }

    fn counts(&self, source: TokenSource) -> TokenCounts {
        TokenCounts {
            input: self.input,
            output: self.output,
            cache_read: self.cache_read,
            cache_creation: self.cache_creation,
            thinking: self.thinking,
            source,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AssistantRecord {
    pub message_id: Option<String>,
    pub model: Option<String>,
    pub sidechain: bool,
    pub usage: Usage,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CostStateRecord {
    pub total_cost_usd: Option<f64>,
    pub total_duration_ms: Option<u64>,
    pub total_api_duration_ms: Option<u64>,
    pub has_unknown_model_cost: Option<bool>,
    /// Sum over `modelUsage`; `None` if the record has no `modelUsage`.
    pub tokens: Option<Usage>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Record {
    Event(MachineEvent),
    Assistant(AssistantRecord),
    CostState(CostStateRecord),
}

// ----- raw serde shapes -----

#[derive(Deserialize)]
struct Raw<'a> {
    #[serde(rename = "type", default, borrow)]
    kind: Option<Cow<'a, str>>,
    #[serde(rename = "isSidechain", default)]
    is_sidechain: Soft<bool>,
    #[serde(rename = "toolDenialKind", default, borrow)]
    tool_denial_kind: Option<Cow<'a, str>>,
    #[serde(rename = "toolDenialBeforeRun", default)]
    tool_denial_before_run: Soft<bool>,
    #[serde(rename = "toolUseResult", default, borrow)]
    tool_use_result: Option<&'a serde_json::value::RawValue>,
    #[serde(rename = "interruptedMessageId", default, borrow)]
    interrupted_message_id: Option<&'a serde_json::value::RawValue>,
    #[serde(default, borrow)]
    message: Option<Message<'a>>,
    // cost-state
    #[serde(rename = "totalCostUSD", default)]
    total_cost_usd: Soft<f64>,
    #[serde(rename = "totalDuration", default)]
    total_duration: Soft<f64>,
    #[serde(rename = "totalAPIDuration", default)]
    total_api_duration: Soft<f64>,
    #[serde(rename = "hasUnknownModelCost", default)]
    has_unknown_model_cost: Soft<bool>,
    #[serde(rename = "modelUsage", default)]
    model_usage: Option<HashMap<String, ModelUsage>>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(default, borrow)]
    id: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    model: Option<Cow<'a, str>>,
    #[serde(default)]
    usage: Option<UsageRaw>,
    #[serde(default)]
    content: ContentScan,
}

#[derive(Deserialize)]
struct UsageRaw {
    #[serde(default)]
    input_tokens: Soft<u64>,
    #[serde(default)]
    output_tokens: Soft<u64>,
    #[serde(default)]
    cache_read_input_tokens: Soft<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Soft<u64>,
    #[serde(default)]
    output_tokens_details: Option<OutputDetails>,
}

#[derive(Deserialize)]
struct OutputDetails {
    #[serde(default)]
    thinking_tokens: Soft<u64>,
}

#[derive(Deserialize)]
struct ModelUsage {
    #[serde(rename = "inputTokens", default)]
    input: Soft<u64>,
    #[serde(rename = "outputTokens", default)]
    output: Soft<u64>,
    #[serde(rename = "thinkingTokens", default)]
    thinking: Soft<u64>,
    #[serde(rename = "cacheReadInputTokens", default)]
    cache_read: Soft<u64>,
    #[serde(rename = "cacheCreationInputTokens", default)]
    cache_creation: Soft<u64>,
}

/// Does `message.content` hold a text block that starts with the interrupt marker? Scans the
/// array without keeping any block, so a large `tool_result` is skipped, not copied.
#[derive(Default)]
struct ContentScan {
    interrupted: bool,
}

impl<'de> Deserialize<'de> for ContentScan {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ContentScan;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("message content")
            }
            fn visit_str<E>(self, _: &str) -> Result<ContentScan, E> {
                Ok(ContentScan::default())
            }
            fn visit_unit<E>(self) -> Result<ContentScan, E> {
                Ok(ContentScan::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ContentScan, A::Error> {
                let mut interrupted = false;
                while let Some(block) = seq.next_element::<Elem>()? {
                    interrupted |= block.interrupt;
                }
                Ok(ContentScan { interrupted })
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ContentScan, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(ContentScan::default())
            }
        }
        d.deserialize_any(V)
    }
}

/// A text block that starts with the interrupt marker. Keeps no part of the block.
struct Elem {
    interrupt: bool,
}

/// The first few characters of a string; anything that is not a string reads as empty.
/// The rest of a long string is never copied.
struct Prefix(String);

impl<'de> Deserialize<'de> for Prefix {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Prefix;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any value")
            }
            fn visit_str<E>(self, v: &str) -> Result<Prefix, E> {
                Ok(Prefix(v.chars().take(INTERRUPT_MARKER.len()).collect()))
            }
            fn visit_unit<E>(self) -> Result<Prefix, E> {
                Ok(Prefix(String::new()))
            }
            fn visit_bool<E>(self, _: bool) -> Result<Prefix, E> {
                Ok(Prefix(String::new()))
            }
            fn visit_i64<E>(self, _: i64) -> Result<Prefix, E> {
                Ok(Prefix(String::new()))
            }
            fn visit_u64<E>(self, _: u64) -> Result<Prefix, E> {
                Ok(Prefix(String::new()))
            }
            fn visit_f64<E>(self, _: f64) -> Result<Prefix, E> {
                Ok(Prefix(String::new()))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Prefix, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Prefix(String::new()))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Prefix, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Prefix(String::new()))
            }
        }
        d.deserialize_any(V)
    }
}

impl<'de> Deserialize<'de> for Elem {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Elem;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a content block")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Elem, A::Error> {
                let (mut is_text, mut marker) = (false, false);
                while let Some(key) = map.next_key::<Prefix>()? {
                    match key.0.as_str() {
                        "type" => is_text = map.next_value::<Prefix>()?.0 == "text",
                        "text" => marker = map.next_value::<Prefix>()?.0 == INTERRUPT_MARKER,
                        _ => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                Ok(Elem {
                    interrupt: is_text && marker,
                })
            }
            // Any other element shape is not a text block.
            fn visit_str<E>(self, _: &str) -> Result<Elem, E> {
                Ok(Elem { interrupt: false })
            }
            fn visit_unit<E>(self) -> Result<Elem, E> {
                Ok(Elem { interrupt: false })
            }
        }
        d.deserialize_any(V)
    }
}

fn whole(v: Option<f64>) -> Option<u64> {
    v.filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64)
}

/// One complete line to a record, or `None` if it is another type or unparsable.
pub(crate) fn parse_record(line: &[u8]) -> Option<Record> {
    if !super::hooks::is_json_object(line) {
        return None;
    }
    let raw: Raw = serde_json::from_slice(line).ok()?;
    match raw.kind.as_deref()? {
        "user" => {
            if raw.is_sidechain.0 == Some(true) {
                return None;
            }
            let rejected = raw.tool_denial_kind.as_deref() == Some("user-rejected")
                || raw
                    .tool_use_result
                    .is_some_and(|r| r.get() == USER_REJECTED_RESULT);
            if rejected {
                return Some(Record::Event(MachineEvent::TranscriptRejected {
                    before_run: raw.tool_denial_before_run.0,
                }));
            }
            if raw.message.as_ref().is_some_and(|m| m.content.interrupted) {
                // `interruptedMessageId` is present and not null.
                let has_id = raw
                    .interrupted_message_id
                    .is_some_and(|r| r.get() != "null");
                return Some(Record::Event(MachineEvent::TranscriptInterrupted {
                    has_interrupted_message_id: has_id,
                }));
            }
            None
        }
        "assistant" => {
            let m = raw.message?;
            let u = m.usage?;
            let usage = Usage {
                input: u.input_tokens.0.unwrap_or(0),
                output: u.output_tokens.0.unwrap_or(0),
                cache_read: u.cache_read_input_tokens.0.unwrap_or(0),
                cache_creation: u.cache_creation_input_tokens.0.unwrap_or(0),
                thinking: u.output_tokens_details.and_then(|d| d.thinking_tokens.0),
            };
            Some(Record::Assistant(AssistantRecord {
                message_id: m.id.map(Cow::into_owned),
                model: m.model.map(Cow::into_owned),
                sidechain: raw.is_sidechain.0 == Some(true),
                usage,
            }))
        }
        "cost-state" => {
            let tokens = raw.model_usage.map(|models| {
                let mut sum = Usage::default();
                for m in models.values() {
                    sum.add(&Usage {
                        input: m.input.0.unwrap_or(0),
                        output: m.output.0.unwrap_or(0),
                        cache_read: m.cache_read.0.unwrap_or(0),
                        cache_creation: m.cache_creation.0.unwrap_or(0),
                        thinking: m.thinking.0,
                    });
                }
                sum
            });
            Some(Record::CostState(CostStateRecord {
                total_cost_usd: raw.total_cost_usd.0,
                total_duration_ms: whole(raw.total_duration.0),
                total_api_duration_ms: whole(raw.total_api_duration.0),
                has_unknown_model_cost: raw.has_unknown_model_cost.0,
                tokens,
            }))
        }
        _ => None,
    }
}

/// For one complete transcript line: `transcriptRejected{beforeRun}` or
/// `transcriptInterrupted{hasInterruptedMessageId}` for the two `user` records of
/// `adapter.md` section 5.6, `None` for every other line (including `assistant` and
/// `cost-state`, whose metadata the tailer handles) and for unparsable lines. Pure.
pub fn parse_transcript_line(line: &[u8]) -> Option<MachineEvent> {
    match parse_record(line)? {
        Record::Event(e) => Some(e),
        _ => None,
    }
}

// ----- line splitting -----

/// Splits a byte stream into complete lines, dropping lines over `MAX_LINE_BYTES`.
#[derive(Default)]
struct LineSplitter {
    buf: Vec<u8>,
    skipping: bool,
}

impl LineSplitter {
    /// Feed `data`; call `f` with each complete, non-empty line.
    fn feed(&mut self, data: &[u8], mut f: impl FnMut(&[u8])) {
        let mut rest = data;
        while !rest.is_empty() {
            match rest.iter().position(|b| *b == b'\n') {
                Some(i) => {
                    let (head, tail) = rest.split_at(i);
                    rest = &tail[1..];
                    if self.skipping {
                        self.skipping = false;
                        self.buf.clear();
                        continue;
                    }
                    if self.buf.len() + head.len() > MAX_LINE_BYTES {
                        self.buf.clear();
                        continue;
                    }
                    if self.buf.is_empty() {
                        if !head.is_empty() {
                            f(head);
                        }
                    } else {
                        self.buf.extend_from_slice(head);
                        f(&self.buf);
                        self.buf.clear();
                    }
                }
                None => {
                    if !self.skipping {
                        if self.buf.len() + rest.len() > MAX_LINE_BYTES {
                            self.skipping = true;
                            self.buf.clear();
                        } else {
                            self.buf.extend_from_slice(rest);
                        }
                    }
                    break;
                }
            }
        }
    }
}

// ----- the tailer -----

enum Phase {
    /// The file has not been opened yet; `since` is the time of the first attempt.
    Closed { since: EpochMs },
    /// Reading `[0, end)` for the last `cost-state`.
    Scanning { file: File, end: u64, pos: u64 },
    /// Following the end of the file.
    Tailing { file: File, offset: u64 },
}

pub(crate) struct Tailer {
    /// The transcript, opened when the tailer was made (if it existed) and its length then.
    early: Option<(File, u64)>,
    path: PathBuf,
    phase: Phase,
    splitter: LineSplitter,
    unavailable_sent: bool,
    baseline: Option<CostStateRecord>,
    /// Last record per `message.id` since the baseline.
    messages: HashMap<String, Usage>,
    last_model: Option<String>,
    last_activity_at: Option<EpochMs>,
}

impl Tailer {
    pub(crate) fn new(path: PathBuf, at: EpochMs) -> Self {
        // The file exists, empty, long before the first prompt: open it now and take the end
        // of history here, so a record written between this payload and the first `poll`
        // (up to 200 ms) is a new record, not history.
        let early = File::open(&path).ok().map(|file| {
            let end = file.metadata().map(|m| m.len()).unwrap_or(0);
            (file, end)
        });
        Self {
            early,
            path,
            phase: Phase::Closed { since: at },
            splitter: LineSplitter::default(),
            unavailable_sent: false,
            baseline: None,
            messages: HashMap::new(),
            last_model: None,
            last_activity_at: None,
        }
    }

    pub(crate) fn poll(&mut self, at: EpochMs, out: &mut Vec<AdapterOutput>) {
        if let Phase::Closed { since } = self.phase {
            let opened = match self.early.take() {
                Some((file, end)) => Ok((file, end)),
                None => File::open(&self.path).map(|file| {
                    let end = file.metadata().map(|m| m.len()).unwrap_or(0);
                    (file, end)
                }),
            };
            match opened {
                Ok((file, end)) => {
                    out.push(AdapterOutput::Evidence(SessionEvidence::Transcript));
                    if self.unavailable_sent {
                        out.push(AdapterOutput::Notice(AdapterNotice::TranscriptAvailable));
                    }
                    self.phase = Phase::Scanning { file, end, pos: 0 };
                }
                Err(_) => {
                    if !self.unavailable_sent && at - since >= UNAVAILABLE_AFTER_MS {
                        self.unavailable_sent = true;
                        out.push(AdapterOutput::Notice(AdapterNotice::TranscriptUnavailable));
                    }
                    return;
                }
            }
        }
        if matches!(self.phase, Phase::Scanning { .. }) {
            self.scan_step(out);
        }
        if matches!(self.phase, Phase::Tailing { .. }) {
            self.tail_step(at, out);
        }
    }

    /// Read part of the existing file for the last `cost-state`.
    fn scan_step(&mut self, out: &mut Vec<AdapterOutput>) {
        let Phase::Scanning {
            mut file,
            end,
            mut pos,
        } = std::mem::replace(&mut self.phase, Phase::Closed { since: 0 })
        else {
            return;
        };
        let want = (end - pos).min(READ_BUDGET as u64) as usize;
        let Some(chunk) = read_at(&mut file, pos, want) else {
            // Unreadable: give up on the baseline and follow from the end.
            self.phase = Phase::Tailing { file, offset: end };
            return;
        };
        pos += chunk.len() as u64;
        let mut last = None;
        self.splitter.feed(&chunk, |line| {
            if let Some(Record::CostState(c)) = parse_record(line) {
                last = Some(c);
            }
        });
        if let Some(c) = last {
            self.baseline = Some(c);
        }
        if pos >= end || chunk.is_empty() {
            self.phase = Phase::Tailing { file, offset: end };
            if let Some(b) = self.baseline.clone() {
                out.push(AdapterOutput::Metadata(cost_state_update(&b)));
            }
        } else {
            self.phase = Phase::Scanning { file, end, pos };
        }
    }

    fn tail_step(&mut self, at: EpochMs, out: &mut Vec<AdapterOutput>) {
        let Phase::Tailing { file, offset } = &mut self.phase else {
            return;
        };
        let len = file.metadata().map(|m| m.len()).unwrap_or(*offset);
        if len < *offset {
            // The file shrank: never replay history as transitions.
            *offset = len;
            self.splitter = LineSplitter::default();
            return;
        }
        let want = (len - *offset).min(READ_BUDGET as u64) as usize;
        if want == 0 {
            return;
        }
        let Some(chunk) = read_at(file, *offset, want) else {
            return;
        };
        *offset += chunk.len() as u64;

        let mut lines = 0usize;
        let mut events = Vec::new();
        let mut usage_changed = false;
        let mut cost_updates = Vec::new();
        let messages = &mut self.messages;
        let baseline = &mut self.baseline;
        let last_model = &mut self.last_model;
        let mut model_changed = false;
        self.splitter.feed(&chunk, |line| {
            lines += 1;
            match parse_record(line) {
                Some(Record::Event(e)) => events.push(AdapterOutput::Machine(e)),
                Some(Record::Assistant(a)) => {
                    if let Some(id) = a.message_id {
                        messages.insert(id, a.usage);
                        usage_changed = true;
                    }
                    if !a.sidechain
                        && let Some(m) = a.model
                        && last_model.as_deref() != Some(m.as_str())
                    {
                        *last_model = Some(m);
                        model_changed = true;
                    }
                }
                Some(Record::CostState(c)) => {
                    // Later wins; the baseline moves and the usage since it restarts.
                    cost_updates.push(cost_state_update(&c));
                    *baseline = Some(c);
                    messages.clear();
                    usage_changed = false;
                }
                None => {}
            }
        });
        out.extend(events);
        out.extend(cost_updates.into_iter().map(AdapterOutput::Metadata));
        if usage_changed || model_changed {
            out.push(AdapterOutput::Metadata(
                self.usage_update(usage_changed, model_changed),
            ));
        }
        if lines > 0
            && self
                .last_activity_at
                .is_none_or(|t| at - t >= ACTIVITY_MIN_GAP_MS)
        {
            self.last_activity_at = Some(at);
            out.push(AdapterOutput::Machine(MachineEvent::TranscriptActivity));
        }
    }

    /// Cumulative tokens: the baseline plus the distinct messages since it.
    fn usage_update(&self, with_tokens: bool, with_model: bool) -> MetadataUpdate {
        let mut m = empty_update(MetadataSource::TranscriptUsage);
        if with_tokens {
            let mut sum = self
                .baseline
                .as_ref()
                .and_then(|b| b.tokens)
                .unwrap_or_default();
            for u in self.messages.values() {
                sum.add(u);
            }
            let source = if self.baseline.as_ref().is_some_and(|b| b.tokens.is_some()) {
                TokenSource::CostStatePlusTranscript
            } else {
                TokenSource::Transcript
            };
            m.tokens = Some(sum.counts(source));
        }
        if with_model {
            m.model = self.last_model.clone().map(|id| ModelInfo {
                id,
                display_name: None,
            });
        }
        m
    }
}

fn read_at(file: &mut File, pos: u64, want: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(pos)).ok()?;
    let mut buf = vec![0u8; want];
    let mut got = 0;
    while got < want {
        match file.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    buf.truncate(got);
    Some(buf)
}

pub(crate) fn empty_update(source: MetadataSource) -> MetadataUpdate {
    MetadataUpdate {
        source,
        model: None,
        cost_usd: None,
        cost_final: false,
        cost_incomplete: None,
        tokens: None,
        total_duration_ms: None,
        api_duration_ms: None,
        context_window_size: None,
        context_used_percentage: None,
        rate_limit_five_hour_pct: None,
        rate_limit_seven_day_pct: None,
        cli_version: None,
        observed_permission_mode: None,
    }
}

fn cost_state_update(c: &CostStateRecord) -> MetadataUpdate {
    let mut m = empty_update(MetadataSource::TranscriptCostState);
    m.cost_usd = c.total_cost_usd;
    m.cost_final = true;
    m.cost_incomplete = c.has_unknown_model_cost;
    m.tokens = c.tokens.map(|t| t.counts(TokenSource::CostState));
    m.total_duration_ms = c.total_duration_ms;
    m.api_duration_ms = c.total_api_duration_ms;
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_splitter_handles_partial_lines_and_oversize() {
        let mut s = LineSplitter::default();
        let mut got = Vec::new();
        s.feed(b"{\"a\":1}\n{\"b\"", |l| got.push(l.to_vec()));
        s.feed(b":2}\n\n{\"c\":3}", |l| got.push(l.to_vec()));
        assert_eq!(got, vec![b"{\"a\":1}".to_vec(), b"{\"b\":2}".to_vec()]);
        s.feed(b"\n", |l| got.push(l.to_vec()));
        assert_eq!(got.len(), 3, "the partial line completed");

        let mut s = LineSplitter::default();
        let mut got = 0;
        let big = vec![b'x'; MAX_LINE_BYTES + 10];
        s.feed(&big, |_| got += 1);
        s.feed(b"tail\nok\n", |_| got += 1);
        assert_eq!(got, 1, "only the line after the oversize one is returned");
    }

    #[test]
    fn user_records() {
        let rejected = br#"{"type":"user","toolDenialKind":"user-rejected","toolDenialBeforeRun":true,"message":{"content":[{"type":"tool_result","content":"x"}]}}"#;
        assert_eq!(
            parse_transcript_line(rejected),
            Some(MachineEvent::TranscriptRejected {
                before_run: Some(true)
            })
        );
        let old = br#"{"type":"user","toolUseResult":"User rejected tool use"}"#;
        assert_eq!(
            parse_transcript_line(old),
            Some(MachineEvent::TranscriptRejected { before_run: None })
        );
        let interrupt = br#"{"type":"user","interruptedMessageId":"msg_1","message":{"content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#;
        assert_eq!(
            parse_transcript_line(interrupt),
            Some(MachineEvent::TranscriptInterrupted {
                has_interrupted_message_id: true
            })
        );
        let no_id = br#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
        assert_eq!(
            parse_transcript_line(no_id),
            Some(MachineEvent::TranscriptInterrupted {
                has_interrupted_message_id: false
            })
        );
    }

    #[test]
    fn records_that_are_not_signals_give_none() {
        for line in [
            &br#"{"type":"user","isSidechain":true,"toolDenialKind":"user-rejected"}"#[..],
            br#"{"type":"user","message":{"content":"[Request interrupted by user]"}}"#,
            br#"{"type":"user","message":{"content":[{"type":"text","text":"hello"}]}}"#,
            br#"{"type":"assistant","message":{"id":"m","usage":{"input_tokens":1}}}"#,
            br#"{"type":"cost-state","totalCostUSD":1.0}"#,
            br#"{"type":"session-owner","sessionId":"x"}"#,
            br#"{"type":"api-request","x":1}"#,
            b"not json",
            b"",
            b"{}",
        ] {
            assert_eq!(
                parse_transcript_line(line),
                None,
                "{}",
                String::from_utf8_lossy(line)
            );
        }
    }
}
