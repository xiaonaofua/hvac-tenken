//! 最小限の PDF 書き出しとレイアウト。
//!
//! 日本語は PDF 標準の CID フォント（HeiseiKakuGo-W5 / UniJIS-UCS2-H）を参照するだけで、
//! フォントファイルを埋め込まない（旧版の reportlab と同じ方式）。PDF が小さく、
//! exe にフォントを同梱しなくてよい。表示側（Acrobat・Edge・Chrome など）が手元の
//! ゴシック体で描く。文字幅は reportlab が使っていた表と同じ値にしてある。

use std::f32::consts::PI;
use std::fmt::Write as _;
use std::path::Path;

pub const MM: f32 = 72.0 / 25.4;
pub const PAGE_W: f32 = 595.2756;
pub const PAGE_H: f32 = 841.8898;

pub const FONT_NAME: &str = "HeiseiKakuGo-W5";

// ---------------------------------------------------------------------------
// 色・文字幅
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32);

impl Color {
    pub const WHITE: Color = Color(1.0, 1.0, 1.0);

    /// "#006f7a" → Color
    pub const fn hex(v: u32) -> Color {
        Color(
            ((v >> 16) & 0xff) as f32 / 255.0,
            ((v >> 8) & 0xff) as f32 / 255.0,
            (v & 0xff) as f32 / 255.0,
        )
    }

    fn ops(self, op: &str) -> String {
        format!("{} {} {} {op}", n(self.0), n(self.1), n(self.2))
    }
}

/// 数値を PDF 用に短く書く。
fn n(v: f32) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// ASCII 32..=126 の幅（1/1000 em）。92（\）は UniJIS では円記号になるため全角扱い。
const ASCII_WIDTHS: [u16; 95] = [
    277, 305, 500, 668, 668, 906, 727, 305, 445, 445, 508, 668, 305, 379, 305, 539, // 32-47
    668, 668, 668, 668, 668, 668, 668, 668, 668, 668, 305, 305, 668, 668, 668, 566, // 48-63
    871, 727, 637, 652, 699, 574, 555, 676, 687, 242, 492, 664, 582, 789, 707, 734, // 64-79
    582, 734, 605, 605, 641, 668, 727, 945, 609, 609, 574, 445, 1000, 445, 668, 668, // 80-95
    590, 555, 609, 547, 602, 574, 391, 609, 582, 234, 277, 539, 234, 895, 582, 605, // 96-111
    602, 602, 387, 508, 441, 582, 562, 781, 531, 570, 555, 449, 246, 449, 668, // 112-126
];

pub fn char_width(c: char) -> u16 {
    let cp = c as u32;
    match cp {
        32..=126 => ASCII_WIDTHS[(cp - 32) as usize],
        165 | 771 | 818 => 668,
        768 => 590,
        8194 | 8254 | 65512 => 500,
        8209 => 379,
        0xFF61..=0xFF9F => 500,
        _ => 1000,
    }
}

pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| char_width(c) as f32).sum::<f32>() * size / 1000.0
}

/// UniJIS-UCS2-H 用の16進文字列（UTF-16BE）。
fn hex_text(text: &str) -> String {
    let mut s = String::with_capacity(text.len() * 4 + 2);
    s.push('<');
    for u in text.encode_utf16() {
        let _ = write!(s, "{u:04X}");
    }
    s.push('>');
    s
}

/// 文書情報用の文字列（UTF-16BE＋BOM）
fn info_text(text: &str) -> String {
    let mut s = String::from("<FEFF");
    for u in text.encode_utf16() {
        let _ = write!(s, "{u:04X}");
    }
    s.push('>');
    s
}

// ---------------------------------------------------------------------------
// 画像
// ---------------------------------------------------------------------------

pub struct PdfImage {
    pub width: u32,
    pub height: u32,
    /// zlib 圧縮済みの RGB
    data: Vec<u8>,
}

/// 長辺がこれを超える写真は縮小して埋め込む（スマホ写真で PDF が巨大にならないように）。
const MAX_IMAGE_SIDE: u32 = 1600;

impl PdfImage {
    pub fn load(path: &Path) -> Option<PdfImage> {
        let img = image::open(path).ok()?;
        let img = if img.width().max(img.height()) > MAX_IMAGE_SIDE {
            img.resize(MAX_IMAGE_SIDE, MAX_IMAGE_SIDE, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in rgba.pixels() {
            // 透過部分は白地に重ねる
            let a = px[3] as u32;
            for c in 0..3 {
                rgb.push(((px[c] as u32 * a + 255 * (255 - a)) / 255) as u8);
            }
        }
        Some(PdfImage { width: w, height: h, data: miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6) })
    }
}

// ---------------------------------------------------------------------------
// ページと文書
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct Page {
    ops: String,
}

impl Page {
    pub fn text(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        if text.is_empty() {
            return;
        }
        let _ = writeln!(
            self.ops,
            "BT /F1 {} Tf {} 1 0 0 1 {} {} Tm {} Tj ET",
            n(size),
            color.ops("rg"),
            n(x),
            n(y),
            hex_text(text)
        );
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let _ = writeln!(self.ops, "{} {} {} {} {} re f", color.ops("rg"), n(x), n(y), n(w), n(h));
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32, color: Color) {
        let _ = writeln!(self.ops, "{} {} w {} {} {} {} re S", color.ops("RG"), n(width), n(x), n(y), n(w), n(h));
    }

    pub fn image(&mut self, index: usize, x: f32, y: f32, w: f32, h: f32) {
        let _ = writeln!(self.ops, "q {} 0 0 {} {} {} cm /Im{index} Do Q", n(w), n(h), n(x), n(y));
    }

    /// 半透明で回転させた文字（透かし用）
    pub fn watermark(&mut self, text: &str, size: f32, color: Color, alpha_gs: &str, degrees: f32) {
        let (s, c) = (degrees * PI / 180.0).sin_cos();
        let w = text_width(text, size);
        let _ = writeln!(
            self.ops,
            "q /{alpha_gs} gs 1 0 0 1 {} {} cm {} {} {} {} 0 0 cm BT /F1 {} Tf {} 1 0 0 1 {} 0 Tm {} Tj ET Q",
            n(PAGE_W / 2.0),
            n(PAGE_H / 2.0),
            n(c),
            n(s),
            n(-s),
            n(c),
            n(size),
            color.ops("rg"),
            n(-w / 2.0),
            hex_text(text)
        );
    }
}

pub struct Document {
    pub pages: Vec<Page>,
    pub images: Vec<PdfImage>,
    pub title: String,
    pub author: String,
    /// 透かしの不透明度
    pub watermark_alpha: f32,
}

impl Document {
    pub fn new(title: &str, author: &str) -> Document {
        Document { pages: Vec::new(), images: Vec::new(), title: title.into(), author: author.into(), watermark_alpha: 0.13 }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut objects: Vec<Vec<u8>> = Vec::new();
        // 番号を先に決める: 1 カタログ / 2 ページツリー / 3 フォント / 4 CIDフォント / 5 情報 / 6 リソース
        let image_base = 7;
        let page_base = image_base + self.images.len();
        let page_ids: Vec<usize> = (0..self.pages.len()).map(|i| page_base + i * 2).collect();

        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
        objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), self.pages.len()).into_bytes());
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{FONT_NAME} /Encoding /UniJIS-UCS2-H /DescendantFonts [4 0 R] >>"
            )
            .into_bytes(),
        );
        let ascii: Vec<String> = ASCII_WIDTHS.iter().map(|w| w.to_string()).collect();
        objects.push(
            format!(
                "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{FONT_NAME} \
                 /CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 2 >> \
                 /FontDescriptor << /Type /FontDescriptor /FontName /{FONT_NAME} /Flags 4 \
                 /FontBBox [-92 -250 1010 922] /ItalicAngle 0 /Ascent 752 /Descent -221 \
                 /CapHeight 737 /XHeight 553 /StemV 114 >> \
                 /DW 1000 /W [1 [{}] 231 632 500] >>",
                ascii.join(" ")
            )
            .into_bytes(),
        );
        objects.push(
            format!(
                "<< /Title {} /Author {} /Producer {} >>",
                info_text(&self.title),
                info_text(&self.author),
                info_text(&format!("hvac-tenken {}", crate::VERSION))
            )
            .into_bytes(),
        );
        let xobjects: Vec<String> =
            (0..self.images.len()).map(|i| format!("/Im{i} {} 0 R", image_base + i)).collect();
        objects.push(
            format!(
                "<< /Font << /F1 3 0 R >> /ExtGState << /GSW << /ca {a} /CA {a} >> >> \
                 /XObject << {} >> /ProcSet [/PDF /Text /ImageC] >>",
                xobjects.join(" "),
                a = n(self.watermark_alpha)
            )
            .into_bytes(),
        );
        for img in &self.images {
            let mut obj = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB \
                 /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                img.width,
                img.height,
                img.data.len()
            )
            .into_bytes();
            obj.extend_from_slice(&img.data);
            obj.extend_from_slice(b"\nendstream");
            objects.push(obj);
        }
        for (i, page) in self.pages.iter().enumerate() {
            let content_id = page_ids[i] + 1;
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources 6 0 R /Contents {content_id} 0 R >>",
                    n(PAGE_W),
                    n(PAGE_H)
                )
                .into_bytes(),
            );
            let data = miniz_oxide::deflate::compress_to_vec_zlib(page.ops.as_bytes(), 6);
            let mut obj = format!("<< /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
            obj.extend_from_slice(&data);
            obj.extend_from_slice(b"\nendstream");
            objects.push(obj);
        }

        let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::with_capacity(objects.len());
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(obj);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut tail = format!("xref\n0 {}\n0000000000 65535 f\r\n", objects.len() + 1);
        for off in offsets {
            let _ = write!(tail, "{off:010} 00000 n\r\n");
        }
        let _ = write!(tail, "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
        out.extend_from_slice(tail.as_bytes());
        out
    }
}

/// 自前で書いた PDF から文字列を取り出す（テスト・自己診断用）。
/// 画像以外のストリームを展開し、`<16進> Tj` を UTF-16BE として読む。
pub fn extract_text(pdf: &[u8]) -> String {
    let mut out = String::new();
    let mut pos = 0;
    while let Some(start) = find(pdf, b"stream\n", pos) {
        let dict_start = rfind(pdf, b"<<", start).unwrap_or(0);
        let is_image = find(&pdf[dict_start..start], b"/Image", 0).is_some();
        let data_start = start + b"stream\n".len();
        let Some(end) = find(pdf, b"\nendstream", data_start) else { break };
        pos = end + b"\nendstream".len();
        if is_image {
            continue;
        }
        let Ok(data) = miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[data_start..end]) else { continue };
        let text = String::from_utf8_lossy(&data);
        for line in text.lines() {
            let mut rest = line;
            while let Some(i) = rest.find('<') {
                let Some(j) = rest[i..].find('>') else { break };
                let hex = &rest[i + 1..i + j];
                rest = &rest[i + j + 1..];
                if !rest.trim_start().starts_with("Tj") || hex.len() % 4 != 0 {
                    continue;
                }
                let units: Vec<u16> =
                    (0..hex.len() / 4).filter_map(|k| u16::from_str_radix(&hex[k * 4..k * 4 + 4], 16).ok()).collect();
                out.push_str(&String::from_utf16_lossy(&units));
                out.push('\n');
            }
        }
    }
    out
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn rfind(hay: &[u8], needle: &[u8], before: usize) -> Option<usize> {
    hay[..before].windows(needle.len()).rposition(|w| w == needle)
}

// ---------------------------------------------------------------------------
// レイアウト（段落・表・改ページ）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub size: f32,
    pub leading: f32,
    pub color: Color,
    pub align: Align,
}

impl Style {
    pub fn with_color(self, color: Color) -> Style {
        Style { color, ..self }
    }
    pub fn with_align(self, align: Align) -> Style {
        Style { align, ..self }
    }
    pub fn sized(self, size: f32, leading: f32) -> Style {
        Style { size, leading, ..self }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_graphic()
}

/// 行頭に来てはいけない文字（禁則）。行末にぶら下げる。
fn no_line_start(c: char) -> bool {
    "、。，．）」』】〕〉》！？・ー…‥ぁぃぅぇぉっゃゅょァィゥェォッャュョ".contains(c) || ",.)]!?:;".contains(c)
}

/// 幅に収まるように行を分ける。日本語は文字単位、英数字は単語単位で折り返す。
pub fn wrap(text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for hard in text.split('\n') {
        // 単語に分ける
        let mut tokens: Vec<String> = Vec::new();
        for c in hard.chars() {
            match tokens.last_mut() {
                Some(t) if is_word_char(c) && t.chars().last().is_some_and(is_word_char) => t.push(c),
                _ => tokens.push(c.to_string()),
            }
        }
        let start = lines.len();
        let mut line = String::new();
        let mut line_w = 0.0;
        for token in tokens {
            let tw = text_width(&token, size);
            if line_w + tw <= width + 0.01 {
                if !(line.is_empty() && token == " ") {
                    line.push_str(&token);
                    line_w += tw;
                }
                continue;
            }
            if token == " " {
                lines.push(std::mem::take(&mut line).trim_end().to_string());
                line_w = 0.0;
                continue;
            }
            if token.chars().count() == 1 && no_line_start(token.chars().next().unwrap()) && !line.is_empty() {
                line.push_str(&token); // ぶら下げ
                lines.push(std::mem::take(&mut line));
                line_w = 0.0;
                continue;
            }
            if tw > width {
                // 長すぎる単語は文字単位で切る
                for c in token.chars() {
                    let cw = text_width(&c.to_string(), size);
                    if line_w + cw > width + 0.01 && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        line_w = 0.0;
                    }
                    line.push(c);
                    line_w += cw;
                }
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line).trim_end().to_string());
            }
            line = token;
            line_w = tw;
        }
        if !line.is_empty() || lines.len() == start {
            lines.push(line.trim_end().to_string());
        }
    }
    lines
}

pub enum CellContent {
    Empty,
    Text(String, Style),
    /// 画像番号・描く幅・高さ
    Image(usize, f32, f32),
}

pub struct Cell {
    pub content: CellContent,
    pub bg: Option<Color>,
}

impl Cell {
    pub fn text(text: impl Into<String>, style: Style) -> Cell {
        Cell { content: CellContent::Text(text.into(), style), bg: None }
    }
    pub fn empty() -> Cell {
        Cell { content: CellContent::Empty, bg: None }
    }
    pub fn image(index: usize, w: f32, h: f32) -> Cell {
        Cell { content: CellContent::Image(index, w, h), bg: None }
    }
    pub fn bg(mut self, color: Color) -> Cell {
        self.bg = Some(color);
        self
    }
}

pub struct Table {
    pub col_widths: Vec<f32>,
    pub rows: Vec<Vec<Cell>>,
    pub grid: Option<(f32, Color)>,
    pub boxed: Option<(f32, Color)>,
    pub valign_middle: bool,
    /// 左・右・上・下
    pub pad: [f32; 4],
    /// 改ページ後に繰り返す見出し行の数
    pub header_rows: usize,
}

impl Table {
    pub fn new(col_widths: Vec<f32>) -> Table {
        Table { col_widths, rows: Vec::new(), grid: None, boxed: None, valign_middle: false, pad: [6.0, 6.0, 3.0, 3.0], header_rows: 0 }
    }

    pub fn row_bg(&mut self, row: usize, color: Color) {
        if let Some(r) = self.rows.get_mut(row) {
            for c in r {
                c.bg = Some(color);
            }
        }
    }

    pub fn col_bg(&mut self, col: usize, color: Color) {
        for r in &mut self.rows {
            if let Some(c) = r.get_mut(col) {
                c.bg = Some(color);
            }
        }
    }

    fn row_height(&self, row: &[Cell]) -> f32 {
        let [l, r, t, b] = self.pad;
        let content = row
            .iter()
            .zip(&self.col_widths)
            .map(|(cell, w)| match &cell.content {
                CellContent::Empty => 0.0,
                CellContent::Text(text, st) => wrap(text, st.size, w - l - r).len() as f32 * st.leading,
                CellContent::Image(_, _, h) => *h,
            })
            .fold(0.0, f32::max);
        content + t + b
    }

    pub fn height(&self) -> f32 {
        self.rows.iter().map(|r| self.row_height(r)).sum()
    }
}

pub enum Flow {
    Para(String, Style),
    Spacer(f32),
    Table(Table),
    KeepTogether(Vec<Flow>),
}

/// 文字の基準線。行の高さの中で上下中央に来るようにする。
fn baseline(top: f32, line: usize, st: &Style) -> f32 {
    top - (st.leading - st.size) / 2.0 - 0.8 * st.size - line as f32 * st.leading
}

fn aligned_x(x: f32, width: f32, text: &str, st: &Style) -> f32 {
    match st.align {
        Align::Left => x,
        Align::Center => x + (width - text_width(text, st.size)) / 2.0,
        Align::Right => x + width - text_width(text, st.size),
    }
}

/// 上から順に流し込む組版。ページが足りなくなったら改ページする。
pub struct Layout<F: FnMut(&mut Page, usize)> {
    pub doc: Document,
    page: Page,
    y: f32,
    margin: f32,
    decorate: F,
}

impl<F: FnMut(&mut Page, usize)> Layout<F> {
    /// decorate はページを始めるたびに呼ばれる（透かし・ページ番号用）。
    pub fn new(doc: Document, margin: f32, mut decorate: F) -> Self {
        let mut page = Page::default();
        decorate(&mut page, 1);
        Layout { doc, page, y: PAGE_H - margin, margin, decorate }
    }

    pub fn content_width(&self) -> f32 {
        PAGE_W - self.margin * 2.0
    }

    fn top(&self) -> f32 {
        PAGE_H - self.margin
    }

    fn at_top(&self) -> bool {
        (self.y - self.top()).abs() < 0.01
    }

    fn remaining(&self) -> f32 {
        self.y - self.margin
    }

    fn new_page(&mut self) {
        let done = std::mem::take(&mut self.page);
        self.doc.pages.push(done);
        let number = self.doc.pages.len() + 1;
        (self.decorate)(&mut self.page, number);
        self.y = self.top();
    }

    pub fn finish(mut self) -> Document {
        let last = std::mem::take(&mut self.page);
        self.doc.pages.push(last);
        self.doc
    }

    fn flow_height(&self, flow: &Flow) -> f32 {
        let w = self.content_width();
        match flow {
            Flow::Para(text, st) => wrap(text, st.size, w).len() as f32 * st.leading,
            Flow::Spacer(h) => *h,
            Flow::Table(t) => t.height(),
            Flow::KeepTogether(items) => items.iter().map(|f| self.flow_height(f)).sum(),
        }
    }

    pub fn add(&mut self, flow: Flow) {
        match flow {
            Flow::Spacer(h) => {
                // 改ページ直後の余白は入れない
                if !self.at_top() {
                    self.y -= h.min(self.remaining());
                }
            }
            Flow::Para(text, st) => self.add_para(&text, &st),
            Flow::Table(t) => self.add_table(&t),
            Flow::KeepTogether(items) => {
                let h: f32 = items.iter().map(|f| self.flow_height(f)).sum();
                if h > self.remaining() && !self.at_top() && h <= self.top() - self.margin {
                    self.new_page();
                }
                for f in items {
                    self.add(f);
                }
            }
        }
    }

    fn add_para(&mut self, text: &str, st: &Style) {
        let w = self.content_width();
        let x = self.margin;
        for line in wrap(text, st.size, w) {
            if st.leading > self.remaining() && !self.at_top() {
                self.new_page();
            }
            let top = self.y;
            self.page.text(aligned_x(x, w, &line, st), baseline(top, 0, st), st.size, st.color, &line);
            self.y -= st.leading;
        }
    }

    fn add_table(&mut self, t: &Table) {
        let heights: Vec<f32> = t.rows.iter().map(|r| t.row_height(r)).collect();
        let header_h: f32 = heights.iter().take(t.header_rows).sum();
        let mut segment_top = self.y;
        for (i, row) in t.rows.iter().enumerate() {
            let h = heights[i];
            let is_header = i < t.header_rows;
            if h > self.remaining() && !self.at_top() {
                self.close_box(t, segment_top);
                self.new_page();
                segment_top = self.y;
                if !is_header && t.header_rows > 0 && header_h + h <= self.remaining() {
                    for (k, header) in t.rows.iter().take(t.header_rows).enumerate() {
                        self.draw_row(t, header, heights[k]);
                    }
                }
            }
            self.draw_row(t, row, h);
        }
        self.close_box(t, segment_top);
    }

    fn close_box(&mut self, t: &Table, segment_top: f32) {
        if let Some((w, c)) = t.boxed {
            let width: f32 = t.col_widths.iter().sum();
            if segment_top > self.y {
                self.page.stroke_rect(self.margin, self.y, width, segment_top - self.y, w, c);
            }
        }
    }

    fn draw_row(&mut self, t: &Table, row: &[Cell], h: f32) {
        let [l, r, pt, pb] = t.pad;
        let top = self.y;
        let mut x = self.margin;
        for (cell, &w) in row.iter().zip(&t.col_widths) {
            if let Some(bg) = cell.bg {
                self.page.fill_rect(x, top - h, w, h, bg);
            }
            let inner_w = w - l - r;
            let inner_h = h - pt - pb;
            match &cell.content {
                CellContent::Empty => {}
                CellContent::Text(text, st) => {
                    let lines = wrap(text, st.size, inner_w);
                    let content_h = lines.len() as f32 * st.leading;
                    let offset = if t.valign_middle { (inner_h - content_h) / 2.0 } else { 0.0 };
                    for (k, line) in lines.iter().enumerate() {
                        let bx = aligned_x(x + l, inner_w, line, st);
                        self.page.text(bx, baseline(top - pt - offset, k, st), st.size, st.color, line);
                    }
                }
                CellContent::Image(index, iw, ih) => {
                    let offset = if t.valign_middle { (inner_h - ih) / 2.0 } else { 0.0 };
                    self.page.image(*index, x + l, top - pt - offset - ih, *iw, *ih);
                }
            }
            if let Some((lw, lc)) = t.grid {
                self.page.stroke_rect(x, top - h, w, h, lw, lc);
            }
            x += w;
        }
        self.y -= h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_match_reportlab() {
        assert_eq!(text_width("A", 1000.0), 727.0);
        assert_eq!(text_width("点検", 10.0), 20.0);
        assert_eq!(text_width("ｱ", 10.0), 5.0);
    }

    #[test]
    fn wrap_japanese_and_words() {
        let lines = wrap("あいうえおかきくけこ", 10.0, 45.0);
        assert_eq!(lines, vec!["あいうえ", "おかきく", "けこ"]);
        let lines = wrap("hello world", 10.0, 30.0);
        assert_eq!(lines, vec!["hello", "world"]);
        // 句点は行頭に来ない
        let lines = wrap("あいうえ。", 10.0, 40.0);
        assert_eq!(lines, vec!["あいうえ。"]);
        assert_eq!(wrap("a\n\nb", 10.0, 100.0), vec!["a", "", "b"]);
    }

    #[test]
    fn document_roundtrip_text() {
        let mut doc = Document::new("題名", "作者");
        let mut page = Page::default();
        page.text(10.0, 10.0, 9.0, Color::WHITE, "確認前ドラフト");
        doc.pages.push(page);
        let bytes = doc.to_bytes();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(extract_text(&bytes).contains("確認前ドラフト"));
    }
}
