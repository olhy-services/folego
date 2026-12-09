//! Regras de diagnóstico: transformam números em frases simples.
//! Funções puras sobre o `Snapshot` + histórico, para serem testáveis.

use crate::caches::CacheEntry;
use crate::collector::{HistPoint, Snapshot};
use crate::docker::DockerDf;
use crate::format::{bytes, decimal, percent, GIB, MIB};
use crate::hardware::{FaultEvent, FaultKind};
use crate::procfs::SwapKind;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

/// Sugestão de ação que a GUI transforma em botão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hint {
    ApplyAiPreset,
    OpenProcesses,
    OpenCleanup,
    OpenHardware,
    OpenTuning,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub id: &'static str,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
    pub hint: Option<Hint>,
}

#[derive(Debug, Clone, Default)]
pub struct Extras<'a> {
    pub docker: Option<&'a DockerDf>,
    pub caches: &'a [CacheEntry],
    pub faults: &'a [FaultEvent],
}

/// Média de um campo nos últimos `n` pontos.
fn recent_avg(h: &VecDeque<HistPoint>, n: usize, f: impl Fn(&HistPoint) -> f64) -> Option<f64> {
    if h.is_empty() {
        return None;
    }
    let n = n.min(h.len());
    Some(h.iter().rev().take(n).map(f).sum::<f64>() / n as f64)
}

pub fn diagnose(s: &Snapshot, hist: &VecDeque<HistPoint>, ex: &Extras) -> Vec<Alert> {
    let mut out = Vec::new();
    let mut push = |id, severity, title: String, detail: String, hint| {
        out.push(Alert {
            id,
            severity,
            title,
            detail,
            hint,
        })
    };
    let ram = s.mem.total;
    let avail_pct = if ram > 0 {
        s.mem.available as f64 * 100.0 / ram as f64
    } else {
        100.0
    };
    let swap_used = s.mem.swap_used();
    let swap_pct = if s.mem.swap_total > 0 {
        swap_used as f64 * 100.0 / s.mem.swap_total as f64
    } else {
        0.0
    };
    // Atividade de swap média no último minuto (amostras de ~1 s).
    let swap_io = recent_avg(hist, 60, |p| p.swap_in + p.swap_out).unwrap_or(s.swap_in_rate + s.swap_out_rate);
    let swap_in_recent = recent_avg(hist, 10, |p| p.swap_in).unwrap_or(s.swap_in_rate);
    let enough_history = hist.len() >= 20;

    // --- Memória e swap
    if s.mem.swap_total == 0 {
        push(
            "no-swap",
            Severity::Warning,
            "Sem swap: se a RAM acabar, o sistema mata apps".into(),
            "Com LLMs locais, agentes e Docker, um pico de memória sem swap termina em processo morto (OOM). Uma zram comprimida resolve quase sem custo.".into(),
            Some(Hint::ApplyAiPreset),
        );
    } else if swap_in_recent > 5.0 * MIB as f64 && avail_pct < 10.0 {
        let top = s
            .apps
            .iter()
            .max_by_key(|a| a.swap)
            .map(|a| a.key.clone())
            .unwrap_or_default();
        push(
            "swap-thrashing",
            Severity::Critical,
            "O sistema está trocando páginas com o swap agora (lentidão)".into(),
            format!(
                "Lendo {}/s do swap com só {} de RAM livre. Feche algo pesado; quem mais tem no swap: {top}.",
                bytes(swap_in_recent as u64),
                percent(avail_pct)
            ),
            Some(Hint::OpenProcesses),
        );
    } else if swap_pct > 70.0 && enough_history && swap_io < 256.0 * 1024.0 {
        push(
            "swap-full-idle",
            Severity::Info,
            format!("Swap {} cheio, mas sem atividade: são páginas ociosas", percent(swap_pct)),
            "Isso não deixa o sistema lento. São partes de programas abertos que não estão sendo usadas (abas antigas, serviços parados). O kernel as traz de volta se precisar.".into(),
            None,
        );
    }

    if avail_pct < 8.0 && s.mem.swap_total > 0 && swap_pct > 90.0 {
        push(
            "oom-risk",
            Severity::Critical,
            "RAM e swap quase esgotadas: risco de app ser fechado".into(),
            format!(
                "Livre: {} de RAM e {} de swap.",
                bytes(s.mem.available),
                bytes(s.mem.swap_free)
            ),
            Some(Hint::OpenProcesses),
        );
    }

    let zram_total = s.zram_total();
    if s.mem.total > 0 {
        if zram_total == 0 {
            push(
                "no-zram",
                Severity::Warning,
                "zram desligada".into(),
                format!(
                    "A zram guarda páginas comprimidas na própria RAM (≈3× de compressão com zstd) e evita gravar no SSD. Recomendado: {} de zram para seus {} de RAM.",
                    bytes(crate::tuning::Preset::AiNotebook.request(ram).zram.map(|z| z.size_mib * MIB).unwrap_or(0)),
                    bytes(ram)
                ),
                Some(Hint::ApplyAiPreset),
            );
        } else if (zram_total as f64) < ram as f64 * 0.25 {
            push(
                "zram-small",
                Severity::Warning,
                format!("zram pequena para sua RAM ({} de {})", bytes(zram_total), bytes(ram)),
                "Com zram pequena, o kernel recorre ao swapfile no SSD cedo demais. O preset Notebook p/ IA usa ~70% da RAM.".into(),
                Some(Hint::ApplyAiPreset),
            );
        }
    }

    for z in &s.zram {
        if let (Some(r), Some(algo)) = (z.mm.ratio(), &z.algorithm) {
            if z.mm.orig_data_size > 256 * MIB && r < 2.0 && algo != "zstd" {
                push(
                    "zram-weak-algo",
                    Severity::Info,
                    format!("zram comprimindo só {}× com {algo}", decimal(r, 1)),
                    "O zstd costuma comprimir 3–4× com pouco custo de CPU. Troque o algoritmo na aba Ajustes.".into(),
                    Some(Hint::OpenTuning),
                );
            }
        }
    }

    // Swap em disco com prioridade >= zram → o SSD é usado primeiro.
    let zram_prio = s
        .swaps
        .iter()
        .filter(|w| w.kind == SwapKind::Zram)
        .map(|w| w.priority)
        .max();
    if let Some(zp) = zram_prio {
        if let Some(disk) = s.swaps.iter().find(|w| w.kind != SwapKind::Zram && w.priority >= zp) {
            push(
                "swap-priority",
                Severity::Warning,
                format!("{} tem prioridade igual ou maior que a zram", disk.name),
                "O kernel grava no SSD antes de usar a zram: mais lento e desgasta o disco. A zram deve ter a maior prioridade.".into(),
                Some(Hint::OpenTuning),
            );
        }
    }

    if zram_total > 0 {
        if let Some((_, Some(sw))) = s.sysctl.iter().find(|(k, _)| k == "vm.swappiness") {
            if *sw < 100 {
                push(
                    "swappiness-low",
                    Severity::Info,
                    format!("vm.swappiness = {sw} com zram ativa"),
                    "Com zram, valores altos (100–180) deixam o kernel comprimir páginas ociosas cedo, sobrando RAM para o que você está usando.".into(),
                    Some(Hint::OpenTuning),
                );
            }
        }
    }

    // --- Disco
    if let Some((free, total)) = s.root_fs {
        if total > 0 {
            let pct = free as f64 * 100.0 / total as f64;
            if pct < 10.0 || free < 5 * GIB {
                push(
                    "disk-full",
                    if pct < 5.0 { Severity::Critical } else { Severity::Warning },
                    format!("Disco quase cheio: {} livres", bytes(free)),
                    "Com o disco cheio, builds, Docker e o próprio sistema falham. Veja Docker e caches na aba Limpeza.".into(),
                    Some(Hint::OpenCleanup),
                );
            }
        }
    }

    for a in &s.apps {
        if a.written_session > 2 * GIB {
            push(
                "heavy-writer",
                Severity::Warning,
                format!(
                    "{} gravou {} no disco desde que o folego abriu",
                    a.key,
                    bytes(a.written_session)
                ),
                "Gravação contínua desgasta o SSD. Pode ser log em excesso, cache de build ou banco de dados.".into(),
                Some(Hint::OpenProcesses),
            );
        } else if a.written_lifetime > 10 * GIB && !a.io_hidden {
            push(
                "heavy-writer-lifetime",
                Severity::Info,
                format!("{} já gravou {} desde que abriu", a.key, bytes(a.written_lifetime)),
                "Fique de olho se esse número cresce rápido.".into(),
                Some(Hint::OpenProcesses),
            );
        }
    }

    let ssd_written = s.ssd_written_since_boot();
    let uptime_days = (s.uptime / 86400.0).max(1.0 / 24.0);
    if ssd_written as f64 / uptime_days > 50.0 * GIB as f64 {
        push(
            "ssd-writes",
            Severity::Warning,
            format!(
                "SSD recebendo {} por dia",
                bytes((ssd_written as f64 / uptime_days) as u64)
            ),
            "É bem acima do uso típico de um notebook (5–20 GiB/dia). Veja quem grava mais na aba Processos.".into(),
            Some(Hint::OpenProcesses),
        );
    }

    for l in &s.logs {
        if l.growth > 2.0 * MIB as f64 / 60.0 {
            push(
                "log-growth",
                Severity::Warning,
                format!("{} crescendo rápido ({}/min)", l.path, bytes((l.growth * 60.0) as u64)),
                "Algum serviço está em loop gravando log. Isso já encheu o disco deste notebook uma vez. Procure a mensagem repetida com `journalctl -f`.".into(),
                None,
            );
        } else if !l.path.ends_with("journal") && l.size > 2 * GIB {
            push(
                "log-big",
                Severity::Warning,
                format!("{} ocupa {}", l.path, bytes(l.size)),
                "Log grande demais costuma indicar um loop de erro.".into(),
                None,
            );
        }
    }

    // --- Temperatura
    if let Some(t) = s.cpu_temp {
        if t >= 90.0 {
            push(
                "cpu-hot",
                Severity::Warning,
                format!("CPU a {} °C", decimal(t, 0)),
                "Perto do limite. Coloque o notebook em superfície dura, limpe as saídas de ar ou ative o modo de resfriamento.".into(),
                Some(Hint::OpenHardware),
            );
        }
    }
    if s.throttle_since_start > 0 {
        push(
            "throttling",
            Severity::Warning,
            format!("CPU reduziu a velocidade por calor {} vezes", s.throttle_since_start),
            "Throttling térmico deixa builds e LLMs mais lentos. Melhore a ventilação ou use o modo de resfriamento máximo.".into(),
            Some(Hint::OpenHardware),
        );
    }

    for b in &s.batteries {
        if let Some(h) = b.health_pct {
            if h < 70.0 {
                push(
                    "battery-worn",
                    Severity::Info,
                    format!("Bateria com {} da capacidade original", percent(h)),
                    "Se o notebook vive na tomada, ative o modo conservação (carga até ~60%) na aba Hardware.".into(),
                    Some(Hint::OpenHardware),
                );
            }
        }
    }

    // --- Docker e caches
    if let Some(d) = ex.docker {
        if d.build_cache.reclaimable > 5 * GIB {
            push(
                "docker-build-cache",
                Severity::Info,
                format!("Docker: {} de cache de build sem uso", bytes(d.build_cache.reclaimable)),
                "`docker builder prune` libera esse espaço; o cache é refeito no próximo build.".into(),
                Some(Hint::OpenCleanup),
            );
        }
    }
    let cache_total: u64 = ex
        .caches
        .iter()
        .filter(|c| c.id != "cache-all" && c.cleaner != crate::caches::Cleaner::None)
        .map(|c| c.size)
        .sum();
    if cache_total > 5 * GIB {
        push(
            "dev-caches",
            Severity::Info,
            format!("{} em caches de desenvolvimento", bytes(cache_total)),
            "npm, gradle, cargo e outros guardam pacotes que podem ser baixados de novo.".into(),
            Some(Hint::OpenCleanup),
        );
    }

    // --- Falhas registradas
    let ooms: Vec<&FaultEvent> = ex.faults.iter().filter(|f| f.kind == FaultKind::OutOfMemory).collect();
    if !ooms.is_empty() {
        let mut names: Vec<String> = ooms.iter().filter_map(|f| f.process.clone()).collect();
        names.dedup();
        push(
            "oom-kills",
            Severity::Warning,
            format!("{} apps fechados por falta de memória nos últimos dias", ooms.len()),
            format!(
                "Processos mortos pelo kernel: {}. {}",
                names.join(", "),
                FaultKind::OutOfMemory.advice()
            ),
            Some(Hint::ApplyAiPreset),
        );
    }
    let hw: Vec<&FaultEvent> = ex.faults.iter().filter(|f| f.kind.is_hardware()).collect();
    if !hw.is_empty() {
        let mut kinds: Vec<FaultKind> = hw.iter().map(|f| f.kind).collect();
        kinds.sort();
        kinds.dedup();
        push(
            "hw-faults",
            if kinds
                .iter()
                .any(|k| matches!(k, FaultKind::DiskIo | FaultKind::MachineCheck | FaultKind::MemoryEcc))
            {
                Severity::Critical
            } else {
                Severity::Warning
            },
            format!("{} falhas de hardware registradas pelo kernel", hw.len()),
            kinds.iter().map(|k| k.label()).collect::<Vec<_>>().join(", "),
            Some(Hint::OpenHardware),
        );
    }

    out.sort_by_key(|a| std::cmp::Reverse(a.severity));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procfs::{MemInfo, SwapDev};
    use crate::sysfs::{ZramDevice, ZramMmStat};

    const G: u64 = GIB;

    fn base() -> Snapshot {
        Snapshot {
            mem: MemInfo {
                total: 12 * G,
                available: 4 * G,
                swap_total: 16 * G,
                swap_free: 12 * G,
                ..Default::default()
            },
            swaps: vec![
                SwapDev {
                    name: "/dev/zram0".into(),
                    kind: SwapKind::Zram,
                    size: 8 * G,
                    used: 4 * G,
                    priority: 100,
                },
                SwapDev {
                    name: "/swapfile".into(),
                    kind: SwapKind::File,
                    size: 8 * G,
                    used: 0,
                    priority: 10,
                },
            ],
            uptime: 86400.0,
            root_fs: Some((100 * G, 230 * G)),
            sysctl: vec![("vm.swappiness".into(), Some(150))],
            ..Default::default()
        }
    }

    fn idle_hist(n: usize) -> VecDeque<HistPoint> {
        (0..n).map(|_| HistPoint::default()).collect()
    }

    fn ids(v: &[Alert]) -> Vec<&'static str> {
        v.iter().map(|a| a.id).collect()
    }

    #[test]
    fn healthy_system_has_no_alerts() {
        let a = diagnose(&base(), &idle_hist(60), &Extras::default());
        assert!(a.is_empty(), "{:?}", ids(&a));
    }

    #[test]
    fn full_idle_swap_is_informational() {
        let mut s = base();
        s.mem.swap_total = 2 * G;
        s.mem.swap_free = G / 10;
        let a = diagnose(&s, &idle_hist(60), &Extras::default());
        let alert = a.iter().find(|x| x.id == "swap-full-idle").expect("alerta");
        assert_eq!(alert.severity, Severity::Info);
        assert!(alert.title.contains("páginas ociosas"));
        // Sem histórico suficiente não afirma que está ocioso.
        assert!(!ids(&diagnose(&s, &idle_hist(3), &Extras::default())).contains(&"swap-full-idle"));
    }

    #[test]
    fn thrashing_is_critical() {
        let mut s = base();
        s.mem.available = G / 2;
        let hist: VecDeque<HistPoint> = (0..30)
            .map(|_| HistPoint {
                swap_in: 20.0 * MIB as f64,
                ..Default::default()
            })
            .collect();
        let a = diagnose(&s, &hist, &Extras::default());
        assert_eq!(a[0].id, "swap-thrashing");
        assert_eq!(a[0].severity, Severity::Critical);
    }

    #[test]
    fn small_zram_and_bad_priority() {
        let mut s = base();
        s.swaps[0].size = G;
        s.swaps[1].priority = 100;
        let a = ids(&diagnose(&s, &idle_hist(60), &Extras::default()));
        assert!(a.contains(&"zram-small"));
        assert!(a.contains(&"swap-priority"));
        s.swaps.remove(0);
        assert!(ids(&diagnose(&s, &idle_hist(60), &Extras::default())).contains(&"no-zram"));
    }

    #[test]
    fn weak_zram_algorithm() {
        let mut s = base();
        s.zram = vec![ZramDevice {
            name: "zram0".into(),
            disksize: 8 * G,
            algorithm: Some("lz4".into()),
            algorithms: vec![],
            mm: ZramMmStat {
                orig_data_size: 2 * G,
                mem_used_total: (1.5 * G as f64) as u64,
                ..Default::default()
            },
        }];
        assert!(ids(&diagnose(&s, &idle_hist(60), &Extras::default())).contains(&"zram-weak-algo"));
    }

    #[test]
    fn writers_logs_and_heat() {
        let mut s = base();
        s.apps = vec![crate::procs::AppGroup {
            key: "mysqld".into(),
            written_session: 3 * G,
            ..Default::default()
        }];
        s.logs = vec![crate::collector::LogFile {
            path: "/var/log/syslog".into(),
            size: G,
            growth: 1.0 * MIB as f64,
        }];
        s.cpu_temp = Some(95.0);
        s.throttle_since_start = 3;
        let a = diagnose(&s, &idle_hist(60), &Extras::default());
        let found = ids(&a);
        for id in ["heavy-writer", "log-growth", "cpu-hot", "throttling"] {
            assert!(found.contains(&id), "faltou {id}: {found:?}");
        }
        assert!(a
            .iter()
            .find(|x| x.id == "heavy-writer")
            .unwrap()
            .title
            .contains("mysqld gravou 3,0 GiB"));
    }

    #[test]
    fn extras_docker_and_faults() {
        let docker = DockerDf {
            build_cache: crate::docker::DfCategory {
                reclaimable: 40 * G,
                ..Default::default()
            },
            ..Default::default()
        };
        let faults = crate::hardware::parse_kernel_log(
            "2026-12-07T02:07:23-03:00 h kernel: Out of memory: Killed process 1 (brave) x\n2026-12-07T02:08:00-03:00 h kernel: blk_update_request: I/O error, dev sda\n",
        );
        let a = diagnose(
            &base(),
            &idle_hist(60),
            &Extras {
                docker: Some(&docker),
                caches: &[],
                faults: &faults,
            },
        );
        let found = ids(&a);
        assert!(found.contains(&"docker-build-cache"));
        assert!(found.contains(&"oom-kills"));
        assert_eq!(a[0].id, "hw-faults", "falha de disco é crítica e vem primeiro");
        assert!(a.iter().find(|x| x.id == "oom-kills").unwrap().detail.contains("brave"));
    }

    #[test]
    fn disk_full() {
        let mut s = base();
        s.root_fs = Some((3 * G, 230 * G));
        let a = diagnose(&s, &idle_hist(60), &Extras::default());
        assert_eq!(a[0].id, "disk-full");
        assert_eq!(a[0].severity, Severity::Critical);
    }
}
