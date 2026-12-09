//! `folego-helper`: a única parte do folego que roda como root.
//!
//! É chamado pela GUI via `pkexec /usr/libexec/folego/folego-helper <comando>`.
//! O polkit (e o agente de autenticação do desktop) pede a senha; o helper e
//! a GUI nunca veem nem guardam a senha.
//!
//! Comandos (allowlist fechada):
//!   version
//!   unlock                         só confirma que um admin autenticou (abrir o app)
//!   apply '<json ApplyRequest>'   ajusta zram/swapfile/sysctl (com backup)
//!   revert [ID]                    restaura um backup (padrão: o último)
//!   list-backups
//!   hw-report                      módulos de RAM (SMBIOS) + SMART do NVMe
//!   hw-set <alvo> <valor>          fan_mode | conservation_mode | platform_profile
//!   kill <PID>...                  finaliza processos de outros usuários (TERM, depois KILL)
//!
//! Saída: uma linha JSON `{"ok":bool,"message":..., "data":...}`.

mod backup;
mod live;

use folego_core::tuning::{self, ApplyRequest};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
struct Reply {
    ok: bool,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<serde_json::Value>,
}

/// Raiz do sistema de arquivos; só muda nos testes.
#[derive(Clone)]
pub struct Root(pub PathBuf);

impl Root {
    pub fn system() -> Self {
        Root(PathBuf::from("/"))
    }
    pub fn p(&self, abs: &str) -> PathBuf {
        self.0.join(abs.trim_start_matches('/'))
    }
}

fn main() {
    // Ambiente mínimo e previsível para os comandos que executamos.
    std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    std::env::set_var("LC_ALL", "C");
    // SAFETY: umask não tem pré-condições.
    unsafe { libc::umask(0o022) };

    let args: Vec<String> = std::env::args().skip(1).collect();
    let reply = match run(&args) {
        Ok((message, data)) => Reply {
            ok: true,
            message,
            data,
        },
        Err(e) => Reply {
            ok: false,
            message: e,
            data: None,
        },
    };
    println!(
        "{}",
        serde_json::to_string(&reply).unwrap_or_else(|_| "{\"ok\":false}".into())
    );
    std::process::exit(if reply.ok { 0 } else { 1 });
}

type Out = Result<(String, Option<serde_json::Value>), String>;

fn run(args: &[String]) -> Out {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    if cmd == "version" {
        return Ok((env!("CARGO_PKG_VERSION").into(), None));
    }
    // SAFETY: geteuid não tem pré-condições.
    if unsafe { libc::geteuid() } != 0 {
        return Err("o helper precisa rodar como root (via pkexec)".into());
    }
    if cmd == "unlock" {
        // Usado pela GUI ao abrir: o pkexec só chega aqui se o polkit
        // autenticou um administrador. Não altera nada.
        return Ok(("autorizado".into(), None));
    }
    let root = Root::system();
    if cmd == "kill" {
        return kill(&root, &args[1..]);
    }
    let _lock = backup::lock(&root)?;
    match cmd {
        "apply" => {
            let json = args.get(1).ok_or("faltou o JSON do pedido")?;
            if json.len() > 8192 {
                return Err("pedido grande demais".into());
            }
            let req: ApplyRequest = serde_json::from_str(json).map_err(|e| format!("JSON inválido: {e}"))?;
            apply(&root, &req)
        }
        "revert" => revert(&root, args.get(1).map(String::as_str)),
        "list-backups" => {
            let list = backup::list(&root)?;
            Ok((
                format!("{} backups", list.len()),
                Some(serde_json::to_value(list).unwrap_or_default()),
            ))
        }
        "hw-report" => {
            let r = folego_core::hardware::privileged_hw_report();
            Ok(("ok".into(), Some(serde_json::to_value(r).unwrap_or_default())))
        }
        "hw-set" => {
            let target = args.get(1).ok_or("faltou o alvo")?;
            let value = args.get(2).ok_or("faltou o valor")?;
            hw_set(&root, target, value)
        }
        _ => Err(format!("comando desconhecido: {cmd:?}")),
    }
}

/// Finaliza processos que a GUI não pode (são de outro usuário). Recusa PID
/// 0/1, threads do kernel e processos que derrubam a sessão ou o sistema.
fn kill(root: &Root, args: &[String]) -> Out {
    use folego_core::procs;
    if args.is_empty() || args.len() > 512 {
        return Err("informe de 1 a 512 PIDs".into());
    }
    let mut pids = Vec::new();
    for a in args {
        let pid: u32 = a.parse().map_err(|_| format!("PID inválido: {a:?}"))?;
        if pid <= 1 {
            return Err(format!("PID {pid} não pode ser finalizado"));
        }
        let Some(status) = folego_core::util::read_opt(format!("/proc/{pid}/status")) else {
            continue; // já terminou
        };
        let st = procs::parse_status(&status);
        if st.ppid == 2 || procs::is_protected(&st.name) {
            return Err(format!(
                "{} (PID {pid}) é protegido: finalizar derrubaria a sessão ou o sistema",
                st.name
            ));
        }
        pids.push(pid);
    }
    let rep = procs::terminate(&pids, std::time::Duration::from_secs(5));
    audit(
        root,
        &format!("kill pids={pids:?} ended={} stuck={:?}", rep.ended.len(), rep.stuck),
    );
    let msg = if rep.stuck.is_empty() {
        format!("{} processo(s) finalizado(s)", rep.ended.len())
    } else {
        format!(
            "{} finalizado(s); {} não responderam nem ao KILL",
            rep.ended.len(),
            rep.stuck.len()
        )
    };
    Ok((msg, Some(serde_json::to_value(rep).unwrap_or_default())))
}

fn audit(root: &Root, line: &str) {
    use std::io::Write;
    let caller = std::env::var("PKEXEC_UID").unwrap_or_else(|_| "?".into());
    let path = root.p(backup::STATE_DIR).join("actions.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            f,
            "{} uid={caller} {line}",
            backup::timestamp_id(folego_core::util::now_unix())
        );
    }
}

fn apply(root: &Root, req: &ApplyRequest) -> Out {
    let mem = folego_core::procfs::read_meminfo();
    let algos = folego_core::sysfs::zram_algorithms_available();
    tuning::validate(req, mem.total, &algos)?;

    let backend = live::ZramBackend::detect(root);
    if req.zram.is_some() && backend == live::ZramBackend::None {
        return Err("nenhum gerenciador de zram instalado. Instale com: sudo apt install zram-tools".into());
    }
    let swapfile_path = live::swapfile_path(root);

    // 1) Backup de tudo que pode mudar.
    let mut files = Vec::new();
    if req.zram.is_some() {
        files.push(backend.config_file().to_string());
    }
    if req.swapfile.is_some() {
        files.push(tuning::FSTAB.to_string());
    }
    if !req.sysctl.is_empty() {
        files.push(tuning::SYSCTL_FILE.to_string());
    }
    let label = if req.label.is_empty() {
        "Ajuste manual".to_string()
    } else {
        req.label.clone()
    };
    let mut manifest = backup::create(root, &label, &files)?;
    manifest.zram_before = live::current_zram();
    manifest.swapfile_path = Some(swapfile_path.clone());
    manifest.swapfile_before = live::current_swapfile(&swapfile_path);
    for k in req.sysctl.keys() {
        if let Some(v) = live::read_sysctl(k) {
            manifest.sysctl_before.insert(k.clone(), v);
        }
    }
    manifest.live = req.live;
    backup::save_manifest(root, &manifest)?;

    // 2) Arquivos de configuração (valem no próximo boot).
    let mut notes = Vec::new();
    if let Some(z) = &req.zram {
        let path = root.p(backend.config_file());
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        let new = match backend {
            live::ZramBackend::ZramTools => tuning::render_zramswap(&current, z),
            live::ZramBackend::Generator => tuning::render_zram_generator(z),
            live::ZramBackend::None => unreachable!(),
        };
        backup::write_atomic(&path, &new)?;
    }
    if let Some(s) = &req.swapfile {
        let path = root.p(tuning::FSTAB);
        let current = std::fs::read_to_string(&path).map_err(|e| format!("lendo fstab: {e}"))?;
        let new = tuning::render_fstab_swapfile(&current, &swapfile_path, s.priority, s.size_mib > 0);
        backup::write_atomic(&path, &new)?;
    }
    if !req.sysctl.is_empty() {
        let path = root.p(tuning::SYSCTL_FILE);
        // Mantém chaves já gerenciadas que não vieram neste pedido.
        let mut values = std::fs::read_to_string(&path)
            .map(|s| tuning::parse_sysctl_conf(&s))
            .unwrap_or_default();
        values.extend(req.sysctl.clone());
        backup::write_atomic(&path, &tuning::render_sysctl_conf(&values))?;
        // sysctl em tempo de execução é sempre seguro.
        for (k, v) in &req.sysctl {
            live::write_sysctl(k, *v)?;
        }
        notes.push("sysctl aplicado".to_string());
    }

    // 3) Estado ao vivo.
    if req.live {
        if let Some(z) = &req.zram {
            notes.push(live::converge_zram(backend, z)?);
        }
        if let Some(s) = &req.swapfile {
            notes.push(live::converge_swapfile(&swapfile_path, s)?);
        }
    } else {
        notes.push("configuração gravada; vale no próximo boot".into());
    }

    audit(
        root,
        &format!(
            "apply backup={} {}",
            manifest.id,
            serde_json::to_string(req).unwrap_or_default()
        ),
    );
    Ok((
        format!("{} (backup {})", notes.join("; "), manifest.id),
        Some(serde_json::json!({ "backup_id": manifest.id })),
    ))
}

fn revert(root: &Root, id: Option<&str>) -> Out {
    let mut m = backup::load(root, id)?;
    backup::restore_files(root, &m)?;
    let mut notes = vec![format!("arquivos restaurados ({})", m.files.len())];
    for (k, v) in &m.sysctl_before {
        live::write_sysctl(k, *v)?;
    }
    if !m.sysctl_before.is_empty() {
        notes.push("sysctl restaurado".into());
    }
    for (target, value) in &m.hw_before {
        if let Some(p) = folego_core::hardware::hw_target_path(target) {
            // O valor veio do próprio sysfs; alguns firmwares reportam valores
            // que não aceitam de volta (ex.: fan_mode "automático").
            match std::fs::write(&p, value) {
                Ok(()) => notes.push(format!("{target} = {value}")),
                Err(e) => notes.push(format!("{target}: não foi possível voltar para {value} ({e})")),
            }
        }
    }
    if m.live {
        if let Some(z) = &m.zram_before {
            let backend = live::ZramBackend::detect(root);
            if backend != live::ZramBackend::None {
                notes.push(live::converge_zram(backend, z)?);
            }
        }
        if let Some(path) = &m.swapfile_path {
            let target = m.swapfile_before.clone().unwrap_or(tuning::SwapfileConfig {
                size_mib: 0,
                priority: -2,
            });
            notes.push(live::converge_swapfile(path, &target)?);
        }
    }
    m.reverted = true;
    backup::save_manifest(root, &m)?;
    audit(root, &format!("revert backup={}", m.id));
    Ok((
        format!("Revertido: {}", notes.join("; ")),
        Some(serde_json::json!({ "backup_id": m.id })),
    ))
}

fn hw_set(root: &Root, target: &str, value: &str) -> Out {
    let path = folego_core::hardware::hw_target_path(target)
        .ok_or_else(|| format!("alvo não suportado neste hardware: {target}"))?;
    if !folego_core::hardware::hw_value_allowed(target, value) {
        return Err(format!("valor não permitido para {target}: {value}"));
    }
    let old = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())?
        .trim()
        .to_string();
    let mut m = backup::create(root, &format!("Hardware: {target}"), &[])?;
    m.hw_before.insert(target.to_string(), old.clone());
    backup::save_manifest(root, &m)?;
    std::fs::write(&path, value).map_err(|e| format!("{}: {e}", path.display()))?;
    audit(root, &format!("hw-set {target} {old} -> {value} backup={}", m.id));
    Ok((
        format!("{target}: {old} → {value} (backup {})", m.id),
        Some(serde_json::json!({ "backup_id": m.id })),
    ))
}
