//! 点検報告書の PDF 出力。
//!
//! 確定前は「確認前ドラフト」の透かしを入れる。
//! ルールが作った文面がそのまま顧客に届かないようにするための、目に見える歯止め。

use std::path::Path;

use crate::masters::Masters;
use crate::model::{ReportDraft, SEV_REPAIR, SEV_URGENT, fmt_date_ja, fmt_num, fmt_yen};
use crate::pdf::{Align, Cell, Color, Document, Flow, Layout, MM, PAGE_W, PdfImage, Style, Table, text_width};
use crate::{APP_NAME, Result};

pub const WATERMARK: &str = "確認前ドラフト";

const BRAND: Color = Color::hex(0x006f7a);
const BRAND_LIGHT: Color = Color::hex(0xe8f7f5);
const INK: Color = Color::hex(0x172234);
const LINE: Color = Color::hex(0xc9d6dc);
const URGENT: Color = Color::hex(0xb3261e);
const REPAIR: Color = Color::hex(0xa15c00);
const URGENT_BG: Color = Color::hex(0xfdeeee);
const WARN_BG: Color = Color::hex(0xfff6e5);
const MUTED: Color = Color::hex(0x5f6b78);
const PAGE_NO: Color = Color::hex(0x8a97a3);

const MARGIN: f32 = 18.0 * MM;

struct Styles {
    title: Style,
    small: Style,
    right: Style,
    body: Style,
    cell: Style,
    cellhead: Style,
    h2: Style,
    caption: Style,
}

fn styles() -> Styles {
    let base = Style { size: 9.0, leading: 14.0, color: INK, align: Align::Left };
    Styles {
        title: base.sized(18.0, 24.0).with_align(Align::Center),
        small: base.sized(8.0, 11.0),
        right: base.sized(8.5, 12.0).with_align(Align::Right),
        body: base.sized(9.5, 16.0),
        cell: base.sized(8.5, 12.0),
        cellhead: base.sized(8.5, 12.0).with_color(Color::WHITE),
        h2: base.sized(11.0, 16.0).with_color(BRAND),
        caption: base.sized(7.5, 10.0).with_color(MUTED),
    }
}

fn severity_color(severity: &str) -> Color {
    match severity {
        SEV_URGENT => URGENT,
        SEV_REPAIR => REPAIR,
        _ => INK,
    }
}

fn info_table(d: &ReportDraft, s: &Styles, content_w: f32) -> Table {
    let e = &d.equipment;
    let i = &d.inspection;
    let or_dash = |v: String| if v.is_empty() { "—".to_string() } else { v };
    let pairs: [(&str, String, &str, String); 6] = [
        ("点検番号", i.code.clone(), "点検種別", i.kind.clone()),
        ("実施日", fmt_date_ja(i.performed_on), "担当技術者", i.technician.clone()),
        ("設備コード", e.code.clone(), "設備名", e.name.clone()),
        ("設置場所", e.location.clone(), "メーカー / 型式", format!("{} {}", e.maker, e.model).trim().to_string()),
        (
            "冷媒種別",
            or_dash(e.refrigerant.clone()),
            "冷媒量",
            if e.has_refrigerant() { format!("{} kg", fmt_num(Some(e.refrigerant_kg))) } else { "—".into() },
        ),
        ("製造番号", e.serial.clone(), "次回点検予定日", or_dash(fmt_date_ja(d.next_due_on))),
    ];
    let label_w = 26.0 * MM;
    let value_w = (content_w - label_w * 2.0) / 2.0;
    let mut t = Table::new(vec![label_w, value_w, label_w, value_w]);
    t.pad = [5.0, 5.0, 4.0, 4.0];
    t.valign_middle = true;
    t.grid = Some((0.4, LINE));
    for (a, b, c, dd) in pairs {
        t.rows.push(vec![
            Cell::text(a, s.cell).bg(BRAND_LIGHT),
            Cell::text(b, s.cell),
            Cell::text(c, s.cell).bg(BRAND_LIGHT),
            Cell::text(dd, s.cell),
        ]);
    }
    t
}

fn findings_table(d: &ReportDraft, masters: &Masters, s: &Styles, content_w: f32) -> Table {
    let names = masters.checklist_for(&d.equipment.category);
    let fixed = (9.0 + 18.0 + 26.0 + 46.0) * MM;
    let mut t = Table::new(vec![9.0 * MM, 18.0 * MM, 26.0 * MM, content_w - fixed, 46.0 * MM]);
    t.pad = [6.0, 6.0, 4.0, 4.0];
    t.grid = Some((0.4, LINE));
    t.header_rows = 1;
    t.rows.push(["No", "重要度", "点検項目", "所見", "推奨対応"].iter().map(|h| Cell::text(*h, s.cellhead).bg(BRAND)).collect());
    for (n, f) in d.findings.iter().enumerate() {
        // 顧客はコードでは分からないので、項目名を添える
        let name = names.iter().find(|c| c.code == f.item_code).map(|c| c.name.as_str()).unwrap_or("");
        let label = if name.is_empty() { f.item_code.clone() } else { format!("{}\n{name}", f.item_code) };
        t.rows.push(vec![
            Cell::text((n + 1).to_string(), s.cell.with_align(Align::Center)),
            Cell::text(f.severity.clone(), s.cell.with_color(severity_color(&f.severity))),
            Cell::text(label, s.cell),
            Cell::text(f.finding.clone(), s.cell),
            Cell::text(f.action.clone(), s.cell),
        ]);
        if f.severity == SEV_URGENT {
            t.row_bg(n + 1, URGENT_BG);
        }
    }
    t
}

fn results_table(d: &ReportDraft, masters: &Masters, s: &Styles, content_w: f32) -> Table {
    let fixed = (20.0 + 38.0 + 20.0 + 22.0 + 28.0) * MM;
    let mut t = Table::new(vec![20.0 * MM, 38.0 * MM, 20.0 * MM, 22.0 * MM, 28.0 * MM, content_w - fixed]);
    t.pad = [6.0, 6.0, 3.0, 3.0];
    t.grid = Some((0.4, LINE));
    t.valign_middle = true;
    t.header_rows = 1;
    t.rows.push(
        ["項目コード", "点検項目", "結果", "測定値", "管理値", "備考"].iter().map(|h| Cell::text(*h, s.cellhead).bg(BRAND)).collect(),
    );
    for spec in masters.checklist_for(&d.equipment.category) {
        let item = d.items.iter().find(|i| i.item_code == spec.code);
        let measured = match item.and_then(|i| i.measured) {
            Some(m) => format!("{}{}", fmt_num(Some(m)), spec.unit),
            None => String::new(),
        };
        // 結果が「良」でも管理値を外れていれば赤で見せる。見落としを拾うのが目的。
        let is_out = item.is_some_and(|i| spec.out_of_range(i.measured));
        t.rows.push(vec![
            Cell::text(spec.code.clone(), s.cell),
            Cell::text(spec.name.clone(), s.cell),
            Cell::text(item.map(|i| i.result.clone()).unwrap_or_else(|| "（未入力）".into()), s.cell),
            Cell::text(measured, if is_out { s.cell.with_color(URGENT) } else { s.cell }),
            Cell::text(spec.limits_label(), s.cell),
            Cell::text(item.map(|i| i.note.clone()).unwrap_or_default(), s.cell),
        ]);
        let row = t.rows.len() - 1;
        if item.is_none() && spec.required {
            t.row_bg(row, WARN_BG);
        } else if is_out {
            t.row_bg(row, URGENT_BG);
        }
    }
    t
}

fn photo_flows(d: &ReportDraft, doc: &mut Document, s: &Styles, content_w: f32) -> Vec<Flow> {
    let cell_w = (content_w - 6.0 * MM) / 2.0;
    let box_h = cell_w * 0.62;
    let mut cells: Vec<(Cell, Cell)> = Vec::new();
    for photo in &d.photos {
        let path = Path::new(&photo.file_path);
        let Some(img) = PdfImage::load(path) else { continue };
        // 枠に収まるよう縦横比を保って縮める
        let scale = (cell_w / img.width as f32).min(box_h / img.height as f32);
        let (w, h) = (img.width as f32 * scale, img.height as f32 * scale);
        doc.images.push(img);
        let mut label = if photo.caption.is_empty() {
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        } else {
            photo.caption.clone()
        };
        if !photo.item_code.is_empty() {
            label = format!("{}　{label}", photo.item_code);
        }
        cells.push((Cell::image(doc.images.len() - 1, w, h), Cell::text(label, s.caption)));
    }
    if cells.is_empty() {
        return Vec::new();
    }
    let mut t = Table::new(vec![cell_w, cell_w]);
    t.pad = [0.0, 6.0, 3.0, 6.0];
    let mut iter = cells.into_iter();
    while let Some((img1, cap1)) = iter.next() {
        let (img2, cap2) = iter.next().unwrap_or((Cell::empty(), Cell::empty()));
        t.rows.push(vec![img1, img2]);
        t.rows.push(vec![cap1, cap2]);
    }
    vec![Flow::Para("現場写真".into(), s.h2), Flow::Spacer(3.0 * MM), Flow::Table(t)]
}

/// 報告書 PDF のバイト列を作る。確定前は透かし入り。
pub fn render(d: &ReportDraft, masters: &Masters) -> Vec<u8> {
    let s = styles();
    let is_draft = d.is_draft();
    let company = &d.company;
    let author = if company.name.is_empty() { APP_NAME } else { &company.name };
    let doc = Document::new(&format!("設備点検報告書 {}", d.inspection.code), author);

    let decorate = move |page: &mut crate::pdf::Page, number: usize| {
        if is_draft {
            page.watermark(WATERMARK, 54.0, Color(0.70, 0.13, 0.12), "GSW", 34.0);
        }
        let label = format!("- {number} -");
        let x = PAGE_W - MARGIN - text_width(&label, 7.5);
        page.text(x, MARGIN / 2.0, 7.5, PAGE_NO, &label);
    };
    let mut lay = Layout::new(doc, MARGIN, decorate);
    let w = lay.content_width();

    // 見出し
    lay.add(Flow::Para("設 備 点 検 報 告 書".into(), s.title));
    lay.add(Flow::Spacer(6.0 * MM));

    let mut head = Table::new(vec![w * 0.52, w * 0.48]);
    head.rows.push(vec![
        Cell::text(
            format!(
                "{} 御中\n{}",
                d.customer.as_ref().map(|c| c.name.as_str()).unwrap_or(""),
                d.site.as_ref().map(|c| c.name.as_str()).unwrap_or("")
            ),
            s.body.sized(11.0, 18.0),
        ),
        Cell::text(
            format!(
                "{}\n{} {}\nTEL {}　担当 {}",
                company.name, company.postal_code, company.address, company.phone, company.person
            ),
            s.right,
        ),
    ]);
    lay.add(Flow::Table(head));
    lay.add(Flow::Spacer(5.0 * MM));

    if is_draft {
        let mut banner = Table::new(vec![w]);
        banner.pad = [8.0, 6.0, 5.0, 5.0];
        banner.boxed = Some((0.6, URGENT));
        banner.rows.push(vec![
            Cell::text(
                "この報告書は確認前のドラフトです。責任者の確認・確定後に正式版を発行してください。",
                s.small.with_color(URGENT),
            )
            .bg(URGENT_BG),
        ]);
        lay.add(Flow::Table(banner));
        lay.add(Flow::Spacer(4.0 * MM));
    }

    // 本文
    for block in d.body.split("\n\n") {
        lay.add(Flow::Para(block.to_string(), s.body));
        lay.add(Flow::Spacer(3.0 * MM));
    }
    lay.add(Flow::Spacer(2.0 * MM));

    // 設備情報
    lay.add(Flow::KeepTogether(vec![
        Flow::Para("点検設備".into(), s.h2),
        Flow::Spacer(2.0 * MM),
        Flow::Table(info_table(d, &s, w)),
    ]));
    lay.add(Flow::Spacer(6.0 * MM));

    // 指摘事項
    lay.add(Flow::Para("指摘事項".into(), s.h2));
    lay.add(Flow::Spacer(2.0 * MM));
    if d.findings.is_empty() {
        lay.add(Flow::Para("特記すべき指摘事項はありません。".into(), s.body));
    } else {
        lay.add(Flow::Table(findings_table(d, masters, &s, w)));
        let total = d.estimate_total();
        if total > 0 {
            lay.add(Flow::Spacer(2.0 * MM));
            lay.add(Flow::Para(
                format!(
                    "※ 上記のうち修理・清掃のお見積り対象は概算 {} 円（税別）です。正式なお見積りは別途ご提出いたします。",
                    fmt_yen(total)
                ),
                s.small,
            ));
        }
    }
    lay.add(Flow::Spacer(6.0 * MM));

    // 不足項目（ドラフトのときだけ、社内確認用に出す）
    if is_draft && !d.missing.is_empty() {
        let mut t = Table::new(vec![30.0 * MM, w - 30.0 * MM]);
        t.pad = [6.0, 6.0, 4.0, 4.0];
        t.grid = Some((0.4, LINE));
        t.header_rows = 1;
        t.rows.push(vec![Cell::text("項目コード", s.cellhead).bg(REPAIR), Cell::text("点検項目", s.cellhead).bg(REPAIR)]);
        for m in &d.missing {
            t.rows.push(vec![
                Cell::text(m.item_code.clone(), s.cell).bg(WARN_BG),
                Cell::text(m.item_name.clone(), s.cell).bg(WARN_BG),
            ]);
        }
        lay.add(Flow::KeepTogether(vec![
            Flow::Para("未入力の必須項目（社内確認用）".into(), s.h2),
            Flow::Spacer(2.0 * MM),
            Flow::Table(t),
        ]));
        lay.add(Flow::Spacer(6.0 * MM));
    }

    // 点検結果一覧
    lay.add(Flow::Para("点検結果一覧".into(), s.h2));
    lay.add(Flow::Spacer(2.0 * MM));
    lay.add(Flow::Table(results_table(d, masters, &s, w)));
    lay.add(Flow::Spacer(6.0 * MM));

    if !d.inspection.site_memo.is_empty() {
        lay.add(Flow::KeepTogether(vec![
            Flow::Para("現場メモ".into(), s.h2),
            Flow::Spacer(2.0 * MM),
            Flow::Para(d.inspection.site_memo.clone(), s.body),
            Flow::Spacer(5.0 * MM),
        ]));
    }

    let photos = photo_flows(d, &mut lay.doc, &s, w);
    if !photos.is_empty() {
        for f in photos {
            lay.add(f);
        }
        lay.add(Flow::Spacer(5.0 * MM));
    }

    // 確認欄
    let blank = |v: &str| if v.is_empty() { "　".to_string() } else { v.to_string() };
    let mut sign = Table::new(vec![22.0 * MM, w / 2.0 - 22.0 * MM, 22.0 * MM, w / 2.0 - 22.0 * MM]);
    sign.pad = [6.0, 6.0, 6.0, 6.0];
    sign.grid = Some((0.4, LINE));
    sign.rows.push(vec![
        Cell::text("確認者", s.cell).bg(BRAND_LIGHT),
        Cell::text(blank(&d.inspection.confirmed_by), s.cell),
        Cell::text("確定日", s.cell).bg(BRAND_LIGHT),
        Cell::text(blank(&d.inspection.confirmed_at), s.cell),
    ]);
    lay.add(Flow::Table(sign));

    lay.finish().to_bytes()
}

/// 報告書 PDF を 1 本書き出す。
pub fn build_pdf(d: &ReportDraft, masters: &Masters, out_path: &Path) -> Result<()> {
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out_path, render(d, masters))?;
    Ok(())
}
