# Segurança / Security

## Como reportar

Use o [reporte privado do GitHub](https://github.com/olhy-services/folego/security/advisories/new). Não abra issue pública para falhas de segurança. Respondemos em até 7 dias.

Please report vulnerabilities privately through GitHub Security Advisories (link above). Do not open public issues.

## Modelo de segurança

- **A GUI (`folego`) roda como o seu usuário**, nunca como root.
- **Abrir o app exige senha de administrador** (grupo sudo), pedida pelo polkit na janela do sistema. O fôlego não vê nem guarda a senha.
- **O único componente root é o `folego-helper`**, chamado via `pkexec` com a ação `io.github.olhy_services.folego.helper`. Ele aceita uma lista fechada de comandos (`unlock`, `apply`, `revert`, `list-backups`, `hw-report`, `hw-set`, `kill`), valida a entrada e:
  - faz backup dos arquivos e valores antes de qualquer mudança (`/var/lib/folego/backups`);
  - grava cada ação, com o UID de quem pediu, em `/var/lib/folego/actions.log`;
  - só escreve sysctls e arquivos de hardware de uma allowlist;
  - recusa desligar swap se não houver memória livre para receber as páginas (evita travar a máquina);
  - recusa finalizar PID 1, threads do kernel e processos que derrubam a sessão (gnome-shell, Xwayland, systemd…).
- **Sem rede**: nada é enviado para a internet. A busca de aparelhos manda pacotes UDP vazios só para a sub-rede local, e só quando o usuário clica.

## Escopo que mais nos interessa

- Qualquer forma de fazer o `folego-helper` executar algo fora da allowlist, escrever fora dos caminhos previstos ou seguir symlinks.
- Contornar a senha de abertura.
- Injeção de argumentos nos comandos que o helper executa (`systemctl`, `swapon`, `mkswap`…).
