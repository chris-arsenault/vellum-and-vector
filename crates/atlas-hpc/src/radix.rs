use super::Direction;
pub enum NumericKey<'a> {
    Float(&'a [f64]),
    Signed(&'a [i32]),
    Unsigned(&'a [u32]),
}
impl NumericKey<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Float(v) => v.len(),
            Self::Signed(v) => v.len(),
            Self::Unsigned(v) => v.len(),
        }
    }
}
fn float_key(value: f64) -> u64 {
    let bits = if value == 0.0 { 0 } else { value.to_bits() };
    if bits >> 63 == 0 {
        bits ^ (1 << 63)
    } else {
        !bits
    }
}

/// Stable lexicographic numeric order; source index resolves all equal keys.
pub fn radix_order(
    keys: &[NumericKey<'_>],
    direction: Direction,
) -> Result<Vec<usize>, &'static str> {
    let mut order = Vec::new();
    RadixScratch::default().order_into(keys, direction, &mut order)?;
    Ok(order)
}

/// Reuse across equal or smaller inputs. Output and temporary indices are distinct
/// buffers and can exchange allocations after a radix pass.
#[derive(Default)]
pub struct RadixScratch {
    alternate: Vec<usize>,
    bits: Vec<u64>,
}
impl RadixScratch {
    pub fn order_into(
        &mut self,
        keys: &[NumericKey<'_>],
        direction: Direction,
        order: &mut Vec<usize>,
    ) -> Result<(), &'static str> {
        let length = keys.first().map_or(0, NumericKey::len);
        for key in keys {
            if key.len() != length {
                return Err("Key columns must have the same length");
            }
            if matches!(key, NumericKey::Float(values) if values.iter().any(|value| value.is_nan()))
            {
                return Err("NaN is not an ordered key");
            }
        }
        order.clear();
        order.extend(0..length);
        let flip = if direction == Direction::Descending {
            u32::MAX
        } else {
            0
        };
        for key in keys.iter().rev() {
            match key {
                NumericKey::Unsigned(values) => self.sort_indices_u32(order, |i| values[i] ^ flip),
                NumericKey::Signed(values) => {
                    self.sort_indices_u32(order, |i| values[i] as u32 ^ (1 << 31) ^ flip)
                }
                NumericKey::Float(values) => {
                    let mask = if direction == Direction::Descending {
                        u64::MAX
                    } else {
                        0
                    };
                    self.bits.clear();
                    self.bits
                        .extend(values.iter().map(|&v| float_key(v) ^ mask));
                    radix_passes(order, &mut self.alternate, 64, |i| self.bits[i]);
                }
            }
        }
        Ok(())
    }
    /// Stable ascending order on a caller-selected subset. Equal keys retain input order.
    pub fn sort_indices_u32(&mut self, order: &mut Vec<usize>, key: impl Fn(usize) -> u32) {
        radix_passes(order, &mut self.alternate, 32, |i| u64::from(key(i)));
    }
}
fn radix_passes(
    order: &mut Vec<usize>,
    scratch: &mut Vec<usize>,
    width: u32,
    key: impl Fn(usize) -> u64,
) {
    scratch.resize(order.len(), 0);
    for shift in (0..width).step_by(8) {
        if pass(&key, shift, order, scratch) {
            std::mem::swap(order, scratch);
        }
    }
}
fn pass(key: &impl Fn(usize) -> u64, shift: u32, source: &[usize], target: &mut [usize]) -> bool {
    let mut counts = [0usize; 256];
    for &index in source {
        counts[((key(index) >> shift) & 255) as usize] += 1;
    }
    if counts.contains(&source.len()) {
        return false;
    }
    let mut total = 0;
    for count in &mut counts {
        let size = *count;
        *count = total;
        total += size;
    }
    for &index in source {
        let bucket = ((key(index) >> shift) & 255) as usize;
        target[counts[bucket]] = index;
        counts[bucket] += 1;
    }
    true
}
