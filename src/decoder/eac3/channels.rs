use super::{Result, samples};
use crate::decoder::{
    DecodedSceneBlock, SceneLfePcm, SceneObjectPcm, SpatialObjectState, SpatialPosition,
};
use openjoc_eac3::{ChannelLocation as Ch, DecodedAccessUnitPcm};

pub(super) fn block(mut pcm: DecodedAccessUnitPcm, start: i64) -> Result<DecodedSceneBlock> {
    let frames = u32::from(pcm.samples);
    let mut objects = Vec::with_capacity(pcm.channels.len());
    let mut planes = std::mem::take(&mut pcm.channels);
    for (&location, plane) in pcm.channel_locations.iter().zip(&mut planes) {
        let (id, az, el) = speaker(location)?;
        let (az, el) = (az.to_radians(), el.to_radians());
        let position = SpatialPosition::new(az.sin() * el.cos(), az.cos() * el.cos(), el.sin());
        pcm.apply_dialnorm_to_samples(plane);
        objects.push(SceneObjectPcm::new(
            id,
            Some(SpatialObjectState::new(
                true,
                Some(position),
                Some(1.0),
                true,
            )),
            samples(plane, frames)?,
        ));
    }
    let lfe = if let Some(mut plane) = pcm.lfe.take() {
        pcm.apply_dialnorm_to_samples(&mut plane);
        Some(SceneLfePcm::new(
            0,
            Some(SpatialObjectState::new(true, None, Some(1.0), true)),
            samples(&plane, frames)?,
        ))
    } else {
        None
    };
    Ok(DecodedSceneBlock::new(
        pcm.sample_rate,
        start,
        frames,
        0,
        0,
        None,
        true,
        objects,
        lfe,
        vec![],
    ))
}

// IDs follow speaker identity even when channel arrays have different orders.
fn speaker(location: Ch) -> Result<(u64, f32, f32)> {
    Ok(match location {
        Ch::Left => (1, -30., 0.),
        Ch::Right => (2, 30., 0.),
        Ch::Centre => (3, 0., 0.),
        Ch::LeftSurround => (4, -110., 0.),
        Ch::RightSurround => (5, 110., 0.),
        Ch::LeftBack => (6, -150., 0.),
        Ch::RightBack => (7, 150., 0.),
        Ch::TopFrontLeft => (8, -30., 45.),
        Ch::TopFrontRight => (9, 30., 45.),
        Ch::Other(1) => (10, -15., 0.),
        Ch::Other(2) => (11, 15., 0.),
        Ch::Other(3) => (12, 180., 0.),
        Ch::Other(4) => (13, 0., 90.),
        Ch::Other(5) => (14, -90., 0.),
        Ch::Other(6) => (15, 90., 0.),
        Ch::Other(7) => (16, -60., 0.),
        Ch::Other(8) => (17, 60., 0.),
        Ch::Other(9) => (18, 0., 45.),
        Ch::Other(10) => (19, -90., 45.),
        Ch::Other(11) => (20, 90., 45.),
        _ => return Err(format!("Unsupported E-AC-3 speaker {}", location.label()).into()),
    })
}
