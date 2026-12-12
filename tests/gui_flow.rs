//! 画面の配線と業務フローのテスト（旧版 tests/test_gui_smoke.py の移植）。
//!
//! 「現場入力 → 不足が消える → 確定できる → 透かしが外れる」までを人手なしで通す。
//! 描画は main.rs だが、ボタンが呼ぶ処理はすべて AppState にあるので、ここで確かめる。

use chrono::NaiveDate;
use tenken::assets::FileSet;
use tenken::db::Store;
use tenken::masters::Masters;
use tenken::model::{DUE_OVERDUE, STATUS_FIXED, STATUS_REVIEW};
use tenken::state::{AppState, DueFilter};
use tenken::{draft, pdf, report, seed};

struct Ctx {
    app: AppState,
    dir: tempfile::TempDir,
}

fn setup() -> Ctx {
    let dir = tempfile::tempdir().unwrap();
    // 既存の業務データを触らないよう、テスト専用の DB を使う
    let store = Store::open(&dir.path().join("test.db")).unwrap();
    seed::load_seed(&store, &FileSet::embedded_seed(), Some(&dir.path().join("photos"))).unwrap();
    let masters = Masters::from_files(&FileSet::embedded_rules()).unwrap();
    let app = AppState::new(store, masters, NaiveDate::from_ymd_opt(2026, 9, 2).unwrap()).unwrap();
    Ctx { app, dir }
}

// ---- 起動直後 ---------------------------------------------------
#[test]
fn demo_data_loaded() {
    let c = setup();
    assert_eq!(c.app.ledger.len(), 3);
    assert_eq!(c.app.equipments.len(), 8);
    assert_eq!(c.app.inspections.len(), 3);
}

#[test]
fn schedule_table_filled() {
    let c = setup();
    assert_eq!(c.app.visible_schedule().len(), 14, "冷媒あり7台 × 簡易/定期");
}

#[test]
fn schedule_filter() {
    let mut c = setup();
    c.app.due_filter = DueFilter::Overdue;
    let rows = c.app.visible_schedule();
    assert!(rows.len() >= 2);
    assert!(rows.iter().all(|r| r.status == DUE_OVERDUE));
}

#[test]
fn ledger_tree_has_three_levels() {
    let c = setup();
    assert_eq!(c.app.ledger.len(), 3);
    let (_, sites) = &c.app.ledger[0];
    assert!(!sites.is_empty());
    assert!(!sites[0].1.is_empty());
}

#[test]
fn estimate_tab() {
    let c = setup();
    assert_eq!(c.app.estimate_count(), 6);
    assert_eq!(c.app.kpi.estimate_total, 271000);
}

#[test]
fn kpis() {
    let c = setup();
    assert_eq!(c.app.kpi.review, 1);
    assert_eq!(c.app.kpi.missing, 1);
    assert_eq!(c.app.kpi.estimate_total, 271000);
}

// ---- 報告書タブ -------------------------------------------------
#[test]
fn report_tab_for_complete_inspection() {
    let mut c = setup();
    c.app.select_report("I-002").unwrap();
    let d = c.app.report.as_ref().unwrap();
    assert_eq!(d.findings.len(), 5);
    assert_eq!(d.missing.len(), 0);
    assert!(c.app.can_confirm());
    assert!(c.app.report_body.contains("さくら食品"));
}

#[test]
fn report_tab_blocks_confirm_when_items_missing() {
    let mut c = setup();
    c.app.select_report("I-003").unwrap();
    assert_eq!(c.app.report.as_ref().unwrap().missing.len(), 2);
    assert!(!c.app.can_confirm());
    assert!(c.app.confirm_report().is_err(), "ボタンを経ずに呼んでも確定できない");
}

#[test]
fn confirmed_inspection_cannot_be_confirmed_again() {
    let mut c = setup();
    c.app.select_report("I-001").unwrap();
    assert!(!c.app.can_confirm());
    assert_eq!(c.app.report.as_ref().unwrap().inspection.status, STATUS_FIXED);
}

// ---- 現場入力 ---------------------------------------------------
#[test]
fn checklist_is_built_for_equipment_category() {
    let mut c = setup();
    c.app.select_inspection("I-001").unwrap();
    let f = c.app.field.as_ref().unwrap();
    assert_eq!(f.items.len(), 10);
    assert!(f.items.iter().any(|i| i.spec.code == "R-01"), "冷凍冷蔵のチェックリスト");
    c.app.select_inspection("I-003").unwrap();
    assert!(c.app.field.as_ref().unwrap().items.iter().any(|i| i.spec.code == "A-01"), "空調のチェックリスト");
}

#[test]
fn changing_equipment_switches_checklist() {
    let mut c = setup();
    c.app.select_inspection("I-001").unwrap();
    c.app.change_field_equipment("E-002").unwrap(); // 空調
    assert!(c.app.field.as_ref().unwrap().items.iter().all(|i| i.spec.code.starts_with("A-")));
}

#[test]
fn filling_missing_items_clears_the_alert() {
    // I-003 の未入力2件を現場入力で埋めると、確定できる状態になる。
    let mut c = setup();
    c.app.select_inspection("I-003").unwrap();
    let f = c.app.field.as_mut().unwrap();
    f.item_mut("A-05").unwrap().measured = "0.8".into();
    f.item_mut("A-05").unwrap().result = "良".into();
    f.item_mut("A-08").unwrap().result = "良".into();
    let code = c.app.save_inspection().unwrap();
    assert_eq!(code, "I-003");
    assert_eq!(c.app.report_code.as_deref(), Some("I-003"), "保存後は報告書タブでその点検を開く");
    assert_eq!(c.app.report.as_ref().unwrap().missing.len(), 0);
    assert!(c.app.can_confirm());
    assert_eq!(c.app.kpi.missing, 0);
}

#[test]
fn invalid_measurement_is_rejected() {
    let mut c = setup();
    c.app.select_inspection("I-003").unwrap();
    c.app.field.as_mut().unwrap().item_mut("A-05").unwrap().measured = "abc".into();
    let err = c.app.save_inspection().unwrap_err();
    assert!(err.0.contains("低圧圧力"), "{err}");
}

#[test]
fn photos_and_voice_memos_are_listed() {
    let mut c = setup();
    c.app.select_inspection("I-002").unwrap();
    let f = c.app.field.as_ref().unwrap();
    assert_eq!(f.photos.len(), 3);
    assert_eq!(f.voices.len(), 1);
}

#[test]
fn new_inspection_gets_next_number() {
    let mut c = setup();
    let code = c.app.new_inspection(Some("E-006")).unwrap();
    assert_eq!(code, "I-004");
    let f = c.app.field.as_ref().unwrap();
    assert_eq!(f.equipment_code, "E-006");
    assert_eq!(f.performed_on, "2026-09-02");
}

// ---- 確定フロー -------------------------------------------------
#[test]
fn confirm_flow_removes_watermark() {
    let mut c = setup();
    c.app.select_report("I-002").unwrap();
    assert_eq!(c.app.store.inspection("I-002").unwrap().unwrap().status, STATUS_REVIEW);
    assert!(c.app.confirm_question().unwrap().contains("うち緊急 1件"));

    c.app.confirm_report().unwrap();

    let confirmed = c.app.store.inspection("I-002").unwrap().unwrap();
    assert_eq!(confirmed.status, STATUS_FIXED);
    assert_eq!(confirmed.confirmed_by, "佐々木", "確認者が記録される");
    assert_eq!(confirmed.confirmed_at, "2026-09-02");
    assert!(!confirmed.report_body.is_empty(), "確定時の本文が保存される");

    let d = draft::build_report_draft(&c.app.store, &c.app.masters, "I-002", false).unwrap();
    let text = pdf::extract_text(&report::render(&d, &c.app.masters));
    assert!(!text.contains("確認前ドラフト"), "確定後は透かしが外れる");

    let path = c.app.export_pdf(c.dir.path()).unwrap();
    assert!(path.file_name().unwrap().to_string_lossy().ends_with("I-002_E-005.pdf"), "確定後はファイル名に _ドラフト が付かない");
}

#[test]
fn draft_pdf_file_name_marks_draft() {
    let mut c = setup();
    c.app.select_report("I-003").unwrap();
    let path = c.app.export_pdf(c.dir.path()).unwrap();
    assert_eq!(path.file_name().unwrap().to_string_lossy(), "点検報告書_I-003_E-007_ドラフト.pdf");
    assert!(path.exists());
}

#[test]
fn edited_body_is_kept() {
    let mut c = setup();
    c.app.select_report("I-001").unwrap();
    c.app.report_body = "責任者が書き直した本文です。".into();
    c.app.save_body().unwrap();

    c.app.select_report("I-002").unwrap();
    c.app.select_report("I-001").unwrap();
    assert!(c.app.report_body.contains("責任者が書き直した本文です。"));

    // 作り直すと定型文に戻る
    c.app.regenerate_body().unwrap();
    assert!(c.app.report_body.starts_with("平素より"));
}

#[test]
fn saving_equipment_recalculates_schedule() {
    let mut c = setup();
    c.app.select_equipment("E-006").unwrap();
    assert_eq!(c.app.equipment_form.as_ref().unwrap().name, "冷蔵機ユニット");

    let before = c.app.kpi.overdue;
    c.app.equipment_form.as_mut().unwrap().last_periodic_on = "2026-08-01".into(); // 期限超過を解消する
    c.app.save_equipment().unwrap();
    assert_ne!(c.app.kpi.overdue, before);
}

#[test]
fn equipment_form_validates_numbers() {
    let mut c = setup();
    c.app.select_equipment("E-006").unwrap();
    c.app.equipment_form.as_mut().unwrap().refrigerant_kg = "たくさん".into();
    assert!(c.app.save_equipment().unwrap_err().0.contains("冷媒量kg"));
}

#[test]
fn csv_export_writes_five_files() {
    let c = setup();
    let written = c.app.export_csv(&c.dir.path().join("out")).unwrap();
    assert_eq!(written.len(), 5);
}
