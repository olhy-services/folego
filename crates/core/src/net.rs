//! Rede: interfaces e tráfego (`/proc/net/dev`), Wi-Fi, conexões TCP por
//! processo e aparelhos na rede local (tabela ARP).
//!
//! Nada aqui fala com a internet. A busca de aparelhos só manda pacotes UDP
//! vazios para a própria sub-rede (para o kernel descobrir os MACs via ARP),
//! e só quando o usuário pede.

use crate::util::{read_opt, read_trim, read_u64};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::Ipv4Addr;

// ---------------------------------------------------------------- tráfego

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct IfCounters {
    pub rx_bytes: u64,
    pub rx_packets: u64,
    pub rx_errs: u64,
    pub rx_drop: u64,
    pub tx_bytes: u64,
    pub tx_packets: u64,
    pub tx_errs: u64,
    pub tx_drop: u64,
}

pub fn parse_net_dev(s: &str) -> Vec<(String, IfCounters)> {
    s.lines()
        .skip(2)
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() < 16 {
                return None;
            }
            Some((
                name.trim().to_string(),
                IfCounters {
                    rx_bytes: v[0],
                    rx_packets: v[1],
                    rx_errs: v[2],
                    rx_drop: v[3],
                    tx_bytes: v[8],
                    tx_packets: v[9],
                    tx_errs: v[10],
                    tx_drop: v[11],
                },
            ))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IfKind {
    Wifi,
    Ethernet,
    Loopback,
    /// Docker, bridges, veth, VPN e afins.
    Virtual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interface {
    pub name: String,
    pub kind: IfKind,
    pub up: bool,
    pub mac: String,
    pub speed_mbps: Option<u64>,
    /// "192.168.0.10/24".
    pub ipv4: Vec<String>,
    pub ipv6: usize,
    pub counters: IfCounters,
}

fn if_kind(name: &str) -> IfKind {
    let base = format!("/sys/class/net/{name}");
    if name == "lo" {
        IfKind::Loopback
    } else if std::path::Path::new(&format!("{base}/wireless")).exists()
        || std::path::Path::new(&format!("{base}/phy80211")).exists()
    {
        IfKind::Wifi
    } else if std::path::Path::new(&format!("{base}/device")).exists() {
        IfKind::Ethernet
    } else {
        IfKind::Virtual
    }
}

/// Endereços IPv4 (com prefixo) e quantidade de IPv6 de cada interface.
fn addresses() -> HashMap<String, (Vec<String>, usize)> {
    let mut out: HashMap<String, (Vec<String>, usize)> = HashMap::new();
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs aloca a lista; liberamos com freeifaddrs no fim.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return out;
    }
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: `cur` aponta para um nó válido da lista.
        let ifa = unsafe { &*cur };
        cur = ifa.ifa_next;
        if ifa.ifa_addr.is_null() || ifa.ifa_name.is_null() {
            continue;
        }
        // SAFETY: nome é uma string C válida enquanto a lista existir.
        let name = unsafe { std::ffi::CStr::from_ptr(ifa.ifa_name) }
            .to_string_lossy()
            .to_string();
        let fam = unsafe { (*ifa.ifa_addr).sa_family } as i32;
        let e = out.entry(name).or_default();
        if fam == libc::AF_INET {
            // SAFETY: família AF_INET ⇒ sockaddr_in.
            let a = unsafe { &*(ifa.ifa_addr as *const libc::sockaddr_in) };
            let ip = Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr));
            let prefix = if ifa.ifa_netmask.is_null() {
                32
            } else {
                let m = unsafe { &*(ifa.ifa_netmask as *const libc::sockaddr_in) };
                u32::from_be(m.sin_addr.s_addr).count_ones()
            };
            e.0.push(format!("{ip}/{prefix}"));
        } else if fam == libc::AF_INET6 {
            e.1 += 1;
        }
    }
    // SAFETY: lista alocada por getifaddrs.
    unsafe { libc::freeifaddrs(head) };
    out
}

pub fn read_interfaces() -> Vec<Interface> {
    let counters = read_opt("/proc/net/dev").map(|s| parse_net_dev(&s)).unwrap_or_default();
    let addrs = addresses();
    let mut out: Vec<Interface> = counters
        .into_iter()
        .map(|(name, c)| {
            let base = format!("/sys/class/net/{name}");
            let (ipv4, ipv6) = addrs.get(&name).cloned().unwrap_or_default();
            Interface {
                kind: if_kind(&name),
                up: read_trim(format!("{base}/operstate"))
                    .map(|s| s == "up")
                    .unwrap_or(false),
                mac: read_trim(format!("{base}/address")).unwrap_or_default(),
                // Interfaces virtuais e Wi-Fi reportam velocidades sem sentido.
                speed_mbps: (if_kind(&name) == IfKind::Ethernet)
                    .then(|| read_u64(format!("{base}/speed")))
                    .flatten()
                    .filter(|s| *s > 0 && *s < 1_000_000),
                ipv4,
                ipv6,
                counters: c,
                name,
            }
        })
        .collect();
    out.sort_by_key(|i| (i.kind as u8, i.name.clone()));
    out
}

/// Gateway padrão IPv4 e a interface dele (`/proc/net/route`).
pub fn parse_default_route(s: &str) -> Option<(String, Ipv4Addr)> {
    s.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 3 || f[1] != "00000000" {
            return None;
        }
        let gw = u32::from_str_radix(f[2], 16).ok()?;
        // A tabela usa a ordem de bytes da máquina (little-endian no x86/ARM).
        Some((f[0].to_string(), Ipv4Addr::from(gw.swap_bytes())))
    })
}

pub fn default_route() -> Option<(String, Ipv4Addr)> {
    read_opt("/proc/net/route").and_then(|s| parse_default_route(&s))
}

// ---------------------------------------------------------------- Wi-Fi

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WifiInfo {
    pub ssid: String,
    /// 0..=100 segundo o NetworkManager.
    pub signal: Option<u8>,
    pub signal_dbm: Option<i32>,
    pub freq_mhz: Option<u32>,
    pub rate: String,
    pub security: String,
}

/// `/proc/net/wireless` → (interface, nível do sinal em dBm).
pub fn parse_proc_wireless(s: &str) -> Vec<(String, i32)> {
    s.lines()
        .skip(2)
        .filter_map(|l| {
            let (name, rest) = l.split_once(':')?;
            let f: Vec<&str> = rest.split_whitespace().collect();
            let lvl: f64 = f.get(2)?.trim_end_matches('.').parse().ok()?;
            Some((name.trim().to_string(), lvl as i32))
        })
        .collect()
}

/// Divide uma linha `nmcli -t` respeitando `\:` escapado.
fn split_terse(l: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut esc = false;
    for c in l.chars() {
        if esc {
            out.last_mut().unwrap().push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == ':' {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

/// `nmcli -t -f IN-USE,SSID,SIGNAL,FREQ,RATE,SECURITY dev wifi list`.
pub fn parse_nmcli_wifi(s: &str) -> Option<WifiInfo> {
    s.lines()
        .map(split_terse)
        .find(|f| f.first().map(|x| x == "*").unwrap_or(false))
        .map(|f| {
            let g = |i: usize| f.get(i).cloned().unwrap_or_default();
            WifiInfo {
                ssid: g(1),
                signal: g(2).parse().ok(),
                signal_dbm: None,
                freq_mhz: g(3).split_whitespace().next().and_then(|x| x.parse().ok()),
                rate: g(4),
                security: g(5),
            }
        })
}

/// Wi-Fi conectado agora (usa o nmcli, se existir; sem nova varredura).
pub fn read_wifi() -> Option<WifiInfo> {
    let out = std::process::Command::new("nmcli")
        .args([
            "-t",
            "-f",
            "IN-USE,SSID,SIGNAL,FREQ,RATE,SECURITY",
            "dev",
            "wifi",
            "list",
            "--rescan",
            "no",
        ])
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let mut w = parse_nmcli_wifi(&String::from_utf8_lossy(&out.stdout))?;
    w.signal_dbm = read_opt("/proc/net/wireless")
        .map(|s| parse_proc_wireless(&s))
        .and_then(|v| v.first().map(|x| x.1));
    Some(w)
}

pub fn wifi_band(freq_mhz: u32) -> &'static str {
    match freq_mhz {
        2400..=2500 => "2,4 GHz",
        4900..=5900 => "5 GHz",
        5925..=7125 => "6 GHz",
        _ => "",
    }
}

// ---------------------------------------------------------------- conexões

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conn {
    pub local: String,
    pub remote: String,
    pub remote_port: u16,
    pub listen: bool,
    pub inode: u64,
}

fn parse_hex_addr(s: &str) -> Option<(String, u16)> {
    let (a, p) = s.split_once(':')?;
    let port = u16::from_str_radix(p, 16).ok()?;
    let ip = if a.len() == 8 {
        Ipv4Addr::from(u32::from_str_radix(a, 16).ok()?.swap_bytes()).to_string()
    } else if a.len() == 32 {
        let mut b = [0u8; 16];
        for i in 0..4 {
            let w = u32::from_str_radix(&a[i * 8..i * 8 + 8], 16).ok()?.swap_bytes();
            b[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        let v6 = std::net::Ipv6Addr::from(b);
        v6.to_ipv4_mapped()
            .map(|v4| v4.to_string())
            .unwrap_or_else(|| v6.to_string())
    } else {
        return None;
    };
    Some((ip, port))
}

/// `/proc/net/tcp{,6}`: conexões estabelecidas (01) e portas escutando (0A).
pub fn parse_proc_tcp(s: &str) -> Vec<Conn> {
    s.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let st = *f.get(3)?;
            if st != "01" && st != "0A" {
                return None;
            }
            let (lip, lport) = parse_hex_addr(f.get(1)?)?;
            let (rip, rport) = parse_hex_addr(f.get(2)?)?;
            Some(Conn {
                local: format!("{lip}:{lport}"),
                remote: if st == "0A" { String::new() } else { rip },
                remote_port: rport,
                listen: st == "0A",
                inode: f.get(9)?.parse().ok()?,
            })
        })
        .collect()
}

/// Conexões TCP de um processo (só de processos que podemos ler).
pub fn pid_connections(pid: u32) -> Vec<Conn> {
    let inodes = socket_inodes(pid);
    if inodes.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for f in ["tcp", "tcp6"] {
        if let Some(s) = read_opt(format!("/proc/{pid}/net/{f}")) {
            out.extend(parse_proc_tcp(&s).into_iter().filter(|c| inodes.contains(&c.inode)));
        }
    }
    out
}

fn socket_inodes(pid: u32) -> Vec<u64> {
    let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| {
            let t = std::fs::read_link(e.path()).ok()?;
            let t = t.to_str()?;
            t.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
        })
        .collect()
}

/// Conexões estabelecidas por PID (para somar por app). Lê só uma vez as
/// tabelas TCP e depois os descritores de cada processo.
pub fn connections_by_pid(pids: &[u32]) -> HashMap<u32, usize> {
    let mut established: HashMap<u64, ()> = HashMap::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Some(s) = read_opt(f) {
            for c in parse_proc_tcp(&s).into_iter().filter(|c| !c.listen) {
                established.insert(c.inode, ());
            }
        }
    }
    let mut out = HashMap::new();
    for &pid in pids {
        let n = socket_inodes(pid)
            .iter()
            .filter(|i| established.contains_key(i))
            .count();
        if n > 0 {
            out.insert(pid, n);
        }
    }
    out
}

/// Nome comum de algumas portas.
pub fn port_name(p: u16) -> &'static str {
    match p {
        22 => "ssh",
        53 => "dns",
        80 => "http",
        443 => "https",
        993 => "imaps",
        5222 | 5223 => "xmpp",
        5432 => "postgres",
        3306 => "mysql",
        6379 => "redis",
        11434 => "ollama",
        _ => "",
    }
}

// ---------------------------------------------------------------- aparelhos na rede

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Neighbor {
    pub ip: Ipv4Addr,
    pub mac: String,
    pub vendor: Option<String>,
    pub hostname: Option<String>,
    /// MAC aleatório (bit "localmente administrado"): celulares e notebooks
    /// com privacidade de Wi-Fi ligada.
    pub random_mac: bool,
    pub is_gateway: bool,
    pub is_me: bool,
}

/// `/proc/net/arp` → (ip, mac, interface), só entradas completas.
pub fn parse_arp(s: &str) -> Vec<(Ipv4Addr, String, String)> {
    s.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 6 || f[2] != "0x2" || f[3] == "00:00:00:00:00:00" {
                return None;
            }
            Some((f[0].parse().ok()?, f[3].to_lowercase(), f[5].to_string()))
        })
        .collect()
}

pub fn mac_is_random(mac: &str) -> bool {
    u8::from_str_radix(mac.get(..2).unwrap_or("00"), 16)
        .map(|b| b & 0x02 != 0)
        .unwrap_or(false)
}

/// Fabricante pelo prefixo do MAC, da base IEEE do pacote `ieee-data`.
pub struct OuiDb(HashMap<String, String>);

impl OuiDb {
    pub fn parse(s: &str) -> Self {
        let mut m = HashMap::new();
        for l in s.lines() {
            if let Some((hex, name)) = l.split_once("(base 16)") {
                let hex = hex.trim();
                if hex.len() == 6 {
                    m.insert(hex.to_uppercase(), name.trim().to_string());
                }
            }
        }
        OuiDb(m)
    }

    pub fn load() -> Self {
        [
            "/usr/share/ieee-data/oui.txt",
            "/usr/share/misc/oui.txt",
            "/usr/share/hwdata/oui.txt",
        ]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .map(|s| Self::parse(&s))
        .unwrap_or(OuiDb(HashMap::new()))
    }

    pub fn vendor(&self, mac: &str) -> Option<String> {
        let key: String = mac
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .take(6)
            .collect::<String>()
            .to_uppercase();
        self.0.get(&key).map(|v| tidy_vendor(v))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// "HUAWEI TECHNOLOGIES CO.,LTD" → "Huawei Technologies".
fn tidy_vendor(v: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "CO",
        "LTD",
        "INC",
        "CORP",
        "CORPORATION",
        "LIMITED",
        "GMBH",
        "SA",
        "LLC",
        "AG",
    ];
    let first = v.split(',').next().unwrap_or(v);
    let mut words: Vec<&str> = first.split_whitespace().collect();
    while words.len() > 1
        && SUFFIXES.contains(
            &words
                .last()
                .unwrap()
                .trim_matches('.')
                .replace('.', "")
                .to_uppercase()
                .as_str(),
        )
    {
        words.pop();
    }
    let shouting = words
        .iter()
        .all(|w| w.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase()));
    words
        .iter()
        .map(|w| {
            if shouting && w.len() > 3 {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_string() + &c.as_str().to_lowercase())
                    .unwrap_or_default()
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Hosts de uma sub-rede (sem rede e broadcast). `None` se for grande demais.
pub fn subnet_hosts(cidr: &str, max: usize) -> Option<Vec<Ipv4Addr>> {
    let (ip, prefix) = cidr.split_once('/')?;
    let ip: Ipv4Addr = ip.parse().ok()?;
    let prefix: u32 = prefix.parse().ok()?;
    if !(16..=30).contains(&prefix) {
        return None;
    }
    let size = 1usize << (32 - prefix);
    if size - 2 > max {
        return None;
    }
    let net = u32::from(ip) & (!0u32 << (32 - prefix));
    Some((1..size as u32 - 1).map(|i| Ipv4Addr::from(net + i)).collect())
}

/// Roda um comando com limite de tempo e devolve a saída.
fn run_timeout(program: &str, args: &[&str], limit: std::time::Duration) -> Option<String> {
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let t0 = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => break,
            Ok(None) if t0.elapsed() < limit => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut s = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut s).ok()?;
    Some(s)
}

/// Nome do aparelho: DNS do roteador (via `getent`) e, se não houver,
/// mDNS/Bonjour (`avahi-resolve-address`). As duas consultas ficam na rede local.
fn hostname_of(ip: Ipv4Addr) -> Option<String> {
    let limit = std::time::Duration::from_millis(1500);
    let ip_s = ip.to_string();
    let clean = |n: &str| {
        let n = n
            .trim()
            .trim_end_matches('.')
            .trim_end_matches(".local")
            .trim_end_matches(".lan");
        (!n.is_empty() && n != "_gateway" && n != ip_s).then(|| n.to_string())
    };
    run_timeout("getent", &["hosts", &ip_s], limit)
        .and_then(|s| s.split_whitespace().nth(1).and_then(clean))
        .or_else(|| {
            crate::util::which("avahi-resolve-address")?;
            run_timeout("avahi-resolve-address", &[&ip_s], limit)
                .and_then(|s| s.split_whitespace().nth(1).and_then(clean))
        })
}

/// Procura aparelhos na rede da interface `iface` (endereço `cidr`).
pub fn scan_lan(iface: &str, cidr: &str, gateway: Option<Ipv4Addr>, oui: &OuiDb) -> Result<Vec<Neighbor>, String> {
    let hosts = subnet_hosts(cidr, 1022).ok_or("rede grande demais para varrer (máximo /22)")?;
    let me: Ipv4Addr = cidr
        .split('/')
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or("endereço inválido")?;
    let sock = std::net::UdpSocket::bind((me, 0)).map_err(|e| format!("não consegui abrir um socket: {e}"))?;
    let _ = sock.set_nonblocking(true);
    // Dois passes: o primeiro dispara o ARP, o segundo pega quem demorou.
    for _ in 0..2 {
        for h in &hosts {
            if *h != me {
                let _ = sock.send_to(&[0u8], (*h, 9));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    let arp = read_opt("/proc/net/arp").map(|s| parse_arp(&s)).unwrap_or_default();
    let mut found: Vec<Neighbor> = arp
        .into_iter()
        .filter(|(ip, _, dev)| dev == iface && hosts.contains(ip))
        .map(|(ip, mac, _)| Neighbor {
            vendor: if mac_is_random(&mac) { None } else { oui.vendor(&mac) },
            random_mac: mac_is_random(&mac),
            is_gateway: Some(ip) == gateway,
            is_me: false,
            hostname: None,
            ip,
            mac,
        })
        .collect();
    let my_mac = read_trim(format!("/sys/class/net/{iface}/address")).unwrap_or_default();
    found.push(Neighbor {
        ip: me,
        vendor: oui.vendor(&my_mac),
        random_mac: mac_is_random(&my_mac),
        mac: my_mac,
        hostname: read_trim("/proc/sys/kernel/hostname"),
        is_gateway: false,
        is_me: true,
    });
    // Nomes em paralelo, para não somar os tempos limite.
    let names: Vec<Option<String>> = std::thread::scope(|sc| {
        let hs: Vec<_> = found
            .iter()
            .map(|n| {
                let ip = n.ip;
                let skip = n.is_me;
                sc.spawn(move || if skip { None } else { hostname_of(ip) })
            })
            .collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    for (n, name) in found.iter_mut().zip(names) {
        if name.is_some() {
            n.hostname = name;
        }
    }
    found.sort_by_key(|n| (!n.is_gateway, !n.is_me, u32::from(n.ip)));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_dev() {
        let s = "Inter-|   Receive |  Transmit\n face |bytes ...\n    lo: 1574049634 3742412    0    0    0     0          0         0 1574049634 3742412    0    0    0     0       0          0\nwlp0s20f3: 20008039452 18870146    0    0    0     0          0         0 5748785783 6401630    0   94    0     0       0          0\n";
        let v = parse_net_dev(s);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].0, "wlp0s20f3");
        assert_eq!(v[1].1.rx_bytes, 20008039452);
        assert_eq!(v[1].1.tx_bytes, 5748785783);
        assert_eq!(v[1].1.tx_drop, 94);
    }

    #[test]
    fn route() {
        let s = "Iface\tDestination\tGateway \tFlags\nwlp0s20f3\t00000000\t0164A8C0\t0003\ndocker0\t000011AC\t00000000\t0001\n";
        assert_eq!(
            parse_default_route(s),
            Some(("wlp0s20f3".into(), Ipv4Addr::new(192, 168, 100, 1)))
        );
    }

    #[test]
    fn wireless_and_nmcli() {
        let w = parse_proc_wireless("Inter-| sta-|   Quality\n face | tus | link level noise\nwlp0s20f3: 0000   45.  -65.  -256        0      0      0      0   3730        0\n");
        assert_eq!(w, vec![("wlp0s20f3".into(), -65)]);
        let n =
            parse_nmcli_wifi(" :C34WEB:59:2447 MHz:130 Mbit/s:WPA1 WPA2\n*:5G-C34\\:WEB:55:5180 MHz:270 Mbit/s:WPA2\n")
                .unwrap();
        assert_eq!(n.ssid, "5G-C34:WEB");
        assert_eq!(n.signal, Some(55));
        assert_eq!(n.freq_mhz, Some(5180));
        assert_eq!(wifi_band(5180), "5 GHz");
    }

    #[test]
    fn tcp_table() {
        let s = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:0277 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12005792 1\n   1: 7164A8C0:D2F4 2251A88E:01BB 01 00000000:00000000 00:00000000 00000000  1000        0 555 1\n   2: 7164A8C0:D2F5 2251A88E:01BB 06 00000000:00000000 00:00000000 00000000  1000        0 556 1\n";
        let c = parse_proc_tcp(s);
        assert_eq!(c.len(), 2);
        assert!(c[0].listen);
        assert_eq!(c[0].local, "127.0.0.1:631");
        assert_eq!(c[1].remote, "142.168.81.34");
        assert_eq!(c[1].remote_port, 443);
        assert_eq!(c[1].inode, 555);
    }

    #[test]
    fn arp_and_oui() {
        let s = "IP address       HW type     Flags       HW address            Mask     Device\n192.168.100.1    0x1         0x2         6c:44:2a:44:9e:6a     *        wlp0s20f3\n192.168.100.7    0x1         0x0         00:00:00:00:00:00     *        wlp0s20f3\n";
        let a = parse_arp(s);
        assert_eq!(a.len(), 1);
        let db = OuiDb::parse(
            "6C-44-2A   (hex)\t\tHUAWEI TECHNOLOGIES CO.,LTD\n6C442A     (base 16)\t\tHUAWEI TECHNOLOGIES CO.,LTD\n",
        );
        assert_eq!(db.vendor("6c:44:2a:44:9e:6a").as_deref(), Some("Huawei Technologies"));
        assert!(mac_is_random("da:a1:19:00:00:01"));
        assert!(!mac_is_random("6c:44:2a:44:9e:6a"));
    }

    #[test]
    fn subnet() {
        let h = subnet_hosts("192.168.100.113/24", 1022).unwrap();
        assert_eq!(h.len(), 254);
        assert_eq!(h[0], Ipv4Addr::new(192, 168, 100, 1));
        assert!(subnet_hosts("172.17.0.1/16", 1022).is_none());
    }
}
