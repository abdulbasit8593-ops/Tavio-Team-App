//! Small text helpers for the one-line replies: money, dates, and fields of a JSON row.

use serde_json::Value;

/// `$172.80`.
pub fn usd(v: f64) -> String {
    format!("${v:.2}")
}

/// Days since 1970-01-01 -> (year, month, day), proleptic Gregorian (H. Hinnant's civil_from_days).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Epoch milliseconds -> `2026-11-13`, in UTC.
pub fn date(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Epoch milliseconds -> `2026-11-13 14:32 UTC`.
pub fn date_time(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let in_day = secs.rem_euclid(86_400);
    format!("{} {:02}:{:02} UTC", date(ms), in_day / 3600, (in_day % 3600) / 60)
}

/// Epoch milliseconds -> `2026-11-13T14:32:10Z`.
pub fn iso(ms: i64) -> String {
    let in_day = ms.div_euclid(1000).rem_euclid(86_400);
    format!("{}T{:02}:{:02}:{:02}Z", date(ms), in_day / 3600, (in_day % 3600) / 60, in_day % 60)
}

/// A field of a JSON object as plain text: a string as it is, null as `-`, anything else as JSON.
pub fn field(v: &Value, key: &str) -> String {
    match v.get(key) {
        None | Some(Value::Null) => "-".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

pub fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// One line with no tabs or line breaks (for the TSV files and the one-line replies).
pub fn one_line(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// The fields named in `--fields a,b,c` of a row, joined by tabs.
pub fn pick(v: &Value, fields: &str) -> String {
    fields.split(',').map(str::trim).filter(|f| !f.is_empty()).map(|f| one_line(&field(v, f))).collect::<Vec<_>>().join("\t")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn money_and_dates() {
        assert_eq!(usd(172.8), "$172.80");
        assert_eq!(usd(0.0), "$0.00");
        assert_eq!(usd(5.04), "$5.04");
        assert_eq!(date(0), "1970-01-01");
        // 2026-11-13 14:32:10 UTC
        let ms = 1_794_580_330_000;
        assert_eq!(date(ms), "2026-11-13");
        assert_eq!(date_time(ms), "2026-11-13 14:32 UTC");
        assert_eq!(date(1_772_323_200_000), "2026-03-01", "the day after 28 February of a common year");
        assert_eq!(date(951_782_400_000), "2000-02-29", "a leap day");
        assert_eq!(date(-86_400_000), "1969-12-31");
    }

    #[test]
    fn fields_picked_for_fields_flag() {
        let row = json!({"short": "g8k3", "key": "B012-a", "state": "failed", "error_code": null, "duration_s": 6,
                         "error_reason": "The provider\trefused\nit.", "nested": {"a": 1}});
        assert_eq!(pick(&row, "short,key,state"), "g8k3\tB012-a\tfailed");
        // spaces around names, empty names, a missing field and a null are fine; numbers and objects as JSON
        assert_eq!(pick(&row, " short , ,error_code,nope,duration_s,nested"), "g8k3\t-\t-\t6\t{\"a\":1}");
        // no tab or line break inside a value: the output stays one tab-separated line
        assert_eq!(pick(&row, "error_reason"), "The provider refused it.");
        assert_eq!(pick(&row, ""), "");
        assert_eq!(field(&row, "short"), "g8k3");
        assert_eq!((int(&row, "duration_s"), int(&row, "short"), text(&row, "duration_s")), (6, 0, ""));
        assert_eq!(one_line("  a\r\nb\tc  "), "a  b c");
    }
}
