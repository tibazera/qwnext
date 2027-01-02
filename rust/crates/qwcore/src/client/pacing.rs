//! How many frames a second suit a screen, and when the next one is due. No I/O.

/// QuakeWorld counts in 77ths of a second and the screen in its own rate. Where a multiple of one falls on a multiple of the
/// other (28 x 77 = 2156 beside 6 x 360 = 2160), every refresh shows a frame of the same age and every packet leaves after
/// the same number of frames. Up to three such rates from 500 to 2400, the closest matches, in rising order.
pub fn smooth_fps(hz: f64) -> Vec<i32> {
    if !(30.0..=2400.0).contains(&hz) {
        return Vec::new();
    }
    let mut all: Vec<(i32, i32)> = (1..)
        .map(|k| f64::from(k) * hz)
        .take_while(|want| *want <= 2400.0)
        .filter_map(|want| {
            let fps = (want / 77.0).round() * 77.0;
            let off = (fps - want).abs() / want;
            // a tenth of a percent is no difference
            (fps >= 500.0 && off < 0.01).then_some(((off * 1000.0).round() as i32, fps as i32))
        })
        .collect();
    all.sort_unstable();
    let mut out = Vec::new();
    for (_, fps) in all {
        if out.len() < 3 && !out.contains(&fps) {
            out.push(fps);
        }
    }
    out.sort_unstable();
    out
}

/// For a screen that waits for the frame (G-Sync, FreeSync): a little under its rate, so that it never has to wait for the
/// screen.
pub fn variable_fps(hz: f64) -> i32 {
    (hz - hz * hz / 3600.0) as i32
}

/// When the frame after the one due at `due` is due, in nanoseconds. A frame a little late does not push the next ones back,
/// which would leave the rate below the one asked for; after a real stop the count starts again.
pub fn next_due(due: u64, now: u64, slice: u64) -> u64 {
    let next = due.saturating_add(slice);
    if now > next || due > now.saturating_add(slice) {
        now.saturating_add(slice)
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_suit_the_screen() {
        assert_eq!(smooth_fps(360.0), [1078, 2156]);
        assert!(smooth_fps(165.0).len() == 3 && smooth_fps(165.0)[0] == 1155); // 7 x 165 = 15 x 77
        assert!(!smooth_fps(143.98).is_empty());
        assert!(smooth_fps(0.0).is_empty() && smooth_fps(f64::NAN).is_empty());
        assert_eq!([360.0, 144.0].map(variable_fps), [324, 138]);
    }

    #[test]
    fn a_late_frame_does_not_push_the_next() {
        assert_eq!(next_due(1000, 1000, 100), 1100);
        assert_eq!(next_due(1000, 1040, 100), 1100);
        assert_eq!(next_due(1000, 5000, 100), 5100);
        assert_eq!(next_due(9000, 1000, 100), 1100);
    }
}
