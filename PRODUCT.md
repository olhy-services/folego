# Product

<!-- impeccable:product-schema 1 -->

## Platform

linux-desktop (nativo, Rust + egui/eframe; não é web, nem iOS/Android)

## Users

Desenvolvedores que rodam IA local em notebook fraco (8–16 GB de RAM, SSD pequeno, CPU de notebook): LLMs locais (Ollama, llama.cpp), agentes de código (Claude Code, opencode), Docker, builds de Node/Gradle/Rust/Go e um navegador com muitas abas, tudo ao mesmo tempo. Entendem termos como swap, zram e I/O, mas querem o diagnóstico já mastigado e a correção a um clique, sem caçar comandos.

## Product Purpose

Substituir o "Monitor do Sistema" do GNOME por algo que explica o que está acontecendo e conserta. Mostra CPU, RAM, swap por dispositivo (zram com compressão real, swapfile), quem grava no SSD, temperatura e throttling, GPU, processos somados por app, Docker e caches. Traduz os números em alertas em português simples e aplica ajustes de zram/swapfile/sysctl e presets ("Notebook p/ IA") com backup e reversão. Sucesso: o notebook para de travar e matar apps por falta de memória, e o usuário sabe por quê.

## Positioning

Monitor feito para o cenário "IA local em máquina fraca": entende zram e páginas ociosas, agrupa abas do navegador e processos de agentes por app, mede desgaste do SSD por processo e aplica a correção com polkit, backup e botão de reverter. Monitores genéricos só mostram números.

## Operating Context

Aberto ao lado do editor e do terminal quando o notebook fica lento, um build trava ou o kernel mata um app (OOM). Também é usado como checagem rápida antes de subir um modelo ou um `docker compose`. Sessões curtas, olhar rápido, às vezes deixado aberto por horas: o consumo próprio precisa ser mínimo.

## Capabilities and Constraints

- Binário único `folego` (GUI, roda como o usuário) + `folego-helper` (root via pkexec/polkit, comandos em allowlist, backup antes de cada mudança).
- Abrir o app exige senha de administrador via polkit: só usuários do grupo sudo entram. A GUI nunca roda como root e nunca vê nem guarda senha.
- Alvo da 1ª versão: Ubuntu e derivadas (Zorin, Pop!_OS, Mint), pacote .deb e zram-tools. Outras distros funcionam sem pacote próprio.
- Interface em PT-BR; README em PT-BR e EN.
- Sem rede: nada sai da máquina.
- Algumas leituras exigem root (módulos de RAM via SMBIOS, SMART do NVMe) e passam pelo helper.

## Brand Commitments

- Nome: folego (exibido como "fôlego").
- Voz: direta, calma, em PT-BR, sem alarmismo; diz o que está acontecendo e o que fazer.
- Referências visuais escolhidas pelo usuário (07/12/2026), executadas como padrão da categoria com acabamento máximo: Raycast/Linear (superfícies em camadas, tipografia precisa, um acento), iStat Menus/Stats (cada métrica com sua cor, gráficos de área delicados) e Vercel/Grafana (densidade, status claros). Direções conceituais (metrô, laudo etc.) foram recusadas.
- Tema segue o sistema (claro e escuro, ambos acabados).

## Evidence on Hand

Dados reais da máquina do autor (Lenovo IdeaPad 3, 11 GiB de RAM, zram zstd 8 GiB + swapfile 8 GiB, NVMe 256 GB) usados nas fixtures de teste e nas screenshots. Sem depoimentos, usuários ou benchmarks publicados: não inventar.

## Product Principles

1. Explicar antes de alarmar: "swap cheio sem atividade" é informação, não erro.
2. Toda mudança é reversível e mostrada antes (prévia, confirmação, backup).
3. O monitor não pode ser mais um processo pesado no notebook que tenta salvar.
4. Ação a um clique a partir do diagnóstico.
