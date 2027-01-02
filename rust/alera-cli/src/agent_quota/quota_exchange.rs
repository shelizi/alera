// How much of the week one full five-hour period costs.
//
// Both figures come from the same readings, so the change of one can be set
// against the change of the other. A stretch in which either was reset is left
// out, because nobody saw what was used before the reset.

/// Use of a five-hour period below this says little: providers round the week
/// to whole percent, and ten points are about one of them.
const MIN_EXCHANGE_USE: f64 = 10.0;
/// Stretches needed before a figure is given, and the use they must show
/// together. One rounded percent then moves the result by a few points at most.
const MIN_EXCHANGE_SAMPLES: usize = 3;
const MIN_EXCHANGE_TOTAL: f64 = 60.0;
/// Plans and their limits change over weeks, not days.
const EXCHANGE_HALF_LIFE_MS: f64 = (14 * DAY_MS) as f64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct QuotaExchange {
    /// Percent of the week for a five-hour period used from 0 to 100 percent.
    /// None as long as there are too few samples.
    week_per_session: Option<f64>,
    /// Five-hour periods that could be compared.
    samples: usize,
}

/// The value that was seen at a time, if one was.
fn point_at(points: &[QuotaPacePoint], at: i64) -> Option<&QuotaPacePoint> {
    let next = points.partition_point(|point| point.fetched_at <= at);
    points[..next]
        .last()
        .filter(|point| at <= point.last_seen_at)
}

fn quota_exchange(session: &[QuotaPacePoint], week: &[QuotaPacePoint]) -> QuotaExchange {
    let mut times: Vec<i64> = session
        .iter()
        .chain(week)
        .flat_map(|point| [point.fetched_at, point.last_seen_at])
        .collect();
    times.sort_unstable();
    times.dedup();
    let Some(newest) = times.last().copied() else {
        return QuotaExchange::default();
    };
    let mut stretches: Vec<(i64, f64, f64)> = Vec::new();
    let mut last: Option<(&QuotaPacePoint, &QuotaPacePoint)> = None;
    for at in times {
        // Read at the same time, or not comparable.
        let (Some(five), Some(seven)) = (point_at(session, at), point_at(week, at)) else {
            continue;
        };
        let (Some(five_used), Some(seven_used)) = (five.used_percent, seven.used_percent) else {
            continue;
        };
        let goes_on = last.filter(|(old_five, old_seven)| {
            !did_reset_between(old_five, five) && !did_reset_between(old_seven, seven)
        });
        match (goes_on, stretches.last_mut()) {
            (Some((old_five, old_seven)), Some(stretch)) => {
                stretch.0 = at;
                stretch.1 += five_used - old_five.used_percent.unwrap_or(five_used);
                stretch.2 += seven_used - old_seven.used_percent.unwrap_or(seven_used);
            }
            _ => stretches.push((at, 0.0, 0.0)),
        }
        last = Some((five, seven));
    }
    stretches.retain(|(_, five, _)| *five >= MIN_EXCHANGE_USE);
    let samples = stretches.len();
    let total: f64 = stretches.iter().map(|(_, five, _)| five).sum();
    let (mut five_sum, mut seven_sum) = (0.0, 0.0);
    for (at, five, seven) in stretches {
        let weight = 0.5_f64.powf((newest - at) as f64 / EXCHANGE_HALF_LIFE_MS);
        five_sum += five * weight;
        seven_sum += seven * weight;
    }
    let enough = samples >= MIN_EXCHANGE_SAMPLES && total >= MIN_EXCHANGE_TOTAL;
    QuotaExchange {
        // A week that did not move at all was not read closely enough.
        week_per_session: (enough && seven_sum > 0.0).then(|| seven_sum / five_sum * 100.0),
        samples,
    }
}

#[cfg(test)]
mod quota_exchange_tests {
    use super::*;

    const START: i64 = 1_000_000_000_000;

    fn point(at: i64, used: f64, resets_at: i64) -> QuotaPacePoint {
        QuotaPacePoint {
            fetched_at: at,
            last_seen_at: at,
            used_percent: Some(used),
            remaining_amount: None,
            resets_at: Some(resets_at),
            pace_scope: None,
        }
    }

    /// Five-hour periods in a row, each used by `use_of` while the week rises
    /// by `week_of`.
    fn periods(uses: &[(f64, f64)]) -> (Vec<QuotaPacePoint>, Vec<QuotaPacePoint>) {
        let week_reset = START + WEEK_MS;
        let (mut session, mut week) = (Vec::new(), Vec::new());
        let mut used = 0.0;
        for (index, (use_of, week_of)) in uses.iter().enumerate() {
            let begin = START + index as i64 * SESSION_MS;
            let reset = begin + SESSION_MS;
            session.push(point(begin + 60_000, 0.0, reset));
            week.push(point(begin + 60_000, used, week_reset));
            used += week_of;
            session.push(point(begin + 4 * HOUR_MS, *use_of, reset));
            week.push(point(begin + 4 * HOUR_MS, used, week_reset));
            // Used between two readings with a reset in between: nobody can
            // say to which period it belongs.
            used += 1.0;
        }
        (session, week)
    }

    #[test]
    fn a_full_period_is_set_against_the_week() {
        let (session, week) = periods(&[(50.0, 6.0), (50.0, 6.0), (100.0, 12.0)]);
        let exchange = quota_exchange(&session, &week);
        assert_eq!(exchange.samples, 3);
        let share = exchange.week_per_session.unwrap();
        assert!((share - 12.0).abs() < 0.01, "{share}");
    }

    #[test]
    fn too_few_samples_give_no_figure() {
        assert_eq!(quota_exchange(&[], &[]), QuotaExchange::default());
        let (session, week) = periods(&[(80.0, 8.0), (80.0, 8.0)]);
        let exchange = quota_exchange(&session, &week);
        assert_eq!((exchange.samples, exchange.week_per_session), (2, None));
        // Hardly used periods are no samples.
        let (session, week) = periods(&[(80.0, 8.0), (80.0, 8.0), (5.0, 1.0)]);
        assert_eq!(quota_exchange(&session, &week).samples, 2);
        let (session, week) = periods(&[(12.0, 1.0), (12.0, 1.0), (12.0, 2.0)]);
        assert_eq!(quota_exchange(&session, &week).week_per_session, None);
        let (session, week) = periods(&[(80.0, 0.0); 3]);
        assert_eq!(quota_exchange(&session, &week).week_per_session, None);
    }

    #[test]
    fn a_reset_of_the_week_ends_a_stretch() {
        let reset = START + 10 * SESSION_MS;
        let session = [
            point(START, 0.0, reset),
            point(START + HOUR_MS, 40.0, reset),
            point(START + 2 * HOUR_MS, 80.0, reset),
        ];
        let week = [
            point(START, 90.0, START + HOUR_MS),
            point(START + HOUR_MS, 0.0, START + WEEK_MS),
            point(START + 2 * HOUR_MS, 5.0, START + WEEK_MS),
        ];
        assert_eq!(quota_exchange(&session, &week).samples, 1);
    }

    #[test]
    fn recent_periods_count_more_than_old_ones() {
        let (mut session, mut week) = periods(&[(100.0, 20.0), (100.0, 20.0)]);
        let (later_session, later_week) = periods(&[(100.0, 10.0), (100.0, 10.0)]);
        let later = |points: Vec<QuotaPacePoint>| {
            points.into_iter().map(|mut point| {
                point.fetched_at += 28 * DAY_MS;
                point.last_seen_at += 28 * DAY_MS;
                point.resets_at = point.resets_at.map(|at| at + 28 * DAY_MS);
                point
            })
        };
        session.extend(later(later_session));
        week.extend(later(later_week));
        let share = quota_exchange(&session, &week).week_per_session.unwrap();
        // The plain average would be 15.
        assert!((11.0..13.0).contains(&share), "{share}");
    }
}
