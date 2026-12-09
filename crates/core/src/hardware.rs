//! Hardware: sensores, ventoinhas, bateria, GPUs, módulos de RAM (SMBIOS),
//! saúde do NVMe (SMART) e falhas registradas pelo kernel.

use crate::util::{read_opt, read_trim, read_u64};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- sensores

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempSensor {
    /// Nome do chip (coretemp, nvme, amdgpu…).
    pub chip: String,
    pub label: String,
    pub celsius: f64,
    pub crit: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fan {
    pub chip: String,
    pub label: String,
    pub rpm: u64,
}

pub fn read_hwmon() -> (Vec<TempSensor>, Vec<Fan>) {
    let mut temps = Vec::new();
    let mut fans = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/class/hwmon") else {
        return (temps, fans);
    };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        let chip = read_trim(dir.join("name")).unwrap_or_else(|| "?".into());
        let Ok(files) = std::fs::read_dir(&dir) else { continue };
        let mut names: Vec<String> = files
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for n in names {
            if let Some(idx) = n.strip_prefix("temp").and_then(|r| r.strip_suffix("_input")) {
                let Some(milli) = crate::util::read_i64(dir.join(&n)) else {
                    continue;
                };
                let label = read_trim(dir.join(format!("temp{idx}_label"))).unwrap_or_else(|| format!("temp{idx}"));
                let crit = crate::util::read_i64(dir.join(format!("temp{idx}_crit")))
                    .filter(|c| *c > 0 && *c < 200_000)
                    .map(|c| c as f64 / 1000.0);
                temps.push(TempSensor {
                    chip: chip.clone(),
                    label,
                    celsius: milli as f64 / 1000.0,
                    crit,
                });
            } else if let Some(idx) = n.strip_prefix("fan").and_then(|r| r.strip_suffix("_input")) {
                let Some(rpm) = read_u64(dir.join(&n)) else { continue };
                let label =
                    read_trim(dir.join(format!("fan{idx}_label"))).unwrap_or_else(|| format!("Ventoinha {idx}"));
                fans.push(Fan {
                    chip: chip.clone(),
                    label,
                    rpm,
                });
            }
        }
    }
    (temps, fans)
}

/// Temperatura principal da CPU (Package do coretemp ou Tctl do k10temp).
pub fn cpu_temp(temps: &[TempSensor]) -> Option<f64> {
    temps
        .iter()
        .find(|t| t.chip == "coretemp" && t.label.starts_with("Package"))
        .or_else(|| {
            temps
                .iter()
                .find(|t| t.chip == "k10temp" && (t.label == "Tctl" || t.label == "Tdie"))
        })
        .or_else(|| {
            temps
                .iter()
                .find(|t| t.chip == "coretemp" || t.chip == "k10temp" || t.chip == "zenpower")
        })
        .or_else(|| temps.iter().find(|t| t.chip == "acpitz"))
        .map(|t| t.celsius)
}

// ---------------------------------------------------------------- controles de ventoinha/perfil

/// Controles de refrigeração que o kernel expõe e o helper sabe mudar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CoolingControl {
    /// `ideapad_acpi`: `/sys/bus/platform/devices/VPC2004:*/fan_mode`.
    IdeapadFanMode { path: PathBuf, current: Option<u64> },
    /// ACPI platform profile (`low-power`, `balanced`, `performance`…).
    PlatformProfile { current: String, choices: Vec<String> },
    /// `ideapad_acpi`: limita a carga da bateria a ~60% para preservar a célula.
    IdeapadConservation { path: PathBuf, enabled: bool },
}

pub const PLATFORM_PROFILE: &str = "/sys/firmware/acpi/platform_profile";

/// Modos documentados do `ideapad_acpi` (`Documentation/ABI/testing/sysfs-platform-ideapad-laptop`).
pub const IDEAPAD_FAN_MODES: &[(u64, &str)] = &[
    (0, "Silencioso"),
    (1, "Padrão"),
    (2, "Limpeza de poeira"),
    (4, "Resfriamento máximo"),
];

pub fn ideapad_fan_mode_name(v: u64) -> String {
    IDEAPAD_FAN_MODES
        .iter()
        .find(|(k, _)| *k == v)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Automático do firmware ({v})"))
}

fn ideapad_dir() -> Option<PathBuf> {
    std::fs::read_dir("/sys/bus/platform/devices")
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("VPC2004:"))
        .map(|e| e.path())
}

pub fn read_cooling_controls() -> Vec<CoolingControl> {
    let mut out = Vec::new();
    if let Some(dir) = ideapad_dir() {
        let fm = dir.join("fan_mode");
        if fm.exists() {
            out.push(CoolingControl::IdeapadFanMode {
                current: read_u64(&fm),
                path: fm,
            });
        }
        let cm = dir.join("conservation_mode");
        if cm.exists() {
            out.push(CoolingControl::IdeapadConservation {
                enabled: read_u64(&cm) == Some(1),
                path: cm,
            });
        }
    }
    if let Some(cur) = read_trim(PLATFORM_PROFILE) {
        let choices = read_opt("/sys/firmware/acpi/platform_profile_choices")
            .map(|s| s.split_whitespace().map(String::from).collect())
            .unwrap_or_default();
        out.push(CoolingControl::PlatformProfile { current: cur, choices });
    }
    out
}

/// Caminho sysfs permitido para um alvo de `hw-set` do helper (allowlist).
pub fn hw_target_path(target: &str) -> Option<PathBuf> {
    match target {
        "fan_mode" => ideapad_dir().map(|d| d.join("fan_mode")).filter(|p| p.exists()),
        "conservation_mode" => ideapad_dir()
            .map(|d| d.join("conservation_mode"))
            .filter(|p| p.exists()),
        "platform_profile" => Some(PathBuf::from(PLATFORM_PROFILE)).filter(|p| p.exists()),
        _ => None,
    }
}

pub fn hw_value_allowed(target: &str, value: &str) -> bool {
    match target {
        "fan_mode" => IDEAPAD_FAN_MODES.iter().any(|(k, _)| k.to_string() == value),
        "conservation_mode" => value == "0" || value == "1",
        "platform_profile" => read_opt("/sys/firmware/acpi/platform_profile_choices")
            .map(|s| s.split_whitespace().any(|c| c == value))
            .unwrap_or(false),
        _ => false,
    }
}

// ---------------------------------------------------------------- bateria

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    pub name: String,
    pub status: String,
    pub capacity_pct: Option<u64>,
    /// Capacidade atual ÷ capacidade de fábrica.
    pub health_pct: Option<f64>,
    pub cycles: Option<u64>,
    pub power_w: Option<f64>,
}

pub fn battery_health(full: Option<u64>, design: Option<u64>) -> Option<f64> {
    match (full, design) {
        (Some(f), Some(d)) if d > 0 => Some(f as f64 * 100.0 / d as f64),
        _ => None,
    }
}

pub fn read_batteries() -> Vec<Battery> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if read_trim(p.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        let full = read_u64(p.join("energy_full")).or_else(|| read_u64(p.join("charge_full")));
        let design = read_u64(p.join("energy_full_design")).or_else(|| read_u64(p.join("charge_full_design")));
        let power_w = read_u64(p.join("power_now")).map(|uw| uw as f64 / 1e6);
        out.push(Battery {
            name: e.file_name().to_string_lossy().into(),
            status: read_trim(p.join("status")).unwrap_or_default(),
            capacity_pct: read_u64(p.join("capacity")),
            health_pct: battery_health(full, design),
            cycles: read_u64(p.join("cycle_count")).filter(|c| *c > 0),
            power_w: power_w.filter(|w| *w > 0.0),
        });
    }
    out
}

pub fn on_ac_power() -> Option<bool> {
    let rd = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for e in rd.flatten() {
        if read_trim(e.path().join("type")).as_deref() == Some("Mains") {
            return Some(read_u64(e.path().join("online")) == Some(1));
        }
    }
    None
}

// ---------------------------------------------------------------- GPU

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Gpu {
    pub card: String,
    pub driver: String,
    pub vendor: String,
    pub name: String,
    pub pci_slot: String,
    /// GPU que inicializou a tela (padrão).
    pub boot_vga: bool,
    pub cur_freq_mhz: Option<u64>,
    pub max_freq_mhz: Option<u64>,
    /// Uso 0..=100 quando o driver informa diretamente (amdgpu/nvidia).
    pub busy_pct: Option<f64>,
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    pub temp_c: Option<f64>,
    /// i915: ms acumulados em RC6 (ocioso). O coletor transforma em uso.
    pub rc6_ms: Option<u64>,
}

pub fn vendor_name(id: &str) -> &'static str {
    match id.trim().to_lowercase().as_str() {
        "0x8086" => "Intel",
        "0x10de" => "NVIDIA",
        "0x1002" => "AMD",
        _ => "Outro",
    }
}

/// Converte a saída de `lspci -mm -s SLOT` no nome do dispositivo.
pub fn parse_lspci_mm_name(s: &str) -> Option<String> {
    // Campos entre aspas: classe, fabricante, dispositivo.
    let quoted: Vec<&str> = s.split('"').collect();
    quoted.get(5).map(|d| d.to_string()).filter(|d| !d.is_empty())
}

/// Linha de `nvidia-smi --query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi(line: &str) -> Option<(String, f64, u64, u64, f64)> {
    let f: Vec<&str> = line.split(',').map(str::trim).collect();
    if f.len() < 5 {
        return None;
    }
    let mib = 1024 * 1024;
    Some((
        f[0].to_string(),
        f[1].parse().ok()?,
        f[2].parse::<u64>().ok()? * mib,
        f[3].parse::<u64>().ok()? * mib,
        f[4].parse().ok()?,
    ))
}

pub fn read_gpus(with_names: bool) -> Vec<Gpu> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/class/drm") else {
        return out;
    };
    let mut cards: Vec<_> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("card") && !n.contains('-')
        })
        .map(|e| e.path())
        .collect();
    cards.sort();
    let mut nvidia_lines = None;
    for c in cards {
        let dev = c.join("device");
        let driver = std::fs::read_link(dev.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let pci_slot = std::fs::canonicalize(&dev)
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let mut g = Gpu {
            card: c.file_name().unwrap_or_default().to_string_lossy().into(),
            vendor: vendor_name(&read_trim(dev.join("vendor")).unwrap_or_default()).into(),
            boot_vga: read_u64(dev.join("boot_vga")) == Some(1),
            driver: driver.clone(),
            pci_slot: pci_slot.clone(),
            ..Default::default()
        };
        if with_names {
            let short = pci_slot.trim_start_matches("0000:");
            g.name = crate::util::run_capture("lspci", &["-mm", "-s", short])
                .and_then(|s| parse_lspci_mm_name(&s))
                .unwrap_or_else(|| format!("GPU {}", g.vendor));
        }
        match driver.as_str() {
            "i915" | "xe" => {
                g.cur_freq_mhz = read_u64(c.join("gt_act_freq_mhz")).or_else(|| read_u64(c.join("gt_cur_freq_mhz")));
                g.max_freq_mhz = read_u64(c.join("gt_RP0_freq_mhz")).or_else(|| read_u64(c.join("gt_max_freq_mhz")));
                g.rc6_ms =
                    read_u64(c.join("gt/gt0/rc6_residency_ms")).or_else(|| read_u64(c.join("power/rc6_residency_ms")));
            }
            "amdgpu" => {
                g.busy_pct = read_u64(dev.join("gpu_busy_percent")).map(|v| v as f64);
                g.vram_used = read_u64(dev.join("mem_info_vram_used"));
                g.vram_total = read_u64(dev.join("mem_info_vram_total"));
                if let Ok(h) = std::fs::read_dir(dev.join("hwmon")) {
                    if let Some(hd) = h.flatten().next() {
                        g.temp_c = crate::util::read_i64(hd.path().join("temp1_input")).map(|m| m as f64 / 1000.0);
                    }
                }
            }
            "nvidia" => {
                let lines = nvidia_lines.get_or_insert_with(|| {
                    crate::util::run_capture(
                        "nvidia-smi",
                        &[
                            "--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu",
                            "--format=csv,noheader,nounits",
                        ],
                    )
                    .unwrap_or_default()
                    .lines()
                    .map(String::from)
                    .collect::<Vec<_>>()
                });
                let idx = out.iter().filter(|x: &&Gpu| x.driver == "nvidia").count();
                if let Some((name, busy, used, total, temp)) = lines.get(idx).and_then(|l| parse_nvidia_smi(l)) {
                    g.name = name;
                    g.busy_pct = Some(busy);
                    g.vram_used = Some(used);
                    g.vram_total = Some(total);
                    g.temp_c = Some(temp);
                }
            }
            _ => {}
        }
        out.push(g);
    }
    out
}

/// Ferramentas de troca de GPU encontradas no sistema.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuSwitching {
    /// `switcherooctl` (switcheroo-control): abre um app na GPU dedicada.
    pub switcheroo: bool,
    /// `prime-select` (Ubuntu + NVIDIA): modo atual (`intel`, `nvidia`, `on-demand`).
    pub prime_mode: Option<String>,
}

pub fn read_gpu_switching() -> GpuSwitching {
    GpuSwitching {
        switcheroo: crate::util::which("switcherooctl").is_some(),
        prime_mode: crate::util::which("prime-select")
            .and_then(|_| crate::util::run_capture("prime-select", &["query"]))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    }
}

// ---------------------------------------------------------------- RAM (SMBIOS tipo 17)

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryModule {
    pub locator: String,
    pub bank: String,
    pub size_mib: u64,
    pub mem_type: String,
    pub form_factor: String,
    pub speed_mts: u16,
    pub configured_speed_mts: u16,
    pub manufacturer: String,
    pub part_number: String,
    pub serial: String,
    pub data_width: u16,
    pub total_width: u16,
}

impl MemoryModule {
    pub fn is_empty_slot(&self) -> bool {
        self.size_mib == 0
    }
    /// Largura total > largura de dados indica ECC.
    pub fn ecc(&self) -> bool {
        self.total_width > self.data_width && self.data_width > 0 && self.total_width != 0xFFFF
    }
}

fn smbios_mem_type(code: u8) -> &'static str {
    match code {
        0x12 => "DDR",
        0x13 => "DDR2",
        0x18 => "DDR3",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x02 => "Desconhecido",
        _ => "Outro",
    }
}

fn smbios_form_factor(code: u8) -> &'static str {
    match code {
        0x09 => "DIMM",
        0x0D => "SO-DIMM",
        0x0B => "Soldada na placa",
        0x0F => "FB-DIMM",
        0x10 => "Die",
        _ => "Outro",
    }
}

/// Decodifica a estrutura bruta SMBIOS tipo 17 (`/sys/firmware/dmi/entries/17-N/raw`).
pub fn parse_smbios_type17(raw: &[u8]) -> Option<MemoryModule> {
    if raw.len() < 0x15 || raw[0] != 17 {
        return None;
    }
    let len = raw[1] as usize;
    if raw.len() < len {
        return None;
    }
    let u16_at = |o: usize| -> u16 {
        if o + 1 < len {
            u16::from_le_bytes([raw[o], raw[o + 1]])
        } else {
            0
        }
    };
    let u32_at = |o: usize| -> u32 {
        if o + 3 < len {
            u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]])
        } else {
            0
        }
    };
    let byte = |o: usize| -> u8 {
        if o < len {
            raw[o]
        } else {
            0
        }
    };
    // Strings depois da área formatada, separadas por NUL.
    let strings: Vec<String> = raw[len..]
        .split(|b| *b == 0)
        .take_while(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).trim().to_string())
        .collect();
    let s = |o: usize| -> String {
        let idx = byte(o) as usize;
        if idx == 0 {
            String::new()
        } else {
            strings.get(idx - 1).cloned().unwrap_or_default()
        }
    };
    let size_raw = u16_at(0x0C);
    let size_mib = match size_raw {
        0 | 0xFFFF => 0,
        0x7FFF => (u32_at(0x1C) & 0x7FFF_FFFF) as u64,
        v if v & 0x8000 != 0 => ((v & 0x7FFF) as u64) / 1024,
        v => v as u64,
    };
    Some(MemoryModule {
        locator: s(0x10),
        bank: s(0x11),
        size_mib,
        mem_type: smbios_mem_type(byte(0x12)).into(),
        form_factor: smbios_form_factor(byte(0x0E)).into(),
        speed_mts: u16_at(0x15),
        configured_speed_mts: u16_at(0x20),
        manufacturer: s(0x17),
        serial: s(0x18),
        part_number: s(0x1A),
        data_width: u16_at(0x0A),
        total_width: u16_at(0x08),
    })
}

/// Lê os módulos de RAM. Exige root (os arquivos `raw` são 0400).
pub fn read_memory_modules() -> Result<Vec<MemoryModule>, String> {
    let rd = std::fs::read_dir("/sys/firmware/dmi/entries").map_err(|e| e.to_string())?;
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("17-"))
        .map(|e| e.path().join("raw"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for p in paths {
        let raw = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if let Some(m) = parse_smbios_type17(&raw) {
            out.push(m);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- NVMe SMART

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NvmeHealth {
    pub device: String,
    pub model: String,
    pub critical_warning: u8,
    pub temp_c: f64,
    pub available_spare_pct: u8,
    pub spare_threshold_pct: u8,
    /// Desgaste estimado pelo fabricante (pode passar de 100).
    pub percentage_used: u8,
    pub data_written: u64,
    pub data_read: u64,
    pub power_on_hours: u64,
    pub power_cycles: u64,
    pub unsafe_shutdowns: u64,
    pub media_errors: u64,
    pub error_log_entries: u64,
}

impl NvmeHealth {
    pub fn warnings(&self) -> Vec<&'static str> {
        let w = self.critical_warning;
        let mut v = Vec::new();
        if w & 0x01 != 0 {
            v.push("reserva de blocos abaixo do limite");
        }
        if w & 0x02 != 0 {
            v.push("temperatura fora do limite");
        }
        if w & 0x04 != 0 {
            v.push("confiabilidade degradada por erros de mídia");
        }
        if w & 0x08 != 0 {
            v.push("unidade em modo somente leitura");
        }
        if w & 0x10 != 0 {
            v.push("falha no backup volátil");
        }
        v
    }
}

fn le_u128_capped(b: &[u8]) -> u64 {
    let mut a = [0u8; 16];
    a.copy_from_slice(&b[..16]);
    u128::from_le_bytes(a).min(u64::MAX as u128) as u64
}

/// Decodifica a página de log SMART/Health (LID 0x02, 512 bytes).
pub fn parse_nvme_smart_log(b: &[u8]) -> Option<NvmeHealth> {
    if b.len() < 512 {
        return None;
    }
    // Unidades de dados = 1000 blocos de 512 bytes.
    let unit = 512_000u64;
    let kelvin = u16::from_le_bytes([b[1], b[2]]) as f64;
    Some(NvmeHealth {
        critical_warning: b[0],
        temp_c: if kelvin > 0.0 { kelvin - 273.15 } else { 0.0 },
        available_spare_pct: b[3],
        spare_threshold_pct: b[4],
        percentage_used: b[5],
        data_read: le_u128_capped(&b[32..48]).saturating_mul(unit),
        data_written: le_u128_capped(&b[48..64]).saturating_mul(unit),
        power_cycles: le_u128_capped(&b[112..128]),
        power_on_hours: le_u128_capped(&b[128..144]),
        unsafe_shutdowns: le_u128_capped(&b[144..160]),
        media_errors: le_u128_capped(&b[160..176]),
        error_log_entries: le_u128_capped(&b[176..192]),
        ..Default::default()
    })
}

#[repr(C)]
#[derive(Default)]
struct NvmeAdminCmd {
    opcode: u8,
    flags: u8,
    rsvd1: u16,
    nsid: u32,
    cdw2: u32,
    cdw3: u32,
    metadata: u64,
    addr: u64,
    metadata_len: u32,
    data_len: u32,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
    timeout_ms: u32,
    result: u32,
}

/// `_IOWR('N', 0x41, struct nvme_admin_cmd)`.
const NVME_IOCTL_ADMIN_CMD: libc::c_ulong = 0xC048_4E41;

/// Lê o SMART de um controlador NVMe (`/dev/nvme0`). Exige root.
pub fn read_nvme_health(ctrl: &Path) -> Result<NvmeHealth, String> {
    use std::os::fd::AsRawFd;
    const _: () = assert!(std::mem::size_of::<NvmeAdminCmd>() == 72);
    let f = std::fs::File::open(ctrl).map_err(|e| format!("{}: {e}", ctrl.display()))?;
    let mut buf = vec![0u8; 512];
    let mut cmd = NvmeAdminCmd {
        opcode: 0x02, // Get Log Page
        nsid: 0xFFFF_FFFF,
        addr: buf.as_mut_ptr() as u64,
        data_len: 512,
        cdw10: (127 << 16) | 0x02, // NUMDL = 512/4 - 1, LID = SMART/Health
        timeout_ms: 5000,
        ..Default::default()
    };
    // SAFETY: `cmd` segue o layout de `struct nvme_admin_cmd` (72 bytes,
    // verificado acima) e `buf` vive até o fim da chamada.
    let r = unsafe { libc::ioctl(f.as_raw_fd(), NVME_IOCTL_ADMIN_CMD as _, &mut cmd) };
    if r != 0 {
        return Err(format!("ioctl NVMe falhou: {}", std::io::Error::last_os_error()));
    }
    let mut h = parse_nvme_smart_log(&buf).ok_or("log SMART curto")?;
    let name = ctrl.file_name().unwrap_or_default().to_string_lossy().into_owned();
    h.model = read_trim(format!("/sys/class/nvme/{name}/model")).unwrap_or_default();
    h.device = name;
    Ok(h)
}

pub fn nvme_controllers() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir("/sys/class/nvme")
        .map(|rd| {
            rd.flatten()
                .map(|e| PathBuf::from("/dev").join(e.file_name()))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Relatório que só o helper (root) consegue montar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PrivilegedHwReport {
    pub memory_modules: Vec<MemoryModule>,
    pub memory_error: Option<String>,
    pub nvme: Vec<NvmeHealth>,
    pub nvme_errors: Vec<String>,
}

pub fn privileged_hw_report() -> PrivilegedHwReport {
    let mut r = PrivilegedHwReport::default();
    match read_memory_modules() {
        Ok(m) => r.memory_modules = m,
        Err(e) => r.memory_error = Some(e),
    }
    for c in nvme_controllers() {
        match read_nvme_health(&c) {
            Ok(h) => r.nvme.push(h),
            Err(e) => r.nvme_errors.push(e),
        }
    }
    r
}

// ---------------------------------------------------------------- falhas (log do kernel + contadores)

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FaultKind {
    OutOfMemory,
    DiskIo,
    Filesystem,
    MachineCheck,
    MemoryEcc,
    Pcie,
    Gpu,
    Thermal,
    Usb,
}

impl FaultKind {
    pub fn label(self) -> &'static str {
        match self {
            FaultKind::OutOfMemory => "Falta de memória (OOM)",
            FaultKind::DiskIo => "Erro de leitura/gravação em disco",
            FaultKind::Filesystem => "Erro no sistema de arquivos",
            FaultKind::MachineCheck => "Erro de hardware da CPU (MCE)",
            FaultKind::MemoryEcc => "Erro de memória RAM",
            FaultKind::Pcie => "Erro no barramento PCIe",
            FaultKind::Gpu => "Travamento/erro de GPU",
            FaultKind::Thermal => "Superaquecimento",
            FaultKind::Usb => "Falha em dispositivo USB",
        }
    }

    /// Indica possível defeito físico (e não só falta de recurso).
    pub fn is_hardware(self) -> bool {
        !matches!(self, FaultKind::OutOfMemory)
    }

    pub fn advice(self) -> &'static str {
        match self {
            FaultKind::OutOfMemory => "O kernel matou um processo por falta de RAM+swap. Aumente a zram/swapfile (preset Notebook p/ IA) ou feche apps pesados.",
            FaultKind::DiskIo => "Pode indicar SSD/HD com defeito, cabo ou conector ruim. Veja a saúde NVMe/SMART e faça backup.",
            FaultKind::Filesystem => "Rode uma verificação (fsck) no próximo boot e faça backup.",
            FaultKind::MachineCheck => "A CPU reportou erro interno. Se repetir, verifique temperatura, BIOS e a memória (memtest86+).",
            FaultKind::MemoryEcc => "Erro de memória detectado. Rode o memtest86+ e, se confirmar, troque o módulo.",
            FaultKind::Pcie => "Erros PCIe (AER) corrigidos são comuns em alguns notebooks; muitos e repetidos indicam problema de placa ou energia.",
            FaultKind::Gpu => "A GPU travou e foi reiniciada. Atualize o kernel/driver; se repetir com temperatura alta, pode ser hardware.",
            FaultKind::Thermal => "A CPU passou do limite de temperatura. Limpe as ventoinhas, troque a pasta térmica ou use o modo de resfriamento.",
            FaultKind::Usb => "Dispositivo USB falhou ao ser reconhecido: cabo, porta ou energia insuficiente.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaultEvent {
    pub kind: FaultKind,
    /// Timestamp como veio do journal (ISO 8601).
    pub when: String,
    pub message: String,
    /// Para OOM: nome do processo morto.
    pub process: Option<String>,
}

/// Classifica uma mensagem do kernel. `None` = não é falha conhecida.
pub fn classify_kernel_message(msg: &str) -> Option<FaultKind> {
    let m = msg.to_lowercase();
    let has = |s: &str| m.contains(s);
    if has("out of memory: killed process") || has("oom-kill:") && has("killed") {
        return Some(FaultKind::OutOfMemory);
    }
    if has("machine check") || has("mce: [hardware error]") || has("[hardware error]") && has("cpu") {
        return Some(FaultKind::MachineCheck);
    }
    if has("edac") && (has(" ce ") || has(" ue ") || has("error")) || has("memory failure") {
        return Some(FaultKind::MemoryEcc);
    }
    if has("pcie bus error") || has("aer:") && has("error") {
        return Some(FaultKind::Pcie);
    }
    if has("gpu hang")
        || has("ring gfx timeout")
        || has("nvrm: xid")
        || has("gpu reset")
        || (has("i915") && has("hang"))
    {
        return Some(FaultKind::Gpu);
    }
    if has("temperature above threshold") || has("critical temperature") || has("thermal shutdown") {
        return Some(FaultKind::Thermal);
    }
    if has("ext4-fs error") || has("btrfs error") || has("xfs") && has("corruption") || has("fat-fs") && has("error") {
        return Some(FaultKind::Filesystem);
    }
    if has("i/o error")
        || has("blk_update_request")
        || has("critical medium error")
        || (has("nvme") && has("timeout"))
        || has("uncorrectable error")
        || has("ata") && has("failed command")
    {
        return Some(FaultKind::DiskIo);
    }
    if has("usb") && (has("device descriptor read") || has("unable to enumerate") || has("over-current")) {
        return Some(FaultKind::Usb);
    }
    None
}

/// Extrai `(nome)` de "Out of memory: Killed process 123 (brave) …".
pub fn oom_process(msg: &str) -> Option<String> {
    let i = msg.find("Killed process")?;
    let rest = &msg[i..];
    let a = rest.find('(')?;
    let b = rest[a..].find(')')? + a;
    Some(rest[a + 1..b].to_string())
}

/// Lê linhas `journalctl -o short-iso`: "2026-12-07T02:07:23-03:00 host kernel: msg".
pub fn parse_kernel_log(text: &str) -> Vec<FaultEvent> {
    text.lines()
        .filter_map(|line| {
            let (when, rest) = line.split_once(' ')?;
            // Remove "host kernel: " sem expor o hostname na mensagem.
            let msg = rest.split_once("kernel: ").map(|(_, m)| m).unwrap_or(rest).trim();
            let kind = classify_kernel_message(msg)?;
            let process = if kind == FaultKind::OutOfMemory {
                oom_process(msg)
            } else {
                None
            };
            Some(FaultEvent {
                kind,
                when: when.to_string(),
                message: msg.to_string(),
                process,
            })
        })
        .collect()
}

/// Falhas dos últimos `days` dias (journal; precisa estar no grupo adm/systemd-journal).
pub fn read_kernel_faults(days: u32) -> Result<Vec<FaultEvent>, String> {
    let since = format!("-{days}d");
    let out = std::process::Command::new("journalctl")
        .args([
            "-k",
            "-p",
            "warning",
            "--since",
            &since,
            "-o",
            "short-iso",
            "--no-pager",
            "-q",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("journalctl indisponível: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() && !out.status.success() {
        return Err("sem acesso ao log do kernel (entre no grupo adm ou systemd-journal)".into());
    }
    Ok(parse_kernel_log(&text))
}

/// Contadores de erro que o kernel expõe sem root.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ErrorCounters {
    /// (dispositivo PCI, corrigíveis, fatais+não fatais)
    pub pcie_aer: Vec<(String, u64, u64)>,
    /// EDAC: (controlador, erros corrigidos, não corrigidos)
    pub edac: Vec<(String, u64, u64)>,
}

/// Soma a última coluna "TOTAL_ERR_* N" de um arquivo AER.
pub fn parse_aer_total(s: &str) -> u64 {
    s.lines()
        .find_map(|l| {
            let (k, v) = l.rsplit_once(' ')?;
            k.starts_with("TOTAL_ERR").then(|| v.trim().parse().ok()).flatten()
        })
        .unwrap_or(0)
}

pub fn read_error_counters() -> ErrorCounters {
    let mut c = ErrorCounters::default();
    if let Ok(rd) = std::fs::read_dir("/sys/bus/pci/devices") {
        for e in rd.flatten() {
            let p = e.path();
            let Some(cor) = read_opt(p.join("aer_dev_correctable")) else {
                continue;
            };
            let cor = parse_aer_total(&cor);
            let fatal = read_opt(p.join("aer_dev_fatal"))
                .map(|s| parse_aer_total(&s))
                .unwrap_or(0)
                + read_opt(p.join("aer_dev_nonfatal"))
                    .map(|s| parse_aer_total(&s))
                    .unwrap_or(0);
            if cor + fatal > 0 {
                c.pcie_aer.push((e.file_name().to_string_lossy().into(), cor, fatal));
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir("/sys/devices/system/edac/mc") {
        for e in rd.flatten() {
            let p = e.path();
            if let (Some(ce), Some(ue)) = (read_u64(p.join("ce_count")), read_u64(p.join("ue_count"))) {
                c.edac.push((e.file_name().to_string_lossy().into(), ce, ue));
            }
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_log() {
        let log = "2026-12-04T18:51:47-03:00 meu-host kernel: Out of memory: Killed process 1042513 (java) total-vm:7247176kB, anon-rss:2627164kB\n\
2026-12-04T17:06:02-03:00 meu-host kernel: i915 0000:00:02.0: [drm] GPU HANG: ecode 9:1:85dffffb, in Xorg\n\
2026-12-05T10:00:00-03:00 meu-host kernel: blk_update_request: I/O error, dev sda, sector 1234\n\
2026-12-05T10:00:01-03:00 meu-host kernel: pcieport 0000:00:1c.0: AER: Corrected error received: 0000:00:1c.0\n\
2026-12-05T10:00:02-03:00 meu-host kernel: mce: [Hardware Error]: Machine check events logged\n\
2026-12-05T10:00:03-03:00 meu-host kernel: CPU0: Core temperature above threshold, cpu clock throttled\n\
2026-12-05T10:00:04-03:00 meu-host kernel: usb 1-2: device descriptor read/64, error -71\n\
2026-12-05T10:00:05-03:00 meu-host kernel: ACPI Error: Aborting method \\_SB.IETM._OSC\n";
        let ev = parse_kernel_log(log);
        let kinds: Vec<FaultKind> = ev.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                FaultKind::OutOfMemory,
                FaultKind::Gpu,
                FaultKind::DiskIo,
                FaultKind::Pcie,
                FaultKind::MachineCheck,
                FaultKind::Thermal,
                FaultKind::Usb
            ]
        );
        assert_eq!(ev[0].process.as_deref(), Some("java"));
        assert!(!ev[0].message.contains("meu-host"));
    }

    #[test]
    fn smbios_type17() {
        // Estrutura mínima de 0x28 bytes + strings.
        let mut raw = vec![0u8; 0x28];
        raw[0] = 17;
        raw[1] = 0x28;
        raw[0x08..0x0A].copy_from_slice(&64u16.to_le_bytes()); // total width
        raw[0x0A..0x0C].copy_from_slice(&64u16.to_le_bytes()); // data width
        raw[0x0C..0x0E].copy_from_slice(&8192u16.to_le_bytes()); // 8 GiB
        raw[0x0E] = 0x0D; // SO-DIMM
        raw[0x10] = 1; // locator
        raw[0x11] = 2; // bank
        raw[0x12] = 0x1A; // DDR4
        raw[0x15..0x17].copy_from_slice(&2666u16.to_le_bytes());
        raw[0x17] = 3; // fabricante
        raw[0x18] = 0; // sem serial
        raw[0x1A] = 4; // part number
        raw[0x20..0x22].copy_from_slice(&2400u16.to_le_bytes());
        raw.extend_from_slice(b"DIMM 0\0BANK 0\0Samsung\0M471A1K43DB1-CWE  \0\0");
        let m = parse_smbios_type17(&raw).unwrap();
        assert_eq!(m.size_mib, 8192);
        assert_eq!(m.mem_type, "DDR4");
        assert_eq!(m.form_factor, "SO-DIMM");
        assert_eq!(m.locator, "DIMM 0");
        assert_eq!(m.manufacturer, "Samsung");
        assert_eq!(m.part_number, "M471A1K43DB1-CWE");
        assert_eq!(m.serial, "");
        assert_eq!(m.speed_mts, 2666);
        assert_eq!(m.configured_speed_mts, 2400);
        assert!(!m.ecc());

        // Tamanho estendido (0x7FFF) e slot vazio.
        raw[0x0C..0x0E].copy_from_slice(&0x7FFFu16.to_le_bytes());
        raw[0x1C..0x20].copy_from_slice(&65536u32.to_le_bytes());
        assert_eq!(parse_smbios_type17(&raw).unwrap().size_mib, 65536);
        raw[0x0C..0x0E].copy_from_slice(&0u16.to_le_bytes());
        assert!(parse_smbios_type17(&raw).unwrap().is_empty_slot());
        assert!(parse_smbios_type17(&[16, 4, 0, 0]).is_none());
    }

    #[test]
    fn nvme_smart() {
        let mut b = vec![0u8; 512];
        b[0] = 0x04;
        b[1..3].copy_from_slice(&313u16.to_le_bytes()); // 39,85 °C
        b[3] = 100;
        b[4] = 10;
        b[5] = 7;
        b[48..56].copy_from_slice(&20_000_000u64.to_le_bytes()); // unidades escritas
        b[128..136].copy_from_slice(&5000u64.to_le_bytes());
        b[160..168].copy_from_slice(&2u64.to_le_bytes());
        let h = parse_nvme_smart_log(&b).unwrap();
        assert_eq!(h.percentage_used, 7);
        assert_eq!(h.data_written, 20_000_000 * 512_000);
        assert_eq!(h.power_on_hours, 5000);
        assert_eq!(h.media_errors, 2);
        assert!((h.temp_c - 39.85).abs() < 0.01);
        assert_eq!(h.warnings(), vec!["confiabilidade degradada por erros de mídia"]);
        assert!(parse_nvme_smart_log(&b[..100]).is_none());
    }

    #[test]
    fn battery_and_misc() {
        let h = battery_health(Some(29_080_000), Some(35_000_000)).unwrap();
        assert!((h - 83.08).abs() < 0.01);
        assert_eq!(battery_health(Some(1), Some(0)), None);
        assert_eq!(parse_aer_total("RxErr 0\nBadTLP 2\nTOTAL_ERR_COR 5\n"), 5);
        assert_eq!(
            parse_lspci_mm_name(
                "00:02.0 \"VGA compatible controller\" \"Intel Corporation\" \"CometLake-U GT2 [UHD Graphics]\" -r02"
            )
            .as_deref(),
            Some("CometLake-U GT2 [UHD Graphics]")
        );
        let (name, busy, used, total, temp) = parse_nvidia_smi("NVIDIA GeForce MX350, 12, 300, 2048, 55").unwrap();
        assert_eq!(name, "NVIDIA GeForce MX350");
        assert_eq!((busy, temp), (12.0, 55.0));
        assert_eq!((used, total), (300 * 1024 * 1024, 2048 * 1024 * 1024));
        assert_eq!(ideapad_fan_mode_name(4), "Resfriamento máximo");
        let temps = vec![
            TempSensor {
                chip: "nvme".into(),
                label: "Composite".into(),
                celsius: 40.0,
                crit: None,
            },
            TempSensor {
                chip: "coretemp".into(),
                label: "Package id 0".into(),
                celsius: 61.0,
                crit: Some(100.0),
            },
        ];
        assert_eq!(cpu_temp(&temps), Some(61.0));
        assert!(hw_value_allowed("fan_mode", "4"));
        assert!(!hw_value_allowed("fan_mode", "3"));
        assert!(!hw_value_allowed("qualquer", "1"));
    }
}
