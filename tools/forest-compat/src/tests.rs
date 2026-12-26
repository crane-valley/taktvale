use crate::{
    archive::{Group, Page, Region},
    fetch::{self, Draw, WIDTH},
    texture::{Format, Readback, SAMPLES, Texture},
};

fn group(material: &str, vertices: u32) -> Group {
    Group {
        material: material.into(),
        vertices,
        indices: 3,
    }
}

#[test]
fn indexed_fetch_uses_local_indices_and_decodes_normalized_extremes() {
    let groups = vec![group("wood", 3), group("sprays", 257)];
    let len: usize = groups.iter().map(Group::bytes).sum();
    let start = groups[0].bytes();
    let page = Page {
        decoded_digest: None,
        groups,
        region: Region {
            start: 0,
            length: len as u64,
            digest: String::new(),
        },
    };
    let mut data = vec![0u8; len];
    let v = &mut data[start + 36 * 256..][..36];
    v[..4].copy_from_slice(&0.5f32.to_le_bytes());
    v[12..16].copy_from_slice(&[0x80, 0x7f, 1, 0xff]);
    v[20..24].copy_from_slice(&0.25f32.to_le_bytes());
    v[28..32].copy_from_slice(&[0, 128, 255, 127]);
    data[len - 12..len - 8].copy_from_slice(&256u32.to_le_bytes());
    let draw = Draw::new(&page, &data).unwrap();
    let pixels = draw.expected().unwrap();
    let row = |y: usize| &pixels[y * WIDTH as usize * 16..][..16];
    assert_eq!(draw.height, 6);
    assert_eq!(
        row(3),
        [1f32, -2., 3.5, 2.25].map(f32::to_le_bytes).as_flattened()
    );
    assert_eq!(&row(4)[..4], &[0x81, 127, 1, 255]);
    assert_eq!(&row(4)[8..12], &[1, 128, 255, 127]);
    assert_eq!(&row(5)[..4], &0.25f32.to_le_bytes());
    assert_eq!(&pixels[16..32], &[0; 16]);
    let mut wrong = pixels.clone();
    wrong[4 * WIDTH as usize * 16 + 10] ^= 1;
    let error = fetch::verify(&pixels, &wrong).unwrap_err().to_string();
    assert!(error.contains("Vertex 256 instance 2 hinge.xy"), "{error}");
    assert!(fetch::verify(&pixels, &wrong[1..]).is_err());
    data[len - 4..].copy_from_slice(&257u32.to_le_bytes());
    assert!(Draw::new(&page, &data).unwrap().expected().is_err());
}

#[test]
fn missing_or_zero_offset_group_fails() {
    for name in ["wood", "sprays"] {
        let page = Page {
            decoded_digest: None,
            groups: vec![group(name, 3)],
            region: Region {
                start: 0,
                length: 120,
                digest: String::new(),
            },
        };
        assert!(Draw::new(&page, &[0; 120]).is_err());
    }
}

#[test]
fn layers_have_independent_mip_tails_and_reject_shifted_rows() {
    let a = [0; 80];
    let mut b = a;
    b[64] = 255;
    let tex = Texture {
        name: "test",
        width: 8,
        height: 8,
        format: Format::Bc5,
        mips: 2,
        layers: vec![&a, &b],
    };
    let levels: Vec<_> = tex
        .levels()
        .map(|l| (l.layer, l.mip, l.row_bytes, l.bytes.len()))
        .collect();
    assert_eq!(
        levels,
        [
            (0, 0, 32, 64),
            (0, 1, 16, 16),
            (1, 0, 32, 64),
            (1, 1, 16, 16)
        ]
    );
    let mut got = Readback {
        bytes: [a, b].concat(),
        samples: vec![[0., 0., 0., 1.]; 4 * SAMPLES],
    };
    for v in &mut got.samples[3 * SAMPLES..] {
        v[0] = 1.;
    }
    assert_eq!(tex.verify(&got).unwrap(), 0.);
    got.bytes[80 + 32 + 3] ^= 1;
    let err = tex.verify(&got).unwrap_err().to_string();
    assert!(err.contains("layer 1 mip 0 row 1 byte 3"), "{err}");
    got.bytes[80 + 32 + 3] ^= 1;
    got.bytes.rotate_left(80);
    assert!(tex.verify(&got).is_err());
    got.bytes.rotate_left(80);
    got.samples.pop();
    assert!(tex.verify(&got).is_err());
    got.bytes.pop();
    assert!(tex.verify(&got).is_err());
}

#[test]
fn identical_raw_colour_bytes_do_not_hide_a_wrong_srgb_view() {
    // BC3 mode always interpolates four colours, even when the endpoints ascend.
    let mut bytes = [0; 16];
    bytes[0] = 255;
    bytes[10..12].copy_from_slice(&0xffffu16.to_le_bytes());
    bytes[12..].fill(0xaa);
    let mut tex = Texture {
        name: "test",
        format: Format::Bc3Srgb,
        width: 4,
        height: 4,
        mips: 1,
        layers: vec![&bytes],
    };
    let mut got = Readback {
        bytes: bytes.to_vec(),
        samples: vec![[0.09084171, 0.09084171, 0.09084171, 1.]; SAMPLES],
    };
    assert!(tex.verify(&got).unwrap() < 0.01);
    tex.format = Format::Bc3;
    assert!(tex.verify(&got).is_err());
    got.samples.fill([1. / 3., 1. / 3., 1. / 3., 1.]);
    tex.verify(&got).unwrap();
    for value in [f32::NAN, f32::INFINITY, 0.5] {
        got.samples[15][2] = value;
        assert!(
            tex.verify(&got)
                .unwrap_err()
                .to_string()
                .contains("sample 15 channel 2")
        );
    }
}

#[test]
fn bc5_uses_both_endpoint_orders_and_indices_across_bytes() {
    let mut bytes = [0; 16];
    bytes[0] = 210;
    bytes[9] = 200;
    // A low-endpoint-first block reserves indices 6 and 7 for black and white.
    for base in [2, 10] {
        bytes[base..base + 2].copy_from_slice(&(2u16 | (6 << 3) | (7 << 6)).to_le_bytes());
    }
    let tex = Texture {
        name: "test",
        format: Format::Bc5,
        width: 4,
        height: 4,
        mips: 1,
        layers: vec![&bytes],
    };
    let mut samples = vec![[210. / 255., 0., 0., 1.]; SAMPLES];
    samples[0] = [180. / 255., 40. / 255., 0., 1.];
    samples[1] = [60. / 255., 0., 0., 1.];
    samples[2] = [30. / 255., 1., 0., 1.];
    let got = Readback {
        bytes: bytes.to_vec(),
        samples,
    };
    assert!(tex.verify(&got).unwrap() < 0.01);
}

#[test]
fn rgb9e5_checks_one_by_one_tail_and_shared_exponent() {
    let bits = 1u32 | (2 << 9) | (511 << 18) | (25 << 27);
    let bytes = bits.to_le_bytes();
    let tex = Texture {
        name: "sky",
        format: Format::Rgb9e5,
        width: 1,
        height: 1,
        mips: 1,
        layers: vec![&bytes],
    };
    let mut got = Readback {
        bytes: bytes.to_vec(),
        samples: vec![[2., 4., 1022., 1.]; SAMPLES],
    };
    assert_eq!(tex.verify(&got).unwrap(), 0.);
    got.samples[7][1] += 0.001;
    assert!(tex.verify(&got).is_err());
}

#[test]
fn probe_registry_entries_match_the_viewer_inventory() {
    let viewer = include_str!("../../../viewer/Cargo.lock").replace("\r\n", "\n");
    let probe = include_str!("../Cargo.lock").replace("\r\n", "\n");
    let mut registry = 0;
    for package in probe.split("[[package]]\n").skip(1) {
        let id = package.lines().take(4).collect::<Vec<_>>();
        if matches!(
            id[0],
            "name = \"taktvale-forest-compat\""
                | "name = \"taktvale-mesh-codec\""
                | "name = \"taktvale-d3d12\""
                | "name = \"taktvale-forest-shaders\""
                | "name = \"taktvale-windows\""
        ) {
            assert_eq!(id[1], "version = \"0.1.0\"");
            assert_eq!(id[2], "dependencies = [", "Expected a local path package");
            continue;
        }
        assert!(id[2].starts_with("source = \"registry+") && id[3].starts_with("checksum = "));
        assert!(
            viewer.contains(&id.join("\n")),
            "Review the viewer inventory for {}",
            id[0]
        );
        registry += 1;
    }
    assert!(registry > 0);
}
