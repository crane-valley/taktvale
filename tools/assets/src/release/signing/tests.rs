use super::*;
use std::fs;

const CHECKSUM: usize = 64 + 24 + 64;
const SECURITY: usize = 64 + 24 + 112 + 4 * 8;

fn build() -> Vec<u8> {
    let mut exe = vec![0; 512];
    exe[..2].copy_from_slice(b"MZ");
    exe[60] = 64;
    exe[64..68].copy_from_slice(b"PE\0\0");
    exe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
    exe[84] = 240;
    exe[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
    exe[88 + 108] = 16;
    exe
}

fn signed(mut bytes: Vec<u8>) -> Vec<u8> {
    let offset = bytes.len() as u32;
    bytes[CHECKSUM] = 17;
    bytes[SECURITY..SECURITY + 4].copy_from_slice(&offset.to_le_bytes());
    bytes[SECURITY + 4] = 16;
    bytes.extend_from_slice(&[16, 0, 0, 0, 0, 2, 2, 0, 0x30, 6, 3, 4, 5, 6, 7, 8]);
    bytes
}

#[test]
fn compare_every_linked_byte_except_the_two_signing_fields() -> Result<()> {
    let exe = build();
    let expected = image::identity(&exe, false)?;
    let mut signature = signed(exe.clone());
    assert!(!image::has_certificate(&exe)? && image::has_certificate(&signature)?);
    assert_eq!(image::identity(&signature, true)?, expected);
    assert!(image::identity(&signature, false).is_err());
    assert!(image::identity(&exe, true).is_err());
    for at in [
        2,
        CHECKSUM - 1,
        CHECKSUM + 4,
        SECURITY - 1,
        SECURITY + 8,
        511,
    ] {
        signature[at] ^= 1;
        assert_ne!(image::identity(&signature, true).ok(), Some(expected));
        signature[at] ^= 1;
    }
    for at in [SECURITY, SECURITY + 4, 512, 516, 518] {
        signature[at] ^= 1;
        assert!(image::identity(&signature, true).is_err());
        signature[at] ^= 1;
    }
    for end in 0..signature.len() {
        assert!(image::identity(&signature[..end], true).is_err());
    }
    signature.push(0);
    assert!(image::identity(&signature, true).is_err());
    let mut padded = signed(exe.clone());
    padded[521] = 2;
    assert!(image::identity(&padded, true).is_err());
    padded[512] = 12;
    assert!(image::identity(&padded, true).is_err());
    padded[524..].fill(0);
    assert_eq!(image::identity(&padded, true)?, expected);
    padded[512] = 16;
    assert_eq!(image::identity(&padded, true)?, expected);
    for len in [0x80, 0x81, 0x84, 0xff] {
        padded[521] = len;
        assert!(image::identity(&padded, true).is_err());
    }
    padded[512] = 8;
    assert!(image::identity(&padded, true).is_err());
    let mut two = signed(exe.clone());
    two.extend_from_within(512..);
    two[SECURITY + 4] = 32;
    assert!(image::identity(&two, true).is_err());
    assert!(image::identity(&exe[..511], false).is_err());
    assert!(image::identity(&signed(exe[..320].to_vec()), true).is_err());
    let mut overlap = signed(exe.clone());
    overlap[148..152].copy_from_slice(&520u32.to_le_bytes());
    assert!(image::identity(&overlap, true).is_err());
    let mut section = signed(exe.clone());
    section[70] = 1;
    section[344..348].copy_from_slice(&32u32.to_le_bytes());
    section[348..352].copy_from_slice(&496u32.to_le_bytes());
    assert!(image::identity(&section, true).is_err());
    for at in [SECURITY, SECURITY + 4] {
        let mut partial = exe.clone();
        partial[at] = 8;
        assert!(image::identity(&partial, false).is_err());
        assert!(image::identity(&partial, true).is_err());
    }
    Ok(())
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn preflight_checks_the_previous_identity_before_any_build() -> Result<()> {
    let plain = build();
    let old = signed(plain.clone());
    check_previous(&plain, false, || panic!("unsigned"))?;
    assert!(check_previous(&plain, true, || panic!("upgrade")).is_err());
    assert!(check_previous(&old, false, || panic!("downgrade")).is_err());
    let error = check_previous(&old, true, || anyhow::bail!("wrong signer")).unwrap_err();
    assert_eq!(error.root_cause().to_string(), "wrong signer");
    check_previous(&old, true, || Ok(()))
}

#[test]
fn verify_the_exact_copy_and_never_resign_on_failed_verification() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("sign player {}", std::process::id()));
    fs::create_dir(&dir)?;
    let _temp = Temp(dir.clone());
    let old = dir.join("original.exe");
    let file = dir.join("staged.exe");
    let mut exe = build();
    let original = signed(exe.clone());
    let previous = || Some((old.clone(), hash(&original)));
    fs::write(&old, &original)?;
    fs::write(&file, &exe)?;
    let mut calls = Vec::new();
    let mut run = |op, path: &Path| -> Result<()> {
        calls.push(op);
        assert_eq!(path, file);
        if op == Operation::Sign {
            fs::write(path, signed(fs::read(path)?))?;
        }
        Ok(())
    };
    let result = sign(&file, hash(&exe), previous(), &mut run)?;
    assert_eq!(result, (hash(&original), true));
    assert_eq!(fs::read(&file)?, original);
    exe[510] = 3;
    fs::write(&file, &exe)?;
    let changed = sign(&file, hash(&exe), previous(), &mut run)?;
    assert_eq!(changed, (hash(&signed(exe.clone())), false));
    assert_eq!(
        calls,
        [Operation::Verify, Operation::Sign, Operation::Verify]
    );
    assert_eq!(fs::read(&old)?, original);
    fs::write(&file, build())?;
    let error = sign(&file, hash(&build()), previous(), |op, _| {
        assert_eq!(op, Operation::Verify);
        anyhow::bail!("untrusted or missing timestamp")
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "untrusted or missing timestamp");
    fs::write(&file, build())?;
    let changed = sign(&file, hash(&build()), previous(), |op, path| {
        assert_eq!(op, Operation::Verify);
        let mut bytes = fs::read(path)?;
        bytes[CHECKSUM] ^= 1;
        Ok(fs::write(path, bytes)?)
    });
    assert_eq!(
        changed.unwrap_err().to_string(),
        "player changed during signature verification"
    );
    fs::write(&file, &exe)?;
    assert!(
        sign(&file, hash(&exe), None, |_, path| {
            fs::write(path, &original)?;
            Ok(())
        })
        .is_err()
    );
    fs::write(&file, &exe)?;
    fs::write(&old, signed(exe.clone()))?;
    assert!(
        sign(&file, hash(&exe), previous(), |_, _| panic!(
            "changed source"
        ))
        .is_err()
    );
    Ok(())
}

#[test]
fn bind_certificate_and_timestamp_without_a_shell() -> Result<()> {
    let mut settings = Settings {
        version: 1,
        tool: std::env::current_dir()?.join("sign tool.exe"),
        certificate_thumbprint: "a".repeat(40),
        previous_certificate_thumbprint: None,
        timestamp_url: "https://time.invalid/service".into(),
    };
    settings.validate()?;
    settings.previous_certificate_thumbprint = Some("A".repeat(40));
    assert!(settings.validate().is_err());
    settings.previous_certificate_thumbprint = Some("b".repeat(40));
    settings.validate()?;
    let file = Path::new("space & player.exe");
    for (op, args) in [
        (
            Operation::Sign,
            vec![
                "sign",
                "/fd",
                "SHA256",
                "/tr",
                "https://time.invalid/service",
                "/td",
                "SHA256",
            ],
        ),
        (Operation::Verify, vec!["verify", "/pa", "/all", "/tw"]),
    ] {
        let command = settings.command(op, file);
        let expected = args.into_iter().chain([
            "/sha1",
            &settings.certificate_thumbprint,
            "space & player.exe",
        ]);
        assert!(command.get_args().eq(expected));
    }
    for endpoint in [
        "",
        "http://time.invalid",
        "https:///time",
        "https://a@b",
        "https://time.invalid:8443/time",
        "https://time.invalid/service#fragment",
        "https://a/?key=value",
    ] {
        settings.timestamp_url = endpoint.into();
        assert!(settings.validate().is_err());
    }
    Ok(())
}
