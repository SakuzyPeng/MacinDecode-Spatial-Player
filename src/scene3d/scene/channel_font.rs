//! Letter strokes for channel names. Coordinates use the same cell as the seven-segment digits.
use super::DIGIT_SEGMENTS;

#[derive(Clone, Copy)]
enum Segment {
    A,
    B,
    C,
    D,
    E,
    F,
    G1,
    G2,
    H,
    J,
    K,
    L,
    M,
    N,
    A1,
    A2,
    D1,
    D2,
}

impl Segment {
    const fn points(self) -> [[f32; 2]; 2] {
        match self {
            Self::A => DIGIT_SEGMENTS[0],
            Self::B => DIGIT_SEGMENTS[2],
            Self::C => DIGIT_SEGMENTS[5],
            Self::D => DIGIT_SEGMENTS[6],
            Self::E => DIGIT_SEGMENTS[4],
            Self::F => DIGIT_SEGMENTS[1],
            Self::G1 => [[-0.27, 0.0], [-0.07, 0.0]],
            Self::G2 => [[0.07, 0.0], [0.27, 0.0]],
            Self::H => [[-0.28, 0.40], [-0.07105, 0.1015]],
            Self::J => [[0.0, 0.42], [0.0, 0.07]],
            Self::K => [[0.28, 0.40], [0.07105, 0.1015]],
            Self::L => [[-0.28, -0.40], [-0.07105, -0.1015]],
            Self::M => [[0.0, -0.07], [0.0, -0.42]],
            Self::N => [[0.28, -0.40], [0.07105, -0.1015]],
            Self::A1 => [[-0.27, 0.50], [-0.07, 0.50]],
            Self::A2 => [[0.07, 0.50], [0.27, 0.50]],
            Self::D1 => [[-0.27, -0.50], [-0.07, -0.50]],
            Self::D2 => [[0.07, -0.50], [0.27, -0.50]],
        }
    }
}

pub(super) fn strokes(letter: u8) -> impl Iterator<Item = [[f32; 2]; 2]> {
    use Segment::{A, A1, A2, B, C, D, D1, D2, E, F, G1, G2, H, J, K, L, M, N};
    // Lowercase uses the split top and bottom rails. Narrow suffixes such as
    // s and f use just one half, as in the channel font prototype.
    let segments: &[Segment] = match letter {
        b'A' => &[A, B, C, E, F, G1, G2],
        b'B' => &[A, B, C, D, G2, J, M],
        b'C' => &[A, D, E, F],
        b'D' => &[A, B, C, D, J, M],
        b'E' => &[A, D, E, F, G1],
        b'F' => &[A, E, F, G1],
        b'G' => &[A, C, D, E, F, G2],
        b'H' => &[B, C, E, F, G1, G2],
        b'I' => &[A, D, J, M],
        b'J' => &[B, C, D, E],
        b'K' | b'k' => &[E, F, G1, K, N],
        b'L' => &[D, E, F],
        b'M' => &[B, C, E, F, H, K],
        b'N' => &[B, C, E, F, H, N],
        b'O' => &[A, B, C, D, E, F],
        b'P' => &[A, B, E, F, G1, G2],
        b'Q' => &[A, B, C, D, E, F, N],
        b'R' => &[A, B, E, F, G1, G2, N],
        b'S' => &[A, F, G1, G2, C, D],
        b'T' => &[A, J, M],
        b'U' => &[B, C, D, E, F],
        b'V' | b'v' => &[E, F, K, L],
        b'W' => &[B, C, E, F, L, N],
        b'X' | b'x' => &[H, K, L, N],
        b'Y' | b'y' => &[H, K, M],
        b'Z' => &[A, D, K, L],
        b'a' => &[A1, A2, B, C, E, F, G1, G2],
        b'b' => &[F, E, G1, G2, C, D1, D2],
        b'c' => &[G1, E, D1],
        b'd' => &[B, C, D1, D2, E, G1, G2],
        b'e' => &[A1, A2, D1, D2, E, F, G1],
        b'f' => &[A2, J, M, G1, G2],
        b'g' => &[A1, A2, C, D1, D2, E, F, G2],
        b'h' => &[F, E, G1, G2, C],
        b'i' => &[A1, A2, D1, D2, J, M],
        b'j' => &[B, C, D1, D2, E],
        b'l' => &[F, E],
        b'm' => &[E, G1, G2, M, C],
        b'n' => &[E, G1, G2, C],
        b'o' => &[G1, G2, C, D1, D2, E],
        b'p' => &[A1, A2, B, E, F, G1, G2],
        b'q' => &[A1, A2, B, C, D1, D2, E, F, N],
        b'r' => &[E, G1],
        b's' => &[G2, C, D2],
        b't' => &[F, E, G1, D1],
        b'u' => &[B, C, D1, D2, E, F],
        b'w' => &[E, D1, M, D2, C],
        b'z' => &[A1, A2, D1, D2, K, L],
        b'-' => &[G1, G2],
        _ => &[],
    };
    segments.iter().map(|s| s.points())
}
