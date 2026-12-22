//! x86-64 SSE2. A tile covers sixteen adjacent rows of a vertex or index stream.
use super::{STRIDE, column, scalar};
use std::arch::x86_64::*;

#[inline(always)]
#[allow(unsafe_code)]
fn load(src: &[u8]) -> __m128i {
    let lane = src.first_chunk::<16>().unwrap();
    // SAFETY: the array contains exactly sixteen readable bytes. Unaligned loads are allowed.
    unsafe { _mm_loadu_si128(lane.as_ptr().cast()) }
}

#[inline(always)]
#[allow(unsafe_code)]
fn store(dst: &mut [u8], value: __m128i) {
    let lane = dst.first_chunk_mut::<16>().unwrap();
    // SAFETY: the array uniquely owns all sixteen writable bytes, with no alignment requirement.
    unsafe { _mm_storeu_si128(lane.as_mut_ptr().cast(), value) }
}

// Interleave adjacent pairs, then groups of four, eight and sixteen.
// Transposing the same square a second time restores the original rows.
#[inline]
#[target_feature(enable = "sse2")]
fn transpose(mut a: [__m128i; 16]) -> [__m128i; 16] {
    let mut b = [_mm_setzero_si128(); 16];
    for i in 0..8 {
        let (x, y) = (a[2 * i], a[2 * i + 1]);
        b[2 * i] = _mm_unpacklo_epi8(x, y);
        b[2 * i + 1] = _mm_unpackhi_epi8(x, y);
    }
    for i in 0..8 {
        let j = 4 * (i / 2) + i % 2;
        a[2 * i] = _mm_unpacklo_epi16(b[j], b[j + 2]);
        a[2 * i + 1] = _mm_unpackhi_epi16(b[j], b[j + 2]);
    }
    for i in 0..8 {
        let j = 8 * (i / 4) + i % 4;
        b[2 * i] = _mm_unpacklo_epi32(a[j], a[j + 4]);
        b[2 * i + 1] = _mm_unpackhi_epi32(a[j], a[j + 4]);
    }
    for i in 0..8 {
        a[2 * i] = _mm_unpacklo_epi64(b[i], b[i + 8]);
        a[2 * i + 1] = _mm_unpackhi_epi64(b[i], b[i + 8]);
    }
    a
}

#[target_feature(enable = "sse2")]
fn vertex_columns<const INVERSE: bool>(src: &[u8], dst: &mut [u8], base: usize, full: usize) {
    let (rows, tail) = (src.len() / STRIDE, src.len() % STRIDE);
    let lane = |i| column(rows, tail, base + i);
    let mut previous = _mm_setzero_si128();
    for row in (0..full).step_by(16) {
        let at = |i| (row + i) * STRIDE + base;
        if INVERSE {
            let columns = std::array::from_fn(|i| load(&src[lane(i) + row..]));
            for (i, delta) in transpose(columns).into_iter().enumerate() {
                previous = _mm_add_epi8(previous, delta);
                store(&mut dst[at(i)..], previous);
            }
        } else {
            let deltas = std::array::from_fn(|i| {
                let value = load(&src[at(i)..]);
                let delta = _mm_sub_epi8(value, previous);
                previous = value;
                delta
            });
            for (i, value) in transpose(deltas).into_iter().enumerate() {
                store(&mut dst[lane(i) + row..], value);
            }
        }
    }
}

// Pair unsigned bytes from four groups of four rows. Each 16-bit lane
// passed to packus is in 0..=255, so packing never saturates a delta.
#[target_feature(enable = "sse2")]
fn encode_four(src: &[u8], dst: &mut [u8], stride: usize, full: usize) {
    let (rows, tail) = (src.len() / stride, src.len() % stride);
    let base = stride - 4;
    let mask = _mm_set1_epi16(255);
    let mut carry = _mm_setzero_si128();
    for row in (0..full).step_by(16) {
        let [a, b, c, d] = std::array::from_fn(|i| {
            let at = (row + 4 * i) * stride + base;
            let v = if stride == 4 {
                load(&src[at..])
            } else {
                let get = |j: usize| {
                    let start = at + j * STRIDE;
                    i32::from_le_bytes(*src[start..].first_chunk::<4>().unwrap())
                };
                _mm_setr_epi32(get(0), get(1), get(2), get(3))
            };
            let previous = _mm_or_si128(_mm_slli_si128::<4>(v), carry);
            carry = _mm_srli_si128::<12>(v);
            _mm_sub_epi8(v, previous)
        });
        let even = |x, y| _mm_packus_epi16(_mm_and_si128(x, mask), _mm_and_si128(y, mask));
        let odd = |x, y| _mm_packus_epi16(_mm_srli_epi16::<8>(x), _mm_srli_epi16::<8>(y));
        let (ac, bd) = ((even(a, b), even(c, d)), (odd(a, b), odd(c, d)));
        let output = [
            even(ac.0, ac.1),
            even(bd.0, bd.1),
            odd(ac.0, ac.1),
            odd(bd.0, bd.1),
        ];
        for (i, value) in output.into_iter().enumerate() {
            let start = column(rows, tail, base + i) + row;
            store(&mut dst[start..], value);
        }
    }
}

// Four byte columns form one index or the last four bytes of a vertex.
#[target_feature(enable = "sse2")]
fn restore_four(src: &[u8], dst: &mut [u8], stride: usize, full: usize) {
    let (rows, tail) = (src.len() / stride, src.len() % stride);
    let base = stride - 4;
    let mut carry = _mm_setzero_si128();
    for row in (0..full).step_by(16) {
        let get = |i| load(&src[column(rows, tail, base + i) + row..]);
        let (a, b, c, d) = (get(0), get(1), get(2), get(3));
        let x = _mm_unpacklo_epi8(a, b);
        let y = _mm_unpacklo_epi8(c, d);
        let z = _mm_unpackhi_epi8(a, b);
        let w = _mm_unpackhi_epi8(c, d);
        let groups = [
            _mm_unpacklo_epi16(x, y),
            _mm_unpackhi_epi16(x, y),
            _mm_unpacklo_epi16(z, w),
            _mm_unpackhi_epi16(z, w),
        ];
        for (i, mut v) in groups.into_iter().enumerate() {
            // Parallel prefix sums within four interleaved byte streams.
            v = _mm_add_epi8(v, _mm_slli_si128::<4>(v));
            v = _mm_add_epi8(v, _mm_slli_si128::<8>(v));
            v = _mm_add_epi8(v, carry);
            carry = _mm_shuffle_epi32::<255>(v);
            let start = (row + 4 * i) * stride + base;
            if stride == 4 {
                store(&mut dst[start..], v);
            } else {
                for j in 0..4 {
                    let pos = start + j * STRIDE;
                    dst[pos..pos + 4].copy_from_slice(&_mm_cvtsi128_si32(v).to_le_bytes());
                    v = _mm_srli_si128::<4>(v);
                }
            }
        }
    }
}

#[target_feature(enable = "sse2")]
pub(super) fn run<const INVERSE: bool>(src: &[u8], dst: &mut [u8], stride: usize) {
    let full = src.len() / stride / 16 * 16;
    if stride == STRIDE {
        vertex_columns::<INVERSE>(src, dst, 0, full);
        vertex_columns::<INVERSE>(src, dst, 16, full);
    }
    if INVERSE {
        restore_four(src, dst, stride, full);
    } else {
        encode_four(src, dst, stride, full);
    }
    scalar::<INVERSE>(src, dst, stride, full);
}
