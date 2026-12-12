//! 点検期限の計算。
//!
//! 期限の根拠（周期・対象）は rules/inspection_cycle.csv に置く。
//! 法令の頻度は機器条件で変わるため、コードに埋め込まない。

use chrono::{Datelike, NaiveDate};

use crate::Result;
use crate::db::Store;
use crate::masters::Masters;
use crate::model::{
    DUE_OVERDUE, DUE_PLANNED, DUE_SOON, DUE_SOON_DAYS, Equipment, Inspection, KIND_SIMPLE, ScheduleRow,
};

pub const BASIS_FIXED: &str = "固定";
pub const TARGET_REFRIGERANT: &str = "冷媒あり";

/// 月を足す。月末は行き先の月末に丸める（1/31 + 1か月 = 2/28）。
pub fn add_months(base: NaiveDate, months: i64) -> NaiveDate {
    let total = base.month0() as i64 + months;
    let year = base.year() as i64 + total.div_euclid(12);
    let month = total.rem_euclid(12) as u32 + 1;
    let year = year as i32;
    let mut day = base.day();
    loop {
        if let Some(d) = NaiveDate::from_ymd_opt(year, month, day) {
            return d;
        }
        day -= 1;
    }
}

pub fn due_status(days_left: i64) -> &'static str {
    if days_left < 0 {
        DUE_OVERDUE
    } else if days_left <= DUE_SOON_DAYS {
        DUE_SOON
    } else {
        DUE_PLANNED
    }
}

/// その設備・その点検種別の周期（月）。決められなければ None。
pub fn cycle_months_for(equipment: &Equipment, masters: &Masters, kind: &str) -> Option<i64> {
    let rule = masters.cycle(kind)?;
    if rule.basis == BASIS_FIXED {
        return rule.months;
    }
    if equipment.cycle_months != 0 { Some(equipment.cycle_months) } else { None }
}

/// 最終実施日 = 設備マスタの記録と、アプリに入力された点検のうち新しい方。
///
/// 紙から移してきた履歴（マスタ）と、アプリで入れた点検の両方を見る。
/// 確定前でも「点検は現地で行われている」ため、状態は問わない。
pub fn last_performed_on(equipment: &Equipment, kind: &str, inspections: &[Inspection]) -> Option<NaiveDate> {
    let master_date = if kind == KIND_SIMPLE { equipment.last_simple_on } else { equipment.last_periodic_on };
    let from_app = inspections
        .iter()
        .filter(|i| i.equipment_code == equipment.code && i.kind == kind)
        .filter_map(|i| i.performed_on);
    let latest = master_date.into_iter().chain(from_app).max();
    latest.or(equipment.installed_on)
}

pub fn next_due_for(equipment: &Equipment, masters: &Masters, kind: &str, inspections: &[Inspection]) -> Option<NaiveDate> {
    let months = cycle_months_for(equipment, masters, kind)?;
    let last = last_performed_on(equipment, kind, inspections)?;
    Some(add_months(last, months))
}

/// その点検を起点にした次回予定日。報告書の「次回のご案内」に使う。
pub fn next_due_after(inspection: &Inspection, equipment: &Equipment, masters: &Masters) -> Option<NaiveDate> {
    let months = cycle_months_for(equipment, masters, &inspection.kind)?;
    Some(add_months(inspection.performed_on?, months))
}

/// 全設備 × 全点検種別の期限一覧を、期日の近い順に返す。
pub fn build_schedule(store: &Store, masters: &Masters, today: NaiveDate) -> Result<Vec<ScheduleRow>> {
    let inspections = store.inspections()?;
    let sites = store.sites(None)?;
    let customers = store.customers()?;

    let mut rows = Vec::new();
    for equipment in store.equipments(None)? {
        let site = sites.iter().find(|s| s.code == equipment.site_code);
        let customer = site.and_then(|s| customers.iter().find(|c| c.code == s.customer_code));
        for rule in &masters.cycles {
            // 「冷媒あり」が対象の点検は、冷媒を使わない機器には出さない
            if rule.target == TARGET_REFRIGERANT && !equipment.has_refrigerant() {
                continue;
            }
            let Some(due) = next_due_for(&equipment, masters, &rule.kind, &inspections) else { continue };
            let days_left = (due - today).num_days();
            rows.push(ScheduleRow {
                due_on: due,
                equipment_code: equipment.code.clone(),
                equipment_name: equipment.name.clone(),
                site_name: site.map(|s| s.name.clone()).unwrap_or_default(),
                customer_name: customer.map(|c| c.name.clone()).unwrap_or_default(),
                kind: rule.kind.clone(),
                last_on: last_performed_on(&equipment, &rule.kind, &inspections),
                days_left,
                status: due_status(days_left).into(),
            });
        }
    }
    rows.sort_by(|a, b| (a.due_on, &a.equipment_code, &a.kind).cmp(&(b.due_on, &b.equipment_code, &b.kind)));
    Ok(rows)
}

/// (期限超過の件数, 30日以内の件数)。起動時のお知らせに使う。
pub fn alerts(rows: &[ScheduleRow]) -> (usize, usize) {
    let overdue = rows.iter().filter(|r| r.status == DUE_OVERDUE).count();
    let soon = rows.iter().filter(|r| r.status == DUE_SOON).count();
    (overdue, soon)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn add_months_rounds_month_end() {
        assert_eq!(add_months(d(2026, 1, 31), 1), d(2026, 2, 28));
        assert_eq!(add_months(d(2024, 1, 31), 1), d(2024, 2, 29));
        assert_eq!(add_months(d(2026, 8, 20), 12), d(2027, 8, 20));
        assert_eq!(add_months(d(2026, 11, 30), 3), d(2027, 2, 28));
        assert_eq!(add_months(d(2026, 6, 15), 36), d(2029, 6, 15));
    }

    #[test]
    fn status_thresholds() {
        assert_eq!(due_status(-1), DUE_OVERDUE);
        assert_eq!(due_status(0), DUE_SOON);
        assert_eq!(due_status(30), DUE_SOON);
        assert_eq!(due_status(31), DUE_PLANNED);
    }
}
