use super::*;

#[test]
fn exact_record_uses_little_endian_and_rejects_every_shorter_input() -> io::Result<()> {
    let bytes = fixed::<15>(|out| {
        out.byte(1)?;
        out.u16(0x0302)?;
        out.u32(0x0706_0504)?;
        out.u64(0x0f0e_0d0c_0b0a_0908)
    })?;
    assert_eq!(bytes, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    let decode = |bytes: &[u8]| -> Result<(), Bounds> {
        let mut fields = Reader::new(bytes);
        assert_eq!(fields.byte()?, 1);
        assert_eq!(fields.u16()?, 0x0302);
        assert_eq!(fields.u32()?, 0x0706_0504);
        assert_eq!(fields.u64()?, 0x0f0e_0d0c_0b0a_0908);
        fields.finish()
    };
    for n in 0..bytes.len() {
        assert_eq!(decode(&bytes[..n]), Err(Bounds));
    }
    decode(&bytes)?;
    let mut extra = bytes.to_vec();
    extra.push(0);
    assert_eq!(decode(&extra), Err(Bounds));
    Ok(())
}

#[test]
fn failed_fields_preserve_the_cursor_and_unwritten_suffix() -> io::Result<()> {
    let mut buf = [0xa5; 6];
    let mut out = Writer::new(&mut buf[1..5]);
    out.byte(8)?;
    assert_eq!(out.u32(u32::MAX).unwrap_err(), io::ErrorKind::WriteZero);
    assert_eq!(out.used(), 1);
    out.put(&[])?;
    out.u16(0x0302)?;
    assert!(out.u16(9).is_err());
    assert_eq!(buf, [0xa5, 8, 2, 3, 0xa5, 0xa5]);
    let mut fields = Reader::new(&buf[1..4]);
    assert_eq!(fields.byte()?, 8);
    assert_eq!(fields.take(usize::MAX), Err(Bounds));
    assert_eq!(fields.u32(), Err(Bounds));
    assert!(fields.take(0)?.is_empty());
    assert_eq!(fields.u16()?, 0x0302);
    assert_eq!(fields.byte(), Err(Bounds));
    fields.finish()?;
    assert_eq!(
        fixed::<4>(|out| out.u16(1)).unwrap_err(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        fixed::<3>(|out| out.u32(1)).unwrap_err(),
        io::ErrorKind::WriteZero
    );
    Ok(())
}

#[test]
fn count_fits_both_the_protocol_and_the_remaining_input() -> Result<(), Bounds> {
    assert_eq!(byte_len(usize::MAX, usize::MAX, 2), Err(Bounds));
    assert_eq!(byte_len(97, 96, 24), Err(Bounds));
    assert_eq!(byte_len(0, 96, 0), Err(Bounds));
    assert_eq!(byte_len(96, 96, 24), Ok(2304));
    let mut r = Reader::new(&[2, 1, 2, 3, 4]);
    assert_eq!(r.count(1, 2), Err(Bounds));
    assert_eq!(r.count(2, 3), Err(Bounds));
    assert_eq!(r.count(2, usize::MAX), Err(Bounds));
    assert_eq!(r.count(2, 2)?, 2);
    assert_eq!(r.take(4)?, &[1, 2, 3, 4]);
    assert_eq!(r.count(2, 2), Err(Bounds));
    r.finish()?;
    let mut empty = Reader::new(&[0]);
    assert_eq!(empty.count(0, 4)?, 0);
    empty.finish()
}

#[test]
fn reference_checks_include_the_first_missing_index_and_never_wrap() -> Result<(), Bounds> {
    let mut fields = Reader::new(&[0, 1, 2, 255]);
    let table = [5, 12];
    assert_eq!(fields.lookup::<u8>(&[]), Err(Bounds));
    assert_eq!(fields.lookup(&table)?, 5);
    assert_eq!(fields.lookup(&table)?, 12);
    assert_eq!(fields.lookup(&table), Err(Bounds));
    assert_eq!(fields.byte()?, 2);
    assert_eq!(fields.lookup(&[0; 255]), Err(Bounds));
    assert_eq!(fields.lookup(&[1; 256])?, 1);
    assert_eq!(fields.lookup(&table), Err(Bounds));
    fields.finish()
}
