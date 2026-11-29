//! A repository's README card: its best rank on any board and the board day it first reached it, as an SVG in the
//! site's faces and light palette (rising-repos-site#333).
//!
//! GitHub shows a README's images through its own cache, and a browser shows an SVG used as an image without
//! fetching anything outside it, so the card carries its three faces inside it, as data. The places are those the
//! browser gave the approved mockup (the site's docs/superpowers/specs/2026-11-29-readme-badge-card.png). An SVG
//! cannot measure its own text, but in Rising Sans 500 every figure is 600/1000 of an em wide and `#` is 678/1000,
//! so where the words after the rank start is worked out from how many figures the rank has.

use std::sync::OnceLock;

/// The card's media type.
pub const SVG: &str = "image/svg+xml; charset=utf-8";

const SANS_400: &[u8] = include_bytes!("../fonts/rising-sans-400.woff2");
const SANS_500: &[u8] = include_bytes!("../fonts/rising-sans-500.woff2");
const MONO_500: &[u8] = include_bytes!("../fonts/rising-mono-500.woff2");

/// The site's icon, as each of its pages carries it: an evergreen arrow on a graphite square.
const ICON: &str = r##"<svg x="15" y="11" width="14" height="14" viewBox="0 0 32 32"><rect width="32" height="32" rx="6" fill="#1b1a16"/><g fill="none" stroke="#5cc896" stroke-width="4" stroke-linecap="square" stroke-linejoin="miter"><path d="M4 24h8l14-14" stroke-linecap="butt"/><path d="M16 10h10v10"/></g></svg>"##;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The card for a best rank of `rank`, first reached on `day`, written `2026-11-28`; nothing when `day` is not a
/// date written so.
pub fn card(rank: u32, day: &str) -> Option<String> {
    let date = short_date(day)?;
    let said = format!("Rising Repos: best rank #{rank}, {date}");
    let column = format!("{:.1}", column_x(rank));
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="250" height="82" viewBox="0 0 250 82" role="img" aria-label="{said}"><title>{said}</title><style>{style}</style><rect x="0.5" y="0.5" width="249" height="81" rx="7.5" fill="#f7f6f2" stroke="rgba(27,26,22,0.22)"/>{ICON}<text x="35" y="22" class="m" letter-spacing="0.63" fill="#6b675d">RISING REPOS</text><text x="15" y="52" class="s5" font-size="19.8" fill="#12704b">#</text><text x="29.4" y="63" class="s5" font-size="36" fill="#12704b">{rank}</text><text x="{column}" y="45" class="s5" font-size="13.5" fill="#1b1a16">Best rank</text><text x="{column}" y="65" class="s4" font-size="12.5" fill="#55524a">{date}</text></svg>"##,
        style = style(),
    ))
}

/// The card's faces, as data, and the classes that name them: written once for each isolate, since the faces' text
/// is the most of a card.
fn style() -> &'static str {
    static STYLE: OnceLock<String> = OnceLock::new();
    STYLE.get_or_init(|| {
        let face = |family: &str, weight: u16, bytes: &[u8]| {
            format!(
                r#"@font-face{{font-family:"{family}";font-weight:{weight};src:url(data:font/woff2;base64,{}) format("woff2")}}"#,
                base64(bytes)
            )
        };
        [
            face("Rising Sans", 400, SANS_400),
            face("Rising Sans", 500, SANS_500),
            face("Rising Mono", 500, MONO_500),
            r#".m{font-family:"Rising Mono",monospace;font-weight:500;font-size:10.5px}"#.to_string(),
            r#".s5{font-family:"Rising Sans",Arial,sans-serif;font-weight:500}"#.to_string(),
            r#".s4{font-family:"Rising Sans",Arial,sans-serif;font-weight:400}"#.to_string(),
        ]
        .concat()
    })
}

/// `2026-11-03` as `3 Nov 2026`, as the site writes a date short; nothing when it is not a date written so.
fn short_date(day: &str) -> Option<String> {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| {
        let text = &day[range];
        text.bytes().all(|byte| byte.is_ascii_digit()).then(|| text.parse::<u32>().ok()).flatten()
    };
    let (year, month, date) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let name = MONTHS.get(usize::try_from(month).ok()?.checked_sub(1)?)?;
    (1..=31).contains(&date).then(|| format!("{date} {name} {year}"))
}

/// Where "Best rank" and the date start: after the `#`, which is 678/1000 of 19.8, a gap of 1, the rank's figures at
/// 600/1000 of 36 each, and the column's gap of 12, from the card's edge of 15.
fn column_x(rank: u32) -> f32 {
    let figures = rank.to_string().len() as f32;
    41.4 + 21.6 * figures
}

/// `bytes` in base64, in the standard alphabet with padding (RFC 4648, section 4).
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let joined = chunk.iter().fold(0u32, |all, &byte| (all << 8) | u32::from(byte)) << (8 * (3 - chunk.len()));
        for place in 0..4 {
            if place <= chunk.len() {
                out.push(char::from(ALPHABET[(joined >> (18 - 6 * place)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_writes_the_rfc_4648_test_vectors() {
        for (given, written) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(given.as_bytes()), written, "{given}");
        }
    }

    #[test]
    fn a_date_is_written_as_the_site_writes_it_short() {
        assert_eq!(short_date("2026-11-28").as_deref(), Some("28 Nov 2026"));
        assert_eq!(short_date("2026-11-03").as_deref(), Some("3 Nov 2026"));
        assert_eq!(short_date("2026-01-15").as_deref(), Some("15 Jan 2026"));
        for bad in ["2026-13-01", "2026-00-10", "2026-11-00", "28 Nov 2026", ""] {
            assert_eq!(short_date(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_right_column_starts_after_the_rank() {
        assert_eq!(format!("{:.1}", column_x(1)), "63.0");
        assert_eq!(format!("{:.1}", column_x(42)), "84.6");
        assert_eq!(format!("{:.1}", column_x(142)), "106.2");
    }

    #[test]
    fn the_card_says_the_best_rank_the_day_and_the_sites_words_and_nothing_else() {
        let svg = card(3, "2026-11-28").unwrap();
        for part in [
            r#"width="250" height="82""#,
            ">RISING REPOS</text>",
            ">#</text>",
            ">3</text>",
            ">Best rank</text>",
            ">28 Nov 2026</text>",
            r#"aria-label="Rising Repos: best rank #3, 28 Nov 2026""#,
        ] {
            assert!(svg.contains(part), "{part}");
        }
        assert!(svg.contains(r#"x="63.0" y="45""#), "the right column follows a one-figure rank");
    }

    #[test]
    fn the_card_carries_its_three_faces_and_asks_for_nothing() {
        let svg = card(1, "2026-08-03").unwrap();
        assert_eq!(svg.matches("src:url(data:font/woff2;base64,").count(), 3);
        assert_eq!(svg.matches("url(").count(), 3, "every url() is a face's data");
        // The faces' base64 could hold any four letters, so the rest is read without the style.
        let (before, rest) = svg.split_once("<style>").unwrap();
        let (_, after) = rest.split_once("</style>").unwrap();
        let outside = format!("{before}{after}");
        assert_eq!(
            outside.matches("http").count(),
            outside.matches("http://www.w3.org/2000/svg").count(),
            "only the namespace names an address"
        );
        assert!(!outside.contains("<script") && !outside.contains("href"), "no script and no link");
    }

    #[test]
    fn a_day_not_written_as_a_date_gives_no_card() {
        assert_eq!(card(1, "yesterday"), None);
    }
}
