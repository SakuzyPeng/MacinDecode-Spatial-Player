//! Extended-range surfaces for individual viewports.
//!
//! Patched into the player's copy of egui-wgpu (see `UPSTREAM.md`). A viewport
//! asks for an extended-range surface with [`HdrSurfaces::request`]; after the
//! next presented frame the painter reconfigures that viewport's surface as
//! linear [`wgpu::TextureFormat::Rgba16Float`] in
//! [`wgpu::SurfaceColorSpace::ExtendedSrgbLinear`] (Apple EDR, Windows scRGB).
//! egui itself is drawn there with its linear-output shader, scaled so that its
//! white stays the system's SDR white.
//!
//! The switch happens only between frames, so [`HdrSurfaces::state`] read while
//! building a viewport's UI always describes the surface that UI is painted
//! into. A paint callback in that viewport must build its pipeline for
//! [`HdrTarget::format`] when the state is [`HdrState::Active`].

use egui::{ViewportId, ViewportIdMap, mutex::Mutex};

/// Format of an extended-range surface.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Colour space of an extended-range surface: linear BT.709, where `1.0` is
/// the reference white of the colour space and values above it are brighter.
pub const HDR_COLOR_SPACE: wgpu::SurfaceColorSpace = wgpu::SurfaceColorSpace::ExtendedSrgbLinear;

/// What an extended-range viewport surface is drawing into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrTarget {
    /// Surface texture format, always [`HDR_FORMAT`].
    pub format: wgpu::TextureFormat,

    /// The linear value the system shows as SDR white. `1.0` on Apple EDR;
    /// on Windows scRGB, where `1.0` is fixed at 80 nits, the SDR white level
    /// divided by 80. egui's own output is multiplied by this.
    pub sdr_white: f32,

    /// The brightest value the display can show right now, as a multiple of
    /// SDR white. `1.0` means no headroom at this moment.
    pub headroom: f32,
}

/// Dynamic range of one viewport's surface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum HdrState {
    /// An ordinary SDR surface, and none was asked for.
    #[default]
    Off,

    /// Asked for, but not available: the surface does not offer
    /// [`HDR_FORMAT`] in [`HDR_COLOR_SPACE`].
    Unsupported,

    /// Asked for, and not yet in effect: the surface is still SDR for the frame
    /// being built.
    Pending,

    /// The viewport's surface is extended range.
    Active(HdrTarget),
}

#[derive(Default)]
struct Entry {
    wanted: bool,
    state: HdrState,
}

/// Per-viewport extended-range requests, shared between the app and the painter.
#[derive(Default)]
pub struct HdrSurfaces {
    entries: Mutex<ViewportIdMap<Entry>>,
}

impl HdrSurfaces {
    /// Ask for an extended-range surface for `viewport`, or give one back.
    ///
    /// Takes effect after the viewport's next presented frame. Requesting the
    /// state already in effect does nothing.
    pub fn request(&self, viewport: ViewportId, wanted: bool) {
        let mut entries = self.entries.lock();
        let entry = entries.entry(viewport).or_default();
        entry.wanted = wanted;
        if wanted && entry.state == HdrState::Off {
            entry.state = HdrState::Pending;
        }
    }

    /// The surface the UI being built for `viewport` will be painted into.
    pub fn state(&self, viewport: ViewportId) -> HdrState {
        self.entries
            .lock()
            .get(&viewport)
            .map_or(HdrState::Off, |entry| entry.state)
    }

    pub(crate) fn wanted(&self, viewport: ViewportId) -> bool {
        self.entries
            .lock()
            .get(&viewport)
            .is_some_and(|entry| entry.wanted)
    }

    pub(crate) fn set_state(&self, viewport: ViewportId, state: HdrState) {
        let mut entries = self.entries.lock();
        let entry = entries.entry(viewport).or_default();
        // A request still waiting for its first frame stays pending.
        entry.state = if state == HdrState::Off && entry.wanted {
            HdrState::Pending
        } else {
            state
        };
    }

    pub(crate) fn retain(&self, keep: impl Fn(&ViewportId) -> bool) {
        self.entries.lock().retain(|id, _| keep(id));
    }
}

/// Whether `capabilities` offer an extended-range surface.
pub fn supports_hdr(capabilities: &wgpu::SurfaceCapabilities) -> bool {
    capabilities.format_capabilities.iter().any(|format| {
        format.format == HDR_FORMAT
            && format
                .color_spaces
                .contains(wgpu::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR)
    })
}

/// SDR white and headroom of the display a surface is on.
pub fn hdr_target(info: &wgpu::DisplayHdrInfo) -> HdrTarget {
    // Windows reports absolute nits and fixes scRGB 1.0 at 80 nits; Apple EDR
    // reports only multipliers over SDR white, which it shows at 1.0. An SDR
    // Windows desktop shows scRGB 1.0 as its white.
    let sdr_white = if info.coarse.and_then(|c| c.high_dynamic_range) == Some(false) {
        1.0
    } else {
        info.luminance
            .and_then(|l| l.sdr_white_nits)
            .filter(|nits| nits.is_finite() && *nits > 0.0)
            .map_or(1.0, |nits| nits / 80.0)
    };
    HdrTarget {
        format: HDR_FORMAT,
        sdr_white,
        headroom: info.tone_map_headroom().unwrap_or(1.0).max(1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_pending_until_the_painter_switches_and_stays_pending_across_a_reset() {
        let surfaces = HdrSurfaces::default();
        let id = ViewportId::from_hash_of("export");
        assert_eq!(surfaces.state(id), HdrState::Off);
        surfaces.request(id, true);
        assert_eq!(surfaces.state(id), HdrState::Pending);
        // A surface recreated while still SDR keeps the request waiting.
        surfaces.set_state(id, HdrState::Off);
        assert_eq!(surfaces.state(id), HdrState::Pending);
        let target = HdrTarget {
            format: HDR_FORMAT,
            sdr_white: 1.0,
            headroom: 4.0,
        };
        surfaces.set_state(id, HdrState::Active(target));
        // Giving it back keeps the surface extended until the painter switches.
        surfaces.request(id, false);
        assert_eq!(surfaces.state(id), HdrState::Active(target));
        assert!(!surfaces.wanted(id));
        surfaces.set_state(id, HdrState::Off);
        assert_eq!(surfaces.state(id), HdrState::Off);
    }

    #[test]
    fn windows_scrgb_scales_egui_to_the_sdr_white_level_and_apple_edr_does_not() {
        let windows = wgpu::DisplayHdrInfo {
            luminance: Some(wgpu::DisplayLuminance {
                max_nits: Some(1000.0),
                sdr_white_nits: Some(240.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let target = hdr_target(&windows);
        assert!((target.sdr_white - 3.0).abs() < 1e-6);
        assert!((target.headroom - 1000.0 / 240.0).abs() < 1e-5);

        let apple = wgpu::DisplayHdrInfo {
            headroom: Some(wgpu::DisplayHeadroom {
                current: Some(5.5),
                ..Default::default()
            }),
            ..Default::default()
        };
        let target = hdr_target(&apple);
        assert_eq!((target.sdr_white, target.headroom), (1.0, 5.5));

        let unknown = hdr_target(&wgpu::DisplayHdrInfo::default());
        assert_eq!((unknown.sdr_white, unknown.headroom), (1.0, 1.0));
    }
}
