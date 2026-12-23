//! Assemble user-provided sources without opening any project files or sockets.
use super::{Fault, Read, Value, integer, json, list, shape};
use taktvale_action::frontier::{
    MAX_BYTES,
    campaign::{
        Book, MAX_CHAPTERS, MAX_MANIFEST, MAX_PROJECT_BYTES, Manifest, PROJECT_VERSION, Progress,
        VERSION, outline, sample,
    },
};

pub fn schema() -> Value {
    let id = json!({"type":"string","pattern":"^[a-z0-9-]{1,24}$"});
    let title = json!({"type":"string","minLength":1,"maxLength":80});
    let amount = integer(0, 99);
    let stock = shape(json!({"timber":amount,"stone":amount,"berries":amount}));
    let anchor = shape(json!({
        "region":list(integer(i64::from(i32::MIN),i64::from(i32::MAX)),3,3),
        "local":list(integer(0,262143),3,3)
    }));
    let mut next = list(id.clone(), 0, MAX_CHAPTERS - 1);
    next["uniqueItems"] = json!(true);
    let chapter = shape(json!({
        "id":id,"title":title,"anchor":anchor,"travel_ticks":integer(0,i64::from(u32::MAX)),
        "fare":stock,"pack":stock,"bounty":stock,"next":next
    }));
    let campaign = shape(json!({"version":{"const":VERSION},"title":title,
        "first_tick":{"type":"string","pattern":"^(0|[1-9][0-9]{0,19})$"},
        "depot":stock,"chapters":list(chapter,1,MAX_CHAPTERS)
    }));
    let mut mission = super::schema();
    mission.as_object_mut().unwrap().remove("oneOf");
    mission["properties"]
        .as_object_mut()
        .unwrap()
        .remove("deployment");
    mission["properties"]["format"] = json!({"const":1});
    let entry = shape(json!({"chapter":id,"mission":mission}));
    shape(
        json!({"version":{"const":PROJECT_VERSION},"campaign":campaign,
        "missions":list(entry,1,MAX_CHAPTERS)}),
    )
}

fn project_fault(e: taktvale_action::frontier::campaign::ProjectError) -> Fault {
    if e.field.is_empty() {
        Fault::new(e.code)
    } else {
        Fault::at(e.code, &e.field)
    }
}

pub(super) fn request(args: &[String], input: impl Read) -> Result<(u8, Value), Fault> {
    match args {
        [op] if op == "schema" => Ok((
            0,
            json!({"version":PROJECT_VERSION,
                "campaign_project_schema":schema(),"max_project_bytes":MAX_PROJECT_BYTES,
                "max_chapters":MAX_CHAPTERS,"max_manifest_bytes":MAX_MANIFEST,
                "max_mission_bytes":MAX_BYTES,"max_animal_steps":taktvale_action::wilds::MAX_WORK,
                "max_mcp_frame_bytes":crate::mcp::MAX_FRAME
            }),
        )),
        [op] if op == "outline" => Ok((0, outline::guide().map_err(Fault::new)?)),
        [op, rest @ ..] if op == "compose" && (rest.is_empty() || rest == ["project"]) => {
            let input = crate::read_input(input, outline::MAX_OUTLINE as u64)?;
            let book = outline::compose(&input).map_err(project_fault)?;
            let mut report = outline::preview(&book).map_err(Fault::new)?;
            if report["ok"] != true {
                return Ok((3, report));
            }
            if !rest.is_empty() {
                report["campaign_project"] = book.project();
            }
            Ok((0, report))
        }
        [op] if op == "sample" => {
            let book = Manifest::read(sample::MANIFEST)
                .and_then(|m| m.bind(sample::templates()?))
                .map_err(Fault::new)?;
            Ok((
                0,
                json!({"campaign":book.id(),"campaign_project":book.project()}),
            ))
        }
        [op, rest @ ..] if op == "check" && rest.len() <= 1 => {
            let data = crate::read_input(input, MAX_PROJECT_BYTES as u64)?;
            let book = Book::read_project(&data).map_err(project_fault)?;
            let progress = Progress::new(&book);
            let report = if let [route] = rest {
                let mut run = progress.rehearse(route).map_err(Fault::new)?;
                let last = run
                    .legs
                    .last()
                    .ok_or_else(|| Fault::new("expected_route"))?;
                run.report["chapter"] = json!(last.chapter);
                run.report["world_save"] = json!(last.save);
                run.report
            } else {
                progress.check().map_err(Fault::new)?
            };
            Ok((if report["ok"] == true { 0 } else { 3 }, report))
        }
        _ => Err(Fault::new("usage")),
    }
}
