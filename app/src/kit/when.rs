//! Когда что-то случилось, словами. Часы передаются снаружи.

const MONTHS: [&str; 12] =
    ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

/// Момент по местному времени.
#[derive(Clone, Copy, Debug)]
struct Local {
    year: i64,
    /// 1–12.
    month: i64,
    day: i64,
    hour: u32,
    minute: u32,
}

impl Local {
    /// Часовой пояс и переход на летнее время знает только браузер.
    fn of(ts: i64) -> Local {
        let date = js_sys::Date::new(&(ts as f64).into());
        Local {
            year: i64::from(date.get_full_year()),
            month: i64::from(date.get_month()) + 1,
            day: i64::from(date.get_date()),
            hour: date.get_hours(),
            minute: date.get_minutes(),
        }
    }

    /// Номер дня по счёту: соседние даты отличаются на единицу и через границы месяцев и лет.
    fn day_number(self) -> i64 {
        // год начинается с марта: тогда високосный день стоит в конце
        let year = if self.month <= 2 { self.year - 1 } else { self.year };
        let month = (self.month + 9) % 12;
        let days = (153 * month + 2) / 5 + self.day - 1;
        365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + days
    }
}

fn words(at: Local, now: Local) -> String {
    let time = format!("{:02}:{:02}", at.hour, at.minute);
    match now.day_number() - at.day_number() {
        ..=0 => format!("сегодня в {time}"),
        1 => format!("вчера в {time}"),
        _ => format!("{} {} в {time}", at.day, MONTHS[(at.month - 1) as usize % 12]),
    }
}

/// «19 декабря 2026»: для давних записей, где без года непонятно.
pub fn fmt_date(ts: i64) -> String {
    let at = Local::of(ts);
    format!("{} {} {}", at.day, MONTHS[(at.month - 1) as usize % 12], at.year)
}

/// «сегодня в 00:05», «вчера в 23:59», «12 декабря в 18:00».
pub fn fmt_when(ts: i64, now: i64) -> String {
    words(Local::of(ts), Local::of(now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i64, month: i64, day: i64, hour: u32, minute: u32) -> Local {
        Local { year, month, day, hour, minute }
    }

    #[test]
    fn the_time_of_a_check_is_today_yesterday_or_a_date() {
        let now = at(2026, 12, 23, 15, 0);
        assert_eq!(words(at(2026, 12, 23, 0, 5), now), "сегодня в 00:05");
        assert_eq!(words(at(2026, 12, 22, 23, 59), now), "вчера в 23:59");
        assert_eq!(words(at(2026, 12, 12, 18, 0), now), "12 декабря в 18:00");
    }

    #[test]
    fn yesterday_is_found_across_months_and_years() {
        assert_eq!(words(at(2026, 12, 31, 9, 0), at(2027, 1, 1, 9, 0)), "вчера в 09:00");
        assert_eq!(words(at(2028, 2, 29, 9, 0), at(2028, 3, 1, 9, 0)), "вчера в 09:00");
        assert_eq!(words(at(2027, 2, 28, 9, 0), at(2027, 3, 1, 9, 0)), "вчера в 09:00");
        assert_eq!(words(at(2028, 2, 28, 9, 0), at(2028, 3, 1, 9, 0)), "28 февраля в 09:00");
    }
}
