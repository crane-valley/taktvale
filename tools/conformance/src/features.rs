use super::*;

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("threads that run together", subgroups),
        ("16 bit numbers", short),
        ("64 bit integers", long),
    ]
}

const WRITTEN: Access = Access::STORAGE_WRITE;

/// `None` if the device cannot run it, which the pipeline has to say too.
fn compute<D: Device>(b: &mut Bed<D>, entry: &str, stride: u32, given: &[u8]) -> Option<Vec<u8>> {
    let needs = shaders::needs(entry);
    let binding = Binding::StorageWrite { stride };
    let layout = b.layout(&[Slot::new(0, Stages::COMPUTE, binding)]);
    let signature = b.signature([None, Some(layout), None], DrawData::None);
    let code = b.code(entry, Stages::COMPUTE);
    let desc = ComputePipelineDesc {
        name: entry,
        signature,
        shader: Shader {
            name: entry,
            code: &code,
            needs,
        },
        group_size: [64, 1, 1],
    };
    let made = b.d.create_compute_pipelines(&[desc]);
    let caps = &b.d.support().caps;
    if !caps.shaders.contains(needs) {
        assert!(matches!(made, Err(Error::Unsupported(_))));
        b.cannot = Some(format!("{needs:?}"));
        return None;
    }
    let pipeline = made.unwrap()[0];
    let uses = BufferUse::STORAGE_WRITE | BufferUse::COPY_SOURCE;
    let buffer = b.buffer(uses, WRITTEN, given);
    let size = given.len() as u64;
    let range = BufferRange {
        buffer,
        offset: 0,
        size,
    };
    let group = b.group(layout, &[(0, Resource::StorageWrite(range))]);
    let read;
    play!(b, |c| {
        let mut p = c.compute(entry, None);
        p.pipeline(pipeline);
        p.group(1, group);
        p.dispatch([2, 1, 1]);
        c = p.end();
        c.barriers(&[change_buffer(buffer, WRITTEN, GREATEST)]);
        let mut p = c.copies("read", None);
        read = p.read_buffer(buffer, 0, size).unwrap();
        p.end()
    });
    Some(b.read(read))
}

fn subgroups<D: Device>(b: &mut Bed<D>) {
    let Some(bytes) = compute(b, "subgroups_compute", 32, &[0; 128 * 32]) else {
        return;
    };
    let words = bytes.as_chunks::<4>().0.iter();
    let words: Vec<u32> = words.map(|w| u32::from_le_bytes(*w)).collect();
    let rows: &[[u32; 8]] = words.as_chunks().0;
    let [least, most] = b.d.support().caps.subgroup_size;
    assert!(least > 0 && least <= most, "{least} to {most}");
    for (id, row) in (0..).zip(rows) {
        let first = row[0];
        let mates: Vec<u32> = (0..128).filter(|i| rows[*i as usize][0] == first).collect();
        assert!(mates.len() as u32 <= most, "{} run together", mates.len());
        let odd = mates.iter().filter(|m| *m % 2 == 1).count() as u32;
        let before = mates.iter().filter(|m| **m < id).count() as u32;
        let want = [
            mates[0],
            mates.iter().sum(),
            mates[0],
            mates[mates.len() - 1],
            odd,
            before,
            1,
            u32::from(mates.len() == 1),
        ];
        assert_eq!(*row, want, "thread {id} of {mates:?}")
    }
}

fn short<D: Device>(b: &mut Bed<D>) {
    let given = |i: u32| ((i * 1000) as u16, i as f32 / 4.);
    let bits = |f: f32| {
        let bits = f.to_bits();
        let exponent = (bits >> 23 & 255) as i32 - 127 + 15;
        if f == 0. {
            0
        } else {
            (exponent as u16) << 10 | (bits >> 13 & 1023) as u16
        }
    };
    let start: Vec<u8> = (0..128)
        .map(given)
        .flat_map(|(n, f)| [n.to_le_bytes(), bits(f).to_le_bytes()].concat())
        .collect();
    let Some(bytes) = compute(b, "short_compute", 4, &start) else {
        return;
    };
    for (i, row) in (0..).zip(bytes.as_chunks::<4>().0) {
        let (n, f) = given(i);
        let want = (n.wrapping_mul(3).wrapping_add(i as u16), f * 2. + 1.);
        let got = (u16::from_le_bytes([row[0], row[1]]), half([row[2], row[3]]));
        assert_eq!(got, want, "thread {i}")
    }
}

fn long<D: Device>(b: &mut Bed<D>) {
    let given = |i: u64| i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let start: Vec<u8> = (0..128).flat_map(|i| given(i).to_le_bytes()).collect();
    let Some(bytes) = compute(b, "long_compute", 8, &start) else {
        return;
    };
    for (i, row) in (0..).zip(bytes.as_chunks::<8>().0) {
        let want = given(i).wrapping_mul(0x100_0000_01B3).wrapping_add(i) ^ given(i) >> 29;
        assert_eq!(u64::from_le_bytes(*row), want, "thread {i}")
    }
}
