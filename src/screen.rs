//! A 128 x 64 one-bit status screen (the Akai Fire's OLED).
//!
//! `render` draws what the bridge is doing into a plain pixel buffer
//! (one byte per pixel, 0 or 1, rows top to bottom). Drivers turn that into
//! whatever their display wants; the app shows the same buffer as a preview.

use crate::eos::CueInfo;

pub const W: usize = 128;
pub const H: usize = 64;

/// Everything the screen shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub page: i32,
    pub selected: u32,
    pub eos_online: bool,
    pub locked: bool,
    /// The show open on Eos ("" = unknown).
    pub show: String,
    /// How far a show name too long for the screen has scrolled, in pixels.
    pub scroll: u32,
    pub cue: Option<CueInfo>,
    pub next: Option<CueInfo>,
    pub progress: Option<f32>,
    /// Pad mode name, e.g. "colour palettes" ("" = faders).
    pub mode: String,
    /// The command line, while the programming keypad shows.
    pub cmd: Option<String>,
    /// A knob being touched: (name, value as Eos shows it).
    pub knob: Option<(String, String)>,
}

struct Canvas {
    px: Vec<u8>,
    /// Pixels left of this column are left alone (for scrolling text).
    clip_x: i32,
}

impl Canvas {
    fn new() -> Self {
        Self {
            px: vec![0; W * H],
            clip_x: 0,
        }
    }

    fn set(&mut self, x: i32, y: i32, on: bool) {
        if (self.clip_x..W as i32).contains(&x) && (0..H as i32).contains(&y) {
            self.px[y as usize * W + x as usize] = on as u8;
        }
    }

    fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, on: bool) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, on);
            }
        }
    }

    fn frame(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.fill(x, y, w, 1, true);
        self.fill(x, y + h - 1, w, 1, true);
        self.fill(x, y, 1, h, true);
        self.fill(x + w - 1, y, 1, h, true);
    }

    /// 8x8 text at `scale`, drawn `on` (or inverted with `on = false`).
    fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, on: bool) {
        for (i, ch) in s.chars().enumerate() {
            let code = if ch.is_ascii() {
                ch as usize
            } else {
                b'?' as usize
            };
            let glyph = font8x8::legacy::BASIC_LEGACY[code];
            let gx = x + i as i32 * 8 * scale;
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8 {
                    if bits >> col & 1 == 1 {
                        self.fill(gx + col * scale, y + row as i32 * scale, scale, scale, on);
                    }
                }
            }
        }
    }

    fn text_width(s: &str, scale: i32) -> i32 {
        s.chars().count() as i32 * 8 * scale
    }

    fn centred(&mut self, y: i32, s: &str, scale: i32) {
        let x = (W as i32 - Self::text_width(s, scale)) / 2;
        self.text(x, y, s, scale, true);
    }
}

/// Cut to `n` characters.
fn fit(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Wrap `s` into lines of `width` characters (at spaces where possible) and
/// keep the last `n`, so the end of a long command line is what shows.
fn tail_lines(s: &str, width: usize, n: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let mut word: String = word.to_string();
        while word.chars().count() > width {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            lines.push(word.chars().take(width).collect());
            word = word.chars().skip(width).collect();
        }
        if word.is_empty() {
            continue;
        }
        let len = cur.chars().count();
        if len > 0 && len + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    let skip = lines.len().saturating_sub(n);
    lines.split_off(skip)
}

/// Where the show name starts on the locked screen, and the gap between
/// repeats when it scrolls.
const SHOW_X: i32 = 36;
const SCROLL_GAP: i32 = 32;

/// The show name needs to scroll on the locked screen.
pub fn show_scrolls(show: &str) -> bool {
    Canvas::text_width(show.trim(), 2) > W as i32 - SHOW_X
}

pub fn render(v: &View) -> Vec<u8> {
    let mut c = Canvas::new();
    // Header bar, inverted: page on the left, selection or status on the right.
    c.fill(0, 0, W as i32, 10, true);
    let page = format!("PAGE {}", v.page.max(1));
    // Locked: "LOCKED" leads, the page moves right.
    let (left, right) = if v.locked {
        ("LOCKED".to_string(), page)
    } else if !v.eos_online {
        (page, "NO EOS".to_string())
    } else if v.selected > 0 {
        (page, format!("{} SEL", v.selected))
    } else {
        (page, String::new())
    };
    c.text(2, 1, &left, 1, false);
    let rw = Canvas::text_width(&right, 1);
    c.text(W as i32 - 2 - rw, 1, &right, 1, false);

    if v.locked {
        if v.show.trim().is_empty() {
            // A padlock and the word.
            c.frame(52, 14, 24, 12);
            c.fill(51, 24, 26, 16, true);
            c.fill(62, 29, 4, 6, false);
            c.centred(46, "LOCKED", 2);
        } else {
            // "LOCKED | Show Name": a padlock, then the show's name beside it.
            c.frame(6, 22, 18, 10);
            c.fill(4, 30, 22, 16, true);
            c.fill(13, 35, 4, 6, false);
            c.fill(32, 16, 1, 44, true);
            // The name in big letters, scrolling when it doesn't fit.
            let name = v.show.trim();
            let w = Canvas::text_width(name, 2);
            c.clip_x = SHOW_X;
            if w <= W as i32 - SHOW_X {
                c.text(SHOW_X + (W as i32 - SHOW_X - w) / 2, 30, name, 2, true);
            } else {
                let x = SHOW_X - (v.scroll as i32 % (w + SCROLL_GAP));
                c.text(x, 30, name, 2, true);
                c.text(x + w + SCROLL_GAP, 30, name, 2, true);
            }
            c.clip_x = 0;
        }
        return c.px;
    }

    if let (Some(cmd), None) = (&v.cmd, &v.knob) {
        // Programming: the command line, newest part last, over 4 lines.
        let lines = tail_lines(cmd, 16, 4);
        if lines.is_empty() {
            c.text(0, 14, "CMD:", 1, true);
        }
        for (i, l) in lines.iter().enumerate() {
            c.text(0, 14 + i as i32 * 10, l, 1, true);
        }
    } else if let Some((name, value)) = &v.knob {
        // A knob is being touched: its parameter and value, big.
        c.centred(16, &fit(&name.to_uppercase(), 16), 1);
        c.centred(30, &fit(value, 8), 2);
    } else {
        // Playback: current cue big, its label, then what's next.
        match &v.cue {
            Some(cue) => {
                c.text(0, 13, &fit(&format!("Q{}", cue.cue), 8), 2, true);
                if !cue.list.is_empty() {
                    let l = format!("L{}", cue.list);
                    c.text(W as i32 - Canvas::text_width(&l, 1), 13, &l, 1, true);
                }
                c.text(0, 31, &fit(&cue.label, 16), 1, true);
            }
            None => c.text(0, 13, "NO CUE", 2, true),
        }
        if let Some(next) = &v.next {
            let line = if next.label.is_empty() {
                format!(">{}", next.cue)
            } else {
                format!(">{} {}", next.cue, next.label)
            };
            c.text(0, 41, &fit(&line, 16), 1, true);
        }
        // Cue progress.
        if let Some(p) = v.progress {
            c.frame(0, 51, W as i32, 4);
            let w = (p.clamp(0.0, 1.0) * (W as f32 - 2.0)).round() as i32;
            c.fill(1, 52, w, 2, true);
        }
    }
    // Footer: the pad mode.
    if !v.mode.is_empty() {
        c.text(0, 56, &fit(&v.mode.to_uppercase(), 16), 1, true);
    }
    c.px
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(px: &[u8]) -> usize {
        px.iter().filter(|p| **p == 1).count()
    }

    #[test]
    fn draws_something_and_changes_with_state() {
        let mut v = View {
            page: 2,
            eos_online: true,
            ..Default::default()
        };
        let a = render(&v);
        assert_eq!(a.len(), W * H);
        assert!(lit(&a) > 100);
        v.cue = Some(CueInfo {
            list: "1".into(),
            cue: "12".into(),
            label: "Sunrise".into(),
        });
        assert_ne!(render(&v), a);
        v.locked = true;
        let l = render(&v);
        assert!(lit(&l) > 100);
        v.show = "Winter Gala".into();
        assert_ne!(render(&v), l, "show name beside the padlock");
    }

    #[test]
    fn command_line_keeps_its_end() {
        let l = tail_lines(
            "LIVE: Cue 1 : Chan 1 Thru 5 @ Full # Chan 12 Thru 20 @ 50 #",
            16,
            4,
        );
        assert_eq!(l.len(), 4);
        assert!(l.last().unwrap().ends_with("50 #"));
        assert!(l.iter().all(|x| x.chars().count() <= 16));
        assert_eq!(tail_lines("", 16, 4).len(), 0);
    }

    #[test]
    fn long_show_names_scroll() {
        assert!(!show_scrolls("Hair"));
        assert!(show_scrolls("Winter Gala"));
        let mut v = View {
            locked: true,
            show: "A Midsummer Night's Dream".into(),
            ..Default::default()
        };
        let a = render(&v);
        v.scroll = 10;
        assert_ne!(render(&v), a, "moves");
        // The padlock beside it stays put.
        let b = render(&v);
        assert_eq!(a[30 * W..30 * W + 30], b[30 * W..30 * W + 30]);
    }
}
