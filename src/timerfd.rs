use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd};

use crate::app::ScheduleTypeArg;

pub fn make_timerfd(rate: usize, mode: ScheduleTypeArg) -> Option<OwnedFd> {
    if rate == 0 {
        return None;
    }
    unsafe {
        let fd = libc::timerfd_create(libc::CLOCK_MONOTONIC, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK);
        if fd < 0 {
            eprintln!("timerfd_create failed: {}", std::io::Error::last_os_error());
            return None;
        }
        let interval = match mode {
            ScheduleTypeArg::Batch => libc::timespec { tv_sec: 1, tv_nsec: 0 },
            ScheduleTypeArg::Continuous => {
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
            eprintln!("timerfd_settime failed: {}", std::io::Error::last_os_error());
            libc::close(fd);
            return None;
        }
        Some(OwnedFd::from_raw_fd(fd))
    }
}

/// A disarmed one-shot monotonic timerfd (used to schedule GUI repaints).
pub fn make_gui_timerfd() -> Option<OwnedFd> {
    unsafe {
        let fd = libc::timerfd_create(libc::CLOCK_MONOTONIC, libc::TFD_CLOEXEC | libc::TFD_NONBLOCK);
        if fd < 0 {
            eprintln!("gui timerfd_create failed: {}", std::io::Error::last_os_error());
            return None;
        }
        Some(OwnedFd::from_raw_fd(fd))
    }
}

/// Arm a one-shot timerfd to fire after `delay`. A zero/very small delay fires
/// immediately; `Duration::MAX` disarms it.
pub fn arm_timerfd(fd: &OwnedFd, delay: std::time::Duration) {
    let spec = if delay >= std::time::Duration::from_secs(3600) {
        libc::itimerspec {
            it_interval: libc::timespec { tv_sec: 0, tv_nsec: 0 },
            it_value: libc::timespec { tv_sec: 0, tv_nsec: 0 },
        }
    } else {
        // A zero it_value would *disarm* the timer; clamp to 1ns so "repaint
        // now" still fires on the next loop iteration.
        let ns = (delay.as_nanos().min(i64::MAX as u128) as u64).max(1);
        libc::itimerspec {
            it_interval: libc::timespec { tv_sec: 0, tv_nsec: 0 },
            it_value: libc::timespec {
                tv_sec: (ns / 1_000_000_000) as libc::time_t,
                tv_nsec: (ns % 1_000_000_000) as libc::c_long,
            },
        }
    };
    unsafe {
        libc::timerfd_settime(fd.as_raw_fd(), 0, &spec, std::ptr::null_mut());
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
