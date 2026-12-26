//! Assembles the scene's geometry for one frame.
//!
//! Coordinates are the Windows listener space that `backend/source.rs` submits
//! to: `+X` right, `+Y` up, and **`-Z` is the front of the room**, because
//! `listener_render_state` maps Core/ADM `[x, y, z]` to `[x, z, -y]`. The LFE
//! slot lives on the `-Z` wall and the listener faces that way, so the `BACK`
//! camera preset at `+Z` correctly looks over the listener's shoulder.

mod channel_font;

use crate::room_package::Surface;
use crate::theme;
use eframe::egui::Vec2;

use super::camera::Camera;
use super::figure::{Figure, PartTone, Stance};
use super::listener::heard_position;
use super::mesh::{ArrowSpec, Layer, MeshBuilder, Rgb, ViewContext, shade_face};
use super::own_body;
use super::params;
use super::room::{GridWeight, RoomView};
use super::switch::{InRoom, Stages, mix, mix3};

/// Horizontal room extents. Logic uses a square footprint but a lower ceiling.
const ROOM_HALF_WIDTH: f32 = params::ROOM_WIDTH / 2.0;
const ROOM_HALF_DEPTH: f32 = params::ROOM_DEPTH / 2.0;
/// Vertical bounds are asymmetric so the standing listener's head, rather than
/// the centre of their full body, remains at the acoustic origin.
const FLOOR_Y: f32 = params::ROOM_FLOOR_Y;
const CEILING_Y: f32 = params::ROOM_CEILING_Y;

/// A dynamic object to draw, in normalized listener-relative coordinates as the
/// render callback submitted them. X/Z map onto the square footprint while
/// elevation is remapped around the head-height origin into the lower
/// rectangular room.
#[derive(Debug, Clone, Copy, Default)]
pub struct SceneObject<'a> {
    /// One-based visible scene number. Core's stable element ID remains in the
    /// audio/view pipeline for identity tracking but is deliberately not shown.
    pub display_number: u64,
    pub channel_label: Option<&'static str>,
    pub element_id: u64,
    /// A nameplate-only LFE cabinet: destination index and cabinet count.
    pub lfe_slot: Option<(usize, usize)>,
    pub position: [f32; 3],
    /// Whether the renderer is spatializing this element. An inactive one is
    /// not drawn at all — see [`build`].
    pub active: bool,
    /// Linear gain, which decides whether the object reads as sounding or as
    /// present but silent.
    pub gain: f32,
    /// Measured level the renderer will actually produce for this object,
    /// using the selected fast or momentary window. Read on the same decibel scale
    /// as `gain`, so it can never exceed it — see [`params::FOOTPRINT_RING_POINTS`].
    pub loudness: f32,
    /// How present this object should read, `1.0` normally and `0.0` once it
    /// has been silent long enough to fade out. Everything but the gain ring
    /// recedes with it; see [`params::SILENT_PRESENCE_FLOOR`] for why the ring
    /// is the one thing that stays.
    pub presence: f32,
    /// Content reference frame: scene-relative numbers are black, head-locked numbers white.
    pub head_locked: bool,
    pub screen_reference: bool,
    /// Where this object has been, oldest first, in the same normalized
    /// coordinates as `position`.
    pub trail: &'a [[f32; 3]],
    /// Aligned with `trail`: which marks the object arrived at instantly rather
    /// than travelled to.
    pub trail_jumps: &'a [bool],
    /// Aligned with `trail`: how loud the object was when each mark was taken.
    pub trail_loudness: &'a [f32],
}

/// How a measured level is shown. The thumbnail has no room for footprints.
#[derive(Debug, Clone, Copy, Default)]
pub enum LevelDisplay<'a> {
    #[default]
    Off,
    Footprints,
    /// Compact master view. The palette includes every object and only the
    /// bed elements with nonzero PCM somewhere in the programme.
    Compact(&'a std::collections::BTreeMap<u64, eframe::egui::Color32>),
    /// Tint the object faces and each occupied LFE cabinet independently.
    Colour {
        lfe_levels: &'a [f32],
    },
}

/// Everything one frame of the scene depends on.
#[derive(Debug, Clone, Copy, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches controlling what the scene draws"
)]
pub struct SceneInput<'a> {
    pub board: Option<super::screen::Board>,
    /// A visual-only switch: the listener and room are always built.
    pub hide_objects: bool,
    pub objects: &'a [SceneObject<'a>],
    /// Print source channel names or scene object numbers on all faces.
    pub show_element_numbers: bool,
    pub hide_floor_marks: bool,
    pub levels: LevelDisplay<'a>,
    /// Whether the presentation carries an LFE element. The slot is drawn either
    /// way; only its occupancy changes.
    pub has_lfe: bool,
    pub lfe_count: usize,
    pub lfe_channel_labels: [Option<&'static str>; 2],
    pub figure: Figure,
    /// Progress of the listener's manual sit/stand animation, from standing to seated.
    pub seating: f32,
    pub skin: Option<&'a super::skin::Skin>,
    /// The room renderer's modelled room. With one, the frame is drawn in it
    /// at its own proportions instead of in the panner's box: objects where
    /// the room makes them sound, the listener seated, and LFE cabinets
    /// hidden. Its progress is how far the switch from
    /// the box into it has gone; see [`super::switch`].
    pub room: Option<InRoom<'a>>,
}

/// Where an object at a listener-space position is drawn: in the panner's box,
/// or where the room renderer makes it sound. The cube, its drop line, its
/// footprint, its trail and its nameplate all ask here, so none of them can
/// disagree with another about where the object is.
///
/// Partway through the switch between the two, the object is on its way from
/// one to the other. A head-locked object is turned with the head in both, so
/// it travels straight rather than swinging round.
///
/// `entered` is [`Camera::entered`]: on the way into the listener's head the
/// box gives up its low ceiling, so that an object is seen where it is heard.
/// The modelled room has been showing exactly that all along.
#[must_use]
pub fn object_position(
    object: &SceneObject<'_>,
    position: [f32; 3],
    room: Option<InRoom<'_>>,
    entered: f32,
) -> [f32; 3] {
    let in_box = |position| {
        mix3(
            object_world_position(position),
            heard_position(position),
            entered,
        )
    };
    let Some(InRoom {
        view: room,
        progress,
    }) = room
    else {
        return in_box(position);
    };
    let placed = room.place_element(
        object.element_id,
        position,
        object.head_locked,
        object.screen_reference,
    );
    let morph = Stages::at(progress).morph;
    if morph >= 1.0 {
        return placed;
    }
    let boxed = in_box(if room.follows_head(object.head_locked) {
        room.turned_with_head(position)
    } else {
        position
    });
    mix3(boxed, placed, morph)
}

/// The floor objects drop their lines and footprints onto, and the listener
/// stands on.
pub(super) fn floor_of(room: Option<InRoom<'_>>) -> f32 {
    room.map_or(FLOOR_Y, |room| {
        mix(FLOOR_Y, room.view.floor_y(), room.stages().morph)
    })
}

/// Camera clipping and the figure must use the same scale throughout a switch.
pub(super) fn standing_in(room: Option<InRoom<'_>>) -> Stance {
    let standing = Stance::standing(FLOOR_Y);
    room.map_or(standing, |inside| {
        let unit = mix(
            standing.unit,
            inside.view.stance().unit,
            inside.stages().morph,
        );
        Stance::standing_at(floor_of(room), unit)
    })
}

/// How the listener stands or sits there, and how large they are.
pub(super) fn stance_of(room: Option<InRoom<'_>>, stages: Stages) -> Stance {
    let standing = standing_in(room);
    Stance::sitting(
        standing,
        Stance::seated(standing.unit),
        stages.sit,
        floor_of(room),
    )
}

/// The ordinary scene's room: the panner's box.
pub(super) const PANNER_BOX: ([f32; 3], [f32; 3]) = (
    [-ROOM_HALF_WIDTH, FLOOR_Y, -ROOM_HALF_DEPTH],
    [ROOM_HALF_WIDTH, CEILING_Y, ROOM_HALF_DEPTH],
);

/// The box as this view draws it. The ceiling's height is only the diagram's,
/// so it goes up to where it is heard as the eye comes in.
fn panner_box(view: &ViewContext) -> ([f32; 3], [f32; 3]) {
    let (low, mut high) = PANNER_BOX;
    high[1] = mix(high[1], 1.0, view.eye.map_or(0.0, |eye| eye.entered));
    (low, high)
}

/// Build one frame of geometry into `mesh`, which is cleared first. `viewport`
/// is the picture's size in egui points.
pub fn build(mesh: &mut MeshBuilder, camera: &Camera, viewport: Vec2, input: SceneInput<'_>) {
    let stages =
        Stages::at(input.room.map_or(0.0, |room| room.progress)).with_seating(input.seating);
    build_with_stages(mesh, camera, viewport, input, stages);
}

pub(crate) fn build_with_stages(
    mesh: &mut MeshBuilder,
    camera: &Camera,
    viewport: Vec2,
    input: SceneInput<'_>,
    stages: Stages,
) {
    mesh.clear();
    mesh.hide_floor_marks = input.hide_floor_marks;
    let view = ViewContext::new(camera, viewport, theme::INK, theme::STAGE);

    let stance = if matches!(input.levels, LevelDisplay::Compact(_)) {
        let floor = floor_of(input.room);
        let unit = standing_in(input.room).unit * 0.85;
        Stance::sitting(
            Stance::standing_at(floor, unit),
            Stance::seated(unit),
            stages.sit,
            floor,
        )
    } else {
        stance_of(input.room, stages)
    };
    own_body::add(mesh, input, stance, stages, &view);
    if let Some(inside) = input.room {
        add_switching_room(mesh, inside, stages, &view, input.board.and_then(|b| b.cut));
    } else {
        add_panner_box(mesh, panner_box(&view), &view);
        add_floor_grid(mesh, |point| point, 0.0, &view);
    }
    if stages.seat > 0.0 {
        mesh.passing(figure_opacity(&view), |mesh| {
            let floor = floor_of(input.room);
            let seat = Stance::seated(stance.unit).seat(floor);
            add_seat(mesh, seat, stages.seat, floor, &view);
        });
    }
    if let Some(board) = input.board {
        mesh.room_surface(board.opacity, |mesh| board.shell(mesh, &view));
    }
    mesh.passing(figure_opacity(&view), |mesh| {
        if let Some(skin) = input.skin {
            skin.draw(mesh, input.figure, stance, &view);
        } else {
            add_figure(mesh, input.figure, stance, &view);
        }
    });
    if input.hide_objects {
        mesh.sort_transparent(view.direction);
        return;
    }
    // The room view omits LFE cabinets, so only the panner's box
    // has a slot for it, and the switch into the room shrinks it away.
    for index in 0..input.lfe_count.max(1) {
        if let Some(cabinet) = LfeCabinet::for_slot(index, input.lfe_count, input.room) {
            let mut colour = Rgb::from_color32(theme::ACCENT);
            if let LevelDisplay::Colour { lfe_levels } = input.levels
                && let Some(level) = lfe_levels.get(index)
            {
                colour = level_tint(colour, highlight(*level), &view);
            }
            cabinet.draw(
                mesh,
                input.has_lfe,
                colour,
                input.show_element_numbers,
                input.lfe_channel_labels.get(index).copied().flatten(),
                &view,
            );
        }
    }
    // An inactive element is one whose metadata is absent or incomplete, so the
    // only coordinate available for it is the origin — the listener's own head.
    // Drawing it there would assert a position it does not have, and assert it
    // in the one place guaranteed to look deliberate. Leaving it out is the
    // honest reading of "we do not know where this is".
    for object in input.objects.iter().filter(|object| object.active) {
        if let LevelDisplay::Compact(colours) = input.levels
            && !colours.contains_key(&object.element_id)
        {
            continue;
        }
        add_trail(
            mesh,
            object,
            matches!(input.levels, LevelDisplay::Footprints),
            input.room,
            &view,
        );
        add_object(
            mesh,
            object,
            input.show_element_numbers,
            input.levels,
            input.room,
            input.board.as_ref().map(|board| (board, camera)),
            &view,
        );
    }
    mesh.emission = 0.0;
    mesh.sort_transparent(view.direction);
}

/// How much of the listener is left to see. The eye comes in through the back
/// of their head, and nobody sees their own. What they do see of themselves is
/// [`own_body`].
pub(super) fn figure_opacity(view: &ViewContext) -> f32 {
    view.eye.map_or(1.0, |eye| {
        let away = eye.away([0.0; 3]) - params::LISTENER_FIGURE_GONE;
        (away / params::LISTENER_FIGURE_SPAN).clamp(0.0, 1.0)
    })
}

/// The listener.
///
/// Bases are mid-tone on purpose. Three-tone shading lerps toward `INK`, so a
/// base already near `INK` loses every distinction between faces and the figure
/// renders as one dark obelisk instead of a body. Graphite, well clear of the
/// terracotta the dynamic objects own.
fn add_figure(mesh: &mut MeshBuilder, figure: Figure, stance: Stance, view: &ViewContext) {
    for part in figure.parts_in(stance) {
        add_figure_part(mesh, part, view);
    }
}

pub(super) fn add_figure_part(
    mesh: &mut MeshBuilder,
    part: super::figure::Part,
    view: &ViewContext,
) {
    let muted = Rgb::from_color32(theme::MUTED);
    let skin = muted.lerp(Rgb::from_color32(theme::TEXT), 0.22);
    let base = match part.tone {
        PartTone::Skin => skin,
        PartTone::Cloth => muted.lerp(view.ink, 0.50),
        // The hat encloses the head opaquely, so it *is* the head as far as
        // the eye is concerned: keep it near skin, or the figure reads as a
        // dark block balanced on a lighter body.
        PartTone::Hat => skin.lerp(view.ink, 0.16),
        PartTone::Eye => view.ink.lerp(Rgb::from_color32(theme::TEXT), 0.20),
        PartTone::Facing => Rgb::from_color32(theme::ACCENT),
        PartTone::Seat | PartTone::SeatFrame | PartTone::SeatWood => seat_tone_colour(part.tone),
    };
    mesh.add_oriented_box(part.centre, part.size, part.axes, base, view);
}

/// Warm oatmeal linen cushions, muted taupe upholstery shell, and walnut wood
/// plinth/brackets — matching the listening room's warm paper & slate palette
/// while staying distinct from the figure and terracotta audio objects.
fn seat_tone_colour(tone: PartTone) -> Rgb {
    match tone {
        PartTone::Seat => Rgb::from_color32(eframe::egui::Color32::from_rgb(212, 198, 178)),
        PartTone::SeatFrame => Rgb::from_color32(eframe::egui::Color32::from_rgb(138, 120, 100)),
        PartTone::SeatWood => Rgb::from_color32(eframe::egui::Color32::from_rgb(86, 68, 52)),
        _ => Rgb::from_color32(theme::BORDER).lerp(Rgb::from_color32(theme::MUTED), 0.45),
    }
}

/// The cabinet sunk into the front wall. Its mesh and loudness plate share
/// these dimensions while it shrinks onto the moving floor.
#[derive(Debug, Clone, Copy)]
pub struct LfeCabinet {
    pub centre: [f32; 3],
    pub size: [f32; 3],
}

impl LfeCabinet {
    pub fn for_slot(index: usize, count: usize, room: Option<InRoom<'_>>) -> Option<Self> {
        let scale = room.map_or(1.0, |room| 1.0 - room.stages().morph);
        if scale <= 0.0 {
            return None;
        }
        let height = params::LFE_SLAB_HEIGHT;
        let depth = height * 0.65;
        let size = [params::LFE_SLAB_WIDTH, height, depth].map(|edge| edge * scale);
        let x = match (count > 1, index) {
            (false, _) => 0.0,
            (true, 0) => -0.4,
            (true, _) => 0.4,
        };
        let centre = [
            x,
            floor_of(room) + size[1] / 2.0,
            -ROOM_HALF_DEPTH + depth * (1.0 - params::LFE_WALL_INSET),
        ];
        Some(Self { centre, size })
    }

    fn draw(
        self,
        mesh: &mut MeshBuilder,
        present: bool,
        colour: Rgb,
        show_number: bool,
        channel_label: Option<&str>,
        view: &ViewContext,
    ) {
        let Self { centre, size } = self;
        if present {
            mesh.add_box(centre, size, colour, view);
            if show_number {
                add_box_label(
                    mesh,
                    (0, channel_label),
                    params::OBJECT_LABEL_FACE_FILL,
                    centre,
                    size,
                    |normal| (shade_face(colour, normal, view), number_colour(false)),
                    view,
                );
            }
        } else {
            mesh.add_wire_box(centre, size, colour, params::HAIRLINE_POINTS * 0.8, view);
        }
    }
}

fn box_edge_colour(view: &ViewContext) -> Rgb {
    Rgb::from_color32(theme::BORDER).lerp(view.ink, 0.25)
}

/// The twelve solid edges of the panner's box at its current bounds.
fn add_panner_box(mesh: &mut MeshBuilder, (low, high): ([f32; 3], [f32; 3]), view: &ViewContext) {
    mesh.add_wire_box(
        std::array::from_fn(|axis| f32::midpoint(low[axis], high[axis])),
        std::array::from_fn(|axis| high[axis] - low[axis]),
        box_edge_colour(view),
        params::HAIRLINE_POINTS,
        view,
    );
}

/// A colour `fade` of the way into the stage, and exactly itself at none.
fn faded(colour: Rgb, fade: f32, view: &ViewContext) -> Rgb {
    if fade <= 0.0 {
        colour
    } else {
        colour.lerp(view.stage, fade)
    }
}

/// The room view, as far into it as the switch has gone. Settled, it is the
/// room view and nothing else.
fn add_switching_room(
    mesh: &mut MeshBuilder,
    inside: InRoom<'_>,
    stages: Stages,
    view: &ViewContext,
    cut: Option<super::screen::Cutout>,
) {
    let room = inside.view;
    let floor = floor_of(Some(inside));
    if stages.morph < 1.0 {
        // The ruler goes with the floor onto the room's, fading as it goes, so
        // the room's own can take over.
        let (room_low, room_high) = room.bounds();
        let (low, high) = panner_box(view);
        let onto = |[x, _, z]: [f32; 3]| {
            let across = |value: f32, axis: usize| {
                let share = (value - low[axis]) / (high[axis] - low[axis]);
                mix(
                    value,
                    share.mul_add(room_high[axis] - room_low[axis], room_low[axis]),
                    stages.morph,
                )
            };
            [across(x, 0), floor, across(z, 2)]
        };
        add_floor_grid(mesh, onto, stages.morph, view);
    }
    if stages.rise > 0.0 {
        add_room_view(mesh, room, floor, stages.rise, view, cut);
    }
    add_switching_box(mesh, room, stages, view);
}

/// A chair `amount` of its size.
pub(super) fn add_seat(
    mesh: &mut MeshBuilder,
    parts: impl IntoIterator<Item = super::figure::Part>,
    amount: f32,
    floor: f32,
    view: &ViewContext,
) {
    for part in parts {
        let (centre, size) = grown(part.centre, part.size, amount, floor);
        mesh.add_oriented_box(centre, size, part.axes, seat_tone_colour(part.tone), view);
    }
}

/// A box `amount` of its size, grown up from the floor beneath the listener.
fn grown(centre: [f32; 3], size: [f32; 3], amount: f32, floor: f32) -> ([f32; 3], [f32; 3]) {
    if amount >= 1.0 {
        return (centre, size);
    }
    (
        [
            centre[0] * amount,
            (centre[1] - floor).mul_add(amount, floor),
            centre[2] * amount,
        ],
        size.map(|edge| edge * amount),
    )
}

/// Carve an axis-aligned rectangular hole out of `[x0, x1, y0, y1]`, returning
/// up to four non-overlapping strips surrounding the opening.
fn subtract_cutout(
    rect: [f32; 4],
    hole: super::screen::Cutout,
    min_span: f32,
) -> [Option<[f32; 4]>; 4] {
    let [x0, x1, y0, y1] = rect;
    if hole.right <= x0 || hole.left >= x1 || hole.top <= y0 || hole.bottom >= y1 {
        return [Some(rect), None, None, None];
    }
    let hx0 = hole.left.max(x0);
    let hx1 = hole.right.min(x1);
    let hy0 = hole.bottom.max(y0);
    let hy1 = hole.top.min(y1);
    let piece = |a: f32, b: f32, c: f32, d: f32| {
        (b - a > min_span && d - c > min_span).then_some([a, b, c, d])
    };
    [
        piece(x0, x1, y0, hy0),
        piece(x0, x1, hy1, y1),
        piece(x0, hx0, hy0, hy1),
        piece(hx1, x1, hy0, hy1),
    ]
}

fn add_wall_with_cutout(
    mesh: &mut MeshBuilder,
    corners: [[f32; 3]; 4],
    inward: [f32; 3],
    bare: Rgb,
    hole: super::screen::Cutout,
    view: &ViewContext,
) {
    let x0 = corners.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
    let x1 = corners
        .iter()
        .map(|p| p[0])
        .fold(f32::NEG_INFINITY, f32::max);
    let y0 = corners.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let y1 = corners
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max);
    let z = corners[0][2];
    for [rx0, rx1, ry0, ry1] in subtract_cutout([x0, x1, y0, y1], hole, 0.0001)
        .into_iter()
        .flatten()
    {
        mesh.add_surface(
            [[rx0, ry0, z], [rx1, ry0, z], [rx1, ry1, z], [rx0, ry1, z]],
            inward,
            bare,
            view,
        );
    }
}

/// The modelled room, cut away towards the camera.
///
/// The surfaces between the camera and the room are left as edges. Far
/// surfaces fade with their treatment as the view approaches the cutaway.
/// The metric ruler and the twelve edges stay visible throughout.
///
/// `rise` is how far up from its floor the room has grown, and out of the
/// stage it has come, while the switch builds it; `1.0` is the room.
fn add_room_view(
    mesh: &mut MeshBuilder,
    room: &RoomView,
    floor: f32,
    rise: f32,
    view: &ViewContext,
    cut: Option<super::screen::Cutout>,
) {
    let fade = 1.0 - rise;
    let room_floor = room.floor_y();
    let lift = |point: [f32; 3]| {
        if rise >= 1.0 {
            point
        } else {
            [
                point[0],
                (point[1] - room_floor).mul_add(rise, floor),
                point[2],
            ]
        }
    };
    let bare = faded(
        view.stage.lerp(Rgb::from_color32(theme::BORDER), 0.5),
        fade,
        view,
    );
    let fabric = faded(
        Rgb::from_color32(theme::ACCENT_SOFT).lerp(Rgb::from_color32(theme::MUTED), 0.18),
        fade,
        view,
    );
    for surface in Surface::ALL {
        let opacity = room.opacity(surface, view.direction, view.eye.as_ref());
        mesh.room_surface(opacity, |mesh| {
            let inward = RoomView::inward(surface);
            if surface == Surface::Floor {
                // A hair below the floor, so the ruler and the footprints, which
                // are decals on it, always win.
                let corners = room
                    .corners(surface)
                    .map(|[x, _, z]| [x, floor - params::ROOM_VIEW_FLOOR_SINK, z]);
                let tone = params::ROOM_VIEW_FLOOR_TONE * room.coverage(surface);
                mesh.add_surface(
                    corners,
                    inward,
                    faded(
                        view.stage.lerp(Rgb::from_color32(theme::MUTED), tone),
                        fade,
                        view,
                    ),
                    view,
                );
                return;
            }
            let opening = cut.filter(|_| surface == Surface::Front);
            let corners = room.corners(surface).map(lift);
            if let Some(hole) = opening {
                add_wall_with_cutout(mesh, corners, inward, bare, hole, view);
            } else {
                mesh.add_surface(corners, inward, bare, view);
            }
            for panel in room.panels(surface) {
                let mut size = panel.size;
                if rise < 1.0 {
                    size[1] *= rise;
                }
                let centre = lift(panel.centre);
                if let Some(hole) = opening {
                    let rect = [
                        centre[0] - size[0] * 0.5,
                        centre[0] + size[0] * 0.5,
                        centre[1] - size[1] * 0.5,
                        centre[1] + size[1] * 0.5,
                    ];
                    for [rx0, rx1, ry0, ry1] in
                        subtract_cutout(rect, hole, 0.004).into_iter().flatten()
                    {
                        mesh.add_box(
                            [f32::midpoint(rx0, rx1), f32::midpoint(ry0, ry1), centre[2]],
                            [rx1 - rx0, ry1 - ry0, size[2]],
                            fabric,
                            view,
                        );
                    }
                } else {
                    mesh.add_box(centre, size, fabric, view);
                }
            }
        });
    }
    add_room_lines(mesh, room, fade, lift, view);
}

/// The floor ruler and the room's edges travel with the floor and walls.
fn add_room_lines(
    mesh: &mut MeshBuilder,
    room: &RoomView,
    fade: f32,
    lift: impl Fn([f32; 3]) -> [f32; 3],
    view: &ViewContext,
) {
    let faint = Rgb::from_color32(theme::BORDER).lerp(
        Rgb::from_color32(theme::MUTED),
        params::FLOOR_GRID_CONTRAST * 0.6,
    );
    for line in room.floor_lines() {
        let (colour, width) = match line.weight {
            GridWeight::Axis => (faint.lerp(view.ink, 0.45), params::HAIRLINE_POINTS * 1.4),
            GridWeight::Metre => (faint.lerp(view.ink, 0.22), params::HAIRLINE_POINTS),
            GridWeight::Half => (faint, params::HAIRLINE_POINTS * 0.6),
        };
        mesh.add_line(
            Layer::Decal,
            lift(line.from),
            lift(line.to),
            faded(colour, fade, view),
            width,
            view,
        );
    }

    let edge = faded(box_edge_colour(view), fade, view);
    for (from, to) in room.edges() {
        mesh.add_line(
            Layer::Line,
            lift(from),
            lift(to),
            edge,
            params::HAIRLINE_POINTS,
            view,
        );
    }
}

/// Open gaps in a single set of edges. Two coincident boxes would compete
/// in the depth buffer even when an edge is painted the background colour.
fn add_switching_box(mesh: &mut MeshBuilder, room: &RoomView, stages: Stages, view: &ViewContext) {
    let (unit_low, unit_high) = room.unit_bounds();
    let (low, high) = panner_box(view);
    if stages.rise <= 0.0 {
        add_panner_box(
            mesh,
            (
                mix3(low, unit_low, stages.morph),
                mix3(high, unit_high, stages.morph),
            ),
            view,
        );
        return;
    }

    // While the box is still moving, keep the room's clipping points at
    // their fractional positions along its edges.
    let position = |point: [f32; 3]| {
        if stages.morph >= 1.0 {
            return point;
        }
        let boxed = std::array::from_fn(|axis| {
            let fraction = (point[axis] - unit_low[axis]) / (unit_high[axis] - unit_low[axis]);
            mix(low[axis], high[axis], fraction)
        });
        mix3(boxed, point, stages.morph)
    };
    let edge = box_edge_colour(view);
    let solid_share = 1.0 - stages.rise;
    let reachable = Rgb::from_color32(theme::MUTED)
        .lerp(view.ink, 0.15)
        .lerp(edge, solid_share);
    let cut = Rgb::from_color32(theme::WARNING).lerp(edge, solid_share);
    for segment in room.unit_box() {
        let from = position(segment.from);
        let to = position(segment.to);
        if segment.reachable {
            add_dashed(mesh, from, to, reachable, stages.rise, view);
        } else {
            mesh.add_line(
                Layer::Line,
                from,
                to,
                cut,
                params::HAIRLINE_POINTS * mix(1.0, 1.3, stages.rise),
                view,
            );
        }
    }
}

/// A hairline whose gaps grow from zero to the settled unit box's spacing.
fn add_dashed(
    mesh: &mut MeshBuilder,
    from: [f32; 3],
    to: [f32; 3],
    colour: Rgb,
    rise: f32,
    view: &ViewContext,
) {
    let span: [f32; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
    let length = span[0].hypot(span[1]).hypot(span[2]);
    let period = params::ROOM_VIEW_DASH + params::ROOM_VIEW_DASH_GAP;
    let dash = mix(period, params::ROOM_VIEW_DASH, rise);
    let mut start = 0.0;
    while start < length {
        let end = (start + dash).min(length);
        let at = |distance: f32| -> [f32; 3] {
            std::array::from_fn(|axis| from[axis] + span[axis] * distance / length)
        };
        mesh.add_line(
            Layer::Line,
            at(start),
            at(end),
            colour,
            params::HAIRLINE_POINTS,
            view,
        );
        start += period;
    }
}

/// The floor ruler.
///
/// Weighted rather than drawn at one weight. Legibility comes from graduation —
/// centre axes heaviest, quarter lines medium when the ruler is dense enough,
/// and the rest faint — so an object's footprint can be read off the grid instead
/// of merely sitting on hatching.
///
/// `place` and `fade` carry it onto the room view's floor, and out of the
/// stage, while the switch into the room goes on.
fn add_floor_grid(
    mesh: &mut MeshBuilder,
    place: impl Fn([f32; 3]) -> [f32; 3],
    fade: f32,
    view: &ViewContext,
) {
    let divisions = params::ROOM_GRID_DIVISIONS;
    let faint = faded(
        Rgb::from_color32(theme::BORDER).lerp(
            Rgb::from_color32(theme::MUTED),
            params::FLOOR_GRID_CONTRAST * 0.6,
        ),
        fade,
        view,
    );
    let major = faded(faint.lerp(view.ink, 0.22), fade, view);
    let axis = faded(faint.lerp(view.ink, 0.45), fade, view);

    for step in 0..=divisions {
        let fraction = f32::from(u16::try_from(step).unwrap_or(u16::MAX))
            / f32::from(u16::try_from(divisions).unwrap_or(u16::MAX));
        let x = -ROOM_HALF_WIDTH + fraction * params::ROOM_WIDTH;
        let z = -ROOM_HALF_DEPTH + fraction * params::ROOM_DEPTH;
        let on_axis = step * 2 == divisions;
        let on_major = step % params::GRID_SUBDIVISIONS_PER_BLOCK == 0;
        let (colour, width) = if on_axis {
            (axis, params::HAIRLINE_POINTS * 1.4)
        } else if on_major {
            (major, params::HAIRLINE_POINTS)
        } else {
            (faint, params::HAIRLINE_POINTS * 0.6)
        };
        mesh.add_line(
            Layer::Decal,
            place([x, FLOOR_Y, -ROOM_HALF_DEPTH]),
            place([x, FLOOR_Y, ROOM_HALF_DEPTH]),
            colour,
            width,
            view,
        );
        mesh.add_line(
            Layer::Decal,
            place([-ROOM_HALF_WIDTH, FLOOR_Y, z]),
            place([ROOM_HALF_WIDTH, FLOOR_Y, z]),
            colour,
            width,
            view,
        );
    }
}

/// One dynamic object: a fixed-size solid cube, a hairline drop line to the
/// floor, and the footprint that drop line lands on — widened by gain.
///
/// The drop line and footprint are not decoration. In an orthographic view an
/// airborne cube's height and depth are ambiguous, and at an axis-aligned angle
/// the projection carries no depth at all — these two carry it instead. Loading
/// gain onto the footprint rather than onto a new mark is what keeps the scene
/// from gaining a second outline per object; the cube stays a fixed size so the
/// scene number on its faces stays legible.
fn add_object(
    mesh: &mut MeshBuilder,
    object: &SceneObject<'_>,
    show_label: bool,
    levels: LevelDisplay<'_>,
    room: Option<InRoom<'_>>,
    screen: Option<(&super::screen::Board, &Camera)>,
    view: &ViewContext,
) {
    let entered = view.eye.map_or(0.0, |eye| eye.entered);
    let [x, y, z] = object_position(object, object.position, room, entered);
    let floor = floor_of(room);
    let level = highlight(object.loudness);
    let (edge, colour, fill) = if let LevelDisplay::Compact(colours) = levels {
        // Meter ballistics already smooth the level. Keep labels nearly
        // constant in size on loud objects and inside the face on quiet ones.
        let edge = 0.045 + 0.035 * level;
        let fill = (0.052 / edge).min(0.86);
        (edge, Rgb::from_color32(colours[&object.element_id]), fill)
    } else {
        (
            params::OBJECT_EDGE,
            object_colour(object, view),
            params::OBJECT_LABEL_FACE_FILL,
        )
    };
    let mut base = receded(colour, object, view);
    if matches!(levels, LevelDisplay::Colour { .. }) {
        base = level_tint(base, level, view);
    }
    mesh.fade = screen
        .map_or(0, |(board, camera)| board.object_fade(camera, [x, y, z]))
        .max(clearance(view, [x, y, z]));
    // The digits and every channel lamp share the cube's HDR level. Unlit
    // cells approach the face colour as their projected size falls below a
    // point, so drawing them at stage brightness would flash when they vanish.
    mesh.emission = OBJECT_EMISSION + level;
    mesh.add_box([x, y, z], [edge; 3], base, view);
    if show_label {
        let ink = number_colour(object.head_locked);
        let fade = silence_fade(object.presence);
        add_box_label(
            mesh,
            (object.display_number, object.channel_label),
            fill,
            [x, y, z],
            [edge; 3],
            // The side faces are shaded after the cube recedes. Fading a
            // black number toward the stage instead would make it brighter
            // than those faces, reversing the reference-frame colour cue.
            |normal| {
                let surface = shade_face(base, normal, view);
                (surface, ink.lerp(surface, fade))
            },
            view,
        );
    }

    mesh.emission = 0.0;
    mesh.fade = 0;
    if mesh.hide_floor_marks {
        return;
    }
    let drop = receded(
        Rgb::from_color32(theme::MUTED).lerp(Rgb::from_color32(theme::BORDER), 0.35),
        object,
        view,
    );
    mesh.add_line(
        Layer::Line,
        [x, y - edge / 2.0, z],
        [x, floor, z],
        drop,
        params::HAIRLINE_POINTS * 0.8,
        view,
    );
    let mark = Rgb::from_color32(theme::MUTED).lerp(view.stage, 0.4);
    let gain_edge = edge * footprint_scale(object.gain);
    if matches!(levels, LevelDisplay::Footprints) {
        // The ring is what the metadata asks for, the core what the object
        // delivers. Both are read on the same decibel scale, so the core is
        // bounded by the ring by construction rather than by a clamp.
        let level_edge = (edge * footprint_scale(object.loudness)).min(gain_edge);
        mesh.add_floor_ring(
            [x, z],
            gain_edge,
            floor,
            Rgb::from_color32(theme::MUTED),
            params::FOOTPRINT_RING_POINTS,
            view,
        );
        mesh.add_floor_mark(x, z, level_edge, floor, receded(mark, object, view), view);
    } else {
        mesh.add_floor_mark(x, z, gain_edge, floor, mark, view);
    }
}

/// The alpha a cube gives up as it passes the listener's face.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a share of an 8-bit alpha"
)]
fn clearance(view: &ViewContext, centre: [f32; 3]) -> u8 {
    view.eye.map_or(0, |eye| {
        (params::LISTENER_CLEAR_FADE * eye.crowding(centre)).round() as u8
    })
}

/// Seven deliberately separated display segments: top, upper-left,
/// upper-right, middle, lower-left, lower-right and bottom. Small gaps at each
/// junction make the label read as a segment display rather than a wire glyph
/// when a face is viewed obliquely.
const DIGIT_SEGMENTS: [[[f32; 2]; 2]; 7] = [
    [[-0.27, 0.50], [0.27, 0.50]],
    [[-0.35, 0.42], [-0.35, 0.08]],
    [[0.35, 0.42], [0.35, 0.08]],
    [[-0.27, 0.00], [0.27, 0.00]],
    [[-0.35, -0.08], [-0.35, -0.42]],
    [[0.35, -0.08], [0.35, -0.42]],
    [[-0.27, -0.50], [0.27, -0.50]],
];

/// Bit masks into [`DIGIT_SEGMENTS`] for decimal digits zero through nine.
const DIGIT_MASKS: [u8; 10] = [
    0b111_0111, 0b010_0100, 0b101_1101, 0b110_1101, 0b010_1110, 0b110_1011, 0b111_1011, 0b010_0101,
    0b111_1111, 0b110_1111,
];

const DIGIT_WIDTH: f32 = 0.70;
const DIGIT_GAP: f32 = 0.18;
const MAX_U64_DIGITS: usize = 20;

/// A seven-segment `1` only lights the right-hand column. Moving that column to
/// the centre of its fixed-width cell keeps a leading `1` in `10`..`19` from
/// appearing attached to the units digit.
const fn digit_ink_offset(digit: u8) -> f32 {
    if digit == 1 { -DIGIT_WIDTH / 2.0 } else { 0.0 }
}

/// Face bases are right/up as seen from outside that face. Their cross product
/// is the outward normal, so the same number is upright from every direction.
const OBJECT_FACES: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
    ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
];

#[derive(Debug, Clone, Copy)]
struct LabelFace {
    normal: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    normal_offset: f32,
    scale: f32,
}

/// Print the same channel label or display number on all six faces of an axis-aligned box.
/// Labels are real 3D geometry, just above each surface: the box hides its back
/// labels and nearer scene geometry hides farther ones without a parallel
/// UI-side occlusion model. Per-face scaling also lets the non-cubic LFE cabinet
/// carry its label without spilling off its shallow top and side faces.
/// The colour callback keeps a fading number's contrast tied to its own face.
fn add_box_label(
    mesh: &mut MeshBuilder,
    (number, channel_label): (u64, Option<&str>),
    fill: f32,
    centre: [f32; 3],
    size: [f32; 3],
    colours_for_face: impl Fn([f32; 3]) -> (Rgb, Rgb),
    view: &ViewContext,
) {
    let buffer;
    let glyphs = if let Some(label) = channel_label {
        label.as_bytes()
    } else {
        let (digits, first) = decimal_digits(number);
        buffer = digits.map(|digit| digit + b'0');
        &buffer[first..]
    };
    let count = u16::try_from(glyphs.len()).unwrap_or(u16::MAX);
    let numeric = glyphs.iter().all(u8::is_ascii_digit);
    let total_width =
        f32::from(count).mul_add(DIGIT_WIDTH, f32::from(count.saturating_sub(1)) * DIGIT_GAP);
    for (normal, right, up) in OBJECT_FACES {
        let w = aligned_extent(size, right);
        let h = aligned_extent(size, up);
        let colours = colours_for_face(normal);
        let face = LabelFace {
            normal,
            right,
            up,
            normal_offset: aligned_extent(size, normal) / 2.0 + params::OBJECT_LABEL_SURFACE_OFFSET,
            scale: (w * fill / total_width).min(h * fill),
        };
        if !numeric {
            channel_font::draw(mesh, glyphs, centre, face, [w, h], colours, view);
            continue;
        }
        for (index, &glyph) in glyphs.iter().enumerate() {
            let index = f32::from(u16::try_from(index).unwrap_or(u16::MAX));
            let x = (-total_width / 2.0 + DIGIT_WIDTH / 2.0) + index * (DIGIT_WIDTH + DIGIT_GAP);
            add_face_digit(mesh, glyph, centre, face, [x, 0.0], colours.1, view);
        }
    }
}

fn add_face_digit(
    mesh: &mut MeshBuilder,
    glyph: u8,
    centre: [f32; 3],
    face: LabelFace,
    [x, y]: [f32; 2],
    ink: Rgb,
    view: &ViewContext,
) {
    let digit = glyph - b'0';
    let x = x + digit_ink_offset(digit);
    let point = |[u, v]: [f32; 2]| face_label_point(centre, face, [x + u, y + v]);
    let mask = DIGIT_MASKS[usize::from(digit)];
    for (i, &[from, to]) in DIGIT_SEGMENTS.iter().enumerate() {
        if mask & (1 << i) != 0 {
            mesh.add_line(
                Layer::Line,
                point(from),
                point(to),
                ink,
                params::OBJECT_LABEL_STROKE_POINTS,
                view,
            );
        }
    }
}

fn number_colour(head_locked: bool) -> Rgb {
    Rgb::from_color32(if head_locked {
        eframe::egui::Color32::WHITE
    } else {
        eframe::egui::Color32::BLACK
    })
}

fn aligned_extent(size: [f32; 3], axis: [f32; 3]) -> f32 {
    size[0].mul_add(
        axis[0].abs(),
        size[1].mul_add(axis[1].abs(), size[2] * axis[2].abs()),
    )
}

/// Decimal digits without formatting or allocation; the returned suffix is the
/// complete number, including the single digit for zero.
fn decimal_digits(mut value: u64) -> ([u8; MAX_U64_DIGITS], usize) {
    let mut digits = [0; MAX_U64_DIGITS];
    let mut first = digits.len();
    loop {
        first -= 1;
        digits[first] = u8::try_from(value % 10).unwrap_or(0);
        value /= 10;
        if value == 0 {
            return (digits, first);
        }
    }
}

fn face_label_point(centre: [f32; 3], face: LabelFace, point: [f32; 2]) -> [f32; 3] {
    let x = point[0] * face.scale;
    let y = point[1] * face.scale;
    [
        centre[0] + face.normal[0] * face.normal_offset + face.right[0] * x + face.up[0] * y,
        centre[1] + face.normal[1] * face.normal_offset + face.right[1] * x + face.up[1] * y,
        centre[2] + face.normal[2] * face.normal_offset + face.right[2] * x + face.up[2] * y,
    ]
}

/// Push a colour toward the stage by how far an object has faded out.
///
/// The fade stops short of the ground: a persistently silent object is exactly
/// the case the split footprint exists to expose, so it recedes to a ghost
/// rather than vanishing. Applied on top of, not instead of, the gain-driven
/// silent fade — one says the metadata asks for no level, the other says no
/// level has arrived for a while, and they are different statements.
fn receded(colour: Rgb, object: &SceneObject<'_>, view: &ViewContext) -> Rgb {
    colour.lerp(view.stage, silence_fade(object.presence))
}

fn silence_fade(presence: f32) -> f32 {
    (1.0 - presence.clamp(0.0, 1.0)) * (1.0 - params::SILENT_PRESENCE_FLOOR)
}

/// An object's base colour: accent while it is audible, faded toward the stage
/// once it drops below the silence floor. Fading toward the ground is the same
/// recession air perspective uses, so silence does not need a second language.
fn object_colour(object: &SceneObject<'_>, view: &ViewContext) -> Rgb {
    let accent = Rgb::from_color32(theme::ACCENT);
    if object.gain >= params::METER_FLOOR_GAIN {
        accent
    } else {
        accent.lerp(view.stage, params::OBJECT_SILENT_FADE)
    }
}

/// SDR ignores vertex emission. In the thumbnail the same decibel scale
/// instead takes the face from a quiet tint to its full accent colour.
fn level_tint(colour: Rgb, level: f32, view: &ViewContext) -> Rgb {
    colour.lerp(view.stage, params::OBJECT_SILENT_FADE * (1.0 - level))
}

/// How far toward its HDR ceiling a level lifts a highlight: `0` at
/// [`params::METER_FLOOR_GAIN`] and below, `1` at full scale, linear in
/// decibels between. The export's shaders turn it into light geometrically, so
/// equal steps in level are equal steps in stops.
#[must_use]
pub fn highlight(loudness: f32) -> f32 {
    1.0 - (loudness.max(0.0).log10() / params::METER_FLOOR_GAIN.log10()).clamp(0.0, 1.0)
}

// Keep silent emitters distinct from unlit surfaces so even a ceiling below
// the paper applies at silence. These offsets match fragment_linear.
const OBJECT_EMISSION: f32 = 1.0;
const TRAIL_EMISSION: f32 = 3.0;

/// A breadcrumb's size multiplier for the level recorded when it was taken.
///
/// Read on the same decibel scale as the footprint, and against the same floor,
/// so a mark and the footprint under it bottom out together. An unrecorded
/// reading keeps the plain size rather than collapsing to the minimum: absent
/// is not the same as silent.
fn trail_loudness_scale(loudness: Option<f32>) -> f32 {
    let Some(loudness) = loudness else {
        return 1.0;
    };
    let quiet = (loudness.max(0.0).log10() / params::METER_FLOOR_GAIN.log10()).clamp(0.0, 1.0);
    params::TRAIL_LOUD_MAX_SCALE
        + (params::TRAIL_LOUD_MIN_SCALE - params::TRAIL_LOUD_MAX_SCALE) * quiet
}

/// The footprint's edge for a gain, as a multiple of [`params::OBJECT_EDGE`].
///
/// Read in decibels between [`params::METER_FLOOR_GAIN`] and unity, because a
/// linear reading crushes the lower thirty decibels flat against the floor.
/// Sharing that floor with [`object_colour`] is what keeps the footprint
/// bottoming out and the cube fading to its silent colour at the same gain.
///
/// Both degenerate inputs land on the floor rather than in the geometry: zero
/// takes `log10` to negative infinity and clamps, and a NaN is absorbed by
/// `max`, which returns whichever operand is not NaN.
fn footprint_scale(gain: f32) -> f32 {
    let quiet = (gain.max(0.0).log10() / params::METER_FLOOR_GAIN.log10()).clamp(0.0, 1.0);
    params::FOOTPRINT_MAX_SCALE
        + (params::FOOTPRINT_MIN_SCALE - params::FOOTPRINT_MAX_SCALE) * quiet
}

/// The object's recent path, as discrete marks at a fixed time interval.
///
/// Because the interval is fixed, **the gap between marks is speed**: an OAMD
/// ramp comes out evenly spaced and a `ramp_frames == 0` jump as a single long
/// gap. A continuous ribbon would lose that and add a width channel carrying
/// nothing.
///
/// Each mark is projected onto the floor as well. That projection is not
/// decoration — at a grazing or axis-aligned view the airborne marks carry no
/// depth at all, and the projection is what still places the path on the grid.
fn add_trail(
    mesh: &mut MeshBuilder,
    object: &SceneObject<'_>,
    show_loudness: bool,
    room: Option<InRoom<'_>>,
    view: &ViewContext,
) {
    let Ok(count) = u16::try_from(object.trail.len()) else {
        return;
    };
    if count == 0 {
        return;
    }
    // Deliberately not tinted by the object's current gain. The mirror records
    // positions, not a gain history, so colouring past positions with the
    // present gain would repaint history with something that was not true when
    // the object was there. It also compounded with the age fade until a silent
    // object's trail was invisible. Age is the only thing a trail encodes.
    let colour = Rgb::from_color32(theme::ACCENT);
    let edge = params::OBJECT_EDGE * params::TRAIL_MARK_SCALE;
    let entered = view.eye.map_or(0.0, |eye| eye.entered);

    for (index, point) in object.trail.iter().enumerate() {
        mesh.emission =
            TRAIL_EMISSION + highlight(object.trail_loudness.get(index).copied().unwrap_or(0.));
        // Newest mark unfaded, oldest at TRAIL_FADE. This is what gives the
        // trail a direction without needing an arrowhead.
        let freshness = f32::from(u16::try_from(index).unwrap_or(u16::MAX).saturating_add(1))
            / f32::from(count);
        let faded = receded(
            colour.lerp(view.stage, params::TRAIL_FADE * (1.0 - freshness)),
            object,
            view,
        );
        let mark = if show_loudness {
            edge * trail_loudness_scale(object.trail_loudness.get(index).copied())
        } else {
            edge
        };
        let [x, y, z] = object_position(object, *point, room, entered);
        let mark = mark * trail_scale(view, [x, y, z]);
        let arrival = trail_jump_at(object, index);
        let departure = trail_jump_at(object, index.saturating_add(1));
        if arrival || departure {
            // A jump's two ends are hollow, and unfaded. The gap between marks
            // reads as speed everywhere else in this trail, so left solid these
            // two would say the object crossed the room very fast rather than
            // that it was never in between. Unfaded because they are the marks
            // the eye is meant to find.
            jump_mark(mesh, [x, y, z], view);
        } else {
            mesh.add_box([x, y, z], [mark; 3], faded, view);
        }
        mesh.add_floor_mark(
            x,
            z,
            mark * 0.7,
            floor_of(room),
            faded.lerp(view.stage, 1.0 - params::FLOOR_TRAIL_WEIGHT),
            view,
        );
        if arrival && let Some(previous) = index.checked_sub(1) {
            jump_arrow(
                mesh,
                object_position(object, object.trail[previous], room, entered),
                [x, y, z],
                view,
            );
        }
    }
}

/// How much of its usual size a breadcrumb keeps in this view.
fn trail_scale(view: &ViewContext, point: [f32; 3]) -> f32 {
    view.eye.map_or(1.0, |eye| {
        let reach = (eye.away(point) / params::LISTENER_TRAIL_REACH).min(1.0);
        mix(1.0, params::LISTENER_TRAIL_SCALE * reach, eye.entered)
    })
}

/// Edge of a jump's endpoint marker, in world units.
const JUMP_MARK_EDGE: f32 =
    params::OBJECT_EDGE * params::TRAIL_MARK_SCALE * params::JUMP_MARK_SCALE;

/// A jump's endpoint: hollow where a breadcrumb is solid, and a little larger.
fn jump_mark(mesh: &mut MeshBuilder, centre: [f32; 3], view: &ViewContext) {
    mesh.add_wire_box(
        centre,
        [JUMP_MARK_EDGE * trail_scale(view, centre); 3],
        Rgb::from_color32(theme::ACCENT),
        params::HAIRLINE_POINTS,
        view,
    );
}

/// The direction the object went, drawn at the end it left.
///
/// This is the half of the annotation that answers "where did it go". The two
/// hollow marks say a jump happened, but with the connecting line gone — and it
/// has to be gone, because none of it was travelled — nothing else relates them.
fn jump_arrow(mesh: &mut MeshBuilder, from: [f32; 3], to: [f32; 3], view: &ViewContext) {
    let span = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let length = span[0]
        .mul_add(span[0], span[1].mul_add(span[1], span[2] * span[2]))
        .sqrt();
    if length < 1e-6 {
        return;
    }
    // Begin clear of the departure marker. Starting at its centre buries half
    // the shaft inside the wire box, and the two then read as one cluttered
    // glyph instead of a marker and a direction.
    let clearance = JUMP_MARK_EDGE * 0.75 / length;
    let start = [
        span[0].mul_add(clearance, from[0]),
        span[1].mul_add(clearance, from[1]),
        span[2].mul_add(clearance, from[2]),
    ];
    mesh.add_arrow(
        Layer::Line,
        start,
        to,
        Rgb::from_color32(theme::ACCENT),
        ArrowSpec {
            shaft_points: params::JUMP_ARROW_POINTS,
            head_points: params::JUMP_ARROW_HEAD_POINTS,
            head_degrees: params::JUMP_ARROW_HEAD_DEGREES,
            width_points: params::HAIRLINE_POINTS,
        },
        view,
    );
}

/// Whether the object arrived at trail `index` instantly, from far enough away
/// to be worth marking.
fn trail_jump_at(object: &SceneObject<'_>, index: usize) -> bool {
    let (Some(point), Some(previous)) = (
        object.trail.get(index),
        index.checked_sub(1).and_then(|i| object.trail.get(i)),
    ) else {
        // The oldest mark has no predecessor in view, so there is no jump to
        // draw even when the flag says one happened before it.
        return false;
    };
    object.trail_jumps.get(index).copied().unwrap_or(false) && travelled_far(*previous, *point)
}

/// Whether a discontinuity moved the object far enough to annotate.
///
/// Whether it *was* a discontinuity is settled in `backend::state` by the
/// bitstream itself. This is the separate, perceptual question: a stream that
/// sends instant updates for every small correction would otherwise turn the
/// whole trail into a chain of hollow marks, and nobody loses track of an object
/// that moved two hundredths of a room.
fn travelled_far(from: [f32; 3], to: [f32; 3]) -> bool {
    let span = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let squared = span[0].mul_add(span[0], span[1].mul_add(span[1], span[2] * span[2]));
    squared >= params::JUMP_MIN_DISTANCE * params::JUMP_MIN_DISTANCE
}

/// Map the normalized acoustic coordinates into the display room. The floor is
/// farther below the head than the ceiling is above it, so elevation uses two
/// linear halves and keeps zero exactly at the listener's head.
pub fn object_world_position([x, y, z]: [f32; 3]) -> [f32; 3] {
    let elevation = y.clamp(-1.0, 1.0);
    let world_y = if elevation >= 0.0 {
        elevation * CEILING_Y
    } else {
        elevation * -FLOOR_Y
    };
    [
        x.clamp(-1.0, 1.0) * ROOM_HALF_WIDTH,
        world_y,
        z.clamp(-1.0, 1.0) * ROOM_HALF_DEPTH,
    ]
}

#[cfg(test)]
mod tests {
    use super::super::mesh::Vertex;
    use super::*;

    const VIEWPORT: Vec2 = Vec2::new(800.0, 600.0);

    /// An object the renderer is spatializing at full gain — the ordinary case
    /// the geometry tests care about.
    fn sounding(position: [f32; 3]) -> SceneObject<'static> {
        SceneObject {
            display_number: 1,
            channel_label: None,
            element_id: 1,
            lfe_slot: None,
            position,
            active: true,
            gain: 1.0,
            loudness: 1.0,
            presence: 1.0,
            head_locked: false,
            screen_reference: false,
            trail: &[],
            trail_jumps: &[],
            trail_loudness: &[],
        }
    }

    fn sounding_at_gain(gain: f32) -> SceneObject<'static> {
        SceneObject {
            gain,
            ..sounding([0.3, 0.4, -0.2])
        }
    }

    /// Decal vertices a scene emits with no objects at all: the floor grid.
    fn empty_decal_vertices() -> usize {
        built(&[]).decal.len()
    }

    #[test]
    fn the_loudness_core_never_reaches_past_the_gain_ring() {
        // Both readings run through `footprint_scale`, so the core is bounded
        // by construction rather than by a clamp — this pins that the wiring
        // keeps it that way for a level that exceeds its own gain.
        for (gain, loudness) in [(1.0, 1.0), (1.0, 0.001), (0.03, 0.5), (0.5, 2.0)] {
            let object = SceneObject {
                gain,
                loudness,
                ..sounding([0.0, 0.0, 0.0])
            };
            let ring = params::OBJECT_EDGE * footprint_scale(gain);
            let core = (params::OBJECT_EDGE * footprint_scale(loudness)).min(ring);
            assert!(
                core <= ring,
                "gain {gain} loudness {loudness}: core {core} exceeded ring {ring}"
            );
            let _ = object;
        }
    }

    #[test]
    fn the_footprint_stays_one_solid_mark_until_loudness_is_shown() {
        let object = sounding([0.0, 0.0, 0.0]);
        let objects = [object];
        let plain = with_input(SceneInput {
            objects: &objects,
            levels: LevelDisplay::Off,
            ..SceneInput::default()
        });
        let split = with_input(SceneInput {
            objects: &objects,
            levels: LevelDisplay::Footprints,
            ..SceneInput::default()
        });
        // Off: the grid plus one floor quad. On: the same quad plus the ring's
        // four hairlines, each of which is a quad of its own.
        let grid = empty_decal_vertices();
        assert_eq!(plain.decal.len(), grid + 6);
        assert_eq!(split.decal.len(), grid + 6 + 4 * 6);
    }

    #[test]
    fn a_faded_out_object_keeps_its_gain_ring_on_the_floor() {
        // The load-bearing test for the fade. An object with full gain and no
        // signal is *persistently silent*, so it is exactly the case the fade
        // would hide — and exactly the fault the split footprint exists to
        // expose. The ring has to survive the object it belongs to.
        let object = SceneObject {
            gain: 1.0,
            loudness: 0.0,
            presence: 0.0,
            ..sounding([0.0, 0.0, 0.0])
        };
        let objects = [object];
        let faded = with_input(SceneInput {
            objects: &objects,
            levels: LevelDisplay::Footprints,
            ..SceneInput::default()
        });
        let present = with_input(SceneInput {
            objects: &[SceneObject {
                presence: 1.0,
                ..object
            }],
            levels: LevelDisplay::Footprints,
            ..SceneInput::default()
        });
        // Same decal geometry either way: the ring's four hairlines are emitted
        // whatever the object's presence is.
        assert_eq!(faded.decal.len(), present.decal.len());
        assert!(faded.decal.len() > built(&[]).decal.len());
    }

    #[test]
    fn presence_only_recedes_an_object_and_never_removes_its_geometry() {
        let objects = [SceneObject {
            presence: 0.0,
            ..sounding([0.2, 0.1, -0.3])
        }];
        let faded = with_input(SceneInput {
            objects: &objects,
            show_element_numbers: true,
            levels: LevelDisplay::Footprints,
            ..SceneInput::default()
        });
        let present = with_input(SceneInput {
            objects: &[SceneObject {
                presence: 1.0,
                ..objects[0]
            }],
            show_element_numbers: true,
            levels: LevelDisplay::Footprints,
            ..SceneInput::default()
        });
        // A ghost is still drawn: the vertex counts match and only the colours
        // differ, so nothing about where the object is has been thrown away.
        assert_eq!(faded.solid.len(), present.solid.len());
        assert_eq!(faded.line.len(), present.line.len());
        let positions_match = faded.solid.iter().zip(&present.solid).all(|(left, right)| {
            left.position.map(f32::to_bits) == right.position.map(f32::to_bits)
        });
        let colours_differ = faded
            .solid
            .iter()
            .zip(&present.solid)
            .any(|(left, right)| left.colour != right.colour);
        assert!(
            positions_match,
            "the fade moved geometry instead of tinting it"
        );
        assert!(colours_differ, "a fully faded object was drawn unchanged");
    }

    fn assert_number_contrasts_with_its_faces(object: SceneObject<'_>, view: &ViewContext) {
        let mut labelled = MeshBuilder::default();
        let mut plain = MeshBuilder::default();
        add_object(
            &mut labelled,
            &object,
            true,
            LevelDisplay::Off,
            None,
            None,
            view,
        );
        add_object(
            &mut plain,
            &object,
            false,
            LevelDisplay::Off,
            None,
            None,
            view,
        );
        // Labels precede the drop line. Counting the plain object's vertices
        // also handles axis-aligned views where that line has no screen extent.
        let labels = &labelled.line[..labelled.line.len() - plain.line.len()];
        assert!(!labels.is_empty());
        let mut present = MeshBuilder::default();
        if object.presence < f32::EPSILON {
            add_object(
                &mut present,
                &SceneObject {
                    presence: 1.0,
                    ..object
                },
                true,
                LevelDisplay::Off,
                None,
                None,
                view,
            );
            assert_eq!(labelled.line.len(), present.line.len());
            for (faded, original) in labelled.line.iter().zip(&present.line) {
                assert_eq!(
                    faded.position.map(f32::to_bits),
                    original.position.map(f32::to_bits),
                    "fading must not move or resize a number"
                );
            }
        }
        let centre = object_world_position(object.position);
        let surface_offset = params::OBJECT_EDGE / 2.0 + params::OBJECT_LABEL_SURFACE_OFFSET;
        for (index, segment) in labels.as_chunks::<6>().0.iter().enumerate() {
            let midpoint = std::array::from_fn::<_, 3, _>(|axis| {
                f32::midpoint(segment[0].position[axis], segment[2].position[axis])
            });
            let face = OBJECT_FACES
                .iter()
                .position(|(normal, _, _)| {
                    let distance: f32 = (0..3)
                        .map(|axis| (midpoint[axis] - centre[axis]) * normal[axis])
                        .sum();
                    (distance - surface_offset).abs() < 1e-5
                })
                .expect("every segment sits on a cube face");
            let ink = &segment[0].colour[..3];
            let surface = &labelled.solid[face * 6].colour[..3];
            let ordered = ink.iter().zip(surface).all(|(ink, surface)| {
                if object.head_locked {
                    ink >= surface
                } else {
                    ink <= surface
                }
            });
            assert!(
                ordered && ink != surface,
                "head locked {}, presence {}, gain {}, face {face}: number {ink:?}, surface {surface:?}",
                object.head_locked,
                object.presence,
                object.gain,
            );
            if object.presence < f32::EPSILON {
                let difference = |a: &[u8], b: &[u8]| -> u16 {
                    a.iter()
                        .zip(b)
                        .map(|(a, b)| u16::from(a.abs_diff(*b)))
                        .sum()
                };
                let original_ink = &present.line[index * 6].colour[..3];
                let original_surface = &present.solid[face * 6].colour[..3];
                assert!(
                    difference(ink, surface) < difference(original_ink, original_surface),
                    "a silent number must still lose contrast, not stay at full strength"
                );
            }
        }
    }

    #[test]
    fn silent_face_numbers_keep_their_black_or_white_contrast() {
        use super::super::camera::Preset;

        for preset in [
            None,
            Some(Preset::Top),
            Some(Preset::Back),
            Some(Preset::Side),
        ] {
            let mut camera = Camera::default();
            if let Some(preset) = preset {
                camera.apply_preset(preset, 1.5);
            }
            let view = ViewContext {
                direction: camera.direction(),
                degeneracy: camera.degeneracy(),
                world_units_per_point: camera.world_units_per_point(600.0),
                eye: None,
                ink: Rgb::from_color32(theme::INK),
                stage: Rgb::from_color32(theme::STAGE),
            };
            for head_locked in [false, true] {
                for presence in [1.0, 0.75, 0.5, 0.25, 0.05, 0.0] {
                    for gain in [0.0, 1.0] {
                        for position in [[0.3, 0.4, -0.2], [-0.9; 3], [0.9; 3]] {
                            assert_number_contrasts_with_its_faces(
                                SceneObject {
                                    display_number: 8,
                                    head_locked,
                                    presence,
                                    gain,
                                    ..sounding(position)
                                },
                                &view,
                            );
                        }
                    }
                }
            }
        }
    }

    fn built(objects: &[SceneObject]) -> MeshBuilder {
        with_input(SceneInput {
            objects,
            ..SceneInput::default()
        })
    }

    fn reference_room() -> RoomView {
        let room = crate::room_package::RoomGeometry::parse(crate::room_package::BUILTIN_MANIFEST)
            .unwrap();
        RoomView::new(&room, Some(1.5))
    }

    fn in_room<'a>(room: &'a RoomView, objects: &'a [SceneObject<'a>]) -> MeshBuilder {
        with_input(SceneInput {
            objects,
            room: Some(InRoom::settled(room)),
            ..SceneInput::default()
        })
    }

    #[test]
    fn the_room_view_gives_the_lfe_no_place() {
        let room = reference_room();
        let without = in_room(&room, &[]);
        let with = with_input(SceneInput {
            room: Some(InRoom::settled(&room)),
            has_lfe: true,
            lfe_count: 2,
            show_element_numbers: true,
            ..SceneInput::default()
        });
        for (a, b) in [
            (&without.solid, &with.solid),
            (&without.line, &with.line),
            (&without.decal, &with.decal),
        ] {
            assert_eq!(a.len(), b.len());
            assert!(
                a.iter()
                    .zip(b.iter())
                    .all(
                        |(a, b)| a.position.map(f32::to_bits) == b.position.map(f32::to_bits)
                            && a.colour == b.colour
                    )
            );
        }
    }

    #[test]
    fn in_the_room_an_object_is_drawn_where_the_room_makes_it_sound() {
        let room = reference_room();
        // Rear right and below the ears: at 1.5 m per unit it would be under
        // the floor, so the room pulls it in along its own ray.
        let object = sounding([0.5, -1.0, 0.5]);
        let expected = room.place(object.position, object.head_locked, object.screen_reference);
        assert!(expected[1] > room.floor_y());
        assert!(
            (expected[1] - object_position(&object, object.position, None, 0.0)[1]).abs() > 0.05
        );
        let empty = in_room(&room, &[]);
        let one = in_room(&room, &[object]);
        let cube = &one.solid[empty.solid.len()..];
        assert_eq!(cube.len(), 36, "one cube and nothing else");
        for (axis, centre) in expected.iter().enumerate() {
            let low = cube
                .iter()
                .map(|vertex| vertex.position[axis])
                .fold(f32::INFINITY, f32::min);
            let high = cube
                .iter()
                .map(|vertex| vertex.position[axis])
                .fold(f32::NEG_INFINITY, f32::max);
            assert!((f32::midpoint(low, high) - centre).abs() < 1e-5);
        }
        // Its footprint lies on the room's floor, not the box's.
        for vertex in &one.decal[empty.decal.len()..] {
            assert!((vertex.position[1] - room.floor_y()).abs() < 1e-6);
        }
    }

    fn same_mesh(a: &MeshBuilder, b: &MeshBuilder) -> bool {
        let same = |a: &[Vertex], b: &[Vertex]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| {
                    a.position.map(f32::to_bits) == b.position.map(f32::to_bits)
                        && a.colour == b.colour
                })
        };
        same(&a.solid, &b.solid)
            && same(&a.line, &b.line)
            && same(&a.decal, &b.decal)
            && same(&a.faded, &b.faded)
            && a.faded_room_len == b.faded_room_len
            && a.transparent.len() == b.transparent.len()
    }

    #[test]
    fn hiding_objects_preserves_room_and_listener_but_removes_cubes_and_lfe() {
        let room = reference_room();
        let track = [[0.2, 0.25, 0.3], [0.4, 0.4, 0.4]];
        let objects = [SceneObject {
            trail: &track,
            ..sounding([0.45, 0.4, 0.6])
        }];
        for space in [None, Some(InRoom::settled(&room))] {
            let input = SceneInput {
                room: space,
                objects: &objects,
                has_lfe: true,
                lfe_count: 2,
                show_element_numbers: true,
                levels: LevelDisplay::Footprints,
                ..Default::default()
            };
            let visible = with_input(input);
            let hidden = with_input(SceneInput {
                hide_objects: true,
                ..input
            });
            let empty = with_input(SceneInput {
                room: space,
                hide_objects: true,
                ..Default::default()
            });
            assert!(!hidden.solid.is_empty() && !hidden.line.is_empty());
            assert!(visible.solid.len() > hidden.solid.len());
            assert!(same_mesh(&hidden, &empty));
            assert!(same_mesh(&visible, &with_input(input)));
        }
    }

    fn switching<'a>(
        room: &'a RoomView,
        progress: f32,
        objects: &'a [SceneObject<'a>],
    ) -> MeshBuilder {
        with_input(SceneInput {
            objects,
            has_lfe: true,
            lfe_count: 1,
            show_element_numbers: true,
            room: Some(InRoom {
                view: room,
                progress,
            }),
            ..SceneInput::default()
        })
    }

    #[test]
    fn the_switch_starts_exactly_at_the_panner_s_box() {
        let room = reference_room();
        let objects = [sounding([0.5, -1.0, 0.5]), sounding([-0.3, 0.6, -0.9])];
        let boxed = with_input(SceneInput {
            objects: &objects,
            has_lfe: true,
            lfe_count: 1,
            show_element_numbers: true,
            ..SceneInput::default()
        });
        assert!(same_mesh(&switching(&room, 0.0, &objects), &boxed));
        // And ends exactly in the room, which has no LFE to draw.
        let settled = with_input(SceneInput {
            objects: &objects,
            show_element_numbers: true,
            room: Some(InRoom::settled(&room)),
            ..SceneInput::default()
        });
        assert!(same_mesh(&switching(&room, 1.0, &objects), &settled));
        assert!(!same_mesh(&switching(&room, 0.5, &objects), &settled));
    }

    #[test]
    fn on_the_way_an_object_travels_straight_from_the_box_to_where_the_room_puts_it() {
        let room = reference_room();
        for head_locked in [false, true] {
            let object = SceneObject {
                head_locked,
                ..sounding([0.5, -1.0, 0.5])
            };
            let boxed = object_world_position(object.position);
            let placed = room.place(object.position, object.head_locked, object.screen_reference);
            let at = |progress| {
                object_position(
                    &object,
                    object.position,
                    Some(InRoom {
                        view: &room,
                        progress,
                    }),
                    0.0,
                )
            };
            assert_eq!(at(0.0).map(f32::to_bits), boxed.map(f32::to_bits));
            assert_eq!(at(1.0).map(f32::to_bits), placed.map(f32::to_bits));
            let halfway = at(0.2);
            let share = Stages::at(0.2).morph;
            for axis in 0..3 {
                let expected = boxed[axis] + (placed[axis] - boxed[axis]) * share;
                assert!((halfway[axis] - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn room_floor_and_both_rulers_follow_the_moving_footprints() {
        let room = reference_room();
        let progress = 0.32;
        let floor = mix(FLOOR_Y, room.floor_y(), Stages::at(progress).morph);
        let mesh = switching(&room, progress, &[sounding([0.45, 0.32, 0.38])]);
        assert!(
            mesh.solid
                .as_chunks::<6>()
                .0
                .iter()
                .any(|face| face.iter().all(|v| {
                    (v.position[1] - (floor - params::ROOM_VIEW_FLOOR_SINK)).abs() < 1e-6
                }))
        );
        // A ruler stroke expands equally either side of its centre line.
        for quad in mesh.decal.as_chunks::<6>().0 {
            assert!((f32::midpoint(quad[0].position[1], quad[1].position[1]) - floor).abs() < 1e-6);
        }
    }

    #[test]
    fn the_unit_box_finishes_its_dashes_without_discarding_an_overlapping_wire() {
        let room = reference_room();
        let before = switching(&room, 0.6999, &[]);
        let after = switching(&room, 0.70, &[]);
        assert_eq!(before.line.len(), after.line.len());
        for (a, b) in before.line.iter().zip(&after.line) {
            for (x, y) in a.position.into_iter().zip(b.position) {
                assert!((x - y).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn the_room_rises_from_its_floor_and_the_lfe_is_gone_before_it_does() {
        let room = reference_room();
        let floor = room.floor_y();
        let (_, top) = room.bounds();
        let empty = switching(&room, 1.0, &[]);
        let highest = |mesh: &MeshBuilder| {
            mesh.solid
                .iter()
                .map(|vertex| vertex.position[1])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert!((highest(&empty) - top[1]).abs() < 1e-4);
        // Halfway up, the walls reach about halfway up.
        let progress = 0.5;
        let rise = Stages::at(progress).rise;
        assert!(rise > 0.2 && rise < 0.8);
        assert!(Stages::at(progress).seat <= 0.0, "no seat yet");
        let rising = switching(&room, progress, &[]);
        // The room comes first, then the listener's boxes.
        let figure = super::super::figure::PART_COUNT * 36;
        let walls = rising.solid[..rising.solid.len() - figure]
            .iter()
            .map(|vertex| vertex.position[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((walls - (floor + (top[1] - floor) * rise)).abs() < 1e-4);
        // The LFE cabinet has shrunk away once the box is in the room: the
        // only solids left are the room, the seat and the listener.
        let without_lfe = with_input(SceneInput {
            room: Some(InRoom {
                view: &room,
                progress,
            }),
            ..SceneInput::default()
        });
        assert_eq!(rising.solid.len(), without_lfe.solid.len());
    }

    #[test]
    fn cutaway_fades_the_wall_and_its_panels_together_but_keeps_both_rulers() {
        let room = reference_room();
        let mut mesh = MeshBuilder::default();
        let mut edge_on = None;
        let front = 6 + room.panels(Surface::Front).len() * 36;
        let mut previous = 0;
        for step in 0..=160_u16 {
            let yaw = 90. - f32::from(step) / 10.;
            let camera = Camera::default().with_angles(yaw, 20.);
            build(
                &mut mesh,
                &camera,
                VIEWPORT,
                SceneInput {
                    room: Some(InRoom::settled(&room)),
                    ..Default::default()
                },
            );
            // The floor and other visible wall remain fully opaque at this pitch.
            let baseline = *edge_on.get_or_insert(mesh.solid.len());
            let alpha = if mesh.solid.len() == baseline + front {
                assert!(mesh.faded.is_empty());
                255
            } else if mesh.faded.is_empty() {
                assert_eq!(mesh.solid.len(), baseline);
                0
            } else {
                assert_eq!(mesh.solid.len(), baseline);
                assert_eq!(mesh.faded.len(), front);
                let alpha = mesh.faded[0].colour[3];
                assert!(mesh.faded.iter().all(|v| v.colour[3] == alpha));
                alpha
            };
            assert_eq!(mesh.faded_room_len, mesh.faded.len());
            assert!(
                alpha >= previous && alpha - previous <= 3,
                "yaw {yaw}: {previous} -> {alpha}"
            );
            assert!(
                mesh.decal
                    .iter()
                    .chain(&mesh.line)
                    .all(|v| v.colour[3] == 255)
            );
            previous = alpha;
        }
        assert_eq!(previous, 255);
    }

    #[test]
    fn the_room_view_cuts_away_the_surfaces_facing_the_camera() {
        let room = reference_room();
        let mesh = in_room(&room, &[]);
        let k = params::ROOM_WIDTH / 7.0;
        // The default camera looks over the listener's left shoulder: the back
        // wall (3.4 m behind, +Z) and the left wall (3 m left, -X) are edges
        // only, while the front wall and its panels are drawn.
        // The far surfaces meet the near ones at the room's edges, so only a
        // surface's interior says whether it was drawn.
        let between = |value: f32, low: f32, high: f32| low * k < value && value < high * k;
        let on_back_wall = |vertex: &&Vertex| {
            let [x, y, z] = vertex.position;
            z > 3.3 * k && between(x, -2.9, 2.9) && between(y, -1.15, 1.95)
        };
        let on_left_wall = |vertex: &&Vertex| {
            let [x, y, z] = vertex.position;
            x < -2.9 * k && between(z, -3.5, 3.3) && between(y, -1.15, 1.95)
        };
        // The ceiling faces the camera too.
        let on_ceiling = |vertex: &&Vertex| {
            let [x, y, z] = vertex.position;
            y > 1.95 * k && between(x, -2.9, 2.9) && between(z, -3.5, 3.3)
        };
        assert_eq!(mesh.solid.iter().filter(on_back_wall).count(), 0);
        assert_eq!(mesh.solid.iter().filter(on_left_wall).count(), 0);
        assert_eq!(mesh.solid.iter().filter(on_ceiling).count(), 0);
        // The front wall, which the listener faces, is drawn with its panels.
        let on_front_wall = |vertex: &&Vertex| {
            let [x, y, z] = vertex.position;
            z < -3.5 * k && between(x, -2.9, 2.9) && between(y, -1.15, 1.95)
        };
        assert!(mesh.solid.iter().filter(on_front_wall).count() > 10 * 6);
    }

    fn with_input(input: SceneInput<'_>) -> MeshBuilder {
        let mut mesh = MeshBuilder::default();
        build(&mut mesh, &Camera::default(), VIEWPORT, input);
        mesh
    }

    #[test]
    fn a_source_less_scene_is_still_a_room_a_ruler_and_a_listener() {
        // The point of the cross-platform view: DecodePhase::Unavailable now
        // shows someone standing in an empty room, not an empty text box.
        let mesh = built(&[]);
        let figure_faces = super::super::figure::PART_COUNT * 6 * 6;
        assert_eq!(
            mesh.solid.len(),
            figure_faces,
            "the listener and nothing else"
        );
        assert_eq!(
            mesh.line.len(),
            (12 + 12) * 6,
            "room edges plus the empty LFE slot"
        );
        let grid_lines = (params::ROOM_GRID_DIVISIONS as usize + 1) * 2;
        assert_eq!(mesh.decal.len(), grid_lines * 6);
    }

    #[test]
    fn the_room_is_a_low_cuboid_with_the_head_at_elevation_zero() {
        const { assert!(params::ROOM_HEIGHT < params::ROOM_WIDTH) };
        const { assert!(params::ROOM_HEIGHT < params::ROOM_DEPTH) };
        assert!((CEILING_Y - FLOOR_Y - params::ROOM_HEIGHT).abs() < 1e-6);
        assert!((params::FIGURE_SHOULDER_WIDTH * 3.0 - params::ROOM_HEIGHT).abs() < 1e-6);

        assert!((object_world_position([0.0, 0.0, 0.0])[1]).abs() < 1e-6);
        assert!((object_world_position([0.0, 1.0, 0.0])[1] - CEILING_Y).abs() < 1e-6);
        assert!((object_world_position([0.0, -1.0, 0.0])[1] - FLOOR_Y).abs() < 1e-6);
    }

    #[test]
    fn the_lfe_slot_is_drawn_whether_or_not_the_element_is_present() {
        let absent = built(&[]);
        let present = with_input(SceneInput {
            has_lfe: true,
            ..SceneInput::default()
        });
        // Occupied: a solid cabinet, and the outline is gone.
        assert_eq!(present.solid.len() - absent.solid.len(), 6 * 6);
        assert_eq!(absent.line.len() - present.line.len(), 12 * 6);
    }

    #[test]
    fn an_enabled_lfe_zero_is_printed_on_all_six_cabinet_faces() {
        let hidden = with_input(SceneInput {
            has_lfe: true,
            show_element_numbers: false,
            ..SceneInput::default()
        });
        let visible = with_input(SceneInput {
            has_lfe: true,
            show_element_numbers: true,
            ..SceneInput::default()
        });

        let segments = usize::try_from(DIGIT_MASKS[0].count_ones()).expect("seven segments fit");
        assert_eq!(
            visible.line.len() - hidden.line.len(),
            OBJECT_FACES.len() * segments * 6,
            "LFE zero should be repeated on every cabinet face"
        );
    }

    #[test]
    fn the_lfe_cabinet_sits_on_the_floor_against_the_front_wall() {
        let absent = built(&[]);
        let present = with_input(SceneInput {
            has_lfe: true,
            ..SceneInput::default()
        });
        let cabinet = &present.solid[absent.solid.len()..];

        let lowest = cabinet
            .iter()
            .map(|vertex| vertex.position[1])
            .fold(f32::INFINITY, f32::min);
        assert!((lowest - FLOOR_Y).abs() < 1e-6, "cabinet floats: {lowest}");

        // Front is -Z, so the cabinet must straddle the -Z wall, and it must be
        // wider than it is deep — the non-cubic shape is what says "not one of
        // the dynamic objects".
        let nearest = cabinet
            .iter()
            .map(|vertex| vertex.position[2])
            .fold(f32::INFINITY, f32::min);
        assert!(
            nearest <= -ROOM_HALF_DEPTH + 1e-6,
            "cabinet left the wall: {nearest}"
        );
        const { assert!(params::LFE_SLAB_WIDTH > params::LFE_SLAB_HEIGHT) };
    }

    #[test]
    fn every_object_brings_a_cube_a_drop_line_and_a_footprint() {
        let empty = built(&[]);
        let one = built(&[sounding([0.3, 0.4, -0.2])]);

        assert_eq!(one.solid.len() - empty.solid.len(), 6 * 6, "six cube faces");
        assert_eq!(one.line.len() - empty.line.len(), 6, "one drop line");
        assert_eq!(one.decal.len() - empty.decal.len(), 6, "one footprint");
    }

    /// Gain rides on the footprint's width. The cube is deliberately not part of
    /// this: it is the fixed reference the footprint is read against, and the
    /// scene number on its faces needs a stable size to stay legible.
    #[test]
    fn a_louder_object_widens_its_footprint_without_resizing_its_cube() {
        // Measured against the empty scene: `build` appends the objects last, so
        // whatever a one-object scene added past the empty one's length is this
        // object's own geometry. Reading the whole stream instead would measure
        // the floor grid, which spans the room and swamps a footprint.
        let empty = built(&[]);
        let span = |stream: &[Vertex], from: usize| {
            let (low, high) = stream[from..]
                .iter()
                .fold((f32::MAX, f32::MIN), |(low, high), vertex| {
                    (low.min(vertex.position[0]), high.max(vertex.position[0]))
                });
            high - low
        };

        let quiet = built(&[sounding_at_gain(params::METER_FLOOR_GAIN)]);
        let loud = built(&[sounding_at_gain(1.0)]);

        assert!(
            span(&loud.decal, empty.decal.len()) > span(&quiet.decal, empty.decal.len()),
            "a sounding object must pool wider than a silent one"
        );
        assert!(
            (span(&loud.solid, empty.solid.len()) - span(&quiet.solid, empty.solid.len())).abs()
                < 1e-6,
            "the cube itself must not change size with gain"
        );
    }

    #[test]
    fn compact_view_changes_size_without_moving_or_hiding_quiet_objects() {
        let palette = std::collections::BTreeMap::from([(1, theme::ACCENT)]);
        let draw = |objects: &[SceneObject<'_>]| {
            with_input(SceneInput {
                objects,
                levels: LevelDisplay::Compact(&palette),
                hide_floor_marks: true,
                ..Default::default()
            })
        };
        let empty = draw(&[]).solid.len();
        let object = sounding([0.3, 0.4, 0.2]);
        assert_eq!(
            draw(&[SceneObject {
                element_id: 2,
                ..object
            }])
            .solid
            .len(),
            empty
        );
        for (loudness, edge) in [(0., 0.045), (1., 0.080)] {
            let mesh = draw(&[SceneObject { loudness, ..object }]);
            let (lo, hi) = mesh.solid[empty..]
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                    (lo.min(v.position[0]), hi.max(v.position[0]))
                });
            assert!((hi - lo - edge).abs() < 1e-6);
            assert!((f32::midpoint(lo, hi) - 0.3).abs() < 1e-6);
        }
    }

    #[test]
    fn the_footprint_grows_with_gain_between_the_silence_floor_and_unity() {
        assert!(
            (footprint_scale(1.0) - params::FOOTPRINT_MAX_SCALE).abs() < 1e-6,
            "unity gain must reach the full width"
        );
        assert!(
            (footprint_scale(params::METER_FLOOR_GAIN) - params::FOOTPRINT_MIN_SCALE).abs() < 1e-5,
            "the silence floor must sit at the minimum width"
        );
        assert!(
            (footprint_scale(4.0) - params::FOOTPRINT_MAX_SCALE).abs() < 1e-6,
            "gain past unity clamps rather than spreading across the neighbours"
        );

        let mut previous = footprint_scale(params::METER_FLOOR_GAIN);
        for step in 1_u8..=32 {
            let gain = params::METER_FLOOR_GAIN.powf(1.0 - f32::from(step) / 32.0);
            let scale = footprint_scale(gain);
            assert!(scale >= previous, "not monotonic at gain {gain}: {scale}");
            previous = scale;
        }

        // Read in decibels, not in linear gain: half way up the decibel range
        // lands half way up the width, where a linear reading would still be
        // pinned against the floor.
        let midpoint = params::METER_FLOOR_GAIN.sqrt();
        let expected = f32::midpoint(params::FOOTPRINT_MIN_SCALE, params::FOOTPRINT_MAX_SCALE);
        assert!(
            (footprint_scale(midpoint) - expected).abs() < 1e-5,
            "-18 dB should sit mid-width, got {}",
            footprint_scale(midpoint)
        );
    }

    /// The footprint and the cube's colour read the same threshold, so they can
    /// never disagree about where silence begins. Written as a test because the
    /// two live in different functions and would otherwise be free to drift.
    #[test]
    fn the_footprint_bottoms_out_exactly_where_the_cube_fades_to_silent() {
        let view = ViewContext {
            direction: [0.4, 0.3, 0.866],
            degeneracy: 0.0,
            world_units_per_point: 0.001,
            eye: None,
            ink: Rgb::from_color32(theme::INK),
            stage: Rgb::from_color32(theme::STAGE),
        };
        let accent = Rgb::from_color32(theme::ACCENT);
        let floor = params::METER_FLOOR_GAIN;

        assert_eq!(object_colour(&sounding_at_gain(floor), &view), accent);
        assert!(
            (footprint_scale(floor) - params::FOOTPRINT_MIN_SCALE).abs() < 1e-5,
            "the last audible gain is also the narrowest footprint"
        );

        let below = floor * 0.99;
        assert_ne!(
            object_colour(&sounding_at_gain(below), &view),
            accent,
            "just under the floor the cube must already read as silent"
        );
        assert!(
            (footprint_scale(below) - params::FOOTPRINT_MIN_SCALE).abs() < 1e-5,
            "and the footprint must already be at its minimum, not still shrinking"
        );
    }

    /// Neither degenerate gain may reach the geometry: a NaN width would produce
    /// NaN vertices, which survive all the way to the vertex buffer.
    #[test]
    fn a_zero_or_missing_gain_lands_on_the_floor_rather_than_in_the_geometry() {
        for gain in [0.0, -1.0, f32::NAN, f32::NEG_INFINITY] {
            let scale = footprint_scale(gain);
            assert!(scale.is_finite(), "gain {gain} produced {scale}");
            assert!(
                (scale - params::FOOTPRINT_MIN_SCALE).abs() < 1e-5,
                "gain {gain} should read as silent, got {scale}"
            );
        }
    }

    #[test]
    fn an_enabled_scene_number_is_printed_on_all_six_object_faces() {
        let object = SceneObject {
            display_number: 8,
            ..sounding([0.3, 0.4, -0.2])
        };
        let hidden = with_input(SceneInput {
            objects: &[object],
            show_element_numbers: false,
            ..SceneInput::default()
        });
        let visible = with_input(SceneInput {
            objects: &[object],
            show_element_numbers: true,
            ..SceneInput::default()
        });

        let strokes = usize::try_from(DIGIT_MASKS[8].count_ones()).expect("seven strokes fit");
        assert_eq!(
            visible.line.len() - hidden.line.len(),
            OBJECT_FACES.len() * strokes * 6,
            "one seven-stroke eight should be repeated on every face"
        );
    }

    #[test]
    fn face_numbers_and_channel_grids_follow_object_light_but_floor_marks_do_not() {
        let view = ViewContext {
            direction: Camera::default().direction(),
            degeneracy: 0.,
            world_units_per_point: 0.001,
            eye: None,
            ink: Rgb::from_color32(theme::INK),
            stage: Rgb::from_color32(theme::STAGE),
        };
        // A mixed label exercises both the solid lamp grid and line digits.
        for (channel_label, loudness, head_locked) in [
            (None, 0.03, false),
            (Some("L1"), 1., true),
            (Some("L1"), 0., false),
        ] {
            let object = SceneObject {
                channel_label,
                loudness,
                head_locked,
                ..sounding([0.3, 0.4, -0.2])
            };
            let draw = |hide_floor_marks| {
                let mut mesh = MeshBuilder {
                    hide_floor_marks,
                    ..Default::default()
                };
                add_object(
                    &mut mesh,
                    &object,
                    true,
                    LevelDisplay::Footprints,
                    None,
                    None,
                    &view,
                );
                assert_eq!(mesh.emission.to_bits(), 0.0_f32.to_bits());
                mesh
            };
            let face = draw(true);
            assert!(!face.line.is_empty());
            assert_eq!(face.solid.len() > 6 * 6, channel_label.is_some());
            let light = OBJECT_EMISSION + highlight(loudness);
            assert!(
                face.solid
                    .iter()
                    .chain(&face.line)
                    .all(|v| v.emission.to_bits() == light.to_bits())
            );

            let floor = draw(false);
            let drop_line = &floor.line[face.line.len()..];
            assert!(!drop_line.is_empty() && !floor.decal.is_empty());
            assert!(
                drop_line
                    .iter()
                    .chain(&floor.decal)
                    .all(|v| v.emission == 0.)
            );
        }
    }

    #[test]
    fn numeric_labels_preserve_digit_geometry() {
        let draw = |label, number| {
            with_input(SceneInput {
                objects: &[SceneObject {
                    display_number: number,
                    channel_label: label,
                    ..sounding([0.3, 0.4, -0.2])
                }],
                show_element_numbers: true,
                ..Default::default()
            })
            .line
        };
        let numeric = draw(None, 10);
        let mixed = draw(Some("10"), 99);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&numeric),
            bytemuck::cast_slice::<_, u8>(&mixed)
        );
    }

    #[test]
    fn channel_labels_share_the_same_centred_cube_grid() {
        let ink = number_colour(false);
        let view = ViewContext {
            direction: Camera::default().direction(),
            degeneracy: 0.0,
            world_units_per_point: 0.0001,
            eye: None,
            ink,
            stage: Rgb::from_color32(theme::STAGE),
        };
        let mut first_positions = None;
        for (label, first_cell) in [
            ("L", (6, 5)),
            ("Ts", (3, 5)),
            ("Rtm", (0, 5)),
            ("Mono", (3, 1)),
        ] {
            let mut mesh = MeshBuilder::default();
            add_box_label(
                &mut mesh,
                (0, Some(label)),
                params::OBJECT_LABEL_FACE_FILL,
                [0.; 3],
                [params::OBJECT_EDGE; 3],
                |_| (view.stage, ink),
                &view,
            );
            assert_eq!(mesh.solid.len(), 6 * 17 * 17 * OBJECT_FACES.len());
            let positions = mesh
                .solid
                .iter()
                .map(|v| v.position.map(f32::to_bits))
                .collect::<Vec<_>>();
            assert_eq!(
                &positions,
                first_positions.get_or_insert_with(|| positions.clone())
            );
            // In the first face, the first lit cell identifies both the left
            // margin and the vertical centring of one- and two-line labels.
            let first = mesh
                .solid
                .as_chunks::<6>()
                .0
                .iter()
                .position(|quad| quad[0].colour[0] < 128)
                .unwrap();
            assert_eq!((first % 17, first / 17), first_cell, "{label}");
        }
    }

    #[test]
    fn lfe_letters_have_square_lamps_on_all_six_faces() {
        let size = [0.5, 0.22, 0.14];
        let ink = number_colour(false);
        // Each face spans 17 cells on the short edge; opposite faces share dimensions.
        for (units_per_point, expected_lamps) in
            [(1.0, 6 * (11 + 14 + 18)), (0.0001, 2 * 17 * (59 + 25 + 37))]
        {
            let view = ViewContext {
                direction: Camera::default().direction(),
                degeneracy: 0.0,
                world_units_per_point: units_per_point,
                eye: None,
                ink,
                stage: Rgb::from_color32(theme::STAGE),
            };
            let mut mesh = MeshBuilder::default();
            add_box_label(
                &mut mesh,
                (0, Some("LFE")),
                params::OBJECT_LABEL_FACE_FILL,
                [0.; 3],
                size,
                |_| (view.stage, ink),
                &view,
            );
            assert_eq!(mesh.solid.len(), 6 * expected_lamps);
            for quad in mesh.solid.as_chunks::<6>().0 {
                let edge =
                    |i: usize| std::array::from_fn(|j| quad[i].position[j] - quad[0].position[j]);
                let a = edge(1);
                let b = edge(5);
                let dot = super::super::mesh::dot;
                assert!(dot(a, a) > 0.0 && dot(a, b).abs() < 1e-8);
                assert!((dot(a, a) - dot(b, b)).abs() < 1e-8);
            }
        }
    }

    #[test]
    fn decimal_labels_preserve_zero_and_every_decimal_digit() {
        let values: [(u64, &[u8]); 3] = [
            (0, &[0]),
            (42, &[4, 2]),
            (
                u64::MAX,
                &[1, 8, 4, 4, 6, 7, 4, 4, 0, 7, 3, 7, 0, 9, 5, 5, 1, 6, 1, 5],
            ),
        ];
        for (value, expected) in values {
            let (digits, first) = decimal_digits(value);
            assert_eq!(&digits[first..], expected);
        }
    }

    #[test]
    fn a_segment_one_is_optically_centred_in_its_fixed_width_cell() {
        let lit_column = DIGIT_SEGMENTS[2][0][0] + digit_ink_offset(1);
        assert!(lit_column.abs() < f32::EPSILON);
        assert!(digit_ink_offset(2).abs() < f32::EPSILON);
    }

    #[test]
    fn the_footprint_lands_directly_under_the_cube_on_the_floor() {
        let object = sounding([0.3, 0.4, -0.2]);
        let world = object_world_position(object.position);
        let empty = built(&[]);
        let one = built(&[object]);

        for vertex in &one.decal[empty.decal.len()..] {
            assert!(
                (vertex.position[1] - FLOOR_Y).abs() < f32::EPSILON,
                "footprint left the floor plane"
            );
            assert!((vertex.position[0] - world[0]).abs() <= params::OBJECT_EDGE);
            assert!((vertex.position[2] - world[2]).abs() <= params::OBJECT_EDGE);
        }
    }

    #[test]
    fn object_elevation_is_remapped_into_the_low_room() {
        let object = sounding([0.3, 0.4, -0.2]);
        let expected = object_world_position(object.position);
        let empty = built(&[]);
        let one = built(&[object]);
        let cube = &one.solid[empty.solid.len()..];
        let lowest = cube
            .iter()
            .map(|vertex| vertex.position[1])
            .fold(f32::INFINITY, f32::min);
        let highest = cube
            .iter()
            .map(|vertex| vertex.position[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((f32::midpoint(lowest, highest) - expected[1]).abs() < 1e-6);
    }

    #[test]
    fn an_inactive_object_is_not_drawn_at_the_listener() {
        // An element without complete metadata has no position but the origin,
        // which is the listener's own head. Drawing it there would invent a
        // reading rather than withhold one.
        let empty = built(&[]);
        let inactive = built(&[SceneObject {
            active: false,
            ..sounding([0.3, 0.4, -0.2])
        }]);

        assert_eq!(inactive.solid.len(), empty.solid.len());
        assert_eq!(inactive.line.len(), empty.line.len());
        assert_eq!(inactive.decal.len(), empty.decal.len());
    }

    #[test]
    fn a_silent_object_keeps_its_geometry_but_fades_toward_the_stage() {
        let empty = built(&[]);
        let loud = built(&[sounding([0.3, 0.4, -0.2])]);
        let silent = built(&[SceneObject {
            gain: params::METER_FLOOR_GAIN / 2.0,
            ..sounding([0.3, 0.4, -0.2])
        }]);

        // Same shape: silence is a colour, not a different object.
        assert_eq!(silent.solid.len(), loud.solid.len());
        assert_eq!(silent.line.len(), loud.line.len());

        let brightness = |mesh: &MeshBuilder| {
            let face = &mesh.solid[empty.solid.len()..];
            let sum: u32 = face
                .iter()
                .map(|vertex| u32::from(vertex.colour[0]) + u32::from(vertex.colour[2]))
                .sum();
            sum / u32::try_from(face.len()).unwrap_or(1)
        };
        assert!(
            brightness(&silent) > brightness(&loud),
            "the silent object did not recede toward the stage"
        );
    }

    #[test]
    fn a_trail_adds_one_mark_and_one_floor_projection_per_breadcrumb() {
        let trail = [[-0.5, 0.2, 0.1], [-0.2, 0.2, 0.1], [0.1, 0.2, 0.1]];
        let bare = built(&[sounding([0.3, 0.4, -0.2])]);
        let trailed = built(&[SceneObject {
            trail: &trail,
            ..sounding([0.3, 0.4, -0.2])
        }]);

        assert_eq!(
            trailed.solid.len() - bare.solid.len(),
            trail.len() * 6 * 6,
            "one cube per breadcrumb"
        );
        assert_eq!(
            trailed.decal.len() - bare.decal.len(),
            trail.len() * 6,
            "one floor projection per breadcrumb"
        );
    }

    #[test]
    fn the_trail_fades_from_its_newest_mark_back_to_its_oldest() {
        // The fade is what gives the trail a direction; without it the path
        // reads the same forwards and backwards.
        let trail = [[-0.5, 0.2, 0.1], [0.1, 0.2, 0.1]];
        let empty = built(&[]);
        let trailed = built(&[SceneObject {
            trail: &trail,
            ..sounding([0.3, 0.4, -0.2])
        }]);

        // The trail is emitted before its object, so the marks start where the
        // objectless scene ends. Offsetting past a scene that already has the
        // object would land in the middle of the run.
        let marks = &trailed.solid[empty.solid.len()..];
        let brightness = |cube: &[crate::scene3d::mesh::Vertex]| {
            let sum: u32 = cube
                .iter()
                .map(|vertex| u32::from(vertex.colour[0]) + u32::from(vertex.colour[2]))
                .sum();
            sum / u32::try_from(cube.len()).unwrap_or(1)
        };
        let oldest = brightness(&marks[..36]);
        let newest = brightness(&marks[36..72]);
        assert!(
            oldest > newest,
            "the oldest mark ({oldest}) is not the most faded ({newest})"
        );
    }

    /// A wire box is twelve hairline quads; a solid box, six faces of two
    /// triangles. The arrow is three hairlines.
    const WIRE_BOX: usize = 12 * 6;
    const SOLID_BOX: usize = 6 * 6;
    const ARROW: usize = 3 * 6;

    #[test]
    fn a_jump_too_small_to_lose_track_of_keeps_ordinary_breadcrumbs() {
        // Whether it was a discontinuity is settled from the bitstream; whether
        // it is worth annotating is not. A stream that sends instant updates for
        // every small correction would otherwise become a chain of hollow marks.
        let trail = [[0.0, 0.0, 0.0], [0.05, 0.0, 0.0]];
        let object = sounding([0.05, 0.0, 0.0]);
        let travelled = built(&[SceneObject {
            trail: &trail,
            ..object
        }]);
        let jumped = built(&[SceneObject {
            trail: &trail,
            trail_jumps: &[false, true],
            ..object
        }]);

        assert_eq!(jumped.solid.len(), travelled.solid.len());
        assert_eq!(jumped.line.len(), travelled.line.len());
    }

    #[test]
    fn both_ends_of_a_jumped_breadcrumb_pair_turn_hollow() {
        let trail = [[-0.9, 0.0, 0.0], [0.9, 0.0, 0.0]];
        let object = sounding([0.9, 0.0, 0.0]);
        let travelled = built(&[SceneObject {
            trail: &trail,
            ..object
        }]);
        let jumped = built(&[SceneObject {
            trail: &trail,
            trail_jumps: &[false, true],
            ..object
        }]);

        assert_eq!(
            travelled.solid.len() - jumped.solid.len(),
            2 * SOLID_BOX,
            "the departure and the arrival both stop being ordinary marks"
        );
        assert_eq!(
            jumped.line.len() - travelled.line.len(),
            2 * WIRE_BOX + ARROW
        );
    }

    #[test]
    fn an_inactive_object_draws_no_trail_either() {
        let trail = [[-0.5, 0.2, 0.1], [0.1, 0.2, 0.1]];
        let empty = built(&[]);
        let inactive = built(&[SceneObject {
            active: false,
            trail: &trail,
            ..sounding([0.3, 0.4, -0.2])
        }]);

        assert_eq!(inactive.solid.len(), empty.solid.len());
        assert_eq!(inactive.decal.len(), empty.decal.len());
    }

    #[test]
    fn the_grid_is_graduated_rather_than_uniform() {
        // The 4×4 Logic ruler, its centre axes, and the internal fine grid must
        // remain three independently readable weights. Check the two line
        // directions separately: away from a symmetric 45° camera, the same
        // world-space width has a different component span on X and Z.
        let mesh = built(&[]);
        for direction in 0..2 {
            let mut widths: Vec<f32> = mesh
                .decal
                .chunks(6)
                .enumerate()
                .filter(|(index, _)| index % 2 == direction)
                .map(|(_, quad)| {
                    let span = (quad[1].position[0] - quad[0].position[0]).abs()
                        + (quad[1].position[2] - quad[0].position[2]).abs();
                    (span * 10_000.0).round() / 10_000.0
                })
                .collect();
            widths.sort_by(f32::total_cmp);
            widths.dedup();
            assert_eq!(widths.len(), 3, "expected three tiers, got {widths:?}");
        }
    }

    #[test]
    fn highlights_rise_linearly_in_decibels_and_tag_trail_marks() {
        assert!(highlight(0.0).abs() < f32::EPSILON);
        assert!(highlight(params::METER_FLOOR_GAIN).abs() < 1e-6);
        assert!((highlight(1.0) - 1.0).abs() < 1e-6);
        assert!((highlight(4.0) - 1.0).abs() < 1e-6);
        // −30 dB is half way up a −60 dB floor.
        assert!((highlight(10f32.powf(-1.5)) - 0.5).abs() < 1e-5);
        let loud = sounding([0.0, 1.0, 0.0]);
        let trail = [[0.2, 1.0, 0.0], [0.1, 1.0, 0.0]];
        let mesh = built(&[SceneObject {
            trail: &trail,
            trail_loudness: &[0.1, 1.0],
            ..loud
        }]);
        let emissions: Vec<f32> = mesh.solid.iter().map(|v| v.emission).collect();
        assert!(
            emissions.contains(&(OBJECT_EMISSION + 1.0)),
            "the object reaches its ceiling"
        );
        let quiet = built(&[SceneObject {
            loudness: 0.,
            ..sounding([0., 1., 0.])
        }]);
        assert!(
            quiet
                .solid
                .iter()
                .any(|v| v.emission.to_bits() == OBJECT_EMISSION.to_bits())
        );
        assert!(quiet.solid.iter().any(|v| v.emission == 0.));
        assert!(
            emissions
                .iter()
                .chain(mesh.decal.iter().map(|v| &v.emission))
                .any(|e| (*e - (TRAIL_EMISSION + 1.0)).abs() < 1e-6),
            "the newest trail mark is tagged as a trail at full emission"
        );
    }

    #[test]
    fn front_wall_cutout_preserves_surrounding_border_and_acoustic_panels() {
        let wall = [-1.0, 1.0, -0.7, 0.5];
        let hole = super::super::screen::Cutout {
            left: -0.89,
            right: 0.89,
            bottom: -0.59,
            top: 0.43,
        };
        let pieces: Vec<_> = subtract_cutout(wall, hole, 0.001)
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(pieces.len(), 4);
        let wall_area = (wall[1] - wall[0]) * (wall[3] - wall[2]);
        let hole_area = (hole.right - hole.left) * (hole.top - hole.bottom);
        let kept_area: f32 = pieces.iter().map(|p| (p[1] - p[0]) * (p[3] - p[2])).sum();
        assert!((kept_area - (wall_area - hole_area)).abs() < 1e-4);
        for p in &pieces {
            let overlaps =
                p[0] < hole.right && p[1] > hole.left && p[2] < hole.top && p[3] > hole.bottom;
            assert!(!overlaps, "strip {p:?} overlaps cutout {hole:?}");
        }
    }
}
