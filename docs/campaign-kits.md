# Package your own expedition

Start with the [campaign authoring walkthrough](campaign-authoring.md)
and an expedition scene such as
[trail.json](../viewer/bellback/examples/trail.json). The campaign defines
the chapters, maps, encounters and supply rules. The scene controls the
presentation. Both are UTF-8 JSON. Players can launch the game directly from
the extracted kit.

For a complete example, [Lanterns at Low Tide](expedition-landmarks.md)
pairs five playable chapters with a windmill and lighthouse scene.
[Try a draft](campaign-drafts.md) straight from the player before
building a ZIP.

## Build and try it

Use the same [Windows x64 build environment](beacon-road.md) as the
sample kit, including the pinned Rust compiler, cached dependencies and
`TAKTVALE_DXC` pointing to the installed x64 shader compiler. From the
repository root, use a fresh directory and a trusted source tree.

```powershell
cargo run --frozen --release --manifest-path viewer/bellback/Cargo.toml --example playkit -- --campaign Revised.json --scene viewer/bellback/examples/trail.json "My expedition"
```

Send players `dist/taktvale-campaign-x86_64-pc-windows-msvc.zip` from
inside the output folder. Verify the accompanying SHA-256 against a
trusted value. Extract into a writable location. Run `Taktvale/Start.cmd`
to see the opening supply camp and `Journey-.../Resume.cmd` after a normal
exit to continue in a new journey folder. The [instructions in the
kit](../viewer/examples/playkit/CAMPAIGN.md) cover movement, combat,
automated practice, loopback play and exporting the game for editing.

The output contains the bound chapter files in `Campaign`, the supplied
scene in `trail.json`, the player, the headless party tool and notices.
The two input paths and neighboring files stay out of the ZIP. The
launchers use fixed paths. They interpolate no chapter IDs or project
titles. To publish the standard story with its scout orders and
sample-specific guide, use `--beacon-road NEW_DIRECTORY`.

## What a successful build checks

1. The installed tools parse the project, create the chapter files and
   load them again. The player checks map limits and a scene of at most
   16 KiB with `expedition` enabled. The starting history must agree with
   the party tool.
2. The route survey must find at least one complete path. The first
   complete path in survey order becomes `campaign.rehearsal_route`
   in `kit.json`. Compare `completed_paths` with `paths` and run
   `taktvale-party campaign check Campaign` to diagnose blocked branches.
3. After extraction, the builder checks the inventory and rehearses the
   opening chapter with four socket seats. The three guest saves must
   match the host byte for byte.
4. The player stops one input into the first chapter and resumes through
   the end of the chosen route. The resulting progress file must match
   a continuous run by the standalone party tool. Both probes write
   outside the installation. The inventory must remain unchanged before
   the ZIP moves to `dist`.

These are local CPU checks. Use `road preview` and play on a target GPU
to inspect cameras, signage, possible obstructions and controls. To
iterate without rebuilding, export, edit, import and play a copy in the
extracted kit. Republish from a fresh output directory when ready.
A failed build may leave a working directory outside `dist`.
