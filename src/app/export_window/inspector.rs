//! Window-local navigation. Only the output settings are persisted.
use super::{
    Camera, Config, Motion, Notice, PAPER_PRESETS, PanEdit, Preset, ProjectionMode, Window,
    hdr_levels, motion_slider, theme, ui_kit,
};
use crate::i18n::tr;
use crate::{
    app::{
        MeterReadout, lyric_ui, pages,
        panel::{self, Switch},
        settings_rows as rows,
        shell::TOP_BAND,
    },
    export::config::{AudioMode, AudioTrack, Curve, Levels, Quality, SIZES, Sound},
    lyrics::Mode,
    ui_kit::menu,
};
use eframe::egui::{self, RichText, Ui, vec2};
use rows::Style;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Tab {
    Scene,
    Color,
    Output,
}

/// Selections whose buttons stay visible even when a particular choice
/// cannot be used with this source or range.
fn strip<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, String)],
    enabled: impl Fn(T) -> bool,
) -> bool {
    let band = panel::line(ui);
    let before = *current;
    for (i, (value, label)) in items.iter().enumerate() {
        let slot = rows::part(band, i, items.len());
        if i > 0 {
            pages::vline(
                ui.painter(),
                slot.left(),
                slot.top(),
                slot.bottom(),
                theme::RULE_SOFT,
            );
        }
        if rows::action(
            ui,
            slot,
            label,
            Style::Choice(before == *value),
            enabled(*value),
        )
        .clicked()
        {
            *current = *value;
        }
    }
    *current != before
}

fn heading_action(ui: &mut Ui, title: &str, action: &str) -> bool {
    let row = rows::band(ui, 36.);
    ui.painter()
        .rect_filled(row.with_max_y(row.bottom() - 1.), 0., theme::SIDE);
    let [title_cell, button] = rows::tail(ui, row, panel::label_width(row.width()).max(108.));
    rows::text(ui, title_cell, &title.to_uppercase(), theme::LABEL);
    rows::action(ui, button, action, Style::Plain, true).clicked()
}

pub(super) fn note(ui: &mut Ui, message: &str) {
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(message).size(11.).color(theme::LABEL)).wrap());
        });
    ui_kit::hairline(ui);
}

impl Window {
    pub(in crate::app) fn settings_panel(
        &mut self,
        root: &mut Ui,
        c: &mut Config,
        supports_msaa: impl Fn(u32) -> bool,
        live_camera: Camera,
    ) {
        let busy = self.job.is_some();
        egui::Panel::right("export-controls")
            .exact_size((root.available_width() * 0.4).min(430.))
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(theme::SURFACE))
            .show(root, |ui| {
                ui_kit::compact_controls(ui);
                let area = ui.max_rect();
                pages::vline(
                    ui.painter(),
                    area.left() + 1.,
                    area.top(),
                    area.bottom(),
                    theme::RULE,
                );
                let area = area.with_min_x(area.left() + 1.);
                let status = panel::header(
                    ui,
                    area,
                    &tr::export_settings(),
                    &mut self.tab,
                    &[
                        (Tab::Scene, tr::export_tab_scene()),
                        (Tab::Color, tr::export_tab_color()),
                        (Tab::Output, tr::export_tab_output()),
                    ],
                );
                let summary = if c.hdr {
                    format!("{} nit", c.peak)
                } else {
                    "SDR".to_owned()
                };
                ui.painter().text(
                    status.center(),
                    egui::Align2::CENTER_CENTER,
                    summary,
                    egui::FontId::monospace(11.5),
                    if c.hdr {
                        theme::ACCENT_TEXT
                    } else {
                        theme::LABEL
                    },
                );
                let body = area.with_min_y(area.top() + TOP_BAND);
                let mut content = rows::child(ui, body);
                if busy {
                    content.disable();
                }
                let scroll = egui::ScrollArea::vertical()
                    .id_salt(("export-settings", self.tab))
                    .auto_shrink([false, false]);
                rows::scroll(&mut content, scroll, |ui| {
                    ui.set_width(body.width());
                    ui_kit::ruled(|| match self.tab {
                        Tab::Scene => self.scene_controls(ui, c, live_camera),
                        Tab::Color => self.color_controls(ui, c),
                        Tab::Output => self.output_controls(ui, c, &supports_msaa),
                    });
                });
            });
        if c.motion != Motion::Pan || c.lyrics.mode == Mode::Page {
            self.finish_pan(c, false);
        }
    }

    fn scene_controls(&mut self, ui: &mut Ui, c: &mut Config, live_camera: Camera) {
        if c.lyrics.mode != Mode::Page {
            self.camera_controls(ui, c, live_camera);
            self.stage_controls(ui, c);
        }
        self.lyric_controls(ui, c);
    }

    fn camera_controls(&mut self, ui: &mut Ui, c: &mut Config, live_camera: Camera) {
        if heading_action(ui, &tr::export_camera(), &tr::export_sync_camera()) {
            self.stage.camera = live_camera;
        }
        // The listener sees in perspective, whatever the view outside is set to.
        let listener = self.stage.camera.is_listener();
        let mut persp =
            listener || self.stage.camera.projection_mode() == ProjectionMode::Perspective;
        let (_, projection) = panel::row(ui, &tr::export_projection());
        if rows::choices(
            ui,
            projection,
            "projection",
            &mut persp,
            &[(false, tr::export_ortho()), (true, tr::export_persp())],
            !listener,
        ) {
            self.stage.camera.toggle_projection();
        }
        let (_, views) = panel::row(ui, &tr::export_view_presets());
        for (i, (preset, label)) in [
            (Preset::Iso, tr::export_view_iso()),
            (Preset::Back, tr::export_view_back()),
            (Preset::Side, tr::export_view_side()),
            (Preset::Top, tr::export_view_top()),
            (Preset::Listener, tr::export_view_listener()),
        ]
        .into_iter()
        .enumerate()
        {
            let style = if preset == Preset::Listener {
                Style::Choice(listener)
            } else {
                Style::Plain
            };
            if rows::action(ui, rows::part(views, i, 5), &label, style, true).clicked() {
                self.stage
                    .camera
                    .apply_preset(preset, c.size[0] as f32 / c.size[1] as f32);
                self.stage.camera.advance(1.);
                if preset == Preset::Listener {
                    self.stage.camera.look([0.; 3]);
                }
            }
        }
        if listener && c.audio_mode.binaural() {
            note(ui, &tr::export_listener_note());
        }
        if strip(
            ui,
            &mut c.motion,
            &[
                (Motion::Static, tr::export_motion_static()),
                (Motion::Sway, tr::export_motion_sway()),
                (Motion::Orbit, tr::export_motion_orbit()),
                (Motion::Pan, tr::export_motion_pan()),
            ],
            |_| true,
        ) {
            self.finish_pan(c, false);
        }
        match c.motion {
            Motion::Static => note(ui, &tr::export_drag_view()),
            Motion::Sway => {
                motion_slider(ui, &mut c.sway[0], 0.0..=60., &tr::export_sway_yaw());
                motion_slider(ui, &mut c.sway[1], 0.0..=20., &tr::export_sway_pitch());
                motion_slider(ui, &mut c.sway_period, 4.0..=60., &tr::export_period());
                panel::choices(
                    ui,
                    &tr::export_curve(),
                    &mut c.curve,
                    &[
                        (Curve::Sine, tr::export_curve_sine()),
                        (Curve::EaseSquared, tr::export_curve_ease()),
                        (Curve::Linear, tr::export_curve_linear()),
                    ],
                );
            }
            Motion::Orbit => {
                motion_slider(ui, &mut c.orbit_period, 12.0..=120., &tr::export_period());
                motion_slider(ui, &mut c.orbit_pitch, 0.0..=18., &tr::export_pitch_wave());
                panel::toggle(ui, &tr::export_clockwise(), &mut c.clockwise);
            }
            Motion::Pan => self.pan_controls(ui, c),
        }
    }

    fn pan_controls(&mut self, ui: &mut Ui, c: &mut Config) {
        for (index, label) in [tr::export_edit_start(), tr::export_edit_end()]
            .into_iter()
            .enumerate()
        {
            let editing = self
                .editing_pan
                .as_ref()
                .is_some_and(|e| e.endpoint == index);
            let [az, el] = c.pan[index];
            let (_, buttons) = panel::row(ui, &format!("{az:+.0}° / {el:+.0}°"));
            if editing {
                if rows::action(ui, buttons, &tr::export_use_angle(), Style::Primary, true)
                    .clicked()
                {
                    self.finish_pan(c, true);
                }
            } else {
                let [view, edit] = rows::cut(ui, buttons, buttons.width() * 0.4);
                if rows::action(
                    ui,
                    view,
                    &tr::export_view(),
                    Style::Plain,
                    self.editing_pan.is_none(),
                )
                .clicked()
                {
                    self.playing = false;
                    self.carry = 0.;
                    self.frame = if index == 0 {
                        0
                    } else {
                        self.timeline(c).frame_count().saturating_sub(1)
                    };
                }
                if rows::action(ui, edit, &label, Style::Plain, true).clicked() {
                    self.begin_pan(c, index);
                }
            }
        }
        let swap = panel::line(ui);
        if rows::action(
            ui,
            swap,
            &tr::export_swap(),
            Style::Plain,
            self.editing_pan.is_none(),
        )
        .clicked()
        {
            c.pan.swap(0, 1);
        }
    }

    pub(super) fn begin_pan(&mut self, c: &Config, endpoint: usize) {
        let original = self
            .editing_pan
            .as_ref()
            .map_or(self.stage.camera, |edit| edit.original);
        self.editing_pan = Some(PanEdit { endpoint, original });
        let [az, el] = c.pan[endpoint];
        self.stage.camera = original.with_angles(az, el);
        self.playing = false;
        self.carry = 0.;
    }

    pub(super) fn finish_pan(&mut self, c: &mut Config, confirm: bool) {
        let Some(edit) = self.editing_pan.take() else {
            return;
        };
        if confirm {
            let draft = self.stage.camera;
            c.pan[edit.endpoint] = [draft.azimuth_degrees(), draft.elevation_degrees()];
            // Projection and zoom are shared by both endpoints. The static
            // view keeps its original angles when leaving Pan.
            self.stage.camera = draft.with_angles(
                edit.original.azimuth_degrees(),
                edit.original.elevation_degrees(),
            );
        } else {
            self.stage.camera = edit.original;
        }
    }

    fn stage_controls(&self, ui: &mut Ui, c: &mut Config) {
        panel::section(ui, &tr::export_overlays());
        let hidden = self.stage.lyric_style(c).hides_objects();
        if hidden {
            note(ui, &tr::export_objects_hidden());
        }
        let row = panel::line(ui);
        let ids = c.labels;
        for (i, (label, on, hint, enabled)) in [
            (
                tr::export_object_ids(),
                &mut c.labels,
                tr::export_object_ids_hint(),
                !hidden,
            ),
            (
                "+ dB".into(),
                &mut c.db,
                tr::export_include_level(),
                !hidden && ids,
            ),
            (
                tr::export_trails(),
                &mut c.trails,
                tr::export_trails_hint(),
                !hidden,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if rows::action(
                ui,
                rows::part(row, i, 3),
                &label,
                Style::Choice(*on),
                enabled,
            )
            .on_hover_text(hint)
            .clicked()
            {
                *on = !*on;
            }
        }
        panel::toggle(ui, &tr::export_meters(), &mut c.meters);
        if c.meters {
            panel::choices(
                ui,
                &tr::export_meter_position(),
                &mut c.right,
                &[(false, tr::export_bottom()), (true, tr::export_right())],
            );
            panel::choices(
                ui,
                &tr::export_meter_unit(),
                &mut c.readout,
                &[
                    (MeterReadout::Momentary, "LUFS-M".into()),
                    (MeterReadout::Fast, tr::export_fast()),
                ],
            );
        }
        let (hud, room) = (tr::export_hud(), tr::export_room());
        let room = Switch {
            name: &room,
            on: &mut c.room,
            enabled: self.stage.room.is_some(),
        };
        panel::toggles(ui, [Switch::new(&hud, &mut c.hud), room]);
        if self.stage.camera.is_listener() {
            panel::toggle(ui, &tr::export_plan(), &mut c.plan);
        }
    }

    fn lyric_controls(&self, ui: &mut Ui, c: &mut Config) {
        if self.lyrics.pending() {
            ui.weak(tr::export_loading_lyrics());
            return;
        }
        let Some(assets) = &self.stage.assets else {
            return;
        };
        if assets.art.is_none() && assets.lyrics.is_none() {
            return;
        }
        panel::section(ui, &tr::export_lyrics_cover());
        c.lyrics.controls(ui, Some(assets));
        if assets.art.is_some() && !c.lyrics.mode.full() && !c.lyrics.cover_on_stage() {
            panel::toggle(ui, &tr::export_cover_badge(), &mut c.cover_badge);
        }
        if c.lyrics.mode != Mode::Off
            && let Some(doc) = &assets.lyrics
        {
            if doc.timed {
                panel::section(ui, &tr::export_timing_offset());
                let row = panel::line(ui);
                panel::inline(ui, row.shrink2(vec2(8., 0.)), |ui| {
                    lyric_ui::offset_controls(ui, &mut c.lyric_offset);
                });
            } else {
                panel::section(ui, &tr::export_static_line());
                let row = panel::line(ui);
                panel::inline(ui, row.shrink2(vec2(8., 0.)), |ui| {
                    lyric_ui::plain_pager(ui, &mut c.lyric_page, doc.lines.len());
                });
            }
        }
    }

    fn color_controls(&self, ui: &mut Ui, c: &mut Config) {
        panel::section(ui, &tr::export_color_pipeline());
        let hdr = if c.prores {
            "HDR · HLG"
        } else {
            "Dolby Vision 8.4 · HLG"
        };
        strip(
            ui,
            &mut c.hdr,
            &[(false, "SDR · Rec.709".into()), (true, hdr.into())],
            |_| true,
        );
        if !c.hdr {
            note(ui, &tr::export_sdr_note());
            return;
        }
        panel::choices(
            ui,
            &tr::export_peak(),
            &mut c.peak,
            &[
                (400, "400 nit".into()),
                (600, "600 nit".into()),
                (1000, "1000 nit".into()),
            ],
        );
        let mut paper = if c.levels.stage == c.levels.panel() {
            c.levels.stage
        } else {
            0
        };
        let (caption, body) = panel::row(ui, &tr::export_paper());
        caption.on_hover_text(tr::export_paper_hint());
        if rows::choices(
            ui,
            body,
            "paper-preset",
            &mut paper,
            &PAPER_PRESETS.map(|(v, s)| (v, s.to_owned())),
            true,
        ) {
            c.levels.stage = paper;
            c.levels.panel = paper;
        }
        if heading_action(ui, &tr::export_element_levels(), &tr::export_reset_levels()) {
            c.levels = Levels::default();
        }
        hdr_levels(ui, c, &self.stage);
    }

    fn output_controls(
        &mut self,
        ui: &mut Ui,
        c: &mut Config,
        supports_msaa: &impl Fn(u32) -> bool,
    ) {
        panel::section(ui, &tr::export_presets());
        for row in PRESETS.as_chunks::<2>().0 {
            ui.columns(2, |cols| {
                for (ui, preset) in cols.iter_mut().zip(row) {
                    if preset.button(ui) {
                        preset.apply(c);
                        self.sync_extension(c);
                        self.message = Notice::Applied(preset.name);
                    }
                }
            });
        }
        self.video_controls(ui, c);
        self.audio_controls(ui, c);
        advanced_encoder(ui, c, supports_msaa);
    }

    fn sync_extension(&mut self, c: &Config) {
        self.path
            .set_extension(if c.prores { "mov" } else { "mp4" });
    }

    fn video_controls(&mut self, ui: &mut Ui, c: &mut Config) {
        panel::section(ui, &tr::export_video_format());
        if strip(
            ui,
            &mut c.prores,
            &[
                (false, "MP4 · HEVC Main 10".into()),
                (true, "MOV · ProRes 422".into()),
            ],
            |_| true,
        ) {
            self.sync_extension(c);
            if c.prores && c.mp4_audio == Sound::Flac {
                c.mov_audio = Sound::Alac;
                self.message = Notice::MovLossless;
            }
        }
        let (_, cell) = panel::row(ui, &tr::export_resolution());
        let current = resolution(c.size);
        rows::dropdown(ui, cell, "export-resolution", &current, true, |ui| {
            menu::values(ui, &mut c.size, SIZES.map(|size| (size, resolution(size))));
        });
        panel::choices(
            ui,
            &tr::export_frame_rate(),
            &mut c.fps,
            &[
                (30, "30 fps".into()),
                (60, "60 fps".into()),
                (120, "120 fps".into()),
            ],
        );
        if !c.prores {
            panel::choices(
                ui,
                &tr::export_quality(),
                &mut c.quality,
                &[
                    (Quality::Standard, tr::export_quality_standard()),
                    (Quality::High, tr::export_quality_high()),
                    (Quality::Archival, tr::export_quality_archival()),
                ],
            );
        }
    }

    pub(super) fn audio_mode(&self, config: &Config) -> AudioMode {
        if config.audio_mode.original() && (self.clip || self.source.path().is_none()) {
            AudioMode::Binaural
        } else {
            config.audio_mode
        }
    }

    fn audio_controls(&self, ui: &mut Ui, c: &mut Config) {
        panel::section(ui, &tr::export_audio_track());
        let available = !self.clip && self.source.path().is_some();
        let mut mode = self.audio_mode(c);
        let modes = [
            (AudioMode::Binaural, tr::export_audio_binaural()),
            (AudioMode::Original, tr::export_audio_original()),
            (AudioMode::Dual, tr::export_audio_dual()),
            (AudioMode::VideoOnly, tr::export_audio_video_only()),
        ];
        if strip(ui, &mut mode, &modes, |option| {
            available || !option.original()
        }) {
            c.audio_mode = mode;
        }
        if !available {
            note(
                ui,
                &if self.source.path().is_none() {
                    tr::export_demo_no_original()
                } else {
                    tr::export_original_needs_full_range()
                },
            );
        }
        if mode == AudioMode::Dual {
            track_order(ui, c);
        }
        if mode.original() {
            note(
                ui,
                &if mode.binaural() {
                    tr::export_original_copied()
                } else {
                    tr::export_original_only()
                },
            );
        }
        if !mode.binaural() {
            return;
        }
        let (_, renderer) = panel::row(ui, &tr::export_renderer());
        let engine = match self.audio.binaural_renderer {
            crate::backend::BinauralRenderer::SafHrtf => tr::engine_saf_hrtf(),
            crate::backend::BinauralRenderer::Room => tr::engine_room(),
        };
        rows::text(ui, renderer, &engine, theme::TEXT);
        let audio = if c.prores {
            &mut c.mov_audio
        } else {
            &mut c.mp4_audio
        };
        let codecs = [
            (Sound::Aac, "AAC 320k".into()),
            (Sound::Alac, "ALAC 24".into()),
            (Sound::Flac, "FLAC 24".into()),
        ];
        panel::choices(
            ui,
            &tr::export_codec(),
            audio,
            if c.prores { &codecs[..2] } else { &codecs },
        );
        let (hptf, normalize) = (tr::export_include_hptf(), tr::export_normalize());
        let hptf = Switch {
            name: &hptf,
            on: &mut c.headphones,
            enabled: self.audio.headphones.ready(),
        };
        let normalize = Switch::new(&normalize, &mut c.normalize);
        panel::toggles(ui, [hptf, normalize]);
    }
}

fn track_order(ui: &mut Ui, c: &mut Config) {
    // The default follows audio content even when the two tracks swap.
    for (kind, label) in [
        (AudioTrack::Binaural, tr::export_audio_binaural()),
        (AudioTrack::Original, tr::export_audio_original()),
    ] {
        panel::choices(
            ui,
            &label,
            &mut c.first_audio,
            &[
                (kind, tr::export_track_1()),
                (kind.other(), tr::export_track_2()),
            ],
        );
    }
    let (_, default_cell) = panel::row(ui, &tr::export_default_track());
    rows::choices(
        ui,
        default_cell,
        "default-audio-track",
        &mut c.default_audio,
        &[
            (AudioTrack::Binaural, tr::export_audio_binaural()),
            (AudioTrack::Original, tr::export_audio_original()),
        ],
        c.alternate_group,
    );
    panel::toggle(ui, &tr::export_alternate_group(), &mut c.alternate_group);
}

fn resolution([w, h]: [u32; 2]) -> String {
    let ratio = match w.cmp(&h) {
        std::cmp::Ordering::Greater => "16:9",
        std::cmp::Ordering::Equal => "1:1",
        std::cmp::Ordering::Less => "9:16",
    };
    format!("{w} × {h}  ({ratio})")
}

fn advanced_encoder(ui: &mut Ui, c: &mut Config, supports_msaa: &impl Fn(u32) -> bool) {
    let encoder = if c.prores {
        "ProRes".to_owned()
    } else if c.software {
        "x265".to_owned()
    } else {
        tr::export_encoder_auto()
    };
    let summary = tr::export_advanced(encoder, c.samples);
    ui_kit::card_flush(ui, |ui| {
        egui::CollapsingHeader::new(RichText::new(summary).size(11.5).strong())
            .id_salt("export-advanced")
            .show_background(true)
            .icon(|ui, openness, response| {
                ui_kit::paint_disclosure_icon(
                    ui,
                    response,
                    response.rect.center(),
                    openness >= 0.5,
                );
            })
            .show_unindented(ui, |ui| {
                let (_, options) = panel::row(ui, "MSAA");
                for (i, n) in [4, 8].into_iter().enumerate() {
                    if rows::action(
                        ui,
                        rows::part(options, i, 2),
                        &format!("{n}×"),
                        Style::Choice(c.samples == n),
                        supports_msaa(n),
                    )
                    .clicked()
                    {
                        c.samples = n;
                    }
                }
                if !c.prores {
                    panel::choices(
                        ui,
                        "HEVC",
                        &mut c.software,
                        &[
                            (false, tr::export_hardware_first()),
                            (true, tr::export_external_x265()),
                        ],
                    );
                    let (_, field) = panel::row(ui, "ffmpeg");
                    let [edit, browse] = rows::tail(ui, field, 78.);
                    let mut path = c.ffmpeg.to_string_lossy().into_owned();
                    let mut input = rows::child(ui, edit);
                    if input
                        .put(
                            edit.shrink(4.),
                            egui::TextEdit::singleline(&mut path).desired_width(f32::INFINITY),
                        )
                        .changed()
                    {
                        c.ffmpeg = path.into();
                    }
                    if rows::action(ui, browse, &tr::export_browse(), Style::Plain, true).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_file()
                    {
                        c.ffmpeg = path;
                    }
                }
            });
    });
}

struct ExportPreset {
    /// Worded when drawn; a function so the presets can stay a constant.
    name: fn() -> String,
    detail: &'static str,
    size: [u32; 2],
    prores: bool,
    hdr_peak: Option<u32>,
}
const PRESETS: [ExportPreset; 4] = [
    ExportPreset {
        name: tr::export_preset_web,
        detail: "HEVC · AAC 320k",
        size: [1920, 1080],
        prores: false,
        hdr_peak: None,
    },
    ExportPreset {
        name: tr::export_preset_dolby,
        detail: "600 nit · ALAC 24",
        size: [3840, 2160],
        prores: false,
        hdr_peak: Some(600),
    },
    ExportPreset {
        name: tr::export_preset_vertical,
        detail: "1080 × 1920 · 60 SDR",
        size: [1080, 1920],
        prores: false,
        hdr_peak: None,
    },
    ExportPreset {
        name: tr::export_preset_master,
        detail: "4K60 HLG · ALAC 24",
        size: [3840, 2160],
        prores: true,
        hdr_peak: Some(1000),
    },
];

impl ExportPreset {
    fn button(&self, ui: &mut Ui) -> bool {
        let mut text = egui::text::LayoutJob::default();
        let name = (self.name)();
        for (label, size, color) in [
            (name.as_str(), 11.5, theme::INK),
            ("\n", 10., theme::MUTED),
            (self.detail, 10., theme::MUTED),
        ] {
            text.append(
                label,
                0.,
                egui::TextFormat::simple(egui::FontId::proportional(size), color),
            );
        }
        ui.add_sized([ui.available_width(), 46.], egui::Button::new(text))
            .clicked()
    }
    fn apply(&self, c: &mut Config) {
        c.size = self.size;
        c.fps = 60;
        c.hdr = self.hdr_peak.is_some();
        if let Some(peak) = self.hdr_peak {
            c.peak = peak;
        }
        c.prores = self.prores;
        if self.prores {
            c.mov_audio = Sound::Alac;
        } else {
            c.quality = Quality::High;
            c.mp4_audio = if c.hdr { Sound::Alac } else { Sound::Aac };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Assets, LyricsDocument, Style, TrackArtwork};
    use std::sync::Arc;

    fn card_context() -> egui::Context {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        ctx
    }

    fn draw_card(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        mut draw: impl FnMut(&mut Ui),
    ) -> Vec<(String, egui::Pos2)> {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(276., 1400.));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |ui| {
                ui_kit::compact_controls(ui);
                draw(ui);
                assert!(
                    ui.min_rect().right() <= bounds.right() + 1.,
                    "card bounds: {:?}",
                    ui.min_rect()
                );
            },
        );
        out.textures_delta.clear();
        let mut text = Vec::new();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = t.visual_bounding_rect();
                if r.is_positive() {
                    assert!(
                        bounds.expand(1.).contains_rect(r),
                        "{} at {r:?}",
                        t.galley.text()
                    );
                }
                // Ruled cells centre the actual glyphs, including descenders.
                text.push((t.galley.text().to_owned(), r.center()));
            }
        }
        text
    }

    fn click(ctx: &egui::Context, label: &str, index: usize, mut draw: impl FnMut(&mut Ui)) {
        let text = draw_card(ctx, vec![], &mut draw);
        let pos = text
            .iter()
            .filter(|(s, _)| s == label)
            .nth(index)
            .unwrap_or_else(|| panic!("missing {label}[{index}] in {text:?}"))
            .1;
        for pressed in [true, false] {
            draw_card(
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                &mut draw,
            );
        }
    }

    #[test]
    fn dual_track_buttons_swap_the_pair_and_keep_the_default_by_content() {
        use crate::{decoder::PlaybackSource, media::MediaSource};
        use std::path::Path;
        let ctx = card_context();
        let mut window = super::super::tests::window();
        window.source = PlaybackSource::Media(MediaSource::new(Path::new("sample.ec3")));
        let mut c = Config::default();
        click(&ctx, "Dual", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.audio_mode, AudioMode::Dual);
        let text = draw_card(&ctx, vec![], |ui| window.audio_controls(ui, &mut c));
        let positions = |label: &str| {
            text.iter()
                .filter_map(|(s, pos)| (s == label).then_some(*pos))
                .collect::<Vec<_>>()
        };
        let first = positions("Track 1");
        let second = positions("Track 2");
        assert_eq!((first.len(), second.len()), (2, 2));
        for i in 0..2 {
            assert!(
                first[i].x < second[i].x && (first[i].y - second[i].y).abs() < 1.,
                "{text:?}"
            );
        }
        assert!(
            (positions("Binaural")[0].y - positions("Video only")[0].y).abs() < 1.,
            "{text:?}"
        );
        // Move Binaural to track 2, then use the Original row to move it back.
        click(&ctx, "Track 2", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.first_audio, AudioTrack::Original);
        assert_eq!(c.default_audio, AudioTrack::Binaural);
        click(&ctx, "Track 2", 1, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.first_audio, AudioTrack::Binaural);
        click(&ctx, "Original", 2, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.default_audio, AudioTrack::Original);
        assert_eq!(c.first_audio, AudioTrack::Binaural);
        assert!(c.alternate_group);
        click(&ctx, "Alternate audio group", 0, |ui| {
            window.audio_controls(ui, &mut c);
        });
        assert!(!c.alternate_group);
        click(&ctx, "Binaural", 2, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(
            c.default_audio,
            AudioTrack::Original,
            "default track stays unchanged while alternate group is off"
        );
        click(&ctx, "Alternate audio group", 0, |ui| {
            window.audio_controls(ui, &mut c);
        });
        assert!(c.alternate_group);

        window.clip = true;
        click(&ctx, "Original", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(window.audio_mode(&c), AudioMode::Binaural);
        assert_eq!(c.audio_mode, AudioMode::Dual);
        window.clip = false;
        assert_eq!(window.audio_mode(&c), AudioMode::Dual);
        assert_eq!(c.default_audio, AudioTrack::Original);
        window.source = PlaybackSource::Demo;
        assert_eq!(window.audio_mode(&c), AudioMode::Binaural);
        click(&ctx, "Video only", 0, |ui| {
            window.audio_controls(ui, &mut c);
        });
        click(&ctx, "Dual", 0, |ui| window.audio_controls(ui, &mut c));
        assert_eq!(c.audio_mode, AudioMode::VideoOnly);
    }

    #[test]
    fn the_listeners_view_is_one_of_five_and_brings_its_note_and_its_plan() {
        let ctx = card_context();
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let mut window = super::super::tests::window();
                let mut c = Config::default();
                let outside = window.stage.camera.projection_mode();
                let press = |window: &mut Window, c: &mut Config, label: String| {
                    click(&ctx, &label, 0, |ui| {
                        window.camera_controls(ui, c, Camera::default());
                        window.stage_controls(ui, c);
                    });
                    draw_card(&ctx, vec![], |ui| {
                        window.camera_controls(ui, c, Camera::default());
                        window.stage_controls(ui, c);
                    })
                };
                let has = |text: &[(String, egui::Pos2)], label: &str| {
                    text.iter()
                        .any(|(shown, _)| shown.replace(['\n', ' '], "") == label.replace(' ', ""))
                };

                let text = press(&mut window, &mut c, tr::export_view_listener());
                assert!(window.stage.camera.is_listener());
                // It is there at once: the preview is no place to fly in.
                assert!((window.stage.camera.entered() - 1.).abs() < 1e-6);
                assert!(has(&text, &tr::export_listener_note()), "{text:?}");
                assert!(c.plan && has(&text, &tr::export_plan()), "{text:?}");
                press(&mut window, &mut c, tr::export_plan());
                assert!(!c.plan);
                // A track without the binaural mix has nobody to turn.
                c.audio_mode = AudioMode::Original;
                let text = press(&mut window, &mut c, tr::export_ortho());
                assert!(!has(&text, &tr::export_listener_note()));
                assert_eq!(window.stage.camera.projection_mode(), outside);

                let text = press(&mut window, &mut c, tr::export_view_back());
                assert!(!window.stage.camera.is_listener());
                assert!(!has(&text, &tr::export_plan()));
            });
        }
    }

    #[test]
    fn lyric_controls_fit_the_smallest_export_card_and_edit_a_local_offset() {
        let ctx = card_context();
        let mut window = super::super::tests::window();
        window.stage.assets = Some(Arc::new(Assets {
            lyrics: LyricsDocument::parse(b"[00:00]line"),
            art: Some(Arc::new(TrackArtwork {
                size: [1, 1],
                rgba: vec![255; 4],
            })),
            ..Assets::default()
        }));
        let mut c = Config {
            lyrics: Style {
                mode: Mode::Screen,
                ..Style::default()
            },
            lyric_offset: -599_500,
            ..Config::default()
        };
        for label in ["Typography & motion", "+500"] {
            click(&ctx, label, 0, |ui| window.lyric_controls(ui, &mut c));
        }
        assert_eq!(c.lyric_offset, -599_000);

        // Switching languages must leave the expanded section open.
        crate::i18n::with_language(crate::i18n::Language::SimplifiedChinese, || {
            let text = draw_card(&ctx, vec![], |ui| window.lyric_controls(ui, &mut c));
            assert!(text.iter().any(|(label, _)| label == "字体与动效"));
            assert!(text.iter().any(|(label, _)| label == "字体"));
        });
    }
}
