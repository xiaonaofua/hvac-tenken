//! 点検報告アシスタント — Windows デスクトップ画面。
//!
//! 起動: hvac-tenken.exe をダブルクリック
//! 自己診断: hvac-tenken.exe --selftest（配布先での動作確認用）

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use chrono::Local;
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense};
use egui_extras::{Column, TableBuilder};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

use tenken::audio::{self, Recorder};
use tenken::db::Store;
use tenken::model::{
    DUE_OVERDUE, DUE_SOON, KIND_PERIODIC, KIND_SIMPLE, RESULT_CHOICES, SEV_URGENT, STATUS_CHOICES, STATUS_FIXED,
    fmt_date_iso, fmt_yen,
};
use tenken::state::{AppState, DueFilter, equipment_label};
use tenken::{APP_NAME, VERSION, paths, seed, selftest};

const INK: Color32 = Color32::from_rgb(0x17, 0x22, 0x34);
const BRAND: Color32 = Color32::from_rgb(0x00, 0x6f, 0x7a);
const BRAND_LIGHT: Color32 = Color32::from_rgb(0xe8, 0xf7, 0xf5);
const GOOD: Color32 = Color32::from_rgb(0x12, 0x69, 0x48);
const GOOD_BG: Color32 = Color32::from_rgb(0xef, 0xf8, 0xf4);
const WARN: Color32 = Color32::from_rgb(0xa1, 0x5c, 0x00);
const WARN_BG: Color32 = Color32::from_rgb(0xff, 0xf6, 0xe5);
const BAD: Color32 = Color32::from_rgb(0xb3, 0x26, 0x1e);
const BAD_BG: Color32 = Color32::from_rgb(0xfd, 0xee, 0xee);
const MUTED: Color32 = Color32::from_rgb(0x7d, 0x8a, 0x95);

// ------------------------------------------------------------------ 入口

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--selftest") {
        std::process::exit(run_selftest());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("{APP_NAME}  v{VERSION}"))
            .with_inner_size([1240.0, 880.0])
            .with_min_inner_size([1080.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            match TenkenApp::new() {
                Some(app) => Ok(Box::new(app)),
                None => std::process::exit(1),
            }
        }),
    )
}

fn run_selftest() -> i32 {
    let result = (|| -> tenken::Result<(selftest::SelfTest, String, String)> {
        let (rules, rules_src) = paths::rule_files(None)?;
        let (seed_files, _, demo_src) = paths::demo_files()?;
        let work = std::env::temp_dir().join("hvac-tenken-selftest");
        Ok((selftest::run(&rules, &seed_files, &work), rules_src.to_string(), demo_src.to_string()))
    })();
    match result {
        Ok((r, rules_src, demo_src)) => {
            let body = format!("{}\n\nルール: {rules_src}\nデモデータ: {demo_src}", r.lines.join("\n"));
            if r.ok {
                info(&format!("自己診断: 正常です。\n\n{body}"));
                0
            } else {
                error(&format!("自己診断: 期待値と一致しません。\n\n{body}"));
                1
            }
        }
        Err(e) => {
            error(&format!("自己診断: 失敗しました。\n\n{e}"));
            1
        }
    }
}

/// 日本語を表示できるよう、Windows に入っている字形を読み込む（exe を軽く保つため OS のものを借りる）。
fn install_fonts(ctx: &egui::Context) {
    let fonts_dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("Fonts");
    let candidates = ["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"];
    if let Some(bytes) = candidates.iter().find_map(|name| std::fs::read(fonts_dir.join(name)).ok()) {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("jp".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().insert(0, "jp".into());
        }
        ctx.set_fonts(fonts);
    }
    // 業務画面なので、OS がダークモードでも明るい配色に固定する（帳票・PDF と見た目を揃える）
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|style| {
        for (text_style, font) in style.text_styles.iter_mut() {
            font.size = match text_style {
                egui::TextStyle::Heading => 20.0,
                egui::TextStyle::Small => 11.0,
                _ => 14.0,
            };
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        // 文字を選べるラベルはクリックを横取りし、表の行が選べなくなる
        style.interaction.selectable_labels = false;
    });
}

// ------------------------------------------------------------- 小さな部品

fn dialog(level: MessageLevel, text: &str) {
    MessageDialog::new().set_level(level).set_title(APP_NAME).set_description(text).set_buttons(MessageButtons::Ok).show();
}

fn info(text: &str) {
    dialog(MessageLevel::Info, text);
}

fn warn(text: &str) {
    dialog(MessageLevel::Warning, text);
}

fn error(text: &str) {
    dialog(MessageLevel::Error, text);
}

fn ask(text: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Info)
        .set_title(APP_NAME)
        .set_description(text)
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}

/// 既定のアプリで開く（フォルダならエクスプローラ）。
fn open_path(path: &Path) {
    if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
        warn(&format!("開けませんでした:\n{e}"));
    }
}

fn default_output_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Desktop").join("点検報告出力")
}

/// 表の1列
struct Col {
    title: &'static str,
    width: f32,
    right: bool,
}

const fn col(title: &'static str, width: f32) -> Col {
    Col { title, width, right: false }
}

const fn col_r(title: &'static str, width: f32) -> Col {
    Col { title, width, right: true }
}

/// 行の色分け
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    Bad,
    Warn,
}

/// 見出し付きの表。クリックされた行番号を返す。全タブで使い回す。
fn data_table(
    ui: &mut egui::Ui,
    id: &str,
    cols: &[Col],
    rows: &[Vec<String>],
    tones: &[Tone],
    selected: Option<usize>,
    max_height: f32,
) -> Option<usize> {
    let mut clicked = None;
    let mut table = TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center))
        .max_scroll_height(max_height)
        .auto_shrink([false, true]);
    for (i, c) in cols.iter().enumerate() {
        table = if i + 1 == cols.len() {
            table.column(Column::remainder().at_least(c.width).clip(true))
        } else {
            table.column(Column::initial(c.width).at_least(30.0).resizable(true).clip(true))
        };
    }
    table
        .header(26.0, |mut header| {
            for c in cols {
                header.col(|ui| {
                    ui.label(RichText::new(c.title).strong());
                });
            }
        })
        .body(|body| {
            body.rows(26.0, rows.len(), |mut row| {
                let index = row.index();
                row.set_selected(selected == Some(index));
                let tone = tones.get(index).copied().unwrap_or(Tone::Plain);
                for (c, text) in cols.iter().zip(&rows[index]) {
                    row.col(|ui| {
                        let bg = match tone {
                            Tone::Bad => Some(BAD_BG),
                            Tone::Warn => Some(WARN_BG),
                            Tone::Plain => None,
                        };
                        if let (Some(bg), false) = (bg, selected == Some(index)) {
                            ui.painter().rect_filled(ui.max_rect().expand2(egui::vec2(4.0, 2.0)), 0.0, bg);
                        }
                        let rich = RichText::new(text);
                        let rich = match tone {
                            Tone::Bad => rich.color(BAD),
                            Tone::Warn => rich.color(WARN),
                            Tone::Plain => rich,
                        };
                        if c.right {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(egui::Label::new(rich).truncate());
                            });
                        } else {
                            ui.add(egui::Label::new(rich).truncate());
                        }
                    });
                }
                if row.response().clicked() {
                    clicked = Some(index);
                }
            });
        });
    clicked
}

fn group<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.label(RichText::new(title).strong().color(BRAND));
            ui.add_space(2.0);
            add(ui)
        })
        .inner
}

fn combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, value: &mut String, choices: &[&str], width: f32) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id).selected_text(value.as_str()).width(width).show_ui(ui, |ui| {
        for c in choices {
            if ui.selectable_label(value == c, if c.is_empty() { "（空欄）" } else { c }).clicked() {
                *value = c.to_string();
                changed = true;
            }
        }
    });
    changed
}

// --------------------------------------------------------------- 本体

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Schedule,
    Ledger,
    Field,
    Report,
    Estimate,
}

struct TenkenApp {
    st: AppState,
    tab: Tab,
    out_dir: String,
    recorder: Recorder,
    schedule_selected: Option<usize>,
    photo_selected: Option<usize>,
    estimate_selected: Option<usize>,
}

impl TenkenApp {
    fn new() -> Option<TenkenApp> {
        let masters = match paths::load_masters(None) {
            Ok((m, _)) => m,
            Err(e) => {
                error(&format!("ルールを読み込めません:\n{e}\n\nexe に同梱のルールで起動します。"));
                tenken::masters::Masters::from_files(&tenken::assets::FileSet::embedded_rules()).ok()?
            }
        };
        let db = paths::db_path();
        let store = match Store::open(&db) {
            Ok(s) => s,
            Err(e) => {
                error(&format!("データベースを開けません:\n{}\n\n{e}", db.display()));
                return None;
            }
        };
        let empty = store.customers().map(|c| c.is_empty()).unwrap_or(false);
        if empty
            && ask("データがまだありません。\n架空のデモデータを読み込みますか？\n（実在の会社・設備は含まれません）")
            && let Err(e) = load_demo(&store)
        {
            error(&format!("デモデータの読み込みに失敗しました:\n{e}"));
        }
        let st = match AppState::new(store, masters, Local::now().date_naive()) {
            Ok(s) => s,
            Err(e) => {
                error(&format!("データを読み込めません:\n{e}"));
                return None;
            }
        };
        Some(TenkenApp {
            st,
            tab: Tab::Schedule,
            out_dir: default_output_dir().display().to_string(),
            recorder: Recorder::default(),
            schedule_selected: None,
            photo_selected: None,
            estimate_selected: None,
        })
    }

    /// エラーはダイアログで知らせる
    fn report_err<T>(&mut self, r: tenken::Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                warn(&e.to_string());
                None
            }
        }
    }

    fn out_dir(&self) -> Option<PathBuf> {
        let out = PathBuf::from(self.out_dir.trim());
        match std::fs::create_dir_all(&out) {
            Ok(()) => Some(out),
            Err(e) => {
                error(&format!("出力先を作成できません:\n{e}"));
                None
            }
        }
    }
}

fn load_demo(store: &Store) -> tenken::Result<()> {
    let (files, photos, _) = paths::demo_files()?;
    seed::load_seed(store, &files, Some(&photos))
}

impl eframe::App for TenkenApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            self.recorder.cancel();
            audio::stop_playing();
        }
        if self.recorder.recording {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        egui::Panel::top("kpi").show(ui, |ui| {
            ui.add_space(8.0);
            self.ui_kpis(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Schedule, " 1. 点検予定 "),
                    (Tab::Ledger, " 2. 台帳 "),
                    (Tab::Field, " 3. 現場入力 "),
                    (Tab::Report, " 4. 報告書 "),
                    (Tab::Estimate, " 5. 見積候補 "),
                ] {
                    ui.selectable_value(&mut self.tab, tab, RichText::new(label).size(15.0));
                }
            });
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(2.0);
            ui.label(RichText::new(&self.st.status).color(MUTED));
            ui.add_space(2.0);
        });
        egui::Panel::bottom("output").show(ui, |ui| {
            ui.add_space(6.0);
            self.ui_output_bar(ui);
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Schedule => self.ui_schedule(ui),
            Tab::Ledger => self.ui_ledger(ui),
            Tab::Field => self.ui_field(ui),
            Tab::Report => self.ui_report(ui),
            Tab::Estimate => self.ui_estimate(ui),
        });
    }
}

impl TenkenApp {
    // ---- 上部：お知らせカード ----------------------------------------
    fn ui_kpis(&mut self, ui: &mut egui::Ui) {
        let k = self.st.kpi.clone();
        let cards = [
            ("期限超過", k.overdue.to_string(), if k.overdue > 0 { BAD } else { GOOD }),
            ("30日以内", k.soon.to_string(), if k.soon > 0 { WARN } else { GOOD }),
            ("確認待ちの報告", k.review.to_string(), BRAND),
            ("未入力あり", k.missing.to_string(), if k.missing > 0 { WARN } else { GOOD }),
            ("見積候補", format!("{}円", fmt_yen(k.estimate_total)), GOOD),
        ];
        ui.columns(cards.len(), |cols| {
            for (ui, (title, value, color)) in cols.iter_mut().zip(cards) {
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .stroke(egui::Stroke::new(1.0, Color32::from_gray(210)))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new(title).color(MUTED));
                        ui.label(RichText::new(value).size(22.0).strong().color(color));
                    });
            }
        });
    }

    // ---- 下部：出力・データ --------------------------------------------
    fn ui_output_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("出力先フォルダ").color(BRAND));
            ui.add(egui::TextEdit::singleline(&mut self.out_dir).desired_width((ui.available_width() - 520.0).max(200.0)));
            if ui.button("フォルダ…").clicked()
                && let Some(p) = FileDialog::new().set_title("出力先フォルダを選ぶ").set_directory(&self.out_dir).pick_folder()
            {
                self.out_dir = p.display().to_string();
            }
            if ui.button("CSV一括出力").clicked() {
                self.export_csv();
            }
            if ui.button("出力フォルダを開く").clicked()
                && let Some(out) = self.out_dir()
            {
                open_path(&out);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("デモデータを再投入").clicked() {
                    self.reload_demo();
                }
            });
        });
    }

    fn export_csv(&mut self) {
        let Some(out) = self.out_dir() else { return };
        self.st.today = Local::now().date_naive();
        match self.st.export_csv(&out) {
            Ok(written) => {
                self.st.status = format!("CSVを{}本出力しました: {}", written.len(), out.display());
                if ask(&format!("CSVを出力しました。\n{}\n\nフォルダを開きますか？", out.display())) {
                    open_path(&out);
                }
            }
            Err(e) => error(&format!("CSV出力に失敗しました:\n{e}")),
        }
    }

    fn reload_demo(&mut self) {
        if let Err(e) = load_demo(&self.st.store) {
            error(&format!("デモデータの読み込みに失敗しました:\n{e}"));
            return;
        }
        let r = self.st.refresh_all();
        if self.report_err(r).is_some() {
            info("架空のデモデータを読み込みました。");
        }
    }

    // ---- 1. 点検予定 -------------------------------------------------
    fn ui_schedule(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("表示");
            let before = self.st.due_filter;
            egui::ComboBox::from_id_salt("due_filter").selected_text(self.st.due_filter.label()).width(170.0).show_ui(ui, |ui| {
                for f in DueFilter::ALL {
                    ui.selectable_value(&mut self.st.due_filter, f, f.label());
                }
            });
            if before != self.st.due_filter {
                self.schedule_selected = None;
            }
            ui.label(
                RichText::new("フロン法の点検周期は rules/inspection_cycle.csv で設定します。対象と頻度は必ず法令で確認してください。")
                    .color(MUTED),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("この設備の点検を作る").clicked() {
                    let code = self
                        .schedule_selected
                        .and_then(|i| self.st.visible_schedule().get(i).map(|r| r.equipment_code.clone()));
                    match code {
                        Some(code) => self.new_inspection(Some(&code)),
                        None => info("一覧から設備を選んでください。"),
                    }
                }
            });
        });
        ui.add_space(6.0);
        let rows: Vec<Vec<String>> = self.st.visible_schedule().iter().map(|r| r.as_row()).collect();
        let tones: Vec<Tone> = self
            .st
            .visible_schedule()
            .iter()
            .map(|r| match r.status.as_str() {
                DUE_OVERDUE => Tone::Bad,
                DUE_SOON => Tone::Warn,
                _ => Tone::Plain,
            })
            .collect();
        let cols = [
            col("期日", 95.0),
            col("設備コード", 80.0),
            col("設備名", 150.0),
            col("物件名", 200.0),
            col("顧客名", 200.0),
            col("点検種別", 80.0),
            col("最終実施日", 95.0),
            col_r("残日数", 60.0),
            col("状態", 80.0),
        ];
        let h = ui.available_height();
        if let Some(i) = data_table(ui, "schedule", &cols, &rows, &tones, self.schedule_selected, h) {
            self.schedule_selected = Some(i);
        }
    }

    fn new_inspection(&mut self, equipment: Option<&str>) {
        let r = self.st.new_inspection(equipment);
        if self.report_err(r).is_some() {
            self.photo_selected = None;
            self.tab = Tab::Field;
        }
    }

    // ---- 2. 台帳 -----------------------------------------------------
    fn ui_ledger(&mut self, ui: &mut egui::Ui) {
        let selected = self.st.equipment_form.as_ref().map(|f| f.code.clone());
        let mut clicked: Option<String> = None;
        let mut save = false;
        let mut create = false;
        let categories = self.st.masters.categories();
        ui.columns(2, |cols| {
            group(&mut cols[0], "顧客 › 物件 › 設備", |ui| {
                egui::ScrollArea::vertical().id_salt("ledger_tree").auto_shrink([false, false]).show(ui, |ui| {
                    for (customer, sites) in &self.st.ledger {
                        egui::CollapsingHeader::new(RichText::new(format!("{}  {}", customer.code, customer.name)).strong())
                            .id_salt(("c", &customer.code))
                            .default_open(true)
                            .show(ui, |ui| {
                                for (site, eqs) in sites {
                                    egui::CollapsingHeader::new(format!("{}  {}", site.code, site.name))
                                        .id_salt(("s", &site.code))
                                        .default_open(true)
                                        .show(ui, |ui| {
                                            for eq in eqs {
                                                let label = format!("{}  {}（{}）", eq.code, eq.name, eq.location);
                                                if ui.selectable_label(selected.as_deref() == Some(&eq.code), label).clicked() {
                                                    clicked = Some(eq.code.clone());
                                                }
                                            }
                                        });
                                }
                            });
                    }
                });
            });
            group(&mut cols[1], "設備の詳細（保存すると期限が再計算されます）", |ui| {
                let Some(form) = self.st.equipment_form.as_mut() else {
                    ui.add_space(8.0);
                    ui.label(RichText::new("左の一覧から設備を選んでください。").color(MUTED));
                    return;
                };
                ui.horizontal(|ui| {
                    save = ui.button(RichText::new("設備を保存").strong()).clicked();
                    create = ui.button("この設備の点検を作る").clicked();
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("equipment_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("equipment_form").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                        ui.label("設備コード");
                        ui.label(RichText::new(&form.code).strong());
                        ui.end_row();
                        let fields: [(&str, &mut String); 13] = [
                            ("設備名", &mut form.name),
                            ("設備種別", &mut form.category),
                            ("設置場所", &mut form.location),
                            ("メーカー", &mut form.maker),
                            ("型式", &mut form.model),
                            ("製造番号", &mut form.serial),
                            ("冷媒種別", &mut form.refrigerant),
                            ("冷媒量kg", &mut form.refrigerant_kg),
                            ("設置日", &mut form.installed_on),
                            ("点検周期月", &mut form.cycle_months),
                            ("前回簡易点検日", &mut form.last_simple_on),
                            ("前回定期点検日", &mut form.last_periodic_on),
                            ("備考", &mut form.note),
                        ];
                        for (label, value) in fields {
                            ui.label(label);
                            if label == "設備種別" {
                                let choices: Vec<&str> = categories.iter().map(String::as_str).collect();
                                combo(ui, "category", value, &choices, 200.0);
                            } else {
                                ui.add(egui::TextEdit::singleline(value).desired_width(380.0));
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new("日付は 2026-08-20 の形で入力します。").color(MUTED).small());
                });
            });
        });
        if let Some(code) = clicked {
            let r = self.st.select_equipment(&code);
            self.report_err(r);
        }
        if save {
            let r = self.st.save_equipment();
            if let Some(msg) = self.report_err(r) {
                info(&msg);
            }
        }
        if create && let Some(code) = selected {
            self.new_inspection(Some(&code));
        }
    }

    // ---- 3. 現場入力 -------------------------------------------------
    fn ui_field(&mut self, ui: &mut egui::Ui) {
        let mut select: Option<String> = None;
        let mut create = false;
        let current = self.st.field.as_ref().map(|f| f.code.clone());
        let full_h = ui.available_height();

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(330.0, full_h), Layout::top_down(Align::Min), |ui| {
                group(ui, "点検", |ui| {
                    let rows: Vec<Vec<String>> = self
                        .st
                        .inspections
                        .iter()
                        .map(|i| {
                            let name = self
                                .st
                                .equipments
                                .iter()
                                .find(|e| e.code == i.equipment_code)
                                .map(|e| e.name.clone())
                                .unwrap_or_else(|| i.equipment_code.clone());
                            vec![i.code.clone(), name, fmt_date_iso(i.performed_on), i.status.clone()]
                        })
                        .collect();
                    let tones: Vec<Tone> =
                        self.st.inspections.iter().map(|i| if i.status == STATUS_FIXED { Tone::Plain } else { Tone::Warn }).collect();
                    let sel = current.as_ref().and_then(|c| self.st.inspections.iter().position(|i| &i.code == c));
                    let cols = [col("点検番号", 64.0), col("設備", 100.0), col("実施日", 82.0), col("状態", 60.0)];
                    if let Some(i) = data_table(ui, "inspections", &cols, &rows, &tones, sel, full_h - 120.0) {
                        select = Some(self.st.inspections[i].code.clone());
                    }
                    ui.add_space(6.0);
                    create = ui.add_sized([ui.available_width(), 28.0], egui::Button::new("新規点検")).clicked();
                });
            });
            ui.vertical(|ui| self.ui_field_form(ui));
        });

        if let Some(code) = select {
            let r = self.st.select_inspection(&code);
            self.report_err(r);
            self.photo_selected = None;
        }
        if create {
            self.new_inspection(None);
        }
    }

    fn ui_field_form(&mut self, ui: &mut egui::Ui) {
        if self.st.field.is_none() {
            ui.add_space(20.0);
            ui.label(RichText::new("左の一覧から点検を選ぶか、「新規点検」を押してください。").color(MUTED));
            return;
        }
        let equipments: Vec<(String, String)> =
            self.st.equipments.iter().map(|e| (e.code.clone(), equipment_label(e))).collect();
        let mut new_equipment: Option<String> = None;
        let mut save = false;
        let mut action: Option<&str> = None;
        let form = self.st.field.as_mut().expect("確認済み");

        group(ui, "点検の基本情報", |ui| {
            ui.horizontal(|ui| {
                ui.label("点検番号");
                ui.label(RichText::new(&form.code).strong());
                ui.add_space(16.0);
                ui.label("設備");
                let current = equipments.iter().find(|(c, _)| *c == form.equipment_code).map(|(_, l)| l.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("field_equipment").selected_text(current).width(360.0).show_ui(ui, |ui| {
                    for (code, label) in &equipments {
                        if ui.selectable_label(*code == form.equipment_code, label).clicked() && *code != form.equipment_code {
                            new_equipment = Some(code.clone());
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = egui::Button::new(RichText::new("保存して報告書ドラフトを作る").strong().color(Color32::WHITE)).fill(BRAND);
                    save = ui.add(button).clicked();
                });
            });
            ui.horizontal(|ui| {
                ui.label("点検種別");
                combo(ui, "field_kind", &mut form.kind, &[KIND_SIMPLE, KIND_PERIODIC], 100.0);
                ui.add_space(12.0);
                ui.label("実施日");
                ui.add(egui::TextEdit::singleline(&mut form.performed_on).desired_width(100.0));
                ui.add_space(12.0);
                ui.label("技術者");
                ui.add(egui::TextEdit::singleline(&mut form.technician).desired_width(100.0));
                ui.add_space(12.0);
                ui.label("状態");
                combo(ui, "field_status", &mut form.status, &STATUS_CHOICES, 90.0);
            });
        });
        ui.add_space(6.0);

        // 下の欄（メモ・写真・保存）の高さを先に確保してから、チェックリストに残りを使う
        let checklist_h = (ui.available_height() - 192.0).max(160.0);
        group(ui, "チェックリスト（* は必須）", |ui| {
            egui::ScrollArea::vertical().id_salt("checklist").max_height(checklist_h).auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("checklist_grid").striped(true).num_columns(6).spacing([10.0, 4.0]).show(ui, |ui| {
                    for h in ["項目コード", "点検項目", "結果", "測定値", "管理値", "備考"] {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    let mut results: Vec<&str> = vec![""];
                    results.extend(RESULT_CHOICES);
                    for item in &mut form.items {
                        ui.label(&item.spec.code);
                        let name = if item.spec.required { format!("{}　*", item.spec.name) } else { item.spec.name.clone() };
                        ui.label(name);
                        combo(ui, ("result", &item.spec.code), &mut item.result, &results, 72.0);
                        let is_number = item.spec.is_number();
                        ui.add_enabled_ui(is_number, |ui| ui.add_sized([80.0, 24.0], egui::TextEdit::singleline(&mut item.measured)));
                        ui.label(RichText::new(item.spec.limits_label()).color(MUTED));
                        ui.add(egui::TextEdit::singleline(&mut item.note).desired_width(260.0));
                        ui.end_row();
                    }
                });
            });
        });
        ui.add_space(6.0);

        ui.columns(2, |cols| {
            group(&mut cols[0], "現場メモ・音声メモ", |ui| {
                ui.add(egui::TextEdit::multiline(&mut form.memo).desired_rows(2).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    let rec_label = if self.recorder.recording { "■ 停止して保存" } else { "● 録音開始" };
                    let rec = egui::Button::new(RichText::new(rec_label).color(if self.recorder.recording { BAD } else { INK }));
                    if ui.add(rec).clicked() {
                        action = Some("record");
                    }
                    if ui.button("音声を添付").clicked() {
                        action = Some("attach_voice");
                    }
                    if ui.button("再生").clicked() {
                        action = Some("play");
                    }
                    let voice = if form.voices.is_empty() { "音声メモなし".to_string() } else { format!("音声メモ {}件", form.voices.len()) };
                    ui.label(RichText::new(voice).color(MUTED));
                });
            });
            group(&mut cols[1], "現場写真", |ui| {
                egui::ScrollArea::vertical().id_salt("photos").max_height(52.0).auto_shrink([false, false]).show(ui, |ui| {
                    for (i, p) in form.photos.iter().enumerate() {
                        let mut label = format!("{} {}", p.item_code, p.caption).trim().to_string();
                        if label.is_empty() {
                            label = Path::new(&p.file_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        }
                        if ui.selectable_label(self.photo_selected == Some(i), label).clicked() {
                            self.photo_selected = Some(i);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("写真を追加").clicked() {
                        action = Some("add_photo");
                    }
                    if ui.button("削除").clicked() {
                        action = Some("remove_photo");
                    }
                    if ui.button("開く").clicked() {
                        action = Some("open_photo");
                    }
                });
            });
        });

        if let Some(code) = new_equipment {
            let r = self.st.change_field_equipment(&code);
            self.report_err(r);
        }
        if let Some(a) = action {
            self.field_action(a);
        }
        if save {
            let r = self.st.save_inspection();
            if self.report_err(r).is_some() {
                self.tab = Tab::Report;
            }
        }
    }

    fn field_action(&mut self, action: &str) {
        let Some(code) = self.st.field.as_ref().map(|f| f.code.clone()) else { return };
        match action {
            "record" => self.toggle_record(&code),
            "attach_voice" => {
                if let Some(p) = FileDialog::new()
                    .set_title("音声ファイルを選ぶ")
                    .add_filter("音声", &["wav", "mp3", "m4a"])
                    .add_filter("すべて", &["*"])
                    .pick_file()
                {
                    let r = self.st.add_voice(&p);
                    self.report_err(r);
                }
            }
            "play" => {
                let last = self.st.field.as_ref().and_then(|f| f.voices.last().cloned());
                match last {
                    None => info("音声メモがありません。"),
                    Some(v) => {
                        if let Err(e) = audio::play(Path::new(&v.file_path)) {
                            warn(&e.to_string());
                        }
                    }
                }
            }
            "add_photo" => {
                if let Some(files) = FileDialog::new()
                    .set_title("現場写真を選ぶ（複数可）")
                    .add_filter("画像", &["jpg", "jpeg", "png"])
                    .add_filter("すべて", &["*"])
                    .pick_files()
                {
                    let r = self.st.add_photos(&files);
                    self.report_err(r);
                }
            }
            "remove_photo" => {
                if let Some(i) = self.photo_selected {
                    let r = self.st.remove_photo(i);
                    self.report_err(r);
                    self.photo_selected = None;
                }
            }
            "open_photo" => {
                let path = self.photo_selected.and_then(|i| self.st.field.as_ref()?.photos.get(i).map(|p| p.file_path.clone()));
                if let Some(p) = path {
                    open_path(Path::new(&p));
                }
            }
            _ => {}
        }
    }

    fn toggle_record(&mut self, code: &str) {
        if self.recorder.recording {
            let path = paths::media_dir().join(format!("{code}_{}.wav", Local::now().format("%Y%m%d_%H%M%S")));
            if let Err(e) = self.recorder.stop(&path) {
                error(&format!("録音の保存に失敗しました:\n{e}"));
                return;
            }
            let r = self.st.add_voice(&path);
            if self.report_err(r).is_some() {
                self.st.status = format!("録音を保存しました: {}", path.display());
            }
            return;
        }
        if let Err(e) = self.recorder.start() {
            error(&format!(
                "録音を開始できません:\n{e}\n\nマイクが無い場合は「音声を添付」で既存のファイルを登録してください。"
            ));
        }
    }

    // ---- 4. 報告書 ---------------------------------------------------
    fn ui_report(&mut self, ui: &mut egui::Ui) {
        let labels: Vec<(String, String)> = self
            .st
            .inspections
            .iter()
            .map(|i| {
                let name = self.st.equipments.iter().find(|e| e.code == i.equipment_code).map(|e| e.name.clone()).unwrap_or_default();
                (i.code.clone(), format!("{}  {}  [{}]", i.code, name, i.status))
            })
            .collect();
        let current = self.st.report_code.clone();
        let mut pick: Option<String> = None;
        let mut regenerate = false;
        ui.horizontal(|ui| {
            ui.label("点検");
            let text = labels.iter().find(|(c, _)| Some(c) == current.as_ref()).map(|(_, l)| l.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("report_target").selected_text(text).width(380.0).show_ui(ui, |ui| {
                for (code, label) in &labels {
                    if ui.selectable_label(Some(code) == current.as_ref(), label).clicked() {
                        pick = Some(code.clone());
                    }
                }
            });
            regenerate = ui.button("下書きを作り直す").clicked();
        });
        if let Some(code) = pick {
            let r = self.st.select_report(&code);
            self.report_err(r);
        }
        if regenerate && self.st.report.is_some() && ask("手を入れた本文を破棄して、定型文から作り直しますか？") {
            let r = self.st.regenerate_body();
            self.report_err(r);
        }

        let Some(d) = self.st.report.clone() else {
            ui.label(RichText::new("点検がありません。").color(MUTED));
            return;
        };
        ui.add_space(4.0);
        let (text, fg, bg) = if !d.missing.is_empty() {
            (format!("必須項目が {} 件未入力です。「現場入力」で埋めてから確定してください。", d.missing.len()), WARN, WARN_BG)
        } else if d.inspection.status == STATUS_FIXED {
            (format!("確定済みです（確認者 {} / {}）。", d.inspection.confirmed_by, d.inspection.confirmed_at), GOOD, GOOD_BG)
        } else {
            ("必須項目は埋まっています。内容を確認して「確認して確定」を押してください。".to_string(), BRAND, BRAND_LIGHT)
        };
        egui::Frame::new().fill(bg).inner_margin(egui::Margin::symmetric(10, 6)).corner_radius(3.0).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(text).strong().color(fg));
        });
        ui.add_space(6.0);

        let body_h = ui.available_height() - 52.0;
        ui.columns(2, |cols| {
            group(&mut cols[0], "報告書本文（責任者が直せます）", |ui| {
                egui::ScrollArea::vertical().id_salt("body").max_height(body_h - 30.0).auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_sized(
                        [ui.available_width(), body_h - 40.0],
                        egui::TextEdit::multiline(&mut self.st.report_body).font(egui::TextStyle::Body),
                    );
                });
            });
            let names = self.st.masters.checklist_for(&d.equipment.category).to_vec();
            group(&mut cols[1], "指摘事項（ルールと定型文で作った下書き）", |ui| {
                let rows: Vec<Vec<String>> = d
                    .findings
                    .iter()
                    .map(|f| {
                        let name = names.iter().find(|n| n.code == f.item_code).map(|n| n.name.as_str()).unwrap_or("");
                        vec![
                            f.severity.clone(),
                            format!("{} {name}", f.item_code),
                            f.finding.clone(),
                            f.action.clone(),
                            if f.is_estimate_candidate { "○".into() } else { String::new() },
                            fmt_yen(f.estimated_cost),
                        ]
                    })
                    .collect();
                let tones: Vec<Tone> = d.findings.iter().map(|f| if f.severity == SEV_URGENT { Tone::Bad } else { Tone::Plain }).collect();
                let cols = [
                    col("重要度", 58.0),
                    col("項目", 96.0),
                    col("所見", 150.0),
                    col("推奨対応", 110.0),
                    col("見積", 34.0),
                    col_r("概算金額", 64.0),
                ];
                data_table(ui, "findings", &cols, &rows, &tones, None, body_h * 0.55);
            });
            cols[1].add_space(6.0);
            group(&mut cols[1], "未入力の必須項目", |ui| {
                let rows: Vec<Vec<String>> = d.missing.iter().map(|m| vec![m.item_code.clone(), m.item_name.clone()]).collect();
                let tones = vec![Tone::Warn; rows.len()];
                data_table(ui, "missing", &[col("項目コード", 90.0), col("点検項目", 200.0)], &rows, &tones, None, 120.0);
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("本文を保存").clicked() {
                let r = self.st.save_body();
                if let Some(msg) = self.report_err(r) {
                    self.st.status = msg;
                }
            }
            let can_confirm = self.st.can_confirm();
            if ui.add_enabled(can_confirm, egui::Button::new(RichText::new("確認して確定").strong())).clicked() {
                self.confirm_report();
            }
            if ui.button("PDF出力").clicked() {
                self.export_pdf();
            }
            ui.label(RichText::new("確定していない報告書のPDFには「確認前ドラフト」の透かしが入ります。").color(MUTED));
        });
    }

    fn confirm_report(&mut self) {
        let Some(question) = self.st.confirm_question() else { return };
        if !ask(&question) {
            return;
        }
        // 本文を直していれば、その本文で確定する
        let r = self.st.save_body();
        if self.report_err(r).is_none() {
            return;
        }
        self.st.today = Local::now().date_naive();
        let r = self.st.confirm_report();
        if let Some(msg) = self.report_err(r) {
            info(&msg);
        }
    }

    fn export_pdf(&mut self) {
        let Some(out) = self.out_dir() else { return };
        match self.st.export_pdf(&out) {
            Ok(path) => {
                self.st.status = format!("PDFを出力しました: {}", path.display());
                if ask(&format!("PDFを出力しました。\n{}\n\n開きますか？", path.display())) {
                    open_path(&path);
                }
            }
            Err(e) => error(&format!("PDF出力に失敗しました:\n{e}")),
        }
    }

    // ---- 5. 見積候補 -------------------------------------------------
    fn ui_estimate(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "見積候補 {}件／概算合計 {}円（税別）",
                    self.st.candidates.len(),
                    fmt_yen(self.st.kpi.estimate_total)
                ))
                .strong()
                .color(BRAND),
            );
            ui.label(RichText::new("　重要度の重い順・金額の大きい順。上から順に当たれる並びにしています。").color(MUTED));
        });
        ui.add_space(6.0);
        let rows: Vec<Vec<String>> = self
            .st
            .candidates
            .iter()
            .map(|c| {
                vec![
                    c.severity.clone(),
                    c.inspection_code.clone(),
                    c.customer_name.clone(),
                    c.site_name.clone(),
                    c.equipment_name.clone(),
                    c.item_code.clone(),
                    c.finding.clone(),
                    c.action.clone(),
                    fmt_yen(c.estimated_cost),
                ]
            })
            .collect();
        let tones: Vec<Tone> =
            self.st.candidates.iter().map(|c| if c.severity == SEV_URGENT { Tone::Bad } else { Tone::Plain }).collect();
        let cols = [
            col("重要度", 64.0),
            col("点検番号", 70.0),
            col("顧客名", 150.0),
            col("物件名", 150.0),
            col("設備名", 120.0),
            col("項目", 50.0),
            col("所見", 230.0),
            col("推奨対応", 170.0),
            col_r("概算金額", 90.0),
        ];
        let h = ui.available_height();
        if let Some(i) = data_table(ui, "estimate", &cols, &rows, &tones, self.estimate_selected, h) {
            self.estimate_selected = Some(i);
        }
    }
}
