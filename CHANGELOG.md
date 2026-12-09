# Changelog

Formato baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/); versões seguem [SemVer](https://semver.org/lang/pt-BR/).

## [0.1.0] - 2026-12-08

### Adicionado
- Visão geral com CPU, memória, swap, SSD, temperatura e GPU, cada um com gráfico dos últimos 5 minutos.
- Diagnóstico em português com ação a um clique (aplicar preset, abrir limpeza, ver processos).
- Processos somados por app (cgroups do systemd), com lista dos processos de cada app, painel de detalhes e botão Finalizar (com proteção para processos da sessão).
- Memória e swap: swap por dispositivo, taxa real de compressão da zram, parâmetros `vm.*`.
- Disco: gravação no SSD desde o boot, por disco e por app; logs que crescem rápido.
- Rede: tráfego, Wi-Fi (sinal, banda, velocidade), conexões por app e busca de aparelhos na rede local com fabricante.
- Hardware: temperaturas, CPU por núcleo, modo da ventoinha e conservação da bateria (Lenovo IdeaPad), perfil de energia, GPU, bateria, módulos de RAM (SMBIOS), SMART do NVMe e falhas registradas pelo kernel.
- Limpeza: Docker via API (cache de build, imagens órfãs) e caches de desenvolvimento, com prévia e confirmação.
- Ajustes: presets "Notebook p/ IA" e "Equilibrado", ajuste manual de zram/swapfile/sysctl, backup e reversão.
- Senha de administrador (polkit) para abrir o app; helper root separado com allowlist.
- Tema claro e escuro seguindo o sistema.
- Ícone de cada app (do tema de ícones do sistema, PNG ou SVG) nas tabelas de processos, visão geral e disco.
- Barra lateral recolhível, só com os ícones (botão no topo ou `Ctrl+B`); a escolha fica salva.
- Painel de detalhes do processo com cabeçalho fixo; fecha com `Esc` ou clicando fora.
- Pacote `.deb`, tarball com `install.sh`, CI e release automático por tag.

[0.1.0]: https://github.com/olhy-services/folego/releases/tag/v0.1.0
