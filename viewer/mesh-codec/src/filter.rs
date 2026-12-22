use super::STRIDE;

#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
mod sse2;

pub(super) fn transform<const INVERSE: bool>(src: &[u8], dst: &mut [u8], stride: usize) {
    assert_eq!(src.len(), dst.len());
    assert!(matches!(stride, 4 | STRIDE));
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    if std::is_x86_feature_detected!("sse2") && src.len() >= 16 * stride {
        // SAFETY: the feature check above covers this entire call.
        #[allow(unsafe_code)]
        unsafe {
            sse2::run::<INVERSE>(src, dst, stride)
        };
        return;
    }
    scalar::<INVERSE>(src, dst, stride, 0);
}

fn column(rows: usize, tail: usize, j: usize) -> usize {
    j * rows + j.min(tail)
}

// Continue a partial tile from the last original byte in each column.
pub(super) fn scalar<const INVERSE: bool>(src: &[u8], dst: &mut [u8], stride: usize, full: usize) {
    let (rows, tail) = (src.len() / stride, src.len() % stride);
    for j in 0..stride {
        let mut previous = if full == 0 {
            0
        } else {
            let last = (full - 1) * stride + j;
            if INVERSE { dst[last] } else { src[last] }
        };
        let cursor = column(rows, tail, j) + full;
        for (cursor, i) in (cursor..).zip((full * stride + j..src.len()).step_by(stride)) {
            if INVERSE {
                previous = previous.wrapping_add(src[cursor]);
                dst[i] = previous;
            } else {
                dst[cursor] = src[i].wrapping_sub(previous);
                previous = src[i];
            }
        }
    }
}
