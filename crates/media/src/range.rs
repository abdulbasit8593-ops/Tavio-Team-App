//! HTTP `Range` header parsing for a single `bytes` range.

/// What a `Range` header asks for; `end` is inclusive.
#[derive(Debug, PartialEq)]
pub enum RangeSpec {
    Full,
    Partial { start: u64, end: u64 },
    Unsatisfiable,
}

fn digits(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Several ranges, another unit, a reversed range and unreadable text all count as no Range.
pub fn parse_range(header: Option<&str>, len: u64) -> RangeSpec {
    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return RangeSpec::Full;
    };
    if spec.contains(',') {
        return RangeSpec::Full;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return RangeSpec::Full;
    };
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() {
        // Suffix range: the last `n` bytes.
        let Some(n) = digits(last) else { return RangeSpec::Full };
        if n == 0 || len == 0 {
            return RangeSpec::Unsatisfiable;
        }
        return RangeSpec::Partial { start: len.saturating_sub(n), end: len - 1 };
    }
    let Some(start) = digits(first) else { return RangeSpec::Full };
    let end = if last.is_empty() {
        None
    } else {
        match digits(last) {
            Some(e) => Some(e),
            None => return RangeSpec::Full,
        }
    };
    if let Some(e) = end {
        if e < start {
            return RangeSpec::Full;
        }
    }
    if start >= len {
        return RangeSpec::Unsatisfiable;
    }
    RangeSpec::Partial { start, end: end.map_or(len - 1, |e| e.min(len - 1)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses() {
        assert_eq!(parse_range(None, 1000), RangeSpec::Full);
        assert_eq!(parse_range(Some("bytes=0-"), 1000), RangeSpec::Partial { start: 0, end: 999 });
        assert_eq!(parse_range(Some("bytes=100-199"), 1000), RangeSpec::Partial { start: 100, end: 199 });
        assert_eq!(parse_range(Some("bytes=900-5000"), 1000), RangeSpec::Partial { start: 900, end: 999 });
        assert_eq!(parse_range(Some("bytes=-200"), 1000), RangeSpec::Partial { start: 800, end: 999 });
        assert_eq!(parse_range(Some("bytes=-5000"), 1000), RangeSpec::Partial { start: 0, end: 999 });
        assert_eq!(parse_range(Some("bytes=1000-"), 1000), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=0-"), 0), RangeSpec::Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=5-2"), 1000), RangeSpec::Full);
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 1000), RangeSpec::Full);
        assert_eq!(parse_range(Some("items=0-5"), 1000), RangeSpec::Full);
        assert_eq!(parse_range(Some("bytes=abc"), 1000), RangeSpec::Full);
    }
}
