use super::*;
use serde_json::json;

fn asset(name: &str, data: &[u8]) -> Value {
    json!({"file": name, "bytes": data.len(), "sha256": format!("{:x}", Sha256::digest(data))})
}

fn room(dir: &Path) -> Value {
    let mut room: Value = serde_json::from_str(crate::room_package::BUILTIN_MANIFEST).unwrap();
    room["version"] = json!(1);
    room.as_object_mut().unwrap().remove("speaker_calibration");
    room["assets"] = json!({"bands": asset("bands.f64", b"bands")});
    fs::write(dir.join("bands.f64"), b"bands").unwrap();
    room
}

#[test]
fn imports_room_calibration_and_bound_hrir_and_reuses_only_identical_packages() {
    let source = tempfile::tempdir().unwrap();
    let managed_dir = tempfile::tempdir().unwrap();
    let cancelled = AtomicBool::new(false);
    let path = source.path().join("studio.json");
    let mut room = room(source.path());
    room["version"] = json!(2);
    room["speaker_calibration"] = json!({"layouts": {}, "lfe_fir": asset("lfe.f64", b"fir")});
    fs::write(source.path().join("lfe.f64"), b"fir").unwrap();
    fs::write(&path, room.to_string()).unwrap();
    fs::write(source.path().join("unrelated.mp4"), b"unrelated").unwrap();
    let import = || super::import(managed_dir.path(), &path, &cancelled).unwrap();
    let room_only = import(); // Valid with a separately selected HRIR.
    let hrir = source.path().join("hrir.json");
    let set_hrir = |bytes: &[u8]| {
        fs::write(
            &hrir,
            json!({"schema": "mradm.hrir", "assets": {"ir": asset("ir.f32", bytes)}}).to_string(),
        )
        .unwrap();
        fs::write(source.path().join("ir.f32"), bytes).unwrap();
    };
    set_hrir(b"first");
    let first = import();
    assert_ne!(room_only, first);
    assert_eq!(first, import());
    set_hrir(b"second");
    let second = import();
    assert_ne!(first, second);
    source.close().unwrap();
    let folder = first.parent().unwrap();
    assert_eq!(folder.parent(), Some(managed_dir.path()));
    assert_eq!(fs::read_to_string(&first).unwrap(), room.to_string());
    assert_eq!(fs::read(folder.join("ir.f32")).unwrap(), b"first");
    assert_eq!(fs::read(folder.join("lfe.f64")).unwrap(), b"fir");
    assert_eq!(fs::read(folder.join("bands.f64")).unwrap(), b"bands");
    assert!(!folder.join("unrelated.mp4").exists());
    assert!(!room_only.with_file_name("hrir.json").exists());
    let renamed = managed_dir.path().join("我的监听室");
    fs::rename(folder, &renamed).unwrap();
    let managed = renamed.join(MANIFEST);
    assert_eq!(
        super::import(managed_dir.path(), &managed, &cancelled).unwrap(),
        managed
    );
    assert_eq!(fs::read_dir(managed_dir.path()).unwrap().count(), 3);
}

#[test]
fn imports_both_spatial_subwoofer_filters_and_requires_intact_sources() {
    let source = tempfile::tempdir().unwrap();
    let managed_dir = tempfile::tempdir().unwrap();
    let mut room = room(source.path());
    room["version"] = json!(2);
    room["speaker_calibration"] = json!({
        "version": 2,
        "layouts": {"22.2": []},
        "lfe_fir": asset("lfe.f64", b"mono"),
        "spatial_lfe": {
            "LFE1": {"fir": asset("lfe1.f64", b"left")},
            "LFE2": {"fir": asset("lfe2.f64", b"right")}
        },
    });
    let manifest = source.path().join(MANIFEST);
    fs::write(&manifest, room.to_string()).unwrap();
    fs::write(source.path().join("lfe.f64"), b"mono").unwrap();
    fs::write(source.path().join("lfe1.f64"), b"left").unwrap();
    let right = source.path().join("lfe2.f64");
    let import = || super::import(managed_dir.path(), &manifest, &AtomicBool::new(false));
    assert!(import().is_err());
    fs::write(&right, b"wrong").unwrap();
    assert!(import().is_err());
    assert_eq!(fs::read_dir(managed_dir.path()).unwrap().count(), 0);
    fs::write(&right, b"right").unwrap();
    let managed = import().unwrap();
    source.close().unwrap();
    assert_eq!(
        fs::read(managed.with_file_name("lfe.f64")).unwrap(),
        b"mono"
    );
    assert_eq!(
        fs::read(managed.with_file_name("lfe1.f64")).unwrap(),
        b"left"
    );
    assert_eq!(
        fs::read(managed.with_file_name("lfe2.f64")).unwrap(),
        b"right"
    );
}

#[test]
fn default_sofa_banks_keep_their_relative_layout_and_review() {
    let source = tempfile::tempdir().unwrap();
    let managed_dir = tempfile::tempdir().unwrap();
    let mut room = room(source.path());
    room["default_hrir"] = json!("bank");
    let manifest = source.path().join(MANIFEST);
    fs::write(&manifest, room.to_string()).unwrap();
    let bank = source.path().join("bank");
    fs::create_dir_all(bank.join("near")).unwrap();
    let mut layer = asset("unused", b"sofa");
    layer["path"] = json!("near/hrir.sofa");
    let mut far = layer.clone();
    far["path"] = json!("far.sofa");
    fs::write(
        bank.join("distance_index.json"),
        json!({
            "schema": "mradm.sofa-bank", "layers": [{"files": {"HRIR_DFEQ100": layer}}, {"files": {"HRIR_DFEQ100": far}}]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(bank.join("near/hrir.sofa"), b"sofa").unwrap();
    fs::write(bank.join("far.sofa"), b"sofa").unwrap();
    fs::write(bank.join("quality_report.json"), b"{}").unwrap();
    let copied = super::import(managed_dir.path(), &manifest, &AtomicBool::new(false)).unwrap();
    source.close().unwrap();
    let bank = copied.with_file_name("bank");
    assert!(bank.join("distance_index.json").is_file());
    assert_eq!(fs::read(bank.join("near/hrir.sofa")).unwrap(), b"sofa");
    assert_eq!(fs::read(bank.join("quality_report.json")).unwrap(), b"{}");
}

#[cfg(unix)] // Extending the file leaves a sparse hole, without reserving 1 GiB.
#[test]
fn a_single_sofa_can_reach_the_collection_limit_before_renderer_validation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("multi.sofa");
    let mut file = File::create_new(&path).unwrap();
    file.write_all(b"\x89HDF\r\n\x1a\n").unwrap();
    let cancelled = AtomicBool::new(false);
    file.set_len(1 << 30).unwrap();
    let selected = import_hrir(dir.path(), &path, &cancelled, |_| Err("invalid FIR".into()));
    assert_eq!(selected.unwrap_err().to_string(), "invalid FIR");
    file.set_len((1 << 30) + 1).unwrap();
    let oversized = import_hrir(dir.path(), &path, &cancelled, |_| panic!("oversized SOFA"));
    assert!(oversized.unwrap_err().to_string().contains("1 GiB"));
}

#[test]
fn collection_limits_are_checked_before_staging() {
    let source = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let index = source.path().join(DISTANCE_INDEX);
    fs::write(source.path().join("layer.sofa"), []).unwrap();
    let layer = json!({"files":{"HRIR_DFEQ100":{"path":"layer.sofa","bytes":MAX_ASSET_BYTES,"sha256":"unused"}}});
    for (count, error) in [(1, "2–64"), (65, "2–64"), (5, "1 GiB")] {
        fs::write(
            &index,
            json!({"schema":"mradm.sofa-bank","layers":vec![&layer; count]}).to_string(),
        )
        .unwrap();
        let result = import_hrir(root.path(), &index, &AtomicBool::new(false), |_| {
            panic!("already invalid")
        });
        assert!(result.unwrap_err().to_string().contains(error));
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

#[test]
fn corrupt_missing_or_escaping_components_leave_no_partial_package() {
    let source = tempfile::tempdir().unwrap();
    let managed_dir = tempfile::tempdir().unwrap();
    let mut room = room(source.path());
    let manifest = source.path().join(MANIFEST);
    let import = || super::import(managed_dir.path(), &manifest, &AtomicBool::new(false));
    for name in [
        "../bands.f64",
        "/bands.f64",
        r"C:\bands.f64",
        "missing.f64",
        "bands.f64",
    ] {
        room["assets"]["bands"] = asset(name, b"wrong");
        fs::write(&manifest, room.to_string()).unwrap();
        assert!(import().is_err(), "{name}");
        assert_eq!(fs::read_dir(managed_dir.path()).unwrap().count(), 0);
    }
    room["assets"]["bands"] = asset("bands.f64", b"bands");
    fs::write(&manifest, room.to_string()).unwrap();
    assert!(super::import(managed_dir.path(), &manifest, &AtomicBool::new(true)).is_err());
    let valid = import().unwrap();
    fs::write(source.path().join("bands.f64"), b"wrong").unwrap();
    assert!(
        import().is_err(),
        "a good managed copy must not hide a corrupt source"
    );
    assert_eq!(
        fs::read(valid.with_file_name("bands.f64")).unwrap(),
        b"bands"
    );
    assert_eq!(fs::read_dir(managed_dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn linked_components_do_not_pull_files_from_another_folder() {
    let source = tempfile::tempdir().unwrap();
    let managed_dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("eq"), b"eq").unwrap();
    std::os::unix::fs::symlink(outside.path(), source.path().join("linked")).unwrap();
    let mut room = room(source.path());
    room["assets"]["eq"] = asset("linked/eq", b"eq");
    let manifest = source.path().join(MANIFEST);
    fs::write(&manifest, room.to_string()).unwrap();
    assert!(super::import(managed_dir.path(), &manifest, &AtomicBool::new(false)).is_err());
    assert_eq!(fs::read_dir(managed_dir.path()).unwrap().count(), 0);
}
