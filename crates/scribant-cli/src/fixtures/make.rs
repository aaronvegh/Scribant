//! The files the team uploads, made as they are needed: pictures like design mock-ups, PDFs and
//! Word documents of the script's text, and Markdown and text as written.

use std::fmt::Write as _;
use std::io::Cursor;

use anyhow::Context as _;
use image::{ImageFormat, Rgb, RgbImage};
use scribant_client_core::markdown;

use super::plan::Content;
use super::random::Random;

/// The bytes of `content`, a file called `name`.
pub(super) fn bytes(name: &str, content: &Content) -> anyhow::Result<Vec<u8>> {
    match content {
        Content::Picture(seed) => picture(*seed),
        Content::Pdf(text) => Ok(pdf(text)),
        Content::Docx(text) => {
            let doc = markdown::to_rich_text(text, &[])?;
            let title = name.rsplit_once('.').map_or(name, |(t, _)| t);
            scribant_formats::docx::export(&doc, title, &mut |_| None)
                .context("writing a Word document")
        }
        Content::Text(text) => Ok(text.clone().into_bytes()),
    }
}

/// A picture in the manner of a screen's mock-up: a header, a sidebar, and cards of colour,
/// laid out and coloured from `seed`.
fn picture(seed: u64) -> anyhow::Result<Vec<u8>> {
    const W: u32 = 1200;
    const H: u32 = 800;
    let mut random = Random::new(seed);
    let channel =
        |random: &mut Random, low: i64| u8::try_from(random.between(low, 255)).unwrap_or(u8::MAX);
    let accent = Rgb([
        channel(&mut random, 40),
        channel(&mut random, 40),
        channel(&mut random, 40),
    ]);
    let paper = Rgb([246, 246, 243]);
    let card = Rgb([255, 255, 255]);
    let ink = Rgb([60, 64, 72]);
    let mut image = RgbImage::from_pixel(W, H, paper);
    let fill = |image: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, colour: Rgb<u8>| {
        for py in y..(y + h).min(H) {
            for px in x..(x + w).min(W) {
                image.put_pixel(px, py, colour);
            }
        }
    };
    fill(&mut image, 0, 0, W, 64, accent);
    fill(&mut image, 0, 64, 240, H - 64, Rgb([234, 234, 230]));
    for row in 0..8 {
        let width = u32::try_from(random.between(80, 190)).unwrap_or(120);
        fill(&mut image, 24, 96 + row * 40, width, 12, ink);
    }
    let columns = u32::try_from(random.between(2, 4)).unwrap_or(3);
    let card_w = (W - 240 - 32 * (columns + 1)) / columns;
    for column in 0..columns {
        let x = 240 + 32 + column * (card_w + 32);
        let mut y = 96;
        while y < H - 120 {
            let h = u32::try_from(random.between(90, 220)).unwrap_or(120);
            fill(&mut image, x, y, card_w, h, card);
            fill(&mut image, x + 16, y + 16, card_w / 2, 10, ink);
            fill(
                &mut image,
                x + 16,
                y + 36,
                card_w - 32,
                6,
                Rgb([200, 200, 196]),
            );
            if random.chance(40) {
                fill(&mut image, x + 16, y + h - 28, 64, 12, accent);
            }
            y += h + 24;
        }
    }
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// The longest line on a page, in characters, and the lines on a page.
const LINE: usize = 86;
const LINES: usize = 54;

/// A PDF of `text`: Helvetica on A4 pages, a paragraph to each line of the text, wrapped. A
/// line starting `# ` is a heading. Characters outside Latin-1 are written as `?`.
fn pdf(text: &str) -> Vec<u8> {
    let mut lines: Vec<(bool, String)> = Vec::new();
    for paragraph in text.lines() {
        let (heading, paragraph) = match paragraph.strip_prefix("# ") {
            Some(rest) => (true, rest),
            None => (false, paragraph),
        };
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && line.chars().count() + word.chars().count() >= LINE {
                lines.push((heading, std::mem::take(&mut line)));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push((heading, line));
    }
    let pages: Vec<&[(bool, String)]> = lines.chunks(LINES).collect();
    // Objects: 1 the catalog, 2 the pages, 3 the body font, 4 the heading font, then a page
    // and its content for each page.
    let mut objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_owned(),
    ];
    let mut kids = Vec::new();
    for page in &pages {
        let mut stream = String::from("BT\n72 770 Td\n14 TL\n");
        for (heading, line) in *page {
            let font = if *heading { "/F2 13" } else { "/F1 10.5" };
            let _ = writeln!(stream, "{font} Tf\n({}) '", escaped(line));
        }
        stream.push_str("ET\n");
        let page_id = objects.len() + 1;
        kids.push(format!("{page_id} 0 R"));
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            page_id + 1
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}endstream",
            latin1(&stream).len()
        ));
    }
    if let Some(pages_object) = objects.get_mut(1) {
        *pages_object = format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            kids.len()
        );
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend(latin1(object));
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(table, "{offset:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out.extend_from_slice(table.as_bytes());
    out
}

/// Text for a PDF string: its delimiters escaped.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '(' | ')' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `text` in Latin-1, which the fonts' encoding shares for these characters: typographic
/// quotes and dashes become their `WinAnsi` codes, and anything else outside it `?`.
fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| match c {
            '\u{2018}' => 0x91,
            '\u{2019}' => 0x92,
            '\u{201C}' => 0x93,
            '\u{201D}' => 0x94,
            '\u{2013}' => 0x96,
            '\u{2014}' => 0x97,
            '\u{2026}' => 0x85,
            c => u8::try_from(u32::from(c)).unwrap_or(b'?'),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn a_pdf_points_at_each_of_its_objects() {
        let made =
            pdf("# Field notes\nThe board refreshes (mostly) after 2.19.\nTomás checked it.");
        assert!(made.starts_with(b"%PDF-1.4"));
        // The end of the file is ASCII: where the table is, and the table.
        let tail_at = made.windows(9).rposition(|w| w == b"startxref").unwrap();
        let tail = std::str::from_utf8(&made[tail_at..]).unwrap();
        let xref: usize = tail.lines().nth(1).unwrap().parse().unwrap();
        assert!(made[xref..].starts_with(b"xref"));
        let table = std::str::from_utf8(&made[xref..]).unwrap();
        // Each object's offset in the table finds it.
        for (i, line) in table.lines().skip(3).take(6).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(
                made[offset..].starts_with(format!("{} 0 obj", i + 1).as_bytes()),
                "object {}",
                i + 1
            );
        }
        let text = String::from_utf8_lossy(&made);
        assert!(text.contains("\\(mostly\\)"));
        // Latin-1, as the font's encoding has it.
        assert!(made.windows(5).any(|w| w == b"Tom\xE1s"));
    }

    #[test]
    fn pictures_are_pngs_that_differ_by_seed() {
        let (a, b) = (picture(1).unwrap(), picture(2).unwrap());
        assert!(a.starts_with(b"\x89PNG"));
        assert_ne!(a, b);
    }
}
