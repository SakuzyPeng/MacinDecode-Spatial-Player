//! ADM Core opens a room by manifest path. Stage the embedded reference room
//! while its native handle is being prepared. The stream owns the loaded data.
use std::{fs, io};

macro_rules! room_file {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!(
                "../../../assets/rooms/reference-7x6x3.2-v1-audition-48000/",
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
        room_file!("speaker-lfe.f64"),
        room_file!("speaker-lfe1.f64"),
        room_file!("speaker-lfe2.f64"),
    ];
    for (name, bytes) in files {
        fs::write(directory.path().join(name), bytes)?;
    }
    Ok(directory)
}
