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

/// Roughly how each named colour looks, for surfaces and screens that take RGB.
pub fn rgb(idx: u8) -> Option<[u8; 3]> {
    let name = NAMED.iter().find(|(_, v)| *v == idx)?.0;
    Some(match name {
        "off" => [0, 0, 0],
        "grey" => [110, 110, 110],
        "white" | "cool_white" => [240, 240, 240],
        "red" => [255, 40, 40],
        "dim_red" => [140, 20, 20],
        "orange" | "deep_orange" => [255, 120, 20],
        "yellow" => [255, 230, 40],
        "lime" => [160, 255, 40],
        "green" => [40, 230, 60],
        "dark_green" => [20, 110, 30],
        "light_blue" => [110, 200, 255],
        "blue" => [40, 80, 255],
        "purple" => [140, 60, 255],
        "pink" => [255, 90, 200],
        "magenta" => [255, 40, 220],
        "cyan" => [40, 230, 255],
        "amber" => [255, 170, 30],
        _ => return None,
    })
}

pub const RED: u8 = 5;
pub const BLUE: u8 = 45;

pub fn lookup(name: &str) -> Option<u8> {
    let n = name.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    NAMED.iter().find(|(k, _)| *k == n).map(|(_, v)| *v)
}
