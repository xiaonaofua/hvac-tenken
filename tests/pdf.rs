//! PDF 出力のテスト（旧版 tests/test_pdf.py の移植）。
//!
//! 「確定していない報告書には透かしが入る」ことを機械的に確認する。
//! ここが崩れると、下書きがそのまま顧客に届く事故につながる。

use std::path::PathBuf;

use tenken::assets::FileSet;
use tenken::db::Store;
use tenken::masters::Masters;
use tenken::model::STATUS_FIXED;
use tenken::{draft, pdf, report, seed};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

struct Ctx {
    masters: Masters,
    store: Store,
    _photos: tempfile::TempDir,
}

fn setup() -> Ctx {
    let masters = Masters::load(&root().join("rules")).unwrap();
    let store = Store::memory().unwrap();
    let photos = tempfile::tempdir().unwrap();
    seed::load_seed(&store, &FileSet::embedded_seed(), Some(photos.path())).unwrap();
    Ctx { masters, store, _photos: photos }
}

fn build(c: &Ctx, code: &str) -> Vec<u8> {
    let d = draft::build_report_draft(&c.store, &c.masters, code, false).unwrap();
    report::render(&d, &c.masters)
}

fn text(c: &Ctx, code: &str) -> String {
    pdf::extract_text(&build(c, code)).replace('\n', "")
}

#[test]
fn pdf_is_created_for_every_inspection() {
    let c = setup();
    let dir = tempfile::tempdir().unwrap();
    for code in ["I-001", "I-002", "I-003"] {
        let d = draft::build_report_draft(&c.store, &c.masters, code, false).unwrap();
        let path = dir.path().join(format!("{code}.pdf"));
        report::build_pdf(&d, &c.masters, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 5000, "{code}: {} バイト", bytes.len());
        assert_eq!(&bytes[..4], b"%PDF", "{code}");
    }
}

#[test]
fn confirmed_report_has_no_watermark() {
    let c = setup();
    let d = draft::build_report_draft(&c.store, &c.masters, "I-001", false).unwrap();
    assert_eq!(d.inspection.status, STATUS_FIXED);
    let t = text(&c, "I-001");
    assert!(!t.contains("確認前ドラフト"));
    assert!(t.contains("株式会社みどりマート"));
}

#[test]
fn unconfirmed_report_has_watermark() {
    let c = setup();
    for code in ["I-002", "I-003"] {
        assert!(text(&c, code).contains("確認前ドラフト"), "{code}");
    }
}

#[test]
fn findings_and_amount_appear() {
    let c = setup();
    let t = text(&c, "I-002");
    assert!(t.contains("冷媒の漏えいを確認しました"));
    assert!(t.contains("193,000"), "見積候補の概算合計");
    assert!(t.contains("緊急"));
}

#[test]
fn missing_items_listed_only_while_draft() {
    let c = setup();
    let draft_text = text(&c, "I-003");
    assert!(draft_text.contains("未入力の必須項目"));
    assert!(draft_text.contains("低圧圧力"));
    assert!(draft_text.contains("ドレン排水状態"));
    assert!(!text(&c, "I-001").contains("未入力の必須項目"));
}

#[test]
fn photos_are_embedded() {
    let c = setup();
    let bytes = build(&c, "I-002");
    let images = bytes.windows(b"/Subtype /Image".len()).filter(|w| w == b"/Subtype /Image").count();
    assert_eq!(images, 3, "I-002 の現場写真 3 枚");
}

#[test]
fn every_page_of_a_draft_has_watermark() {
    // 本文が長くて複数ページになっても、すべてのページに透かしが入る
    let c = setup();
    let mut insp = c.store.inspection("I-002").unwrap().unwrap();
    insp.report_body = (0..80).map(|i| format!("{i}行目の本文です。")).collect::<Vec<_>>().join("\n");
    c.store.upsert_inspection(&insp).unwrap();
    let bytes = build(&c, "I-002");
    let t = pdf::extract_text(&bytes);
    let pages = t.matches("- ").filter(|_| true).count();
    let marks = t.matches("確認前ドラフト").count();
    assert!(marks >= 3, "透かし {marks} 個");
    assert!(t.contains("- 3 -"), "3ページ以上になる（{pages}）");
    // 透かしの数 = ページ数（バナーにも「確認前のドラフト」とあるが文字列が違う）
    let page_count = (1..20).take_while(|n| t.contains(&format!("- {n} -"))).count();
    assert_eq!(marks, page_count);
}

#[test]
fn selftest_passes_with_embedded_assets() {
    let dir = tempfile::tempdir().unwrap();
    let r = tenken::selftest::run(&FileSet::embedded_rules(), &FileSet::embedded_seed(), dir.path());
    assert!(r.ok, "{}", r.lines.join("\n"));
}
