//! Parsers contra arquivos reais capturados de um Lenovo IdeaPad 3 (Zorin OS 18,
//! 11 GiB de RAM, zram zstd 8 GiB + swapfile 8 GiB).

use folego_core::{procfs, procs, sysfs};

const MEMINFO: &str = include_str!("fixtures/meminfo");
const SWAPS: &str = include_str!("fixtures/swaps");
const STAT: &str = include_str!("fixtures/stat");
const VMSTAT: &str = include_str!("fixtures/vmstat");
const STATUS: &str = include_str!("fixtures/pid_status");
const IO: &str = include_str!("fixtures/pid_io");
const PID_STAT: &str = include_str!("fixtures/pid_stat");
const MM_STAT: &str = include_str!("fixtures/zram_mm_stat");
const BLOCK: &str = include_str!("fixtures/block_stat");

#[test]
fn meminfo_real() {
    let m = procfs::parse_meminfo(MEMINFO);
    assert!(m.total > 10 * 1024 * 1024 * 1024 && m.total < 12 * 1024 * 1024 * 1024);
    assert!(m.available <= m.total);
    assert_eq!(m.swap_total, 2 * 8388604 * 1024, "zram 8G + swapfile 8G");
}

#[test]
fn swaps_real() {
    let v = procfs::parse_swaps(SWAPS);
    assert_eq!(v.len(), 2);
    let zram = v.iter().find(|s| s.kind == procfs::SwapKind::Zram).unwrap();
    let file = v.iter().find(|s| s.kind == procfs::SwapKind::File).unwrap();
    assert_eq!(zram.priority, 100);
    assert_eq!(file.priority, 10);
    assert_eq!(file.name, "/swapfile");
}

#[test]
fn stat_real() {
    let (total, cores) = procfs::parse_stat_cpus(STAT);
    assert_eq!(cores.len(), 8);
    assert!(total.total >= cores.iter().map(|c| c.total).max().unwrap());
}

#[test]
fn vmstat_real() {
    let m = procfs::parse_vmstat(VMSTAT);
    assert!(m.contains_key("pswpin") && m.contains_key("pswpout"));
}

#[test]
fn pid_files_real() {
    let st = procs::parse_status(STATUS);
    assert_eq!(st.name, "cat");
    assert!(st.rss_anon > 0);
    assert!(st.threads >= 1);
    let io = procs::parse_io(IO);
    assert!(io.written() <= io.write_bytes);
    assert!(procs::parse_pid_stat(PID_STAT).is_some());
}

#[test]
fn zram_real() {
    let m = sysfs::parse_zram_mm_stat(MM_STAT).unwrap();
    let r = m.ratio().unwrap();
    assert!(r > 3.0, "zstd costuma passar de 3x: {r}");
}

#[test]
fn block_real() {
    let b = sysfs::parse_block_stat(BLOCK).unwrap();
    assert!(b.write_bytes > 100 * 1024 * 1024 * 1024);
}
