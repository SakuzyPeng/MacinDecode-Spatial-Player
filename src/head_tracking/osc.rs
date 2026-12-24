//! Dolby-compatible OSC head tracking. Only the orientation worker owns the
//! socket. A UDP datagram carries one /ypr message, with no clock or sequence.
use super::{HeadStatus, Quaternion};
use serde::{Deserialize, Serialize};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub port: u16,
    /// Listening beyond loopback requires an explicit choice each launch.
    #[serde(skip)]
    pub network: bool,
    pub smoothing_ms: u32,
    pub max_age_ms: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: 8000,
            network: false,
            smoothing_ms: 10,
            max_age_ms: 100,
        }
    }
}

impl Settings {
    pub fn validate(&mut self) {
        if self.port == 0 {
            self.port = Self::default().port;
        }
        self.smoothing_ms = self.smoothing_ms.min(50);
        self.max_age_ms = self.max_age_ms.clamp(50, 500);
    }

    pub fn endpoint(self) -> SocketAddrV4 {
        let ip = if self.network {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        SocketAddrV4::new(ip, self.port)
    }
}

/// Both OSC strings include their terminator and padding to four bytes.
/// Reject trailing data as well as malformed tags and non-finite angles.
fn decode(packet: &[u8]) -> Option<[f32; 3]> {
    let data: &[u8; 12] = packet
        .strip_prefix(b"/ypr\0\0\0\0,fff\0\0\0\0")?
        .try_into()
        .ok()?;
    let angles = std::array::from_fn(|i| {
        let j = i * 4;
        f32::from_be_bytes([data[j], data[j + 1], data[j + 2], data[j + 3]])
    });
    angles.into_iter().all(f32::is_finite).then_some(angles)
}

fn physical(angles: [f32; 3]) -> Quaternion {
    // Dolby describes world to head in back/right/up axes as
    // Rz(-yaw) Ry(-pitch) Rx(roll). Invert and change to right/forward/up:
    // Ry(roll) Rx(pitch) Rz(yaw). Do not apply the manual pitch limit.
    let [yaw, pitch, roll] = Quaternion::euler_axes(angles);
    roll.multiply(pitch).multiply(yaw).normalized()
}

#[derive(Clone, Copy)]
pub(super) struct Reading {
    pub status: HeadStatus,
    pub goal: Option<Quaternion>,
    #[cfg_attr(not(macinrender_output), allow(dead_code))]
    pub new_sample: bool,
}

impl Reading {
    fn inactive(status: HeadStatus) -> Self {
        Self {
            status,
            goal: None,
            new_sample: false,
        }
    }
}

#[derive(Default)]
enum Stream {
    #[default]
    Waiting,
    Tracking {
        raw: Quaternion,
        received: Instant,
        // Scope the Windows timer request to a live stream. Dropping this
        // state on expiry, error or a source change restores system timing.
        #[cfg(windows_spatial_output)]
        _timer: Option<macindecode_windows_spatial_audio::timing::Resolution>,
    },
    Frozen,
}

#[derive(Default)]
pub(super) struct Receiver {
    endpoint: Option<SocketAddrV4>,
    socket: Option<UdpSocket>,
    retry: Option<(Instant, HeadStatus)>,
    buffer: Vec<u8>,
    stream: Stream,
    reference: Quaternion,
}

impl Receiver {
    pub fn poll(
        &mut self,
        settings: Option<Settings>,
        now: Instant,
        recenter: bool,
    ) -> Option<Reading> {
        let endpoint = settings.map(Settings::endpoint);
        if self.endpoint != endpoint {
            // Drop the socket before rebinding, even for a scope-only edit.
            *self = Self {
                endpoint,
                ..Self::default()
            };
        }
        let settings = settings?;
        if let Some((deadline, status)) = self.retry
            && now < deadline
        {
            return Some(Reading::inactive(status));
        }
        let sample = match self.receive(settings.endpoint()) {
            Ok(sample) => sample,
            Err(error) => {
                let status = if error.kind() == io::ErrorKind::AddrInUse {
                    HeadStatus::OscBusy
                } else {
                    HeadStatus::OscError
                };
                self.socket = None;
                self.stream = Stream::Waiting;
                self.retry = Some((now + Duration::from_secs(1), status));
                return Some(Reading::inactive(status));
            }
        };
        Some(self.track(sample, now, settings.max_age_ms, recenter))
    }

    fn track(
        &mut self,
        sample: Option<[f32; 3]>,
        now: Instant,
        max_age_ms: u32,
        recenter: bool,
    ) -> Reading {
        if let Some(angles) = sample {
            if let Stream::Tracking { raw, received, .. } = &mut self.stream {
                *raw = physical(angles);
                *received = now;
            } else {
                self.stream = Stream::Tracking {
                    raw: physical(angles),
                    received: now,
                    #[cfg(windows_spatial_output)]
                    _timer: macindecode_windows_spatial_audio::timing::Resolution::new().ok(),
                };
            }
        }
        match self.stream {
            Stream::Tracking { raw, received, .. }
                if now.saturating_duration_since(received)
                    < Duration::from_millis(u64::from(max_age_ms)) =>
            {
                // The sender already defines forward. Honour the first packet
                // as sent, then apply an optional local, session-only reference.
                if recenter {
                    self.reference = raw;
                }
                Reading {
                    status: HeadStatus::OscActive,
                    goal: Some(self.reference.conjugate().multiply(raw).normalized()),
                    new_sample: sample.is_some(),
                }
            }
            Stream::Waiting => Reading::inactive(HeadStatus::OscWaiting),
            Stream::Tracking { .. } | Stream::Frozen => {
                self.stream = Stream::Frozen;
                Reading::inactive(HeadStatus::OscFrozen)
            }
        }
    }

    fn receive(&mut self, endpoint: SocketAddrV4) -> io::Result<Option<[f32; 3]>> {
        if self.socket.is_none() {
            let socket = UdpSocket::bind(endpoint)?;
            socket.set_nonblocking(true)?;
            self.socket = Some(socket);
            self.retry = None;
            // Read whole datagrams, including oversize ones. A short buffer
            // would truncate on Unix and raise WSAEMSGSIZE on Windows.
            self.buffer.resize(usize::from(u16::MAX), 0);
        }
        let socket = self.socket.as_ref().expect("bound above");
        let mut latest = None;
        // Coalesce bursts. Bound work per tick even for a busy or wrong port.
        for _ in 0..64 {
            match socket.recv_from(&mut self.buffer) {
                Ok((n, _)) => {
                    if let Some(angles) = decode(&self.buffer[..n]) {
                        latest = Some(angles);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(latest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // PoseBridge 0.7 simulate --yaw 35 --pitch 25 --roll=-10 --dolby-target ...
    // The three wire values are about 34.21, 26.14 and +6.17 degrees.
    const MIXED: &[u8] =
        b"/ypr\0\0\0\0,fff\0\0\0\0\x42\x08\xd8\x2b\x41\xd1\x19\xfb\x40\xc5\x6a\xef";

    fn same(actual: Quaternion, expected: Quaternion) {
        let dot: f64 = actual
            .0
            .into_iter()
            .zip(expected.0)
            .map(|(a, b)| a * b)
            .sum();
        assert!(
            (dot.abs() - 1.0).abs() < 1e-10,
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn dolby_datagram_preserves_compound_rotation_and_unclamped_pitch() {
        same(
            physical(decode(MIXED).unwrap()),
            Quaternion::from_euler([35., 25., -10.]),
        );
        for angles in [[90., 0., 0.], [0., -40., 0.], [0., 0., -30.]] {
            same(physical(angles), Quaternion::from_euler(angles));
        }
        for pitch in [-90., 90.] {
            assert!((physical([0., pitch, 0.]).euler()[1] - pitch).abs() < 0.001);
        }
    }

    #[test]
    fn only_exact_finite_ypr_messages_are_samples() {
        for end in 0..MIXED.len() {
            assert!(decode(&MIXED[..end]).is_none());
        }
        assert!(decode(&[MIXED, &[0; 4]].concat()).is_none());
        for i in 0..16 {
            let mut packet = MIXED.to_vec();
            packet[i] ^= 1;
            assert!(decode(&packet).is_none());
        }
        for (i, value) in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN]
            .into_iter()
            .enumerate()
        {
            let mut packet = MIXED.to_vec();
            packet[16 + 4 * i..20 + 4 * i].copy_from_slice(&value.to_be_bytes());
            assert!(decode(&packet).is_none());
        }
    }

    #[test]
    fn only_local_settings_survive_a_restart() {
        let mut settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.endpoint().to_string(), "127.0.0.1:8000");
        settings.port = 0;
        settings.network = true;
        settings.smoothing_ms = 100;
        settings.max_age_ms = 0;
        settings.validate();
        assert_eq!(settings.endpoint().to_string(), "0.0.0.0:8000");
        assert_eq!((settings.smoothing_ms, settings.max_age_ms), (50, 50));
        settings.port = 8300;
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.endpoint().to_string(), "127.0.0.1:8300");
    }

    fn local() -> UdpSocket {
        UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
    }

    #[test]
    fn busy_port_retries_and_changing_port_releases_the_listener() {
        let mut receiver = Receiver::default();
        let occupied = local();
        let addr = occupied.local_addr().unwrap();
        let mut settings = Settings {
            port: addr.port(),
            ..Settings::default()
        };
        let now = Instant::now();
        let mut poll = |settings, millis| {
            receiver
                .poll(Some(settings), now + Duration::from_millis(millis), false)
                .unwrap()
                .status
        };
        assert_eq!(poll(settings, 0), HeadStatus::OscBusy);
        drop(occupied);
        assert_eq!(poll(settings, 500), HeadStatus::OscBusy);
        assert_eq!(poll(settings, 1000), HeadStatus::OscWaiting);
        let other = local();
        settings.port = other.local_addr().unwrap().port();
        assert_eq!(poll(settings, 1001), HeadStatus::OscBusy);
        UdpSocket::bind(addr).unwrap();
    }

    #[test]
    fn datagrams_reach_the_listener_and_oversize_messages_do_not_replace_the_pose() {
        let mut receiver = Receiver::default();
        let settings = Settings {
            port: 0,
            ..Settings::default()
        };
        let now = Instant::now();
        let start = receiver.poll(Some(settings), now, false).unwrap();
        assert_eq!(start.status, HeadStatus::OscWaiting);
        let addr = receiver.socket.as_ref().unwrap().local_addr().unwrap();
        let sender = local();
        let mut oversized = MIXED.to_vec();
        oversized[16..].fill(0);
        oversized.resize(1024, 0);
        sender.send_to(&oversized, addr).unwrap();
        sender.send_to(MIXED, addr).unwrap();
        sender.send_to(&oversized, addr).unwrap();
        // A successful send does not imply immediate delivery, even on loopback.
        let deadline = now + Duration::from_secs(2);
        loop {
            let reading = receiver
                .poll(Some(settings), Instant::now(), false)
                .unwrap();
            if reading.new_sample {
                same(
                    reading.goal.unwrap(),
                    Quaternion::from_euler([35., 25., -10.]),
                );
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(receiver.poll(None, Instant::now(), false).is_none());
        UdpSocket::bind(addr).unwrap();
    }

    #[test]
    fn only_new_valid_samples_renew_tracking_and_expiry_preserves_recenter() {
        let mut receiver = Receiver::default();
        let now = Instant::now();
        let tick = |ms| now + Duration::from_millis(ms);
        let sample = decode(MIXED);
        let raw = Quaternion::from_euler([35., 25., -10.]);
        same(receiver.track(sample, now, 100, false).goal.unwrap(), raw);
        let centered = receiver.track(None, tick(10), 100, true);
        assert!(!centered.new_sample);
        same(centered.goal.unwrap(), Quaternion::default());
        assert!(receiver.track(sample, tick(20), 100, false).new_sample);
        let still = receiver.track(decode(b"/ypr"), tick(119), 100, false);
        assert_eq!(still.status, HeadStatus::OscActive);
        let frozen = receiver.track(None, tick(120), 100, false);
        assert_eq!(frozen.status, HeadStatus::OscFrozen);
        assert!(frozen.goal.is_none());
        assert!(receiver.track(None, tick(121), 500, true).goal.is_none());
        let resumed = receiver.track(Some([0.; 3]), tick(130), 500, false);
        same(resumed.goal.unwrap(), raw.conjugate());
    }
}
