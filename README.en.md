<div align="center">

<img src="packaging/io.github.olhy_services.folego.svg" width="72" alt="">

# fôlego

**The system monitor for people running local AI on a weak laptop.**
It explains why your machine is slow and fixes it in one click, with a backup and an undo button.

[![CI](https://github.com/olhy-services/folego/actions/workflows/ci.yml/badge.svg)](https://github.com/olhy-services/folego/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-6c68ff.svg)](LICENSE)
![Linux](https://img.shields.io/badge/Linux-Ubuntu%20%26%20derivatives-17181b)
![Rust](https://img.shields.io/badge/made%20with-Rust-17181b)

[Português](README.md) · [Install](#install) · [Why fôlego](#why-fôlego) · [Security](#security)

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/visao-geral-claro.png">
  <img alt="fôlego overview: CPU, memory, swap, SSD, temperature and GPU charts, diagnosis and memory path" src="docs/screenshots/visao-geral.png">
</picture>

> *Fôlego* is Portuguese for "breath", as in catching your breath. The interface is in Brazilian Portuguese for now; translations are welcome.

## The problem

You have 8 or 16 GB of RAM and you run, at the same time, a model in Ollama, a coding agent (Claude Code, opencode), a `docker compose` stack, a Node or Gradle build and a browser with 40 tabs. The machine freezes, the kernel kills your browser, and the stock system monitor just shows a full memory bar.

fôlego shows **who** is using memory, **where** the pages went (RAM, zram or SSD), **what** is wearing out your SSD, and tells you in plain language what to do. When the fix is a system setting, it applies it, with a backup and an undo.

## Why fôlego

Compared with the most common monitors on Ubuntu (repository versions as of Dec 2026; spotted a mistake? Send a PR).

| | **fôlego** | GNOME System Monitor | htop / btop | Mission Center |
|---|:---:|:---:|:---:|:---:|
| Plain-language diagnosis with a one-click action | **yes** | no | no | no |
| Swap **per device** and **real** zram compression ratio | **yes** | no | no | no |
| Tune zram, swapfile and `vm.swappiness` with backup and undo | **yes** | no | no | no |
| Processes summed per app (all browser tabs together) | **yes** | no | partial (tree) | yes |
| Who writes to the SSD, per app, this session and lifetime | **yes** | no | partial (I/O columns) | no |
| Apps killed by OOM and hardware faults from the kernel log | **yes** | no | no | no |
| NVMe SMART and RAM modules (vendor, speed, free slots) | **yes** | no | no | partial |
| Docker internals (build cache, dangling images) via its API | **yes** | no | no | no |
| Clean dev caches (npm, pnpm, Gradle, Cargo, pip, Hugging Face, Ollama…) with preview | **yes** | no | no | no |
| Devices on your network (IP, MAC, vendor) | **yes** | no | no | no |
| Fan mode, battery conservation and power profile (when the kernel exposes them) | **yes** | no | no | no |
| End a whole app or a single process, with session protection | **yes** | yes | yes | yes |
| Light and dark theme following the system | **yes** | yes | n/a | yes |

And it is **light**: measured on the author's laptop (10th-gen Intel i5, 11 GiB), with the window open and refreshing every second, fôlego used **about 3% of one core** and **31 MiB of its own memory** (the rest of its RSS is shared graphics libraries). A single 10 MB binary: no Electron, no Python, no background service.

## Screens

<table>
<tr>
<td width="50%">

**Processes per app**, with the app icon from your system theme, each app's processes, a details panel (closes with Esc or a click outside) and End button

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/processo-detalhes-claro.png">
  <img alt="Processes grouped by app with the details panel open" src="docs/screenshots/processo-detalhes.png">
</picture>

</td>
<td width="50%">

**Memory and swap**: RAM, each swap device and real zram compression

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/memoria-claro.png">
  <img alt="Memory and swap tab" src="docs/screenshots/memoria.png">
</picture>

</td>
</tr>
<tr>
<td>

**Network**: traffic, Wi-Fi and who is connected to your network

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/rede-claro.png">
  <img alt="Network tab with Wi-Fi and devices on the local network" src="docs/screenshots/rede.png">
</picture>

</td>
<td>

**Disk**: how much the SSD wrote and who wrote it

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disco-claro.png">
  <img alt="Disk tab" src="docs/screenshots/disco.png">
</picture>

</td>
</tr>
<tr>
<td>

**Hardware**: temperatures, cores, fan, GPU, battery, RAM, SSD and faults

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hardware-claro.png">
  <img alt="Hardware tab" src="docs/screenshots/hardware.png">
</picture>

</td>
<td>

**Cleanup**: Docker and dev caches, always with a size preview

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/limpeza-claro.png">
  <img alt="Cleanup tab" src="docs/screenshots/limpeza.png">
</picture>

</td>
</tr>
<tr>
<td>

**Tuning**: presets, manual settings, history and undo

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/ajustes-claro.png">
  <img alt="Tuning tab" src="docs/screenshots/ajustes.png">
</picture>

</td>
<td>

**Opening requires an admin password**, asked by the system

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bloqueio-claro.png">
  <img alt="Lock screen asking for the administrator password" src="docs/screenshots/bloqueio.png">
</picture>

</td>
</tr>
</table>

> Screens are from the author's machine, with network name, IPs, MACs, user name and folders replaced by generic values.

## Requirements

- x86_64 Linux with polkit (`pkexec`) and OpenGL. Built for Ubuntu and derivatives (Zorin, Pop!_OS, Mint).
- A user in the `sudo` group (the app asks for the administrator password to open).
- Optional: `zram-tools` for zram tuning and Docker for image and build-cache cleanup.

## Install

### .deb package (Ubuntu, Zorin, Pop!_OS, Mint)

Download the `.deb` from the [releases page](https://github.com/olhy-services/folego/releases) and run:

```bash
sudo apt install ./folego_*_amd64.deb
```

Recommended for zram tuning: `sudo apt install zram-tools`.

### Tarball (other distros)

```bash
tar xzf folego-*-linux.tar.gz && cd folego-*/
sudo ./install.sh            # to remove: sudo ./install.sh --uninstall
```

### From source

```bash
git clone https://github.com/olhy-services/folego && cd folego
cargo build --release
sudo packaging/install.sh
```

Then open **fôlego** from your app menu. The system will ask for an administrator password.

### Uninstall

```bash
sudo apt remove folego        # installed from the .deb
sudo ./install.sh --uninstall # installed from the tarball (from source: packaging/install.sh)
```

Tuning backups stay in `/var/lib/folego` until you delete the folder. To go back to the original system settings, use **Ajustes → Histórico e reversão → Reverter** before uninstalling.

## Security

- The UI runs as your user, **never as root**, and **never sees or stores your password**: polkit asks for it.
- Opening the app requires an administrator (`sudo` group).
- The only root component is `folego-helper`, with a **closed allowlist of commands**. Before changing anything it makes a **backup** (`/var/lib/folego/backups`) and logs the action and the caller to `/var/lib/folego/actions.log`.
- Before turning a swap device off it checks there is free memory to receive its pages, and refuses instead of freezing the machine.
- **Nothing leaves your machine.** The device scan only sends empty packets inside your local network, and only when you click.

Details and how to report vulnerabilities: [SECURITY.md](SECURITY.md).

## Contributing

Issues and PRs are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md). To run a development build:

```bash
cargo run -p folego
```

## License

[MIT](LICENSE) © [Olhy Tecnologia](https://github.com/olhy-services) and contributors. The bundled Inter typeface is under the [SIL Open Font License 1.1](crates/app/assets/fonts/OFL.txt).
