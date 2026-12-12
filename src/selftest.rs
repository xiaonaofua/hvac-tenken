//! 自己診断（配布先での動作確認用）。
//!
//! 同梱の架空データを一時的なメモリ上の DB に入れ、旧版と同じ期待値と比べる。
//! 業務データ（data\tenken.db）には一切触れない。

use std::path::Path;

use chrono::NaiveDate;

use crate::assets::FileSet;
use crate::db::Store;
use crate::masters::Masters;
use crate::model::fmt_yen;
use crate::schedule::build_schedule;
use crate::{Result, draft, pdf, report, seed};

pub struct SelfTest {
    pub ok: bool,
    pub lines: Vec<String>,
}

const EXPECTED: [(&str, i64); 8] = [
    ("設備台数", 8),
    ("点検件数", 3),
    ("指摘件数", 11),
    ("未入力の必須項目", 2),
    ("見積候補", 6),
    ("見積概算合計", 271000),
    ("期限一覧の行数", 14),
    ("PDF出力", 1),
];

fn measure(rules: &FileSet, seed_files: &FileSet, work_dir: &Path) -> Result<Vec<i64>> {
    let masters = Masters::from_files(rules)?;
    let store = Store::memory()?;
    seed::load_seed(&store, seed_files, Some(&work_dir.join("photos")))?;
    let candidates = draft::estimate_candidates(&store, &masters)?;
    let today = NaiveDate::from_ymd_opt(2026, 9, 2).expect("固定の日付");

    let d = draft::build_report_draft(&store, &masters, "I-002", false)?;
    let bytes = report::render(&d, &masters);
    let pdf_path = work_dir.join("点検報告アシスタント_自己診断.pdf");
    std::fs::write(&pdf_path, &bytes)?;
    let text = pdf::extract_text(&bytes).replace('\n', "");
    let pdf_ok = bytes.len() > 5000 && text.contains(report::WATERMARK) && text.contains("冷媒の漏えいを確認しました");

    Ok(vec![
        store.equipments(None)?.len() as i64,
        store.inspections()?.len() as i64,
        draft::all_findings(&store, &masters)?.len() as i64,
        draft::all_missing(&store, &masters)?.len() as i64,
        candidates.len() as i64,
        candidates.iter().map(|c| c.estimated_cost).sum(),
        build_schedule(&store, &masters, today)?.len() as i64,
        pdf_ok as i64,
    ])
}

/// rules・demo は渡されたもの（exe の隣のフォルダ、無ければ同梱分）を使う。
pub fn run(rules: &FileSet, seed_files: &FileSet, work_dir: &Path) -> SelfTest {
    match measure(rules, seed_files, work_dir) {
        Ok(actual) => {
            let mut ok = true;
            let lines = EXPECTED
                .iter()
                .zip(&actual)
                .map(|((name, want), got)| {
                    let hit = want == got;
                    ok &= hit;
                    format!("{} {name}: {}（期待 {}）", if hit { "○" } else { "×" }, fmt_yen(*got), fmt_yen(*want))
                })
                .collect();
            SelfTest { ok, lines }
        }
        Err(e) => SelfTest { ok: false, lines: vec![format!("× 失敗しました: {e}")] },
    }
}
