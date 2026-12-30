# Private room server

Use this archive for a single host or relay on Windows or Linux x86-64.
Install the matching play kit on each player's Windows PC. The server
does not need a display, a scene, a GPU driver or a sound device.

Run the commands below in the extracted Taktvale directory. Use
`.\taktvale-online.exe` in PowerShell. Keep private files outside the
installation in an access-controlled directory. In the examples the
organizer owns a private directory called `../private`.

1. Check the source identifier with `./taktvale-online info`. All peers
   must use the same source. For a two-player building race run
   `./taktvale-online provision race 2 ../private/room`. Substitute
   `alder` and a seat count from 2 through 4 for co-op. `emberford` also
   works, but the play kit has no window for it. Its players connect
   their own client through `./taktvale-online join`.
2. Privately deliver each numbered player directory only to its owner.
   The host needs only the host directory. The relay needs only the relay
   directory. Protect each as a key. Issue a new room for new members,
   before the seven-day expiry, or if an invitation leaks.
3. Start a direct host with
   `./taktvale-online host ../private/room/host ../private/world --listen 192.168.1.20:42423`.
   Use a new world directory and your own listening address and TCP port.
   Players join that address from their own play kits.
4. Alternatively run
   `./taktvale-online relay ../private/room/relay --listen 192.168.1.40:42423`
   on a reachable server. Use the actual local address there. On the host
   replace the listen option with `--relay relay.example.org:42423`,
   using the relay's reachable DNS name and port. Players choose that same
   relay endpoint. No port forwarding is needed on the dialing machines.
5. Type `stop` on the host, wait for the stopped event and only then stop
   the relay. Use `resume` in place of `host` with the same world directory
   after a stop or failure. If the relay fails, wait for the previous host
   to exit, restart the relay, resume the host and reconnect the players.

Do not serve files from this directory. Never start two authorities from
copies of the same world. Limit access to invited users, keep the host
trusted and monitor the service. This kit supplies no public relay or
denial-of-service protection.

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
