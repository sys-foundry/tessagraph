//! Automatic conformity of a measured test step.
//!
//! A step's expected result often carries a comparator ("delay < 50 ms",
//! "at least 4 s", "≤ 0.25 m"). When it does, the operator's value can be
//! checked instead of only declared. When it does not, we say so and fall back
//! to the declared `|OK` / `|KO` — never invent a verdict from prose.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Le,
    Lt,
    Ge,
    Gt,
    Eq,
}

#[derive(Debug, Clone)]
pub struct Bound {
    pub op: Op,
    pub value: f64,
    pub unit: String,
    /// The bound limits a deviation ("within 0.25 m"), whatever its sign.
    pub tolerance: bool,
}

/// Pull the first number out of a string, with its unit if it has one.
///
/// The unit is the whole word that follows (`m/s`, `°C`): cutting it short
/// would make different units look equal.
fn number(s: &str) -> Option<(f64, String)> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let (head, digits) = s.split_at(start);
    let end = digits
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(digits.len());
    let (mantissa, mut rest) = digits.split_at(end);
    let mut text = mantissa.trim_end_matches(['.', ',']).replace(',', ".");
    // `.5` is 0.5, unless the point ends a word (`No.5`).
    let head = match head.strip_suffix(['.', ',']) {
        Some(before) if !before.ends_with(char::is_alphanumeric) => {
            text.insert_str(0, "0.");
            before
        }
        _ => head,
    };
    if head.ends_with(['-', '−']) {
        text.insert(0, '-');
    }
    // Scientific notation: `2e3`, `1.5E-2`.
    if let Some(tail) = rest.strip_prefix(['e', 'E']) {
        let unsigned = tail.strip_prefix(['+', '-']).unwrap_or(tail);
        let len = unsigned.chars().take_while(char::is_ascii_digit).count();
        if len > 0 {
            let (exponent, after) = tail.split_at(tail.len() - unsigned.len() + len);
            text = format!("{text}e{exponent}");
            rest = after;
        }
    }
    let unit = rest
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(['.', ',', ';', ':', '(', ')', '!', '?'])
        .to_lowercase();
    Some((text.parse::<f64>().ok()?, unit))
}

/// What follows the first of `words` found as a whole word: `min` is not a
/// comparator inside `terminal`.
fn after_word<'a>(text: &'a str, words: &[&str]) -> Option<&'a str> {
    words
        .iter()
        .flat_map(|w| text.match_indices(w))
        .filter_map(|(at, w)| {
            let (before, found) = text.split_at(at);
            let after = found.strip_prefix(w)?;
            let open = !before.ends_with(char::is_alphanumeric) && !after.starts_with(char::is_alphanumeric);
            open.then_some((at, after))
        })
        .min_by_key(|(at, _)| *at)
        .map(|(_, after)| after)
}

/// Read the comparator of an expected result. Returns `None` when the sentence
/// carries no measurable bound — that is the common case, and pretending
/// otherwise would produce false verdicts.
pub fn bound(expected: &str) -> Option<Bound> {
    let e = expected.to_ascii_lowercase();
    let after = |symbols: &[&str]| symbols.iter().find_map(|s| e.split_once(s)).map(|(_, r)| r);
    // Explicit symbols first: they never depend on the wording.
    let (op, rest, tolerance) = if let Some(r) = after(&["≤", "<="]) {
        (Op::Le, r, false)
    } else if let Some(r) = after(&["≥", ">="]) {
        (Op::Ge, r, false)
    } else if let Some(r) = after(&["±"]) {
        (Op::Le, r, true)
    } else if let Some(r) = after(&["<"]) {
        (Op::Lt, r, false)
    } else if let Some(r) = after(&[">"]) {
        (Op::Gt, r, false)
    } else if let Some(r) = after_word(&e, &["within", "dans"]) {
        (Op::Le, r, true)
    } else if let Some(r) = after_word(&e, &["at most", "au plus", "max", "maximum"]) {
        (Op::Le, r, false)
    } else {
        let r = after_word(&e, &["at least", "au moins", "min", "minimum"])?;
        (Op::Ge, r, false)
    };
    let (value, unit) = number(rest)?;
    Some(Bound {
        op,
        value,
        unit,
        tolerance,
    })
}

/// Compare a measured value against the bound. `None` means "cannot decide":
/// unparsable value, or a unit that does not match the expectation.
pub fn judge(expected: &str, measured: &str) -> Option<bool> {
    let b = bound(expected)?;
    let (mut v, unit) = number(measured)?;
    if b.tolerance {
        v = v.abs();
    }
    if !b.unit.is_empty() && !unit.is_empty() && b.unit != unit {
        return None;
    }
    Some(match b.op {
        Op::Le => v <= b.value,
        Op::Lt => v < b.value,
        Op::Ge => v >= b.value,
        Op::Gt => v > b.value,
        Op::Eq => (v - b.value).abs() < f64::EPSILON,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scientific_notation_is_read_whole() {
        assert_eq!(judge("pressure < 2e2 bar", "1e3 bar"), Some(false));
        assert_eq!(judge("leak < 1.5E-2 ml", "0.01 ml"), Some(true));
    }

    #[test]
    fn a_leading_decimal_point_is_part_of_the_number() {
        assert_eq!(judge("offset < .5 m", "0.6 m"), Some(false));
        assert_eq!(judge("offset < 0.5 m", ".4 m"), Some(true));
        assert_eq!(number("-.5 m"), Some((-0.5, "m".into())));
        assert_eq!(number("No.5"), Some((5.0, String::new())));
    }

    #[test]
    fn comparator_words_need_word_boundaries() {
        assert_eq!(judge("terminal response < 50 ms", "60 ms"), Some(false));
        assert_eq!(judge("the terminal shows 3 lines", "2"), None);
        assert_eq!(judge("delay max 50 ms", "60 ms"), Some(false));
        assert_eq!(judge("minimum 4 s", "3 s"), Some(false));
    }

    #[test]
    fn compound_units_are_not_truncated() {
        assert_eq!(judge("speed < 50 m/min", "38 m/s"), None);
        assert_eq!(judge("speed < 50 m/s", "38 m/s."), Some(true));
    }

    #[test]
    fn the_french_tolerance_ignores_the_sign_too() {
        assert_eq!(judge("offset dans 0.25 m", "-0.30 m"), Some(false));
    }

    #[test]
    fn reads_a_simple_upper_bound() {
        assert_eq!(judge("delay < 50 ms", "38 ms"), Some(true));
        assert_eq!(judge("delay < 50 ms", "120 ms"), Some(false));
    }

    #[test]
    fn reads_the_unicode_comparators() {
        assert_eq!(judge("offset ≤ 0.25 m", "0.18 m"), Some(true));
        assert_eq!(judge("offset ≤ 0.25 m", "0.31 m"), Some(false));
        assert_eq!(judge("reste ≥ 4 s", "5 s"), Some(true));
        assert_eq!(judge("reste ≥ 4 s", "3 s"), Some(false));
    }

    #[test]
    fn prose_gives_no_verdict() {
        assert_eq!(judge("warning appears", "yes"), None);
        assert_eq!(judge("frame rejected", "rejected"), None);
    }

    #[test]
    fn tolerance_phrasings_are_understood() {
        assert_eq!(judge("offset stays within ±0.25 m", "0.18 m"), Some(true));
        assert_eq!(judge("offset stays within ±0.25 m", "0.31 m"), Some(false));
        assert_eq!(judge("offset remains within 0.25 m", "-0.30 m"), Some(false));
    }

    #[test]
    fn mismatched_units_give_no_verdict() {
        assert_eq!(judge("delay < 50 ms", "38 s"), None);
    }
}
