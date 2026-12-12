//! CSV の読み書き。
//!
//! 読み: UTF-8（BOM あり・なし）と Shift_JIS（cp932）を自動判定する。Excel で保存し直した
//! マスタが cp932 になっていても、そのまま読めるようにするため。
//! 書き: UTF-8 BOM 付き・CRLF。Excel でそのまま開ける形（旧版と同じバイト列になる）。

use std::fs;
use std::io;
use std::path::Path;

/// バイト列を文字列にする。UTF-8 → cp932 の順に試す。
pub fn decode(bytes: &[u8]) -> Result<String, String> {
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(body) {
        return Ok(s.to_string());
    }
    let (text, had_errors) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(bytes);
    if !had_errors {
        return Ok(text.into_owned());
    }
    Err("文字コードを判定できません（UTF-8 / Shift_JIS 以外）".into())
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    decode(&bytes).map_err(|e| format!("{}: {e}", path_name(path)))
}

pub fn read_csv_rows(path: &Path) -> Result<Vec<Vec<String>>, String> {
    Ok(parse(&read_text(path)?))
}

fn path_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// CSV を行の配列にする（Python の csv.reader と同じ規則。空行は空の配列になる）。
pub fn parse(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut field_started = false; // この行で何か読んだか（空行の判定用）
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                in_quotes = true;
                field_started = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                field_started = true;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                if field_started || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                }
                rows.push(std::mem::take(&mut row));
                field_started = false;
            }
            _ => {
                field.push(c);
                field_started = true;
            }
        }
    }
    if field_started || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn needs_quote(field: &str) -> bool {
    field.contains([',', '"', '\r', '\n'])
}

/// 1行を CSV にする（Python の csv.writer の QUOTE_MINIMAL と同じ）。
pub fn format_row(row: &[String]) -> String {
    if row.len() == 1 && row[0].is_empty() {
        return "\"\"".into();
    }
    row.iter()
        .map(|f| if needs_quote(f) { format!("\"{}\"", f.replace('"', "\"\"")) } else { f.clone() })
        .collect::<Vec<_>>()
        .join(",")
}

/// 見出し＋行を書き出す。フォルダが無ければ作る。
pub fn write_csv(path: &Path, header: &[&str], rows: &[Vec<String>]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = String::from("\u{FEFF}");
    let header: Vec<String> = header.iter().map(|s| s.to_string()).collect();
    out.push_str(&format_row(&header));
    out.push_str("\r\n");
    for row in rows {
        out.push_str(&format_row(row));
        out.push_str("\r\n");
    }
    fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_and_quoted() {
        let rows = parse("a,b,c\n1,\"x,y\",\"say \"\"hi\"\"\"\r\n\n4,,\n");
        assert_eq!(rows[0], vec!["a", "b", "c"]);
        assert_eq!(rows[1], vec!["1", "x,y", "say \"hi\""]);
        assert!(rows[2].is_empty(), "空行は空の配列");
        assert_eq!(rows[3], vec!["4", "", ""]);
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn parse_newline_in_quotes_and_no_trailing_newline() {
        let rows = parse("\"a\nb\",c\nlast,row");
        assert_eq!(rows[0], vec!["a\nb", "c"]);
        assert_eq!(rows[1], vec!["last", "row"]);
    }

    #[test]
    fn format_quotes_only_when_needed() {
        let row = vec!["a".to_string(), "b,c".into(), "q\"".into(), "".into()];
        assert_eq!(format_row(&row), "a,\"b,c\",\"q\"\"\",");
        assert_eq!(format_row(&["".to_string()]), "\"\"");
    }

    #[test]
    fn decode_bom_and_sjis() {
        assert_eq!(decode(b"\xEF\xBB\xBFabc").unwrap(), "abc");
        // 「点検」を Shift_JIS で
        assert_eq!(decode(b"\x93\x5F\x8C\x9F").unwrap(), "点検");
    }
}
