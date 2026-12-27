# Private play

Extract the entire archive into a new directory. Keep all the files together.
Everyone needs the same version. Open **Start.cmd** on Windows. On
Linux x86-64, open a terminal in the extracted Taktvale directory and run
`./taktvale-online lobby`. Use a private directory outside the kit for
invitations and worlds. Linux can issue invitations, host or relay games
and run a guided expedition without a GPU. Use Windows for the playable
3D clients.

## Start a room

1. Select **1** on the organizer's computer. Choose Emberford for an
   expedition, Alder Reach for a shared village, or a two-builder race.
   Supply a new folder under an existing private directory.
2. Keep the host folder. Give each player only their numbered folder over
   a private, authenticated channel. Each contains a private key. Never
   share the parent folder. Invitations last seven days for new connections.
3. For a LAN game select **2** to host, give the host folder and a new save
   directory. Choose direct and the host's LAN address with an available TCP
   port, for example `192.168.1.20:42423`. Use the address of your computer.
4. Each player selects **4**, their own folder, direct and that address.
   The organizer can join from a second menu while the host keeps running.
   Give each expedition player a new recording path for each connection.
   On Linux option **4** joins an expedition with the guide in control.
5. Type `stop` in the host window to end a session. Select **3** to
   reopen its world and **4** to rejoin. Leave the original save directory
   intact. To change the roster, issue a fresh set and use its host and
   player folders together.

## Play over the Internet

Use a trusted operator with a reachable TCP port on a separate machine.
Give that operator only the relay folder. Select **5** there to start one
relay for the room on an authorized listening address. The host and players
choose the relay option and enter its reachable name and port. Both sides
dial out. The relay pairs matching slots. The host still owns the world.
No hosted relay, matchmaking or router configuration comes with the kit.
Keep local computers private. Local programs can reach the player's short
loopback connection. If the relay stops, wait for the host to save and
exit. Restart the relay, choose **3** on the host to resume, then have
each player choose **4**. A private endpoint can also be used
for a rehearsal. Do not publish the installation directory as a file share.

## Controls

Press **F4** to change keys or sound. Press **H** for in-game hints.

* **Emberford.** Wait for all invited seats. Move with W A S D, use E,
  eat with Q, attack with J or K and dodge with Shift. G switches guided
  input. Other travelers and missing players after departure can follow
  the guide. Relay play schedules actions five turns ahead. Movement
  starts after five neutral turns. A high round-trip time can slow play.
* **Alder Reach.** Choose a target with Q and gather with E. Each player
  controls the builder on their invitation. The host saves the village.
* **Race.** Both players must be connected. Gather timber and stone. B
  makes a board from two timber. X turns a board and a stone into an axe.
  Pair loose timber before making the axe. If you have an odd amount,
  collect one more timber first. With energy left, the axe doubles
  the timber harvest. If energy runs out, gather one log at a time.
  The first builder holding one axe and two boards wins. Watch the
  score above the village. The host orders simultaneous requests.
  Reopening a finished save retains its result. Start a new world
  for a rematch.

If joining fails, check the room, software versions, unused seat, host
address, port, clock and invitation lifetime. Close a stale player process
before retrying. Replace the entire room if a key might have been shared.

## Read-only invitations

To allow one reader per invited viewpoint, provision from a terminal
with `./taktvale-online provision race 2 ../private/room --observers`.
Use a new private directory for each room. The option also works for
`emberford` and `alder`. Give a reader only their `observer-N` directory.
The view includes the chosen player's private warmth or energy when
applicable. Protect recordings and keys accordingly.

Start the host as usual. From another terminal run
`./taktvale-online observe ../private/room/observer-1 --direct 192.168.1.20:42423 256 120`.
Use the actual host address, or replace the route with
`--relay relay.example.org:42423`. The two numbers set a 64–512 byte
view budget and a limit of 1–36,000 replies. This prints JSON in the
terminal. It cannot play or recover a save. Reconnect after a disconnect
to receive a fresh image. The same executable accepts these commands in
PowerShell as `.\taktvale-online.exe`.
