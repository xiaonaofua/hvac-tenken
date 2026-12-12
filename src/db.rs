//! ローカル SQLite の保管庫。
//!
//! 顧客の PC 内だけにデータを置く。ネットワーク送信は行わない。
//! 表の形は旧版（Python）と同じなので、旧版の data\tenken.db をそのまま開ける。

use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::dec::Dec;
use crate::model::{
    Company, Customer, Equipment, Inspection, InspectionItem, Photo, Site, VoiceMemo, parse_date,
};

pub type DbResult<T> = Result<T, rusqlite::Error>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS company (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS customer (
    code TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    contact_person TEXT DEFAULT '',
    phone TEXT DEFAULT '',
    address TEXT DEFAULT '',
    note TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS site (
    code TEXT PRIMARY KEY,
    customer_code TEXT NOT NULL,
    name TEXT NOT NULL,
    address TEXT DEFAULT '',
    note TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS equipment (
    code TEXT PRIMARY KEY,
    site_code TEXT NOT NULL,
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    location TEXT DEFAULT '',
    maker TEXT DEFAULT '',
    model TEXT DEFAULT '',
    serial TEXT DEFAULT '',
    refrigerant TEXT DEFAULT '',
    refrigerant_kg TEXT DEFAULT '0',
    installed_on TEXT,
    cycle_months INTEGER DEFAULT 12,
    last_simple_on TEXT,
    last_periodic_on TEXT,
    note TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS inspection (
    code TEXT PRIMARY KEY,
    equipment_code TEXT NOT NULL,
    kind TEXT NOT NULL,
    performed_on TEXT,
    technician TEXT DEFAULT '',
    status TEXT NOT NULL,
    site_memo TEXT DEFAULT '',
    voice_transcript TEXT DEFAULT '',
    confirmed_by TEXT DEFAULT '',
    confirmed_at TEXT DEFAULT '',
    report_body TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS inspection_item (
    inspection_code TEXT NOT NULL,
    item_code TEXT NOT NULL,
    result TEXT DEFAULT '',
    measured TEXT,
    note TEXT DEFAULT '',
    PRIMARY KEY (inspection_code, item_code)
);
CREATE TABLE IF NOT EXISTS photo (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    inspection_code TEXT NOT NULL,
    file_path TEXT NOT NULL,
    caption TEXT DEFAULT '',
    item_code TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS voice_memo (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    inspection_code TEXT NOT NULL,
    file_path TEXT NOT NULL,
    transcript TEXT DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_site_customer ON site(customer_code);
CREATE INDEX IF NOT EXISTS idx_equipment_site ON equipment(site_code);
CREATE INDEX IF NOT EXISTS idx_inspection_equipment ON inspection(equipment_code);
CREATE INDEX IF NOT EXISTS idx_item_inspection ON inspection_item(inspection_code);
CREATE INDEX IF NOT EXISTS idx_photo_inspection ON photo(inspection_code);
CREATE INDEX IF NOT EXISTS idx_voice_inspection ON voice_memo(inspection_code);
";

fn iso(value: Option<NaiveDate>) -> Option<String> {
    value.map(|d| d.format("%Y-%m-%d").to_string())
}

/// NULL を空文字として読む（旧版の DB には NULL が入っていることがある）。
fn text(row: &Row, col: &str) -> DbResult<String> {
    Ok(row.get::<_, Option<String>>(col)?.unwrap_or_default())
}

fn date(row: &Row, col: &str) -> DbResult<Option<NaiveDate>> {
    Ok(row.get::<_, Option<String>>(col)?.and_then(|s| parse_date(&s)))
}

/// SQLite への読み書き。画面もテストもここだけを触る。
pub struct Store {
    conn: Connection,
    pub path: String,
}

impl Store {
    pub fn open(path: &Path) -> DbResult<Store> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store { conn, path: path.display().to_string() })
    }

    pub fn memory() -> DbResult<Store> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Store { conn, path: ":memory:".into() })
    }

    // ---- 自社 ------------------------------------------------------
    pub fn save_company(&self, company: &Company) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        for label in Company::LABELS {
            tx.execute(
                "INSERT INTO company(key, value) VALUES(?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![label, company.get(label).cloned().unwrap_or_default()],
            )?;
        }
        tx.commit()
    }

    pub fn get_company(&self) -> DbResult<Company> {
        let mut company = Company::default();
        let mut stmt = self.conn.prepare("SELECT key, value FROM company")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            company.set(&k, v);
        }
        Ok(company)
    }

    // ---- 顧客 ------------------------------------------------------
    pub fn upsert_customer(&self, c: &Customer) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO customer(code, name, contact_person, phone, address, note) \
             VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(code) DO UPDATE SET \
             name=excluded.name, contact_person=excluded.contact_person, phone=excluded.phone, \
             address=excluded.address, note=excluded.note",
            params![c.code, c.name, c.contact_person, c.phone, c.address, c.note],
        )?;
        Ok(())
    }

    fn customer_from_row(r: &Row) -> DbResult<Customer> {
        Ok(Customer {
            code: text(r, "code")?,
            name: text(r, "name")?,
            contact_person: text(r, "contact_person")?,
            phone: text(r, "phone")?,
            address: text(r, "address")?,
            note: text(r, "note")?,
        })
    }

    pub fn customers(&self) -> DbResult<Vec<Customer>> {
        let mut stmt = self.conn.prepare("SELECT * FROM customer ORDER BY code")?;
        stmt.query_map([], Self::customer_from_row)?.collect()
    }

    pub fn customer(&self, code: &str) -> DbResult<Option<Customer>> {
        self.conn
            .query_row("SELECT * FROM customer WHERE code=?1", [code], Self::customer_from_row)
            .optional()
    }

    // ---- 物件 ------------------------------------------------------
    pub fn upsert_site(&self, s: &Site) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO site(code, customer_code, name, address, note) VALUES(?1,?2,?3,?4,?5) \
             ON CONFLICT(code) DO UPDATE SET customer_code=excluded.customer_code, \
             name=excluded.name, address=excluded.address, note=excluded.note",
            params![s.code, s.customer_code, s.name, s.address, s.note],
        )?;
        Ok(())
    }

    fn site_from_row(r: &Row) -> DbResult<Site> {
        Ok(Site {
            code: text(r, "code")?,
            customer_code: text(r, "customer_code")?,
            name: text(r, "name")?,
            address: text(r, "address")?,
            note: text(r, "note")?,
        })
    }

    pub fn sites(&self, customer_code: Option<&str>) -> DbResult<Vec<Site>> {
        match customer_code {
            Some(c) => {
                let mut stmt = self.conn.prepare("SELECT * FROM site WHERE customer_code=?1 ORDER BY code")?;
                stmt.query_map([c], Self::site_from_row)?.collect()
            }
            None => {
                let mut stmt = self.conn.prepare("SELECT * FROM site ORDER BY code")?;
                stmt.query_map([], Self::site_from_row)?.collect()
            }
        }
    }

    pub fn site(&self, code: &str) -> DbResult<Option<Site>> {
        self.conn.query_row("SELECT * FROM site WHERE code=?1", [code], Self::site_from_row).optional()
    }

    // ---- 設備 ------------------------------------------------------
    pub fn upsert_equipment(&self, e: &Equipment) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO equipment(code, site_code, name, category, location, maker, model, serial,\
              refrigerant, refrigerant_kg, installed_on, cycle_months, last_simple_on,\
              last_periodic_on, note) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15) \
             ON CONFLICT(code) DO UPDATE SET site_code=excluded.site_code, name=excluded.name,\
              category=excluded.category, location=excluded.location, maker=excluded.maker,\
              model=excluded.model, serial=excluded.serial, refrigerant=excluded.refrigerant,\
              refrigerant_kg=excluded.refrigerant_kg, installed_on=excluded.installed_on,\
              cycle_months=excluded.cycle_months, last_simple_on=excluded.last_simple_on,\
              last_periodic_on=excluded.last_periodic_on, note=excluded.note",
            params![
                e.code,
                e.site_code,
                e.name,
                e.category,
                e.location,
                e.maker,
                e.model,
                e.serial,
                e.refrigerant,
                e.refrigerant_kg.to_string(),
                iso(e.installed_on),
                e.cycle_months,
                iso(e.last_simple_on),
                iso(e.last_periodic_on),
                e.note,
            ],
        )?;
        Ok(())
    }

    fn equipment_from_row(r: &Row) -> DbResult<Equipment> {
        let cycle: Option<i64> = r.get("cycle_months")?;
        Ok(Equipment {
            code: text(r, "code")?,
            site_code: text(r, "site_code")?,
            name: text(r, "name")?,
            category: text(r, "category")?,
            location: text(r, "location")?,
            maker: text(r, "maker")?,
            model: text(r, "model")?,
            serial: text(r, "serial")?,
            refrigerant: text(r, "refrigerant")?,
            refrigerant_kg: Dec::parse(&text(r, "refrigerant_kg")?).unwrap_or(Dec::ZERO),
            installed_on: date(r, "installed_on")?,
            cycle_months: match cycle {
                Some(c) if c != 0 => c,
                _ => 12,
            },
            last_simple_on: date(r, "last_simple_on")?,
            last_periodic_on: date(r, "last_periodic_on")?,
            note: text(r, "note")?,
        })
    }

    pub fn equipments(&self, site_code: Option<&str>) -> DbResult<Vec<Equipment>> {
        match site_code {
            Some(s) => {
                let mut stmt = self.conn.prepare("SELECT * FROM equipment WHERE site_code=?1 ORDER BY code")?;
                stmt.query_map([s], Self::equipment_from_row)?.collect()
            }
            None => {
                let mut stmt = self.conn.prepare("SELECT * FROM equipment ORDER BY code")?;
                stmt.query_map([], Self::equipment_from_row)?.collect()
            }
        }
    }

    pub fn equipment(&self, code: &str) -> DbResult<Option<Equipment>> {
        self.conn
            .query_row("SELECT * FROM equipment WHERE code=?1", [code], Self::equipment_from_row)
            .optional()
    }

    // ---- 点検 ------------------------------------------------------
    pub fn upsert_inspection(&self, i: &Inspection) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO inspection(code, equipment_code, kind, performed_on, technician, status,\
              site_memo, voice_transcript, confirmed_by, confirmed_at, report_body)\
              VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) \
             ON CONFLICT(code) DO UPDATE SET equipment_code=excluded.equipment_code,\
              kind=excluded.kind, performed_on=excluded.performed_on, technician=excluded.technician,\
              status=excluded.status, site_memo=excluded.site_memo,\
              voice_transcript=excluded.voice_transcript, confirmed_by=excluded.confirmed_by,\
              confirmed_at=excluded.confirmed_at, report_body=excluded.report_body",
            params![
                i.code,
                i.equipment_code,
                i.kind,
                iso(i.performed_on),
                i.technician,
                i.status,
                i.site_memo,
                i.voice_transcript,
                i.confirmed_by,
                i.confirmed_at,
                i.report_body,
            ],
        )?;
        Ok(())
    }

    fn inspection_from_row(r: &Row) -> DbResult<Inspection> {
        Ok(Inspection {
            code: text(r, "code")?,
            equipment_code: text(r, "equipment_code")?,
            kind: text(r, "kind")?,
            performed_on: date(r, "performed_on")?,
            technician: text(r, "technician")?,
            status: text(r, "status")?,
            site_memo: text(r, "site_memo")?,
            voice_transcript: text(r, "voice_transcript")?,
            confirmed_by: text(r, "confirmed_by")?,
            confirmed_at: text(r, "confirmed_at")?,
            report_body: text(r, "report_body")?,
        })
    }

    pub fn inspections(&self) -> DbResult<Vec<Inspection>> {
        let mut stmt = self.conn.prepare("SELECT * FROM inspection ORDER BY code")?;
        stmt.query_map([], Self::inspection_from_row)?.collect()
    }

    pub fn inspection(&self, code: &str) -> DbResult<Option<Inspection>> {
        self.conn
            .query_row("SELECT * FROM inspection WHERE code=?1", [code], Self::inspection_from_row)
            .optional()
    }

    pub fn delete_inspection(&self, code: &str) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        for table in ["inspection_item", "photo", "voice_memo"] {
            tx.execute(&format!("DELETE FROM {table} WHERE inspection_code=?1"), [code])?;
        }
        tx.execute("DELETE FROM inspection WHERE code=?1", [code])?;
        tx.commit()
    }

    // ---- 点検項目 --------------------------------------------------
    pub fn upsert_item(&self, item: &InspectionItem) -> DbResult<()> {
        self.conn.execute(
            "INSERT INTO inspection_item(inspection_code, item_code, result, measured, note) \
             VALUES(?1,?2,?3,?4,?5) ON CONFLICT(inspection_code, item_code) DO UPDATE SET \
             result=excluded.result, measured=excluded.measured, note=excluded.note",
            params![
                item.inspection_code,
                item.item_code,
                item.result,
                item.measured.map(|m| m.to_string()),
                item.note
            ],
        )?;
        Ok(())
    }

    /// 画面の入力内容でまるごと置き換える。消した項目が残らないようにする。
    pub fn replace_items(&self, inspection_code: &str, items: &[InspectionItem]) -> DbResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM inspection_item WHERE inspection_code=?1", [inspection_code])?;
        for it in items {
            tx.execute(
                "INSERT INTO inspection_item(inspection_code, item_code, result, measured, note) \
                 VALUES(?1,?2,?3,?4,?5)",
                params![it.inspection_code, it.item_code, it.result, it.measured.map(|m| m.to_string()), it.note],
            )?;
        }
        tx.commit()
    }

    pub fn items(&self, inspection_code: &str) -> DbResult<Vec<InspectionItem>> {
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM inspection_item WHERE inspection_code=?1 ORDER BY item_code")?;
        stmt.query_map([inspection_code], |r| {
            Ok(InspectionItem {
                inspection_code: text(r, "inspection_code")?,
                item_code: text(r, "item_code")?,
                result: text(r, "result")?,
                measured: r.get::<_, Option<String>>("measured")?.and_then(|s| Dec::parse(&s)),
                note: text(r, "note")?,
            })
        })?
        .collect()
    }

    // ---- 写真・音声 ------------------------------------------------
    pub fn add_photo(&self, photo: &Photo) -> DbResult<i64> {
        self.conn.execute(
            "INSERT INTO photo(inspection_code, file_path, caption, item_code) VALUES(?1,?2,?3,?4)",
            params![photo.inspection_code, photo.file_path, photo.caption, photo.item_code],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn photos(&self, inspection_code: &str) -> DbResult<Vec<Photo>> {
        let mut stmt = self.conn.prepare("SELECT * FROM photo WHERE inspection_code=?1 ORDER BY id")?;
        stmt.query_map([inspection_code], |r| {
            Ok(Photo {
                inspection_code: text(r, "inspection_code")?,
                file_path: text(r, "file_path")?,
                caption: text(r, "caption")?,
                item_code: text(r, "item_code")?,
            })
        })?
        .collect()
    }

    pub fn delete_photo(&self, inspection_code: &str, file_path: &str) -> DbResult<()> {
        self.conn.execute(
            "DELETE FROM photo WHERE inspection_code=?1 AND file_path=?2",
            params![inspection_code, file_path],
        )?;
        Ok(())
    }

    pub fn add_voice_memo(&self, memo: &VoiceMemo) -> DbResult<i64> {
        self.conn.execute(
            "INSERT INTO voice_memo(inspection_code, file_path, transcript) VALUES(?1,?2,?3)",
            params![memo.inspection_code, memo.file_path, memo.transcript],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn voice_memos(&self, inspection_code: &str) -> DbResult<Vec<VoiceMemo>> {
        let mut stmt = self.conn.prepare("SELECT * FROM voice_memo WHERE inspection_code=?1 ORDER BY id")?;
        stmt.query_map([inspection_code], |r| {
            Ok(VoiceMemo {
                inspection_code: text(r, "inspection_code")?,
                file_path: text(r, "file_path")?,
                transcript: text(r, "transcript")?,
            })
        })?
        .collect()
    }

    pub fn delete_voice_memo(&self, inspection_code: &str, file_path: &str) -> DbResult<()> {
        self.conn.execute(
            "DELETE FROM voice_memo WHERE inspection_code=?1 AND file_path=?2",
            params![inspection_code, file_path],
        )?;
        Ok(())
    }
}
