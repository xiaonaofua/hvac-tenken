//! データ構造と語彙の定義。
//!
//! 現場・事務が実際に使う日本語をそのまま値にしている。
//! 画面と帳票で言い換えが起きると、確認作業でミスが出るため。

use chrono::{Datelike, NaiveDate};

use crate::dec::Dec;

// 点検項目の結果
pub const RESULT_OK: &str = "良";
pub const RESULT_WATCH: &str = "要注意";
pub const RESULT_NG: &str = "異常";
pub const RESULT_NA: &str = "対象外";
pub const RESULT_CHOICES: [&str; 4] = [RESULT_OK, RESULT_WATCH, RESULT_NG, RESULT_NA];

// 指摘の重要度（左ほど重い。見積候補の並び順にも使う）
pub const SEV_URGENT: &str = "緊急";
pub const SEV_REPAIR: &str = "要修理";
pub const SEV_WATCH: &str = "経過観察";
pub const SEVERITY_ORDER: [&str; 3] = [SEV_URGENT, SEV_REPAIR, SEV_WATCH];

// 点検の状態。ルールは下書きまで。「確定」は必ず人が押す。
pub const STATUS_DRAFT: &str = "入力中";
pub const STATUS_REVIEW: &str = "確認待ち";
pub const STATUS_FIXED: &str = "確定";
pub const STATUS_CHOICES: [&str; 3] = [STATUS_DRAFT, STATUS_REVIEW, STATUS_FIXED];

// 期限の状態
pub const DUE_OVERDUE: &str = "期限超過";
pub const DUE_SOON: &str = "30日以内";
pub const DUE_PLANNED: &str = "予定";
pub const DUE_SOON_DAYS: i64 = 30;

// 点検種別
pub const KIND_SIMPLE: &str = "簡易点検";
pub const KIND_PERIODIC: &str = "定期点検";

// 入力種別
pub const INPUT_CHOICE: &str = "選択";
pub const INPUT_NUMBER: &str = "数値";
pub const INPUT_TEXT: &str = "文字";

// 判定条件（finding_rules.csv の「条件」列）
pub const COND_OUT_OF_RANGE: &str = "範囲外";
pub const WILDCARD: &str = "*";

/// 測定値・管理値を報告書に載せる形にする。8.0→"8"、0.03→"0.03"。
pub fn fmt_num(value: Option<Dec>) -> String {
    value.map(|d| d.normalized()).unwrap_or_default()
}

/// 顧客に出す文面用。2026-08-20 → 2026年8月20日。
pub fn fmt_date_ja(value: Option<NaiveDate>) -> String {
    match value {
        Some(d) => format!("{}年{}月{}日", d.year(), d.month(), d.day()),
        None => String::new(),
    }
}

pub fn fmt_date_iso(value: Option<NaiveDate>) -> String {
    value.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// 1234567 → "1,234,567"
pub fn fmt_yen(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if value < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// "2026-08-20" / "2026/08/20" を日付にする。読めなければ None。
pub fn parse_date(text: &str) -> Option<NaiveDate> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(t, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(t, "%Y/%m/%d"))
        .ok()
}

// ---------------------------------------------------------------------------
// 台帳
// ---------------------------------------------------------------------------

/// 自社情報。報告書の差出人になる。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Company {
    pub name: String,
    pub postal_code: String,
    pub address: String,
    pub phone: String,
    pub fax: String,
    pub person: String,
    pub registration_no: String,
}

impl Company {
    /// 画面・CSV の見出し（日本語）と項目の対応。
    pub const LABELS: [&'static str; 7] = ["自社名", "郵便番号", "住所", "電話", "FAX", "担当", "登録番号"];

    pub fn get(&self, label: &str) -> Option<&String> {
        Some(match label {
            "自社名" => &self.name,
            "郵便番号" => &self.postal_code,
            "住所" => &self.address,
            "電話" => &self.phone,
            "FAX" => &self.fax,
            "担当" => &self.person,
            "登録番号" => &self.registration_no,
            _ => return None,
        })
    }

    pub fn set(&mut self, label: &str, value: String) -> bool {
        let slot = match label {
            "自社名" => &mut self.name,
            "郵便番号" => &mut self.postal_code,
            "住所" => &mut self.address,
            "電話" => &mut self.phone,
            "FAX" => &mut self.fax,
            "担当" => &mut self.person,
            "登録番号" => &mut self.registration_no,
            _ => return false,
        };
        *slot = value;
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Customer {
    pub code: String,
    pub name: String,
    pub contact_person: String,
    pub phone: String,
    pub address: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Site {
    pub code: String,
    pub customer_code: String,
    pub name: String,
    pub address: String,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Equipment {
    pub code: String,
    pub site_code: String,
    pub name: String,
    /// 空調 / 冷凍冷蔵
    pub category: String,
    pub location: String,
    pub maker: String,
    pub model: String,
    pub serial: String,
    pub refrigerant: String,
    pub refrigerant_kg: Dec,
    pub installed_on: Option<NaiveDate>,
    pub cycle_months: i64,
    pub last_simple_on: Option<NaiveDate>,
    pub last_periodic_on: Option<NaiveDate>,
    pub note: String,
}

impl Default for Equipment {
    fn default() -> Self {
        Equipment {
            code: String::new(),
            site_code: String::new(),
            name: String::new(),
            category: String::new(),
            location: String::new(),
            maker: String::new(),
            model: String::new(),
            serial: String::new(),
            refrigerant: String::new(),
            refrigerant_kg: Dec::ZERO,
            installed_on: None,
            cycle_months: 12,
            last_simple_on: None,
            last_periodic_on: None,
            note: String::new(),
        }
    }
}

impl Equipment {
    /// 冷媒を使う機器か。フロン法の点検対象かどうかの判定に使う。
    pub fn has_refrigerant(&self) -> bool {
        !self.refrigerant.is_empty() && self.refrigerant_kg.is_positive()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inspection {
    pub code: String,
    pub equipment_code: String,
    pub kind: String,
    pub performed_on: Option<NaiveDate>,
    pub technician: String,
    pub status: String,
    pub site_memo: String,
    pub voice_transcript: String,
    pub confirmed_by: String,
    pub confirmed_at: String,
    /// 責任者が手を入れた報告書本文。空ならテンプレートから作り直す。
    pub report_body: String,
}

impl Default for Inspection {
    fn default() -> Self {
        Inspection {
            code: String::new(),
            equipment_code: String::new(),
            kind: KIND_PERIODIC.into(),
            performed_on: None,
            technician: String::new(),
            status: STATUS_DRAFT.into(),
            site_memo: String::new(),
            voice_transcript: String::new(),
            confirmed_by: String::new(),
            confirmed_at: String::new(),
            report_body: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InspectionItem {
    pub inspection_code: String,
    pub item_code: String,
    pub result: String,
    pub measured: Option<Dec>,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Photo {
    pub inspection_code: String,
    pub file_path: String,
    pub caption: String,
    pub item_code: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoiceMemo {
    pub inspection_code: String,
    pub file_path: String,
    pub transcript: String,
}

// ---------------------------------------------------------------------------
// マスタ（rules/ から読む）
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ChecklistItem {
    pub category: String,
    pub code: String,
    pub name: String,
    pub input_type: String,
    pub unit: String,
    pub required: bool,
    pub low: Option<Dec>,
    pub high: Option<Dec>,
    pub order: i64,
}

impl ChecklistItem {
    pub fn is_number(&self) -> bool {
        self.input_type == INPUT_NUMBER
    }

    pub fn out_of_range(&self, measured: Option<Dec>) -> bool {
        let Some(m) = measured else { return false };
        if !self.is_number() {
            return false;
        }
        if let Some(low) = self.low
            && m < low
        {
            return true;
        }
        if let Some(high) = self.high
            && m > high
        {
            return true;
        }
        false
    }

    /// 「0.05〜0.45MPa」の形。管理値が無ければ空。
    pub fn limits_label(&self) -> String {
        if self.low.is_none() && self.high.is_none() {
            return String::new();
        }
        format!("{}〜{}{}", fmt_num(self.low), fmt_num(self.high), self.unit)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FindingRule {
    /// 項目コード、または "*"
    pub item_code: String,
    /// 異常 / 要注意 / 範囲外
    pub condition: String,
    pub severity: String,
    pub finding_template: String,
    pub action: String,
    pub is_estimate_candidate: bool,
    pub estimated_cost: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CycleRule {
    pub kind: String,
    /// 固定 / 設備ごと
    pub basis: String,
    pub months: Option<i64>,
    pub target: String,
    pub note: String,
}

// ---------------------------------------------------------------------------
// 生成物
// ---------------------------------------------------------------------------

/// 指摘事項。ルールと定型文だけで作る下書きであり、確定は人が行う。
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub inspection_code: String,
    pub item_code: String,
    pub severity: String,
    pub finding: String,
    pub action: String,
    pub is_estimate_candidate: bool,
    pub estimated_cost: i64,
}

impl Finding {
    pub fn as_row(&self) -> Vec<String> {
        vec![
            self.inspection_code.clone(),
            self.item_code.clone(),
            self.severity.clone(),
            self.finding.clone(),
            self.action.clone(),
            if self.is_estimate_candidate { "1" } else { "0" }.into(),
            self.estimated_cost.to_string(),
        ]
    }
}

/// 必須なのに入力されていない項目。報告書を確定させる前に潰す。
#[derive(Clone, Debug, PartialEq)]
pub struct MissingItem {
    pub inspection_code: String,
    pub item_code: String,
    pub item_name: String,
}

impl MissingItem {
    pub fn as_row(&self) -> Vec<String> {
        vec![self.inspection_code.clone(), self.item_code.clone(), self.item_name.clone()]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScheduleRow {
    pub due_on: NaiveDate,
    pub equipment_code: String,
    pub equipment_name: String,
    pub site_name: String,
    pub customer_name: String,
    pub kind: String,
    pub last_on: Option<NaiveDate>,
    pub days_left: i64,
    pub status: String,
}

impl ScheduleRow {
    pub fn as_row(&self) -> Vec<String> {
        vec![
            fmt_date_iso(Some(self.due_on)),
            self.equipment_code.clone(),
            self.equipment_name.clone(),
            self.site_name.clone(),
            self.customer_name.clone(),
            self.kind.clone(),
            fmt_date_iso(self.last_on),
            self.days_left.to_string(),
            self.status.clone(),
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EstimateCandidate {
    pub severity: String,
    pub inspection_code: String,
    pub customer_name: String,
    pub site_name: String,
    pub equipment_code: String,
    pub equipment_name: String,
    pub item_code: String,
    pub finding: String,
    pub action: String,
    pub estimated_cost: i64,
}

impl EstimateCandidate {
    pub fn as_row(&self) -> Vec<String> {
        vec![
            self.severity.clone(),
            self.inspection_code.clone(),
            self.customer_name.clone(),
            self.site_name.clone(),
            self.equipment_code.clone(),
            self.equipment_name.clone(),
            self.item_code.clone(),
            self.finding.clone(),
            self.action.clone(),
            self.estimated_cost.to_string(),
        ]
    }
}

/// 1件の点検に対する報告書ドラフト一式。
#[derive(Clone, Debug)]
pub struct ReportDraft {
    pub inspection: Inspection,
    pub equipment: Equipment,
    pub site: Option<Site>,
    pub customer: Option<Customer>,
    pub company: Company,
    pub items: Vec<InspectionItem>,
    pub findings: Vec<Finding>,
    pub missing: Vec<MissingItem>,
    pub photos: Vec<Photo>,
    pub body: String,
    pub next_due_on: Option<NaiveDate>,
}

impl ReportDraft {
    /// 必須項目が埋まっていれば確定に進める。
    pub fn is_ready(&self) -> bool {
        self.missing.is_empty()
    }

    pub fn urgent_count(&self) -> usize {
        self.findings.iter().filter(|f| f.severity == SEV_URGENT).count()
    }

    pub fn is_draft(&self) -> bool {
        self.inspection.status != STATUS_FIXED
    }

    /// 見積対象の概算合計
    pub fn estimate_total(&self) -> i64 {
        self.findings.iter().filter(|f| f.is_estimate_candidate).map(|f| f.estimated_cost).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_yen(271000), "271,000");
        assert_eq!(fmt_yen(0), "0");
        assert_eq!(fmt_yen(1234567), "1,234,567");
        assert_eq!(fmt_date_ja(parse_date("2026-08-20")), "2026年8月20日");
        assert_eq!(fmt_date_iso(parse_date("2026/8/2")), "2026-08-02");
        assert_eq!(parse_date("あ"), None);
    }
}
