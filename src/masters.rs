//! rules/ 配下のマスタ読み込み。
//!
//! 点検項目・所見の定型文・点検周期は、顧客ごとに必ず違う。
//! コードではなく CSV とテキストに置き、納品時に書き換えるだけで合わせられるようにする。

use std::path::Path;

use crate::assets::FileSet;
use crate::csvio::parse;
use crate::dec::Dec;
use crate::model::{COND_OUT_OF_RANGE, ChecklistItem, CycleRule, FindingRule, WILDCARD};

pub const FINDING_RULES: &str = "finding_rules.csv";
pub const CYCLE_RULES: &str = "inspection_cycle.csv";
pub const REPORT_TEMPLATE: &str = "report_template.txt";

fn dec_cell(value: &str) -> Option<Dec> {
    Dec::parse(value)
}

fn int_cell(value: &str, default: i64) -> i64 {
    Dec::parse(value).map(|d| d.trunc()).unwrap_or(default)
}

fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map(|s| s.trim()).unwrap_or("")
}

#[derive(Clone, Debug, Default)]
pub struct Masters {
    /// 設備種別 → 項目（表示順）。種別は読み込み順に並ぶ。
    pub checklists: Vec<(String, Vec<ChecklistItem>)>,
    pub finding_rules: Vec<FindingRule>,
    /// 点検種別 → 周期。CSV の行順を保つ。
    pub cycles: Vec<CycleRule>,
    pub template_sections: Vec<(String, String)>,
}

impl Masters {
    pub fn load(dir: &Path) -> Result<Masters, String> {
        Masters::from_files(&FileSet::from_dir(dir, "ルールフォルダ")?)
    }

    pub fn from_files(files: &FileSet) -> Result<Masters, String> {
        let mut m = Masters::default();
        m.load_checklists(files)?;
        m.load_finding_rules(&files.text(FINDING_RULES, "所見ルール")?);
        m.load_cycles(&files.text(CYCLE_RULES, "点検周期マスタ")?);
        m.load_template(&files.text(REPORT_TEMPLATE, "報告書テンプレート")?);
        Ok(m)
    }

    fn load_checklists(&mut self, files: &FileSet) -> Result<(), String> {
        let names: Vec<&String> = files
            .files
            .iter()
            .map(|(n, _)| n)
            .filter(|n| n.starts_with("checklist_") && n.ends_with(".csv"))
            .collect();
        if names.is_empty() {
            return Err("点検項目マスタ（checklist_*.csv）がありません".into());
        }
        for name in names {
            let text = files.text(name, "点検項目マスタ")?;
            for row in parse(&text).iter().skip(1) {
                if row.len() < 9 || cell(row, 1).is_empty() {
                    continue;
                }
                let item = ChecklistItem {
                    category: cell(row, 0).into(),
                    code: cell(row, 1).into(),
                    name: cell(row, 2).into(),
                    input_type: cell(row, 3).into(),
                    unit: cell(row, 4).into(),
                    required: cell(row, 5) == "1",
                    low: dec_cell(cell(row, 6)),
                    high: dec_cell(cell(row, 7)),
                    order: int_cell(cell(row, 8), 0),
                };
                match self.checklists.iter_mut().find(|(c, _)| *c == item.category) {
                    Some((_, items)) => items.push(item),
                    None => self.checklists.push((item.category.clone(), vec![item])),
                }
            }
        }
        for (_, items) in &mut self.checklists {
            items.sort_by(|a, b| (a.order, &a.code).cmp(&(b.order, &b.code)));
        }
        Ok(())
    }

    fn load_finding_rules(&mut self, text: &str) {
        for row in parse(text).iter().skip(1) {
            if row.len() < 7 || cell(row, 0).is_empty() {
                continue;
            }
            self.finding_rules.push(FindingRule {
                item_code: cell(row, 0).into(),
                condition: cell(row, 1).into(),
                severity: cell(row, 2).into(),
                finding_template: cell(row, 3).into(),
                action: cell(row, 4).into(),
                is_estimate_candidate: cell(row, 5) == "1",
                estimated_cost: int_cell(cell(row, 6), 0),
            });
        }
    }

    fn load_cycles(&mut self, text: &str) {
        for row in parse(text).iter().skip(1) {
            if row.len() < 4 || cell(row, 0).is_empty() {
                continue;
            }
            let months = int_cell(cell(row, 2), 0);
            let rule = CycleRule {
                kind: cell(row, 0).into(),
                basis: cell(row, 1).into(),
                months: if months == 0 { None } else { Some(months) },
                target: cell(row, 3).into(),
                note: cell(row, 4).into(),
            };
            match self.cycles.iter_mut().find(|c| c.kind == rule.kind) {
                Some(slot) => *slot = rule,
                None => self.cycles.push(rule),
            }
        }
    }

    fn load_template(&mut self, text: &str) {
        let mut current: Option<String> = None;
        let mut buffer: Vec<&str> = Vec::new();
        let flush = |current: &Option<String>, buffer: &mut Vec<&str>, sections: &mut Vec<(String, String)>| {
            if let Some(name) = current {
                let body = buffer.join("\n").trim().to_string();
                match sections.iter_mut().find(|(n, _)| n == name) {
                    Some(slot) => slot.1 = body,
                    None => sections.push((name.clone(), body)),
                }
            }
            buffer.clear();
        };
        for line in text.lines() {
            if line.starts_with('#') {
                continue;
            }
            let stripped = line.trim();
            if stripped.len() > 2 && stripped.starts_with('[') && stripped.ends_with(']') {
                flush(&current, &mut buffer, &mut self.template_sections);
                current = Some(stripped[1..stripped.len() - 1].trim().to_string());
                continue;
            }
            if current.is_some() {
                buffer.push(line);
            }
        }
        flush(&current, &mut buffer, &mut self.template_sections);
    }

    // ---- 利用 -----------------------------------------------------

    pub fn checklist_for(&self, category: &str) -> &[ChecklistItem] {
        self.checklists.iter().find(|(c, _)| c == category).map(|(_, v)| v.as_slice()).unwrap_or(&[])
    }

    pub fn categories(&self) -> Vec<String> {
        self.checklists.iter().map(|(c, _)| c.clone()).collect()
    }

    pub fn cycle(&self, kind: &str) -> Option<&CycleRule> {
        self.cycles.iter().find(|c| c.kind == kind)
    }

    /// 項目コード固有のルールを優先し、無ければ「*」の共通ルールを使う。
    pub fn find_rule(&self, item_code: &str, condition: &str) -> Option<&FindingRule> {
        self.finding_rules
            .iter()
            .find(|r| r.item_code == item_code && r.condition == condition)
            .or_else(|| self.finding_rules.iter().find(|r| r.item_code == WILDCARD && r.condition == condition))
    }

    pub fn out_of_range_rule(&self, item_code: &str) -> Option<&FindingRule> {
        self.find_rule(item_code, COND_OUT_OF_RANGE)
    }

    pub fn section(&self, name: &str) -> &str {
        self.template_sections.iter().find(|(n, _)| n == name).map(|(_, b)| b.as_str()).unwrap_or("")
    }
}
