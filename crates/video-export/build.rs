use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    let target = env::var("TARGET").unwrap();
    if !matches!(
        target.as_str(),
        "aarch64-apple-darwin" | "x86_64-pc-windows-msvc"
    ) {
        return;
    }
    println!("cargo:rerun-if-changed=native.c");
    println!("cargo:rerun-if-changed=../../scripts/native/video-export/rpu_nal.h");
    println!("cargo:rerun-if-changed=../../scripts/prepare_video_export.py");
    println!("cargo:rerun-if-changed=../../scripts/native/video-export/gpac");
    println!("cargo:rerun-if-changed=../../scripts/prepare_gpac.py");
    let windows = target.ends_with("msvc");
    let python = if cfg!(windows) { "python" } else { "python3" };
    let prepare = |script: &str| {
        let sdk = Command::new(python)
            .args([script, "--target", &target])
            .output()
            .expect("run SDK fetcher");
        assert!(
            sdk.status.success(),
            "SDK preparation failed: {}",
            String::from_utf8_lossy(&sdk.stderr)
        );
        PathBuf::from(String::from_utf8(sdk.stdout).unwrap().trim())
    };
    let sdk = prepare("../../scripts/prepare_video_export.py");
    let gpac = prepare("../../scripts/prepare_gpac.py");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let runtime = out.join("video-export");
    fs::create_dir_all(&runtime).unwrap();
    for stem in ["libgpac", "remux"] {
        let file = format!("{stem}.{}", if windows { "dll" } else { "dylib" });
        fs::copy(gpac.join(&file), runtime.join(&file)).unwrap();
    }
    let lib = sdk.join("lib");
    let bin = if windows {
        sdk.join("bin")
    } else {
        lib.clone()
    };
    for file in fs::read_dir(bin).unwrap() {
        let file = file.unwrap();
        let name = file.file_name();
        let n = name.to_str().unwrap();
        if windows && n.ends_with(".dll") && n != "dovi.dll"
            || !windows && n.ends_with(".dylib") && n.split('.').count() == 3
        {
            fs::copy(file.path(), runtime.join(name)).unwrap();
        }
    }
    let cc = cc::Build::new().get_compiler();
    let src = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("native.c");
    let mut cmd = cc.to_command();
    cmd.current_dir(&out);
    if windows {
        cmd.args(["/std:c11", "/LD", "/O2", "/utf-8", "/MT"])
            .arg(format!("/I{}", sdk.join("include").display()))
            .arg(src)
            .arg("/link")
            .arg(format!("/LIBPATH:{}", lib.display()))
            .args(["avcodec.lib", "avformat.lib", "avutil.lib"])
            .arg(format!("/OUT:{}", runtime.join("writer.dll").display()));
    } else {
        cmd.args([
            "-std=c11",
            "-O2",
            "-dynamiclib",
            "-fvisibility=hidden",
            "-Wl,-rpath,@loader_path",
            "-Wl,-install_name,@rpath/writer.dylib",
            "-I",
        ])
        .arg(sdk.join("include"))
        .arg(src)
        .arg("-L")
        .arg(lib)
        .args(["-lavformat", "-lavcodec", "-lavutil", "-o"])
        .arg(runtime.join("writer.dylib"));
    }
    assert!(
        cmd.status()
            .expect("invoke export bridge compiler")
            .success(),
        "compile export writer"
    );
    println!(
        "cargo:rustc-env=VIDEO_EXPORT_DEV_RUNTIME={}",
        runtime.display()
    );
}
