This crate contains the reconstruction sources, tests and Apache-2.0 license from
[OpenJOC at 9b4ec62](https://github.com/SakuzyPeng/OpenJOC/tree/9b4ec626256e2f797bb4f167c2157e1b5b27c34f/crates/openjoc-joc).
Cargo applies this copy to the player and to the upstream scene decoder.

The player enables `object-pcm` to retain the full floating-point range of
Flat7 object samples through QMF alignment and tail flushing. The player
preserves the reconstructed level and applies the authored OAMD object gains.

With the same feature, phase-signaled frames synthesize only the in-phase
object rows consumed by the player. The default build retains upstream
quadrature synthesis and Flat7 clipping for speaker presentation.
