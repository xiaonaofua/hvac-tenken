//! 画面の状態と操作（描画は main.rs）。
//!
//! 画面のボタンが呼ぶ処理をここに集め、描画から切り離している。
//! 「現場入力 → 不足が消える → 確定できる → 透かしが外れる」の流れを、
//! 画面を開かずにテストできるようにするため。

use std::path::{Path, PathBuf};

use chrono::NaiveDate;

use crate::db::Store;
use crate::dec::Dec;
use crate::masters::Masters;
use crate::model::{
    ChecklistItem, Customer, DUE_OVERDUE, DUE_SOON, Equipment, EstimateCandidate, Inspection, InspectionItem,
    KIND_PERIODIC, Photo, ReportDraft, STATUS_DRAFT, STATUS_FIXED, STATUS_REVIEW, ScheduleRow, Site, VoiceMemo,
    fmt_date_iso, fmt_num, parse_date,
};
use crate::schedule::{alerts, build_schedule};
use crate::{Error, Result, draft, exporter, report};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueFilter {
    All,
    Overdue,
    Soon,
    OverdueOrSoon,
}

impl DueFilter {
    pub const ALL: [DueFilter; 4] = [DueFilter::All, DueFilter::Overdue, DueFilter::Soon, DueFilter::OverdueOrSoon];

    pub fn label(self) -> &'static str {
        match self {
            DueFilter::All => "すべて",
            DueFilter::Overdue => DUE_OVERDUE,
            DueFilter::Soon => DUE_SOON,
            DueFilter::OverdueOrSoon => "期限超過＋30日以内",
        }
    }

    fn accepts(self, status: &str) -> bool {
        match self {
            DueFilter::All => true,
            DueFilter::Overdue => status == DUE_OVERDUE,
            DueFilter::Soon => status == DUE_SOON,
            DueFilter::OverdueOrSoon => status == DUE_OVERDUE || status == DUE_SOON,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kpi {
    pub overdue: usize,
    pub soon: usize,
    pub review: usize,
    /// 未入力の必須項目がある点検の件数
    pub missing: usize,
    pub estimate_total: i64,
}

/// 台帳の設備フォーム（入力途中の文字列をそのまま持つ）
#[derive(Clone, Debug, Default)]
pub struct EquipmentForm {
    pub code: String,
    pub name: String,
    pub category: String,
    pub location: String,
    pub maker: String,
    pub model: String,
    pub serial: String,
    pub refrigerant: String,
    pub refrigerant_kg: String,
    pub installed_on: String,
    pub cycle_months: String,
    pub last_simple_on: String,
    pub last_periodic_on: String,
    pub note: String,
}

impl EquipmentForm {
    fn from(e: &Equipment) -> EquipmentForm {
        EquipmentForm {
            code: e.code.clone(),
            name: e.name.clone(),
            category: e.category.clone(),
            location: e.location.clone(),
            maker: e.maker.clone(),
            model: e.model.clone(),
            serial: e.serial.clone(),
            refrigerant: e.refrigerant.clone(),
            refrigerant_kg: fmt_num(Some(e.refrigerant_kg)),
            installed_on: fmt_date_iso(e.installed_on),
            cycle_months: e.cycle_months.to_string(),
            last_simple_on: fmt_date_iso(e.last_simple_on),
            last_periodic_on: fmt_date_iso(e.last_periodic_on),
            note: e.note.clone(),
        }
    }
}

/// チェックリスト1行分の入力
#[derive(Clone, Debug)]
pub struct ItemForm {
    pub spec: ChecklistItem,
    pub result: String,
    pub measured: String,
    pub note: String,
}

/// 現場入力フォーム
#[derive(Clone, Debug, Default)]
pub struct FieldForm {
    pub code: String,
    pub equipment_code: String,
    pub kind: String,
    pub performed_on: String,
    pub technician: String,
    pub status: String,
    pub memo: String,
    pub items: Vec<ItemForm>,
    pub photos: Vec<Photo>,
    pub voices: Vec<VoiceMemo>,
}

impl FieldForm {
    pub fn item_mut(&mut self, code: &str) -> Option<&mut ItemForm> {
        self.items.iter_mut().find(|i| i.spec.code == code)
    }
}

pub fn equipment_label(e: &Equipment) -> String {
    format!("{}  {}（{}）", e.code, e.name, e.category)
}

/// 台帳の木（顧客 › 物件 › 設備）
pub type Ledger = Vec<(Customer, Vec<(Site, Vec<Equipment>)>)>;

pub struct AppState {
    pub store: Store,
    pub masters: Masters,
    pub today: NaiveDate,
    // 一覧（refresh_all で作り直す）
    pub schedule: Vec<ScheduleRow>,
    pub due_filter: DueFilter,
    pub ledger: Ledger,
    pub equipments: Vec<Equipment>,
    pub inspections: Vec<Inspection>,
    pub candidates: Vec<EstimateCandidate>,
    pub kpi: Kpi,
    // フォーム
    pub equipment_form: Option<EquipmentForm>,
    pub field: Option<FieldForm>,
    pub report_code: Option<String>,
    pub report: Option<ReportDraft>,
    pub report_body: String,
    pub status: String,
}

impl AppState {
    pub fn new(store: Store, masters: Masters, today: NaiveDate) -> Result<AppState> {
        let mut s = AppState {
            store,
            masters,
            today,
            schedule: Vec::new(),
            due_filter: DueFilter::All,
            ledger: Vec::new(),
            equipments: Vec::new(),
            inspections: Vec::new(),
            candidates: Vec::new(),
            kpi: Kpi::default(),
            equipment_form: None,
            field: None,
            report_code: None,
            report: None,
            report_body: String::new(),
            status: String::new(),
        };
        s.refresh_all()?;
        Ok(s)
    }

    // ------------------------------------------------------------------
    // 更新
    // ------------------------------------------------------------------

    pub fn refresh_all(&mut self) -> Result<()> {
        self.schedule = build_schedule(&self.store, &self.masters, self.today)?;
        self.equipments = self.store.equipments(None)?;
        self.inspections = self.store.inspections()?;
        self.candidates = draft::estimate_candidates(&self.store, &self.masters)?;

        self.ledger.clear();
        for customer in self.store.customers()? {
            let mut sites = Vec::new();
            for site in self.store.sites(Some(&customer.code))? {
                let eqs = self.store.equipments(Some(&site.code))?;
                sites.push((site, eqs));
            }
            self.ledger.push((customer, sites));
        }

        let (overdue, soon) = alerts(&self.schedule);
        let mut missing: Vec<String> =
            draft::all_missing(&self.store, &self.masters)?.into_iter().map(|m| m.inspection_code).collect();
        missing.dedup();
        self.kpi = Kpi {
            overdue,
            soon,
            review: self.inspections.iter().filter(|i| i.status == STATUS_REVIEW).count(),
            missing: missing.len(),
            estimate_total: self.candidates.iter().map(|c| c.estimated_cost).sum(),
        };
        self.status = format!(
            "データ: {}　／　設備{}台・点検{}件",
            self.store.path,
            self.equipments.len(),
            self.inspections.len()
        );

        if self.report_code.is_none() {
            self.report_code = self.inspections.first().map(|i| i.code.clone());
        }
        self.reload_report(false)
    }

    pub fn visible_schedule(&self) -> Vec<&ScheduleRow> {
        self.schedule.iter().filter(|r| self.due_filter.accepts(&r.status)).collect()
    }

    pub fn estimate_count(&self) -> usize {
        self.candidates.len()
    }

    // ------------------------------------------------------------------
    // 台帳
    // ------------------------------------------------------------------

    pub fn select_equipment(&mut self, code: &str) -> Result<()> {
        self.equipment_form = self.store.equipment(code)?.as_ref().map(EquipmentForm::from);
        Ok(())
    }

    /// 設備を保存して期限を再計算する。
    pub fn save_equipment(&mut self) -> Result<String> {
        let Some(form) = self.equipment_form.clone() else { return Err(Error::msg("設備を選んでください。")) };
        let current =
            self.store.equipment(&form.code)?.ok_or_else(|| Error::msg(format!("設備が見つかりません: {}", form.code)))?;
        let kg_text = form.refrigerant_kg.trim();
        let kg = if kg_text.is_empty() {
            Dec::ZERO
        } else {
            Dec::parse(kg_text).ok_or_else(|| Error::msg("冷媒量kg は数値で入力してください。"))?
        };
        let cycle_text = form.cycle_months.trim();
        let cycle = if cycle_text.is_empty() {
            12
        } else {
            cycle_text.parse::<i64>().map_err(|_| Error::msg("点検周期月 は整数で入力してください。"))?
        };
        let updated = Equipment {
            code: form.code.clone(),
            site_code: current.site_code,
            name: form.name.trim().into(),
            category: form.category.trim().into(),
            location: form.location.trim().into(),
            maker: form.maker.trim().into(),
            model: form.model.trim().into(),
            serial: form.serial.trim().into(),
            refrigerant: form.refrigerant.trim().into(),
            refrigerant_kg: kg,
            installed_on: parse_date(&form.installed_on),
            cycle_months: cycle,
            last_simple_on: parse_date(&form.last_simple_on),
            last_periodic_on: parse_date(&form.last_periodic_on),
            note: form.note.trim().into(),
        };
        self.store.upsert_equipment(&updated)?;
        self.refresh_all()?;
        self.select_equipment(&form.code)?;
        Ok(format!("{} を保存しました。点検期限を再計算しました。", form.code))
    }

    // ------------------------------------------------------------------
    // 現場入力
    // ------------------------------------------------------------------

    fn next_inspection_code(&self) -> String {
        let mut n = self.inspections.len() + 1;
        while self.inspections.iter().any(|i| i.code == format!("I-{n:03}")) {
            n += 1;
        }
        format!("I-{n:03}")
    }

    /// 新しい点検を作って現場入力で開く。設備を省略すると先頭の設備。
    pub fn new_inspection(&mut self, equipment_code: Option<&str>) -> Result<String> {
        let eq_code = match equipment_code {
            Some(c) => c.to_string(),
            None => self.equipments.first().map(|e| e.code.clone()).ok_or_else(|| Error::msg("先に設備を登録してください。"))?,
        };
        let insp = Inspection {
            code: self.next_inspection_code(),
            equipment_code: eq_code,
            kind: KIND_PERIODIC.into(),
            performed_on: Some(self.today),
            status: STATUS_DRAFT.into(),
            ..Inspection::default()
        };
        self.store.upsert_inspection(&insp)?;
        self.refresh_all()?;
        self.select_inspection(&insp.code)?;
        Ok(insp.code)
    }

    pub fn select_inspection(&mut self, code: &str) -> Result<()> {
        let Some(insp) = self.store.inspection(code)? else {
            self.field = None;
            return Ok(());
        };
        let mut form = FieldForm {
            code: insp.code.clone(),
            equipment_code: insp.equipment_code.clone(),
            kind: insp.kind.clone(),
            performed_on: fmt_date_iso(insp.performed_on),
            technician: insp.technician.clone(),
            status: insp.status.clone(),
            memo: insp.site_memo.clone(),
            ..FieldForm::default()
        };
        self.fill_checklist(&mut form)?;
        self.field = Some(form);
        self.refresh_media()
    }

    /// 設備の種別に合わせてチェックリストを作り直す（保存済みの値は残す）。
    fn fill_checklist(&self, form: &mut FieldForm) -> Result<()> {
        let recorded = self.store.items(&form.code)?;
        let category = self.equipments.iter().find(|e| e.code == form.equipment_code).map(|e| e.category.clone());
        form.items = match category {
            Some(cat) => self
                .masters
                .checklist_for(&cat)
                .iter()
                .map(|spec| {
                    let item = recorded.iter().find(|i| i.item_code == spec.code);
                    ItemForm {
                        spec: spec.clone(),
                        result: item.map(|i| i.result.clone()).unwrap_or_default(),
                        measured: item.map(|i| fmt_num(i.measured)).unwrap_or_default(),
                        note: item.map(|i| i.note.clone()).unwrap_or_default(),
                    }
                })
                .collect(),
            None => Vec::new(),
        };
        Ok(())
    }

    pub fn change_field_equipment(&mut self, code: &str) -> Result<()> {
        let Some(mut form) = self.field.take() else { return Ok(()) };
        form.equipment_code = code.to_string();
        let result = self.fill_checklist(&mut form);
        self.field = Some(form);
        result
    }

    pub fn refresh_media(&mut self) -> Result<()> {
        if let Some(form) = &mut self.field {
            form.photos = self.store.photos(&form.code)?;
            form.voices = self.store.voice_memos(&form.code)?;
        }
        Ok(())
    }

    /// 現場入力を保存し、その点検の報告書を開く。
    pub fn save_inspection(&mut self) -> Result<String> {
        let Some(form) = self.field.clone() else { return Err(Error::msg("点検を選んでください。")) };
        if form.equipment_code.is_empty() {
            return Err(Error::msg("設備を選んでください。"));
        }
        let mut items = Vec::new();
        for it in &form.items {
            let raw = it.measured.trim();
            let measured = if !raw.is_empty() && it.spec.is_number() {
                Some(Dec::parse(raw).ok_or_else(|| Error::msg(format!("{} の測定値は数値で入力してください。", it.spec.name)))?)
            } else {
                None
            };
            let result = it.result.trim().to_string();
            let note = it.note.trim().to_string();
            if result.is_empty() && measured.is_none() && note.is_empty() {
                continue; // 何も入っていない項目は保存しない（未入力として扱う）
            }
            items.push(InspectionItem {
                inspection_code: form.code.clone(),
                item_code: it.spec.code.clone(),
                result,
                measured,
                note,
            });
        }
        let mut insp = self.store.inspection(&form.code)?.ok_or_else(|| Error::msg("点検が見つかりません。"))?;
        insp.equipment_code = form.equipment_code.clone();
        insp.kind = form.kind.clone();
        insp.performed_on = parse_date(&form.performed_on);
        insp.technician = form.technician.trim().into();
        insp.status = if form.status.is_empty() { STATUS_DRAFT.into() } else { form.status.clone() };
        insp.site_memo = form.memo.trim().into();
        self.store.upsert_inspection(&insp)?;
        self.store.replace_items(&form.code, &items)?;

        self.report_code = Some(form.code.clone());
        self.refresh_all()?;
        Ok(form.code)
    }

    pub fn add_photos(&mut self, files: &[PathBuf]) -> Result<()> {
        let Some(form) = &self.field else { return Ok(()) };
        for path in files {
            let caption = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            self.store.add_photo(&Photo {
                inspection_code: form.code.clone(),
                file_path: path.display().to_string(),
                caption,
                item_code: String::new(),
            })?;
        }
        self.refresh_media()
    }

    pub fn remove_photo(&mut self, index: usize) -> Result<()> {
        let Some(form) = &self.field else { return Ok(()) };
        if let Some(p) = form.photos.get(index) {
            self.store.delete_photo(&form.code, &p.file_path)?;
        }
        self.refresh_media()
    }

    pub fn add_voice(&mut self, path: &Path) -> Result<()> {
        let Some(form) = &self.field else { return Ok(()) };
        self.store.add_voice_memo(&VoiceMemo {
            inspection_code: form.code.clone(),
            file_path: path.display().to_string(),
            transcript: String::new(),
        })?;
        self.refresh_media()
    }

    // ------------------------------------------------------------------
    // 報告書
    // ------------------------------------------------------------------

    /// 報告書タブの点検を選ぶ。
    pub fn select_report(&mut self, code: &str) -> Result<()> {
        self.report_code = Some(code.to_string());
        self.reload_report(false)
    }

    fn reload_report(&mut self, regenerate: bool) -> Result<()> {
        let Some(code) = self.report_code.clone() else {
            self.report = None;
            self.report_body.clear();
            return Ok(());
        };
        if self.store.inspection(&code)?.is_none() {
            self.report_code = None;
            self.report = None;
            self.report_body.clear();
            return Ok(());
        }
        let d = draft::build_report_draft(&self.store, &self.masters, &code, regenerate)?;
        self.report_body = d.body.clone();
        self.report = Some(d);
        Ok(())
    }

    pub fn can_confirm(&self) -> bool {
        self.report.as_ref().is_some_and(|d| d.missing.is_empty() && d.inspection.status != STATUS_FIXED)
    }

    /// 責任者が直した本文を保存する。
    pub fn save_body(&mut self) -> Result<String> {
        let Some(code) = self.report_code.clone() else { return Err(Error::msg("点検を選んでください。")) };
        let mut insp = self.store.inspection(&code)?.ok_or_else(|| Error::msg("点検が見つかりません。"))?;
        insp.report_body = self.report_body.trim().to_string();
        self.store.upsert_inspection(&insp)?;
        if let Some(d) = &mut self.report {
            d.inspection.report_body = insp.report_body.clone();
            d.body = insp.report_body.clone();
        }
        Ok(format!("{code} の本文を保存しました。"))
    }

    /// 手を入れた本文を捨てて、定型文から作り直す。
    pub fn regenerate_body(&mut self) -> Result<()> {
        let Some(code) = self.report_code.clone() else { return Ok(()) };
        let mut insp = self.store.inspection(&code)?.ok_or_else(|| Error::msg("点検が見つかりません。"))?;
        insp.report_body.clear();
        self.store.upsert_inspection(&insp)?;
        self.reload_report(true)
    }

    /// 報告書を確定する。確認者は自社情報の担当者（未設定なら「責任者」）。
    pub fn confirm_report(&mut self) -> Result<String> {
        let Some(code) = self.report_code.clone() else { return Err(Error::msg("点検を選んでください。")) };
        let d = draft::build_report_draft(&self.store, &self.masters, &code, false)?;
        if !d.missing.is_empty() {
            return Err(Error::msg("未入力の必須項目があるため確定できません。"));
        }
        let company = self.store.get_company()?;
        let person = if company.person.is_empty() { "責任者".to_string() } else { company.person };
        let mut insp = self.store.inspection(&code)?.ok_or_else(|| Error::msg("点検が見つかりません。"))?;
        insp.status = STATUS_FIXED.into();
        insp.confirmed_by = person;
        insp.confirmed_at = fmt_date_iso(Some(self.today));
        if insp.report_body.is_empty() {
            insp.report_body = self.report_body.trim().to_string();
        }
        self.store.upsert_inspection(&insp)?;
        self.refresh_all()?;
        Ok(format!("{code} を確定しました。PDFを出力できます。"))
    }

    pub fn confirm_question(&self) -> Option<String> {
        let d = self.report.as_ref()?;
        let person = d.company.person.clone();
        let person = if person.is_empty() { "責任者".to_string() } else { person };
        Some(format!(
            "{} の報告書を確定します。\n\n指摘 {}件（うち緊急 {}件）\n確認者: {person}\n\n\
             確定すると、PDFから「確認前ドラフト」の透かしが外れます。よろしいですか？",
            d.inspection.code,
            d.findings.len(),
            d.urgent_count()
        ))
    }

    /// 本文を保存してから PDF を出す。戻り値は書き出したファイル。
    pub fn export_pdf(&mut self, out_dir: &Path) -> Result<PathBuf> {
        let Some(code) = self.report_code.clone() else { return Err(Error::msg("点検を選んでください。")) };
        self.save_body()?;
        let d = draft::build_report_draft(&self.store, &self.masters, &code, false)?;
        let suffix = if d.is_draft() { "_ドラフト" } else { "" };
        let path = out_dir.join(format!("点検報告書_{code}_{}{suffix}.pdf", d.equipment.code));
        match report::build_pdf(&d, &self.masters, &path) {
            Ok(()) => Ok(path),
            Err(e) if e.0.contains("os error 32") || e.0.contains("os error 5") => {
                Err(Error::msg("同名のPDFが開かれています。閉じてから再実行してください。"))
            }
            Err(e) => Err(e),
        }
    }

    pub fn export_csv(&self, out_dir: &Path) -> Result<Vec<PathBuf>> {
        exporter::export_all(&self.store, &self.masters, out_dir, self.today)
    }
}
