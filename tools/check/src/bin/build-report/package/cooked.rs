//! Cross-check packaged products without executing either the player or the cooker.
use super::*;
use std::io::{Read, Seek, SeekFrom};

pub fn site(dir: &Path, record: &Value) -> Result<()> {
    let mut pack = fs::File::open(dir.join("fir-creek.tvf"))?;
    let mut footer = [0; 44];
    pack.seek(SeekFrom::End(-44))?;
    pack.read_exact(&mut footer)?;
    let n = u32::from_le_bytes(footer[..4].try_into()?);
    ensure!(
        &footer[36..] == b"TVFIR003"
            && (1..=1 << 20).contains(&n)
            && record["directory"]["directory_bytes"] == n
            && record["directory"]["payload_bytes"]
                == pack
                    .metadata()?
                    .len()
                    .checked_sub(u64::from(n) + 44)
                    .context("Short pack")?,
        "Unexpected TVF directory"
    );
    pack.seek(SeekFrom::End(-44 - i64::from(n)))?;
    let mut directory = vec![0; n as usize];
    pack.read_exact(&mut directory)?;
    let digest = Sha256::digest(&directory);
    ensure!(
        digest[..] == footer[4..36] && record["directory"]["pack"] == format!("{digest:x}"),
        "TVF directory mismatch"
    );
    verify_site(
        &read(&dir.join("fir-creek.tvfc"))?,
        &digest,
        &record["product"],
    )
}

fn verify_site(bytes: &[u8], directory: &[u8], receipt: &Value) -> Result<()> {
    let (header, mut tail) = bytes
        .split_at_checked(8 + 32 + 3 * 36)
        .context("Short site header")?;
    ensure!(
        &header[..8] == b"TVFC0001"
            && &header[8..40] == directory
            && receipt["manifest_blake3_256"] == blake3::hash(header).to_hex().as_str(),
        "Wrong site header or directory"
    );
    for (key, entry) in ["metadata_bytes", "full_bytes", "lean_bytes"]
        .into_iter()
        .zip(header[40..].as_chunks::<36>().0)
    {
        let count = u32::from_le_bytes(entry[..4].try_into()?);
        let (part, rest) = tail
            .split_at_checked(count as usize)
            .context("Short site section")?;
        ensure!(
            count > 0 && receipt[key] == count && blake3::hash(part).as_bytes()[..] == entry[4..],
            "Incorrect site {key}"
        );
        tail = rest;
    }
    ensure!(tail.is_empty(), "Unexpected bytes after terrain");
    Ok(())
}

fn view(dir: &Path, name: &str, scene: &[u8], receipt: &Value) -> Result<()> {
    let bytes = read(&dir.join(name))?;
    ensure!(
        bytes.starts_with(b"TVVIEW01")
            && receipt["format"] == "TVVIEW01"
            && receipt["bytes"] == bytes.len()
            && receipt["source_bytes"] == scene.len()
            && receipt["file"] == name
            && receipt["file_blake3_256"] == blake3::hash(&bytes).to_hex().as_str()
            && receipt["source_blake3_256"] == blake3::hash(scene).to_hex().as_str(),
        "View receipt mismatch for {name}"
    );
    Ok(())
}

pub fn passage(dir: &Path, entry: &Value) -> Result<()> {
    let bytes = read(&dir.join("Port/game.tvg"))?;
    let (header, tail) = bytes.split_at_checked(80).context("Short game header")?;
    let (book, scene) = tail
        .split_at_checked(u32::from_le_bytes(header[8..12].try_into()?) as usize)
        .context("Short campaign")?;
    let id = blake3::hash(&bytes).to_hex();
    ensure!(
        &header[..8] == b"TVGAME01"
            && entry["file_blake3_256"] == id.as_str()
            && read(&dir.join("Port/game.id"))? == id.as_bytes()
            && book.starts_with(b"TVBOOK01")
            && scene.len() == u32::from_le_bytes(header[12..16].try_into()?) as usize
            && blake3::hash(book).as_bytes()[..] == header[16..48]
            && blake3::hash(scene).as_bytes()[..] == header[48..80]
            && read(&dir.join("Source/scene.json"))? == scene,
        "Mismatched game sections"
    );
    let village = read(&dir.join("Port/village.tvc"))?;
    let mut tip = String::with_capacity(64);
    for byte in village.get(20..52).context("Short settlement header")? {
        use std::fmt::Write;
        write!(&mut tip, "{byte:02x}")?;
    }
    ensure!(
        (89..=88 + 2 * 1024 * 1024).contains(&village.len())
            && village.starts_with(b"TVCAMP02\x04\x00\x00\x00")
            && entry["settlement"]["tip"] == tip
            && village.len() - 88 == u32::from_le_bytes(village[52..56].try_into()?) as usize
            && Sha256::digest(&village[..village.len() - 32])[..] == village[village.len() - 32..],
        "Invalid settlement transfer"
    );
    Ok(())
}

pub fn views(
    root: &Path,
    dir: &Path,
    meta: &Value,
    source: &mut impl FnMut(&str) -> Result<String>,
) -> Result<()> {
    let (entry, file, magic) = if meta["bellback"]["version"] == 2 {
        let entry = &meta["bellback"];
        for preset in ["dusk", "trail", "fighters", "guardian"] {
            let name = format!("viewer/bellback/examples/{preset}.json");
            source(&name)?;
            view(
                dir,
                &format!("{preset}.tvv"),
                &read(&root.join(name))?,
                &entry["views"][preset],
            )?;
        }
        (entry, "journey.tvx", b"TVTRIP01")
    } else if !meta["expedition"].is_null() {
        let entry = &meta["expedition"];
        view(
            dir,
            "scene.tvv",
            &read(&dir.join("scene.json"))?,
            &entry["view"],
        )?;
        (entry, "journey.tvx", b"TVTRIP01")
    } else if !meta["campaign_book"].is_null() {
        let entry = &meta["campaign_book"];
        view(
            dir,
            "scene.tvv",
            &read(&dir.join("trail.json"))?,
            &entry["view"],
        )?;
        (entry, "campaign.tvb", b"TVBOOK01")
    } else {
        return Ok(());
    };
    let data = read(&dir.join(file))?;
    ensure!(
        entry["product"] == file
            && data.starts_with(magic)
            && entry["file_blake3_256"] == blake3::hash(&data).to_hex().as_str(),
        "Wrong shared product {file}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passage_links_the_selected_view_and_settlement_even_with_intact_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path();
        fs::create_dir(path.join("Port"))?;
        fs::create_dir(path.join("Source"))?;
        let book = b"TVBOOK01example";
        let scene = b"{}";
        let mut bytes = b"TVGAME01".to_vec();
        bytes.extend((book.len() as u32).to_le_bytes());
        bytes.extend((scene.len() as u32).to_le_bytes());
        bytes.extend(blake3::hash(book).as_bytes());
        bytes.extend(blake3::hash(scene).as_bytes());
        bytes.extend(book);
        bytes.extend(scene);
        fs::write(path.join("Source/scene.json"), scene)?;
        fs::write(path.join("Port/game.tvg"), &bytes)?;
        let id = blake3::hash(&bytes).to_hex();
        fs::write(path.join("Port/game.id"), id.as_bytes())?;
        let mut transfer = b"TVCAMP02\x04\x00\x00\x00".to_vec();
        transfer.extend(126u64.to_le_bytes());
        transfer.extend([0xab; 32]);
        transfer.extend(2u32.to_le_bytes());
        transfer.extend(b"{}");
        transfer.extend(Sha256::digest(&transfer));
        fs::write(path.join("Port/village.tvc"), &transfer)?;
        let mut receipt =
            json!({"file_blake3_256":id.as_str(),"settlement":{"tip":"ab".repeat(32)}});
        passage(path, &receipt)?;
        receipt["settlement"]["tip"] = json!("cd".repeat(32));
        assert!(passage(path, &receipt).is_err());
        receipt["settlement"]["tip"] = json!("ab".repeat(32));
        fs::write(path.join("Source/scene.json"), b"[]")?;
        assert!(passage(path, &receipt).is_err());
        fs::write(path.join("Source/scene.json"), scene)?;
        transfer[12] ^= 1;
        fs::write(path.join("Port/village.tvc"), &transfer)?;
        assert!(passage(path, &receipt).is_err());
        Ok(())
    }

    #[test]
    fn site_binds_its_pack_and_both_terrain_sections() -> Result<()> {
        let mut data = b"TVFC0001".to_vec();
        let id = [5; 32];
        data.extend(id);
        for byte in [1, 2, 3] {
            data.extend(1u32.to_le_bytes());
            data.extend(blake3::hash(&[byte]).as_bytes());
        }
        let receipt = json!({"metadata_bytes":1,"full_bytes":1,"lean_bytes":1,"manifest_blake3_256":blake3::hash(&data).to_hex().as_str()});
        data.extend([1, 2, 3]);
        verify_site(&data, &id, &receipt)?;
        assert!(verify_site(&data, &[6; 32], &receipt).is_err());
        for i in [0, 40, 148, 149, 150] {
            let mut changed = data.clone();
            changed[i] ^= 1;
            assert!(verify_site(&changed, &id, &receipt).is_err());
        }
        assert!(verify_site(&data[..150], &id, &receipt).is_err());
        data.push(1);
        assert!(verify_site(&data, &id, &receipt).is_err());
        Ok(())
    }
}
