//! V1 history journal reading and translation.
//!
//! V1 appends one JSON object per line and skips corrupt lines on load. Reading
//! is deliberately separate from importing: a survey counts the lines without
//! keeping any text, and records are parsed only when the owner chose to carry
//! history. Imported records are marked legacy/unknown delivery and never gain
//! undo authority (that behaviour belongs to the store, not to this module).

use serde_json::Value;

use crate::source::SourceFile;
use crate::v1;

/// Counts over a V1 history file, with no text retained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistorySurvey {
    /// Non-empty lines seen.
    pub lines: usize,
    /// Lines that parsed into an object with a usable id and original.
    pub valid: usize,
    /// Lines that did not parse, or parsed into unusable records.
    pub corrupt: usize,
    /// Parsable records V1 would never have written (empty id or original).
    pub empty: usize,
}

/// One V1 history record, kept in memory only when history is carried.
#[derive(Clone, Debug)]
pub struct ParsedRecord {
    /// Stable id: V1's own id, or a digest of the line when it had none.
    pub id: String,
    /// Seconds since the Unix epoch, best effort (see `stored_timestamp`).
    pub timestamp: i64,
    /// The V1 strength name, kept as the task identity.
    pub task_id: Option<String>,
    /// The V1 `mode` value, kept for the report.
    pub mode: Option<String>,
    /// The owner's original selection.
    pub original: String,
    /// The correction V1 produced.
    pub corrected: Option<String>,
    /// A coarse target application name.
    pub target_app: Option<String>,
    /// Whether the user undid this correction in V1.
    pub undone: bool,
    /// V1's `ts` string exactly as stored.
    ///
    /// V1 wrote a naive local timestamp with no offset, so the absolute instant
    /// is ambiguous; the string is preserved and the epoch value is best effort.
    pub stored_timestamp: String,
}

/// Count the records in a history file without keeping any text.
pub fn survey(file: Option<&SourceFile>) -> HistorySurvey {
    let Some(file) = file else {
        return HistorySurvey::default();
    };
    let text = String::from_utf8_lossy(&file.bytes);
    let mut survey = HistorySurvey::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        survey.lines += 1;
        match serde_json::from_str::<Value>(trimmed) {
            Ok(value) => {
                let id = value.get("id").and_then(Value::as_str).unwrap_or_default();
                let original = value
                    .get("original")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if id.is_empty() || original.is_empty() {
                    survey.empty += 1;
                } else {
                    survey.valid += 1;
                }
            }
            Err(_) => survey.corrupt += 1,
        }
    }
    survey
}

/// Parse the records that would be carried, counting the rest.
pub fn records(file: Option<&SourceFile>) -> (Vec<ParsedRecord>, HistorySurvey) {
    let Some(file) = file else {
        return (Vec::new(), HistorySurvey::default());
    };
    let text = String::from_utf8_lossy(&file.bytes);
    let mut survey = HistorySurvey::default();
    let mut records = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        survey.lines += 1;
        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
            survey.corrupt += 1;
            continue;
        };
        let original = value
            .get("original")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let stored_id = value.get("id").and_then(Value::as_str).unwrap_or_default();
        if original.is_empty() || stored_id.is_empty() {
            survey.empty += 1;
            continue;
        }
        survey.valid += 1;
        let stored_timestamp = value
            .get("ts")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        records.push(ParsedRecord {
            id: stored_id.to_owned(),
            timestamp: parse_v1_timestamp(&stored_timestamp).unwrap_or(0),
            task_id: value
                .get("strength")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mode: value.get("mode").and_then(Value::as_str).map(str::to_owned),
            original,
            corrected: value
                .get("corrected")
                .and_then(Value::as_str)
                .map(str::to_owned),
            target_app: value
                .get("target_app")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            undone: value
                .get("undone")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            stored_timestamp,
        });
    }
    (records, survey)
}

/// Translate one V1 record into a store history entry.
///
/// Delivery is `legacy_unknown` because V1 recorded no delivery observation,
/// and `imported` is set by the store on the way in, which is what keeps the
/// record out of undo authority.
pub fn to_entry(record: &ParsedRecord) -> stet_v2_store::history::HistoryEntry {
    let mut entry =
        stet_v2_store::history::HistoryEntry::new(record.id.clone(), record.original.clone());
    entry.timestamp = record.timestamp;
    entry.task_id = record.task_id.clone();
    entry.delivery = stet_v2_store::history::DeliveryState::LegacyUnknown;
    entry.corrected = record.corrected.clone();
    entry.target_app = record.target_app.clone();
    entry.undone = record.undone;
    entry.imported = true;
    entry
}

/// Parse V1's `datetime.isoformat(timespec="seconds")` form.
///
/// Only the shape V1 actually writes is accepted: `YYYY-MM-DDTHH:MM:SS`. A
/// value with an offset or fractional seconds is refused rather than guessed.
pub fn parse_v1_timestamp(text: &str) -> Option<i64> {
    // datetime.isoformat(timespec="seconds") is fixed-width. Bounding the year
    // before calendar arithmetic also keeps hostile imported numbers from
    // overflowing days_from_civil or the conversion to seconds.
    let bytes = text.as_bytes();
    if bytes.len() != 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| !matches!(index, 4 | 7 | 10 | 13 | 16) && !byte.is_ascii_digit())
    {
        return None;
    }
    let (date, time) = text.split_once('T')?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second_text = time_parts.next()?;
    if time_parts.next().is_some() || second_text.contains('.') {
        return None;
    }
    let second: i64 = second_text.parse().ok()?;
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=59).contains(&second)
    {
        return None;
    }
    let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        2 if leap_year => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=days_in_month).contains(&day) {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// A digest used when a carried record needs an identity V1 did not give it.
#[allow(dead_code)]
fn fallback_id(line: &[u8]) -> String {
    v1::sha256_hex(line)[..32].to_owned()
}

#[cfg(test)]
mod tests {
    use super::parse_v1_timestamp;

    #[test]
    fn timestamp_parser_accepts_only_real_v1_calendar_values() {
        assert_eq!(parse_v1_timestamp("1970-01-01T00:00:00"), Some(0));
        assert_eq!(parse_v1_timestamp("2000-02-29T12:00:00"), Some(951_825_600));
        assert!(parse_v1_timestamp("0001-01-01T00:00:00").is_some());
        assert!(parse_v1_timestamp("9999-12-31T23:59:59").is_some());
        for invalid in [
            "9223372036854775807-12-31T23:59:59",
            "2026-02-29T12:00:00",
            "1900-02-29T12:00:00",
            "2026-04-31T12:00:00",
            "2026-01-01T-1:00:00",
            "2026-01-01T12:00:60",
            "2026-1-01T12:00:00",
            "0000-01-01T00:00:00",
            "2026-01-01T12:00:00Z",
        ] {
            assert_eq!(parse_v1_timestamp(invalid), None, "{invalid}");
        }
    }
}
