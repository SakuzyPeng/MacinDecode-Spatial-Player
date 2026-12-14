//! Player-only camera-to-page transitions. Export takes a settled pose.
use super::layout::{Pose, mix};
use std::time::Instant;

#[derive(Default)]
pub struct Motion(Option<Travel>);
struct Travel {
    from: Pose,
    to: Pose,
    at: Instant,
    duration: f32,
}
impl Motion {
    pub fn follow(&mut self, goal: Pose, now: Instant, millis: u16) -> (Pose, bool) {
        let duration = f32::from(millis.min(3000)) / 1000.;
        let travel = self.0.get_or_insert(Travel {
            from: goal,
            to: goal,
            at: now,
            duration,
        });
        if duration == 0. {
            travel.from = goal;
            travel.to = goal;
            return (goal, false);
        }
        let t = if travel.duration == 0. {
            1.
        } else {
            (now.saturating_duration_since(travel.at).as_secs_f32() / travel.duration).min(1.)
        };
        let p = (t * t * t * (10. + t * (-15. + 6. * t))).clamp(0., 1.);
        let a = travel.from;
        let b = travel.to;
        let live = if t >= 1. {
            b
        } else {
            Pose {
                shown: mix(a.shown, b.shown, p),
                physical: mix(a.physical, b.physical, p),
                page: mix(a.page, b.page, p),
                full: mix(a.full, b.full, p),
                outside: mix(a.outside, b.outside, p),
            }
        };
        if b != goal {
            *travel = Travel {
                from: live,
                to: goal,
                at: now,
                duration,
            };
        }
        (live, live != goal)
    }
}

/// eframe doesn't expose the OS preference. Query it off the render thread
/// when a player session starts. The explicit zero-duration setting always wins.
pub fn system_reduced() -> bool {
    #[cfg(target_os = "macos")]
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "com.apple.universalaccess", "reduceMotion"])
        .output();
    #[cfg(target_os = "windows")]
    let output = {
        use std::os::windows::process::CommandExt as _;
        std::process::Command::new("reg.exe")
            .creation_flags(0x0800_0000)
            .args([
                "query",
                r"HKCU\Control Panel\Desktop\WindowMetrics",
                "/v",
                "MinAnimate",
            ])
            .output()
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output();
    output.is_ok_and(|result| {
        let s = String::from_utf8_lossy(&result.stdout);
        let value = s.split_whitespace().next_back().unwrap_or_default();
        result.status.success()
            && if cfg!(target_os = "macos") {
                matches!(value, "1" | "true")
            } else {
                matches!(value, "0" | "false")
            }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::{Mode, Style};
    #[test]
    fn interruption_starts_from_current_pose_and_settles_exactly() {
        let start = Instant::now();
        let when = |ms| start + std::time::Duration::from_millis(ms);
        let a = Pose::of(Style {
            mode: Mode::Wall,
            ..Style::default()
        });
        let b = Pose::of(Style {
            mode: Mode::Page,
            ..Style::default()
        });
        let mut motion = Motion::default();
        assert_eq!(motion.follow(a, start, 620), (a, false));
        assert_eq!(motion.follow(b, start, 620), (a, true));
        let progress = motion.follow(b, when(310), 620);
        assert!((progress.0.page - 0.5).abs() < 0.001);
        assert_eq!(progress, motion.follow(a, when(310), 620));
        assert_eq!(motion.follow(a, when(930), 620), (a, false));
        assert_eq!(motion.follow(b, when(930), 0), (b, false));
    }
}
