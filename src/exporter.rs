//! CSV 出力。
//!
//! 既存の運用（Excel・会計・見積ソフト）へ渡すための出口。連携はせず、CSV で手渡しする。

use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use crate::Result;
use crate::csvio::write_csv;
use crate::db::Store;
use crate::draft::{all_findings, all_missing, estimate_candidates};
use crate::masters::Masters;
use crate::model::{EstimateCandidate, Finding, MissingItem, ScheduleRow, fmt_date_iso};
use crate::schedule::build_schedule;

pub const FINDINGS_HEADER: [&str; 7] = ["点検番号", "項目コード", "重要度", "所見", "推奨対応", "見積候補", "概算金額"];
pub const MISSING_HEADER: [&str; 3] = ["点検番号", "項目コード", "項目名"];
pub const SCHEDULE_HEADER: [&str; 9] =
    ["期日", "設備コード", "設備名", "物件名", "顧客名", "点検種別", "最終実施日", "残日数", "状態"];
pub const ESTIMATE_HEADER: [&str; 10] =
    ["重要度", "点検番号", "顧客名", "物件名", "設備コード", "設備名", "項目コード", "所見", "推奨対応", "概算金額"];
pub const INSPECTION_HEADER: [&str; 11] = [
    "点検番号", "設備コード", "設備名", "物件名", "顧客名", "点検種別", "実施日", "技術者", "状態", "指摘件数", "不足項目数",
];

pub fn findings_rows(findings: &[Finding]) -> Vec<Vec<String>> {
    findings.iter().map(Finding::as_row).collect()
}

pub fn missing_rows(missing: &[MissingItem]) -> Vec<Vec<String>> {
    missing.iter().map(MissingItem::as_row).collect()
}

pub fn schedule_rows(rows: &[ScheduleRow]) -> Vec<Vec<String>> {
    rows.iter().map(ScheduleRow::as_row).collect()
}

pub fn estimate_rows(candidates: &[EstimateCandidate]) -> Vec<Vec<String>> {
    candidates.iter().map(EstimateCandidate::as_row).collect()
}

pub fn inspection_rows(store: &Store, masters: &Masters) -> Result<Vec<Vec<String>>> {
    let sites = store.sites(None)?;
    let customers = store.customers()?;
    let findings = all_findings(store, masters)?;
    let missing = all_missing(store, masters)?;

    let mut rows = Vec::new();
    for inspection in store.inspections()? {
        let equipment = store.equipment(&inspection.equipment_code)?;
        let site = equipment.as_ref().and_then(|e| sites.iter().find(|s| s.code == e.site_code));
        let customer = site.and_then(|s| customers.iter().find(|c| c.code == s.customer_code));
        rows.push(vec![
            inspection.code.clone(),
            inspection.equipment_code.clone(),
            equipment.as_ref().map(|e| e.name.clone()).unwrap_or_default(),
            site.map(|s| s.name.clone()).unwrap_or_default(),
            customer.map(|c| c.name.clone()).unwrap_or_default(),
            inspection.kind.clone(),
            fmt_date_iso(inspection.performed_on),
            inspection.technician.clone(),
            inspection.status.clone(),
            findings.iter().filter(|f| f.inspection_code == inspection.code).count().to_string(),
            missing.iter().filter(|m| m.inspection_code == inspection.code).count().to_string(),
        ]);
    }
    Ok(rows)
}

/// 画面で見えているものを、まとめて CSV に出す。
pub fn export_all(store: &Store, masters: &Masters, out_dir: &Path, today: NaiveDate) -> Result<Vec<PathBuf>> {
    let schedule = build_schedule(store, masters, today)?;
    type Output<'a> = (&'a str, &'a [&'a str], Vec<Vec<String>>);
    let outputs: Vec<Output> = vec![
        ("findings.csv", &FINDINGS_HEADER, findings_rows(&all_findings(store, masters)?)),
        ("missing_items.csv", &MISSING_HEADER, missing_rows(&all_missing(store, masters)?)),
        ("schedule.csv", &SCHEDULE_HEADER, schedule_rows(&schedule)),
        ("estimate_candidates.csv", &ESTIMATE_HEADER, estimate_rows(&estimate_candidates(store, masters)?)),
        ("inspections.csv", &INSPECTION_HEADER, inspection_rows(store, masters)?),
    ];
    let mut written = Vec::new();
    for (name, header, rows) in outputs {
        let path = out_dir.join(name);
        write_csv(&path, header, &rows)?;
        written.push(path);
    }
    Ok(written)
}
