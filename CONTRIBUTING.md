# Contribuindo com o fôlego

Obrigado pelo interesse! *English version below.*

## Antes de começar

- Bugs e ideias: abra uma issue contando a situação real (distro, quanta RAM, o que estava rodando).
- Falha de segurança: **não** abra issue pública. Veja [SECURITY.md](SECURITY.md).
- Mudanças grandes: abra uma issue antes, para combinarmos o caminho.

## Ambiente

```bash
sudo apt install build-essential   # só isso: o egui não precisa de headers de GTK
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
cargo run -p folego                # build de desenvolvimento abre sem pedir senha
```

A build de desenvolvimento (debug) pula a senha de administrador na abertura. Para testar os ajustes (zram, swapfile, sysctl, ventoinha) é preciso o helper instalado: `cargo build --release && sudo packaging/install.sh`.

## Organização

| Pasta | O quê |
|---|---|
| `crates/core` | Leitura de `/proc` e `/sys`, coletor, diagnóstico, rede, Docker, caches, tuning. Sem UI. |
| `crates/app` | A interface (egui). `src/ui/theme.rs` tem os tokens de cor e tipografia. |
| `crates/helper` | `folego-helper`, a **única** parte que roda como root (via pkexec). Allowlist fechada de comandos. |
| `packaging` | Política do polkit, `.desktop`, ícone e `install.sh`. |
| `scripts/package.sh` | Gera o `.deb` e o `.tar.gz`. |

## Regras

1. Parsing é função pura sobre `&str`, com teste. Capturas reais vão em `crates/core/tests/fixtures`.
2. O helper só ganha comando novo com validação de entrada, backup antes de mudar algo e linha no log de auditoria (`/var/lib/folego/actions.log`).
3. A GUI nunca pede, vê ou guarda senha. Quem pede é o polkit.
4. Nada sai da máquina. A única coisa que fala com a rede é a busca de aparelhos, que fica na rede local e só roda quando o usuário clica.
5. Textos da interface em português claro, sem alarmismo: diga o que está acontecendo e o que fazer.
6. Antes do PR: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` e `cargo test --workspace`.

## Screenshots do README

```bash
FOLEGO_THEME=dark  cargo run -p folego -- --screenshots docs/screenshots
FOLEGO_THEME=light cargo run -p folego -- --screenshots docs/screenshots
```

O modo screenshot já esconde usuário, pasta pessoal, nome do computador, rede Wi-Fi, IPs e MACs. Mesmo assim, confira as imagens antes de enviar.

---

## Contributing (English)

- Bugs and ideas: open an issue describing the real scenario (distro, RAM, what was running).
- Security issues: do **not** open a public issue, see [SECURITY.md](SECURITY.md).
- Dev setup: install Rust and run `cargo run -p folego` (debug builds skip the admin password gate).
- `crates/core` is UI-free and tested; `crates/app` is the egui UI; `crates/helper` is the only root component and accepts a closed allowlist of commands.
- Before opening a PR run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
- UI copy is Brazilian Portuguese; English translations are welcome as a separate effort.
