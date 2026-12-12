//! 架空データの投入。
//!
//! demo/seed/*.csv を読んで SQLite に入れる。実在の会社・物件・設備は含まない。
//! ヒアリングやデモで「自分の会社のデータではない」と最初に言えるようにするための仕組み。

use std::fs;
use std::path::{Path, PathBuf};

use crate::assets::{DEMO_PHOTO_FILES, FileSet};
use crate::csvio::parse;
use crate::db::Store;
use crate::dec::Dec;
use crate::model::{Company, Customer, Equipment, Inspection, InspectionItem, Photo, Site, VoiceMemo, parse_date};
use crate::{Error, Result};

pub const SEED_COMPANY: &str = "00_company.csv";
pub const SEED_CUSTOMERS: &str = "01_customers.csv";
pub const SEED_SITES: &str = "02_sites.csv";
pub const SEED_EQUIPMENT: &str = "03_equipment.csv";
pub const SEED_INSPECTIONS: &str = "04_inspections.csv";
pub const SEED_ITEMS: &str = "05_inspection_items.csv";

/// (点検番号, 項目コード, 説明, ファイル名)
pub const DEMO_PHOTOS: [(&str, &str, &str, &str); 6] = [
    ("I-001", "R-08", "凝縮器フィンの汚れ", "photo_I-001_condenser.png"),
    ("I-001", "R-07", "蒸発器の薄い霜", "photo_I-001_evaporator.png"),
    ("I-002", "R-06", "ガス検知器の反応", "photo_I-002_leak.png"),
    ("I-002", "R-08", "凝縮器の堆積物", "photo_I-002_condenser.png"),
    ("I-002", "R-07", "蒸発器の氷結", "photo_I-002_frost.png"),
    ("I-003", "A-09", "フィルタの汚れ", "photo_I-003_filter.png"),
];

pub const DEMO_VOICE: [(&str, &str); 3] =
    [("I-001", "voice_I-001.txt"), ("I-002", "voice_I-002.txt"), ("I-003", "voice_I-003.txt")];

fn cell(row: &[String], i: usize) -> String {
    row.get(i).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn rows(files: &FileSet, name: &str) -> Result<Vec<Vec<String>>> {
    let text = files.text(name, "架空データ")?;
    Ok(parse(&text).into_iter().skip(1).filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect())
}

fn dec_or_err(text: &str, what: &str) -> Result<Dec> {
    Dec::parse(text).ok_or_else(|| Error::msg(format!("{what} が数値ではありません: {text}")))
}

/// 架空の現場写真を書き出す。すでにあるものは作り直さない。
pub fn make_placeholder_photos(photo_dir: &Path) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(photo_dir)?;
    let mut out = Vec::new();
    for (name, bytes) in DEMO_PHOTO_FILES {
        let path = photo_dir.join(name);
        if !path.exists() {
            fs::write(&path, bytes)?;
        }
        out.push(path);
    }
    Ok(out)
}

/// 録音ファイルの代わりのプレースホルダ。
///
/// 実機では .wav を置くが、デモ用データにバイナリを持たせないため
/// 「ここに録音が入る」ことを示すテキストにしている。
pub fn make_placeholder_voice(voice_dir: &Path) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(voice_dir)?;
    let mut out = Vec::new();
    for (code, name) in DEMO_VOICE {
        let path = voice_dir.join(name);
        if !path.exists() {
            fs::write(
                &path,
                format!("{code} の音声メモのプレースホルダです。\n実際の運用ではここに現場で録音した .wav が入ります。\n"),
            )?;
        }
        out.push(path);
    }
    Ok(out)
}

/// 架空データをまとめて投入する。既存データは上書きする。
pub fn load_seed(store: &Store, files: &FileSet, photo_dir: Option<&Path>) -> Result<()> {
    let mut company = Company::default();
    for row in rows(files, SEED_COMPANY)? {
        company.set(&cell(&row, 0), cell(&row, 1));
    }
    store.save_company(&company)?;

    for row in rows(files, SEED_CUSTOMERS)? {
        store.upsert_customer(&Customer {
            code: cell(&row, 0),
            name: cell(&row, 1),
            contact_person: cell(&row, 2),
            phone: cell(&row, 3),
            address: cell(&row, 4),
            note: cell(&row, 5),
        })?;
    }

    for row in rows(files, SEED_SITES)? {
        store.upsert_site(&Site {
            code: cell(&row, 0),
            customer_code: cell(&row, 1),
            name: cell(&row, 2),
            address: cell(&row, 3),
            note: cell(&row, 4),
        })?;
    }

    for row in rows(files, SEED_EQUIPMENT)? {
        let kg = cell(&row, 9);
        let cycle = cell(&row, 11);
        store.upsert_equipment(&Equipment {
            code: cell(&row, 0),
            site_code: cell(&row, 1),
            name: cell(&row, 2),
            category: cell(&row, 3),
            location: cell(&row, 4),
            maker: cell(&row, 5),
            model: cell(&row, 6),
            serial: cell(&row, 7),
            refrigerant: cell(&row, 8),
            refrigerant_kg: if kg.is_empty() { Dec::ZERO } else { dec_or_err(&kg, "冷媒量kg")? },
            installed_on: parse_date(&cell(&row, 10)),
            cycle_months: if cycle.is_empty() { 12 } else { dec_or_err(&cycle, "点検周期月")?.trunc() },
            last_simple_on: parse_date(&cell(&row, 12)),
            last_periodic_on: parse_date(&cell(&row, 13)),
            note: cell(&row, 14),
        })?;
    }

    for row in rows(files, SEED_INSPECTIONS)? {
        store.upsert_inspection(&Inspection {
            code: cell(&row, 0),
            equipment_code: cell(&row, 1),
            kind: cell(&row, 2),
            performed_on: parse_date(&cell(&row, 3)),
            technician: cell(&row, 4),
            status: cell(&row, 5),
            site_memo: cell(&row, 6),
            voice_transcript: cell(&row, 7),
            ..Inspection::default()
        })?;
    }

    for row in rows(files, SEED_ITEMS)? {
        let measured = cell(&row, 3);
        store.upsert_item(&InspectionItem {
            inspection_code: cell(&row, 0),
            item_code: cell(&row, 1),
            result: cell(&row, 2),
            measured: if measured.is_empty() { None } else { Some(dec_or_err(&measured, "測定値")?) },
            note: cell(&row, 4),
        })?;
    }

    if let Some(dir) = photo_dir {
        attach_media(store, dir)?;
    }
    Ok(())
}

fn attach_media(store: &Store, photo_dir: &Path) -> Result<()> {
    make_placeholder_photos(photo_dir)?;
    make_placeholder_voice(photo_dir)?;

    for (code, item_code, caption, name) in DEMO_PHOTOS {
        let path = photo_dir.join(name);
        let path_str = path.display().to_string();
        if !path.exists() || store.photos(code)?.iter().any(|p| p.file_path == path_str) {
            continue;
        }
        store.add_photo(&Photo {
            inspection_code: code.into(),
            file_path: path_str,
            caption: caption.into(),
            item_code: item_code.into(),
        })?;
    }

    for (code, name) in DEMO_VOICE {
        let path = photo_dir.join(name);
        let path_str = path.display().to_string();
        if !path.exists() || store.voice_memos(code)?.iter().any(|v| v.file_path == path_str) {
            continue;
        }
        let transcript = store.inspection(code)?.map(|i| i.voice_transcript).unwrap_or_default();
        store.add_voice_memo(&VoiceMemo { inspection_code: code.into(), file_path: path_str, transcript })?;
    }
    Ok(())
}
