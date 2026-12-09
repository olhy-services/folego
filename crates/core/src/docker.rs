//! Cliente mínimo da API do Docker via socket Unix (sem dependências).
//!
//! `du` como usuário comum não lê `/var/lib/docker`; a API devolve os tamanhos
//! que o `docker system df` mostra.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub const DEFAULT_SOCKET: &str = "/var/run/docker.sock";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DfCategory {
    pub count: usize,
    pub active: usize,
    pub size: u64,
    pub reclaimable: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DockerDf {
    pub images: DfCategory,
    pub containers: DfCategory,
    pub volumes: DfCategory,
    pub build_cache: DfCategory,
}

impl DockerDf {
    pub fn total(&self) -> u64 {
        self.images.size + self.containers.size + self.volumes.size + self.build_cache.size
    }
    pub fn reclaimable(&self) -> u64 {
        self.images.reclaimable + self.containers.reclaimable + self.volumes.reclaimable + self.build_cache.reclaimable
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerError {
    NotInstalled,
    PermissionDenied,
    Other(String),
}

impl std::fmt::Display for DockerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DockerError::NotInstalled => write!(f, "Docker não encontrado"),
            DockerError::PermissionDenied => {
                write!(
                    f,
                    "sem permissão no socket do Docker (adicione seu usuário ao grupo docker)"
                )
            }
            DockerError::Other(e) => write!(f, "{e}"),
        }
    }
}

/// Faz uma requisição HTTP/1.0 (sem keep-alive nem chunked) e devolve o corpo.
fn request(socket: &str, method: &str, path: &str, timeout: Duration) -> Result<String, DockerError> {
    let mut s = UnixStream::connect(socket).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => DockerError::NotInstalled,
        std::io::ErrorKind::PermissionDenied => DockerError::PermissionDenied,
        _ => DockerError::Other(e.to_string()),
    })?;
    s.set_read_timeout(Some(timeout)).ok();
    s.set_write_timeout(Some(Duration::from_secs(5))).ok();
    write!(
        s,
        "{method} {path} HTTP/1.0\r\nHost: docker\r\nContent-Length: 0\r\n\r\n"
    )
    .map_err(|e| DockerError::Other(e.to_string()))?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).map_err(|e| DockerError::Other(e.to_string()))?;
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| DockerError::Other("resposta HTTP inválida".into()))?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(DockerError::Other(format!(
            "Docker respondeu HTTP {status}: {}",
            body.trim()
        )));
    }
    Ok(body.to_string())
}

/// Converte o JSON de `GET /system/df` no mesmo resumo do `docker system df`.
pub fn parse_system_df(json: &str) -> Result<DockerDf, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let arr = |k: &str| v.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let n = |x: &serde_json::Value, k: &str| x.get(k).and_then(|y| y.as_i64()).unwrap_or(0).max(0) as u64;

    let mut df = DockerDf::default();

    let images = arr("Images");
    df.images.count = images.len();
    // LayersSize já desconta camadas compartilhadas.
    df.images.size = v.get("LayersSize").and_then(|x| x.as_i64()).unwrap_or(0).max(0) as u64;
    let mut used = 0u64;
    for im in &images {
        let containers = im.get("Containers").and_then(|x| x.as_i64()).unwrap_or(0);
        if containers > 0 {
            df.images.active += 1;
            used += n(im, "Size").saturating_sub(n(im, "SharedSize"));
        }
    }
    // Aproximação do docker CLI: o que não está em uso por containers.
    let shared: u64 = images.iter().map(|i| n(i, "SharedSize")).max().unwrap_or(0);
    df.images.reclaimable = df
        .images
        .size
        .saturating_sub(used + if df.images.active > 0 { shared } else { 0 });

    let containers = arr("Containers");
    df.containers.count = containers.len();
    for c in &containers {
        let rw = n(c, "SizeRw");
        df.containers.size += rw;
        if c.get("State").and_then(|s| s.as_str()) == Some("running") {
            df.containers.active += 1;
        } else {
            df.containers.reclaimable += rw;
        }
    }

    let volumes = arr("Volumes");
    df.volumes.count = volumes.len();
    for vol in &volumes {
        let usage = vol.get("UsageData");
        let size = usage.map(|u| n(u, "Size")).unwrap_or(0);
        let refs = usage
            .and_then(|u| u.get("RefCount"))
            .and_then(|r| r.as_i64())
            .unwrap_or(0);
        df.volumes.size += size;
        if refs > 0 {
            df.volumes.active += 1;
        } else {
            df.volumes.reclaimable += size;
        }
    }

    let cache = arr("BuildCache");
    df.build_cache.count = cache.len();
    for b in &cache {
        let size = n(b, "Size");
        let in_use = b.get("InUse").and_then(|x| x.as_bool()).unwrap_or(false);
        let shared = b.get("Shared").and_then(|x| x.as_bool()).unwrap_or(false);
        if !shared {
            df.build_cache.size += size;
        }
        if in_use {
            df.build_cache.active += 1;
        } else if !shared {
            df.build_cache.reclaimable += size;
        }
    }
    Ok(df)
}

pub fn system_df(socket: &str) -> Result<DockerDf, DockerError> {
    let body = request(socket, "GET", "/system/df", Duration::from_secs(60))?;
    parse_system_df(&body).map_err(DockerError::Other)
}

/// `docker builder prune` (só cache sem uso). Devolve bytes liberados.
pub fn builder_prune(socket: &str) -> Result<u64, DockerError> {
    let body = request(socket, "POST", "/build/prune", Duration::from_secs(600))?;
    space_reclaimed(&body)
}

/// `docker image prune` (só imagens órfãs, `dangling`).
pub fn image_prune_dangling(socket: &str) -> Result<u64, DockerError> {
    let body = request(
        socket,
        "POST",
        "/images/prune?filters=%7B%22dangling%22%3A%5B%22true%22%5D%7D",
        Duration::from_secs(600),
    )?;
    space_reclaimed(&body)
}

fn space_reclaimed(body: &str) -> Result<u64, DockerError> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| DockerError::Other(e.to_string()))?;
    Ok(v.get("SpaceReclaimed").and_then(|x| x.as_u64()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn df() {
        let json = r#"{
          "LayersSize": 10000,
          "Images": [
            {"Id":"a","Size":6000,"SharedSize":1000,"Containers":1},
            {"Id":"b","Size":4000,"SharedSize":1000,"Containers":0}
          ],
          "Containers": [
            {"Id":"c1","SizeRw":50,"State":"running"},
            {"Id":"c2","SizeRw":70,"State":"exited"}
          ],
          "Volumes": [
            {"Name":"v1","UsageData":{"Size":300,"RefCount":1}},
            {"Name":"v2","UsageData":{"Size":200,"RefCount":0}}
          ],
          "BuildCache": [
            {"ID":"x","Size":5000,"InUse":false,"Shared":false},
            {"ID":"y","Size":2000,"InUse":true,"Shared":false},
            {"ID":"z","Size":999,"InUse":false,"Shared":true}
          ]
        }"#;
        let df = parse_system_df(json).unwrap();
        assert_eq!(df.images.count, 2);
        assert_eq!(df.images.active, 1);
        assert_eq!(df.images.size, 10000);
        assert_eq!(df.images.reclaimable, 10000 - 5000 - 1000);
        assert_eq!(df.containers.reclaimable, 70);
        assert_eq!(df.volumes.reclaimable, 200);
        assert_eq!(df.build_cache.size, 7000);
        assert_eq!(df.build_cache.reclaimable, 5000);
        assert_eq!(df.total(), 10000 + 120 + 500 + 7000);
    }

    #[test]
    fn missing_socket() {
        assert_eq!(system_df("/nao/existe.sock"), Err(DockerError::NotInstalled));
    }
}
