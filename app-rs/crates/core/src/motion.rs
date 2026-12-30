//! Avatar motion and the pulsing status dot (CHAR-002, ROSTER-009), as pure
//! functions of time: the Electron app's CSS keyframes (`styles.css`
//! `char-breathe` / `char-bob` / `char-wiggle` / `char-hop`, `acp-dot-pulse`)
//! sampled at `t` ms. The app draws a frame from the result; GPUI images can't
//! rotate, so the wiggle's ±9° turn about the chin becomes the sideways shift
//! the top of the face would make.

use crate::roster::Motion;

/// A face's transform, in fractions of the face's size (`dx`, `dy`) and as
/// scale factors (`sx`, `sy`); the identity is `(0, 0, 1, 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub dx: f32,
    pub dy: f32,
    pub sx: f32,
    pub sy: f32,
}

pub const STILL: Frame = Frame { dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0 };

/// The animation's length in ms.
pub fn period_ms(m: Motion) -> u64 {
    match m {
        Motion::Idle => 3200,
        Motion::Busy => 900,
        Motion::Alert => 1600,
        Motion::Done => 700,
    }
}

/// Done plays once; the others loop.
pub fn loops(m: Motion) -> bool {
    m != Motion::Done
}

/// CSS `ease-in-out` (cubic-bezier(0.42, 0, 0.58, 1)) at progress `x`.
fn ease_in_out(x: f32) -> f32 {
    cubic_bezier(0.42, 0.0, 0.58, 1.0, x)
}

/// CSS `ease-out` (cubic-bezier(0, 0, 0.58, 1)).
fn ease_out(x: f32) -> f32 {
    cubic_bezier(0.0, 0.0, 0.58, 1.0, x)
}

fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let bez = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    // Solve bez_x(t) = x by bisection (monotonic for these curves).
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}

/// Interpolate keyframes `(offset, value)` at progress `p` with `ease` per segment.
fn keyframes(frames: &[(f32, [f32; 3])], p: f32, ease: fn(f32) -> f32) -> [f32; 3] {
    for w in frames.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if p >= a && p <= b {
            let k = if b > a { ease((p - a) / (b - a)) } else { 1.0 };
            return [va[0] + (vb[0] - va[0]) * k, va[1] + (vb[1] - va[1]) * k, va[2] + (vb[2] - va[2]) * k];
        }
    }
    frames.last().map_or([0.0, 1.0, 1.0], |f| f.1)
}

/// How far the top of the face moves sideways when it turns 9° about a point
/// 90 % down (CSS `transform-origin: 50% 90%`), as a fraction of its height,
/// averaged over the face (half the top's travel).
const WIGGLE_SHIFT: f32 = 0.9 * 0.156_434_47 / 2.0;

/// The face's transform at `elapsed` ms since the motion started.
pub fn frame(m: Motion, elapsed_ms: u64) -> Frame {
    let period = period_ms(m);
    let p = if loops(m) {
        (elapsed_ms % period) as f32 / period as f32
    } else if elapsed_ms >= period {
        return STILL;
    } else {
        elapsed_ms as f32 / period as f32
    };
    match m {
        // 50% { scale(1.035) }
        Motion::Idle => {
            let [s, ..] = keyframes(&[(0.0, [1.0, 0.0, 0.0]), (0.5, [1.035, 0.0, 0.0]), (1.0, [1.0, 0.0, 0.0])], p, ease_in_out);
            Frame { dx: 0.0, dy: 0.0, sx: s, sy: s }
        }
        // 50% { translateY(-7%) }
        Motion::Busy => {
            let [y, ..] = keyframes(&[(0.0, [0.0, 0.0, 0.0]), (0.5, [-0.07, 0.0, 0.0]), (1.0, [0.0, 0.0, 0.0])], p, ease_in_out);
            Frame { dy: y, ..STILL }
        }
        // 0/50/100% 0°, 10%/30% -9°, 20%/40% +9°
        Motion::Alert => {
            let w = WIGGLE_SHIFT;
            let [x, ..] = keyframes(
                &[
                    (0.0, [0.0, 0.0, 0.0]),
                    (0.1, [-w, 0.0, 0.0]),
                    (0.2, [w, 0.0, 0.0]),
                    (0.3, [-w, 0.0, 0.0]),
                    (0.4, [w, 0.0, 0.0]),
                    (0.5, [0.0, 0.0, 0.0]),
                    (1.0, [0.0, 0.0, 0.0]),
                ],
                p,
                ease_in_out,
            );
            Frame { dx: x, ..STILL }
        }
        // translateY + scale(x, y), ease-out
        Motion::Done => {
            let [y, sx, sy] = keyframes(
                &[
                    (0.0, [0.0, 1.0, 1.0]),
                    (0.15, [0.0, 1.06, 0.92]),
                    (0.45, [-0.16, 0.97, 1.04]),
                    (0.75, [0.0, 1.04, 0.96]),
                    (1.0, [0.0, 1.0, 1.0]),
                ],
                p,
                ease_out,
            );
            Frame { dx: 0.0, dy: y, sx, sy }
        }
    }
}

/// `acp-dot-pulse` (1.4 s, ease-out): a ring around the dot growing from 0 to
/// 5 px while fading from 60 % to nothing by 70 %. Returns (spread px, alpha).
pub const PULSE_MS: u64 = 1400;

pub fn dot_pulse(t_ms: u64) -> (f32, f32) {
    let p = (t_ms % PULSE_MS) as f32 / PULSE_MS as f32;
    if p >= 0.7 {
        return (5.0, 0.0);
    }
    let k = ease_out(p / 0.7);
    (5.0 * k, 0.6 * (1.0 - k))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn keyframe_peaks() {
        assert!(close(frame(Motion::Busy, 450).dy, -0.07));
        assert!(close(frame(Motion::Busy, 0).dy, 0.0));
        assert!(close(frame(Motion::Idle, 1600).sx, 1.035));
        assert!(close(frame(Motion::Alert, 160).dx, -WIGGLE_SHIFT));
        assert!(close(frame(Motion::Alert, 320).dx, WIGGLE_SHIFT));
        assert!(close(frame(Motion::Alert, 1200).dx, 0.0));
        let hop = frame(Motion::Done, 315);
        assert!(close(hop.dy, -0.16) && close(hop.sx, 0.97) && close(hop.sy, 1.04));
        // Done plays once.
        assert_eq!(frame(Motion::Done, 700), STILL);
        assert_eq!(frame(Motion::Done, 5000), STILL);
        // Loops wrap.
        assert_eq!(frame(Motion::Busy, 450), frame(Motion::Busy, 1350));
    }

    #[test]
    fn pulse() {
        let (s0, a0) = dot_pulse(0);
        assert!(close(s0, 0.0) && close(a0, 0.6));
        let (s, a) = dot_pulse(700);
        assert!(s > 0.0 && s < 5.0 && a > 0.0 && a < 0.6);
        assert_eq!(dot_pulse(1000), (5.0, 0.0));
    }

    #[test]
    fn easing_ends() {
        assert!(close(ease_in_out(0.0), 0.0) && close(ease_in_out(1.0), 1.0) && close(ease_in_out(0.5), 0.5));
        assert!(ease_out(0.5) > 0.5);
    }
}
