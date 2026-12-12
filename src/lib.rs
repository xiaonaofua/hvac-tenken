//! 点検報告アシスタント — 空調・冷凍冷蔵設備の保守点検向け現場報告ツール。
//!
//! 現場入力 → ルールと定型文による下書き → 責任者の確認・確定 → PDF/CSV 出力 → 見積候補。
//! データは PC 内の SQLite だけに置き、外部へ送信しない。

pub mod assets;
pub mod audio;
pub mod csvio;
pub mod db;
pub mod dec;
pub mod draft;
pub mod exporter;
pub mod masters;
pub mod model;
pub mod paths;
pub mod pdf;
pub mod report;
pub mod schedule;
pub mod seed;
pub mod selftest;
pub mod state;

use std::fmt;

pub const APP_NAME: &str = "点検報告アシスタント";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 画面にそのまま出せる日本語のエラー。
#[derive(Debug)]
pub struct Error(pub String);

impl Error {
    pub fn msg(text: impl Into<String>) -> Error {
        Error(text.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(e: String) -> Self {
        Error(e)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error(format!("データベースのエラー: {e}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error(format!("ファイルの読み書きに失敗しました: {e}"))
    }
}

pub type Result<T> = std::result::Result<T, Error>;
