The four ordinary E-AC-3 controls contain locally generated 0.256 s sine waves at 0.05 amplitude.
In FFmpeg/WAVE order the stereo frequencies are 311 and 719 Hz. The 5.1(side) frequencies
are 311, 467, 719, 59, 997 and 1297 Hz. They were encoded with FFmpeg 8.0.1 at
192 kb/s (stereo) or 448 kb/s (5.1) and dialnorm −31, except for the 44.1 kHz
control at −25. All four should retain the same amplitude. The channel and I0
test also compares the first 5.1 frame against a copy with dialnorm −14 and
a half-gain Line DRC word, including the LFE samples.

The synthetic idx2.ec3 fixture comes from
[OpenJOC's admission tests](https://github.com/chyinan/OpenJOC/tree/b586b25f21cc0d84306e8c01bf8e270da88dfc64/crates/openjoc-api/tests/fixtures/admission).
It is distributed under the accompanying Apache-2.0 license.

`flat7-headroom.ec3` contains two 48 kHz Flat7 access units. The I0
is a 5.1 E-AC-3 stream encoded with FFmpeg at 640 kb/s and dialnorm −19.
Its left channel carries a 1 kHz sine at 0.9 amplitude. The D0 uses the
same upstream admission suite’s `legacy-flat7x.ec3` frame with consecutive
JOC sequence counts and updated CRCs. The player should preserve the
reconstructed peak of about 3.17 across both access units.

The edited-joc.m4a control wraps the same idx2 bitstream without re-encoding.
Its 48 kHz movie timeline begins with 96 empty samples, then presents media
samples 200 through 1199. This exercises independent edit-list and QMF alignment.

`non-joc-addbsi.ec3` is the first frame of the 48 kHz stereo control with one
zero additional BSI byte, two stuffing bits, an updated frame size and CRC.
Its decoded PCM is identical to the original first frame.

`screen-transition.ec3` derives from the Apache-2.0 idx2 control. Its two
consecutive AUs place the same active dynamic object at the same coded
coordinates, first room-anchored and then screen-anchored. The JOC sequence
counts are 1 and 2. The source audio and object population are identical.

`edited-screen-joc.m4a` uses the same edit as `edited-joc.m4a` over three
1536-sample packets (the screen transition followed by a copy of the last
packet). The second packet supplies real QMF lookahead for the clip. The
third is outside its decoding window.

`seek-history.ec3` derives from the Apache-2.0 idx2 control. It carries 96
consecutive sequence counts and variable-size I0+D0 access units with reduced
stuffing and updated CRCs. Object 1 moves left and right on alternating AUs.
AUs 5–74 inherit all 15 JOC matrices. AUs 75–89 transmit full matrices and
2048-sample OAMD ramps that overlap the following update. Other AUs carry
full matrices and 1536-sample ramps. This exercises both checkpoint restore
and independently warmed seeks against a continuous decode of the same PCM.

`seek-binding-change.ec3` uses the last six access units of `seek-history.ec3`
twice, keeping the PCM, object matrices and object metadata updates. Both
halves add an opaque OAMD trim element with `warp=3`. The opening half has
OpenJOC's full set of compatibility deviations. In the second half both
payloads are frame-aligned and omit codec data, leaving just the two codec-data
deviations. The dependent frame sizes and CRCs reflect the new metadata.

`warp3-alternate-id.ec3` and `warp3-no-oamd-lfe.ec3` each use the first
I0+D0 pair of `seek-binding-change.ec3` with the D0 CRC updated. The first
sets the alternate object data flag and inserts a four-bit zero ID at the
start of each element, dropping four trailing zero bits from each. The carrier
classifier requires the opaque trim's ID to be absent. The second keeps
the original trim and sets the complexity index to 15 for 15 inactive
dynamic objects. The carrier passes classification, then row binding
fails because OAMD has no leading LFE.

`split-skip-joc.ec3` starts with the upstream synthetic `legacy-flat7x.ec3`
access unit. It repeats the same audio with JOC sequence count 2 and adds an
unrelated 438-byte payload to the EMDF container. The second dependent frame
carries the resulting 516-byte container in two adjacent audio-block skip
fields of 511 and 5 bytes, with the frame-end auxiliary data cleared and the
CRC updated.

`offset-flat7.ec3` uses the first synthetic I0+D0 pair of `split-skip-joc.ec3`
with JOC sequence counts 1–3 and updated D0 CRCs. Its frame-end EMDF uses
the [fork's observed offset pair](https://github.com/SakuzyPeng/OpenJOC/blob/0b94c5e5e9e053edc4097e75f0deb4861bdae36d/crates/openjoc-emdf/tests/emdf.rs#L604).
The first OAMD element follows the [synthetic repeated-screen fixture](https://github.com/SakuzyPeng/OpenJOC/blob/0b94c5e5e9e053edc4097e75f0deb4861bdae36d/crates/openjoc-oamd/tests/payload.rs#L522).
Its two updates at 0 and 512 and subsequent single updates at 523 use a
1,312-sample outer offset. The three output AUs should receive updates at
local samples 1,312, 288 and 299.
