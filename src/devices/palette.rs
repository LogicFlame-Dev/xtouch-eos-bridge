//! Named colours for Launchpad-style pads (velocity palette indices).
//! Values match the palette in the Node version's `functions/colours.js`.

pub const NAMED: &[(&str, u8)] = &[
    ("off", 0),
    ("grey", 2),
    ("white", 3),
    ("red", 5),
    ("dim_red", 7),
    ("orange", 9),
    ("yellow", 13),
    ("lime", 16),
    ("green", 17),
    ("dark_green", 19),
    ("light_blue", 36),
    ("blue", 45),
    ("purple", 48),
    ("pink", 52),
    ("magenta", 53),
    ("deep_orange", 60),
    ("cyan", 90),
    ("amber", 96),
    ("cool_white", 119),
];

pub const RED: u8 = 5;
pub const BLUE: u8 = 45;

pub fn lookup(name: &str) -> Option<u8> {
    let n = name.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    NAMED.iter().find(|(k, _)| *k == n).map(|(_, v)| *v)
}
