//! exe に同梱するルール・デモデータ。
//!
//! exe 1本だけで起動してデモが動くようにするため、rules と demo を埋め込む。
//! exe の隣（または親）に rules / demo フォルダがあれば、そちらを優先する。
//! 顧客先で点検項目や定型文を書き換えて見せるときは、exe の隣に rules を置けばよい。

use std::fs;
use std::path::Path;

use crate::csvio::decode;

/// フォルダ内のファイル（名前と中身）。フォルダからでも同梱分からでも作れる。
#[derive(Clone, Debug, Default)]
pub struct FileSet {
    pub files: Vec<(String, Vec<u8>)>,
}

impl FileSet {
    pub fn from_dir(dir: &Path, what: &str) -> Result<FileSet, String> {
        if !dir.is_dir() {
            return Err(format!("{what}が見つかりません: {}", dir.display()));
        }
        let mut files = Vec::new();
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            files.push((name, bytes));
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(FileSet { files })
    }

    fn from_static(list: &[(&str, &[u8])]) -> FileSet {
        let mut files: Vec<(String, Vec<u8>)> = list.iter().map(|(n, b)| (n.to_string(), b.to_vec())).collect();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        FileSet { files }
    }

    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.files.iter().find(|(n, _)| n == name).map(|(_, b)| b.as_slice())
    }

    pub fn text(&self, name: &str, what: &str) -> Result<String, String> {
        let bytes = self.get(name).ok_or_else(|| format!("{what}がありません: {name}"))?;
        decode(bytes).map_err(|e| format!("{name}: {e}"))
    }

    /// 同梱のルール一式
    pub fn embedded_rules() -> FileSet {
        FileSet::from_static(&[
            ("checklist_aircon.csv", include_bytes!("../rules/checklist_aircon.csv")),
            ("checklist_refrigeration.csv", include_bytes!("../rules/checklist_refrigeration.csv")),
            ("finding_rules.csv", include_bytes!("../rules/finding_rules.csv")),
            ("inspection_cycle.csv", include_bytes!("../rules/inspection_cycle.csv")),
            ("report_template.txt", include_bytes!("../rules/report_template.txt")),
        ])
    }

    /// 同梱の架空データ（demo/seed）
    pub fn embedded_seed() -> FileSet {
        FileSet::from_static(&[
            ("00_company.csv", include_bytes!("../demo/seed/00_company.csv")),
            ("01_customers.csv", include_bytes!("../demo/seed/01_customers.csv")),
            ("02_sites.csv", include_bytes!("../demo/seed/02_sites.csv")),
            ("03_equipment.csv", include_bytes!("../demo/seed/03_equipment.csv")),
            ("04_inspections.csv", include_bytes!("../demo/seed/04_inspections.csv")),
            ("05_inspection_items.csv", include_bytes!("../demo/seed/05_inspection_items.csv")),
        ])
    }
}

/// 架空の現場写真（実写真は使わない）。デモ投入時に写真フォルダへ書き出す。
pub const DEMO_PHOTO_FILES: [(&str, &[u8]); 6] = [
    ("photo_I-001_condenser.png", include_bytes!("../demo/photos/photo_I-001_condenser.png")),
    ("photo_I-001_evaporator.png", include_bytes!("../demo/photos/photo_I-001_evaporator.png")),
    ("photo_I-002_condenser.png", include_bytes!("../demo/photos/photo_I-002_condenser.png")),
    ("photo_I-002_frost.png", include_bytes!("../demo/photos/photo_I-002_frost.png")),
    ("photo_I-002_leak.png", include_bytes!("../demo/photos/photo_I-002_leak.png")),
    ("photo_I-003_filter.png", include_bytes!("../demo/photos/photo_I-003_filter.png")),
];
