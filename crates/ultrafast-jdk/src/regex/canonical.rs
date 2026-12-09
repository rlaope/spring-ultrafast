//! Canonical decomposition, composition, and pattern expansion over code points.
use super::{grapheme, syntax::Error, unicode};
use std::collections::BTreeSet;

const MAX_FORMS: usize = 4096;
const MAX_CANONICAL_POINTS: usize = 256;

pub(super) fn decompose(points: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut out = Vec::new();
    for cp in points {
        if let Some(parts) = unicode::decomposition(cp) {
            out.extend_from_slice(parts);
        } else {
            out.push(cp);
        }
    }
    // Stable sort each run of nonstarters. Equal combining classes cannot
    // change order under canonical equivalence.
    let mut first = 0;
    for at in 0..out.len() {
        if unicode::combining(out[at]) == 0 {
            out[first..at].sort_by_key(|&c| unicode::combining(c));
            first = at + 1;
        }
    }
    out[first..].sort_by_key(|&c| unicode::combining(c));
    out
}

pub(super) fn compose(points: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut out = Vec::new();
    let mut starter = None;
    let mut last_class = 0;
    for cp in decompose(points) {
        let class = unicode::combining(cp);
        if last_class == 0 || last_class < class {
            if let Some(at) = starter
                && let Some(joined) = unicode::composition(out[at], cp)
            {
                out[at] = joined;
                continue;
            }
        }
        if class == 0 {
            starter = Some(out.len());
        }
        last_class = class;
        out.push(cp);
    }
    out
}

fn forms(original: &[u32]) -> Result<BTreeSet<Vec<u32>>, Error> {
    let normalized = decompose(original.iter().copied());
    if normalized.len() > MAX_CANONICAL_POINTS {
        return Err(Error::NestingLimit);
    }
    let mut pending = vec![normalized];
    let mut seen = BTreeSet::new();
    while let Some(points) = pending.pop() {
        if !seen.insert(points.clone()) {
            continue;
        }
        if seen.len() > MAX_FORMS {
            return Err(Error::NestingLimit);
        }
        for (at, pair) in points.windows(2).enumerate() {
            let [left, right] = [pair[0], pair[1]];
            let lc = unicode::combining(left);
            let rc = unicode::combining(right);
            if lc != 0 && rc != 0 && lc != rc {
                let mut swapped = points.clone();
                swapped.swap(at, at + 1);
                pending.push(swapped);
            }
            if (lc == 0 || lc != rc)
                && let Some(joined) = unicode::composition(left, right)
            {
                let mut shorter = points.clone();
                shorter[at] = joined;
                shorter.remove(at + 1);
                pending.push(shorter);
            }
        }
    }
    seen.remove(original);
    Ok(seen)
}

fn metacharacter(cp: u32) -> bool {
    matches!(
        cp,
        36 | 40 | 41 | 42 | 43 | 46 | 63 | 91 | 92 | 93 | 94 | 123..=125
    )
}

// The compile flag expands raw literal spellings; inline `(?c)` only changes
// predicate matching. Escaped Unicode values are parsed after expansion.
pub(super) fn pattern(source: &[u32]) -> Result<Vec<u32>, Error> {
    let mut result = Vec::with_capacity(source.len());
    let mut at = 0;
    let mut quoted = false;
    while let Some(&cp) = source.get(at) {
        if cp == 92 {
            result.push(cp);
            at += 1;
            if let Some(&escaped) = source.get(at) {
                if (escaped == 81 && !quoted) || (escaped == 69 && quoted) {
                    quoted = !quoted;
                }
                result.push(escaped);
                at += 1;
            }
        } else if cp == 91 && !quoted {
            let end = class_end(source, at);
            result.extend(compose(source[at..end].iter().copied()));
            at = end;
        } else if metacharacter(cp) {
            result.push(cp);
            at += 1;
        } else {
            let end = grapheme::next_points(source, at);
            let raw = &source[at..end];
            if raw.len() == 1 && unicode::decomposition(cp).is_none() {
                result.push(cp);
            } else {
                let variants = forms(raw)?;
                if variants.is_empty() {
                    result.extend_from_slice(raw);
                } else {
                    result.extend([40, 63, 58]); // (?:
                    result.extend_from_slice(raw);
                    for variant in variants {
                        result.push(124);
                        for c in variant {
                            if metacharacter(c) && !quoted {
                                result.push(92);
                            }
                            result.push(c);
                        }
                    }
                    result.push(41);
                }
            }
            at = end;
        }
    }
    Ok(result)
}

fn class_end(source: &[u32], start: usize) -> usize {
    let mut depth = 1;
    let mut at = start + 1;
    while let Some(&cp) = source.get(at) {
        at += 1;
        match cp {
            92 if at < source.len() => at += 1,
            91 => depth += 1,
            93 => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
    }
    at
}

pub(super) fn single_composed(units: &[u16]) -> Option<u32> {
    let points = char::decode_utf16(units.iter().copied())
        .map(|c| c.map_or_else(|err| u32::from(err.unpaired_surrogate()), u32::from));
    let result = compose(points);
    if let [cp] = result.as_slice() {
        Some(*cp)
    } else {
        None
    }
}
