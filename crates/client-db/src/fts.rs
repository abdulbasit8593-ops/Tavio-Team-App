/// Turns free user text into a safe FTS5 MATCH expression: every piece is a
/// quoted phrase, and the last one is a prefix. `None` when nothing is searchable.
pub fn match_expr(user_text: &str) -> Option<String> {
    let mut parts: Vec<String> = user_text
        .split_whitespace()
        .filter(|p| p.chars().any(|c| c.is_alphanumeric()))
        .map(|p| format!("\"{}\"", p.replace('"', "\"\"")))
        .collect();
    let last = parts.last_mut()?;
    last.push('*');
    Some(parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builds_quoted_prefix_queries() {
        assert_eq!(match_expr("red ball").as_deref(), Some("\"red\" \"ball\"*"));
        assert_eq!(match_expr("he said \"hi\"").as_deref(), Some("\"he\" \"said\" \"\"\"hi\"\"\"*"));
        assert_eq!(match_expr("-drop* NEAR").as_deref(), Some("\"-drop*\" \"NEAR\"*"));
        assert_eq!(match_expr("café").as_deref(), Some("\"café\"*"));
        assert_eq!(match_expr("   "), None);
        assert_eq!(match_expr("* \" ("), None);
    }
}
