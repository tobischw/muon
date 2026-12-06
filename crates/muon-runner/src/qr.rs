//! The owner invite as a QR code in the terminal, for a phone's camera to
//! carry to the Mac that adds the runner.

use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;

/// `text` as rows of half blocks, light on dark so it reads on a dark
/// terminal too; `None` when it's too long for a QR code.
pub fn render(text: &str) -> Option<String> {
    let code = QrCode::new(text.as_bytes()).ok()?;
    Some(
        code.render::<Dense1x2>()
            .dark_color(Dense1x2::Light)
            .light_color(Dense1x2::Dark)
            .quiet_zone(true)
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_becomes_square_rows() {
        let rows = render("muon://join#abc").unwrap();
        let lines: Vec<&str> = rows.lines().collect();
        let width = lines[0].chars().count();
        assert!(lines.iter().all(|l| l.chars().count() == width));
        // Two modules a row, so half as many rows as columns, give or take one.
        assert!(lines.len().abs_diff(width / 2) <= 1, "{rows}");
    }
}
