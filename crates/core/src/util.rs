use std::fs;
use std::path::Path;

/// Lê um arquivo de texto; `None` se não existir ou não tiver permissão.
pub fn read_opt(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// Lê um inteiro de um arquivo de uma linha (formato comum em `/sys`).
pub fn read_u64(path: impl AsRef<Path>) -> Option<u64> {
    read_opt(path)?.trim().parse().ok()
}

pub fn read_i64(path: impl AsRef<Path>) -> Option<i64> {
    read_opt(path)?.trim().parse().ok()
}

pub fn read_trim(path: impl AsRef<Path>) -> Option<String> {
    read_opt(path).map(|s| s.trim().to_string())
}

/// Divide uma linha `Chave:   valor kB` em (`Chave`, valor em bytes).
/// Valores sem unidade são devolvidos como estão.
pub fn parse_kv_kb(line: &str) -> Option<(&str, u64)> {
    let (k, rest) = line.split_once(':')?;
    let mut it = rest.split_whitespace();
    let v: u64 = it.next()?.parse().ok()?;
    let mult = match it.next() {
        Some("kB") => 1024,
        _ => 1,
    };
    Some((k.trim(), v * mult))
}

/// Segundos desde a época Unix (relógio de parede).
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Diretório home do usuário atual.
pub fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(Into::into)
}

/// Executa um programa e devolve stdout se terminar com sucesso.
pub fn run_capture(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if out.status.success() {
        String::from_utf8(out.stdout).ok()
    } else {
        None
    }
}

/// Procura um executável no `PATH`.
pub fn which(program: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kv_kb() {
        assert_eq!(
            parse_kv_kb("MemTotal:       11893456 kB"),
            Some(("MemTotal", 11893456 * 1024))
        );
        assert_eq!(parse_kv_kb("HugePages_Total:       0"), Some(("HugePages_Total", 0)));
        assert_eq!(parse_kv_kb("lixo"), None);
    }
}
