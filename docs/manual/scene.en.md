# The 3D scene

[简体中文](scene.md) · **English** · [all of the manual](../MANUAL.en.md)

Drag to **orbit the scene**. Both azimuth and elevation stay where you release the pointer.
Use `Shift` + drag to pan and scroll to zoom. Select `ISO` / `TOP` / `BACK` / `SIDE` in the scene
toolbar for a preset view, or `POV` for [the listener's view](#the-listeners-view). `RESET` restores the default angles, zoom and pan. The `ORTHO` / `PERSP`
group next to them switches between orthographic and perspective projection. When the toolbar has no
room for them (a narrow window, or the lyrics panel open), both groups move into **View** in the **...** menu.
While **Page** displays lyrics or cover art in place of the 3D scene, both groups are hidden.

**That switch is not a matter of taste; it answers a specific problem.** The footprint carries gain
by growing, so an object quieter than **−18.8 dB** has a footprint narrower than its own cube — and
an orthographic straight-down view puts a cube and the footprint beneath it on exactly the same
pixels:

![Orthographic and perspective compared from straight down. The footprints of the -26 dB and -33 dB objects are completely covered by their own cubes in ORTHO, and reappear in PERSP once parallax slides the two apart.](../../assets/readme/projection-modes.svg)

Below that crossover a footprint is **invisible** in `ORTHO` + `TOP`. Perspective separates the two
by parallax — by more the further the object sits from the view axis — and the footprints come back.
So when something is missing from a straight-down view, try the projection toggle first.

Click **Sit down** in the toolbar to bring up the chair and seat the listener, and **Stand up** to go back. Both work while playback is paused. In [the room view](#the-room-view) the listener always sits, so the button is not there.

**At most 22 objects are drawn at once.** Past that, the bottom left says how many were left out —
left out of the picture, not out of the audio.

**Reference frames:** with element numbers enabled, **black numbers identify scene-relative objects**
and **white numbers identify head-locked objects**. Live counts for both appear above the scene in
fixed square badges with centred numbers, so nothing shifts when a count goes from one digit to two.

The difference **only exists while the head turns**, and it runs the opposite way to the intuition:

![Reference frames compared, head forward and then turned 45 degrees. The scene-relative object stays in its cell while its bearing changes from 100 to 55 degrees; the head-locked object keeps a bearing of 75 degrees while its place swings 45 degrees with the head.](../../assets/readme/reference-frames.svg)

Each keeps a different thing constant: **scene relative keeps its place and gives up its bearing;
head locked keeps its bearing and gives up its place**. And **the bearing is what you hear**. So the
head tracking everyone knows — sound pinned to the room, something apparently moving past you as you
turn — is **scene relative**. **Head locked** sounds like nothing changed at all; only the picture
follows your head.

The one that moves on screen is the one that does not move in your ears.

**Trails** mark where each object has been. The player takes a position every **40 ms** and keeps
the most recent **40** marks, or **1.6 seconds** of history. Each mark starts at 0.30 of the cube's
edge length. With **Dynamic footprints and trails (LVL)** on, it scales with the level measured at
that point in time. Older marks are paler, so the bright end is the newest.
Each mark also drops a fainter copy of itself onto the floor. That
projection is not decoration: at a grazing or axis-aligned view the airborne marks carry no depth at
all, and the projection is what still places the path on the grid.

The **gap between marks is speed**. An OAMD ramp is a piecewise-linear path, so it comes out as
evenly spaced marks, and the shorter the ramp the wider they spread.

**But "crossed quickly" and "was never in between" are different things, and spacing alone cannot
tell them apart.**

![A travelled trail and a jumped one compared. On the left ten solid marks are evenly spaced, so the object crossed the room, and they grow and shrink with its level. On the right the marks bunch at each side, the two facing the gap are hollow outlines, a short arrow sits at the end it left, and nothing joins them.](../../assets/readme/trail-jumps.svg)

When the metadata moves an object **instantly** — a position update whose ramp is zero frames — the
player draws **both ends of that jump as hollow wire boxes**, 1.6 times the size of an ordinary mark
and **never faded by age**, because these are the two marks the eye is meant to find. At the end the
object **left**, a short arrow points the way it went. The arrow is measured in screen points, so it
stays the same size at any zoom.

Nothing joins the two, deliberately: none of that distance was travelled. Joined by a line — or left
solid like every other mark — the jump would read as "it crossed the room very fast", which is
exactly the reading worth preventing.

Two thresholds, and they are not the same one. **Whether it was a jump** is a fact, decided by
`ramp_frames == 0` on the position update in the bitstream. **Whether it is worth marking** is a
perceptual judgement: the two ends must be at least **0.30** apart, in a room whose coordinates run
−1 to 1. Without that second one, a stream that sends a small instant correction on every update
would turn the whole trail into a chain of hollow marks, which is worse than the problem.

Trails clear in two places: when the playback key changes (a seek, a new source), and when a slot
**changes element or reference frame** — the history belongs to an object, not to a slot number.

The scene answers where a sounding object is. How much it is sounding is what the switches below
decide.

## The listener's view

Click **POV** in the toolbar and the camera flies into the listener's head, to look out from where they are.
Any other view flies back out, with the projection and zoom as you left them.

![The listener's view during the demo's keyboard passage: the sounding notes stand ahead in order of pitch, the LFE cabinet is below them, and the plan is at the bottom right.](../../assets/manual/listener-view.png)

**With the camera aligned to your head, you see each object where you hear it.** What sounds on the left is on the left of the picture, and what sounds
high up is high up: the ordinary box draws heights at half their size, but in here objects stand at the
directions the renderer really uses. [The room view](#the-room-view) places them where they sound to begin
with. Inside it all six surfaces are there, with the lyrics and the cover on the front wall straight ahead.

**Drag to adjust the view.** The adjustment stays when you let go. Double-click an empty part of the scene
or click **POV** again to reset the camera.

- **PoseBridge, OSC, AirPods or Automatic with tracking active.** The view follows you as you turn, look down
  or tilt your head. Dragging adjusts the camera's yaw and pitch. The next head movement starts from that
  angle, while the sound keeps following the sensor. Reset the camera to align it with your head without
  changing the sound. Holding and resuming with `H` preserves the offset. Press `R` or **Recenter** to set the
  sensor's forward direction and clear the offset. Leaving POV or changing sources also clears the offset.
- **Manual, fixed or Automatic without tracking.** When the player controls your orientation, dragging selects
  Manual and turns the view and sound together. Both stay where you release them and reset together.
- **System spatial audio or preview only.** Dragging moves just the camera. Reset it to face forward.

**Smoother head turns.** When tracking updates arrive less often than the screen refreshes, the player
spreads each turn over several frames. At 20 updates per second this adds about 25 ms of visual delay
during a steady turn. Audio and mouse movement bypass this step.

**Look down to see yourself.** Your body, arms and legs wear the [skin](#listener-skins) you chose. When you sit,
you can see the chair too. Your body stays hidden when you look straight ahead and fades in between 10° and 25°
down. When it enters the picture depends on your posture, field of view and aspect ratio. In a 16:9 picture at
the default field of view, look straight forward and down about 60° to see your feet at the bottom of the frame
when standing. When seated, your knees come into view sooner.
Your body always faces forward, so turning your head and looking down reveals your shoulder. Between 100° and
120° of turn, your body fades out to reveal objects behind you. Your head, the headrest and the chair back stay hidden.

Scroll to widen or narrow the view. There is no panning in here, and the projection switch and **Sit down**
have nothing to do. An object close to your head fades, so that one cube cannot fill the picture, and trails
are drawn finer.

The **plan** at the bottom right shows your surroundings from above. The black square is you, the wedge is what the
picture covers, orange objects are in the picture, and grey ones are beside you, behind you, or above or below it.
The bottom left gives the direction and the field of view: `az` is positive to the left and `el` upwards, as for an
object's azimuth and elevation. With the system set to reduce motion, the view changes at once instead of flying.

## Visual settings

**Settings → Visual & Stage → Stage projection** shares the perspective and orthographic options with the stage toolbar. Switching retains the current view direction.

Element labels, dynamic footprints and trails, and silent-object fading start on. Level nameplates and
the meter bank start off. Each switch is independent, and the player remembers your choices across restarts.

### Element labels (IDs)

Channel-based audio shows the source channel name on all six cube faces, for example `L`, `Rs` or `Ltf`. LFE cabinets also carry their source channel names. Dynamic objects show their scene numbers, counted from 1. Longer channel names wrap. Exported videos use the same labels.

Labels follow the cube through occlusion and fading. Scene-relative objects use black lettering and head-locked objects use white. Hiding level nameplates leaves these labels in place.

### Object loudness (LVL)

**Dynamic footprints and trails (LVL)** shows a gain ring and a measured core on the floor. Each
trail dot scales with its recorded level. Turn this off to see a solid gain mark and trail dots
whose size is independent of level.

**Level nameplates** shows numeric readings above objects and LFE cabinets. Leave it off to keep
the view clear while the footprints respond to the music. On upgrade, the previous **Object loudness
(LVL)** setting carries over to dynamic footprints and trails. Nameplates start off. The export
window keeps its own settings.

![The object footprint's two readings: a hairline ring at the gain the metadata asks for and a filled core at the level actually measured, with three cases — sounding, gained but empty, and silent.](../../assets/readme/object-footprint.svg)

- **The hairline ring is gain** — the value the metadata *asks* for.
- **The filled core is level** — the value the object actually *delivers*.
- Both use a consistent level range and decibel-based geometry. The core can never
  exceed the ring, and **the gap between them is the whole reading**.

**A wide ring around a small core** is an object that was positioned and gained but has almost no
signal in it. That is exactly the fault gain alone can never show: the gain is full, the picture
looks right, and there is no sound.

**The meter bank's unit button controls every readout.** dBFS selects the fast 30 ms meter;
LUFS-M selects the full 400 ms momentary reading. Object and **LFE channel 0** nameplates, meter
rows, footprint cores and trail levels all follow that selection. The scene keeps the selected unit
when the bank is hidden.

Nameplates keep a fixed width with separate sign and digit cells. A silent reading dims before it
fades; each measurement window retains its own silence timer. Trails retain both historical levels,
so changing units still shows what was measured at each breadcrumb.

All channels use the same K-weighting before rendering, including metadata gain and excluding
master volume. These are individual channel diagnostics, not a programme loudness sum. The LFE nameplate is anchored above its fixed front-wall cabinet.

### Fading persistently silent objects

Silent-object fading works independently of dynamic footprints and level nameplates. The player
keeps detecting silence even with both displays off.

![Three stages of a persistently silent object: sounding, then the readout turns to minus infinity and the plate dims, then after about two seconds the cube fades to a ghost while the gain ring stays on the floor.](../../assets/readme/silent-objects.svg)

The silence timer runs while the post-gain sample peak in the selected meter window is zero. The graphical scale ends at −60 dB. Quieter signals still show a numeric level. After about two seconds of silence an object fades out of the scene: its nameplate goes from that
dim to nothing, and its cube recedes to a ghost. **Its gain ring stays on the floor.**

That is deliberate, and it is the most important thing about this switch: **"full gain, empty track"
is itself persistently silent**. Hiding the ring along with everything else would hide the fault at
exactly the moment it became most visible. Sound returning restores everything at once.

A grey **Silent** count above the scene says how many objects have faded out. Switching fading off
keeps every object on screen and hides that count, leaving a silent plate resting at its dim. **The
silence clock keeps running while the switch is off**, so turning it back on finds each object where
it is rather than restarting its hold.

### The meter bank

**Meter bank (side panel)** opens a strip to the right of the 3D view with one row per object.
You can read levels there even with nameplates hidden.

Channel audio uses source names such as **L**, **Rs** and **Ltf**. The bottom two rows are reserved for LFE, with “—” for an absent channel. APAC 22.2 labels them **LFE2** and **LFE3**. Dynamic objects keep their numbers. An unnamed LFE appears as **0**, or **L1** and **L2** for two inputs. While the stage shows a room's virtual speakers, each row is a speaker. Each row shows level, metadata gain, peak hold and clipping.
It follows the selected unit just like every other row. All bars and readout columns stay aligned,
and LFE does not consume any of the 22 object slots.

![One meter bank row's four marks: the bar is the measured level, a tick is the gain the metadata asked for on the same scale, a line is the peak marker, and a red segment at full scale means a sample clipped.](../../assets/readme/meter-row.svg)

Each row has four marks. Hover over the **Meter bank** heading to see the legend.

- **The bar** — the measured level, filling from the left.
- **The tick** — the gain the metadata asked for, on **the same scale**.
- **The line** — the peak marker, which holds for about 1.6 seconds and then slides.
- **The red segment at full scale** — a sample clipped.

A bar far short of the tick is the footprint's "positioned, gained, and nothing in the track" case
again, read exactly here rather than by eye.

**The header offers both units side by side, with the current one pressed:**

- **`dBFS`** — fast levels for every channel: a 30 ms window with meter ballistics.
- **`LUFS-M`** — K-weighted momentary channel loudness over the full 400 ms window,
  **without meter ballistics**.

Switching changes **what the bar and the number both measure**, rather than relabelling one value.

Clipping is the one reading that is not weighted at all, because a converter does not clip according
to a model of hearing.

The bank and the scene are **not smaller copies of each other**: the bank answers which objects are
sounding and by how much, the scene answers where they are. Both share one decibel scale and one
criterion for silence.

In shorter windows, scroll vertically through the rows; the bank header and the transport stay in
place.

### Listener skins

**Settings → Visual & Stage → Listener Avatar** sets the figure used in the scene and head orientation previews. It is also what you see
of yourself when you look down in [the listener's view](#the-listeners-view).

Use **Import PNG…** to import a standard 64×64 Minecraft skin. Transparent arm margins identify
Steve (4 px arms) or Alex (3 px arms) automatically. Use **Body model** to override the detection for
images whose editor filled those margins.

Skins include separate left and right limbs, transparent clothing layers and the existing head pose.
Legacy 64×32 Steve skins work too. Imports are copied to `skins/` in the data directory, so moving or
deleting the original is safe. The list, the selected skin and the body override all survive
restarts. Choose **Default figure** to restore the original listener. **Remove** removes the selected import and its managed copy.

### The room view

When the [Room binaural renderer](playback.en.md#room-binaural) is selected, **Settings → Visual & Stage → Draw the modelled room** shows the listening room to scale.

- **Walls fade as the camera turns.** Each wall and its panels fade out over the last 15° before
  the view turns edge-on. Turning back brings them into view gradually. The ceiling, floor fill
  and embedded display follow their surfaces. Room edges and the floor ruler stay visible.
- **The treatment reads the absorption and nothing else.** Walls carry vertical panels at a 0.6 m
  pitch, each as wide as the surface's mean absorption times the pitch, so the reference room (0.94)
  is almost fully covered; the ceiling carries square tiles; the floor's tone deepens with its
  absorption. No doors, windows, diffusers or bass traps, because the model has none.
- **The floor is a metric ruler** counted from the listener: 0.5 m squares, a heavier line every
  metre, and two axes through the listener.
- **The dashed box is the Scene's unit cube** — the ordinary view's whole box — centred on the
  ears and sized by the scene unit; whatever part of it leaves the reachable room is drawn red. With
  an Automatic scene unit the cube is exactly the reachable room.
- **The listener sits**, in Minecraft's sitting pose, with the head's centre on the listening
  position, at real size (about 1.6 m tall on a 0.3 m seat in the reference room), on a low-backed
  chair. The chair is not in the room model and has no effect on the sound. Skins work as usual.
- **Objects are drawn where they actually sound.** Mapped to metres by the scene unit (each
  direction to its own wall when it is Automatic), a source beyond a wall is pulled back inside
  along its own direction, and the scene draws it there; its nameplate, drop
  line, footprint and trail follow. The place the content asked for is not drawn. A head-locked source
  keeps its distance from the listener when the head turns.
- **With virtual speakers** the room shows the speakers unless **Stage shows** is set to **Objects** (see [Room binaural](playback.en.md#room-binaural)).
  Head-locked objects then stay put when the head turns, because they play from the speakers.
- With automatic mapping, a calibrated room shows fixed APAC speakers at the positions used by the
  renderer. The room view omits LFE cabinets and nameplates, including the two independently
  rendered subwoofers in a calibrated 22.2 room.

**The two views switch over about 1.6 seconds**, whenever the room renderer is chosen or left or
this switch is turned, so you can follow which object went where:

1. The box shrinks or grows onto what it is in the room (the dashed unit cube), the floor moves to
   the room's, the listener takes their real size, every object travels from its place in the box to
   where it sounds in the room, and the LFE cabinet shrinks away;
2. the walls, their treatment and the edges rise from the floor while the metric ruler fades in, and
   the box hands over to the dashed cube;
3. the chair grows under the listener;
4. the listener sits, with their ears coming to rest on the listening position.

Leaving the room plays the same switch backwards, and changing your mind halfway turns it round from
where it is. Choosing another room package is a cut, not a switch, and a player that starts in the
room opens there.

With the switch off, the panner's box is drawn even while the room renderer plays.
