# The built-in demo

[简体中文](demo.md) · **English** · [all of the manual](../MANUAL.en.md)

The **Built-in demo** tile on the Albums page plays a piece the application carries with it, on the stage. It needs no
file, so the 3D scene, the meter bank, HRTF switching and head tracking are all demonstrable the
moment you install — AC-4 and APAC spatial material is hard to come by otherwise. Playing any track stops it. The demo defaults to **Repeat one**; press the repeat button in the
playing controls for **Play once** to stop after one run. Pause, resume, seeking and replay after the end use
the ordinary transport controls. The demo's mode does not change any playlist's mode.

**It is not decoded.** The sound is synthesised by the application in real time and never passes
through the decoder, which is why the container under **Status** reads `built-in demo`
rather than `raw AC-4` or `ISO BMFF`. It can show you that the output path, the renderer, the scene
view and the meters are working; it can say nothing about the decoder. That cuts the other way too,
and usefully: when something misbehaves, playing the demo separates a decoding problem from an output
problem in one step.

The demo keeps your place in the playlist. On the stage, **Stop demo** replaces **Stream**.
Press it to restore the previous file at its saved position, paused. Returning to the library keeps
the demo playing. Double-click a playlist file to end the demo and play that file.

## The piece

Pachelbel's Canon in D (1694, public domain), about three minutes. Choosing a piece everyone knows
is deliberate: if the renderer drops a voice or puts an object in the wrong place, an unfamiliar
piece just sounds like itself, whereas in the canon the second voice is playing what the first
played eight beats ago — the thing to compare against is already in your short-term memory.

The three violins play one melodic line, two bars apart. On stage they share a circular path with
their angular offset proportional to their delay, so **what you hear echoing is what you see going
round**.

## What it demonstrates, in order

The piece is divided into phases, each showing one thing. Boundaries fall where the bass returns to
its first note:

| Roughly | What to watch |
| --- | --- |
| 0–20 s | The bass alone, then the three violins entering in turn. Plain bearing, and the trails. |
| 20–60 s | Three voices circling, 120° apart. The canon's form becomes the scene's structure. |
| 60–87 s | The densest passage in the piece. Deliberately *not* split into objects: the three lines keep flying. |
| 87–127 s | Twin objects on the same material in the same timbre, one head-locked and one scene-relative. Turn your head and only one follows you — the single comparison in this manual most worth trying yourself. |
| 127–153 s | The keyboard: every ringing note gets an object of its own, placed by its pitch. Higher notes sit further right and higher up, and sharps sit further back, because that is where the black keys are. |
| 153–173 s | What the metadata can say and the audio cannot: an object at full gain sounding nothing (the footprint keeps its gain ring while the cube recedes), an object switching `metadata_active` on and off, and two whose gain ramps rather than steps. |
| 173 s– | Back to the circling, and the close. |

**The demo produces a lot of hollow wire boxes**, the keyboard phase most of all. Its sixteen object
slots are time-division multiplexed: when a note takes a slot over, the player sends a position
update with a zero-frame ramp, so that object **teleports** to the new note's place. Those hollow
marks therefore say "this slot changed hands", not "an object flew across the room" — they are the
jump annotation described under [the 3D scene](scene.en.md). The circling phases are the opposite:
their position updates carry ramps, and come out as even trails.

**About height**: pitch is mapped to elevation, and that mapping is clearly visible but only coarsely
audible. Elevation cues come almost entirely from the folds of your own ears, and the difference
people can resolve there is 10°–20°, far worse than from side to side. That limit is itself the
point: it makes this the place to compare
[software binaural and HRTFs](playback.en.md#software-binaural-and-hrtfs) — load a different SOFA profile and
watch how much more, or less, of that height contour you can actually hear.
