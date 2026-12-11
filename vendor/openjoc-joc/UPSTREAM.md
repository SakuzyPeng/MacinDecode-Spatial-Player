This crate contains the reconstruction sources, tests and Apache-2.0 license from
[OpenJOC at cf08975](https://github.com/chyinan/OpenJOC/tree/cf08975c117ed67802b150865660d3fd852bdce7/crates/openjoc-joc).
Cargo applies this copy to the player and to the upstream scene decoder.

The player enables `object-pcm` to retain the full floating-point range of
Flat7 object samples through QMF alignment and tail flushing. The aligned
access unit supplies the dialnorm applied to those samples.

With the same feature, phase-signaled frames synthesize only the in-phase
object rows consumed by the player. The default build retains upstream
quadrature synthesis and Flat7 clipping for speaker presentation.
