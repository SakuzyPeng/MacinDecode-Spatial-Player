//! A separate test process keeps the temporary directory override local to this test.
#![cfg(native_macinrender)]

use macindecode_macinrender::{
    BuiltinSofa, RendererSettings, RoomPackage, RoomQuality, RoomSettings, SpeakerRenderer,
    offline::OfflineSession, probe_renderer,
};

#[test]
fn offline_rendering_survives_cleanup_of_the_launchers_temporary_directory() {
    let work = tempfile::tempdir().unwrap();
    let launch_dir = work.path().to_owned();
    tempfile::env::override_temp_dir(&launch_dir).unwrap();

    // Keep the same built-in SOFA cache alive across playback and loudness analysis.
    let _builtin = BuiltinSofa::shared();
    let mut renderer = RendererSettings {
        binaural: true,
        endpoint_geometry: None,
        speaker_renderer: SpeakerRenderer::SafVbap,
        layout: "4+7+0".into(),
        sofa: String::new(),
        split_lfe: false,
        room: None,
    };
    probe_renderer(&renderer, 48_000).unwrap();
    assert!(launch_dir.read_dir().unwrap().next().is_some());
    work.close().unwrap();

    let mut room = RoomSettings {
        manifest: String::new(),
        hrir: String::new(),
        quality: RoomQuality::Light,
        early_db: Some(0),
        late_db: Some(0),
        source_levels_json: None,
        metres_per_unit: None,
        screens: None,
        speakers: None,
    };
    renderer.room = Some(room.clone());
    let offline = OfflineSession::new(&renderer, 48_000).unwrap();
    assert_eq!(offline.channels(), 2);

    room.manifest = concat!(
        env!("MACINRENDER_CORE_SOURCE"),
        "/tests/fixtures/room/synthetic/room.json"
    )
    .into();
    room.early_db = Some(-3);
    RoomPackage::load_for(&room).unwrap();
    assert!(!launch_dir.exists());
}
