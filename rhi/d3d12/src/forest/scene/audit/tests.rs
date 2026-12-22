use super::*;

const ALL: u32 = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
const COLOUR: State = D3D12_RESOURCE_STATE_RENDER_TARGET;
const DEST: State = D3D12_RESOURCE_STATE_COPY_DEST;
const SOURCE: State = D3D12_RESOURCE_STATE_COPY_SOURCE;
const BACK: Key = Key::BackBuffer;
const TARGET: Key = Key::Offscreen;
const WIND: Key = Key::Srv(Source::Wind);
const SPRITES: Key = Key::Srv(Source::Sprites);

fn make_frame() -> Result<(Audit, Graph)> {
    let mut a = Audit::new(true, false, None);
    let mut g = Graph::default();
    for (id, key, state, layout) in [
        (0, TARGET, COLOUR, Layout::Colour),
        (1, WIND, SAMPLED, Layout::Shader),
    ] {
        let shape = Shape::Texture {
            width: 8,
            height: 8,
            depth: 1,
            mips: 1,
            layers: 1,
            samples: 1,
            format: 28,
        };
        assert_eq!(
            g.resource(format!("{key:?}"), shape, Some("import"), Some(layout))?,
            id
        );
        a.register(id, key, id + 42, state)?;
    }
    a.pass(0);
    g.pass("main")?;
    let colour = (0, Region::Whole, CLEAR_COLOUR);
    g.access(0, Region::Whole, CLEAR_COLOUR)?;
    g.access(1, Region::Whole, SHADER)?;
    a.issue(&[colour])?;
    a.outputs.push(colour);
    a.bind(false);
    a.shader_read((1, Region::Whole, SHADER))?;
    Ok((a, g))
}

#[test]
fn recorded_changes_are_accounted_for_across_draws_and_after_the_last_use() -> Result<()> {
    let (mut a, g) = make_frame()?;
    a.draw()?;
    a.barrier(1, ALL, SAMPLED, DEST)?;
    a.barrier(1, ALL, DEST, SAMPLED)?;
    a.draw()?;
    a.barrier(0, ALL, COLOUR, SOURCE)?;
    let (report, exit) = a.finish(&g)?;
    assert_eq!(report["seed"], "unverified_entry");
    assert_eq!(report["draws"], 2);
    assert_eq!(report["checks"], 5);
    assert_eq!(report["covered"], 2);
    assert_eq!(report["intervals"][0]["via"], json!([0, 1]));
    assert_eq!(report["states"][0]["trailing"], json!([2]));
    assert_eq!(exit[&TARGET], SOURCE);
    assert_eq!(exit[&WIND], SAMPLED);
    Ok(())
}

#[test]
fn changing_shader_within_a_pass_requires_a_new_table() -> Result<()> {
    let (mut a, g) = make_frame()?;
    a.draw()?;
    a.invalidate_shader();
    assert!(a.draw().is_err());
    a.bind(false);
    a.draw()?;
    a.finish(&g)?;
    Ok(())
}

#[test]
fn a_valid_bind_cannot_mask_a_missing_barrier_on_any_draw() -> Result<()> {
    for prior_draws in [0, 1, 4] {
        let (mut a, _) = make_frame()?;
        for _ in 0..prior_draws {
            a.draw()?;
        }
        a.barrier(1, ALL, SAMPLED, DEST)?;
        let err = a.draw().unwrap_err().to_string();
        assert!(err.contains("Wind") && err.contains("Shader"));
    }
    Ok(())
}

#[test]
fn draws_recheck_current_outputs_and_let_motion_leave_before_sky() -> Result<()> {
    let (mut a, _) = make_frame()?;
    a.register(2, Key::Srv(Source::Motion), 44, COLOUR)?;
    let motion = (2, Region::Whole, CLEAR_COLOUR);
    a.outputs.push(motion);
    assert!(a.draw().is_err());
    a.issue(&[motion])?;
    a.draw()?;
    a.barrier(2, ALL, COLOUR, SAMPLED)?;
    assert!(a.draw().is_err());
    a.outputs.pop();
    a.draw()?;
    Ok(())
}

#[test]
fn coverage_is_bidirectional_and_distinguishes_pass_ids() -> Result<()> {
    let (mut a, mut g) = make_frame()?;
    a.draw()?;
    a.pass(1);
    g.pass("main")?;
    g.access(1, Region::Whole, SHADER)?;
    assert!(a.finish(&g).unwrap_err().to_string().contains("Unobserved"));
    let (mut a, g) = make_frame()?;
    a.draw()?;
    a.barrier(0, ALL, COLOUR, SOURCE)?;
    a.issue(&[(0, Region::Whole, COPY_FROM)])?;
    assert!(a.finish(&g).unwrap_err().to_string().contains("Undeclared"));
    assert!(Audit::default().finish(&Graph::default()).is_err());
    Ok(())
}

#[test]
fn invalid_before_states_partial_barriers_and_aliases_fail_closed() -> Result<()> {
    let (mut a, _) = make_frame()?;
    assert!(a.barrier(1, ALL, DEST, SAMPLED).is_err());
    assert!(a.barrier(1, 0, SAMPLED, DEST).is_err());
    assert!(a.barrier(1, ALL, SAMPLED, SAMPLED).is_err());
    assert!(a.barrier(1, ALL, SAMPLED, COLOUR).is_err());
    assert!(a.barrier(5, ALL, SAMPLED, DEST).is_err());
    assert!(a.register(9, Key::Msaa, 42, COLOUR).is_err());
    Ok(())
}

#[test]
fn zero_present_must_match_exactly_and_sprites_decay_between_submissions() -> Result<()> {
    let mut a = Audit::new(true, false, None);
    let zero = D3D12_RESOURCE_STATE_PRESENT;
    a.pass(0);
    a.register(0, BACK, 7, zero)?;
    a.barrier(0, ALL, zero, COLOUR)?;
    assert!(a.issue(&[(0, Region::Whole, PRESENT)]).is_err());
    a.barrier(0, ALL, COLOUR, zero)?;
    a.issue(&[(0, Region::Whole, PRESENT)])?;
    assert!(
        a.register(
            1,
            SPRITES,
            8,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE
        )
        .is_err()
    );
    a.register(1, SPRITES, 8, zero)?;
    assert!(a.issue(&[(1, Region::Whole, VERTEX_SHADER)]).is_err());
    Ok(())
}

#[test]
fn cold_and_chained_seeds_and_wind_history_are_checked_independently() -> Result<()> {
    let mut cold = Audit::new(false, true, None);
    assert!(cold.register(0, WIND, 9, SAMPLED).is_err());
    cold.register(0, WIND, 9, DEST)?;
    cold.wind_upload = Some(1);
    cold.wind_copy = Some(2);
    cold.wind_order()?;
    let prior = BTreeMap::from([(WIND, SAMPLED)]);
    let mut warm = Audit::new(true, true, Some(prior));
    assert!(warm.register(0, WIND, 9, DEST).is_err());
    warm.register(0, WIND, 9, SAMPLED)?;
    warm.wind_upload = Some(1);
    warm.wind_copy = Some(2);
    assert!(warm.wind_order().is_err());
    warm.wind_upload = Some(3);
    warm.wind_order()?;
    Ok(())
}

#[test]
fn whole_resource_state_cannot_be_both_a_copy_source_and_destination() -> Result<()> {
    let (mut a, _) = make_frame()?;
    a.barrier(1, ALL, SAMPLED, SOURCE)?;
    assert!(
        a.issue(&[
            (1, Region::layer(0), COPY_FROM),
            (1, Region::layer(1), COPY_TO)
        ])
        .is_err()
    );
    Ok(())
}
