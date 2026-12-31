This crate contains the reconstruction sources, tests and Apache-2.0 license from
[OpenJOC 0.23.0 at 7354e9c](https://github.com/SakuzyPeng/OpenJOC/tree/7354e9c354b3032c59bb9d45c79bc035f19d639b/crates/openjoc-joc).
Cargo applies this copy to the player and to the upstream scene decoder.

The player enables `object-pcm` to retain the full floating-point range of
Flat7 object samples through QMF alignment and tail flushing. The player
preserves the reconstructed level and applies the authored OAMD object gains.

With the same feature, phase-signaled frames synthesize only the in-phase
object rows consumed by the player. The default build retains upstream
quadrature synthesis and Flat7 clipping for speaker presentation.
