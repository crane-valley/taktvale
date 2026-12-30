---
status: accepted
date: 2026-12-30
---

# Let a game fill one stream of sound

## Context and problem statement

The engine could play short clips on eight XAudio2 voices and nothing else. A
game that makes its music as it plays, or that shows words when they are heard,
got no help. An external game wrote its own output on WASAPI for that. Alder
Reach had to notice a dead output, wait and open the next one itself. What does
the engine offer for sound?

## Decision drivers

- A game can make every sound itself and knows which part of it is heard now.
- Headphones that come or go never end the sound, and no game has code for it.
- Time goes on without an output, so that a game may hang events on it.
- One output path in the engine, tested without an output where possible.

## Considered options

1. Keep XAudio2 and add a voice for a stream.
2. A portable audio library.
3. A stream on WASAPI that calls the game, with the clips on top of it.

## Decision outcome

Option 3, `Stream` and `Clips` in feature `sound` of `taktvale-windows`. The
[client crate](0006-one-crate-to-start-a-game.md) has them too.

- `Stream::start` takes a closure that fills frames of two `f32` at 48 kHz. It
  runs on a thread with the priority of professional audio.
- The stream is a shared one in the format of the game. Windows converts it.
- A listener tells when another output becomes the default. The stream then
  fades out for 10 ms, opens the new one and fades in. It also opens again after
  an error, at the latest after half a second.
- `Stream::heard` counts the frames at the ear. It comes from the position that
  the [clock of the device](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclock-getposition)
  gives together with its time. It never goes back.
- What a change of the output took is made up for: the game fills those frames
  too, and nobody hears them. The same goes for a PC without an output. Of a
  longer gap, such as the sleep of a PC, only a second is made up for.
- `Clips` mixes up to eight clips in such a closure.
- The game still decides what sounds, how loud, and what it tells the player.
- XAudio2 is gone, and so is the retry in Alder Reach.

Option 1 keeps two ways to make a sound, and a voice of XAudio2 does not say
which frame is at the ear. Option 2 brings dependencies, and the parts that are
hard here, the change of the output and the time, still have to be checked for
each platform.

### Consequences

- Good, because music, effects and captions of a game can share one clock.
- Good, because a game has no code for lost devices.
- Bad, because the closure runs a hundred times a second and a slow one is heard
  as clicks. `Status::missed` counts them.
- Bad, because the stream plays silence while nothing sounds, which keeps the
  output awake. XAudio2 did the same.
- Bad, because it is only for Windows. The mixer of the clips is plain code.

### Confirmation

- Unit tests cover the time without an output, the sleep of a PC, the fades, the
  cut of what is too loud and the mixer.
- `cargo test --manifest-path rhi/windows/Cargo.toml --features sound a_new_output_costs_no_time -- --ignored`
  opens the default output again three times in a row while it plays. On a PC
  with Windows 11 no frame was missed in 34 runs, the time heard moved by 14 ms
  in the median and 41 ms at most, and it took 42 ms from the closure to the
  ear.
- Another output was not plugged in or chosen in these runs.
- The [external consumer](../external-consumer.md) plays a pulse and waits until
  it was heard.
