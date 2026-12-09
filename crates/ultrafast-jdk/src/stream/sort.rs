//! Fallible stable TimSort for OpenJDK's reference-stream comparison order.
//!
//! Natural run discovery, binary insertion, run-stack collapse and galloping
//! follow the observable OpenJDK 17/26 TimSort comparison schedule. In
//! particular, equal keys stay in encounter order even in a backward merge.
use std::cmp::Ordering;
use ultrafast_translate::runtime::Value;

const MIN_RUN: usize = 32;
const GALLOP: usize = 7;

type Compare<'a, E> = dyn FnMut(Value, Value) -> Result<Ordering, E> + 'a;

pub(super) enum Error<E> {
    Thrown(E),
    ComparisonContract,
}

impl<E> From<E> for Error<E> {
    fn from(value: E) -> Self {
        Self::Thrown(value)
    }
}

#[derive(Clone, Copy)]
struct Run {
    start: usize,
    len: usize,
}

pub(super) fn sort<E>(items: &mut [Value], cmp: &mut Compare<'_, E>) -> Result<(), Error<E>> {
    if items.len() < 2 {
        return Ok(());
    }
    if items.len() < MIN_RUN {
        let natural = run_length(items, cmp)?;
        return insertion_sort(items, natural, cmp).map_err(Error::Thrown);
    }
    let mut runs: Vec<Run> = Vec::new();
    let mut min_gallop = GALLOP;
    let minimum = minimum_run(items.len());
    let mut offset = 0;
    while offset < items.len() {
        let remaining = &mut items[offset..];
        let natural = run_length(remaining, cmp)?;
        let len = natural.max(minimum.min(remaining.len()));
        insertion_sort(&mut remaining[..len], natural, cmp)?;
        runs.push(Run { start: offset, len });
        offset += len;

        while runs.len() > 1 {
            let mut n = runs.len() - 2;
            let left = runs[n].len;
            let right = runs[n + 1].len;
            let previous = n > 0 && runs[n - 1].len <= left + right;
            let earlier = n > 1 && runs[n - 2].len <= runs[n - 1].len + left;
            if previous || earlier {
                if runs[n - 1].len < right {
                    n -= 1;
                }
            } else if left > right {
                break;
            }
            merge_at(items, &mut runs, n, &mut min_gallop, cmp)?;
        }
    }
    while runs.len() > 1 {
        let n = runs.len() - 2;
        let selected = if n > 0 && runs[n - 1].len < runs[n + 1].len {
            n - 1
        } else {
            n
        };
        merge_at(items, &mut runs, selected, &mut min_gallop, cmp)?;
    }
    Ok(())
}

fn minimum_run(mut len: usize) -> usize {
    let mut lost = 0;
    while len >= MIN_RUN {
        lost |= len & 1;
        len >>= 1;
    }
    len + lost
}

fn run_length<E>(items: &mut [Value], cmp: &mut Compare<'_, E>) -> Result<usize, E> {
    if items.len() == 1 {
        return Ok(1);
    }
    let descending = cmp(items[1], items[0])?.is_lt();
    let mut len = 2;
    while len < items.len() && cmp(items[len], items[len - 1])?.is_lt() == descending {
        len += 1;
    }
    if descending {
        items[..len].reverse();
    }
    Ok(len)
}

fn insertion_sort<E>(items: &mut [Value], start: usize, cmp: &mut Compare<'_, E>) -> Result<(), E> {
    for index in start..items.len() {
        let item = items[index];
        let (mut lo, mut hi) = (0, index);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if cmp(item, items[mid])?.is_lt() {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        items.copy_within(lo..index, lo + 1);
        items[lo] = item;
    }
    Ok(())
}

/// Find the lower or upper bound, starting an exponential search at `hint`.
/// Comparator arguments are kept in the same order in both directions.
fn gallop<E>(
    key: Value,
    run: &[Value],
    hint: usize,
    upper: bool,
    cmp: &mut Compare<'_, E>,
) -> Result<usize, E> {
    let mut precedes = |item| -> Result<bool, E> {
        let order = cmp(key, item)?;
        Ok(order.is_gt() || (upper && order.is_eq()))
    };
    let mut distance: usize = 1;
    let mut last = 0;
    let (mut low, mut high) = if precedes(run[hint])? {
        let limit = run.len() - hint;
        while distance < limit && precedes(run[hint + distance])? {
            last = distance;
            distance = distance.saturating_mul(2).saturating_add(1);
        }
        (hint + last + 1, hint + distance.min(limit))
    } else {
        let limit = hint + 1;
        while distance < limit && !precedes(run[hint - distance])? {
            last = distance;
            distance = distance.saturating_mul(2).saturating_add(1);
        }
        (hint + 1 - distance.min(limit), hint - last)
    };
    while low < high {
        let mid = low + (high - low) / 2;
        if precedes(run[mid])? {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    Ok(low)
}

fn merge_at<E>(
    items: &mut [Value],
    runs: &mut Vec<Run>,
    index: usize,
    threshold: &mut usize,
    cmp: &mut Compare<'_, E>,
) -> Result<(), Error<E>> {
    let left = runs[index];
    let right = runs.remove(index + 1);
    runs[index].len += right.len;
    let skip = gallop(
        items[right.start],
        &items[left.start..right.start],
        0,
        true,
        cmp,
    )?;
    if skip == left.len {
        return Ok(());
    }
    let right_end = right.start + right.len;
    let take = gallop(
        items[right.start - 1],
        &items[right.start..right_end],
        right.len - 1,
        false,
        cmp,
    )?;
    if take == 0 {
        return Ok(());
    }
    let to_merge = &mut items[left.start + skip..right.start + take];
    let middle = left.len - skip;
    if middle <= take {
        forward(to_merge, middle, threshold, cmp)
    } else {
        backward(to_merge, middle, threshold, cmp)
    }
}

fn forward<E>(
    a: &mut [Value],
    middle: usize,
    threshold: &mut usize,
    cmp: &mut Compare<'_, E>,
) -> Result<(), Error<E>> {
    let run = a[..middle].to_vec();
    a[0] = a[middle];
    let (mut left, mut right, mut out) = (0, middle + 1, 1);
    let mut trigger = *threshold as isize;
    if run.len() > 1 && right < a.len() {
        'merge: loop {
            let (mut left_wins, mut right_wins) = (0, 0);
            loop {
                if cmp(a[right], run[left])?.is_lt() {
                    a[out] = a[right];
                    right += 1;
                    out += 1;
                    right_wins += 1;
                    left_wins = 0;
                    if right == a.len() {
                        break 'merge;
                    }
                } else {
                    a[out] = run[left];
                    left += 1;
                    out += 1;
                    left_wins += 1;
                    right_wins = 0;
                    if run.len() - left == 1 {
                        break 'merge;
                    }
                }
                if (left_wins | right_wins) >= trigger {
                    break;
                }
            }
            loop {
                let l = gallop(a[right], &run[left..], 0, true, cmp)?;
                a[out..out + l].copy_from_slice(&run[left..left + l]);
                out += l;
                left += l;
                if run.len() - left <= 1 {
                    break 'merge;
                }
                a[out] = a[right];
                right += 1;
                out += 1;
                if right == a.len() {
                    break 'merge;
                }

                let r = gallop(run[left], &a[right..], 0, false, cmp)?;
                a.copy_within(right..right + r, out);
                out += r;
                right += r;
                if right == a.len() {
                    break 'merge;
                }
                a[out] = run[left];
                left += 1;
                out += 1;
                if run.len() - left == 1 {
                    break 'merge;
                }
                trigger -= 1;
                if l < GALLOP && r < GALLOP {
                    break;
                }
            }
            trigger = trigger.max(0) + 2;
        }
        *threshold = trigger.max(1) as usize;
    }
    match run.len() - left {
        0 => Err(Error::ComparisonContract),
        1 => {
            a.copy_within(right.., out);
            let last = a.len() - 1;
            a[last] = run[left];
            Ok(())
        }
        _ => {
            a[out..].copy_from_slice(&run[left..]);
            Ok(())
        }
    }
}

fn backward<E>(
    a: &mut [Value],
    middle: usize,
    threshold: &mut usize,
    cmp: &mut Compare<'_, E>,
) -> Result<(), Error<E>> {
    let run = a[middle..].to_vec();
    let (mut left, mut right, mut out) = (middle - 1, run.len(), a.len() - 1);
    a[out] = a[left];
    let mut trigger = *threshold as isize;
    if left > 0 && right > 1 {
        'merge: loop {
            let (mut left_wins, mut right_wins) = (0, 0);
            loop {
                out -= 1;
                if cmp(run[right - 1], a[left - 1])?.is_lt() {
                    left -= 1;
                    a[out] = a[left];
                    left_wins += 1;
                    right_wins = 0;
                    if left == 0 {
                        break 'merge;
                    }
                } else {
                    right -= 1;
                    a[out] = run[right];
                    right_wins += 1;
                    left_wins = 0;
                    if right == 1 {
                        break 'merge;
                    }
                }
                if (left_wins | right_wins) >= trigger {
                    break;
                }
            }
            loop {
                let cut = gallop(run[right - 1], &a[..left], left - 1, true, cmp)?;
                let l = left - cut;
                out -= l;
                a.copy_within(cut..left, out);
                left = cut;
                if left == 0 {
                    break 'merge;
                }
                right -= 1;
                out -= 1;
                a[out] = run[right];
                if right == 1 {
                    break 'merge;
                }

                let cut = gallop(a[left - 1], &run[..right], right - 1, false, cmp)?;
                let r = right - cut;
                out -= r;
                a[out..out + r].copy_from_slice(&run[cut..right]);
                right = cut;
                if right <= 1 {
                    break 'merge;
                }
                left -= 1;
                out -= 1;
                a[out] = a[left];
                if left == 0 {
                    break 'merge;
                }
                trigger -= 1;
                if l < GALLOP && r < GALLOP {
                    break;
                }
            }
            trigger = trigger.max(0) + 2;
        }
        *threshold = trigger.max(1) as usize;
    }
    match right {
        0 => Err(Error::ComparisonContract),
        1 => {
            a.copy_within(..left, 1);
            a[0] = run[0];
            Ok(())
        }
        _ => {
            a[..out].copy_from_slice(&run[..right]);
            Ok(())
        }
    }
}
