//! A repository's README card (#4, rising-repos-site#333). Each mountain is a drawing of its own. Only the
//! lettering and the ribbon depend on the board day and the rank.

use std::fmt::Write;
use std::sync::OnceLock;

/// The card's media type.
pub const SVG: &str = "image/svg+xml; charset=utf-8";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Summit,
    Switchback,
    Plain,
}

/// The theme of the page the card sits on. A README names the dark card in a `<picture>`, beside the light one that
/// every other reader sees, so a card with no theme named stays as it was (rising-repos-site#502).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Theme {
    Light,
    Dark,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The card marks the day the repository first reached its best rank. When the owner hides the rank,
/// the renderer never receives the number, so even the card's accessible name leaves it out.
pub fn card(style: Style, theme: Theme, rank: Option<u32>, day: &str) -> Option<String> {
    let date = short_date(day)?;
    let mut title = match rank {
        Some(rank) => format!("Best rank #{rank} on Rising Repos"),
        None => "Ranked on Rising Repos".to_string(),
    };
    // The two themes differ in the ground and the inks alone: the ribbon, the icon and every place are the same.
    let (background, ink, secondary) = match (style, theme) {
        (Style::Plain, Theme::Light) => (
            r##"<rect x=".5" y=".5" width="189" height="63" rx="7" stroke="#bccbc4" fill="#fff"/>"##,
            if rank.is_some() { "#103b37" } else { "#132e25" },
            "#39544b",
        ),
        (Style::Plain, Theme::Dark) => (
            r##"<rect x=".5" y=".5" width="189" height="63" rx="7" stroke="#4a6a5e" fill="#14201c"/>"##,
            "#eaf6f1",
            "#b9d3ca",
        ),
        (Style::Summit, Theme::Light) => (include_str!("summit.svg"), "#103b37", "#36594e"),
        (Style::Summit, Theme::Dark) => (include_str!("summit-dark.svg"), "#eaf6f1", "#b9d3ca"),
        (Style::Switchback, Theme::Light) => (include_str!("switchback.svg"), "#123d33", "#35584c"),
        (Style::Switchback, Theme::Dark) => (include_str!("switchback-dark.svg"), "#eaf6f1", "#b9d3ca"),
    };
    let (width, height, words) = match style {
        Style::Plain => (190, 64, plain(rank, ink, secondary)),
        Style::Summit | Style::Switchback => (272, 96, mountain(rank, &date, ink, secondary)),
    };
    let mut faces = medium();
    if style != Style::Plain {
        write!(title, ", {date}").unwrap();
        faces = both_faces();
    }
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img" aria-label="{title}">
<title>{title}</title><style>{faces}</style>
{background}
<g font-family="Rising Sans,Segoe UI,Arial,sans-serif" font-weight="500">{words}</g></svg>"#
    ))
}

fn icon(x: usize, y: usize, size: usize) -> String {
    format!(
        r##"<svg x="{x}" y="{y}" width="{size}" height="{size}" viewBox="0 0 32 32">
<rect width="32" height="32" rx="6" fill="#165941"/>
<path d="M4 24h8l14-14M16 10h10v10" stroke="#ffffff" fill="none" stroke-width="4"/></svg>"##
    )
}

/// Summit and Switchback have the same lettering, with ink chosen for each sky.
fn mountain(rank: Option<u32>, date: &str, ink: &str, secondary: &str) -> String {
    match rank {
        Some(rank) => format!(
            r##"<path d="M8 0H78V83L43 72 8 83Z" fill="#0b6548"/>
<path d="M12 0V77L43 67.5 74 77V0" fill="none" stroke="#80c797"/>
{number}{arrow}
<text x="105" y="25" font-size="13" fill="{ink}">Rising Repos</text>
<text x="85" y="47" font-size="14" fill="{ink}">Best rank</text>
<text x="85" y="63" font-size="11.5" fill="{secondary}" font-weight="400">{date}</text>"##,
            number = number(rank, 43.0, 35.0, [46.0, 34.0, 25.0]),
            arrow = icon(85, 13, 15),
        ),
        None => format!(
            r#"<text x="15" y="25" font-size="14" fill="{secondary}">Ranked on</text>
{arrow}<text x="40" y="53" font-size="20" fill="{ink}" letter-spacing="-.55">Rising Repos</text>
<text x="15" y="78" font-size="13" fill="{secondary}" font-weight="400">{date}</text>"#,
            arrow = icon(15, 36, 19),
        ),
    }
}

fn plain(rank: Option<u32>, ink: &str, secondary: &str) -> String {
    let Some(rank) = rank else {
        return format!(
            r#"{arrow}<text x="59" y="26" font-size="13.5" fill="{secondary}">Ranked on</text>
<text x="58" y="48" font-size="19" fill="{ink}" letter-spacing="-.45">Rising Repos</text>"#,
            arrow = icon(13, 15, 34),
        );
    };
    let width = match rank {
        0..=9 => 60,
        10..=99 => 72,
        _ => 80,
    };
    format!(
        r##"<path d="M5 0H{right}V59L{point} 51 5 59Z" fill="#0b6548"/>
{number}{arrow}
<text x="{name}" y="26" font-size="12.6" fill="{ink}" letter-spacing="-.3">Rising Repos</text>
<text x="{label}" y="48" font-size="14" fill="{secondary}">Best rank</text>"##,
        right = width + 2,
        point = width / 2 + 3,
        number = number(rank, (width / 2 + 4) as f64, 26.0, [43.0, 35.0, 30.0]),
        arrow = icon(width + 11, 14, 15),
        name = width + 31,
        label = width + 11,
    )
}

/// Centre the number on the ribbon. In Rising Sans 500 a figure is .6 em wide and the smaller # is .678 em
/// wide. Each figure starts .55 em after the last. Beyond three figures keep the same width by reducing the type.
fn number(rank: u32, cx: f64, cy: f64, sizes: [f64; 3]) -> String {
    let figures = rank.to_string();
    let count = figures.len();
    let width = |n: usize| 0.6 + (n - 1) as f64 * 0.55 + 0.54 * 0.678;
    let size = if count <= 3 { sizes[count - 1] } else { sizes[2] * width(3) / width(count) };
    let first = cx - (size * width(count) + 1.6) / 2.0;
    let hash_size = size * 0.54;
    let mut out = format!(
        r##"<text x="{first:.4}" y="{y:.4}" font-size="{hash_size:.4}" fill="#fff" stroke="#fff" stroke-width="{stroke:.4}">#</text>"##,
        y = cy - size * 0.35 + hash_size * 0.71,
        stroke = size * 0.014,
    );
    for (index, digit) in figures.chars().enumerate() {
        write!(
            out,
            r##"<text x="{x:.4}" y="{y:.4}" font-size="{size}" fill="#fff" stroke="#fff" stroke-width="{stroke:.4}" stroke-linejoin="round">{digit}</text>"##,
            x = first + hash_size * 0.678 + 1.6 + index as f64 * size * 0.55,
            y = cy + size * 0.35,
            stroke = size * 0.032,
        )
        .unwrap();
    }
    out
}

/// GitHub shows an SVG as an image, so the faces must travel with it. Encode each once per isolate.
/// Only the dates use the regular weight.
fn face(weight: u16, bytes: &[u8]) -> String {
    format!(
        r#"@font-face{{font-family:"Rising Sans";font-weight:{weight};src:url(data:font/woff2;base64,{}) format("woff2")}}"#,
        base64(bytes)
    )
}

fn medium() -> &'static str {
    static MEDIUM: OnceLock<String> = OnceLock::new();
    MEDIUM.get_or_init(|| face(500, include_bytes!("../fonts/rising-sans-500.woff2")))
}

fn both_faces() -> &'static str {
    static BOTH: OnceLock<String> = OnceLock::new();
    BOTH.get_or_init(|| face(400, include_bytes!("../fonts/rising-sans-400.woff2")) + medium())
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

    const STYLES: [Style; 3] = [Style::Summit, Style::Switchback, Style::Plain];

    fn every_look() -> impl Iterator<Item = (Style, Theme)> {
        STYLES.into_iter().flat_map(|style| [(style, Theme::Light), (style, Theme::Dark)])
    }

    /// The FNV-1a hash of `text`, which tells one card's bytes from another's.
    fn fingerprint(text: &str) -> u64 {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
    }

    /// The contrast of two `#rrggbb` or `#rgb` colours, as WCAG 2.2 counts it.
    fn contrast(one: &str, other: &str) -> f64 {
        let luminance = |colour: &str| {
            let hex = colour.strip_prefix('#').unwrap();
            let step = hex.len() / 3;
            let part = |at: usize| {
                let digits = hex[at * step..(at + 1) * step].repeat(3 - step);
                let value = f64::from(u8::from_str_radix(&digits, 16).unwrap()) / 255.0;
                if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(0) + 0.7152 * part(1) + 0.0722 * part(2)
        };
        let (a, b) = (luminance(one), luminance(other));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Each lettering's `fill` in `svg`, with the words it colours.
    fn inks(svg: &str) -> Vec<(&str, &str)> {
        svg.split("<text ")
            .skip(1)
            .map(|rest| {
                let (tag, after) = rest.split_once('>').unwrap();
                let fill = tag.split_once("fill=\"").unwrap().1.split_once('"').unwrap().0;
                (fill, after.split_once('<').unwrap().0)
            })
            .collect()
    }

    #[test]
    fn a_card_with_no_theme_named_is_byte_for_byte_the_card_before_there_were_themes() {
        // Taken from the six cards the live service drew on 26 December 2026, before it knew of a theme
        // (rising-repos-site#502). A README that names no theme keeps its card. Only a change meant for every card
        // already in a README, such as a new cut of the faces, takes these figures again.
        for (style, rank, length, hash) in [
            (Style::Summit, Some(1), 26029, 0xbdc2_da54_0764_089b),
            (Style::Summit, None, 25688, 0x8f85_24cf_7a08_700f),
            (Style::Switchback, Some(1), 26281, 0x5f5b_bf82_a39e_9324),
            (Style::Switchback, None, 25940, 0xed90_807d_0000_ddb2),
            (Style::Plain, Some(1), 11983, 0x463c_cb98_b11a_0f07),
            (Style::Plain, None, 11690, 0x6e19_2ea8_9260_a176),
        ] {
            let svg = card(style, Theme::Light, rank, "2026-12-15").unwrap();
            assert_eq!((svg.len(), fingerprint(&svg)), (length, hash), "{style:?} {rank:?}");
        }
    }

    #[test]
    fn a_dark_card_says_the_same_words_in_the_same_places_as_the_light_one() {
        // Everything after the ground, with each colour left out: the ribbon, the figures, the icon and the words.
        let placed = |svg: &str| {
            let (_, lettering) = svg.split_once("<g font-family").unwrap();
            let pieces = lettering.split("fill=\"").enumerate();
            pieces.map(|(at, piece)| if at == 0 { piece } else { piece.split_once('"').unwrap().1 }).collect::<String>()
        };
        for style in STYLES {
            for rank in [Some(7), Some(142), None] {
                let light = card(style, Theme::Light, rank, "2026-09-05").unwrap();
                let dark = card(style, Theme::Dark, rank, "2026-09-05").unwrap();
                assert_ne!(light, dark, "{style:?} {rank:?}");
                assert_eq!(placed(&light), placed(&dark), "{style:?} {rank:?}");
                let head = |svg: &str| svg.split_once("<style>").unwrap().0.to_string();
                assert_eq!(head(&light), head(&dark), "{style:?} {rank:?}: its size, title and accessible name");
            }
        }
    }

    #[test]
    fn every_word_on_a_dark_card_meets_4_5_to_1_on_all_that_is_drawn_behind_it() {
        // Behind the words are the sky's two ends, the cloud and the farthest range on a mountain, and the face of
        // Plain. Behind the figures is the ribbon.
        for (style, behind) in [
            (Style::Summit, &["#0d1b2a", "#1d3b47", "#2c4a58", "#2b525b"][..]),
            (Style::Switchback, &["#101a17", "#15241e", "#345546"][..]),
            (Style::Plain, &["#14201c"][..]),
        ] {
            for rank in [Some(142), None] {
                let svg = card(style, Theme::Dark, rank, "2026-12-26").unwrap();
                for colour in behind {
                    assert!(svg.contains(&format!("\"{colour}\"")), "{style:?} no longer draws {colour}");
                }
                for (ink, words) in inks(&svg) {
                    let figure = words == "#" || words.bytes().all(|b| b.is_ascii_digit());
                    for ground in if figure { &["#0b6548"][..] } else { behind } {
                        let found = contrast(ink, ground);
                        assert!(found >= 4.5, "{style:?}: {words:?} in {ink} on {ground} is {found:.2} to 1");
                    }
                }
            }
        }
    }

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
    fn summit_shows_the_best_rank_even_outside_the_top_ten() {
        let svg = card(Style::Summit, Theme::Light, Some(142), "2026-10-04").unwrap();
        for part in [
            r#"width="272" height="96""#,
            r##"fill="#f6c471""##,
            ">Rising Repos</text>",
            ">#</text>",
            ">1</text>",
            ">4</text>",
            ">2</text>",
            ">Best rank</text>",
            ">4 Oct 2026</text>",
            r#"aria-label="Best rank #142 on Rising Repos, 4 Oct 2026""#,
        ] {
            assert!(svg.contains(part), "{part}");
        }
    }

    #[test]
    fn hiding_the_rank_leaves_only_the_name_and_the_mountain_cards_date() {
        for style in [Style::Summit, Style::Switchback, Style::Plain] {
            let svg = card(style, Theme::Light, None, "2026-09-05").unwrap();
            let title = if style == Style::Plain { "Ranked on Rising Repos" } else { "Ranked on Rising Repos, 5 Sep 2026" };
            assert!(svg.contains(&format!(r#"aria-label="{title}""#)));
            assert!(svg.contains(&format!("<title>{title}</title>")));
            assert!(svg.contains(">Ranked on</text>"));
            assert!(svg.contains(">Rising Repos</text>"));
            assert_eq!(svg.matches("<text ").count(), if style == Style::Plain { 2 } else { 3 });
            assert_eq!(svg.contains(">5 Sep 2026</text>"), style != Style::Plain);
        }
    }

    #[test]
    fn plain_has_only_a_rank_and_switchback_has_a_trail_and_a_day_too() {
        let plain = card(Style::Plain, Theme::Light, Some(7), "2026-09-05").unwrap();
        assert!(plain.contains(r#"width="190" height="64""#));
        assert!(plain.contains(">7</text>"));
        assert!(plain.contains(">Best rank</text>"));
        assert!(!plain.contains("5 Sep 2026"));
        let switchback = card(Style::Switchback, Theme::Light, Some(7), "2026-09-05").unwrap();
        assert!(switchback.contains(r#"stroke-dasharray="3 4""#));
        assert!(switchback.contains(">7</text>"));
        assert!(switchback.contains(">5 Sep 2026</text>"));
    }

    #[test]
    fn the_cards_carry_their_own_faces_and_ask_for_nothing() {
        for (style, theme) in every_look() {
            for rank in [None, Some(1)] {
                let svg = card(style, theme, rank, "2026-08-03").unwrap();
                assert!(svg.contains(r##"fill="#165941""##) && svg.contains(r##"stroke="#ffffff""##));
                assert_eq!(svg.matches("src:url(data:font/woff2;base64,").count(), if style == Style::Plain { 1 } else { 2 });
                assert_eq!(svg.matches("url(").count(), svg.matches("url(#").count() + svg.matches("url(data:").count());
                let (before, rest) = svg.split_once("<style>").unwrap();
                let (_, after) = rest.split_once("</style>").unwrap();
                let outside = format!("{before}{after}");
                assert_eq!(outside.matches("http").count(), outside.matches("http://www.w3.org/2000/svg").count());
                assert!(!outside.contains("<script") && !outside.contains("href"), "no script and no link");
            }
        }
    }

    #[test]
    fn a_day_not_written_as_a_date_gives_no_card() {
        assert_eq!(card(Style::Summit, Theme::Light, Some(1), "yesterday"), None);
    }
}
