//! The resources' text panels (`ui.show`: the chat box, a spawn menu) drawn
//! with egui rather than as the runner's text: the same rows and columns,
//! in a clear fixed-width font on a soft dark panel, the title as a band,
//! the chosen row (a chat box's typing line) marked as a field is, and
//! text shadowed so it reads over a bright game.
//!
//! A panel with no title (chat lines fading while the box is closed) has
//! only a faint backing, as FiveM's chat has.

use larp_mod_api::{Band, Panel, Surface};
use sixm_egui::egui::{self, Color32, FontId, Pos2, Rect, Stroke, vec2};

use super::browser::{INK, LIME, LINE, MUTE, SOFT};

/// The text's size, in points.
const SIZE: f32 = 15.0;
/// Space inside the panel's edge.
const PAD: f32 = 10.0;

fn colour(tone: larp_mod_api::Tone) -> Color32 {
    let [r, g, b] = crate::menu::rgb(tone);
    Color32::from_rgb(r, g, b)
}

/// How tall a row of `band` is, a row of text being `line` high.
fn height(band: &Band, line: f32) -> f32 {
    match band {
        Band::Head => line * 2.0,
        Band::Rule => line * 0.5,
        Band::Meter { thick, .. } => f32::from(*thick).max(2.0) + 6.0,
        Band::Title => line + 6.0,
        _ => line,
    }
}

/// Where a panel of `size` goes on `screen`.
fn place(surface: Surface, screen: Rect, size: egui::Vec2) -> Rect {
    let margin = (screen.width() * 0.015).max(16.0);
    let corner = match surface {
        Surface::Menu => egui::pos2(screen.left() + margin, screen.top() + screen.height() * 0.2),
        Surface::Hud => egui::pos2(screen.right() - margin - size.x, screen.top() + margin),
    };
    Rect::from_min_size(corner, size).round()
}

/// Text with a shadow under it.
fn shadowed(painter: &egui::Painter, at: Pos2, text: &str, font: &FontId, colour: Color32) {
    painter.text(
        at + vec2(1.0, 1.0),
        egui::Align2::LEFT_TOP,
        text,
        font.clone(),
        Color32::from_black_alpha(200),
    );
    painter.text(at, egui::Align2::LEFT_TOP, text, font.clone(), colour);
}

/// Draws `panel` where `surface` is.
pub fn paint(ui: &egui::Ui, surface: Surface, panel: &Panel) {
    if panel.rows.is_empty() {
        return;
    }
    let painter = ui.painter();
    let font = FontId::monospace(SIZE);
    let big = FontId::monospace(SIZE * 2.0);
    let cell = painter
        .layout_no_wrap("M".into(), font.clone(), Color32::WHITE)
        .size();
    let (column, line) = (cell.x, (cell.y * 1.3).round());
    let width = f32::from(panel.columns) * column + PAD * 2.0;
    let rows: f32 = panel.rows.iter().map(|r| height(&r.band, line)).sum();
    let rect = place(surface, ui.max_rect(), vec2(width, rows + PAD * 2.0));
    let titled = panel.rows.iter().any(|r| r.band == Band::Title);
    painter.rect_filled(
        rect,
        8.0,
        Color32::from_rgba_unmultiplied(10, 10, 14, if titled { 215 } else { 110 }),
    );
    if titled {
        painter.rect_stroke(
            rect,
            8.0,
            Stroke::new(1.0, Color32::from_white_alpha(28)),
            egui::StrokeKind::Inside,
        );
    }
    let painter = painter.with_clip_rect(rect);
    let left = rect.left() + PAD;
    let mut y = rect.top() + PAD;
    for row in &panel.rows {
        let h = height(&row.band, line);
        let band = Rect::from_min_size(
            egui::pos2(rect.left() + 4.0, y),
            vec2(rect.width() - 8.0, h),
        );
        let mut font = &font;
        let mut text_top = y + (h - cell.y) / 2.0;
        match row.band {
            Band::Title => {
                painter.rect_filled(band, 5.0, LIME.gamma_multiply(0.28));
            }
            Band::Selected => {
                painter.rect_filled(band, 5.0, Color32::from_white_alpha(22));
                painter.rect_stroke(
                    band,
                    5.0,
                    Stroke::new(1.0, LIME.gamma_multiply(0.8)),
                    egui::StrokeKind::Inside,
                );
            }
            Band::Rule => {
                painter.hline(
                    band.x_range(),
                    band.center().y,
                    Stroke::new(1.0, Color32::from_white_alpha(50)),
                );
            }
            Band::Head => {
                font = &big;
                text_top = y;
            }
            Band::Meter {
                fill,
                colour: (r, g, b),
                thick,
            } => {
                let bar = Rect::from_min_size(
                    egui::pos2(left, y + 3.0),
                    vec2(rect.width() - PAD * 2.0, f32::from(thick).max(2.0)),
                );
                painter.rect_filled(bar, 2.0, Color32::from_white_alpha(30));
                let done = Rect::from_min_size(
                    bar.min,
                    vec2(bar.width() * fill.clamp(0.0, 1.0), bar.height()),
                );
                painter.rect_filled(done, 2.0, Color32::from_rgb(r, g, b));
            }
            Band::Plain => {}
        }
        if !matches!(row.band, Band::Rule | Band::Meter { .. }) {
            for span in &row.spans {
                let at = egui::pos2(left + f32::from(span.column) * column, text_top);
                shadowed(&painter, at, &span.text, font, colour(span.tone));
            }
        }
        y += h;
    }
}

/// A card's corners, as the page's `--r`.
const ROUND: f32 = 8.0;
/// From a card's left edge to its text: the lime strip and the space after it.
const INSET: f32 = 17.0;
/// Space right of a card's text, and above and below it.
const CARD_PAD: f32 = 18.0;
const CARD_PAD_Y: f32 = 11.0;

/// A FasterMP card: a soft shadow, the dark panel with a thin edge, and a
/// lime strip down its left that follows the rounded corners.
fn card(painter: &egui::Painter, rect: Rect, fade: f32) {
    let alpha = |c: Color32| c.gamma_multiply(fade);
    let shadow = egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: alpha(Color32::from_black_alpha(110)),
    };
    painter.add(shadow.as_shape(rect, ROUND));
    painter.rect_filled(
        rect,
        ROUND,
        alpha(Color32::from_rgba_unmultiplied(17, 20, 24, 242)),
    );
    painter.rect_stroke(
        rect,
        ROUND,
        Stroke::new(1.0, alpha(LINE)),
        egui::StrokeKind::Inside,
    );
    let strip = Rect::from_min_max(rect.min, egui::pos2(rect.left() + 3.0, rect.bottom()));
    painter
        .with_clip_rect(strip)
        .rect_filled(rect, ROUND, alpha(LIME));
}

/// The note that sixm is loaded and how the browser opens, where the
/// left panels go; `fade` from 1 (shown) to 0 (gone).
pub fn notice(ui: &egui::Ui, key: &str, fade: f32) {
    if fade <= 0.0 {
        return;
    }
    let screen = ui.max_rect();
    let painter = ui.painter();
    let alpha = |c: Color32| c.gamma_multiply(fade);
    let lines = [
        ("FasterMP is loaded".to_owned(), 20.0, INK, 6.0),
        (
            format!("Press {key} to open the server browser"),
            15.0,
            SOFT,
            4.0,
        ),
        (format!("On a laptop it may be Fn+{key}"), 12.0, MUTE, 0.0),
    ]
    .map(|(text, size, colour, gap)| {
        (
            painter.layout_no_wrap(text, FontId::proportional(size), alpha(colour)),
            gap,
        )
    });
    let widest = lines.iter().map(|(g, _)| g.size().x).fold(0.0, f32::max);
    let tall: f32 = lines.iter().map(|(g, gap)| g.size().y + gap).sum();
    let size = vec2(
        INSET + widest + CARD_PAD,
        CARD_PAD_Y + 3.0 + tall + CARD_PAD_Y + 3.0,
    );
    let rect = place(Surface::Menu, screen, size);
    card(painter, rect, fade);
    let mut at = egui::pos2(rect.left() + INSET, rect.top() + CARD_PAD_Y + 3.0);
    for (galley, gap) in lines {
        let below = galley.size().y + gap;
        painter.galley(at, galley, Color32::WHITE);
        at.y += below;
    }
}

/// A notification: what it says and how long it shows.
pub struct Toast {
    text: String,
    from: std::time::Instant,
    lasts: std::time::Duration,
}

impl Toast {
    pub fn over(&self, now: std::time::Instant) -> bool {
        now.duration_since(self.from) >= self.lasts
    }

    /// 0 to 1: in over a fifth of a second, out over the last half second.
    fn shown(&self, now: std::time::Instant) -> f32 {
        let age = now.duration_since(self.from).as_secs_f32();
        let left = self.lasts.as_secs_f32() - age;
        (age / 0.2).min(left / 0.5).clamp(0.0, 1.0)
    }
}

/// The most notifications shown at once; older ones go first.
const TOASTS: usize = 4;

/// Adds a notification: `sixm:` before it goes (the card is ours anyway), and
/// the same one again only shows longer.
pub fn add_toast(toasts: &mut Vec<Toast>, text: &str, ms: u32) {
    let text = strip_prefix(text).chars().take(300).collect::<String>();
    let lasts = std::time::Duration::from_millis(u64::from(ms.clamp(1000, 20_000)));
    let now = std::time::Instant::now();
    if let Some(same) = toasts.iter_mut().find(|t| t.text == text) {
        // Kept fully shown: no second fade in.
        same.from = now
            .checked_sub(std::time::Duration::from_millis(250))
            .unwrap_or(now);
        same.lasts = lasts + std::time::Duration::from_millis(250);
        return;
    }
    toasts.push(Toast {
        text,
        from: now,
        lasts,
    });
    if toasts.len() > TOASTS {
        toasts.remove(0);
    }
}

fn strip_prefix(text: &str) -> &str {
    let trimmed = text.trim();
    for prefix in ["sixm:", "SixM:", "FasterMP:", "SIXM:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    trimmed
}

/// How wide a notification's card is: as wide as its text, so a short line
/// is a short card, between 220 and `widest`.
fn toast_width(text: f32, widest: f32) -> f32 {
    (INSET + text + CARD_PAD).clamp(220.0, widest)
}

/// The notifications on the right of the screen, the newest lowest, just
/// below the middle of its height.
pub fn toasts(ui: &egui::Ui, toasts: &[Toast]) {
    if toasts.is_empty() {
        return;
    }
    let now = std::time::Instant::now();
    let screen = ui.max_rect();
    let painter = ui.painter();
    let margin = (screen.width() * 0.015).max(16.0);
    let widest = (screen.width() * 0.28).clamp(300.0, 420.0);
    let body = FontId::proportional(15.0);
    let mut bottom = screen.top() + screen.height() * 0.62;
    for toast in toasts.iter().rev() {
        let fade = toast.shown(now);
        if fade <= 0.0 {
            continue;
        }
        let alpha = |c: Color32| c.gamma_multiply(fade);
        let text = painter.layout(
            toast.text.clone(),
            body.clone(),
            alpha(INK),
            widest - INSET - CARD_PAD,
        );
        let width = toast_width(text.size().x, widest);
        let height = CARD_PAD_Y + text.size().y + CARD_PAD_Y;
        // Slides in from the right as it fades in.
        let slide = (1.0 - fade) * 24.0;
        let rect = Rect::from_min_size(
            egui::pos2(screen.right() - margin - width + slide, bottom - height),
            vec2(width, height),
        )
        .round();
        card(painter, rect, fade);
        let at = egui::pos2(rect.left() + INSET, rect.top() + CARD_PAD_Y);
        painter.galley(at, text, Color32::WHITE);
        // The time left: a hairline along the bottom edge, round at its corners.
        let age = now.duration_since(toast.from).as_secs_f32();
        let left = (1.0 - age / toast.lasts.as_secs_f32()).clamp(0.0, 1.0);
        let line = Rect::from_min_max(
            egui::pos2(rect.left(), rect.bottom() - 2.0),
            egui::pos2(rect.left() + rect.width() * left, rect.bottom()),
        );
        painter
            .with_clip_rect(line)
            .rect_filled(rect, ROUND, alpha(LIME.gamma_multiply(0.6)));
        bottom = rect.top() - 10.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_stay_on_their_side_of_the_screen() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        let size = vec2(500.0, 300.0);
        let left = place(Surface::Menu, screen, size);
        assert!(left.left() < 100.0 && (left.top() - 216.0).abs() < 1.0);
        let hud = place(Surface::Hud, screen, size);
        assert!(hud.right() <= screen.right() && hud.left() > 1000.0 && hud.top() < 100.0);
        assert_eq!(height(&Band::Head, 20.0), 40.0);
    }

    #[test]
    fn notifications_lose_the_prefix_and_do_not_pile_up() {
        let mut toasts = Vec::new();
        add_toast(&mut toasts, "sixm: you are in Test (Free Roam)", 5000);
        assert_eq!(toasts[0].text, "you are in Test (Free Roam)");
        add_toast(&mut toasts, "sixm: you are in Test (Free Roam)", 5000);
        assert_eq!(toasts.len(), 1, "the same one again is one");
        for n in 0..6 {
            add_toast(&mut toasts, &format!("note {n}"), 2000);
        }
        assert_eq!(toasts.len(), TOASTS);
        assert_eq!(toasts.last().unwrap().text, "note 5", "the newest stays");
        assert_eq!(
            strip_prefix("FasterMP: your car is ready."),
            "your car is ready."
        );
    }

    #[test]
    fn a_short_notification_is_a_short_card() {
        let widest = 420.0;
        assert_eq!(toast_width(250.0, widest), 250.0 + INSET + CARD_PAD);
        assert!(toast_width(250.0, widest) < toast_width(350.0, widest));
        assert_eq!(toast_width(10.0, widest), 220.0, "never narrower than 220");
        assert_eq!(
            toast_width(900.0, widest),
            widest,
            "a long one wraps at the widest"
        );
    }
}
