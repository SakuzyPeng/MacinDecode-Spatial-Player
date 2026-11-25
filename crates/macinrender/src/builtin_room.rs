//! ADM Core opens a room by manifest path. Stage the embedded reference room
//! while its native handle is being prepared. The stream owns the loaded data.
use std::{fs, io};

macro_rules! room_file {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!(
                "../../../assets/rooms/reference-7x6x3.2-corrected-v1/",
                $name
            )),
        )
    };
}

pub(super) fn stage() -> io::Result<tempfile::TempDir> {
    let directory = tempfile::Builder::new()
        .prefix("macindecode-room-")
        .tempdir()?;
    let files: &[(&str, &[u8])] = &[
        room_file!("room.json"),
        room_file!("bands.f64"),
        room_file!("eq.f64"),
        room_file!("propagation-phases.f32"),
        room_file!("late-directions.f64"),
        room_file!("late.f32"),
        room_file!("hrir.json"),
        room_file!("hrir-directions.f64"),
        room_file!("hrir-faces.u32"),
        room_file!("hrir-delays.f64"),
        // Same FIR samples that SAF HRTF uses, in the room loader's M×2×N order.
        (
            "hrir.f32",
            include_bytes!(concat!(
                env!("MACINRENDER_CORE_SOURCE"),
                "/rust/crates/mradm-dsp/assets/kemar_hrirs.f32le"
            )),
        ),
    ];
    for (name, bytes) in files {
        fs::write(directory.path().join(name), bytes)?;
    }
    Ok(directory)
}
