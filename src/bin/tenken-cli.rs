fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(&args[1]);
    let masters = tenken::masters::Masters::from_files(&tenken::assets::FileSet::embedded_rules()).unwrap();
    let store = tenken::db::Store::memory().unwrap();
    tenken::seed::load_seed(&store, &tenken::assets::FileSet::embedded_seed(), Some(&out.join("photos"))).unwrap();
    for code in ["I-001", "I-002", "I-003"] {
        let d = tenken::draft::build_report_draft(&store, &masters, code, false).unwrap();
        tenken::report::build_pdf(&d, &masters, &out.join(format!("{code}.pdf"))).unwrap();
    }
}
