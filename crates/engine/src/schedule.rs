//! When a server is on by itself. Times are local, in minutes, so a change to summer
//! time keeps 08:00 at 08:00.
use crate::{Error, Result, pending::Slot};

const DAY: i64 = 24 * 60;
const WEEK: i64 = 7 * DAY;

pub fn check(slots: &[Slot]) -> Result<()> {
    let valid = slots.len() <= 50
        && slots.iter().all(|slot| {
            slot.day < 7
                && i64::from(slot.start) < DAY
                && i64::from(slot.stop) < DAY
                && slot.start != slot.stop
        });
    if valid {
        return Ok(());
    }
    Err(Error::new(
        "schedule",
        "Choose a day, and a start and a stop time that differ.",
        "",
    ))
}

/// The number of a local minute, counted from Monday, 5 January 1970.
pub fn minutes(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
    // Days since 1970-01-01, with years that start in March.
    let years = if month > 2 { year } else { year - 1 };
    let months = (month + 9) % 12;
    let days = years * 365 + years.div_euclid(4) - years.div_euclid(100)
        + years.div_euclid(400)
        + (months * 153 + 2) / 5
        + day
        - 1
        - 719_468;
    (days - 4) * DAY + hour * 60 + minute
}

/// What to do now if a start or stop time came after `seen`: `Some(true)` for on. It
/// follows the present, so a time that was slept through does not start a server late.
pub fn due(slots: &[Slot], seen: i64, now: i64) -> Option<bool> {
    let (mut passed, mut inside) = (false, false);
    for slot in slots {
        let start = i64::from(slot.day) * DAY + i64::from(slot.start);
        let length = (i64::from(slot.stop) - i64::from(slot.start)).rem_euclid(DAY);
        // The latest start at or before now, and the stop that belongs to it.
        let latest = now - (now - start).rem_euclid(WEEK);
        let stop = latest + length;
        inside |= now < stop;
        passed |=
            latest > seen || (stop > seen && stop <= now) || (now - seen >= WEEK && now > seen);
    }
    passed.then_some(inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVENING: Slot = Slot {
        day: 2,
        start: 20 * 60,
        stop: 60,
    };

    #[test]
    fn dates_become_weekdays() {
        assert_eq!(minutes(1970, 1, 5, 0, 0), 0);
        // 23 December 2026 is a Wednesday, and 29 February 2028 a Tuesday.
        let wednesday = minutes(2026, 12, 23, 1, 2);
        assert_eq!(wednesday.rem_euclid(WEEK), 2 * DAY + 62);
        assert_eq!(minutes(2028, 2, 29, 0, 0).rem_euclid(WEEK), DAY);
        assert_eq!(minutes(2028, 3, 1, 0, 0) - minutes(2028, 2, 29, 0, 0), DAY);
    }

    #[test]
    fn a_time_counts_once_and_a_missed_one_follows_the_present() {
        let at = |day, hour, minute| minutes(2026, 12, day, hour, minute);
        let due = |seen, now| due(&[EVENING], seen, now);
        assert_eq!(due(at(23, 19, 58), at(23, 19, 59)), None);
        assert_eq!(due(at(23, 19, 59), at(23, 20, 0)), Some(true));
        // A person may stop it by hand afterwards.
        assert_eq!(due(at(23, 20, 0), at(23, 20, 1)), None);
        assert_eq!(due(at(24, 0, 59), at(24, 1, 0)), Some(false));
        // Slept through the start, and then through all of it.
        assert_eq!(due(at(23, 18, 0), at(23, 22, 0)), Some(true));
        assert_eq!(due(at(23, 18, 0), at(24, 9, 0)), Some(false));
        assert_eq!(due(at(23, 20, 0), at(30, 12, 0)), Some(false));
        assert_eq!(due(at(1, 0, 0), at(29, 12, 0)), Some(false));
        // The clock went back an hour.
        assert_eq!(due(at(23, 20, 0), at(23, 19, 30)), None);
    }

    #[test]
    fn slots_that_touch_do_not_stop_the_server_between_them() {
        let next = Slot {
            day: 3,
            start: 60,
            stop: 120,
        };
        let now = minutes(2026, 12, 24, 1, 0);
        assert_eq!(due(&[EVENING, next], now - 1, now), Some(true));
        assert!(check(&[EVENING, next]).is_ok());
        assert!(check(&[Slot { day: 7, ..next }]).is_err());
        assert!(check(&[Slot { stop: 60, ..next }]).is_err());
    }
}
