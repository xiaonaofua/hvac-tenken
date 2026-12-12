//! 報告書ドラフトの生成（ルール＋定型文のみ。外部通信なし）。
//!
//! ここは「判断者」ではなく「下書き役」に徹する。
//! 指摘の抽出条件と文面は rules/ の CSV とテキストが持ち、コードは差し込みしかしない。
//! 最終的な確定は、必ず責任者が画面で行う。

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::db::Store;
use crate::masters::Masters;
use crate::model::{
    ChecklistItem, Company, Customer, Equipment, EstimateCandidate, Finding, FindingRule, Inspection,
    InspectionItem, MissingItem, RESULT_NG, RESULT_WATCH, ReportDraft, SEV_REPAIR, SEV_URGENT, SEVERITY_ORDER,
    Site, fmt_date_ja, fmt_num,
};
use crate::schedule::next_due_after;
use crate::{Error, Result};

pub const SECTION_GREETING: &str = "挨拶";
pub const SECTION_NO_FINDING: &str = "所見なし";
pub const SECTION_FINDING: &str = "所見あり";
pub const SECTION_URGENT: &str = "緊急あり";
pub const SECTION_NEXT: &str = "次回案内";
pub const SECTION_CLOSING: &str = "結び";
pub const SECTION_NOTE: &str = "注記";

/// {項目名} を置き換える。表に無い差し込みはそのまま残す（旧版と同じ）。
fn fill(template: &str, values: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (key, value) in values {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

// ---------------------------------------------------------------------------
// 指摘事項と不足項目
// ---------------------------------------------------------------------------

fn finding_values(equipment: &Equipment, spec: &ChecklistItem, item: &InspectionItem) -> Vec<(&'static str, String)> {
    vec![
        ("設備名", equipment.name.clone()),
        ("設備コード", equipment.code.clone()),
        ("設置場所", equipment.location.clone()),
        ("項目名", spec.name.clone()),
        ("項目コード", spec.code.clone()),
        ("測定値", fmt_num(item.measured)),
        ("単位", spec.unit.clone()),
        ("下限", fmt_num(spec.low)),
        ("上限", fmt_num(spec.high)),
    ]
}

fn make_finding(inspection: &Inspection, spec: &ChecklistItem, rule: &FindingRule, values: &[(&str, String)]) -> Finding {
    Finding {
        inspection_code: inspection.code.clone(),
        item_code: spec.code.clone(),
        severity: rule.severity.clone(),
        finding: fill(&rule.finding_template, values),
        action: fill(&rule.action, values),
        is_estimate_candidate: rule.is_estimate_candidate,
        estimated_cost: rule.estimated_cost,
    }
}

/// 1件の点検から指摘事項を作る。
///
/// 1項目につき、次の順で最大2件出る:
///   1. 結果が「異常」「要注意」のとき
///   2. 数値が管理値の範囲外のとき（技術者が「良」と付けていても拾う）
pub fn findings_for(masters: &Masters, equipment: &Equipment, inspection: &Inspection, items: &[InspectionItem]) -> Vec<Finding> {
    let recorded: HashMap<&str, &InspectionItem> = items.iter().map(|i| (i.item_code.as_str(), i)).collect();
    let mut findings = Vec::new();

    for spec in masters.checklist_for(&equipment.category) {
        let Some(item) = recorded.get(spec.code.as_str()) else { continue };
        let values = finding_values(equipment, spec, item);

        if (item.result == RESULT_NG || item.result == RESULT_WATCH)
            && let Some(rule) = masters.find_rule(&spec.code, &item.result)
        {
            findings.push(make_finding(inspection, spec, rule, &values));
        }
        if spec.out_of_range(item.measured)
            && let Some(rule) = masters.out_of_range_rule(&spec.code)
        {
            findings.push(make_finding(inspection, spec, rule, &values));
        }
    }
    findings
}

/// 必須なのに埋まっていない項目。数値項目は測定値、選択項目は結果で判定する。
pub fn missing_for(masters: &Masters, equipment: &Equipment, inspection: &Inspection, items: &[InspectionItem]) -> Vec<MissingItem> {
    let recorded: HashMap<&str, &InspectionItem> = items.iter().map(|i| (i.item_code.as_str(), i)).collect();
    masters
        .checklist_for(&equipment.category)
        .iter()
        .filter(|spec| spec.required)
        .filter(|spec| {
            let item = recorded.get(spec.code.as_str());
            if spec.is_number() {
                item.is_none_or(|i| i.measured.is_none())
            } else {
                item.is_none_or(|i| i.result.is_empty())
            }
        })
        .map(|spec| MissingItem {
            inspection_code: inspection.code.clone(),
            item_code: spec.code.clone(),
            item_name: spec.name.clone(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 報告書本文
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn report_values(
    company: &Company,
    customer: Option<&Customer>,
    site: Option<&Site>,
    equipment: &Equipment,
    inspection: &Inspection,
    items: &[InspectionItem],
    findings: &[Finding],
    next_due: Option<NaiveDate>,
) -> Vec<(&'static str, String)> {
    let action_needed = findings.iter().filter(|f| f.severity == SEV_URGENT || f.severity == SEV_REPAIR).count();
    vec![
        ("顧客名", customer.map(|c| c.name.clone()).unwrap_or_default()),
        ("物件名", site.map(|s| s.name.clone()).unwrap_or_default()),
        ("物件住所", site.map(|s| s.address.clone()).unwrap_or_default()),
        ("設備名", equipment.name.clone()),
        ("設備コード", equipment.code.clone()),
        ("設置場所", equipment.location.clone()),
        ("メーカー", equipment.maker.clone()),
        ("型式", equipment.model.clone()),
        ("冷媒種別", equipment.refrigerant.clone()),
        ("冷媒量", fmt_num(Some(equipment.refrigerant_kg))),
        ("点検種別", inspection.kind.clone()),
        ("実施日", fmt_date_ja(inspection.performed_on)),
        ("技術者", inspection.technician.clone()),
        ("次回点検予定日", fmt_date_ja(next_due)),
        ("点検項目数", items.len().to_string()),
        ("指摘件数", findings.len().to_string()),
        ("要対応件数", action_needed.to_string()),
        ("自社名", company.name.clone()),
        ("自社電話", company.phone.clone()),
        ("自社担当", company.person.clone()),
    ]
}

/// 定型文セクションを、点検結果に応じて選んでつなぐ。
pub fn build_body(masters: &Masters, values: &[(&str, String)], findings: &[Finding], next_due: Option<NaiveDate>) -> String {
    let mut names = vec![SECTION_GREETING];
    if findings.is_empty() {
        names.push(SECTION_NO_FINDING);
    } else {
        names.push(SECTION_FINDING);
        if findings.iter().any(|f| f.severity == SEV_URGENT) {
            names.push(SECTION_URGENT);
        }
    }
    if next_due.is_some() {
        names.push(SECTION_NEXT);
    }
    names.extend([SECTION_CLOSING, SECTION_NOTE]);

    names
        .into_iter()
        .map(|n| masters.section(n))
        .filter(|t| !t.is_empty())
        .map(|t| fill(t, values))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// 報告書ドラフトを組み立てる。
///
/// 責任者が本文に手を入れて保存していれば、そちらを使う（勝手に上書きしない）。
/// regenerate=true のときだけ、テンプレートから作り直す。
pub fn build_report_draft(store: &Store, masters: &Masters, inspection_code: &str, regenerate: bool) -> Result<ReportDraft> {
    let inspection = store
        .inspection(inspection_code)?
        .ok_or_else(|| Error::msg(format!("点検が見つかりません: {inspection_code}")))?;
    let equipment = store
        .equipment(&inspection.equipment_code)?
        .ok_or_else(|| Error::msg(format!("設備が見つかりません: {}", inspection.equipment_code)))?;
    let site = store.site(&equipment.site_code)?;
    let customer = match &site {
        Some(s) => store.customer(&s.customer_code)?,
        None => None,
    };
    let company = store.get_company()?;

    let items = store.items(inspection_code)?;
    let findings = findings_for(masters, &equipment, &inspection, &items);
    let missing = missing_for(masters, &equipment, &inspection, &items);
    let next_due = next_due_after(&inspection, &equipment, masters);

    let body = if !inspection.report_body.is_empty() && !regenerate {
        inspection.report_body.clone()
    } else {
        let values = report_values(&company, customer.as_ref(), site.as_ref(), &equipment, &inspection, &items, &findings, next_due);
        build_body(masters, &values, &findings, next_due)
    };
    let photos = store.photos(inspection_code)?;

    Ok(ReportDraft { inspection, equipment, site, customer, company, items, findings, missing, photos, body, next_due_on: next_due })
}

// ---------------------------------------------------------------------------
// 全件まとめ
// ---------------------------------------------------------------------------

pub fn all_findings(store: &Store, masters: &Masters) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    for inspection in store.inspections()? {
        let Some(equipment) = store.equipment(&inspection.equipment_code)? else { continue };
        out.extend(findings_for(masters, &equipment, &inspection, &store.items(&inspection.code)?));
    }
    Ok(out)
}

pub fn all_missing(store: &Store, masters: &Masters) -> Result<Vec<MissingItem>> {
    let mut out = Vec::new();
    for inspection in store.inspections()? {
        let Some(equipment) = store.equipment(&inspection.equipment_code)? else { continue };
        out.extend(missing_for(masters, &equipment, &inspection, &store.items(&inspection.code)?));
    }
    Ok(out)
}

/// 異常から修理・更新の見積候補へ引き渡す一覧。
///
/// 重要度の重い順、同じ重要度なら金額の大きい順。営業が上から順に当たれる並びにする。
pub fn estimate_candidates(store: &Store, masters: &Masters) -> Result<Vec<EstimateCandidate>> {
    let sites = store.sites(None)?;
    let customers = store.customers()?;
    let equipments = store.equipments(None)?;
    let inspections = store.inspections()?;

    let mut out = Vec::new();
    for finding in all_findings(store, masters)? {
        if !finding.is_estimate_candidate {
            continue;
        }
        let inspection = inspections.iter().find(|i| i.code == finding.inspection_code);
        let equipment = inspection.and_then(|i| equipments.iter().find(|e| e.code == i.equipment_code));
        let site = equipment.and_then(|e| sites.iter().find(|s| s.code == e.site_code));
        let customer = site.and_then(|s| customers.iter().find(|c| c.code == s.customer_code));
        out.push(EstimateCandidate {
            severity: finding.severity,
            inspection_code: finding.inspection_code,
            customer_name: customer.map(|c| c.name.clone()).unwrap_or_default(),
            site_name: site.map(|s| s.name.clone()).unwrap_or_default(),
            equipment_code: equipment.map(|e| e.code.clone()).unwrap_or_default(),
            equipment_name: equipment.map(|e| e.name.clone()).unwrap_or_default(),
            item_code: finding.item_code,
            finding: finding.finding,
            action: finding.action,
            estimated_cost: finding.estimated_cost,
        });
    }

    let rank = |sev: &str| SEVERITY_ORDER.iter().position(|s| *s == sev).unwrap_or(SEVERITY_ORDER.len());
    out.sort_by(|a, b| {
        (rank(&a.severity), -a.estimated_cost, &a.inspection_code, &a.item_code)
            .cmp(&(rank(&b.severity), -b.estimated_cost, &b.inspection_code, &b.item_code))
    });
    Ok(out)
}
