//! Automatic conformity of a measured test step.
//!
//! A step's expected result often carries a comparator ("delay < 50 ms",
//! "au moins 4 s", "≤ 0.25 m"). When it does, the operator's value can be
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
}

/// Pull the first number out of a string, with its unit if it has one.
fn number(s: &str) -> Option<(f64, String)> {
    let mut num = String::new();
    let mut unit = String::new();
    let mut seen_digit = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() || ch == '.' || ch == ',' || (ch == '-' && num.is_empty() && !seen_digit) {
            if !unit.is_empty() {
                break;
            }
            num.push(if ch == ',' { '.' } else { ch });
            seen_digit = true;
        } else if seen_digit && ch.is_alphabetic() {
            unit.push(ch);
        } else if seen_digit && !ch.is_whitespace() {
            break;
        }
    }
    let v = num.trim().trim_end_matches('.').parse::<f64>().ok()?;
    Some((v, unit.to_ascii_lowercase()))
}

/// Read the comparator of an expected result. Returns `None` when the sentence
/// carries no measurable bound — that is the common case, and pretending
/// otherwise would produce false verdicts.
pub fn bound(expected: &str) -> Option<Bound> {
    let e = expected.to_ascii_lowercase();
    // `≤` and `≥` are multi-byte: slicing at `p + 1` would panic.
    let after = |p: usize| {
        let skip = e[p..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        &e[p + skip..]
    };
    let (op, rest) = if let Some(p) = e.find("≤").or_else(|| e.find("<=")) {
        (Op::Le, after(p))
    } else if let Some(p) = e.find("≥").or_else(|| e.find(">=")) {
        (Op::Ge, after(p))
    } else if let Some(p) = e.find('±') {
        // "within ±0.25 m": the bound is on the absolute deviation.
        (Op::Le, &e[p..])
    } else if let Some(p) = e.find("within").or_else(|| e.find("dans")) {
        // "stays within 0.25 m": same idea, the tolerance follows the word.
        (Op::Le, &e[p..])
    } else if let Some(p) = e
        .find("at most")
        .or_else(|| e.find("au plus"))
        .or_else(|| e.find("max"))
    {
        (Op::Le, &e[p..])
    } else if let Some(p) = e
        .find("at least")
        .or_else(|| e.find("au moins"))
        .or_else(|| e.find("min"))
    {
        (Op::Ge, &e[p..])
    } else if let Some(p) = e.find('<') {
        (Op::Lt, &e[p + 1..])
    } else {
        let p = e.find('>')?;
        (Op::Gt, &e[p + 1..])
    };
    let (value, unit) = number(rest)?;
    Some(Bound { op, value, unit })
}

/// Compare a measured value against the bound. `None` means "cannot decide":
/// unparsable value, or a unit that does not match the expectation.
pub fn judge(expected: &str, measured: &str) -> Option<bool> {
    let b = bound(expected)?;
    let (mut v, unit) = number(measured)?;
    // A tolerance ("within ±0.25 m") is a bound on the magnitude.
    if expected.contains('±') || expected.to_ascii_lowercase().contains("within") {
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
