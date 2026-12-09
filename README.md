<div align="center">

<img src="packaging/io.github.olhy_services.folego.svg" width="72" alt="">

# fôlego

**O monitor de sistema para quem roda IA local em notebook fraco.**
Explica por que a máquina está lenta e conserta com um clique, com backup e botão de reverter.

[![CI](https://github.com/olhy-services/folego/actions/workflows/ci.yml/badge.svg)](https://github.com/olhy-services/folego/actions/workflows/ci.yml)
[![Licença: MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-6c68ff.svg)](LICENSE)
![Linux](https://img.shields.io/badge/Linux-Ubuntu%20e%20derivadas-17181b)
![Rust](https://img.shields.io/badge/feito%20em-Rust-17181b)

[English](README.en.md) · [Instalar](#instalar) · [Por que o fôlego](#por-que-o-fôlego) · [Segurança](#segurança)

</div>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/visao-geral-claro.png">
  <img alt="Visão geral do fôlego: CPU, memória, swap, SSD, temperatura e GPU com gráficos, diagnóstico e caminho da memória" src="docs/screenshots/visao-geral.png">
</picture>

## O problema

Você tem 8 ou 16 GB de RAM e abre ao mesmo tempo um modelo no Ollama, um agente de código (Claude Code, opencode), um `docker compose`, um build de Node ou Gradle e o navegador com 40 abas. A máquina trava, o kernel mata o navegador e o Monitor do Sistema só mostra uma barra de memória cheia.

O fôlego mostra **quem** está ocupando a memória, **onde** as páginas foram parar (RAM, zram ou SSD), **o que** está gastando o seu SSD, e diz em português o que fazer. Quando a solução é ajustar o sistema, ele aplica, com backup e reversão.

## Por que o fôlego

Comparação com os monitores mais usados no Ubuntu (versões dos repositórios em dez/2026; achou um erro? Abra um PR).

| | **fôlego** | Monitor do Sistema (GNOME) | htop / btop | Mission Center |
|---|:---:|:---:|:---:|:---:|
| Diagnóstico em português com ação a um clique | **sim** | não | não | não |
| Swap **por dispositivo** e taxa **real** de compressão da zram | **sim** | não | não | não |
| Ajustar zram, swapfile e `vm.swappiness` com backup e reverter | **sim** | não | não | não |
| Processos somados por app (todas as abas do navegador juntas) | **sim** | não | parcial (árvore) | sim |
| Quem grava no SSD, por app, na sessão e desde que abriu | **sim** | não | parcial (colunas de I/O) | não |
| Apps mortos por falta de memória (OOM) e falhas de hardware do kernel | **sim** | não | não | não |
| SMART do NVMe e módulos de RAM (fabricante, velocidade, slots livres) | **sim** | não | não | parcial |
| Docker por dentro (cache de build, imagens órfãs) via API | **sim** | não | não | não |
| Limpar caches de dev (npm, pnpm, Gradle, Cargo, pip, Hugging Face, Ollama…) com prévia | **sim** | não | não | não |
| Aparelhos conectados na sua rede (IP, MAC, fabricante) | **sim** | não | não | não |
| Ventoinha, conservação de bateria e perfil de energia (quando o kernel expõe) | **sim** | não | não | não |
| Finalizar app inteiro ou um processo, com proteção da sessão | **sim** | sim | sim | sim |
| Tema claro e escuro seguindo o sistema | **sim** | sim | n/a | sim |

E ele **não pesa**: medido no notebook do autor (Intel i5 de 10ª geração, 11 GiB), com a janela aberta atualizando a cada segundo, o fôlego usou **cerca de 3% de um núcleo** e **31 MiB de memória própria** (o resto do RSS são bibliotecas gráficas compartilhadas). Binário único de 10 MB, sem Electron, sem Python, sem serviço em segundo plano.

## Telas

<table>
<tr>
<td width="50%">

**Processos por app**, com os processos de cada app, detalhes e botão Finalizar

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/processo-detalhes-claro.png">
  <img alt="Lista de processos agrupados por app com o painel de detalhes aberto" src="docs/screenshots/processo-detalhes.png">
</picture>

</td>
<td width="50%">

**Memória e swap**: RAM, cada dispositivo de swap e a compressão real da zram

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/memoria-claro.png">
  <img alt="Aba Memória e swap" src="docs/screenshots/memoria.png">
</picture>

</td>
</tr>
<tr>
<td>

**Rede**: tráfego, Wi-Fi e quem está conectado na sua rede

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/rede-claro.png">
  <img alt="Aba Rede com Wi-Fi e aparelhos na rede local" src="docs/screenshots/rede.png">
</picture>

</td>
<td>

**Disco**: quanto o SSD gravou e quem gravou

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disco-claro.png">
  <img alt="Aba Disco" src="docs/screenshots/disco.png">
</picture>

</td>
</tr>
<tr>
<td>

**Hardware**: temperaturas, núcleos, ventoinha, GPU, bateria, RAM, SSD e falhas

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hardware-claro.png">
  <img alt="Aba Hardware" src="docs/screenshots/hardware.png">
</picture>

</td>
<td>

**Limpeza**: Docker e caches de desenvolvimento, sempre com prévia

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/limpeza-claro.png">
  <img alt="Aba Limpeza" src="docs/screenshots/limpeza.png">
</picture>

</td>
</tr>
<tr>
<td>

**Ajustes**: presets, ajuste manual, histórico e reverter

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/ajustes-claro.png">
  <img alt="Aba Ajustes" src="docs/screenshots/ajustes.png">
</picture>

</td>
<td>

**Abrir exige senha de administrador**, pedida pelo sistema

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bloqueio-claro.png">
  <img alt="Tela de bloqueio pedindo a senha de administrador" src="docs/screenshots/bloqueio.png">
</picture>

</td>
</tr>
</table>

> As telas acima são da máquina do autor, com nome da rede, IPs, MACs, usuário e pastas trocados por valores genéricos.

## O que ele faz

- **Visão geral**: CPU, memória, swap, SSD, temperatura e GPU, cada um com gráfico dos últimos 5 minutos; diagnóstico; o caminho da memória (RAM → zram → swapfile); quem mais usa memória.
- **Diagnóstico em português**: "3 apps fechados por falta de memória", "swap cheio mas parado (normal)", "zram pequena", "SSD gravando muito", "throttling por calor", "27 GiB em caches"… Cada alerta tem a ação certa ao lado.
- **Processos**: somados por app pelos cgroups do systemd (todas as abas do Brave contam como Brave; os processos de um agente contam juntos), com o ícone de cada app tirado do tema do sistema. Clique para ver os processos do app e o painel de detalhes: comando, usuário, há quanto tempo roda, memória, I/O, arquivos abertos, conexões, filhos e a chance de o kernel matar o processo por falta de memória (OOM). O painel fecha com Esc ou com um clique fora.
- **Finalizar**: pede para fechar, espera 5 s e força quem não fechou. Processos da sessão (gnome-shell, Xwayland, systemd…) são protegidos. Processos de outro usuário passam pelo helper, com senha.
- **Memória e swap**: swap por dispositivo e prioridade, atividade de swap, compressão real da zram (dados ÷ RAM gasta), parâmetros `vm.*` explicados.
- **Disco**: espaço, gravação desde o boot e por dia, quem grava (agora, na sessão, desde que o app abriu), logs que crescem rápido.
- **Rede**: tráfego, Wi-Fi (sinal, banda, velocidade, segurança), conexões abertas por app e **busca de aparelhos na rede local** com fabricante pelo MAC.
- **Hardware**: sensores, CPU por núcleo, freadas por calor, ventoinha e conservação de bateria (Lenovo IdeaPad), perfil de energia, GPU (Intel, AMD, NVIDIA), bateria e saúde, módulos de RAM (SMBIOS), SMART do NVMe, erros PCIe/EDAC e falhas registradas pelo kernel.
- **Limpeza**: Docker via API (o `du` não enxerga `/var/lib/docker`) e caches de npm, pnpm, Yarn, Bun, Gradle, Maven, Cargo, Go, pip, Hugging Face, Ollama, miniaturas e lixeira. Mostra o tamanho antes; volumes do Docker nunca são apagados.
- **Ajustes**: preset **Notebook p/ IA** (zram zstd de 70% da RAM com prioridade alta, swapfile de reserva, `swappiness=150`, `page-cluster=0`, `watermark_boost_factor=0`) e **Equilibrado**; ajuste manual; histórico com **reverter**.

## Requisitos

- Linux x86_64 com polkit (`pkexec`) e OpenGL. Feito para Ubuntu e derivadas (Zorin, Pop!_OS, Mint).
- Usuário no grupo `sudo` (o app pede a senha de administrador para abrir).
- Opcional: `zram-tools` para os ajustes de zram e Docker para a limpeza de imagens e cache de build.

## Instalar

### Pacote .deb (Ubuntu, Zorin, Pop!_OS, Mint)

Baixe o `.deb` da [página de releases](https://github.com/olhy-services/folego/releases) e:

```bash
sudo apt install ./folego_*_amd64.deb
```

Recomendado para os ajustes de zram: `sudo apt install zram-tools`.

### Tarball (outras distros)

```bash
tar xzf folego-*-linux.tar.gz && cd folego-*/
sudo ./install.sh            # para remover: sudo ./install.sh --uninstall
```

### Do código

```bash
git clone https://github.com/olhy-services/folego && cd folego
cargo build --release
sudo packaging/install.sh
```

Depois é só abrir **fôlego** no menu de apps. Ele pede a senha de administrador na janela do sistema.

### Desinstalar

```bash
sudo apt remove folego        # instalado pelo .deb
sudo ./install.sh --uninstall # instalado pelo tarball (do código: packaging/install.sh)
```

Os backups dos ajustes ficam em `/var/lib/folego` até você apagar a pasta. Antes de desinstalar, use **Ajustes → Histórico e reversão → Reverter** se quiser voltar à configuração original do sistema.

## Segurança

- A interface roda como o seu usuário, **nunca como root**, e **nunca vê nem guarda a sua senha**: quem pede é o polkit.
- Abrir o app exige ser administrador (grupo `sudo`).
- O único pedaço que roda como root é o `folego-helper`, com uma **lista fechada de comandos**. Antes de mudar qualquer coisa ele faz **backup** (`/var/lib/folego/backups`) e grava a ação, com quem pediu, em `/var/lib/folego/actions.log`.
- Antes de desligar um swap, ele confere se há memória livre para receber as páginas; se não houver, recusa em vez de travar a máquina.
- **Nada sai da máquina.** A busca de aparelhos só manda pacotes vazios para a sua rede local, e só quando você clica.

Detalhes e como reportar falhas: [SECURITY.md](SECURITY.md).

## Como funciona

```
crates/core    leitura de /proc e /sys, coletor (1 s), diagnóstico, rede, Docker, caches, tuning
crates/app     interface em egui (Rust nativo, OpenGL), tema claro/escuro
crates/helper  folego-helper: root via pkexec, allowlist, backup e auditoria
packaging      política do polkit, .desktop, ícone, install.sh
```

Tarefas lentas (Docker, caches, log do kernel) rodam em threads separadas com prioridade mínima. A aba Rede só lê Wi-Fi e conexões enquanto está aberta.

## Contribuir

Issues e PRs são bem-vindos. Veja [CONTRIBUTING.md](CONTRIBUTING.md). Para rodar em desenvolvimento:

```bash
cargo run -p folego
```

## Licença

[MIT](LICENSE) © [Olhy Tecnologia](https://github.com/olhy-services) e contribuidores. A fonte Inter vem embutida sob a [SIL Open Font License 1.1](crates/app/assets/fonts/OFL.txt).
