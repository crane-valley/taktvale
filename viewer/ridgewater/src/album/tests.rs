use super::*;

#[test]
fn partial_reports_do_not_count_as_an_album() {
    assert!(audit(Path::new("src"), None).is_err());
}
#[test]
fn preserve_integers_and_reject_wrong_types() {
    assert!(!equivalent(
        &json!(2148008960u64),
        &json!(2148008961u64),
        true
    ));
    assert!(!equivalent(&json!(4), &json!(4.0), true));
    assert!(equivalent(
        &json!({"body":[1.0,0.33333334]}),
        &json!({"body":[1.0,0.33333333]}),
        false
    ));
    assert!(!equivalent(&json!(1.0), &json!(1.00001), false));
    assert!(equivalent(&json!(1.0), &json!(1.00001), true));
    assert!(!equivalent(&json!(1.0), &json!(1.001), true));
}

fn encode(pixels: &[u8]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut frame = encoder.write_header().unwrap();
    frame.write_image_data(pixels).unwrap();
    frame.finish().unwrap();
    data
}
#[test]
fn validate_decoded_pixels_header_and_end_of_file() {
    let a = [12, 24, 33, 255, 222, 212, 232, 255];
    let b = [13, 24, 33, 255, 222, 212, 232, 255];
    let mut image = encode(&a);
    assert_eq!(pixels(&image, [2, 1]).unwrap(), digest(&a));
    assert_ne!(pixels(&encode(&b), [2, 1]).unwrap(), digest(&a));
    assert!(pixels(&image, [1, 2]).is_err());
    let n = image.len();
    image[n - 1] ^= 1;
    assert!(pixels(&image, [2, 1]).is_err());
    assert!(pixels(&image[..n - 11], [2, 1]).is_err());
}
fn sample() -> (Recording, Script) {
    use taktvale_observer::wilds::{Plan, SAMPLE};
    let plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    let film = Recording::read(&record::reference(plan, 0, 0, 205).unwrap()).unwrap();
    let shots = Brief::read(include_bytes!("../../examples/river-bank.json"))
        .unwrap()
        .compose(&film)
        .unwrap();
    (film, shots)
}
fn series(script: Script, colors: &[u8]) -> Album {
    assert_eq!(script.cues.len(), colors.len());
    let frames=script.cues.iter().zip(colors).map(|(cue,&color)|json!({
        "subject":{"id":cue.subject},"png_sha256":digest(&[4,color]),"rgba_sha256":digest(&[color]),
    })).collect::<Vec<_>>();
    Album {
        manifest: json!({"record":{"history_sha256":"history","slot":0},"camera":script}),
        script,
        frames,
        assignment: None,
    }
}
#[test]
fn retakes_pair_by_subject_tick_and_occurrence() {
    let (_, mut script) = sample();
    script.cues.truncate(3);
    script.cues.push(script.cues[2]);
    let first = series(script.clone(), &[2, 3, 4, 5]);
    script.cues.drain(..2);
    script.cues[1].fov_y = 48.;
    let mut other = series(script, &[4, 6]);
    let result = compare::compare(&first, &other).unwrap();
    assert_eq!(result["matching_shots"], 2);
    assert_eq!(result["changed_images"], 1);
    assert_eq!(result["removed"], json!([1, 2]));
    assert_eq!(result["matches"][0]["same_pixels"], true);
    assert_eq!(result["matches"][1]["occurrence"], 2);
    assert_eq!(result["matches"][1]["before"], 4);
    assert_eq!(result["matches"][1]["camera_edits"], json!(["fov_y"]));
    let reverse = compare::compare(&other, &first).unwrap();
    assert_eq!(reverse["added"], json!([1, 2]));
    other.manifest["record"]["history_sha256"] = "other".into();
    assert!(compare::compare(&first, &other).is_err());
}
#[test]
fn keep_local_links_and_rebuild_the_notes_from_the_shot_list() {
    let (film, script) = sample();
    let rows:Vec<_>=script.cues.iter().map(|c|json!({"subject":{"kind":"hart","motion":"rest","at":[0,1]},"file":"ignore-me.png","tick":c.tick})).collect();
    let page = notes::folio(&film, &script, &rows).unwrap();
    let md = notes::markdown(&film, &script, &rows).unwrap();
    for (i, c) in script.cues.iter().enumerate() {
        let name = image_name(i, c.tick);
        assert!(page.contains(&name) && md.contains(&name));
    }
    assert_eq!(page.matches("<img ").count(), 6);
    assert!(
        !page.contains("ignore-me.png")
            && !md.contains("ignore-me.png")
            && !page.contains("http://")
            && !page.contains("<script")
    );
}
