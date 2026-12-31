use super::*;

pub fn cases<D: Device>() -> Vec<Case<D>> {
    vec![
        ("buffers from a loader", buffers),
        ("textures from a loader", textures),
        ("loaders one after another", again),
        ("a loader refuses what no copy queue does", refused),
        ("a batch that nobody adopts", dropped),
        ("a batch of another device", foreign),
        ("rows with gaps", rows),
        ("texels from a buffer", unpack),
        ("texture to texture", between),
        ("uploads of frames in flight", flights),
    ]
}

fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}
const BYTES: Access = Access::COPY_SOURCE;

fn buffers<D: Device>(b: &mut Bed<D>) {
    let bytes = noise((40 << 20) + 3);
    let buffer = b.buffer(BufferUse::COPY_SOURCE, BYTES, &bytes);
    let read;
    let from = (32 << 20) - 5;
    play!(b, |c| {
        let mut c = c.copies("read", None);
        let size = bytes.len() as u64 - from;
        read = c.read_buffer(buffer, from, size).unwrap();
        c.end()
    });
    let got = b.read(read);
    assert!(got == bytes[from as usize..], "{} bytes differ", got.len())
}

fn forms<D: Device>(b: &Bed<D>) -> Vec<TextureDesc<'static>> {
    let uses = TextureUse::COPY_SOURCE | TextureUse::COPY_TARGET | TextureUse::SAMPLED;
    let flat = |format, size, mips| TextureDesc {
        mips,
        ..TextureDesc::flat("form", format, size, uses)
    };
    let all = [
        TextureDesc {
            layers: 3,
            ..flat(COLOR, [13, 7], 4)
        },
        TextureDesc {
            shape: Shape::Volume { depth: 5 },
            ..flat(Format::Rgba16Float, [9, 6], 3)
        },
        TextureDesc {
            shape: Shape::Cube,
            layers: 6,
            ..flat(Format::R8Unorm, [11; 2], 2)
        },
        flat(Format::Bc1Unorm, [20, 12], 5),
        flat(Format::Bc7Srgb, [8, 16], 5),
        flat(Format::Astc6x5Unorm, [31, 17], 5),
    ];
    let has = |d: &TextureDesc| b.d.support().formats.allows(d.format, FormatUse::SAMPLED);
    all.into_iter().filter(has).collect()
}

fn textures<D: Device>(b: &mut Bed<D>) {
    let forms = forms(b);
    assert!(forms.len() >= 3);
    let mut loader = b.d.loader().unwrap();
    let mut wrote = vec![];
    for desc in &forms {
        let texture = loader.create_texture(desc, BYTES).unwrap();
        for mip in 0..desc.mips - 1 {
            for layer in 0..desc.slices(mip) {
                let (size, f) = (desc.mip_size(mip), desc.format);
                let (row, gap) = (f.row_bytes(size[0]), 24);
                let texels = noise(f.bytes(size) as usize);
                let mut given = vec![];
                for r in texels.chunks(row as usize) {
                    given.extend(r);
                    given.extend([0xee; 24])
                }
                let cut = f.block()[1].min(size[1]);
                for (y, h) in [(0, cut), (cut, size[1] - cut)]
                    .into_iter()
                    .filter(|p| p.1 > 0)
                {
                    let part = NewPart {
                        texture,
                        mip,
                        layer,
                        origin: [0, y],
                    };
                    let from = ((row + gap) * f.rows(y)) as usize;
                    loader
                        .write_texture(part, [size[0], h], row + gap, &given[from..])
                        .unwrap()
                }
                wrote.push((desc, mip, layer, texels))
            }
        }
    }
    let loaded = loader.finish().unwrap();
    drop(loader);
    let made = b.d.adopt(loaded).unwrap().textures;
    let mut read = vec![];
    play!(b, |c| {
        let last: Vec<Barrier> = forms
            .iter()
            .zip(&made)
            .map(|(desc, &texture)| Barrier::Texture {
                texture,
                mips: (desc.mips - 1, 1),
                layers: (0, desc.layers),
                before: Access::NONE,
                after: Access::COPY_TARGET,
            })
            .collect();
        c.barriers(&last);
        let mut c = c.copies("read", None);
        for (desc, mip, layer, _) in &wrote {
            let at = forms.iter().position(|f| std::ptr::eq(f, *desc)).unwrap();
            let part = TexturePart {
                texture: made[at],
                mip: *mip,
                layer: *layer,
                origin: [0; 2],
            };
            read.push(c.read_texture(part, desc.mip_size(*mip)).unwrap())
        }
        c.end()
    });
    for ((desc, mip, layer, texels), r) in wrote.iter().zip(read) {
        let got = b.read(r);
        assert!(got == *texels, "{:?} mip {mip} layer {layer}", desc.format)
    }
}

fn again<D: Device>(b: &mut Bed<D>) {
    let size = 4usize << 20;
    let bytes = noise(size + (1 << 16));
    let desc = BufferDesc {
        name: "again",
        size: size as u64,
        uses: BufferUse::COPY_SOURCE | BufferUse::COPY_TARGET,
    };
    let mut made = vec![];
    for i in 0..5 {
        let mut loader = b.d.loader().unwrap();
        for _ in 0..2 {
            let given = &bytes[made.len() * 4096..][..size];
            let new = loader.create_buffer(&desc, BYTES).unwrap();
            loader.write_buffer(new, 0, given).unwrap();
            let loaded = loader.finish().unwrap();
            made.push((b.d.adopt(loaded).unwrap().buffers[0], given))
        }
        drop(loader);
        if i == 3 {
            play!(b, |c| c);
        }
    }
    let mut read = vec![];
    play!(b, |c| {
        let mut c = c.copies("read", None);
        for (buffer, _) in &made {
            read.push(c.read_buffer(*buffer, 0, desc.size).unwrap())
        }
        c.end()
    });
    for (i, ((_, given), r)) in made.iter().zip(read).enumerate() {
        assert!(b.read(r) == *given, "buffer {i}")
    }
}

fn refused<D: Device>(b: &mut Bed<D>) {
    let uses = TextureUse::SAMPLED | TextureUse::COPY_TARGET;
    let depth = TextureDesc::flat("depth", b.depth_format(), SIZE, uses);
    let mut loader = b.d.loader().unwrap();
    let made = loader.create_texture(&depth, Access::SAMPLED_FRAGMENT);
    assert!(matches!(made, Err(Error::Invalid(_))));
    let color = TextureDesc::flat("color", COLOR, SIZE, uses);
    let texture = loader
        .create_texture(&color, Access::SAMPLED_FRAGMENT)
        .unwrap();
    let part = NewPart {
        texture,
        mip: 0,
        layer: 0,
        origin: [0; 2],
    };
    loader
        .write_texture(part, [64, 32], 256, &[0; 256 * 32])
        .unwrap();
    assert!(loader.finish().is_err(), "half a mip")
}

fn dropped<D: Device>(b: &mut Bed<D>) {
    let bytes = noise(1 << 20);
    let desc = BufferDesc {
        name: "dropped",
        size: bytes.len() as u64,
        uses: BufferUse::COPY_TARGET | BufferUse::VERTEX,
    };
    for _ in 0..4 {
        let mut loader = b.d.loader().unwrap();
        for finished in [true, false] {
            let new = loader.create_buffer(&desc, Access::VERTEX).unwrap();
            loader.write_buffer(new, 0, &bytes).unwrap();
            if finished {
                drop(loader.finish().unwrap())
            }
        }
        drop(loader);
        play!(b, |c| c);
    }
    // Large enough that the copies still run when the buffer is destroyed.
    let parts = 24;
    let large = BufferDesc {
        size: parts * desc.size,
        ..desc
    };
    let mut loader = b.d.loader().unwrap();
    let new = loader.create_buffer(&large, Access::VERTEX).unwrap();
    for i in 0..parts {
        loader.write_buffer(new, i * desc.size, &bytes).unwrap()
    }
    let loaded = loader.finish().unwrap();
    let buffer = b.d.adopt(loaded).unwrap().buffers[0];
    b.d.destroy_buffer(buffer).unwrap();
    for _ in 0..4 {
        play!(b, |c| c);
    }
}

fn foreign<D: Device>(b: &mut Bed<D>) {
    let desc = BufferDesc {
        name: "foreign",
        size: 1 << 16,
        uses: BufferUse::COPY_TARGET | BufferUse::VERTEX,
    };
    let other = (b.bench.open)().unwrap();
    let mut loader = other.loader().unwrap();
    let new = loader.create_buffer(&desc, Access::VERTEX).unwrap();
    loader.write_buffer(new, 0, &noise(1 << 16)).unwrap();
    let loaded = loader.finish().unwrap();
    assert!(matches!(b.d.adopt(loaded), Err(Error::Stale(_))));
    drop(loader);
    drop(other);
    play!(b, |c| c);
}

fn rows<D: Device>(b: &mut Bed<D>) {
    let texture = b.texture(COLOR, TextureUse::COPY_SOURCE | TextureUse::COPY_TARGET);
    let given = noise(100 * 9);
    let read;
    play!(b, |c| {
        c.barriers(&[change(texture, Access::NONE, Access::COPY_TARGET)]);
        let mut p = c.copies("write", None);
        let to = TexturePart {
            origin: [7, 3],
            ..TexturePart::whole(texture)
        };
        p.write_texture(to, [21, 9], 100, &given);
        c = p.end();
        c.barriers(&[change(texture, Access::COPY_TARGET, BYTES)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(to, [21, 9]).unwrap();
        c.end()
    });
    let got = b.read(read);
    let want: Vec<u8> = given.chunks(100).flat_map(|r| &r[..84]).copied().collect();
    assert!(got == want)
}

fn unpack<D: Device>(b: &mut Bed<D>) {
    let limits = b.d.support().limits.clone();
    let uses = TextureUse::COPY_SOURCE | TextureUse::COPY_TARGET;
    let size = [10, 6];
    let formats = [COLOR, Format::Rgba16Float, Format::R8Unorm, Format::Bc1Srgb];
    for format in formats {
        let size = if format.is_bc() { [12, 8] } else { size };
        if !b.d.support().formats.allows(format, FormatUse::SAMPLED) {
            continue;
        }
        let texture = TextureDesc::flat("unpacked", format, size, uses);
        let texture = b.d.create_texture(&texture).unwrap();
        let (row, rows) = (format.row_bytes(size[0]), format.rows(size[1]));
        let row_bytes = row.next_multiple_of(limits.copy_row_align.max(format.block_bytes()));
        let offset = limits.copy_offset_align.max(16) as u64;
        let bytes = noise((offset + row_bytes as u64 * rows as u64) as usize);
        let buffer = b.buffer(BufferUse::COPY_SOURCE, BYTES, &bytes);
        let read;
        play!(b, |c| {
            c.barriers(&[change(texture, Access::NONE, Access::COPY_TARGET)]);
            let mut p = c.copies("unpack", None);
            let from = BufferImage {
                buffer,
                offset,
                row_bytes,
            };
            p.unpack_texture(from, TexturePart::whole(texture), size);
            c = p.end();
            c.barriers(&[change(texture, Access::COPY_TARGET, BYTES)]);
            let mut c = c.copies("read", None);
            read = c.read_texture(TexturePart::whole(texture), size).unwrap();
            c.end()
        });
        let got = b.read(read);
        let given = bytes[offset as usize..].chunks(row_bytes as usize);
        let want: Vec<u8> = given.flat_map(|r| &r[..row as usize]).copied().collect();
        assert!(got == want, "{format:?}")
    }
}

fn between<D: Device>(b: &mut Bed<D>) {
    let uses = TextureUse::COPY_SOURCE | TextureUse::COPY_TARGET;
    let layers = TextureDesc {
        layers: 2,
        mips: 2,
        ..TextureDesc::flat("layers", COLOR, [16; 2], uses)
    };
    let volume = TextureDesc {
        shape: Shape::Volume { depth: 4 },
        ..TextureDesc::flat("volume", COLOR, [16; 2], uses)
    };
    let from = TexturePart {
        texture: b.d.create_texture(&layers).unwrap(),
        mip: 1,
        layer: 1,
        origin: [0; 2],
    };
    let to = TexturePart {
        texture: b.d.create_texture(&volume).unwrap(),
        mip: 0,
        layer: 2,
        origin: [3, 5],
    };
    let bytes = noise(8 * 8 * 4);
    let part = |before, after| Barrier::Texture {
        texture: from.texture,
        mips: (1, 1),
        layers: (1, 1),
        before,
        after,
    };
    let read;
    play!(b, |c| {
        c.barriers(&[
            part(Access::NONE, Access::COPY_TARGET),
            change(to.texture, Access::NONE, Access::COPY_TARGET),
        ]);
        let mut p = c.copies("write", None);
        p.write_texture(from, [8, 8], 32, &bytes);
        c = p.end();
        c.barriers(&[part(Access::COPY_TARGET, BYTES)]);
        let mut p = c.copies("copy", None);
        let inner = TexturePart {
            origin: [2, 1],
            ..from
        };
        p.copy_texture(inner, to, [4, 5]);
        c = p.end();
        c.barriers(&[change(to.texture, Access::COPY_TARGET, BYTES)]);
        let mut c = c.copies("read", None);
        read = c.read_texture(to, [4, 5]).unwrap();
        c.end()
    });
    let got = b.read(read);
    let want: Vec<u8> = (1..6)
        .flat_map(|y| &bytes[y * 32 + 8..][..16])
        .copied()
        .collect();
    assert!(got == want)
}

fn flights<D: Device>(b: &mut Bed<D>) {
    let uses = BufferUse::COPY_TARGET | BufferUse::COPY_SOURCE;
    let buffer = b.blank_buffer(4 << 20, uses);
    let mut before = Access::NONE;
    let mut read = vec![];
    for frame in 0..8u8 {
        let recording = b.d.record().unwrap();
        let mut c = recording.commands().unwrap();
        c.barriers(&[change_buffer(buffer, before, Access::COPY_TARGET)]);
        let mut p = c.copies("write", None);
        p.write_buffer(buffer, 0, &vec![frame; 2 << 20]);
        p.write_buffer(buffer, 2 << 20, &vec![!frame; 2 << 20]);
        c = p.end();
        c.barriers(&[change_buffer(buffer, Access::COPY_TARGET, BYTES)]);
        before = BYTES;
        let mut p = c.copies("read", None);
        read.push(p.read_buffer(buffer, 0, 4 << 20).unwrap());
        let done = p.end().finish();
        recording.submit([done]).unwrap();
    }
    b.d.wait_idle().unwrap();
    for (frame, r) in (0u8..).zip(read) {
        let got = b.read(r);
        let half = |of| vec![of; 2 << 20];
        assert!(got == [half(frame), half(!frame)].concat(), "{frame}")
    }
}
