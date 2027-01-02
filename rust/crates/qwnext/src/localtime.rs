//! The time of the wall clock of this computer. The standard library knows only that of Greenwich.
#![allow(unsafe_code)]

use std::time::{SystemTime, UNIX_EPOCH};

use qwcore::client::teamplay::calendar;

/// Seconds since 1970, in Greenwich.
pub fn unix() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs() as i64)
}

/// Year, month, day, hour, minute, second here.
pub fn now() -> [i64; 6] {
    let here = unix() + zone();
    let [y, m, d, h, min] = calendar(here);
    [y, m, d, h, min, here.rem_euclid(60)]
}

/// Seconds that the clock here is ahead of the one in Greenwich.
#[cfg(windows)]
pub fn zone() -> i64 {
    // SYSTEMTIME: year, month, day of the week, day, hour, minute, second, milliseconds
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(out: *mut [u16; 8]);
        fn GetSystemTime(out: *mut [u16; 8]);
    }
    let (mut here, mut there) = ([0; 8], [0; 8]);
    // SAFETY: both write one SYSTEMTIME, eight u16, into a place of ours of that size.
    unsafe {
        GetLocalTime(&mut here);
        GetSystemTime(&mut there);
    }
    let minutes = |t: [u16; 8]| i64::from(t[4]) * 60 + i64::from(t[5]);
    // the days tell which way midnight is, whatever the month
    let days = match i64::from(here[2]) - i64::from(there[2]) {
        0 => 0,
        1 | -6 => 1,
        _ => -1,
    };
    let ahead = days * 1440 + minutes(here) - minutes(there);
    // the minute may have turned between the two calls
    ahead.div_euclid(15).max((ahead + 1).div_euclid(15)) * 900
}

#[cfg(target_os = "linux")]
pub fn zone() -> i64 {
    // struct tm of glibc and musl on 64 bits: nine ints, then the offset and the name of the zone
    #[repr(C)]
    struct Tm {
        parts: [i32; 9],
        offset: i64,
        name: *const u8,
    }
    unsafe extern "C" {
        fn localtime_r(when: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm {
        parts: [0; 9],
        offset: 0,
        name: std::ptr::null(),
    };
    let when = unix();
    // SAFETY: both pointers are to values of ours that live through the call, laid out as the C library does.
    let done = unsafe { localtime_r(&when, &mut tm) };
    if done.is_null() { 0 } else { tm.offset }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn zone() -> i64 {
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_zone_of_the_earth() {
        let zone = super::zone();
        assert!((-12 * 3600..=14 * 3600).contains(&zone) && zone % 900 == 0);
        assert!(super::now()[0] >= 2025);
    }
}
