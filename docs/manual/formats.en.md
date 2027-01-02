# Files and formats

[简体中文](formats.md) · **English** · [all of the manual](../MANUAL.en.md)

## APAC multichannel playback

Add or drop an APAC CAF, M4A or MP4 file. The player identifies the codec from the file's contents and decodes it with
[MacinDecode-APAC-Core](https://github.com/SakuzyPeng/MacinDecode-APAC-Core).

- **Layouts**: mono, stereo, 5.1, 7.1, 7.1.4, 9.1.6 and 22.2. HOA can be inspected but does not play yet. An
  unrecognized layout reports an error.
- **Files**: CAF, and nonfragmented MP4/M4A with a single audio track.
- **BWE2 is not decoded yet**: the decoder's default build leaves out BWE2 numerical restoration, whose tables are not
  distributed with the source. A file with active BWE2 frames fails to decode with `bwe2-unavailable`.
- **Metadata that is not applied**: DRC, loudness, scene and renderer metadata.

**LFE in 22.2**: system spatial audio outputs all 22 main channels and both LFE channels, whatever the speaker layout,
Triple Balance or LFE routing settings say. Windows folds the two LFE channels into one at the very end. Windows object
passthrough has a single LFE slot: a lone audible input passes at its original level, and two audible inputs are
combined as `(LFE1 + LFE2) / √2`. Software binaural renders for headphones as usual.

**Slots in Windows object passthrough**: the player first tries one dynamic object for each main channel. When the
device has too few, it sends some channels to matching static speakers and keeps the others as dynamic objects at
their own directions. On a device with a 7.1.4 static bed, APAC 7.1.4, 9.1.6 and 22.2 need only 0, 4 and 11 dynamic
objects. The output dropdown shows the split. Static positions cannot rotate with the listener, so the whole layout
stays fixed until every channel can be dynamic again. Your head tracking settings are kept for then.

**Seeking**: you can drag the timeline as soon as the duration appears. Checkpoints are built in the background. On a
first jump beyond them the player reads forward to the target, which may take a moment.

## E-AC-3 playback (experimental, third-party)

Add or drop an MP4/M4A with E-AC-3, or a raw `.ec3` or `.eac3` file. E-AC-3 is decoded by a third-party
decoder, [a fork of OpenJOC](https://github.com/SakuzyPeng/OpenJOC), not by this project's own Core, so the whole path is marked
**experimental**: wherever the decoder is named it reads `OpenJOC · Experimental third-party`. When an MP4
also carries AC-4, the AC-4 track plays; an APAC track keeps the APAC route. Encrypted tracks are not supported.

The **playback mode** is decided from the first access unit when the file opens and holds for the whole
track. The playback status and the **Playback** row in **Bitstream details** show it:

| Shown as | Meaning |
|---|---|
| `JOC objects · N objects + LFE` | A 48 kHz JOC programme. Reconstructed objects are bound one-to-one to OAMD dynamic objects and play as objects, plus a separate LFE. The scene shows moving objects |
| `E-AC-3 channels · layout` | Plain E-AC-3 without JOC, played as channels; each channel is a fixed cube in the scene |
| `JOC compatibility layout` | JOC is present, but the first access unit's objects could not be bound, so the whole track plays the independent substream I0 (usually 5.1). **I0 compatibility playback** in Bitstream details gives the reason |

All three modes **ignore bitstream dialogue normalization (`dialnorm`) and dynamic range control (DRC)**.
JOC object playback preserves the object gains in the mix.

**Seeking**: an MP4 can be dragged as soon as it opens, a raw stream once its duration appears. Channels and the
compatibility mode land almost at once. JOC object mode sometimes resumes from checkpoints built in the background, so a
first jump past them can take longer. A decode failure mid-track reports the access unit and time.

### Object binding diagnostics

These rows appear in **Bitstream details** for unusual streams only. You do not need them for playback, but they help in a
problem report.

An **Object binding** row appears only for two known kinds of stream: OAMD carrying an opaque `warp=3` trim
element whose carrier deviations are a strict subset of OpenJOC's compatibility profile, and legacy Flat 7.1
with a 1,312-sample OAMD offset. For these the player relaxes the object binding check, and the
correspondence between reconstructed PCM rows and OAMD dynamic objects is not yet validated by OpenJOC. If
object positions and sound disagree, check this row first.

When **I0 compatibility playback** reads `OpenJOC does not admit object binding for this carrier profile`,
the binding classifier rejected the first access unit's carrier profile. Only this fallback adds six diagnostic
rows. If the carrier passes that check but the reconstructed PCM rows cannot be bound to OAMD objects,
**I0 compatibility playback** gives the reason on its own.

**Binding refused because** names the rule that failed. **OAMD elements** lists the elements and any
`alternate_data_id` they carry. An opaque `warp=3` trim element must omit that field. Even an explicit zero
fails the check. **OAMD objects** gives the bed or ISF and dynamic object counts. **OAMD strict parse** shows
the result under strict ETSI syntax. **OAMD sample offset** gives the offset in samples and **JOC carrier
deviations** lists the carrier fields that differ from ETSI requirements. These six rows describe the metadata
and contain no audio. Copy them into a problem report. The file itself is usually unnecessary.

## Looking inside a file

**No playback required.** Two ways in:

- **Bitstream details** opens a window for the selected playlist item, or the **Stream** tab for the current track on the stage. It shows the container, presentation, object
  count, LFE channel, bit rate and more. APAC files show their own metadata — layout, channels,
  sample rate — rather than AC-4's fields. E-AC-3 files show the decoder, container, encoded layout,
  actual playback mode and sample rate, plus **I0 compatibility playback** and **Object binding** when
  they apply (see [E-AC-3](#e-ac-3-playback-experimental-third-party)).
- The stage's **Status** tab shows buffering, decode and output state, which tells a file problem from a device problem.
  The **`...`** menu at the right end of the scene toolbar opens it too. The menu button changes colour when some objects cannot
  follow your head on this output, or can only be treated as fixed in the scene. The menu explains it, and in the first case
  offers **Use software binaural**.

The order to check things in when there is no sound is in the README's [FAQ](../../README.en.md#faq).

### File limits

Ordinary files stay well within these limits. Past one of them, the player reports an error that says which.

- **Size of an MP4/M4A**: at most 64 MiB of metadata (`moov`) and about 16 MiB for a single packet.
- **Sample rate of a raw `.ac4`**: playback stops with an error if the rate changes partway. The player does not guess
  a timeline across two rates.
- **Seek points in AC-4**: an MP4/M4A needs a container sync sample and a raw `.ac4` a sync-frame range. Both also need
  the decoder to confirm that it can start decoding there in full (Full random access). Without a single such point
  the timeline stays greyed out and the file still plays from the beginning.
