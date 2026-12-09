//! Processos: parsing de `/proc/PID/*` e agrupamento por aplicativo.

use crate::util::{parse_kv_kb, read_opt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcStatus {
    pub name: String,
    pub ppid: u32,
    pub uid: u32,
    /// Memória anônima residente (privada do processo, é o que pressiona RAM/swap).
    pub rss_anon: u64,
    pub rss_file: u64,
    pub rss_shmem: u64,
    pub vm_swap: u64,
    pub threads: u32,
}

pub fn parse_status(s: &str) -> ProcStatus {
    let mut st = ProcStatus::default();
    for line in s.lines() {
        if let Some(v) = line.strip_prefix("Name:") {
            st.name = v.trim().to_string();
            continue;
        }
        if let Some(v) = line.strip_prefix("Uid:") {
            st.uid = v.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
            continue;
        }
        if let Some((k, v)) = parse_kv_kb(line) {
            match k {
                "PPid" => st.ppid = v as u32,
                "RssAnon" => st.rss_anon = v,
                "RssFile" => st.rss_file = v,
                "RssShmem" => st.rss_shmem = v,
                "VmSwap" => st.vm_swap = v,
                "Threads" => st.threads = v as u32,
                _ => {}
            }
        }
    }
    st
}

/// `/proc/PID/io`. `write_bytes` são bytes que chegaram (ou vão chegar) ao disco.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcIo {
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub cancelled_write_bytes: u64,
}

impl ProcIo {
    /// Bytes efetivamente gravados (descontando escritas canceladas por truncate).
    pub fn written(&self) -> u64 {
        self.write_bytes.saturating_sub(self.cancelled_write_bytes)
    }
}

pub fn parse_io(s: &str) -> ProcIo {
    let mut io = ProcIo::default();
    for line in s.lines() {
        if let Some((k, v)) = parse_kv_kb(line) {
            match k {
                "read_bytes" => io.read_bytes = v,
                "write_bytes" => io.write_bytes = v,
                "cancelled_write_bytes" => io.cancelled_write_bytes = v,
                _ => {}
            }
        }
    }
    io
}

/// Campos de `/proc/PID/stat`: (utime+stime em jiffies, starttime em jiffies desde o boot).
pub fn parse_pid_stat(s: &str) -> Option<(u64, u64)> {
    // O comm fica entre parênteses e pode conter espaços e ')'.
    let rest = &s[s.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    // Após o ')', o campo 3 (state) é o índice 0; utime=14 → 11, stime=15 → 12, starttime=22 → 19.
    let utime: u64 = f.get(11)?.parse().ok()?;
    let stime: u64 = f.get(12)?.parse().ok()?;
    let start: u64 = f.get(19)?.parse().ok()?;
    Some((utime + stime, start))
}

/// Extrai o nome do app de uma unidade systemd `app-…-<id>.scope` do cgroup v2.
///
/// `app-gnome-brave\x2dbrowser-3211102.scope` → `brave-browser`
/// `app-org.chromium.Chromium-3211110.scope` → `Chromium`
/// `app-flatpak-com.spotify.Client-1234.scope` → `Client`
pub fn app_from_cgroup(cgroup: &str) -> Option<String> {
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?;
    let unit = path.rsplit('/').next()?;
    let unit = unit.strip_suffix(".scope")?;
    let mut name = unit.strip_prefix("app-")?;
    for launcher in ["gnome-", "flatpak-", "kde-", "dbus-:1.2-", "dbus-"] {
        if let Some(r) = name.strip_prefix(launcher) {
            name = r;
            break;
        }
    }
    // Remove o sufixo "-<número ou hash>" que o launcher acrescenta.
    let name = match name.rsplit_once('-') {
        Some((head, tail)) if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_hexdigit()) => head,
        _ => name,
    };
    let name = unescape_systemd(name);
    let name = name.strip_suffix("@autostart").unwrap_or(&name).to_string();
    // ID reverso (org.chromium.Chromium) → último segmento.
    let display = if name.matches('.').count() >= 2 {
        name.rsplit('.').next().unwrap_or(&name).to_string()
    } else {
        name
    };
    (!display.is_empty()).then_some(display)
}

fn unescape_systemd(s: &str) -> String {
    let mut out = String::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' {
            if let Ok(v) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                out.push(v as char);
                i += 4;
                continue;
            }
        }
        out.push(b[i] as char);
        i += 1;
    }
    out
}

const INTERPRETERS: &[&str] = &[
    "node", "python", "python3", "bun", "deno", "java", "ruby", "perl", "sh", "bash",
];

/// Para interpretadores, usa o script como nome (`node …/claude` → `claude`).
pub fn name_from_cmdline(comm: &str, cmdline: &[u8]) -> String {
    let args: Vec<String> = cmdline
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let exe_base = args
        .first()
        .map(|a| a.rsplit('/').next().unwrap_or(a).to_string())
        .unwrap_or_default();
    let is_interp = INTERPRETERS
        .iter()
        .any(|i| exe_base == *i || exe_base.starts_with(&format!("{i}.")))
        || INTERPRETERS.contains(&comm);
    if is_interp {
        let mut skip_next = false;
        for a in args.iter().skip(1) {
            if skip_next {
                skip_next = false;
                continue;
            }
            if a == "-m" || a == "-jar" || a == "-cp" || a == "-classpath" {
                // python -m modulo / java -jar app.jar: o próximo é o nome útil.
                if a == "-cp" || a == "-classpath" {
                    skip_next = true;
                }
                continue;
            }
            if a.starts_with('-') {
                continue;
            }
            let base = a.rsplit('/').next().unwrap_or(a);
            let base = base
                .strip_suffix(".js")
                .or_else(|| base.strip_suffix(".mjs"))
                .or_else(|| base.strip_suffix(".py"))
                .or_else(|| base.strip_suffix(".jar"))
                .unwrap_or(base);
            if !base.is_empty() {
                return base.to_string();
            }
        }
    }
    if comm.len() >= 15 && exe_base.starts_with(comm) {
        // comm é truncado em 15 caracteres; o argv[0] tem o nome completo.
        return exe_base;
    }
    comm.to_string()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pub pid: u32,
    pub ppid: u32,
    pub uid: u32,
    pub name: String,
    pub group: String,
    pub rss_anon: u64,
    pub rss_file: u64,
    pub swap: u64,
    /// Jiffies de CPU acumulados.
    pub cpu_ticks: u64,
    pub start_ticks: u64,
    /// `None` quando não temos permissão (processo de outro usuário).
    pub io: Option<ProcIo>,
    pub kernel_thread: bool,
}

/// Lê um processo. `None` se ele sumiu no meio da leitura.
pub fn read_process(pid: u32) -> Option<Process> {
    let base = format!("/proc/{pid}");
    let status = parse_status(&read_opt(format!("{base}/status"))?);
    let (cpu_ticks, start_ticks) = parse_pid_stat(&read_opt(format!("{base}/stat"))?)?;
    let cmdline = std::fs::read(format!("{base}/cmdline")).unwrap_or_default();
    let kernel_thread = cmdline.is_empty() && (status.ppid == 2 || pid == 2);
    let io = read_opt(format!("{base}/io")).map(|s| parse_io(&s));
    let name = if kernel_thread {
        status.name.clone()
    } else {
        name_from_cmdline(&status.name, &cmdline)
    };
    let group = if kernel_thread {
        "kernel".to_string()
    } else {
        read_opt(format!("{base}/cgroup"))
            .and_then(|c| app_from_cgroup(&c))
            .unwrap_or_else(|| name.clone())
    };
    Some(Process {
        pid,
        ppid: status.ppid,
        uid: status.uid,
        name,
        group,
        rss_anon: status.rss_anon,
        rss_file: status.rss_file,
        swap: status.vm_swap,
        cpu_ticks,
        start_ticks,
        io,
        kernel_thread,
    })
}

pub fn list_pids() -> Vec<u32> {
    std::fs::read_dir("/proc")
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Um app = soma de todos os seus processos.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppGroup {
    pub key: String,
    pub count: usize,
    pub rss_anon: u64,
    pub swap: u64,
    /// % de um núcleo (pode passar de 100).
    pub cpu: f64,
    /// Bytes gravados pelos processos vivos desde que cada um começou.
    pub written_lifetime: u64,
    /// Bytes gravados desde que o folego está aberto (inclui processos que já morreram).
    pub written_session: u64,
    pub write_rate: f64,
    pub read_rate: f64,
    /// Algum processo do grupo não pôde ter o I/O lido.
    pub io_hidden: bool,
    pub pids: Vec<u32>,
    pub top_name: String,
    /// Processos do grupo (para ver e finalizar um a um).
    #[serde(default)]
    pub members: Vec<Member>,
}

/// Um processo dentro de um app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub pid: u32,
    pub uid: u32,
    pub name: String,
    pub rss_anon: u64,
    pub swap: u64,
    pub cpu: f64,
}

/// Agrupa processos (sem calcular taxas; o `collector` preenche cpu/taxas).
pub fn group_processes(procs: &[Process]) -> HashMap<String, AppGroup> {
    let mut map: HashMap<String, AppGroup> = HashMap::new();
    for p in procs {
        let g = map.entry(p.group.clone()).or_insert_with(|| AppGroup {
            key: p.group.clone(),
            top_name: p.name.clone(),
            ..Default::default()
        });
        g.count += 1;
        g.rss_anon += p.rss_anon;
        g.swap += p.swap;
        g.pids.push(p.pid);
        g.members.push(Member {
            pid: p.pid,
            uid: p.uid,
            name: p.name.clone(),
            rss_anon: p.rss_anon,
            swap: p.swap,
            cpu: 0.0,
        });
        match p.io {
            Some(io) => g.written_lifetime += io.written(),
            None => g.io_hidden = true,
        }
    }
    map
}

// ---------------------------------------------------------------- finalizar

/// Apps que derrubam a sessão gráfica (ou o próprio sistema) se forem
/// finalizados. A UI não oferece o botão para eles.
pub const PROTECTED_APPS: &[&str] = &[
    "kernel",
    "systemd",
    "init",
    "gnome-shell",
    "gnome-session-binary",
    "Xwayland",
    "Xorg",
    "gdm",
    "gdm-wayland-session",
    "gdm-x-session",
    "sddm",
    "lightdm",
    "kwin_wayland",
    "kwin_x11",
    "plasmashell",
    "dbus-daemon",
    "dbus-broker",
    "polkitd",
    "folego",
    "folego-helper",
];

pub fn is_protected(name: &str) -> bool {
    PROTECTED_APPS.contains(&name) || name.starts_with("systemd-")
}

/// Resultado de mandar um sinal para vários processos.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KillReport {
    /// Fecharam (ou já não existiam).
    pub ended: Vec<u32>,
    /// Sem permissão: são de outro usuário (precisam do helper).
    pub denied: Vec<u32>,
    /// Ainda vivos depois do SIGKILL (raro: processo preso em I/O).
    pub stuck: Vec<u32>,
}

fn alive(pid: u32, start: Option<u64>) -> bool {
    match read_opt(format!("/proc/{pid}/stat")).and_then(|s| parse_pid_stat(&s)) {
        // Mesmo PID com outro horário de início = processo novo, não é o nosso.
        Some((_, st)) => start.map(|s0| s0 == st).unwrap_or(true) && !is_zombie(pid),
        None => false,
    }
}

fn is_zombie(pid: u32) -> bool {
    read_opt(format!("/proc/{pid}/stat"))
        .and_then(|s| s.rsplit_once(')').map(|(_, r)| r.trim_start().starts_with('Z')))
        .unwrap_or(false)
}

/// Pede para fechar (SIGTERM), espera até `grace` e força (SIGKILL) quem
/// sobrar. PIDs 0/1, o próprio processo e threads do kernel são ignorados.
pub fn terminate(pids: &[u32], grace: std::time::Duration) -> KillReport {
    let me = std::process::id();
    let mut rep = KillReport::default();
    let mut waiting: Vec<(u32, Option<u64>)> = Vec::new();
    for &pid in pids {
        if pid <= 1 || pid == me {
            continue;
        }
        let start = read_opt(format!("/proc/{pid}/stat"))
            .and_then(|s| parse_pid_stat(&s))
            .map(|(_, st)| st);
        let kthread = read_opt(format!("/proc/{pid}/status"))
            .map(|s| parse_status(&s).ppid == 2)
            .unwrap_or(false);
        if kthread {
            continue;
        }
        // SAFETY: kill(2) só recebe inteiros.
        let r = unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        if r == 0 {
            waiting.push((pid, start));
        } else if std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) {
            rep.denied.push(pid);
        } else {
            rep.ended.push(pid);
        }
    }
    let t0 = std::time::Instant::now();
    while !waiting.is_empty() && t0.elapsed() < grace {
        std::thread::sleep(std::time::Duration::from_millis(150));
        waiting.retain(|(pid, st)| {
            let a = alive(*pid, *st);
            if !a {
                rep.ended.push(*pid);
            }
            a
        });
    }
    for (pid, _) in &waiting {
        // SAFETY: idem.
        unsafe { libc::kill(*pid as i32, libc::SIGKILL) };
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    for (pid, st) in waiting {
        if alive(pid, st) {
            rep.stuck.push(pid);
        } else {
            rep.ended.push(pid);
        }
    }
    rep
}

#[cfg(test)]
mod kill_tests {
    use super::*;

    #[test]
    fn terminate_child() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let rep = terminate(&[child.id(), 1, std::process::id()], std::time::Duration::from_secs(2));
        let _ = child.wait();
        assert_eq!(rep.ended, vec![child.id()]);
        assert!(rep.denied.is_empty() && rep.stuck.is_empty());
    }

    #[test]
    fn protected() {
        assert!(is_protected("gnome-shell"));
        assert!(is_protected("systemd-journald"));
        assert!(!is_protected("brave-browser"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status() {
        let s = "Name:\tbrave\nUmask:\t0002\nPPid:\t42\nUid:\t1000\t1000\t1000\t1000\nVmRSS:\t  2048 kB\nRssAnon:\t  1024 kB\nRssFile:\t  512 kB\nRssShmem:\t 0 kB\nVmSwap:\t  4096 kB\nThreads:\t12\n";
        let st = parse_status(s);
        assert_eq!(st.name, "brave");
        assert_eq!(st.ppid, 42);
        assert_eq!(st.uid, 1000);
        assert_eq!(st.rss_anon, 1024 * 1024);
        assert_eq!(st.vm_swap, 4096 * 1024);
        assert_eq!(st.threads, 12);
    }

    #[test]
    fn io() {
        let io = parse_io("rchar: 1\nwchar: 2\nsyscr: 3\nsyscw: 4\nread_bytes: 4096\nwrite_bytes: 10000\ncancelled_write_bytes: 1000\n");
        assert_eq!(io.read_bytes, 4096);
        assert_eq!(io.written(), 9000);
    }

    #[test]
    fn pid_stat_with_spaces_in_comm() {
        let s = "1234 (Web Content (x)) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 50 0 0 20 0 30 0 98765 1000 100 18446744073709551615";
        assert_eq!(parse_pid_stat(s), Some((300, 98765)));
    }

    #[test]
    fn cgroup_apps() {
        let c = |s: &str| {
            app_from_cgroup(&format!(
                "0::/user.slice/user-1000.slice/user@1000.service/app.slice/{s}\n"
            ))
        };
        assert_eq!(
            c("app-gnome-brave\\x2dbrowser-3211102.scope").as_deref(),
            Some("brave-browser")
        );
        assert_eq!(
            c("app-org.chromium.Chromium-3211110.scope").as_deref(),
            Some("Chromium")
        );
        assert_eq!(c("app-com.anthropic.Claude-3291852.scope").as_deref(), Some("Claude"));
        assert_eq!(c("app-gnome-code-4242.scope").as_deref(), Some("code"));
        assert_eq!(
            c("app-gnome-org.gnome.Terminal-2b1d.scope").as_deref(),
            Some("Terminal")
        );
        // Serviços e scopes de terminal não identificam um app.
        assert_eq!(c("vte-spawn-1f2e.scope"), None);
        assert_eq!(
            app_from_cgroup("0::/user.slice/user-1000.slice/session.slice/org.gnome.Shell@wayland.service"),
            None
        );
    }

    #[test]
    fn interpreter_names() {
        assert_eq!(
            name_from_cmdline("node", b"node\0/home/u/.local/bin/claude\0--resume\0"),
            "claude"
        );
        assert_eq!(
            name_from_cmdline("python3", b"/usr/bin/python3\0-u\0-m\0vllm.entrypoints\0"),
            "vllm.entrypoints"
        );
        assert_eq!(
            name_from_cmdline("java", b"java\0-Xmx2g\0-jar\0/opt/gradle.jar\0"),
            "gradle"
        );
        assert_eq!(name_from_cmdline("ollama", b"/usr/local/bin/ollama\0serve\0"), "ollama");
        assert_eq!(
            name_from_cmdline("gnome-software-", b"/usr/bin/gnome-software-service\0"),
            "gnome-software-service"
        );
    }

    #[test]
    fn grouping() {
        let mk = |pid, group: &str, anon, swap, io: Option<u64>| Process {
            pid,
            group: group.into(),
            name: group.into(),
            rss_anon: anon,
            swap,
            io: io.map(|w| ProcIo {
                write_bytes: w,
                ..Default::default()
            }),
            ..Default::default()
        };
        let g = group_processes(&[
            mk(1, "brave", 100, 10, Some(5)),
            mk(2, "brave", 200, 20, Some(7)),
            mk(3, "mysqld", 50, 0, None),
        ]);
        assert_eq!(g["brave"].count, 2);
        assert_eq!(g["brave"].rss_anon, 300);
        assert_eq!(g["brave"].swap, 30);
        assert_eq!(g["brave"].written_lifetime, 12);
        assert!(g["mysqld"].io_hidden);
    }
}

// ---------------------------------------------------------------- detalhes

/// Tudo sobre um processo, lido na hora em que o usuário abre o painel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProcDetails {
    pub pid: u32,
    pub ppid: u32,
    pub parent_name: String,
    pub name: String,
    pub user: String,
    pub uid: u32,
    pub state: String,
    pub cmdline: String,
    pub exe: Option<String>,
    pub cwd: Option<String>,
    /// Segundos desde que começou.
    pub running_secs: u64,
    pub threads: u32,
    pub rss_anon: u64,
    pub rss_file: u64,
    pub rss_shmem: u64,
    pub swap: u64,
    pub io: Option<ProcIo>,
    pub open_files: Option<usize>,
    pub children: Vec<(u32, String)>,
    pub oom_score: Option<i64>,
}

fn user_name(uid: u32) -> String {
    std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                let f: Vec<&str> = l.split(':').collect();
                (f.get(2)?.parse::<u32>().ok()? == uid).then(|| f[0].to_string())
            })
        })
        .unwrap_or_else(|| uid.to_string())
}

fn state_name(c: char) -> &'static str {
    match c {
        'R' => "rodando",
        'S' => "esperando (normal)",
        'D' => "esperando o disco",
        'Z' => "zumbi (já terminou)",
        'T' | 't' => "pausado",
        'I' => "ocioso",
        _ => "?",
    }
}

pub fn read_details(pid: u32) -> Option<ProcDetails> {
    let base = format!("/proc/{pid}");
    let status_s = read_opt(format!("{base}/status"))?;
    let st = parse_status(&status_s);
    let stat = read_opt(format!("{base}/stat"))?;
    let (_, start) = parse_pid_stat(&stat)?;
    let state = stat
        .rsplit_once(')')
        .and_then(|(_, r)| r.trim_start().chars().next())
        .unwrap_or('?');
    let raw = std::fs::read(format!("{base}/cmdline")).unwrap_or_default();
    let cmdline = raw
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .map(|a| String::from_utf8_lossy(a).to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let uptime = crate::procfs::read_uptime();
    let ticks = crate::procfs::clock_ticks().max(1);
    let children = list_pids()
        .into_iter()
        .filter_map(|c| {
            let s = parse_status(&read_opt(format!("/proc/{c}/status"))?);
            (s.ppid == pid).then_some((c, s.name))
        })
        .take(50)
        .collect();
    Some(ProcDetails {
        pid,
        ppid: st.ppid,
        parent_name: read_opt(format!("/proc/{}/status", st.ppid))
            .map(|s| parse_status(&s).name)
            .unwrap_or_default(),
        name: st.name.clone(),
        user: user_name(st.uid),
        uid: st.uid,
        state: format!("{} ({state})", state_name(state)),
        cmdline: if cmdline.is_empty() {
            format!("[{}]", st.name)
        } else {
            cmdline
        },
        exe: std::fs::read_link(format!("{base}/exe"))
            .ok()
            .map(|p| p.display().to_string()),
        cwd: std::fs::read_link(format!("{base}/cwd"))
            .ok()
            .map(|p| p.display().to_string()),
        running_secs: (uptime - start as f64 / ticks as f64).max(0.0) as u64,
        threads: st.threads,
        rss_anon: st.rss_anon,
        rss_file: st.rss_file,
        rss_shmem: st.rss_shmem,
        swap: st.vm_swap,
        io: read_opt(format!("{base}/io")).map(|s| parse_io(&s)),
        open_files: std::fs::read_dir(format!("{base}/fd")).ok().map(|d| d.count()),
        children,
        oom_score: crate::util::read_i64(format!("{base}/oom_score")),
    })
}
