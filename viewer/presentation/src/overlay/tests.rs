use super::*;

fn vertex(data: &[u8], index: usize) -> [f32; 10] {
    let bytes = &data.as_chunks::<40>().0[index];
    std::array::from_fn(|i| f32::from_le_bytes(bytes.as_chunks::<4>().0[i]))
}

#[test]
fn swatches_decode_before_quantization() {
    assert_eq!(V::srgb(0xff000000), V(0., 0., 0.));
    assert_eq!(V::srgb(0xffffff), V(1., 1., 1.));
    let V(r, g, b) = V::srgb(0xbc0a0b);
    assert!((r - 0.5028865).abs() < 1e-6);
    assert!((g - 0.00303527).abs() < 1e-7);
    assert!((b - 0.00334654).abs() < 1e-7);
    assert_eq!(V::srgb(0x808080).to_rgb8(), 0x373737);
    assert_eq!(V(-2., 0.5, 4.).to_rgb8(), 0x0080ff);
    for byte in 0..=255 {
        let rgb = byte * 0x010101;
        assert_eq!(V::rgb(rgb).to_rgb8(), rgb);
    }
}

#[test]
fn corners_keep_their_position_and_opacity_in_draw_order() -> Result<()> {
    let mut out = Vec::new();
    let tint = V(0.25, 0.5, 1.);
    let points = [[1., 2.], [5., 2.], [5., 7.], [1., 7.]];
    let opacity = [0., 0.25, 0.5, 1.];
    triangle(&mut out, [points[0], points[1], points[2]], tint, [1.; 3])?;
    quad(&mut out, points, tint, opacity)?;
    assert_eq!(out.len(), 3 * TRIANGLE);
    assert_eq!(vertex(&out, 0), [1., 2., 0., 0., 0., 1., 0.25, 0.5, 1., 1.]);
    for (i, j) in [0, 1, 2, 0, 2, 3].into_iter().enumerate() {
        let v = vertex(&out, 3 + i);
        assert_eq!(v[..2], points[j]);
        assert_eq!(v[9], opacity[j]);
    }
    Ok(())
}

#[test]
fn scaled_runs_multiply_straight_opacity_and_roll_back_on_error() -> Result<()> {
    let mut out = Vec::new();
    let colour = V(1., 0., 0.);
    let span = (1, 2, 3, 0.25);
    mask(&mut out, [-1., 3.], 2., [span], colour, 0.5)?;
    assert_eq!(out.len(), 2 * TRIANGLE);
    assert_eq!(vertex(&out, 0), [1., 7., 0., 0., 0., 1., 1., 0., 0., 0.125]);
    assert_eq!(vertex(&out, 2)[..2], [7., 9.]);
    let expected = out.clone();
    mask(&mut out, [0.; 2], 1., [], colour, 1.)?;
    assert!(mask(&mut out, [0.; 2], 1., [], V(f32::NAN, 0., 0.), 1.).is_err());
    for bad in [(0, 0, 0, 1.), (0, 0, 1, f32::NAN), (0, 0, 1, 1.1)] {
        assert!(mask(&mut out, [0.; 2], 1., [span, bad], colour, 0.5).is_err());
    }
    assert!(mask(&mut out, [0.; 2], f32::MAX, [span], colour, 1.).is_err());
    assert!(rect(&mut out, [1.; 4], colour, -0.1).is_err());
    assert!(rect(&mut out, [1.; 4], V(f32::INFINITY, 0., 0.), 1.).is_err());
    assert_eq!(out, expected);
    out.push(0);
    assert!(rect(&mut out, [1.; 4], colour, 1.).is_err());
    assert!(mask(&mut out, [0.; 2], 1., [], colour, 1.).is_err());
    Ok(())
}
