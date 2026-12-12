//! demo/expected/ との対拍テスト（旧版 tests/test_expected.py の移植）。
//!
//! これが通ることを「正しく動いている」の定義とする。
//! 期待値は架空データから手計算で作ってあり、実装とは独立している。

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use tenken::assets::FileSet;
use tenken::csvio::{read_csv_rows, read_text};
use tenken::db::Store;
use tenken::masters::Masters;
use tenken::schedule::build_schedule;
use tenken::{draft, exporter, seed};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 2).unwrap()
}

fn setup() -> (Masters, Store, tempfile::TempDir) {
    let masters = Masters::load(&root().join("rules")).unwrap();
    let store = Store::memory().unwrap();
    let photos = tempfile::tempdir().unwrap();
    let files = FileSet::from_dir(&root().join("demo").join("seed"), "demo").unwrap();
    seed::load_seed(&store, &files, Some(photos.path())).unwrap();
    (masters, store, photos)
}

fn strip_rows(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    rows.into_iter()
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .map(|r| r.into_iter().map(|c| c.trim().to_string()).collect())
        .collect()
}

fn expected_csv(name: &str) -> Vec<Vec<String>> {
    strip_rows(read_csv_rows(&root().join("demo/expected").join(name)).unwrap())
}

fn expected_text(name: &str) -> String {
    read_text(&root().join("demo/expected").join(name)).unwrap().replace("\r\n", "\n").trim().to_string()
}

fn with_header(header: &[&str], rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let mut out = vec![header.iter().map(|s| s.to_string()).collect::<Vec<_>>()];
    out.extend(rows);
    out
}

fn assert_rows(actual: &[Vec<String>], expected: &[Vec<String>], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}の件数");
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(a, e, "{what} {i} 行目");
    }
}

// ---- 台帳が入ったか --------------------------------------------
#[test]
fn seed_loaded() {
    let (_, store, _t) = setup();
    assert_eq!(store.customers().unwrap().len(), 3, "顧客");
    assert_eq!(store.sites(None).unwrap().len(), 4, "物件");
    assert_eq!(store.equipments(None).unwrap().len(), 8, "設備");
    assert_eq!(store.inspections().unwrap().len(), 3, "点検");
    assert_eq!(store.get_company().unwrap().name, "株式会社たまリフリジ設備");
}

#[test]
fn embedded_assets_match_files() {
    // exe に同梱した分とフォルダの中身が同じこと（同梱漏れ・古い同梱を防ぐ）
    let m1 = Masters::load(&root().join("rules")).unwrap();
    let m2 = Masters::from_files(&FileSet::embedded_rules()).unwrap();
    assert_eq!(format!("{m1:?}"), format!("{m2:?}"));
    let dir = FileSet::from_dir(&root().join("demo/seed"), "demo").unwrap();
    assert_eq!(dir.files, FileSet::embedded_seed().files);
}

// ---- 指摘事項 ---------------------------------------------------
#[test]
fn findings_match() {
    let (m, s, _t) = setup();
    let actual = with_header(&exporter::FINDINGS_HEADER, exporter::findings_rows(&draft::all_findings(&s, &m).unwrap()));
    assert_rows(&actual, &expected_csv("expected_findings.csv"), "指摘事項");
}

#[test]
fn finding_counts_by_severity() {
    let (m, s, _t) = setup();
    let findings = draft::all_findings(&s, &m).unwrap();
    let count = |sev: &str| findings.iter().filter(|f| f.severity == sev).count();
    assert_eq!((count("緊急"), count("要修理"), count("経過観察")), (1, 7, 3));
    assert_eq!(findings.len(), 11);
}

#[test]
fn out_of_range_is_caught_even_when_result_is_ok() {
    // 技術者が「良」と付けていても、管理値を外れていれば拾う。
    let (m, s, _t) = setup();
    let findings: Vec<_> = draft::all_findings(&s, &m)
        .unwrap()
        .into_iter()
        .filter(|f| f.inspection_code == "I-002" && (f.item_code == "R-03" || f.item_code == "R-04"))
        .collect();
    assert_eq!(findings.len(), 2);
    let items = s.items("I-002").unwrap();
    for code in ["R-03", "R-04"] {
        assert_eq!(items.iter().find(|i| i.item_code == code).unwrap().result, "良");
    }
}

// ---- 必須項目の不足 ---------------------------------------------
#[test]
fn missing_items_match() {
    let (m, s, _t) = setup();
    let actual = with_header(&exporter::MISSING_HEADER, exporter::missing_rows(&draft::all_missing(&s, &m).unwrap()));
    assert_eq!(actual, expected_csv("expected_missing_items.csv"));
}

#[test]
fn only_i003_is_blocked() {
    let (m, s, _t) = setup();
    let ready: Vec<bool> = ["I-001", "I-002", "I-003"]
        .iter()
        .map(|c| draft::build_report_draft(&s, &m, c, false).unwrap().is_ready())
        .collect();
    assert_eq!(ready, vec![true, true, false]);
}

// ---- 点検期限 ---------------------------------------------------
#[test]
fn schedule_matches() {
    let (m, s, _t) = setup();
    let rows = build_schedule(&s, &m, today()).unwrap();
    let actual = with_header(&exporter::SCHEDULE_HEADER, exporter::schedule_rows(&rows));
    assert_rows(&actual, &expected_csv("expected_schedule_2026-09-02.csv"), "期限一覧");
}

#[test]
fn equipment_without_refrigerant_is_excluded() {
    // 冷媒を使わない機器（E-008）はフロン法の点検対象に出さない。
    let (m, s, _t) = setup();
    let rows = build_schedule(&s, &m, today()).unwrap();
    assert!(rows.iter().all(|r| r.equipment_code != "E-008"));
}

#[test]
fn app_inspection_overrides_master_last_date() {
    // アプリで入れた点検が、マスタの前回実施日より新しければそちらを使う。
    let (m, s, _t) = setup();
    let rows = build_schedule(&s, &m, today()).unwrap();
    let row = rows.iter().find(|r| r.equipment_code == "E-001" && r.kind == "定期点検").unwrap();
    assert_eq!(row.last_on, NaiveDate::from_ymd_opt(2026, 8, 20), "I-001 の実施日");
    assert_eq!(row.due_on, NaiveDate::from_ymd_opt(2027, 8, 20).unwrap());
}

// ---- 見積候補 ---------------------------------------------------
#[test]
fn estimate_candidates_match() {
    let (m, s, _t) = setup();
    let actual = with_header(&exporter::ESTIMATE_HEADER, exporter::estimate_rows(&draft::estimate_candidates(&s, &m).unwrap()));
    assert_rows(&actual, &expected_csv("expected_estimate_candidates.csv"), "見積候補");
}

#[test]
fn estimate_total() {
    let (m, s, _t) = setup();
    let c = draft::estimate_candidates(&s, &m).unwrap();
    assert_eq!(c.len(), 6);
    assert_eq!(c.iter().map(|c| c.estimated_cost).sum::<i64>(), 271000);
}

// ---- 報告書本文 -------------------------------------------------
#[test]
fn report_body_without_urgent() {
    let (m, s, _t) = setup();
    let d = draft::build_report_draft(&s, &m, "I-001", false).unwrap();
    assert_eq!(d.body.trim(), expected_text("expected_report_I-001.txt"));
}

#[test]
fn report_body_with_urgent() {
    let (m, s, _t) = setup();
    let d = draft::build_report_draft(&s, &m, "I-002", false).unwrap();
    assert_eq!(d.body.trim(), expected_text("expected_report_I-002.txt"));
    assert_eq!(d.urgent_count(), 1);
}

// ---- 書き出した CSV を読み直して比較 ----------------------------
#[test]
fn written_csv_matches_expected() {
    let (m, s, _t) = setup();
    let out = tempfile::tempdir().unwrap();
    let written = exporter::export_all(&s, &m, out.path(), today()).unwrap();
    let pairs = [
        ("findings.csv", "expected_findings.csv"),
        ("missing_items.csv", "expected_missing_items.csv"),
        ("schedule.csv", "expected_schedule_2026-09-02.csv"),
        ("estimate_candidates.csv", "expected_estimate_candidates.csv"),
    ];
    for (actual_name, expected_name) in pairs {
        let path: &Path = written.iter().find(|p| p.file_name().unwrap() == actual_name).expect(actual_name);
        let actual = strip_rows(read_csv_rows(path).unwrap());
        assert_eq!(actual, expected_csv(expected_name), "{actual_name}");
    }
}
