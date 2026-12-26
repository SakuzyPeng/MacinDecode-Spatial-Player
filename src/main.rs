#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

#[cfg(target_arch = "wasm32")]
compile_error!(
    "MacinDecode Spatial Player is a native desktop application; WebAssembly is unsupported"
);

mod apac;
mod app;
mod app_icon;
mod backend;
mod bitstream_ui;
mod cover_textures;
pub mod decoder;
#[cfg(video_export)]
mod export;
mod file_catalog;
mod head_tracking;
mod hptf_profile;
mod i18n;
mod inspection;
mod install_check;
mod library;
mod licenses;
mod lyrics;
mod media;
mod model;
mod playlist;
mod playlist_ui;
mod posebridge;
mod preferences;
mod room_package;
mod scene3d;
mod scene_view;
mod shortcuts;
mod skin_library;
mod theme;
mod ui_kit;

const MIN_WINDOW_WIDTH: f32 = 920.0;

fn main() {
    if let Err(error) = run() {
        eprintln!("MacinDecode Spatial Player: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(macinrender_output)]
    let _builtin_sofa = macindecode_macinrender::BuiltinSofa::shared();
    if std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|arg| {
            matches!(
                arg,
                "--check-project" | "--project-schema" | "--export-project"
            )
        })
    {
        #[cfg(all(video_export, feature = "master-export"))]
        return std::thread::Builder::new()
            .name("project-export".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(export::project::command)?
            .join()
            .map_err(|_| "Project export worker panicked")?
            .map_err(Into::into);
        #[cfg(not(all(video_export, feature = "master-export")))]
        return Err(
            "Project export requires --features master-export on a video export target".into(),
        );
    }
    #[cfg(all(video_export, feature = "master-export"))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--export-master")) {
        return std::thread::Builder::new()
            .name("master-export".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(export::master::command)?
            .join()
            .map_err(|_| "Master export worker panicked")?
            .map_err(Into::into);
    }
    let options = install_check::Options::parse()?;
    let directory = match options.directory.clone().map_or_else(
        preferences::DataDirectory::acquire,
        preferences::DataDirectory::at,
    ) {
        Ok(directory) => directory,
        Err(error) => {
            if options.check || options.smoke {
                return Err(error.into());
            }
            rfd::MessageDialog::new()
                .set_title("MacinDecode Spatial Player")
                .set_description(error)
                .set_level(rfd::MessageLevel::Error)
                .show();
            return Ok(());
        }
    };
    if options.check {
        return install_check::check(&directory).map_err(Into::into);
    }
    #[allow(unused_mut)]
    let mut native_options = eframe::NativeOptions {
        // Only the object scene needs MSAA and depth. It owns scene-sized
        // attachments; egui composites the resolved image in its normal pass.
        viewport: eframe::egui::ViewportBuilder::default()
            .with_app_id(preferences::APP_ID)
            .with_icon(app_icon::load())
            .with_inner_size([1_180.0, 760.0])
            .with_min_inner_size([MIN_WINDOW_WIDTH, 620.0])
            .with_title("MacinDecode Spatial Player"),
        persistence_path: Some(directory.path.join("app.ron")),
        ..Default::default()
    };
    #[cfg(windows)]
    {
        use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew, wgpu};
        let mut setup = WgpuSetupCreateNew::without_display_handle();
        setup
            .instance_descriptor
            .backend_options
            .dx12
            .shader_compiler = wgpu::Dx12Compiler::Fxc;
        native_options.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(setup);
    }

    #[cfg(video_export)]
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) =
        &mut native_options.wgpu_options.wgpu_setup
    {
        let previous = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut desc = previous(adapter);
            desc.required_features |= adapter.features()
                & eframe::wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
            desc
        });
    }
    eframe::run_native(
        "MacinDecode Spatial Player",
        native_options,
        Box::new(move |creation_context| {
            let mut app = app::PlayerApp::new(creation_context, directory.clone());
            if options.smoke {
                app.smoke = Some(install_check::WindowSmoke::new(directory.path.clone()));
            } else {
                #[cfg(spatial_output)]
                app.attach_media_controls(creation_context);
            }
            Ok(Box::new(app))
        }),
    )?;
    Ok(())
}
