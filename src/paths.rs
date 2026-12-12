//! フォルダの場所。
//!
//! rules / demo は exe の隣 → 親 → さらに上（開発中の target\release から見たリポジトリ）
//! の順に探し、無ければ exe に同梱した分を使う。データは exe の隣の data フォルダに置く。

use std::path::{Path, PathBuf};

use crate::Result;
use crate::assets::FileSet;
use crate::masters::Masters;

pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// exe の隣から 3 階層上まで探す。
pub fn find_dir(name: &str) -> Option<PathBuf> {
    let mut base = Some(app_dir());
    for _ in 0..4 {
        let dir = base?;
        let candidate = dir.join(name);
        if candidate.is_dir() {
            return Some(candidate);
        }
        base = dir.parent().map(Path::to_path_buf);
    }
    None
}

pub fn data_dir() -> PathBuf {
    app_dir().join("data")
}

pub fn db_path() -> PathBuf {
    data_dir().join("tenken.db")
}

pub fn media_dir() -> PathBuf {
    data_dir().join("media")
}

/// どこから読んだか（画面の表示用）
pub enum Source {
    Folder(PathBuf),
    Embedded,
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Folder(p) => write!(f, "{}", p.display()),
            Source::Embedded => f.write_str("exe 同梱"),
        }
    }
}

pub fn rule_files(explicit: Option<&Path>) -> Result<(FileSet, Source)> {
    if let Some(dir) = explicit {
        return Ok((FileSet::from_dir(dir, "ルールフォルダ")?, Source::Folder(dir.to_path_buf())));
    }
    match find_dir("rules") {
        Some(dir) => Ok((FileSet::from_dir(&dir, "ルールフォルダ")?, Source::Folder(dir))),
        None => Ok((FileSet::embedded_rules(), Source::Embedded)),
    }
}

pub fn load_masters(explicit: Option<&Path>) -> Result<(Masters, Source)> {
    let (files, source) = rule_files(explicit)?;
    Ok((Masters::from_files(&files)?, source))
}

/// 架空データと、デモ写真の置き場所。
pub fn demo_files() -> Result<(FileSet, PathBuf, Source)> {
    if let Some(dir) = find_dir("demo") {
        let seed = dir.join("seed");
        if seed.is_dir() {
            return Ok((FileSet::from_dir(&seed, "demo フォルダ")?, dir.join("photos"), Source::Folder(dir)));
        }
    }
    Ok((FileSet::embedded_seed(), data_dir().join("demo_photos"), Source::Embedded))
}
