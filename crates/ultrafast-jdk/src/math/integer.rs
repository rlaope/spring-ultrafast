//! Signed-magnitude integer operations used by the mapped BigInteger methods.
use std::{cmp::Ordering, fmt};

#[derive(Clone, Eq, PartialEq)]
pub(super) struct BigInt {
    negative: bool,
    // Least-significant limb first; zero has no limbs and is not negative.
    limbs: Vec<u32>,
}

impl From<i64> for BigInt {
    fn from(n: i64) -> Self {
        let magnitude = n.unsigned_abs();
        Self::new(n < 0, vec![magnitude as u32, (magnitude >> 32) as u32])
    }
}

impl BigInt {
    fn new(mut negative: bool, mut limbs: Vec<u32>) -> Self {
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        negative &= !limbs.is_empty();
        Self { negative, limbs }
    }

    pub(super) fn bits(&self) -> u64 {
        self.limbs.last().map_or(0, |n| {
            32 * (self.limbs.len() - 1) as u64 + u64::from(32 - n.leading_zeros())
        })
    }

    pub(super) fn sign(&self) -> i32 {
        if self.limbs.is_empty() {
            0
        } else if self.negative {
            -1
        } else {
            1
        }
    }

    pub(super) fn limbs(&self) -> &[u32] {
        &self.limbs
    }

    fn magnitude_cmp(&self, other: &Self) -> Ordering {
        self.limbs
            .len()
            .cmp(&other.limbs.len())
            .then_with(|| self.limbs.iter().rev().cmp(other.limbs.iter().rev()))
    }

    pub(super) fn cmp(&self, other: &Self) -> Ordering {
        self.sign().cmp(&other.sign()).then_with(|| {
            let order = self.magnitude_cmp(other);
            if self.negative {
                order.reverse()
            } else {
                order
            }
        })
    }

    fn limb_at(&self, i: usize) -> u32 {
        self.limbs.get(i).copied().unwrap_or_default()
    }

    pub(super) fn add(&self, other: &Self) -> Self {
        if self.negative == other.negative {
            let width = self.limbs.len().max(other.limbs.len());
            let mut limbs = Vec::with_capacity(width + 1);
            let mut carry = 0_u64;
            for i in 0..width {
                let sum = u64::from(self.limb_at(i)) + u64::from(other.limb_at(i)) + carry;
                limbs.push(sum as u32);
                carry = sum >> 32;
            }
            limbs.push(carry as u32);
            Self::new(self.negative, limbs)
        } else {
            let (large, small) = if self.magnitude_cmp(other) == Ordering::Less {
                (other, self)
            } else {
                (self, other)
            };
            let mut borrow = false;
            let limbs = large
                .limbs
                .iter()
                .enumerate()
                .map(|(i, &limb)| {
                    let (difference, b1) = limb.overflowing_sub(small.limb_at(i));
                    let (difference, b2) = difference.overflowing_sub(u32::from(borrow));
                    borrow = b1 || b2;
                    difference
                })
                .collect();
            Self::new(large.negative, limbs)
        }
    }

    pub(super) fn negate(mut self) -> Self {
        self.negative = !self.negative && !self.limbs.is_empty();
        self
    }

    pub(super) fn multiply(&self, other: &Self) -> Self {
        let mut limbs = vec![0; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0_u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let k = i + j;
                let product = u64::from(a) * u64::from(b) + u64::from(limbs[k]) + carry;
                limbs[k] = product as u32;
                carry = product >> 32;
            }
            limbs[i + other.limbs.len()] = carry as u32;
        }
        Self::new(self.negative != other.negative, limbs)
    }
}

impl fmt::Display for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const BASE: u64 = 1_000_000_000;
        if self.limbs.is_empty() {
            return f.write_str("0");
        }
        if self.negative {
            f.write_str("-")?;
        }
        let mut limbs = self.limbs.clone();
        let mut chunks = Vec::new();
        while !limbs.is_empty() {
            let mut remainder = 0;
            for limb in limbs.iter_mut().rev() {
                let value = (remainder << 32) | u64::from(*limb);
                *limb = (value / BASE) as u32;
                remainder = value % BASE;
            }
            chunks.push(remainder);
            while limbs.last() == Some(&0) {
                limbs.pop();
            }
        }
        if let Some(chunk) = chunks.pop() {
            write!(f, "{chunk}")?;
        }
        for chunk in chunks.iter().rev() {
            write!(f, "{chunk:09}")?;
        }
        Ok(())
    }
}
