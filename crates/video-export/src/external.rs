use super::{
    Config,
    bridge::{Api, Handle},
};
use std::{
    ffi::c_int,
    io::{Read as _, Write as _},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

struct Packet {
    ptr: Handle,
    api: Arc<Api>,
    pts: i64,
    dts: i64,
}
// SAFETY: clone_packet gives this value sole ownership. The reader never uses
// the clone after sending it; the writer drops it via the original module.
unsafe impl Send for Packet {}
impl Drop for Packet {
    fn drop(&mut self) {
        unsafe { (self.api.free_packet)(self.ptr) }
    }
}
struct Reader {
    stdout: ChildStdout,
    tx: mpsc::Sender<Packet>,
    api: Arc<Api>,
}
unsafe extern "C" fn read(context: Handle, buf: *mut u8, len: c_int) -> c_int {
    // SAFETY: the synchronous demux call owns Reader and AVIO supplies len bytes.
    let reader = unsafe { &mut *context.cast::<Reader>() };
    let dest = unsafe { std::slice::from_raw_parts_mut(buf, len as usize) };
    match reader.stdout.read(dest) {
        Ok(0) => -541478725,
        Ok(n) => n as i32,
        Err(_) => -5,
    }
}
unsafe extern "C" fn packet(context: Handle, par: Handle, p: Handle, pts: i64, dts: i64) -> c_int {
    let reader = unsafe { &mut *context.cast::<Reader>() };
    let ptr = unsafe { (reader.api.clone_packet)(par, p) };
    if ptr.is_null() {
        return -12;
    }
    if reader
        .tx
        .send(Packet {
            ptr,
            api: reader.api.clone(),
            pts,
            dts,
        })
        .is_err()
    {
        return -5;
    }
    0
}
pub(super) struct External {
    input: Option<ChildStdin>,
    child: Arc<Mutex<Child>>,
    rx: mpsc::Receiver<Packet>,
    reader: Option<thread::JoinHandle<Result<(), String>>>,
    errors: Option<thread::JoinHandle<String>>,
}
impl External {
    pub fn open(
        api: Arc<Api>,
        executable: &std::path::Path,
        conf: &Config,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let (prim, trc, space) = if conf.hdr {
            ("bt2020", "arib-std-b67", "bt2020nc")
        } else {
            ("bt709", "bt709", "bt709")
        };
        let mut cmd = Command::new(executable);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "p010le",
                "-video_size",
                &format!("{}x{}", conf.width, conf.height),
                "-framerate",
                &conf.fps.to_string(),
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libx265",
                "-pix_fmt",
                "yuv420p10le",
                "-profile:v",
                "main10",
                "-preset",
                "medium",
                "-b:v",
                &conf.bitrate.to_string(),
                "-color_range",
                "tv",
                "-color_primaries",
                prim,
                "-color_trc",
                trc,
                "-colorspace",
                space,
                "-x265-params",
                &format!("log-level=error:colorprim={prim}:transfer={trc}:colormatrix={space}"),
                "-tag:v",
                "hvc1",
                "-f",
                "mp4",
                "-movflags",
                "+empty_moov+default_base_moof+frag_every_frame",
                "-flush_packets",
                "1",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("External ffmpeg {}: {e}", executable.display()))?;
        let input = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let child = Arc::new(Mutex::new(child));
        let watch = Arc::downgrade(&child);
        thread::spawn(move || {
            while let Some(owner) = watch.upgrade() {
                let mut child = owner.lock().unwrap();
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    break;
                }
                if !matches!(child.try_wait(), Ok(None)) {
                    break;
                }
                drop(child);
                drop(owner);
                thread::sleep(Duration::from_millis(50));
            }
        });
        let errors = thread::spawn(move || {
            let mut tail = Vec::new();
            let mut buf = [0; 1024];
            while let Ok(n @ 1..) = stderr.read(&mut buf) {
                tail.extend_from_slice(&buf[..n]);
                if tail.len() > 8192 {
                    tail.drain(..tail.len() - 8192);
                }
            }
            String::from_utf8_lossy(&tail).into_owned()
        });
        let (tx, rx) = mpsc::channel();
        let fps = conf.fps as i32;
        let reader = thread::spawn(move || {
            let mut ctx = Reader {
                stdout,
                tx,
                api: api.clone(),
            };
            let ret = unsafe { (api.read_fragments)((&raw mut ctx).cast(), read, packet, fps) };
            api.check(ret, "Read external HEVC stream")
        });
        Ok(Self {
            input,
            child,
            rx,
            reader: Some(reader),
            errors: Some(errors),
        })
    }
    pub fn push(&mut self, w: Handle, pixels: &[u8]) -> Result<(), String> {
        self.input
            .as_mut()
            .unwrap()
            .write_all(pixels)
            .map_err(|e| format!("Feed external ffmpeg: {e}"))?;
        for p in self.rx.try_iter() {
            p.api.check(
                unsafe { (p.api.import)(w, p.ptr, p.pts, p.dts) },
                "Mux external HEVC",
            )?
        }
        Ok(())
    }
    pub fn finish(&mut self, w: Handle) -> Result<(), String> {
        drop(self.input.take());
        for p in &self.rx {
            p.api.check(
                unsafe { (p.api.import)(w, p.ptr, p.pts, p.dts) },
                "Mux external HEVC",
            )?
        }
        let result = self
            .reader
            .take()
            .unwrap()
            .join()
            .map_err(|_| "External demuxer failed")?;
        let status = self
            .child
            .lock()
            .unwrap()
            .wait()
            .map_err(|e| e.to_string())?;
        let log = self.errors.take().unwrap().join().unwrap_or_default();
        if !status.success() {
            return Err(format!("ffmpeg {status}: {log}"));
        }
        result
    }
}
impl Drop for External {
    fn drop(&mut self) {
        if let Ok(mut c) = self.child.lock() {
            let _ = c.kill();
            drop(self.input.take());
            let _ = c.wait();
        }
        if let Some(t) = self.reader.take() {
            let _ = t.join();
        }
        if let Some(t) = self.errors.take() {
            let _ = t.join();
        }
    }
}
