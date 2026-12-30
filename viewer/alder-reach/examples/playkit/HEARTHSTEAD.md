# A village under the windmill

Extract the entire folder to a writable location on Windows x64. The player uses Direct3D 12. It contains the builder models and terrain and needs no compiler, editor, account or external asset downloads.

Open settings with **F4**, Xbox **Menu** or DualSense **Options**.
Use Tab or a shoulder button for Preferences. Choose one of ten menu
languages, windowed or borderless display, a frame limit and what happens
when you switch away. Local time pauses by default. A remote host keeps
running. Choose **DualSense / Steam Input** for PlayStation labels on a
translated pad. Save with S, Y or Triangle to keep changes on this PC.
To quit with a controller, confirm Exit twice in Preferences.

| Open | What happens |
| --- | --- |
| Start.cmd | Watch four builders follow the brief at dusk. After the last input the demo pauses. You can still turn the camera and switch builders. |
| Play.cmd | Take over the finished settlement in daylight. This session is temporary. |
| Village.cmd | Create a persistent village at the end of the brief, or continue the existing Village directory. Press P to unpause. Exit with Esc before copying the directory. |
| Host.cmd | Play as builder 1 on this PC. Create a shared Cooperative save after the brief or resume it. |
| Builder 2.cmd, Builder 3.cmd, Builder 4.cmd | Take a free seat after Host has opened the village. |
| Watch.cmd | Follow the players at up to 30 FPS. Use 1 to 4 to choose whom to follow. |
| Photos.cmd | Render the last boundary at dusk, replay the plan and check the PNGs. Find the images and capture.json in the new Alder folder. |

In solo play use 1 to 4 to select the active builder. Right drag orbits the camera. The wheel changes distance. C toggles the overview. WASD or arrows walk. P toggles pause and period steps one input in a paused demo. H shows recipes. F1 hides the HUD, F2 shows depth and F3 shows region boundaries. F5 changes the sun, F6 toggles fill lights and F11 cycles frame limits. The default is 60 FPS.

Move near a resource, press Q to select it and E to gather. B makes boards and X makes an axe. Turn to place the site marker and press V to build a storehouse, G for a hearth or N for a cabin. Select a target with Q, cycle inventory with Tab, give with T and withdraw with R. F eats fruit.

## Share the village with local tools

Use Host and the other windows on a trusted computer. The host listens only on 127.0.0.1 port 42730. Anyone on this computer can join a free seat. In a connected game, P pauses your own view and the host keeps time. Close the guests before you close the host with Esc. Use Host again to continue. Reconnect to inspect the village after an unexpected disconnect before repeating an order.

An agent can use a free seat without opening another game window. To take a photograph while the host is open, run the first command in the extracted folder. The second command opens an interactive connection on seat 3. Type `"sync"` to see the current state and `"leave"` to close the connection.

```bat
.\taktvale-alder.exe --light dusk live 127.0.0.1:42730 Visit cameras.json
.\taktvale-camp.exe join 127.0.0.1:42730 3
```

Use a new folder for every photograph. See the [session guide](https://github.com/crane-valley/taktvale/blob/main/docs/settlement-session.md) for guided playback, order IDs, recording and the dedicated server.

## Change the plan

Keep a copy of the original folder. Change settlement.json in your copy, then use Start or Play again. Changes do not rewrite a persistent village. For a fresh save, choose a new name. Run these commands from the extracted folder in Command Prompt.

```bat
.\taktvale-alder.exe inspect end --brief settlement.json
.\taktvale-alder.exe cameras end cameras.json --brief settlement.json
.\taktvale-alder.exe --fps 30 --lean demo --brief settlement.json
.\taktvale-alder.exe new SecondVillage --brief settlement.json
.\taktvale-alder.exe resume SecondVillage
```

The first two commands print JSON without starting the graphics device. The first includes a list of valid anchors for cameras.json. Moving a building keeps its camera attached when the construction order preserves its ID. Changing the construction order may require updating the building number in a camera.

Read the [authoring guide](https://github.com/crane-valley/taktvale/blob/main/docs/settlement-authoring.md) for inventory limits, planning and tool access. This kit supports four local roles on one PC.
