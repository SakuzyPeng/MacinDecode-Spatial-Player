The four ordinary E-AC-3 controls contain locally generated 0.256 s sine waves at 0.05 amplitude.
In FFmpeg/WAVE order the stereo frequencies are 311 and 719 Hz. The 5.1(side) frequencies
are 311, 467, 719, 59, 997 and 1297 Hz. They were encoded with FFmpeg 8.0.1 at
192 kb/s (stereo) or 448 kb/s (5.1) and dialnorm -31, except for the 44.1 kHz control at -25 to check the 6 dB calibration.

The synthetic idx2.ec3 fixture comes from
[OpenJOC's admission tests](https://github.com/chyinan/OpenJOC/tree/b586b25f21cc0d84306e8c01bf8e270da88dfc64/crates/openjoc-api/tests/fixtures/admission).
It is distributed under the accompanying Apache-2.0 license.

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
