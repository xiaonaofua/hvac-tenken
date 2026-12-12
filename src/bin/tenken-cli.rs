//! 点検報告アシスタントのコマンド版。
//!
//! 画面を開かずに、自己診断・CSV 一括出力・報告書 PDF 出力を行う。
//! 配布先での動作確認や、旧版との出力比較に使う。

use std::path::PathBuf;
use std::process::ExitCode;

use chrono::{Local, NaiveDate};
use tenken::db::Store;
use tenken::model::parse_date;
use tenken::{Result, draft, exporter, paths, report, seed, selftest};

const USAGE: &str = "\
使い方:
  tenken-cli selftest
      同梱の架空データで自己診断する（業務データには触れない）
  tenken-cli export --out <フォルダ> [--db <tenken.db> | --demo] [--today YYYY-MM-DD] [--rules <フォルダ>]
      CSV を一括出力する（findings / missing_items / schedule / estimate_candidates / inspections）
  tenken-cli pdf <点検番号> --out <ファイル.pdf> [--db <tenken.db> | --demo] [--rules <フォルダ>]
      報告書 PDF を出力する（確定前は「確認前ドラフト」の透かし入り）

  --db を省略すると exe の隣の data\\tenken.db を使う。
  --demo を付けると、メモリ上の DB に架空データを入れて実行する（ファイルは作らない）。";

struct Opts {
    out: Option<PathBuf>,
    db: Option<PathBuf>,
    demo: bool,
    today: Option<NaiveDate>,
    rules: Option<PathBuf>,
    positional: Vec<String>,
}

fn parse_opts(args: &[String]) -> std::result::Result<Opts, String> {
    let mut o = Opts { out: None, db: None, demo: false, today: None, rules: None, positional: Vec::new() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} の値がありません"));
        match a.as_str() {
            "--out" => o.out = Some(PathBuf::from(value("--out")?)),
            "--db" => o.db = Some(PathBuf::from(value("--db")?)),
            "--rules" => o.rules = Some(PathBuf::from(value("--rules")?)),
            "--today" => {
                let v = value("--today")?;
                o.today = Some(parse_date(&v).ok_or(format!("日付を読めません: {v}"))?);
            }
            "--demo" => o.demo = true,
            s if s.starts_with("--") => return Err(format!("知らないオプションです: {s}")),
            s => o.positional.push(s.to_string()),
        }
    }
    Ok(o)
}

fn open_store(o: &Opts) -> Result<Store> {
    if o.demo {
        let store = Store::memory()?;
        let (files, photos, _) = paths::demo_files()?;
        seed::load_seed(&store, &files, Some(&photos))?;
        return Ok(store);
    }
    let path = o.db.clone().unwrap_or_else(paths::db_path);
    if !path.exists() {
        return Err(tenken::Error::msg(format!("データベースがありません: {}", path.display())));
    }
    Ok(Store::open(&path)?)
}

fn run(cmd: &str, o: Opts) -> Result<bool> {
    match cmd {
        "selftest" => {
            let (rules, rules_src) = paths::rule_files(o.rules.as_deref())?;
            let (seed_files, _, demo_src) = paths::demo_files()?;
            let work = std::env::temp_dir().join("hvac-tenken-selftest");
            let r = selftest::run(&rules, &seed_files, &work);
            println!("{}", r.lines.join("\n"));
            println!("\nルール: {rules_src}\nデモデータ: {demo_src}");
            println!("{}", if r.ok { "自己診断: 正常です。" } else { "自己診断: 期待値と一致しません。" });
            Ok(r.ok)
        }
        "export" => {
            let out = o.out.clone().ok_or(tenken::Error::msg("--out を指定してください"))?;
            let (masters, _) = paths::load_masters(o.rules.as_deref())?;
            let store = open_store(&o)?;
            let today = o.today.unwrap_or_else(|| Local::now().date_naive());
            for p in exporter::export_all(&store, &masters, &out, today)? {
                println!("{}", p.display());
            }
            Ok(true)
        }
        "pdf" => {
            let code = o.positional.first().ok_or(tenken::Error::msg("点検番号を指定してください"))?;
            let out = o.out.clone().ok_or(tenken::Error::msg("--out を指定してください"))?;
            let (masters, _) = paths::load_masters(o.rules.as_deref())?;
            let store = open_store(&o)?;
            let d = draft::build_report_draft(&store, &masters, code, false)?;
            report::build_pdf(&d, &masters, &out)?;
            println!("{}{}", out.display(), if d.is_draft() { "（確認前ドラフト）" } else { "" });
            Ok(true)
        }
        _ => Err(tenken::Error::msg(format!("知らないコマンドです: {cmd}\n\n{USAGE}"))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        println!("{USAGE}");
        return ExitCode::from(2);
    };
    if cmd == "-h" || cmd == "--help" {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let opts = match parse_opts(&args[1..]) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(cmd, opts) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("エラー: {e}");
            ExitCode::from(1)
        }
    }
}
