#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    OnPace,
    Ahead,
    Behind,
}

pub fn classify_pace(
    _baseline: (f64, i64),
    _current: (f64, i64),
    _target: (f64, i64),
    _margin: f64,
) -> Pace {
    Pace::OnPace
}

#[cfg(test)]
mod tests {
    use super::{Pace, classify_pace};

    #[test]
    fn follows_the_line_with_inclusive_margin_edges() {
        let baseline = (20.0, 100);
        let target = (60.0, 300);
        let margin = 5.0;

        for (current, expected) in [
            ((40.0, 200), Pace::OnPace),
            ((35.0, 200), Pace::OnPace),
            ((45.0, 200), Pace::OnPace),
            ((46.0, 200), Pace::Ahead),
            ((34.0, 200), Pace::Behind),
            ((55.0, 300), Pace::OnPace),
            ((65.0, 300), Pace::OnPace),
            ((66.0, 300), Pace::Ahead),
            ((54.0, 300), Pace::Behind),
        ] {
            assert_eq!(
                classify_pace(baseline, current, target, margin),
                expected,
                "pace at {current:?}"
            );
        }
    }
}
