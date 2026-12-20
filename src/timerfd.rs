use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};

use carlson_wallpaper::settings::ScheduleType;

pub fn make_timerfd(rate: usize, mode: ScheduleType) -> Option<OwnedFd> {
    if rate == 0 {
        return None;
    }
    unsafe {
        let fd = libc::timerfd_create(
            libc::CLOCK_MONOTONIC,
            libc::TFD_CLOEXEC | libc::TFD_NONBLOCK,
        );
        if fd < 0 {
            eprintln!("timerfd_create failed: {}", std::io::Error::last_os_error());
            return None;
        }
        let interval = match mode {
            ScheduleType::Batch => libc::timespec {
                tv_sec: 1,
                tv_nsec: 0,
            },
            ScheduleType::Continuous => {
                // Space rotations evenly: one tile every 1/rate seconds.
                let ns = (1_000_000_000u64 / rate as u64).max(1);
                libc::timespec {
                    tv_sec: (ns / 1_000_000_000) as libc::time_t,
                    tv_nsec: (ns % 1_000_000_000) as libc::c_long,
                }
            }
        };
        let spec = libc::itimerspec {
            it_interval: interval,
            it_value: interval,
        };
        if libc::timerfd_settime(fd, 0, &spec, std::ptr::null_mut()) < 0 {
            eprintln!(
                "timerfd_settime failed: {}",
                std::io::Error::last_os_error()
            );
            libc::close(fd);
            return None;
        }
        Some(OwnedFd::from_raw_fd(fd))
    }
}

/// A repeating timerfd that fires every `period`, used to poll for external
/// changes (e.g. the config file edited by the Settings GUI).
pub fn make_poll_timerfd(period: std::time::Duration) -> Option<OwnedFd> {
    unsafe {
        let fd = libc::timerfd_create(
            libc::CLOCK_MONOTONIC,
            libc::TFD_CLOEXEC | libc::TFD_NONBLOCK,
        );
        if fd < 0 {
            eprintln!(
                "poll timerfd_create failed: {}",
                std::io::Error::last_os_error()
            );
            return None;
        }
        let ns = period.as_nanos() as u64;
        let spec = libc::itimerspec {
            it_interval: libc::timespec {
                tv_sec: (ns / 1_000_000_000) as libc::time_t,
                tv_nsec: (ns % 1_000_000_000) as libc::c_long,
            },
            it_value: libc::timespec {
                tv_sec: (ns / 1_000_000_000) as libc::time_t,
                tv_nsec: (ns % 1_000_000_000) as libc::c_long,
            },
        };
        if libc::timerfd_settime(fd, 0, &spec, std::ptr::null_mut()) < 0 {
            eprintln!(
                "poll timerfd_settime failed: {}",
                std::io::Error::last_os_error()
            );
            libc::close(fd);
            return None;
        }
        Some(OwnedFd::from_raw_fd(fd))
    }
}

pub fn drain_timerfd(fd: &OwnedFd) -> u64 {
    let mut buf = [0u8; 8];
    let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr() as *mut _, 8) };
    if n == 8 {
        u64::from_ne_bytes(buf)
    } else {
        0
    }
}
