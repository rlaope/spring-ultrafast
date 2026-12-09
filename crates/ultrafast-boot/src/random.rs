use ultrafast_context::PropertySource;

pub(crate) struct RandomValues;

fn entropy<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes).ok()?;
    Some(bytes)
}

impl PropertySource for RandomValues {
    fn name(&self) -> &str {
        "random"
    }

    fn get_property(&self, key: &str) -> Option<String> {
        let kind = key.strip_prefix("random.")?;
        match kind {
            "int" => Some(i32::from_ne_bytes(entropy()?).to_string()),
            "long" => Some(i64::from_ne_bytes(entropy()?).to_string()),
            "uuid" => {
                let mut bytes: [u8; 16] = entropy()?;
                bytes[6] = (bytes[6] & 0x0f) | 0x40;
                bytes[8] = (bytes[8] & 0x3f) | 0x80;
                let hex = format!("{:032x}", u128::from_be_bytes(bytes));
                Some(format!(
                    "{}-{}-{}-{}-{}",
                    &hex[..8],
                    &hex[8..12],
                    &hex[12..16],
                    &hex[16..20],
                    &hex[20..]
                ))
            }
            _ => {
                if let Some(range) = kind.strip_prefix("int") {
                    let (min, max) = bounds(range)?;
                    return bounded(
                        i32::try_from(min).ok()?.into(),
                        i32::try_from(max).ok()?.into(),
                    )
                    .map(|n| n.to_string());
                }
                if let Some(range) = kind.strip_prefix("long") {
                    let (min, max) = bounds(range)?;
                    return bounded(min, max).map(|n| n.to_string());
                }
                Some(format!("{:032x}", u128::from_be_bytes(entropy()?)))
            }
        }
    }
}

fn bounds(text: &str) -> Option<(i64, i64)> {
    let body = match text.as_bytes() {
        [b'(', .., b')'] | [b'[', .., b']'] => text.get(1..text.len() - 1)?,
        _ => return None,
    };
    match body.split_once(',') {
        Some((min, max)) => Some((min.trim().parse().ok()?, max.trim().parse().ok()?)),
        None => Some((0, body.trim().parse().ok()?)),
    }
}

fn bounded(min: i64, max: i64) -> Option<i64> {
    let span = u64::try_from(i128::from(max) - i128::from(min)).ok()?;
    if span == 0 {
        return None;
    }
    // Reject the incomplete bucket to avoid modulo bias. Widen the difference to
    // accommodate negative bounds and ranges wider than i64::MAX.
    let rejection = span.wrapping_neg() % span;
    loop {
        let value = u64::from_ne_bytes(entropy()?);
        if value >= rejection {
            return i64::try_from(i128::from(min) + i128::from(value % span)).ok();
        }
    }
}
