#![no_std]
#![forbid(unsafe_code)]

//! Integer sensor samples, ordered from oldest to newest.
type Result<T> = core::result::Result<T, &'static str>;

/// Compute one FIR output. The first tap multiplies the newest sample.
pub fn fir(samples: &[i32], taps: &[i32], divisor: i32) -> Result<i32> {
    if samples.len() != taps.len() || taps.is_empty() {
        return Err("FIR needs one tap per sample");
    }
    if divisor <= 0 {
        return Err("FIR divisor must be positive");
    }
    let mut total = 0i64;
    for (&sample, &tap) in samples.iter().rev().zip(taps) {
        let term = i64::from(sample) * i64::from(tap);
        total = total.checked_add(term).ok_or("FIR accumulator overflow")?;
    }
    i32::try_from(total / i64::from(divisor)).map_err(|_| "FIR result overflow")
}

/// Smooth into a caller-provided output buffer. Keep the untruncated filter state.
pub fn low_pass(samples: &[i32], out: &mut [i32], alpha: f32) -> Result<()> {
    if samples.len() != out.len() || samples.is_empty() {
        return Err("low_pass needs equally sized nonempty buffers");
    }
    if !(0.0 < alpha && alpha <= 1.0) {
        return Err("low_pass needs 0 < alpha <= 1");
    }
    if alpha == 1.0 {
        out.copy_from_slice(samples);
        return Ok(());
    }
    out[0] = samples[0];
    let mut state = samples[0] as f32;
    for (&sample, dst) in samples[1..].iter().zip(&mut out[1..]) {
        state += alpha * (sample as f32 - state);
        *dst = state as i32;
    }
    Ok(())
}

/// Index of the first largest sample, optionally comparing unsigned magnitudes.
pub fn peak(samples: &[i32], magnitude: bool) -> Result<i32> {
    if samples.is_empty() {
        return Err("peak needs a sample");
    }
    let mut best = 0;
    for (i, &v) in samples.iter().enumerate().skip(1) {
        let larger = if magnitude {
            v.unsigned_abs() > samples[best].unsigned_abs()
        } else {
            v > samples[best]
        };
        if larger {
            best = i;
        }
    }
    i32::try_from(best).map_err(|_| "sample index overflow")
}

/// Detect an edge. Samples equal to the threshold belong to the high state.
pub fn crossed(samples: &[i32], threshold: i32, direction: &str) -> Result<bool> {
    let high = match direction {
        "rising" => true,
        "falling" => false,
        _ => return Err("use rising or falling"),
    };
    Ok(samples
        .windows(2)
        .any(|p| (p[0] >= threshold) != high && (p[1] >= threshold) == high))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fir_is_newest_first_and_checks_both_accumulator_and_output() {
        assert_eq!(fir(&[1, 3, 7], &[4, 2, 1], 2), Ok(17));
        assert_eq!(fir(&[-7], &[1], 2), Ok(-3));
        assert_eq!(
            fir(&[i32::MIN; 2], &[i32::MIN; 2], 1),
            Err("FIR accumulator overflow")
        );
        assert_eq!(fir(&[i32::MAX], &[2], 1), Err("FIR result overflow"));
        assert!(fir(&[], &[], 1).is_err());
        assert!(fir(&[1], &[1, 2], 1).is_err());
        assert!(fir(&[1], &[1], 0).is_err());
    }

    #[test]
    fn low_pass_preserves_fractional_state_and_validates_before_writing() {
        let mut out = [42; 4];
        for gain in [f32::NAN, f32::INFINITY, -0.5, 0.0, 1.01] {
            assert!(low_pass(&[0; 4], &mut out, gain).is_err());
        }
        assert!(low_pass(&[1; 3], &mut out, 0.5).is_err());
        assert_eq!(out, [42; 4]);
        low_pass(&[0, 3, 0, -2], &mut out, 0.5).unwrap();
        assert_eq!(out, [0, 1, 0, 0]);
        let raw = [i32::MIN, 123_456_789, -123_456_789, i32::MAX];
        low_pass(&raw, &mut out, 1.0).unwrap();
        assert_eq!(raw, out);
    }

    #[test]
    fn edge_equality_peak_ties_and_extremes() {
        let data = [1, i32::MIN, i32::MAX, i32::MAX];
        assert_eq!(peak(&data, true), Ok(1));
        assert_eq!(peak(&data, false), Ok(2));
        assert!(peak(&[], true).is_err());
        assert_eq!(crossed(&[0, 1, 1], 1, "rising"), Ok(true));
        assert_eq!(crossed(&[0, 1, 1], 1, "falling"), Ok(false));
        assert_eq!(crossed(&[1, 0], 1, "falling"), Ok(true));
        assert_eq!(crossed(&[1], 1, "falling"), Ok(false));
        assert!(crossed(&[], 1, "level").is_err());
    }
}
