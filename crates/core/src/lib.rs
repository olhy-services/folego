//! `folego-core`: leitura de `/proc` e `/sys`, coletores, Docker, caches,
//! diagnóstico e edição das configurações de swap/zram/sysctl.
//!
//! Tudo que é parsing é função pura sobre `&str`, para poder ser testado com
//! fixtures. O acesso ao sistema de arquivos fica em funções `read_*` finas.

pub mod caches;
pub mod collector;
pub mod desktop;
pub mod diagnose;
pub mod docker;
pub mod format;
pub mod hardware;
pub mod net;
pub mod procfs;
pub mod procs;
pub mod sysfs;
pub mod tuning;
pub mod util;
