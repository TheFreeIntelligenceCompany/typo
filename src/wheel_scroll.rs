//! Mouse-wheel line counts, ported from Pi 1.0.0 `packages/tui/src/wheel-scroll.ts`.
//!
//! `auto` follows event velocity on terminals that do not accelerate wheel
//! input themselves: an isolated notch moves one line while a fast spin moves
//! up to six lines per event. Local macOS terminals already accelerate, so they
//! always move one line per event.
use json::JsonValue;

/// Lines moved per mouse-wheel event, or `Auto` to accelerate fast spins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelScrollLines {
    Auto,
    Lines(u16),
}

impl Default for WheelScrollLines {
    fn default() -> Self {
        Self::Auto
    }
}

impl WheelScrollLines {
    /// Upstream `getFullscreenWheelScrollLines`: a finite number clamped to
    /// `1..=100`, anything else is `auto`.
    pub fn from_setting(value: &JsonValue) -> Self {
        match value.as_f64().filter(|value| value.is_finite()) {
            Some(lines) => Self::Lines(lines.max(1.0).min(100.0).floor() as u16),
            None => Self::Auto,
        }
    }

    /// Parse a selector value ("auto" or a number) back into a setting.
    pub fn parse_label(value: &str) -> Self {
        match value.trim().parse::<f64>() {
            Ok(lines) if lines.is_finite() => Self::Lines(lines.max(1.0).min(100.0).floor() as u16),
            _ => Self::Auto,
        }
    }

    /// Value written back to settings: `"auto"` or the clamped line count.
    pub fn json(self) -> JsonValue {
        match self {
            Self::Auto => "auto".into(),
            Self::Lines(lines) => JsonValue::Number(f64::from(lines).into()),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Auto => "auto".to_owned(),
            Self::Lines(lines) => lines.to_string(),
        }
    }

    /// Selector values: `auto`, then the fixed counts and the current numeric
    /// value, unique and sorted, exactly like the upstream row.
    pub fn choices(self) -> Vec<String> {
        let mut values: Vec<u16> = vec![1, 2, 3, 5, 10];
        if let Self::Lines(lines) = self {
            if !values.contains(&lines) {
                values.push(lines);
            }
        }
        values.sort_unstable();
        let mut choices = vec!["auto".to_owned()];
        choices.extend(values.into_iter().map(|lines| lines.to_string()));
        choices
    }
}

/// Several events closer than this belong to one physical notch or come from a
/// high-resolution source; they move one line each and do not accelerate.
const BURST_GAP_MS: f64 = 5.0;
/// A pause longer than this ends a scroll gesture.
const GESTURE_GAP_MS: f64 = 200.0;
/// Average event gap that maps to one line per event.
const REFERENCE_GAP_MS: f64 = 100.0;
const MAX_AUTO_LINES: f64 = 6.0;

/// Local macOS terminals receive wheel and trackpad deltas the OS already
/// accelerated and emit one event per line. Other platforms, and SSH sessions
/// where the client platform is unknown, usually send one event per notch.
pub fn terminal_accelerates_wheel() -> bool {
    cfg!(target_os = "macos")
        && ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
            .into_iter()
            .all(|name| std::env::var_os(name).is_none())
}

pub struct WheelScrollAccelerator {
    lines: WheelScrollLines,
    accelerate: bool,
    last_time: f64,
    last_direction: i8,
    average_gap: Option<f64>,
    carry: f64,
}

impl WheelScrollAccelerator {
    pub fn new(lines: WheelScrollLines) -> Self {
        Self::with_accel(lines, !terminal_accelerates_wheel())
    }

    pub fn with_accel(lines: WheelScrollLines, accelerate: bool) -> Self {
        Self {
            lines,
            accelerate,
            last_time: f64::NEG_INFINITY,
            last_direction: 0,
            average_gap: None,
            carry: 0.0,
        }
    }

    pub fn set_lines(&mut self, lines: WheelScrollLines) {
        self.lines = lines;
        self.reset();
    }

    /// Positive line count for one wheel event in `direction` at `now_millis`.
    pub fn next(&mut self, direction: i8, now_millis: f64) -> usize {
        if let WheelScrollLines::Lines(lines) = self.lines {
            return usize::from(lines.max(1));
        }
        if !self.accelerate {
            return 1;
        }
        let gap = now_millis - self.last_time;
        let same_gesture = direction == self.last_direction && gap <= GESTURE_GAP_MS;
        self.last_time = now_millis;
        self.last_direction = direction;
        if !same_gesture {
            self.average_gap = None;
            self.carry = 0.0;
            return 1;
        }
        if gap < BURST_GAP_MS {
            return 1;
        }
        self.average_gap = Some(match self.average_gap {
            Some(average) => (average + gap) / 2.0,
            None => gap,
        });
        let gap = self
            .average_gap
            .unwrap_or(REFERENCE_GAP_MS)
            .max(BURST_GAP_MS);
        let lines = MAX_AUTO_LINES.min(1.0f64.max(REFERENCE_GAP_MS / gap)) + self.carry;
        let whole = lines.floor();
        self.carry = lines - whole;
        whole.max(0.0) as usize
    }

    fn reset(&mut self) {
        self.last_time = f64::NEG_INFINITY;
        self.last_direction = 0;
        self.average_gap = None;
        self.carry = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_lines_are_used_verbatim() {
        let mut wheel = WheelScrollAccelerator::with_accel(WheelScrollLines::Lines(3), true);
        assert_eq!(wheel.next(1, 0.0), 3);
        assert_eq!(wheel.next(1, 1.0), 3);
        assert_eq!(wheel.next(-1, 2.0), 3);
    }

    #[test]
    fn auto_without_acceleration_moves_one_line() {
        let mut wheel = WheelScrollAccelerator::with_accel(WheelScrollLines::Auto, false);
        for at in 0..5 {
            assert_eq!(wheel.next(1, f64::from(at) * 20.0), 1);
        }
    }

    #[test]
    fn auto_accelerates_a_fast_spin_and_resets_between_gestures() {
        let mut wheel = WheelScrollAccelerator::with_accel(WheelScrollLines::Auto, true);
        // An isolated notch starts the gesture with one line.
        assert_eq!(wheel.next(1, 0.0), 1);
        // Notches 100 ms apart move one line each.
        assert_eq!(wheel.next(1, 100.0), 1);
        // 50 ms apart move one, then 20 ms apart two more from the carry.
        assert_eq!(wheel.next(1, 150.0), 1);
        assert_eq!(wheel.next(1, 170.0), 2);
        // 6 ms apart keep accelerating up to the six-line cap.
        assert_eq!(wheel.next(1, 176.0), 4);
        // A pause longer than the gesture gap restarts at one line.
        assert_eq!(wheel.next(1, 500.0), 1);
        // Reversing direction starts a new gesture immediately.
        assert_eq!(wheel.next(-1, 505.0), 1);
        // Events inside one physical notch never accelerate.
        assert_eq!(wheel.next(-1, 507.0), 1);
    }

    #[test]
    fn auto_never_exceeds_six_lines_and_keeps_fractional_carry() {
        let mut wheel = WheelScrollAccelerator::with_accel(WheelScrollLines::Auto, true);
        assert_eq!(wheel.next(-1, 0.0), 1);
        assert_eq!(wheel.next(-1, 6.0), 6);
        // Events inside one physical notch stay at one line.
        assert_eq!(wheel.next(-1, 8.0), 1);
        assert_eq!(wheel.next(-1, 14.0), 6);
    }

    /// Decode one constructor/`setLines` argument the way Pi's class does:
    /// explicit finite numbers are floored to at least one line, `"auto"`
    /// stays automatic, and any other value behaves like one explicit line.
    /// This deliberately does not use [`WheelScrollLines::from_setting`],
    /// which applies the settings selector's separate 1..=100 clamp.
    fn wheel_lines_from_arg(value: &json::JsonValue) -> WheelScrollLines {
        match value.as_str() {
            Some("auto") => WheelScrollLines::Auto,
            Some(other) => panic!("unsupported wheel line setting {other:?}"),
            None => {
                let lines = value
                    .as_f64()
                    .filter(|lines| lines.is_finite())
                    .unwrap_or(1.0);
                WheelScrollLines::Lines(lines.max(1.0).floor().min(f64::from(u16::MAX)) as u16)
            }
        }
    }

    /// Replays the recorded calls of `packages/tui/test/wheel-scroll.test.ts`
    /// against this module. `tests/reference/wheel-scroll-suite.py` records
    /// them from the pinned suite running on Pi's own TypeScript class.
    #[test]
    #[ignore = "driven by tests/reference/wheel-scroll-suite.py on the pinned Pi checkout"]
    fn upstream_suite_adapter() {
        let inputs = std::fs::read_to_string(
            std::env::var_os("PI_UPSTREAM_INPUTS").expect("PI_UPSTREAM_INPUTS"),
        )
        .expect("read adapter inputs");
        let inputs = json::parse(&inputs).expect("parse adapter inputs");
        let mut accelerators: Vec<WheelScrollAccelerator> = Vec::new();
        let mut results = json::JsonValue::new_array();
        for call in inputs.members() {
            let args = &call["args"];
            let op = call["op"].as_str().expect("operation name");
            let value = match op {
                "new" => {
                    let lines = wheel_lines_from_arg(&args[0]);
                    let accelerate = args[1].as_bool().unwrap_or_else(terminal_accelerates_wheel);
                    accelerators.push(WheelScrollAccelerator::with_accel(lines, accelerate));
                    json::JsonValue::Number((accelerators.len() - 1).into())
                }
                "setLines" => {
                    let index = args[0].as_usize().expect("accelerator handle");
                    accelerators[index].set_lines(wheel_lines_from_arg(&args[1]));
                    json::JsonValue::Null
                }
                "next" => {
                    let index = args[0].as_usize().expect("accelerator handle");
                    let direction = args[1].as_i8().expect("wheel direction");
                    let now = args[2].as_f64().expect("event time");
                    json::JsonValue::Number(
                        (accelerators[index].next(direction, now) as f64).into(),
                    )
                }
                other => panic!("unsupported upstream operation {other}"),
            };
            results.push(value).unwrap();
        }
        std::fs::write(
            std::env::var_os("PI_UPSTREAM_OUTPUTS").unwrap(),
            results.dump(),
        )
        .unwrap();
    }

    #[test]
    fn upstream_adapter_preserves_fractional_and_platform_settings() {
        assert_eq!(
            wheel_lines_from_arg(&json::parse("0.5").unwrap()),
            WheelScrollLines::Lines(1)
        );
        assert_eq!(
            wheel_lines_from_arg(&json::parse("3").unwrap()),
            WheelScrollLines::Lines(3)
        );
        assert_eq!(
            wheel_lines_from_arg(&json::parse("\"auto\"").unwrap()),
            WheelScrollLines::Auto
        );
        // Pi's constructor default is `!terminalAcceleratesWheel()`; the adapter's
        // shim computes that same value and passes it explicitly.
        let mut inferred = WheelScrollAccelerator::new(WheelScrollLines::Auto);
        let mut explicit = WheelScrollAccelerator::with_accel(
            WheelScrollLines::Auto,
            !terminal_accelerates_wheel(),
        );
        for (direction, now) in [(1, 0.0), (1, 20.0), (-1, 25.0), (1, 500.0)] {
            assert_eq!(inferred.next(direction, now), explicit.next(direction, now));
        }
    }

    #[test]
    fn settings_round_trip_and_choices_match_upstream() {
        assert_eq!(
            WheelScrollLines::from_setting(&json::parse("\"auto\"").unwrap()),
            WheelScrollLines::Auto
        );
        assert_eq!(
            WheelScrollLines::from_setting(&json::parse("250").unwrap()),
            WheelScrollLines::Lines(100)
        );
        assert_eq!(
            WheelScrollLines::from_setting(&json::parse("0").unwrap()),
            WheelScrollLines::Lines(1)
        );
        assert_eq!(
            WheelScrollLines::from_setting(&json::parse("\"7\"").unwrap()),
            WheelScrollLines::Auto
        );
        assert_eq!(
            WheelScrollLines::Auto.json(),
            json::parse("\"auto\"").unwrap()
        );
        assert_eq!(
            WheelScrollLines::Lines(7).choices(),
            ["auto", "1", "2", "3", "5", "7", "10"]
        );
        assert_eq!(
            WheelScrollLines::Lines(3).choices(),
            ["auto", "1", "2", "3", "5", "10"]
        );
    }
}
