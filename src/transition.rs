use std::time::Duration;

use crate::{paint::layers, resolver::values::value_parts};

/// Default CSS `ease` cubic Bézier control points.
pub const EASE: [f64; 4] = [0.25, 0.1, 0.25, 1.0];

/// Parse a CSS `<time>` value (`ms` or `s`) into seconds.
pub fn parse_duration_seconds(value: &str) -> Option<f64> {
    seconds(value.trim())
}

/// Parse a CSS `<easing-function>` (`linear`, `ease`, `ease-in`, `ease-out`,
/// `ease-in-out`, or `cubic-bezier(x1, y1, x2, y2)`).
pub fn parse_easing_curve(value: &str) -> Option<[f64; 4]> {
    easing_curve(value.trim())
}

/// Duration, delay and easing of the winning transition for one CSS property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    duration: f64,
    delay: f64,
    easing: [f64; 4],
}

impl Timing {
    /// Find the last shorthand entry matching the property or `all`.
    /// This supports time values, the built-in curves, and cubic Béziers.
    pub fn for_property(shorthand: &str, property: &str) -> Option<Self> {
        layers(shorthand)
            .filter_map(Self::parse)
            .filter(|(name, _)| *name == "all" || *name == property)
            .map(|(_, timing)| timing)
            .last()
    }

    fn parse(item: &str) -> Option<(&str, Self)> {
        let mut property = None;
        let mut times = Vec::with_capacity(2);
        let mut easing = None;
        for part in value_parts(item) {
            if let Some(time) = seconds(part) {
                times.push(time);
            } else if let Some(value) = easing_curve(part) {
                if easing.replace(value).is_some() {
                    return None;
                }
            } else if property.replace(part).is_some() {
                return None;
            }
        }
        let duration = times.first().copied().unwrap_or(0.0);
        let delay = times.get(1).copied().unwrap_or(0.0);
        if times.len() > 2 || duration < 0.0 {
            return None;
        }
        Some((
            property.unwrap_or("all"),
            Self {
                duration,
                delay,
                easing: easing.unwrap_or(EASE),
            },
        ))
    }

    pub(crate) fn end_seconds(self) -> f64 {
        self.delay + self.duration
    }

    pub fn progress(self, seconds: f64) -> f64 {
        if self.duration == 0.0 {
            return f64::from(seconds >= self.delay);
        }
        sample_cubic_bezier(
            ((seconds - self.delay) / self.duration).clamp(0.0, 1.0),
            self.easing,
        )
    }

    fn shortened(self, factor: f64) -> Self {
        Self {
            duration: self.duration * factor,
            delay: if self.delay < 0.0 {
                self.delay * factor
            } else {
                self.delay
            },
            ..self
        }
    }
}

/// Solve the x-coordinate of a CSS cubic Bézier at the given normalized time.
pub fn sample_cubic_bezier(progress: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    if matches!(progress, 0.0 | 1.0) {
        return progress;
    }
    let cubic = |t: f64, p1, p2| {
        let remaining = 1.0 - t;
        3.0 * remaining * remaining * t * p1 + 3.0 * remaining * t * t * p2 + t * t * t
    };
    let (mut lower, mut upper) = (0.0, 1.0);
    for _ in 0..24 {
        let t = (lower + upper) * 0.5;
        if cubic(t, x1, x2) < progress {
            lower = t;
        } else {
            upper = t;
        }
    }
    cubic((lower + upper) * 0.5, y1, y2)
}

fn seconds(value: &str) -> Option<f64> {
    if value.len() >= 2 && value[value.len() - 2..].eq_ignore_ascii_case("ms") {
        return finite(&value[..value.len() - 2]).map(|value| value / 1000.0);
    }
    if value.len() >= 1 && value[value.len() - 1..].eq_ignore_ascii_case("s") {
        return finite(&value[..value.len() - 1]);
    }
    None
}

pub(crate) fn finite(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn easing_curve(value: &str) -> Option<[f64; 4]> {
    let lower = value.to_ascii_lowercase();
    Some(match lower.as_str() {
        "linear" => [0.0, 0.0, 1.0, 1.0],
        "ease" => EASE,
        "ease-in" => [0.42, 0.0, 1.0, 1.0],
        "ease-out" => [0.0, 0.0, 0.58, 1.0],
        "ease-in-out" => [0.42, 0.0, 0.58, 1.0],
        _ => {
            let args = lower.strip_prefix("cubic-bezier(")?.strip_suffix(')')?;
            let values: [f64; 4] = args
                .split(',')
                .map(|arg| finite(arg.trim()))
                .collect::<Option<Vec<_>>>()?
                .try_into()
                .ok()?;
            if !(0.0..=1.0).contains(&values[0]) || !(0.0..=1.0).contains(&values[2]) {
                return None;
            }
            values
        }
    })
}

/// A normalized transition between two cascade states. Sample it with a host
/// clock, then use the result to interpolate the applicable CSS value.
#[derive(Clone, Copy, Debug, Default)]
pub struct StateTransition {
    active: bool,
    running: Option<Running>,
}

#[derive(Clone, Copy, Debug)]
struct Running {
    started: Duration,
    timing: Timing,
    from: f64,
    reversing_factor: f64,
}

impl StateTransition {
    pub fn settled(active: bool) -> Self {
        Self {
            active,
            running: None,
        }
    }

    pub fn retarget(&mut self, active: bool, timing: Option<Timing>, now: Duration) {
        if self.active == active {
            return;
        }
        let (from, _) = self.sample(now);
        let reversing_factor = self
            .running
            .filter(|run| run.is_running(now))
            .map_or(1.0, |run| {
                // CSS transitions shorten reversals in proportion to the eased
                // distance already traveled, including consecutive reversals.
                (run.progress(now) * run.reversing_factor + 1.0 - run.reversing_factor)
                    .abs()
                    .min(1.0)
            });
        self.active = active;
        self.running = timing
            .map(|timing| timing.shortened(reversing_factor))
            .filter(|timing| timing.end_seconds() > 0.0 && from != f64::from(active))
            .map(|timing| Running {
                started: now,
                timing,
                from,
                reversing_factor,
            });
    }

    /// Return the interpolated state weight and whether another frame is due.
    pub fn sample(self, now: Duration) -> (f64, bool) {
        let target = f64::from(self.active);
        self.running
            .filter(|run| run.is_running(now))
            .map_or((target, false), |run| {
                (run.from + (target - run.from) * run.progress(now), true)
            })
    }
}

impl Running {
    fn progress(self, now: Duration) -> f64 {
        self.timing
            .progress(now.saturating_sub(self.started).as_secs_f64())
    }

    fn is_running(self, now: Duration) -> bool {
        now.saturating_sub(self.started).as_secs_f64() < self.timing.end_seconds()
    }
}

/// Interpolate legacy sRGB colors using premultiplied alpha and return
/// unpremultiplied channels in the unit interval.
pub fn interpolate_srgb(from: [u8; 4], to: [u8; 4], progress: f32) -> [f32; 4] {
    let from = from.map(|channel| channel as f32 / 255.0);
    let to = to.map(|channel| channel as f32 / 255.0);
    let a = from[3] * (1.0 - progress);
    let b = to[3] * progress;
    let alpha = a + b;
    if alpha == 0.0 {
        return [0.0; 4];
    }
    std::array::from_fn(|i| {
        if i == 3 {
            alpha
        } else {
            (from[i] * a + to[i] * b) / alpha
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_the_last_matching_shorthand_and_samples_reversal() {
        let enter = Timing::for_property("all 100ms ease-out, --opacity 200ms linear", "--opacity");
        let exit = Timing::for_property("all 300ms ease-in", "--opacity");
        let ms = Duration::from_millis;
        let mut outgoing = StateTransition::settled(false);
        outgoing.retarget(true, enter, ms(0));
        assert!((outgoing.sample(ms(80)).0 - 0.4).abs() < 1e-6);

        let mut incoming = StateTransition::settled(false);
        outgoing.retarget(false, exit, ms(80));
        incoming.retarget(true, enter, ms(80));
        assert!((outgoing.sample(ms(80)).0 - 0.4).abs() < 1e-6);

        let (leaving, moving_out) = outgoing.sample(ms(140));
        let (entering, moving_in) = incoming.sample(ms(140));
        assert!(moving_out && moving_in);
        assert!((0.0..0.4).contains(&leaving));
        assert!((0.0..1.0).contains(&entering));
        assert_eq!(outgoing.sample(ms(201)), (0.0, false));

        assert_eq!(
            Timing::for_property("all 100ms ease-out, color 0s", "color")
                .unwrap()
                .progress(0.0),
            1.0
        );
        assert_eq!(Timing::for_property("color 80ms", "--opacity"), None);
    }
}
