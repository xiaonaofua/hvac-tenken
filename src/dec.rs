//! 測定値・冷媒量などに使う 10 進小数。
//!
//! 浮動小数点だと「0.03」が 0.029999… になり、管理値との比較や帳票の表記がずれる。
//! 旧版（Python の Decimal）と同じ結果になるよう、整数の仮数と小数桁数で持つ。

use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Copy, Debug)]
pub struct Dec {
    mant: i128,
    scale: u32,
}

const MAX_SCALE: u32 = 18;

impl Dec {
    pub const ZERO: Dec = Dec { mant: 0, scale: 0 };

    pub fn from_int(v: i64) -> Dec {
        Dec { mant: v as i128, scale: 0 }
    }

    /// "12" "-18.5" "0.03" ".5" "1e3" などを読む。読めなければ None。
    pub fn parse(text: &str) -> Option<Dec> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        let (neg, body) = match t.as_bytes()[0] {
            b'-' => (true, &t[1..]),
            b'+' => (false, &t[1..]),
            _ => (false, t),
        };
        let (num, exp) = match body.find(['e', 'E']) {
            Some(i) => (&body[..i], Some(&body[i + 1..])),
            None => (body, None),
        };
        let (int_part, frac_part) = match num.find('.') {
            Some(i) => (&num[..i], &num[i + 1..]),
            None => (num, ""),
        };
        if int_part.is_empty() && frac_part.is_empty() {
            return None;
        }
        if !int_part.bytes().all(|b| b.is_ascii_digit()) || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut mant: i128 = 0;
        for b in int_part.bytes().chain(frac_part.bytes()) {
            mant = mant.checked_mul(10)?.checked_add((b - b'0') as i128)?;
        }
        let mut scale = frac_part.len() as i64;
        if let Some(e) = exp {
            let e: i64 = e.parse().ok()?;
            scale -= e;
        }
        while scale < 0 {
            mant = mant.checked_mul(10)?;
            scale += 1;
        }
        if scale > MAX_SCALE as i64 + 10 {
            return None;
        }
        Some(Dec { mant: if neg { -mant } else { mant }, scale: scale as u32 })
    }

    fn aligned(self, other: Dec) -> (i128, i128) {
        let s = self.scale.max(other.scale);
        let a = self.mant * 10i128.pow(s - self.scale);
        let b = other.mant * 10i128.pow(s - other.scale);
        (a, b)
    }

    pub fn is_positive(self) -> bool {
        self.mant > 0
    }

    /// 小数点以下を切り捨てた整数（Python の int(Decimal) と同じ。0 方向へ丸める）。
    pub fn trunc(self) -> i64 {
        (self.mant / 10i128.pow(self.scale)) as i64
    }

    /// 末尾の 0 を落とした形（8.0→"8"、0.030→"0.03"）。報告書・画面の表記に使う。
    pub fn normalized(self) -> String {
        let mut m = self.mant;
        let mut s = self.scale;
        while s > 0 && m % 10 == 0 {
            m /= 10;
            s -= 1;
        }
        Dec { mant: m, scale: s }.to_string()
    }
}

impl PartialEq for Dec {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Dec {}
impl PartialOrd for Dec {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Dec {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b) = self.aligned(*other);
        a.cmp(&b)
    }
}

/// 入力されたときの桁数のまま出す（"27.0" は "27.0"）。DB への保存用。
impl fmt::Display for Dec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let neg = self.mant < 0;
        let digits = self.mant.unsigned_abs().to_string();
        let s = self.scale as usize;
        let body = if s == 0 {
            digits
        } else if digits.len() > s {
            format!("{}.{}", &digits[..digits.len() - s], &digits[digits.len() - s..])
        } else {
            format!("0.{}{}", "0".repeat(s - digits.len()), digits)
        };
        if neg && self.mant != 0 {
            write!(f, "-{body}")
        } else {
            write!(f, "{body}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format() {
        assert_eq!(Dec::parse("27.0").unwrap().to_string(), "27.0");
        assert_eq!(Dec::parse("27.0").unwrap().normalized(), "27");
        assert_eq!(Dec::parse("0.03").unwrap().normalized(), "0.03");
        assert_eq!(Dec::parse("-18.5").unwrap().normalized(), "-18.5");
        assert_eq!(Dec::parse("100").unwrap().normalized(), "100");
        assert_eq!(Dec::parse(".5").unwrap().normalized(), "0.5");
        assert_eq!(Dec::parse("1e3").unwrap().normalized(), "1000");
        assert_eq!(Dec::parse("-0.0").unwrap().normalized(), "0");
        assert!(Dec::parse("abc").is_none());
        assert!(Dec::parse("1.2.3").is_none());
        assert!(Dec::parse("").is_none());
        assert!(Dec::parse("-").is_none());
    }

    #[test]
    fn compare() {
        assert!(Dec::parse("0.03").unwrap() < Dec::parse("0.05").unwrap());
        assert!(Dec::parse("2.45").unwrap() > Dec::parse("2.2").unwrap());
        assert_eq!(Dec::parse("2.20").unwrap(), Dec::parse("2.2").unwrap());
        assert!(Dec::parse("-30").unwrap() < Dec::parse("-18.5").unwrap());
        assert_eq!(Dec::parse("12.9").unwrap().trunc(), 12);
        assert_eq!(Dec::parse("-12.9").unwrap().trunc(), -12);
    }
}
