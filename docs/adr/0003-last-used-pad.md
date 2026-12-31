---
status: accepted
date: 2026-12-30
---

# Give the seat to the pad used last

## Context and problem statement

A local player has one seat, but several pads can be connected. A DualSense
may only charge while an Xbox pad is in use, or lie on USB while a second one
plays over Bluetooth. A translator such as Steam Input shows one pad twice: as
Raw Input reports and as an XInput slot. Which source counts?

Until now a fixed order decided. The first XInput slot and the first native
pad that reported were the only candidates, and the one that the setting
prefers silenced the other, even when nobody touched it.

## Decision drivers

- A pad that nobody touches must not silence the one in use.
- One press on one pad must stay one press, however many sources show it.
- Prompts must name the pad in the hand and must not flicker.
- No dependency on a vendor library and no undocumented call.

## Considered options

1. Keep the fixed order and let the player pick a pad in the settings.
2. Merge all pads into one state.
3. Give the seat to the source used last, and take presses at the same time
   for one pad.
4. Recognize translated copies by their device and drop them.

## Decision outcome

Option 3.

- `Controllers` reads all four XInput slots and every DualSense. `Seat` gets
  all of them as a list with a time and has no platform code.
- A press, or a stick pushed more than half way, asks for the seat. It gets it
  only while the holder is at rest, so a pad that lies on a table cannot
  interrupt a held direction.
- A translated copy moves at the same time as its original. A source that the
  setting ranks lower, or as high as the holder, waits 50 ms. If the holder
  moves within that time, both are one pad and the holder stays. A source that
  ranks higher takes over at once, and also when the holder began only just
  before it. It does not take over within 50 ms after the holder came to rest:
  that press is the copy of a short tap.
- Until a pad has been used, the setting alone decides.
- Losing the focus keeps the holder. Losing the pad ends its buttons. After
  either, and when a pad arrives, each button, trigger and stick counts only
  after it was at rest once.

Option 1 leaves the fault in place until the player finds the setting. Option 2
doubles presses of a translated pad when its copy comes one frame later, and it
has no answer to which names to show. Option 4 needs the device behind an XInput
slot, which XInput does not tell in its documented interface.

## Consequences

- The first press after a change to a pad of lower rank comes 50 ms late, and a
  tap shorter than that only moves the seat. Later presses have no delay.
- Two people pressing at the same moment on two pads count as one pad. A seat
  has one player, so this is accepted.
- An input that only the translator makes, such as a back button mapped to A,
  moves the seat to the copy. The next ordinary press moves it back.
- A stick that drifts beyond the dead zone counts as use and keeps the seat. One
  that has not rested since the pad arrived or the focus came back does neither.
- The rule for each part came after this record, on 2027-01-01. Until then the
  whole pad had to be at rest at one moment, so a worn stick or a finger on a
  trigger silenced every button.
- Microsoft [advises](https://learn.microsoft.com/en-us/windows/win32/xinput/getting-started-with-xinput)
  against asking empty XInput slots every frame. One took about 55 microseconds
  on the development PC. After the first sample one slot is asked every 200 ms,
  so a new pad is found within a second.
- Steam Input and an Xbox pad have to be tried by hand. Tests cover the delays
  with synthetic states.
