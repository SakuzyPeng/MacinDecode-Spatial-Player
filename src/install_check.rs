use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::library::{LibraryController, Notice};
use crate::preferences::{AppPreferences, DataDirectory};

#[derive(Default)]
pub struct Options {
    pub directory: Option<PathBuf>,
    pub check: bool,
    pub smoke: bool,
}
impl Options {
    pub fn parse() -> Result<Self, String> {
        let mut options = Self::default();
        let mut arguments = std::env::args_os().skip(1);
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--data-dir") => {
                    options.directory =
                        Some(arguments.next().ok_or("--data-dir requires a path")?.into());
                }
                Some("--check-install") => options.check = true,
                Some("--smoke-test") => options.smoke = true,
                _ => return Err(format!("Unknown argument: {}", argument.to_string_lossy())),
            }
        }
        if (options.check || options.smoke) && options.directory.is_none() {
            return Err("Installation checks require an isolated --data-dir".into());
        }
        if options.check && options.smoke {
            return Err("Run installation and window checks separately".into());
        }
        Ok(options)
    }
}

fn load(directory: Arc<DataDirectory>) -> Result<(LibraryController, AppPreferences), String> {
    let context = eframe::egui::Context::default();
    let mut library = LibraryController::new(directory, AppPreferences::default(), context);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut preferences = None;
    loop {
        for notice in library.poll() {
            if let Notice::Boot(saved, _) = notice {
                preferences = Some(*saved);
            }
        }
        if let Some(error) = &library.error {
            return Err(error.clone());
        }
        if library.ready {
            return Ok((library, preferences.ok_or("Missing restored preferences")?));
        }
        if Instant::now() >= deadline {
            return Err("Library initialization timed out".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn check(directory: &Arc<DataDirectory>) -> Result<(), String> {
    let (mut library, original) = load(directory.clone())?;
    let mut changed = original.clone();
    changed.volume = 0.375;
    changed.muted = !original.muted;
    library.save_preferences(changed.clone());
    library.shutdown();
    if let Some(error) = library.error.take() {
        return Err(error);
    }
    drop(library);
    let (mut reopened, saved) = load(directory.clone())?;
    if changed != saved {
        return Err("Preferences did not survive reopening the library".into());
    }
    reopened.save_preferences(original);
    reopened.shutdown();
    if let Some(error) = reopened.error.take() {
        return Err(error);
    }
    #[cfg(macinrender_output)]
    let native_renderers = check_renderers()?;
    #[cfg(not(macinrender_output))]
    let native_renderers: Vec<serde_json::Value> = Vec::new();
    let report = serde_json::json!({"ok":true, "version":env!("CARGO_PKG_VERSION"), "embedded_licenses":crate::licenses::EMBEDDED,
        "decode":cfg!(feature="decode"), "openjoc":cfg!(feature="openjoc"), "macinrender":cfg!(macinrender_output), "sqlite":rusqlite::version(), "native_renderers":native_renderers});
    std::fs::write(
        directory.path.join("install-check.json"),
        report.to_string(),
    )
    .map_err(|e| e.to_string())?;
    println!("{report}");
    Ok(())
}

#[cfg(macinrender_output)]
const RENDERER_CHECKS: [(&str, bool, macindecode_macinrender::SpeakerRenderer, &str); 5] = {
    use macindecode_macinrender::SpeakerRenderer;
    [
        ("vbap", false, SpeakerRenderer::SafVbap, "4+7+0"),
        ("binaural", true, SpeakerRenderer::SafVbap, "4+7+0"),
        (
            "triple-balance-7.1.4",
            false,
            SpeakerRenderer::TripleBalance,
            "4+7+0",
        ),
        (
            "triple-balance-9.1.6",
            false,
            SpeakerRenderer::TripleBalance,
            "9.1.6",
        ),
        (
            "triple-balance-22.2",
            false,
            SpeakerRenderer::TripleBalance,
            "9+10+3",
        ),
    ]
};

#[cfg(macinrender_output)]
fn check_renderers() -> Result<Vec<serde_json::Value>, String> {
    use macindecode_macinrender::{
        Config, Frame, ObjectState, OutputKind, Phase, Plane, RendererSettings, Session,
    };
    let mut reports = Vec::new();
    let builtin = crate::backend::OutputSettings {
        mode: crate::backend::SpatialBackendKind::SafBinaural,
        binaural_renderer: crate::backend::BinauralRenderer::Room,
        ..Default::default()
    };
    let renderers = RENDERER_CHECKS.map(|(name, binaural, speaker_renderer, layout)| {
        (
            name,
            RendererSettings {
                endpoint_geometry: None,
                speaker_renderer,
                binaural,
                layout: layout.into(),
                sofa: String::new(),
                split_lfe: true,
                room: None,
            },
        )
    });
    let room = ("room-binaural", builtin.renderer());
    for (name, renderer) in renderers.into_iter().chain([room]) {
        let has_tail = renderer.room.is_some();
        let started = Instant::now();
        let mut session = Session::new(&Config {
            renderer,
            output: OutputKind::Null,
            device_id: String::new(),
            input_rate: 48_000,
        })?;
        session.reset(1, 0)?;
        session.configure(1, 1, &[7], Some(8))?;
        let control = session.control();
        control.orientation([15.0, 0.0, 0.0])?;
        let samples = vec![0.01; 4800];
        let accepted = session.submit(&Frame {
            epoch: 1,
            generation: 1,
            start: 0,
            duration: 4800,
            complete: true,
            planes: &[
                Plane {
                    element: 7,
                    samples: &samples,
                },
                Plane {
                    element: 8,
                    samples: &samples,
                },
            ],
            initial: &[
                (
                    7,
                    ObjectState {
                        head_locked: false,
                        screen_reference: None,
                        active: true,
                        gain: 1.0,
                        position: Some([0.0, 1.0, 0.0]),
                    },
                ),
                (
                    8,
                    ObjectState {
                        active: true,
                        gain: 1.0,
                        position: None,
                        head_locked: false,
                        screen_reference: None,
                    },
                ),
            ],
            updates: &[],
        })?;
        if !accepted {
            return Err(format!("{name} rejected its initial Scene"));
        }
        session.end(1, 4800)?;
        control.play(true)?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let status = control.status()?;
            if status.phase == Phase::Ended
                && (status.presented == 4800 || (has_tail && status.presented > 4800))
            {
                reports.push(serde_json::json!({"name":name, "presented_frames":status.presented, "elapsed_ms":started.elapsed().as_millis()}));
                break;
            }
            if status.phase == Phase::Failed || Instant::now() > deadline {
                return Err(format!("{name} did not finish rendering: {status:?}"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(reports)
}

#[cfg(video_export)]
fn check_video_export(
    root: &std::path::Path,
    render: Option<&eframe::egui_wgpu::RenderState>,
) -> Result<(), String> {
    use crate::{
        backend::offline::Timeline,
        decoder::PlaybackSource,
        export::{self, composition::Stage, config::Config, render::Gpu},
    };
    let render = render.ok_or("No GPU for installed video export")?;
    macindecode_video_export::verify_prores_encoders()?;
    macindecode_video_export::remux::verify_runtime()?;
    let scratch = tempfile::tempdir_in(root).map_err(|e| e.to_string())?;
    let job = export::Request {
        #[cfg(feature = "master-export")]
        master: None,
        full_length: None,
        source: PlaybackSource::Demo,
        timeline: Timeline {
            start: 0,
            end: 4800,
            rate: 48_000,
            fps: 30,
        },
        stage: Stage::default(),
        settings: Config {
            size: [256, 144],
            fps: 30,
            prores: true,
            hdr: false,
            ..Default::default()
        },
        audio: crate::backend::OutputSettings::default(),
        output: scratch.path().join("installation-check.mov"),
        replace: false,
        gpu: Gpu {
            device: render.device.clone(),
            queue: render.queue.clone(),
            adapter: render.adapter.clone(),
        },
    };
    export::run(&job, &Arc::new(false.into()), |_| {})
}

pub struct WindowSmoke {
    root: PathBuf,
    started: Instant,
    reported: Option<Instant>,
    frames: u64,
}
impl WindowSmoke {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            started: Instant::now(),
            reported: None,
            frames: 0,
        }
    }
    pub fn frame(
        &mut self,
        context: &eframe::egui::Context,
        ready: bool,
        error: Option<&str>,
        renderer: bool,
        #[cfg(video_export)] render: Option<&eframe::egui_wgpu::RenderState>,
    ) {
        self.frames += 1;
        if self.reported.is_none()
            && self.started.elapsed() >= Duration::from_secs(3)
            && self.frames >= 2
        {
            #[cfg(video_export)]
            let export_error = check_video_export(&self.root, render).err();
            #[cfg(not(video_export))]
            let export_error: Option<String> = None;
            let report = serde_json::json!({"ok":ready && error.is_none() && renderer && export_error.is_none(), "video_export":cfg!(video_export) && export_error.is_none(),"export_error":export_error, "rendered_frames":self.frames,
                "scene_renderer_ready":renderer, "embedded_licenses":crate::licenses::EMBEDDED, "storage_warning":error});
            if let Err(error) =
                std::fs::write(self.root.join("smoke-report.json"), report.to_string())
            {
                eprintln!("Smoke report: {error}");
            }
            self.reported = Some(Instant::now());
        }
        if self
            .reported
            .is_some_and(|at| at.elapsed() > Duration::from_secs(1))
        {
            context.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
        }
        context.request_repaint_after(Duration::from_millis(100));
    }
}
