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
   `emberford` or `alder` and a seat count from 2 through 4 for co-op.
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
