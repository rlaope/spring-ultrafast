//! Extended grapheme clusters (UAX #29), classified by the build JDK.
use super::{
    matcher::{Input, Run},
    unicode,
};

const CR: u8 = 1;
const LF: u8 = 2;
const CONTROL: u8 = 3;
const EXTEND: u8 = 4;
const ZWJ: u8 = 5;
const RI: u8 = 6;
const PREPEND: u8 = 7;
const SPACING_MARK: u8 = 8;
const L: u8 = 9;
const V: u8 = 10;
const T: u8 = 11;
const LV: u8 = 12;
const LVT: u8 = 13;
const PICTOGRAPHIC: u8 = 14;
const INCB_CONSONANT: u8 = 16;
const INCB_EXTEND: u8 = 32;
const INCB_LINKER: u8 = 64;

pub(super) fn next_units(input: &mut Input<'_>, start: usize) -> Run<usize> {
    let mut at = start;
    cluster_end(
        std::iter::from_fn(|| match input.point(at) {
            Ok(Some((cp, width))) => {
                at += width;
                Some(Ok((cp, at)))
            }
            Ok(None) => None,
            Err(error) => Some(Err(error)),
        }),
        start,
    )
}

pub(super) fn next_points(input: &[u32], start: usize) -> usize {
    cluster_end(
        input[start..]
            .iter()
            .enumerate()
            .map(|(i, &cp)| Ok((cp, start + i + 1))),
        start,
    )
    .expect("code-point slice is infallible")
}

fn cluster_end(mut points: impl Iterator<Item = Run<(u32, usize)>>, start: usize) -> Run<usize> {
    let Some((first, mut end)) = points.next().transpose()? else {
        return Ok(start);
    };
    let initial = unicode::grapheme(first);
    let mut prev = initial & 15;
    let mut regional_odd = prev == RI;
    let mut pictograph_extend = prev == PICTOGRAPHIC;
    let mut pictograph_zwj = false;
    let mut indic = initial & INCB_CONSONANT != 0;
    let mut indic_linker = false;
    for point in points {
        let (cp, next) = point?;
        let props = unicode::grapheme(cp);
        let cur = props & 15;
        let join = if prev == CR && cur == LF {
            true
        } else if matches!(prev, CR | LF | CONTROL) || matches!(cur, CR | LF | CONTROL) {
            false
        } else {
            (prev == L && matches!(cur, L | V | LV | LVT))
                || (matches!(prev, V | LV) && matches!(cur, V | T))
                || (matches!(prev, T | LVT) && cur == T)
                || matches!(cur, EXTEND | ZWJ | SPACING_MARK)
                || prev == PREPEND
                || (indic_linker && props & INCB_CONSONANT != 0)
                || (pictograph_zwj && cur == PICTOGRAPHIC)
                || (regional_odd && prev == RI && cur == RI)
        };
        if !join {
            break;
        }
        end = next;
        regional_odd = cur == RI && !regional_odd;
        pictograph_zwj = cur == ZWJ && pictograph_extend;
        pictograph_extend = cur == PICTOGRAPHIC || (cur == EXTEND && pictograph_extend);
        if props & INCB_CONSONANT != 0 {
            indic = true;
            indic_linker = false;
        } else if props & INCB_LINKER != 0 {
            indic_linker |= indic;
        } else if props & INCB_EXTEND == 0 {
            indic = false;
            indic_linker = false;
        }
        prev = cur;
    }
    Ok(end)
}
