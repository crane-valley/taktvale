# Direct and relayed play

The online host owns an ordinary Emberford expedition or an Alder Reach
settlement. Two to four players can take part. An Alder race has exactly two
builders. Both must be present to act. The first accepted order that leaves a
builder holding an axe and two boards wins. The authority derives the score
from the packs after each commit. No extra state or wall time enters a save.
A race admits walking, harvesting timber and stone, and crafting boards and an
axe. Material limits reserve enough resources to finish.

## Compatibility and trust

Keep both local protocols on loopback. A private ingress queue takes the
verified remote seat and the matching local socket together. Each game checks
the seat again before accepting its own greeting. The settlement response
header reserves clock value 2 for a race, with the two low bits of the next
byte carrying connected seats. Other clocks leave that byte zero. Existing
live, guided and expedition traffic and saves retain their encodings. Older
settlement clients must reject the new clock.

A room has one issuer and distinct host, relay and player identities. Only
public certificates and the recipient's own key leave the organizer. The
issuer key is ephemeral. Only TLS 1.3 is allowed. Accept one room roster,
protocol, game, source and seat on each link. A direct connection authenticates
the host end to end. The optional relay pairs authenticated outbound
connections for a matching seat and has no destination selector. A second
TLS connection between player and host protects game traffic even on this
route. Losing a relay may interrupt play. It cannot authorize moves.

The local graphical player and its loopback bridge share a trusted machine.
The host is authoritative and must be trusted by all players. The relay may
observe connection metadata, delay traffic or refuse service. Never publish
game keys with binaries or recordings. Keep the organizer's copy private.
A new room can resume the same saved game with new credentials.
