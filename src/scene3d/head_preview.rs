//! Orthographic portraits of the scene listener, using its model, skin atlas and pose.
use eframe::egui::{self, Color32, Painter, Pos2};

use super::figure::{Figure, PartTone, Stance, orient};
use super::mesh::{MeshBuilder, Rgb, ViewContext, dot, shade_face};
use super::skin::Skin;
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HeadCamera {
    #[default]
    Iso,
    Front,
    Side,
    Top,
}

impl HeadCamera {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Iso, "3/4 View"),
        (Self::Front, "Front"),
        (Self::Side, "Side"),
        (Self::Top, "Top"),
    ];

    /// Right, up and towards the viewer. A neutral listener looks down -Z.
    fn basis(self) -> [[f32; 3]; 3] {
        let (yaw, elevation): (f32, f32) = match self {
            Self::Iso => (-30.0, 21.0),
            Self::Front => (0.0, 0.0),
            Self::Side => (-90.0, 0.0),
            Self::Top => (0.0, 90.0),
        };
        let (s, c) = yaw.to_radians().sin_cos();
        let (se, ce) = elevation.to_radians().sin_cos();
        [[-c, 0., -s], [-s * se, ce, c * se], [s * ce, se, -c * ce]]
    }
}

struct Face {
    layer: u8,
    depth: f32,
    points: [Pos2; 4],
    colour: Color32,
}

/// Draw the head about its centre, at the supplied points per model unit.
pub fn paint(
    painter: &Painter,
    origin: Pos2,
    scale: f32,
    angles: [f32; 3],
    camera: HeadCamera,
    skin: Option<&Skin>,
) {
    let [right, up, direction] = camera.basis();
    let [head_yaw, head_pitch, head_roll] = angles;
    let figure = Figure {
        head_yaw,
        head_pitch,
        head_roll,
    };
    let axes = figure.head_axes();
    let centre = orient([0., 4., 0.], axes);
    let project = |p| {
        origin
            + egui::vec2(
                dot(p, right) - dot(centre, right),
                dot(centre, up) - dot(p, up),
            ) * scale
    };
    let view = ViewContext {
        direction,
        degeneracy: 0.,
        world_units_per_point: 1. / scale,
        eye: None,
        ink: Rgb::from_color32(theme::INK),
        stage: Rgb::from_color32(theme::STAGE),
    };
    let mut faces = Vec::new();
    let mut add_face = |points: [[f32; 3]; 4], colour, layer| {
        faces.push(Face {
            layer,
            depth: points.iter().map(|&p| dot(p, direction)).sum::<f32>(),
            points: points.map(project),
            colour,
        });
    };
    if let Some(skin) = skin {
        for patch in skin.head_patches() {
            let normal = orient(patch.normal, axes);
            let facing = dot(normal, direction);
            if facing.abs() < 1e-5 || (!patch.overlay && facing < 0.) {
                continue;
            }
            // The hat surrounds the opaque base. Its rear texels are visible
            // around the silhouette, and its front texels blend over the face.
            let layer = if !patch.overlay {
                1
            } else if facing > 0. {
                2
            } else {
                0
            };
            let [r, g, b, a] = patch.colour;
            let [r, g, b, _] =
                shade_face(Rgb::from_color32(Color32::from_rgb(r, g, b)), normal, &view).to_bytes();
            add_face(
                patch.corners.map(|p| orient(p, axes)),
                Color32::from_rgba_unmultiplied(r, g, b, a),
                layer,
            );
        }
    } else {
        let stance = Stance::standing_at(-24., 1.);
        let front_visible = dot(orient([0., 0., -1.], axes), direction) > 0.;
        let mut geometry = MeshBuilder::default();
        for part in figure.parts_in(stance) {
            if !matches!(part.tone, PartTone::Hat | PartTone::Eye | PartTone::Facing) {
                continue;
            }
            geometry.clear();
            super::scene::add_figure_part(&mut geometry, part, &view);
            for quad in geometry.solid.as_chunks::<6>().0 {
                let points = [quad[0], quad[1], quad[2], quad[5]].map(|v| v.position);
                let [start, middle, end, _] = points.map(project);
                if (middle - start).rot90().dot(end - start) <= 0.0001 {
                    continue;
                }
                let [r, g, b, _] = quad[0].colour;
                let layer = u8::from((part.tone == PartTone::Hat) != front_visible);
                add_face(points, Color32::from_rgb(r, g, b), layer);
            }
        }
    }
    faces.sort_by(|a, b| {
        a.layer
            .cmp(&b.layer)
            .then_with(|| a.depth.total_cmp(&b.depth))
    });
    let mut mesh = egui::Mesh::default();
    for face in faces {
        let first = u32::try_from(mesh.vertices.len()).expect("bounded 8×8 head faces");
        for pos in face.points {
            mesh.colored_vertex(pos, face.colour);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene3d::skin::tests::png;

    // Read the mesh handed to egui, including paint order and overlay alpha.
    fn colours(skin: Option<&Skin>, yaw: f32) -> Vec<Color32> {
        let context = egui::Context::default();
        let mut output = context.run_ui(egui::RawInput::default(), |ui| {
            paint(
                ui.painter(),
                egui::pos2(40., 40.),
                6.,
                [yaw, 0., 0.],
                HeadCamera::Front,
                skin,
            );
        });
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(mesh) => Some(mesh.vertices.iter().map(|vertex| vertex.color)),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn portrait_uses_the_selected_face_and_composites_the_hat_last() {
        let mut atlas = image::RgbaImage::new(64, 64);
        for y in 8..16 {
            for x in 8..16 {
                atlas.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
                atlas.put_pixel(x + 16, y, image::Rgba([0, 255, 0, 255]));
                atlas.put_pixel(x + 32, y, image::Rgba([0, 0, 255, 128]));
            }
        }
        let skin = Skin::decode(&png(&atlas)).unwrap();
        let front = colours(Some(&skin), 0.);
        assert!(front.iter().any(|c| c.r() > c.g() && c.a() == 255));
        assert!(front.last().is_some_and(|c| c.b() > c.r() && c.a() == 128));
        let back = colours(Some(&skin), 180.);
        assert!(back.last().is_some_and(|c| c.g() > c.r() && c.a() == 255));
        let default = colours(None, 0.);
        assert!(!default.is_empty());
        assert_ne!(default, colours(None, 180.));
    }
}
