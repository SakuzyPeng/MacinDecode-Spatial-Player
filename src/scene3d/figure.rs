//! The listener: a Minecraft player model in voxels.
//!
//! Proportions are the canonical ones in model units — head 8³, torso 8x12x4,
//! arms and legs 4x12x4, 32 units from sole to crown. The outer 16-unit shoulder
//! span is the scale anchor, so including the standing lower body cannot make
//! the listener's head and shoulders smaller.
//!
//! **Limbs sit on the X axis.** The torso is 8 wide by 4 deep, so the shoulder
//! line runs along X and the body faces `-Z`. Arms belong at `x = ±6u` (torso
//! half-width 4 plus arm half-width 2) and legs at `x = ±2u`, both at `z = 0`.
//! Putting them on Z instead turns the figure ninety degrees against its own
//! torso and head: from the `BACK` preset one arm then floats in the middle of
//! the silhouette, and the whole figure reads side-on.
//!
//! The head is a separate box on a neck pivot. That is the entire reason for
//! choosing this model — head tracking becomes two floats, and the body does not
//! move.
//!
//! The listener starts standing in the ordinary scene. Its posture button and
//! the room view both use Minecraft's riding pose, which rotates each limb at
//! its joint. The plain figure and [`super::skin`] share those rotations
//! through [`Pose`].

use super::params;

/// Boxes produced per figure: 9 model parts (with split thighs and shins)
/// plus 2 eye insets and the facing wedge. Fixed so the caller never allocates.
pub const PART_COUNT: usize = 12;
/// How many of them are below the neck. They come first.
pub const BODY_PART_COUNT: usize = 7;

/// Which palette entry a part takes. The mapping lives in `scene.rs`, which owns
/// the theme; this module stays pure geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartTone {
    Skin,
    Cloth,
    /// Soft upholstered sofa cushions and headrest pad.
    Seat,
    /// Secondary upholstery: sofa shell, armrests, and neck bolster.
    SeatFrame,
    /// Walnut wood plinth, legs, and Eames-style headrest brackets/shell.
    SeatWood,
    Hat,
    Eye,
    Facing,
}

/// One box in world space. `axes` are its local X/Y/Z unit vectors; body parts
/// use the identity basis, while the complete head assembly shares one rigid
/// rotation about the neck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    pub centre: [f32; 3],
    pub size: [f32; 3],
    pub axes: [[f32; 3]; 3],
    pub tone: PartTone,
}

const IDENTITY_AXES: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

impl Part {
    const fn axis_aligned(centre: [f32; 3], size: [f32; 3], tone: PartTone) -> Self {
        Self {
            centre,
            size,
            axes: IDENTITY_AXES,
            tone,
        }
    }

    const fn oriented(
        centre: [f32; 3],
        size: [f32; 3],
        axes: [[f32; 3]; 3],
        tone: PartTone,
    ) -> Self {
        Self {
            centre,
            size,
            axes,
            tone,
        }
    }

    /// How far the box reaches above and below its centre.
    fn half_height(&self) -> f32 {
        (0..3)
            .map(|axis| self.axes[axis][1].abs() * self.size[axis] / 2.0)
            .sum()
    }
}

/// How the body is held. The head assembly turns about the neck the same way in
/// both; the pose only decides where the limbs point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Pose {
    #[default]
    Standing,
    /// Minecraft's riding pose, from `HumanoidModel`: legs pitched forward by
    /// 1.4137 rad and splayed outward by π/10, arms pitched forward by π/5.
    /// Minecraft also rolls each leg by 0.0785 rad; on a leg that already
    /// points forward that turns it about its own length, by 4.5°, and is left
    /// out.
    Seated,
    /// Part of the way from standing to seated, with every joint turned by
    /// that share of its angle.
    Sitting(f32),
}

/// The parts a pose can turn. The skin atlas's parts map onto the same ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Limb {
    Head,
    Body,
    RightArm,
    LeftArm,
    RightThigh,
    LeftThigh,
    RightShin,
    LeftShin,
}

/// Slight backward torso recline against the lounge sofa backrest while
/// keeping the neck pivot — and thus the ears — locked on the origin.
const SEATED_TORSO_RECLINE_DEGREES: f32 = 9.5;
/// Thigh pitch when seated on the lounge armchair.
const SEATED_THIGH_PITCH_DEGREES: f32 = 88.0;
/// Gentle natural outward leg splay.
const SEATED_LEG_SPLAY_DEGREES: f32 = 6.0;
/// Relaxed forward shin angle dropping from the knee onto the ottoman.
const SEATED_SHIN_PITCH_DEGREES: f32 = 6.0;
/// Forward arm pitch resting toward the armrests.
const SEATED_ARM_PITCH_DEGREES: f32 = 34.0;
/// Outward arm angle so forearms rest cleanly atop the sofa armrests.
const SEATED_ARM_OUTWARD_DEGREES: f32 = 14.0;

impl Pose {
    fn amount(self) -> f32 {
        match self {
            Self::Standing => 0.0,
            Self::Seated => 1.0,
            Self::Sitting(amount) => amount,
        }
    }

    /// Rigid transform `(from_pivot, to_pivot, axes)` for `limb` in model units
    /// relative to the neck. `from_pivot` is the joint point in the standing
    /// figure and `to_pivot` is where that joint lands in `self`.
    fn transform(self, limb: Limb) -> ([f32; 3], [f32; 3], [[f32; 3]; 3]) {
        let t = self.amount();
        if t <= 0.0 {
            return ([0.0; 3], [0.0; 3], IDENTITY_AXES);
        }
        let torso_axes = limb_axes(SEATED_TORSO_RECLINE_DEGREES * t, 0.0);
        let on_torso = |p: [f32; 3]| orient(p, torso_axes);
        match limb {
            Limb::Head => ([0.0; 3], [0.0; 3], IDENTITY_AXES),
            Limb::Body => ([0.0; 3], [0.0; 3], torso_axes),
            Limb::RightArm => {
                let from = [5.0, -2.0, 0.0];
                (
                    from,
                    on_torso(from),
                    arm_axes(SEATED_ARM_PITCH_DEGREES * t, SEATED_ARM_OUTWARD_DEGREES * t),
                )
            }
            Limb::LeftArm => {
                let from = [-5.0, -2.0, 0.0];
                (
                    from,
                    on_torso(from),
                    arm_axes(
                        SEATED_ARM_PITCH_DEGREES * t,
                        -SEATED_ARM_OUTWARD_DEGREES * t,
                    ),
                )
            }
            Limb::RightThigh | Limb::LeftThigh => {
                let side = if limb == Limb::RightThigh { 1.0 } else { -1.0 };
                let from = [side * 2.0, -12.0, 0.0];
                let axes = limb_axes(
                    SEATED_THIGH_PITCH_DEGREES * t,
                    -side * SEATED_LEG_SPLAY_DEGREES * t,
                );
                (from, on_torso(from), axes)
            }
            Limb::RightShin | Limb::LeftShin => {
                let side = if limb == Limb::RightShin { 1.0 } else { -1.0 };
                let hip = on_torso([side * 2.0, -12.0, 0.0]);
                let thigh_axes = limb_axes(
                    SEATED_THIGH_PITCH_DEGREES * t,
                    -side * SEATED_LEG_SPLAY_DEGREES * t,
                );
                // Weld the knee along the outer-front edge (`[0, -6, -2]` from
                // the hip) so thigh and shin form a seamless L-bend at every angle.
                let knee_offset = orient([0.0, -6.0, -2.0], thigh_axes);
                let to = std::array::from_fn(|axis| hip[axis] + knee_offset[axis]);
                let from = [side * 2.0, -18.0, -2.0];
                let axes = limb_axes(
                    SEATED_SHIN_PITCH_DEGREES * t,
                    -side * SEATED_LEG_SPLAY_DEGREES * t,
                );
                (from, to, axes)
            }
        }
    }

    /// Rotation basis for `limb` in `self`.
    pub(super) fn axes(self, limb: Limb) -> [[f32; 3]; 3] {
        self.transform(limb).2
    }

    /// A point on `limb`, in model units from the neck, where the pose puts it.
    ///
    /// Standing returns the point untouched rather than rotating it by the
    /// identity about its joint: the ordinary scene must not move by a rounding
    /// error because the room view learned to sit.
    pub(super) fn posed(self, limb: Limb, local: [f32; 3]) -> [f32; 3] {
        if self == Self::Standing {
            return local;
        }
        let (from, to, axes) = self.transform(limb);
        let offset: [f32; 3] = std::array::from_fn(|axis| local[axis] - from[axis]);
        let turned = orient(offset, axes);
        std::array::from_fn(|axis| to[axis] + turned[axis])
    }
}

/// A limb's axes after pitching it forward — its hanging end towards `-Z` —
/// and then turning it about the vertical. Positive splay swings the hanging
/// end towards `-X`, the figure's left.
fn limb_axes(pitch_degrees: f32, splay_degrees: f32) -> [[f32; 3]; 3] {
    let (pitch_sin, pitch_cos) = pitch_degrees.to_radians().sin_cos();
    let (splay_sin, splay_cos) = splay_degrees.to_radians().sin_cos();
    [
        [splay_cos, 0.0, -splay_sin],
        [pitch_sin * splay_sin, pitch_cos, pitch_sin * splay_cos],
        [pitch_cos * splay_sin, -pitch_sin, pitch_cos * splay_cos],
    ]
}

/// An arm's axes after pitching forward then rolling outward around Z.
/// Positive `outward_degrees` swings the hanging end towards `+X` (figure's right).
fn arm_axes(pitch_degrees: f32, outward_degrees: f32) -> [[f32; 3]; 3] {
    let pitch = limb_axes(pitch_degrees, 0.0);
    let (roll_sin, roll_cos) = outward_degrees.to_radians().sin_cos();
    let roll = [
        [roll_cos, roll_sin, 0.0],
        [-roll_sin, roll_cos, 0.0],
        [0.0, 0.0, 1.0],
    ];
    [
        orient(pitch[0], roll),
        orient(pitch[1], roll),
        orient(pitch[2], roll),
    ]
}

/// A vector given in a part's local axes, in world axes.
pub(super) fn orient(local: [f32; 3], axes: [[f32; 3]; 3]) -> [f32; 3] {
    std::array::from_fn(|axis| {
        axes[0][axis] * local[0] + axes[1][axis] * local[1] + axes[2][axis] * local[2]
    })
}

/// Where a figure stands or sits, and how large it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stance {
    pub pose: Pose,
    /// One model unit, in world units.
    pub unit: f32,
    /// World height of the neck: the head's pivot, and the origin of every
    /// model-unit coordinate.
    pub neck: f32,
    /// Whether this is the body as its owner sees it, looking out of the head.
    ///
    /// The view has its eye where the ears are, in the middle of the head, so
    /// that a thing is seen where it is heard. A person's own eyes are half a
    /// head further forward. The eye cannot go there without showing everything
    /// else out of place, so the body goes back by as much instead, and the
    /// chair with it: looking down shows a chest and a lap rather than the
    /// stump of a neck. The model has no neck at all, and shoulders right under
    /// its ears would tower beside the eye, so they begin lower.
    pub within: bool,
}

/// How far the body is moved back for its owner, and how much lower its
/// shoulders begin, in model units.
const WITHIN_BACK: f32 = 4.0;
const WITHIN_NECK: f32 = 3.0;

/// Where the armrests' cushions begin and end, in model units from the neck.
const ARMREST: [f32; 2] = [-8.8, -8.4];

/// Boxes in the lounge armchair, split headrest, and matching ottoman.
pub const SEAT_PART_COUNT: usize = 23;

impl Stance {
    /// The ordinary scene's listener, standing on `floor_y` at the actor size
    /// [`params::FIGURE_SHOULDER_WIDTH`] fixes.
    pub fn standing(floor_y: f32) -> Self {
        let unit = params::FIGURE_SHOULDER_WIDTH / 16.0;
        Self {
            pose: Pose::Standing,
            unit,
            neck: floor_y + 24.0 * unit,
            within: false,
        }
    }

    /// Seated, with the head's centre — the ears — at the origin.
    pub fn seated(unit: f32) -> Self {
        Self {
            pose: Pose::Seated,
            unit,
            neck: -4.0 * unit,
            within: false,
        }
    }

    /// The same body, for its owner: see [`Self::within`].
    #[must_use]
    pub fn seen_from_within(self) -> Self {
        Self {
            within: true,
            ..self
        }
    }

    /// How far along `Z` that puts it, in world units.
    fn back(self) -> f32 {
        if self.within {
            WITHIN_BACK * self.unit
        } else {
            0.0
        }
    }

    /// Where a height on `limb` is, in model units. The torso and the arms give
    /// up their upper end for a neck, and keep their lower one.
    fn height_on(self, limb: Limb, y: f32) -> f32 {
        match limb {
            Limb::Body | Limb::LeftArm | Limb::RightArm if self.within => {
                y.mul_add((12.0 - WITHIN_NECK) / 12.0, -WITHIN_NECK)
            }
            _ => y,
        }
    }

    /// How far the head's centre is from the acoustic origin, in model units.
    /// Only on the way between two views is it anywhere else.
    pub(super) fn head_away(self) -> f32 {
        (self.neck / self.unit + 4.0).abs()
    }

    /// Standing on `floor_y` at a model unit of `unit`: the listener on the
    /// room view's floor, at the room's scale, before they sit down.
    pub fn standing_at(floor_y: f32, unit: f32) -> Self {
        Self {
            pose: Pose::Standing,
            unit,
            neck: floor_y + 24.0 * unit,
            within: false,
        }
    }

    /// `amount` of the way from `standing` to `seated`, never through
    /// `floor_y`.
    ///
    /// Lowering the body and swinging the legs forward together would push a
    /// still mostly hanging leg through the floor halfway down, so the body is
    /// held up by whatever the lowest part would have sunk. The seated pose has
    /// its feet in the air, so by the end nothing holds it and it arrives
    /// exactly where [`Self::seated`] puts it.
    #[must_use]
    pub fn sitting(standing: Self, seated: Self, amount: f32, floor_y: f32) -> Self {
        if amount <= 0.0 {
            return standing;
        }
        if amount >= 1.0 {
            return seated;
        }
        let mix = |a: f32, b: f32| (b - a).mul_add(amount, a);
        let mut stance = Self {
            pose: Pose::Sitting(amount),
            unit: mix(standing.unit, seated.unit),
            neck: mix(standing.neck, seated.neck),
            within: false,
        };
        let lowest = Figure::default()
            .parts_in(stance)
            .iter()
            .map(|part| part.centre[1] - part.half_height())
            .fold(f32::INFINITY, f32::min);
        stance.neck += (floor_y - lowest).max(0.0);
        stance
    }

    /// A point in model units from the neck, on `limb`, in world space.
    pub(super) fn place(self, limb: Limb, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = Figure::about_neck(
            self.pose.posed(limb, [x, self.height_on(limb, y), z]),
            self.unit,
            self.neck,
            IDENTITY_AXES,
        );
        [x, y, z + self.back()]
    }

    fn seat_box(self, x: [f32; 2], y: [f32; 2], z: [f32; 2], tone: PartTone) -> Part {
        let u = self.unit;
        Part::axis_aligned(
            [
                f32::midpoint(x[0], x[1]) * u,
                f32::midpoint(y[0], y[1]),
                f32::midpoint(z[0], z[1]) * u + self.back(),
            ],
            [(x[1] - x[0]) * u, (y[1] - y[0]).max(0.0), (z[1] - z[0]) * u],
            tone,
        )
    }

    fn seat_angled(self, centre_mu: [f32; 3], size_mu: [f32; 3], tone: PartTone) -> Part {
        let u = self.unit;
        Part::oriented(
            [
                centre_mu[0] * u,
                self.neck + centre_mu[1] * u,
                centre_mu[2] * u + self.back(),
            ],
            size_mu.map(|v| v * u),
            limb_axes(SEATED_TORSO_RECLINE_DEGREES, 0.0),
            tone,
        )
    }

    fn seated_sole_y(self) -> f32 {
        let shin = Pose::Seated.posed(Limb::RightShin, [2.0, -21.0, 0.0]);
        let axes = Pose::Seated.axes(Limb::RightShin);
        let reach = axes[0][1].abs() * 2.0 + axes[1][1].abs() * 3.0 + axes[2][1].abs() * 2.0;
        self.neck + (shin[1] - reach) * self.unit
    }

    /// The chair as its owner sees it: nothing that rises above the armrests.
    /// The back and the headrest are behind the shoulders and the head, where
    /// they would only hide what sounds there.
    pub fn seat_from_within(self, floor_y: f32) -> impl Iterator<Item = Part> {
        let top = self.neck + (ARMREST[1] + 0.01) * self.unit;
        let parts = self.seen_from_within().seat(floor_y).into_iter();
        parts.filter(move |part| part.centre[1] + part.half_height() <= top)
    }

    /// The single-seat lounge armchair with an Eames-style split headrest and
    /// matching ottoman under a seated figure, grounded to `floor_y`.
    pub fn seat(self, floor_y: f32) -> [Part; SEAT_PART_COUNT] {
        let u = self.unit;
        let wy = |y: f32| self.neck + y * u;
        let hip_y = -12.0 * SEATED_TORSO_RECLINE_DEGREES.to_radians().cos();
        let top_mu = hip_y - 2.0 * SEATED_THIGH_PITCH_DEGREES.to_radians().sin();
        let (top, back_top, arm_top, front) = (wy(top_mu), wy(-2.6), wy(ARMREST[0]), -4.0);
        let cushion_bot = top - 2.6 * u;
        let base_bot = (cushion_bot - 1.6 * u).max(floor_y + 0.4 * u);
        let ot_top = self.seated_sole_y();
        let ot_cush_bot = (ot_top - 1.5 * u).max(floor_y + 0.9 * u);
        let ot_base_bot = (ot_cush_bot - 0.9 * u).max(floor_y + 0.3 * u);
        let leg = |x: f32, z: f32, w: f32, top_y: f32| {
            self.seat_box([x, x + w], [floor_y, top_y], [z, z + w], PartTone::SeatWood)
        };
        let back_mid = f32::midpoint(top_mu, -2.6);
        let back_h = (-2.6 - top_mu) * 1.02;

        [
            self.seat_box(
                [-8.2, 8.2],
                [cushion_bot, top],
                [front, 3.2],
                PartTone::Seat,
            ),
            self.seat_box(
                [-10.8, 10.8],
                [base_bot, cushion_bot],
                [front + 0.4, 5.6],
                PartTone::SeatWood,
            ),
            leg(-10.2, front + 0.6, 1.6, base_bot),
            leg(8.6, front + 0.6, 1.6, base_bot),
            leg(-10.2, 4.0, 1.6, base_bot),
            leg(8.6, 4.0, 1.6, base_bot),
            self.seat_box(
                [-11.0, 11.0],
                [base_bot, back_top - 0.8 * u],
                [3.8, 6.0],
                PartTone::SeatFrame,
            ),
            self.seat_angled([0.0, back_mid, 2.7], [16.0, back_h, 2.4], PartTone::Seat),
            self.seat_box(
                [-11.2, -8.2],
                [cushion_bot, arm_top],
                [front + 0.2, 5.6],
                PartTone::SeatFrame,
            ),
            self.seat_box(
                [8.2, 11.2],
                [cushion_bot, arm_top],
                [front + 0.2, 5.6],
                PartTone::SeatFrame,
            ),
            self.seat_box(
                [-11.35, -8.05],
                [arm_top - 0.8 * u, arm_top + 0.4 * u],
                [front, 5.7],
                PartTone::Seat,
            ),
            self.seat_box(
                [8.05, 11.35],
                [arm_top - 0.8 * u, arm_top + 0.4 * u],
                [front, 5.7],
                PartTone::Seat,
            ),
            self.seat_angled([-2.4, 0.2, 6.9], [0.9, 4.8, 0.8], PartTone::SeatWood),
            self.seat_angled([2.4, 0.2, 6.9], [0.9, 4.8, 0.8], PartTone::SeatWood),
            self.seat_angled([0.0, 3.4, 7.0], [10.6, 5.4, 1.0], PartTone::SeatWood),
            self.seat_angled([0.0, 3.4, 6.1], [10.2, 5.0, 1.6], PartTone::Seat),
            self.seat_angled([0.0, -0.4, 5.5], [8.8, 2.2, 1.8], PartTone::SeatFrame),
            self.seat_box(
                [-7.6, 7.6],
                [ot_cush_bot, ot_top],
                [-10.2, -4.6],
                PartTone::Seat,
            ),
            self.seat_box(
                [-7.2, 7.2],
                [ot_base_bot, ot_cush_bot],
                [-9.8, -5.0],
                PartTone::SeatWood,
            ),
            leg(-6.8, -9.4, 1.2, ot_base_bot),
            leg(5.6, -9.4, 1.2, ot_base_bot),
            leg(-6.8, -6.2, 1.2, ot_base_bot),
            leg(5.6, -6.2, 1.2, ot_base_bot),
        ]
    }
}

/// Listener pose.
///
/// There is no body yaw. The view is listener-relative — which is what Windows
/// Spatial Audio actually does — so the body always faces the room's front, and
/// an axis-aligned box cannot be rotated without ceasing to be axis-aligned
/// anyway. A world-locked mode would need both, and would have to give up AABBs
/// for the body; that is deliberately out of scope here.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(
    clippy::struct_field_names,
    reason = "only the head rotates; the figure's body remains fixed"
)]
pub struct Figure {
    /// Head tracking, degrees. Zero until the tracking path lands.
    pub head_yaw: f32,
    /// Head tracking, degrees; positive looks up.
    pub head_pitch: f32,
    pub head_roll: f32,
}

/// Half-depth of the hat shell in model units: the head's 8 units inflated by
/// half a unit a side.
const HAT_HALF_EXTENT: f32 = 4.5;

/// How far a facing cue's rear face is sunk into that shell. Small, but
/// deliberately not zero — flush against an opaque plane is the one setting that
/// cracks open into a visible gap under any rounding.
const CUE_EMBED: f32 = 0.15;

/// Edge of an eye voxel, in model units.
const EYE_EDGE: f32 = 1.3;
/// Edge of the facing wedge. Larger than an eye so it still reads at a distance.
const WEDGE_EDGE: f32 = 1.8;

/// Where a cue of edge `edge` has to sit so its rear face lands inside the hat
/// shell and the rest of it protrudes.
const fn cue_depth(edge: f32) -> f32 {
    -(HAT_HALF_EXTENT - CUE_EMBED + edge / 2.0)
}

impl Figure {
    /// Use the same pose sample that placed head-relative sources in the scene.
    pub fn from_pose(pose: crate::head_tracking::Quaternion) -> Self {
        let [head_yaw, head_pitch, head_roll] = pose.euler();
        Self {
            head_yaw,
            head_pitch,
            head_roll,
        }
    }

    /// All below the neck, which no head pose moves.
    #[must_use]
    pub fn body_in(stance: Stance) -> [Part; BODY_PART_COUNT] {
        use PartTone::{Cloth, Skin};
        [
            (Limb::LeftThigh, [-2.0, -15.0, 0.0], [4.0, 6.0, 4.0], Cloth),
            (Limb::RightThigh, [2.0, -15.0, 0.0], [4.0, 6.0, 4.0], Cloth),
            (Limb::LeftShin, [-2.0, -21.0, 0.0], [4.0, 6.0, 4.0], Cloth),
            (Limb::RightShin, [2.0, -21.0, 0.0], [4.0, 6.0, 4.0], Cloth),
            (Limb::Body, [0.0, -6.0, 0.0], [8.0, 12.0, 4.0], Cloth),
            (Limb::LeftArm, [-6.0, -6.0, 0.0], [4.0, 12.0, 4.0], Skin),
            (Limb::RightArm, [6.0, -6.0, 0.0], [4.0, 12.0, 4.0], Skin),
        ]
        .map(|(limb, centre, size, tone): (_, _, [f32; 3], _)| {
            let end = |side: f32| stance.height_on(limb, centre[1] + side * size[1] / 2.0);
            let height = if stance.within {
                end(1.0) - end(-1.0)
            } else {
                size[1]
            };
            Part {
                centre: stance.place(limb, centre),
                size: [size[0], height, size[2]].map(|edge| edge * stance.unit),
                axes: stance.pose.axes(limb),
                tone,
            }
        })
    }

    /// Resolve the figure into world-space boxes in `stance`.
    #[must_use]
    pub fn parts_in(self, stance: Stance) -> [Part; PART_COUNT] {
        let u = stance.unit;
        let neck = stance.neck;
        let [
            left_thigh,
            right_thigh,
            left_shin,
            right_shin,
            torso,
            left_arm,
            right_arm,
        ] = Self::body_in(stance);

        // The complete head assembly shares one rigid transform. Rotating only
        // the cue centres is not enough: an axis-aligned eye can disappear
        // inside the opaque hat at a diagonal yaw, and pitching about the neck
        // moves the head centre itself. Keeping the same basis on all four boxes
        // makes their overlap invariant under both rotations.
        let head_axes = self.head_axes();
        let head_centre = Self::about_neck([0.0, 4.0, 0.0], u, neck, head_axes);

        // Cue depth is derived from the hat's local front plane rather than
        // written down. Its rear face stays slightly embedded while its front
        // protrudes, then the shared head transform carries that relationship
        // into world space.
        let eye_left = Self::about_neck([-1.7, 4.9, cue_depth(EYE_EDGE)], u, neck, head_axes);
        let eye_right = Self::about_neck([1.7, 4.9, cue_depth(EYE_EDGE)], u, neck, head_axes);
        let wedge = Self::about_neck([0.0, 2.4, cue_depth(WEDGE_EDGE)], u, neck, head_axes);

        [
            left_thigh,
            right_thigh,
            left_shin,
            right_shin,
            torso,
            left_arm,
            right_arm,
            Part::oriented(head_centre, [8.0 * u; 3], head_axes, PartTone::Skin),
            // The hat layer: the head shell inflated by half a unit a side. It
            // is where a headphone band would eventually hang.
            Part::oriented(head_centre, [9.0 * u; 3], head_axes, PartTone::Hat),
            Part::oriented(eye_left, [EYE_EDGE * u; 3], head_axes, PartTone::Eye),
            Part::oriented(eye_right, [EYE_EDGE * u; 3], head_axes, PartTone::Eye),
            // An untextured cube has no front, so this wedge is what makes the
            // facing legible — and once head tracking lands it is the thing that
            // sweeps around the ring.
            Part::oriented(wedge, [WEDGE_EDGE * u; 3], head_axes, PartTone::Facing),
        ]
    }

    /// Local X/Y/Z axes after applying the head's pitch then yaw.
    pub(super) fn head_axes(self) -> [[f32; 3]; 3] {
        let pitch = self.head_pitch.to_radians();
        let yaw = self.head_yaw.to_radians();
        let (pitch_sin, pitch_cos) = pitch.sin_cos();
        let (yaw_sin, yaw_cos) = yaw.sin_cos();

        let base = [
            [yaw_cos, 0.0, -yaw_sin],
            [yaw_sin * pitch_sin, pitch_cos, yaw_cos * pitch_sin],
            [yaw_sin * pitch_cos, -pitch_sin, yaw_cos * pitch_cos],
        ];
        let (roll_sin, roll_cos) = self.head_roll.to_radians().sin_cos();
        [
            std::array::from_fn(|i| base[0][i] * roll_cos - base[1][i] * roll_sin),
            std::array::from_fn(|i| base[0][i] * roll_sin + base[1][i] * roll_cos),
            base[2],
        ]
    }

    /// Take a point given in model units relative to the neck, apply the head's
    /// basis, and return it in world space.
    pub(super) fn about_neck(
        local: [f32; 3],
        unit: f32,
        neck: f32,
        axes: [[f32; 3]; 3],
    ) -> [f32; 3] {
        let rotated = [
            axes[0][0] * local[0] + axes[1][0] * local[1] + axes[2][0] * local[2],
            axes[0][1] * local[0] + axes[1][1] * local[1] + axes[2][1] * local[2],
            axes[0][2] * local[0] + axes[1][2] * local[1] + axes[2][2] * local[2],
        ];
        [
            rotated[0] * unit,
            neck + rotated[1] * unit,
            rotated[2] * unit,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOOR: f32 = params::ROOM_FLOOR_Y;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    fn same_point(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b.iter()).all(|(x, y)| close(*x, *y))
    }

    fn same_axes(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> bool {
        a.into_iter()
            .zip(b)
            .all(|(left, right)| same_point(left, right))
    }

    fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    /// Require all three dimensions when classifying a voxel as a cube.
    fn is_cube(part: &Part) -> bool {
        close(part.size[0], part.size[1]) && close(part.size[1], part.size[2])
    }

    fn parts() -> [Part; PART_COUNT] {
        Figure::default().parts_in(Stance::standing(FLOOR))
    }

    #[test]
    fn the_standing_figure_touches_the_floor_without_moving_the_head() {
        let unit = params::FIGURE_SHOULDER_WIDTH / 16.0;
        let parts = parts();
        let lowest = parts
            .iter()
            .map(|part| part.centre[1] - part.size[1] / 2.0)
            .fold(f32::INFINITY, f32::min);
        let highest = parts
            .iter()
            .filter(|part| part.tone != PartTone::Hat)
            .map(|part| part.centre[1] + part.size[1] / 2.0)
            .fold(f32::NEG_INFINITY, f32::max);

        assert!(
            (lowest - FLOOR).abs() < 1e-6,
            "feet left the floor: {lowest}"
        );

        let head = parts
            .iter()
            .find(|part| part.tone == PartTone::Skin && is_cube(part))
            .expect("head");
        assert!(
            same_point(head.centre, [0.0; 3]),
            "head left the acoustic origin: {head:?}"
        );
        assert!(
            close(highest - FLOOR, 32.0 * unit),
            "crown is at {highest}, expected {}",
            FLOOR + 32.0 * unit
        );
        assert!(
            close(highest - FLOOR, params::ROOM_HEIGHT * 2.0 / 3.0),
            "standing body no longer occupies two thirds of the room"
        );
    }

    #[test]
    fn limbs_sit_on_the_shoulder_axis_not_the_facing_axis() {
        // The bug this pins: limbs on Z put an arm between the camera and the
        // torso at the BACK preset, and the whole figure reads side-on.
        let unit = params::FIGURE_SHOULDER_WIDTH / 16.0;
        let parts = parts();

        let mut arms: Vec<f32> = parts
            .iter()
            .filter(|part| part.tone == PartTone::Skin && !is_cube(part))
            .map(|part| part.centre[0])
            .collect();
        arms.sort_by(f32::total_cmp);
        assert_eq!(arms.len(), 2);
        assert!(close(arms[0], -6.0 * unit) && close(arms[1], 6.0 * unit));

        let mut legs: Vec<f32> = parts
            .iter()
            .filter(|part| {
                part.tone == PartTone::Cloth
                    && close(part.size[0], 4.0 * unit)
                    && close(part.size[1], 6.0 * unit)
            })
            .map(|part| part.centre[0])
            .collect();
        legs.sort_by(f32::total_cmp);
        assert_eq!(legs.len(), 4);
        assert!(close(legs[0], -2.0 * unit) && close(legs[1], -2.0 * unit));
        assert!(close(legs[2], 2.0 * unit) && close(legs[3], 2.0 * unit));

        for part in parts
            .iter()
            .filter(|part| matches!(part.tone, PartTone::Skin | PartTone::Cloth))
        {
            assert!(
                close(part.centre[2], 0.0),
                "a body part drifted onto the facing axis: {part:?}"
            );
        }
    }

    #[test]
    fn the_torso_is_wider_than_it_is_deep_so_the_body_faces_z() {
        let unit = params::FIGURE_SHOULDER_WIDTH / 16.0;
        let torso = parts()
            .into_iter()
            .find(|part| {
                part.tone == PartTone::Cloth
                    && close(part.size[0], 8.0 * unit)
                    && close(part.size[1], 12.0 * unit)
            })
            .expect("torso");
        assert!(torso.size[0] > torso.size[2], "{torso:?}");
    }

    #[test]
    fn zero_yaw_faces_away_from_the_back_preset() {
        // Front is -Z. The BACK preset puts the camera on +Z, so the listener's
        // back is correctly turned toward it.
        let wedge = parts()
            .into_iter()
            .find(|part| part.tone == PartTone::Facing)
            .expect("wedge");
        assert!(wedge.centre[2] < 0.0, "facing cue ended up behind the head");
        assert!(
            wedge.centre[0].abs() < 1e-6,
            "facing cue is off-centre at rest"
        );

        // A quarter turn swings it onto the -X wall, not the +X one.
        let turned = Figure {
            head_yaw: 90.0,
            head_pitch: 0.0,
            head_roll: 0.0,
        }
        .parts_in(Stance::standing(FLOOR));
        let turned_wedge = turned[PART_COUNT - 1];
        assert!(turned_wedge.centre[0] < 0.0 && turned_wedge.centre[2].abs() < 1e-6);
    }

    #[test]
    fn head_yaw_rotates_only_the_head_assembly() {
        let still = parts();
        let turned = Figure {
            head_yaw: 55.0,
            head_pitch: 0.0,
            head_roll: 0.0,
        }
        .parts_in(Stance::standing(FLOOR));

        for (before, after) in still[..7].iter().zip(&turned[..7]) {
            assert_eq!(before, after, "body moved: {before:?}");
        }
        for (before, after) in still[7..].iter().zip(&turned[7..]) {
            assert!(
                !same_axes(before.axes, after.axes),
                "head part did not rotate: {before:?}"
            );
        }
        for (before, after) in still[9..].iter().zip(&turned[9..]) {
            assert!(
                !same_point(before.centre, after.centre),
                "cue did not turn: {before:?}"
            );
        }
    }

    #[test]
    fn visual_head_basis_matches_the_audio_pose_including_roll() {
        let angles = [35.0, 20.0, 45.0];
        let pose = crate::head_tracking::Quaternion::from_euler(angles);
        let figure = Figure::from_pose(pose);
        let pose = pose.conjugate();
        let axes = figure.head_axes();
        for (actual, expected) in pose
            .rotate_listener([0.0, 1.0, 0.0])
            .into_iter()
            .zip(axes[1])
        {
            assert!((actual - expected).abs() < 0.0001);
        }
        for (actual, expected) in pose
            .rotate_listener([0.0, 0.0, -1.0])
            .into_iter()
            .zip(axes[2].map(|v| -v))
        {
            assert!((actual - expected).abs() < 0.0001);
        }
    }

    #[test]
    fn head_pitch_moves_the_complete_head_assembly() {
        let level = Figure::default().parts_in(Stance::standing(FLOOR));
        let up = Figure {
            head_yaw: 0.0,
            head_pitch: 40.0,
            head_roll: 0.0,
        }
        .parts_in(Stance::standing(FLOOR));
        let down = Figure {
            head_yaw: 0.0,
            head_pitch: -40.0,
            head_roll: 0.0,
        }
        .parts_in(Stance::standing(FLOOR));

        let wedge_y = [
            down[PART_COUNT - 1].centre[1],
            level[PART_COUNT - 1].centre[1],
            up[PART_COUNT - 1].centre[1],
        ];
        assert!(wedge_y[0] < wedge_y[1] && wedge_y[1] < wedge_y[2]);

        // Pitch is about the neck rather than the cube's own centre, so the
        // head and hat move with the cues instead of staying behind as a fixed
        // shell.
        assert!(up[7].centre[2] > level[7].centre[2]);
        assert!(down[7].centre[2] < level[7].centre[2]);
        for index in 7..PART_COUNT {
            assert!(!same_axes(level[index].axes, up[index].axes));
            assert!(!same_axes(level[index].axes, down[index].axes));
        }
    }

    #[test]
    fn facing_cues_are_welded_to_the_hat_and_still_protrude() {
        // The diagonal yaw and downward pitch are the two former failures: the
        // fixed AABB swallowed one eye around 26 degrees, while rotating only
        // the cue centres left every cue detached when looking down.
        for pose in [
            Figure::default(),
            Figure {
                head_yaw: 26.22,
                head_pitch: 0.0,
                head_roll: 0.0,
            },
            Figure {
                head_yaw: 0.0,
                head_pitch: -40.0,
                head_roll: 0.0,
            },
            Figure {
                head_yaw: 55.0,
                head_pitch: 35.0,
                head_roll: 0.0,
            },
        ] {
            let parts = pose.parts_in(Stance::standing(FLOOR));
            let hat = parts
                .iter()
                .find(|part| part.tone == PartTone::Hat)
                .expect("hat");

            for cue in parts
                .iter()
                .filter(|part| matches!(part.tone, PartTone::Eye | PartTone::Facing))
            {
                assert!(
                    same_axes(cue.axes, hat.axes),
                    "cue and hat do not share one rigid rotation at {pose:?}: {cue:?}"
                );
                let delta = [
                    cue.centre[0] - hat.centre[0],
                    cue.centre[1] - hat.centre[1],
                    cue.centre[2] - hat.centre[2],
                ];
                let local = hat.axes.map(|axis| dot(delta, axis));
                for (axis, &coordinate) in local.iter().enumerate().take(2) {
                    let cue_min = coordinate - cue.size[axis] / 2.0;
                    let cue_max = coordinate + cue.size[axis] / 2.0;
                    let hat_half = hat.size[axis] / 2.0;
                    assert!(
                        cue_min < hat_half && cue_max > -hat_half,
                        "cue misses the hat on local axis {axis} at {pose:?}: {cue:?}"
                    );
                }

                let hat_front = -hat.size[2] / 2.0;
                let rear = local[2] + cue.size[2] / 2.0;
                let front = local[2] - cue.size[2] / 2.0;
                assert!(
                    rear > hat_front,
                    "cue floats clear of the head by {} at {pose:?}: {cue:?}",
                    hat_front - rear
                );
                assert!(
                    front < hat_front,
                    "cue is swallowed by the opaque hat at {pose:?}: {cue:?}"
                );
            }
        }
    }

    fn seated() -> (Stance, [Part; PART_COUNT]) {
        let stance = Stance::seated(0.01);
        (stance, Figure::default().parts_in(stance))
    }

    /// A limb's far end: the one that hangs from its joint, along local -Y.
    fn hanging_end(part: &Part) -> [f32; 3] {
        std::array::from_fn(|axis| part.centre[axis] - part.axes[1][axis] * part.size[1] / 2.0)
    }

    /// A limb's joint end, along local +Y.
    fn joint_end(part: &Part) -> [f32; 3] {
        std::array::from_fn(|axis| part.centre[axis] + part.axes[1][axis] * part.size[1] / 2.0)
    }

    #[test]
    fn the_seated_figure_keeps_its_head_on_the_listening_position() {
        let (_, parts) = seated();
        assert!(same_point(parts[7].centre, [0.0; 3]), "{:?}", parts[7]);
        assert!(same_point(parts[8].centre, [0.0; 3]));
        // Head tracking still turns only the head assembly.
        let turned = Figure {
            head_yaw: 40.0,
            head_pitch: -10.0,
            head_roll: 5.0,
        }
        .parts_in(Stance::seated(0.01));
        assert_eq!(parts[..7], turned[..7]);
    }

    #[test]
    fn seated_legs_bend_seamlessly_at_the_knee_and_arms_rest_outward() {
        let (stance, parts) = seated();
        let unit = stance.unit;
        let torso = &parts[4];
        let (recline_sin, recline_cos) = SEATED_TORSO_RECLINE_DEGREES.to_radians().sin_cos();
        let hip_y = stance.neck - 12.0 * unit * recline_cos;
        let hip_z = -12.0 * unit * recline_sin;
        // Torso reclines slightly back while keeping its neck top at [0, neck, 0].
        assert!(same_point(joint_end(torso), [0.0, stance.neck, 0.0]));
        assert!(torso.centre[2] < 0.0);

        for (thigh, shin, side) in [(&parts[0], &parts[2], -1.0), (&parts[1], &parts[3], 1.0)] {
            assert!(same_point(
                joint_end(thigh),
                [side * 2.0 * unit, hip_y, hip_z]
            ));
            // Outer-front knee edge is welded between thigh and shin (no gap!).
            let thigh_outer: [f32; 3] = std::array::from_fn(|axis| {
                thigh.centre[axis]
                    - thigh.axes[1][axis] * thigh.size[1] / 2.0
                    - thigh.axes[2][axis] * thigh.size[2] / 2.0
            });
            let shin_outer: [f32; 3] = std::array::from_fn(|axis| {
                shin.centre[axis] + shin.axes[1][axis] * shin.size[1] / 2.0
                    - shin.axes[2][axis] * shin.size[2] / 2.0
            });
            assert!(
                same_point(thigh_outer, shin_outer),
                "knee separated: {thigh_outer:?} vs {shin_outer:?}"
            );
            // Shin hangs below the thigh toward the ottoman.
            assert!(hanging_end(shin)[1] < thigh.centre[1]);
        }
        // Arms reach forward and splay outward onto the armrests.
        for (arm, side) in [(&parts[5], -1.0), (&parts[6], 1.0)] {
            let hand = hanging_end(arm);
            assert!(hand[2] < 0.0, "the hand is not in front: {hand:?}");
            assert!(
                side * hand[0] > 7.0 * unit,
                "the hand did not splay onto the armrest: {hand:?}"
            );
        }
    }

    #[test]
    fn the_seat_meets_the_thighs_at_the_hip_and_grounds_sofa_and_ottoman() {
        let (stance, parts) = seated();
        let floor = -0.4;
        let seat = stance.seat(floor);
        let top = seat[0].centre[1] + seat[0].size[1] / 2.0;
        for thigh in &parts[..2] {
            let joint = joint_end(thigh);
            let underside = [-1.0_f32, 1.0]
                .into_iter()
                .map(|z| joint[1] + thigh.axes[2][1] * z * thigh.size[2] / 2.0)
                .fold(f32::INFINITY, f32::min);
            assert!(close(underside, top), "{underside} vs {top}");
        }
        // Armchair legs (2..6) and ottoman legs (19..23) touch the floor.
        for leg in seat[2..6].iter().chain(&seat[19..23]) {
            assert!(close(leg.centre[1] - leg.size[1] / 2.0, floor));
        }
        // Split headrest cushion sits behind the head with yaw clearance.
        let headrest = seat[15];
        assert!(headrest.centre[2] - headrest.size[2] / 2.0 > 4.5 * stance.unit);
        // Ottoman cushion meets the lowest edge of the shins.
        let ot_top = seat[17].centre[1] + seat[17].size[1] / 2.0;
        let shin = parts[3];
        let shin_reach: f32 = (0..3)
            .map(|axis| shin.axes[axis][1].abs() * shin.size[axis] / 2.0)
            .sum();
        assert!(close(shin.centre[1] - shin_reach, ot_top));
        assert!(seat.iter().all(|part| matches!(
            part.tone,
            PartTone::Seat | PartTone::SeatFrame | PartTone::SeatWood
        )));
    }

    /// Seen out of the head, hands and feet are where they were but for half a
    /// head, and the shoulders leave room for a neck.
    #[test]
    fn its_owner_sees_the_same_body_further_back_and_with_a_neck() {
        for stance in [Stance::standing(FLOOR), Stance::seated(0.01)] {
            let unit = stance.unit;
            let back = |point: [f32; 3]| [point[0], point[1], point[2] + WITHIN_BACK * unit];
            let outside = Figure::body_in(stance);
            assert_eq!(outside[..], Figure::default().parts_in(stance)[..7]);
            let within = Figure::body_in(stance.seen_from_within());
            for (index, (outside, within)) in outside.iter().zip(&within).enumerate() {
                assert_eq!(outside.axes, within.axes);
                assert!(same_point(back(hanging_end(outside)), hanging_end(within)));
                // The torso and the arms are the ones that reach the neck.
                let lower = if index >= 4 { WITHIN_NECK * unit } else { 0.0 };
                let joint = back(joint_end(outside));
                let end: [f32; 3] =
                    std::array::from_fn(|axis| joint[axis] - outside.axes[1][axis] * lower);
                assert!(same_point(end, joint_end(within)), "part {index}");
            }
        }
    }

    #[test]
    fn its_owner_sees_nothing_of_the_chair_beside_their_head() {
        let stance = Stance::seated(0.01);
        let chair = stance.seat(-0.4);
        let within: Vec<_> = stance.seat_from_within(-0.4).collect();
        // All but the two of the back and the five of the headrest.
        assert_eq!(within.len(), SEAT_PART_COUNT - 7);
        for part in within {
            let back = WITHIN_BACK * stance.unit;
            let place = [part.centre[0], part.centre[1], part.centre[2] - back];
            assert!(chair.iter().any(|part| same_point(part.centre, place)));
            let top = part.centre[1] + part.half_height();
            assert!(top <= stance.neck + ARMREST[1] * stance.unit + 1e-6);
        }
    }

    #[test]
    fn sitting_down_never_goes_through_the_floor_and_lands_on_the_seated_pose() {
        // Ears 24 units up, the lowest listening position the seat allows.
        let unit = 0.012;
        let floor = -24.0 * unit;
        let standing = Stance::standing_at(floor, unit);
        let seated = Stance::seated(unit);
        assert_eq!(Stance::sitting(standing, seated, 0.0, floor), standing);
        assert_eq!(Stance::sitting(standing, seated, 1.0, floor), seated);
        let lowest = |stance: Stance| {
            Figure::default()
                .parts_in(stance)
                .iter()
                .map(|part| {
                    part.centre[1]
                        - (0..3)
                            .map(|axis| part.axes[axis][1].abs() * part.size[axis] / 2.0)
                            .sum::<f32>()
                })
                .fold(f32::INFINITY, f32::min)
        };
        for step in 1..100_u8 {
            let stance = Stance::sitting(standing, seated, f32::from(step) / 100.0, floor);
            assert!(lowest(stance) >= floor - 1e-5, "step {step}");
            // A leg turning about the hip digs its heel in at first, which
            // holds the body up by under a fifth of a unit, and no more.
            assert!(stance.neck <= standing.neck + 0.2 * unit, "step {step}");
        }
    }

    #[test]
    fn the_hat_layer_encloses_the_head() {
        let parts = parts();
        let head = parts
            .iter()
            .find(|part| part.tone == PartTone::Skin && is_cube(part))
            .expect("head");
        let hat = parts
            .iter()
            .find(|part| part.tone == PartTone::Hat)
            .unwrap();
        assert!(same_point(head.centre, hat.centre));
        assert!(same_axes(head.axes, hat.axes));
        assert!(hat.size[0] > head.size[0]);
    }
}
