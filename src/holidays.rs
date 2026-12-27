//! Polish holidays, calculated without the internet. They are a calendar like any other: connected and removed by the user.
use crate::events::Event;
use crate::widgets::days;

/// Easter Sunday as a day number since 1970 (the Meeus/Jones/Butcher algorithm)
fn easter(y: i64) -> i64 {
    let (a, b, c) = (y % 19, y / 100, y % 100);
    let (d, e) = (b / 4, b % 4);
    let g = (b - (b + 8) / 25 + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let l = (32 + 2 * e + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    days(y, n / 31, n % 31 + 1)
}

const FREE: [(i64, i64, &str); 9] = [
    (1, 1, "Nowy Rok"), (1, 6, "Trzech Króli"), (5, 1, "Święto Pracy"), (5, 3, "Święto Konstytucji 3 Maja"), (8, 15, "Wniebowzięcie NMP"),
    (11, 1, "Wszystkich Świętych"), (11, 11, "Narodowe Święto Niepodległości"), (12, 25, "Boże Narodzenie"), (12, 26, "Drugi dzień Bożego Narodzenia"),
];
/// days counted from Easter Sunday
const FREE_MOVING: [(i64, &str); 4] = [(0, "Wielkanoc"), (1, "Poniedziałek Wielkanocny"), (49, "Zielone Świątki"), (60, "Boże Ciało")];
const OTHER: [(i64, i64, &str); 13] = [
    (1, 21, "Dzień Babci"), (1, 22, "Dzień Dziadka"), (2, 14, "Walentynki"), (3, 8, "Dzień Kobiet"), (4, 1, "Prima aprilis"), (5, 2, "Dzień Flagi"), (5, 26, "Dzień Matki"),
    (6, 1, "Dzień Dziecka"), (6, 23, "Dzień Ojca"), (11, 2, "Zaduszki"), (11, 29, "Andrzejki"), (12, 6, "Mikołajki"), (12, 31, "Sylwester"),
];
const OTHER_MOVING: [(i64, &str); 6] = [(-52, "Tłusty czwartek"), (-46, "Środa Popielcowa"), (-7, "Niedziela Palmowa"), (-3, "Wielki Czwartek"), (-2, "Wielki Piątek"), (-1, "Wielka Sobota")];

/// (day number since 1970, name); `all` adds the days that are not free from work
fn year(y: i64, all: bool) -> Vec<(i64, &'static str)> {
    let e = easter(y);
    let mut v: Vec<_> = FREE.iter().map(|h| (days(y, h.0, h.1), h.2)).chain(FREE_MOVING.iter().map(|h| (e + h.0, h.1))).collect();
    // a day off since 2025
    if y >= 2025 || all {
        v.push((days(y, 12, 24), "Wigilia"));
    }
    if all {
        v.extend(OTHER.iter().map(|h| (days(y, h.0, h.1), h.2)).chain(OTHER_MOVING.iter().map(|h| (e + h.0, h.1))));
    }
    v
}

/// Holidays between two days, inclusive; `years` covers them
pub fn events(id: &str, all: bool, years: (i64, i64), from: i64, to: i64) -> Vec<Event> {
    let list = (years.0..=years.1).flat_map(|y| year(y, all)).filter(|h| (from..=to).contains(&h.0));
    list.map(|(day, name)| Event { account: id.into(), day, from_min: -1, last: day, to_min: 1440, title: name.into(), ..Default::default() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_holidays() {
        for (y, m, d) in [(2024, 3, 31), (2025, 4, 20), (2026, 4, 5), (2027, 3, 28), (2038, 4, 25)] {
            assert_eq!(easter(y), days(y, m, d));
        }
        let has = |y, all, name: &str| year(y, all).iter().any(|h| h.1 == name);
        assert!(!has(2024, false, "Wigilia") && has(2025, false, "Wigilia") && has(2024, true, "Wigilia"));
        assert_eq!((year(2027, false).len(), year(2027, true).len()), (14, 33));
        let v = events("x", true, (2026, 2027), days(2026, 12, 24), days(2027, 1, 6));
        assert_eq!(v.iter().map(|e| e.title.as_str()).collect::<std::collections::BTreeSet<_>>().len(), 6);
        assert!(v.iter().all(|e| e.from_min == -1 && e.last == e.day && e.account == "x"));
        // Corpus Christi is a Thursday
        assert_eq!((days(2027, 5, 27), true), (easter(2027) + 60, has(2027, false, "Boże Ciało")));
        for h in year(2027, true) {
            assert!(crate::lang::translated(h.1), "{}", h.1);
        }
    }
}
