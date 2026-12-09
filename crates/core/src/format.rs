//! Formatação para humanos (pt-BR: vírgula decimal, unidades binárias).

pub const KIB: u64 = 1024;
pub const MIB: u64 = 1024 * KIB;
pub const GIB: u64 = 1024 * MIB;

/// `1536` → `"1,5 KiB"`; usa vírgula decimal.
pub fn bytes(b: u64) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", units[i])
    } else {
        decimal(v, 1) + " " + units[i]
    }
}

/// Taxa em bytes/s.
pub fn rate(bps: f64) -> String {
    if bps < 1.0 {
        return "0 B/s".into();
    }
    format!("{}/s", bytes(bps as u64))
}

/// Número com `places` casas e vírgula decimal.
pub fn decimal(v: f64, places: usize) -> String {
    format!("{v:.places$}").replace('.', ",")
}

pub fn percent(v: f64) -> String {
    format!("{}%", decimal(v, if v < 10.0 { 1 } else { 0 }))
}

/// Duração em segundos para "3 h 12 min" / "45 s".
pub fn duration(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else if m > 0 {
        format!("{m} min")
    } else {
        format!("{secs} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1,5 KiB");
        assert_eq!(bytes(8 * GIB), "8,0 GiB");
        assert_eq!(bytes(200 * MIB), "200 MiB");
        assert_eq!(percent(5.25), "5,2%");
        assert_eq!(percent(55.4), "55%");
        assert_eq!(duration(3 * 3600 + 12 * 60), "3 h 12 min");
        assert_eq!(rate(0.2), "0 B/s");
    }
}
