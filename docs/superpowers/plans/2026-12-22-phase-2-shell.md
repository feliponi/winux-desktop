# Winux Desktop, Fase 2: a interface

**Objetivo:** papel de parede, barra de tarefas, menu Iniciar com busca, Alt+Tab e vários monitores, ainda dentro de uma janela do GNOME. Sem pacotes de sistema e sem mexer no login.

**Pronto quando:** Firefox, Chrome, LibreOffice, VS Code, GIMP e um programa X11 abrem pelo menu e são controlados pela barra. VLC e Flatpak só se estiverem instalados.

## Etapas (um commit e testes em cada)
1. **Protocolos no compositor:** `wlr-foreign-toplevel-management` (listar, ativar, minimizar, maximizar e fechar janelas) e `xdg-activation` (foco ao abrir um programa). O Smithay não tem o primeiro; escrevemos o nosso.
2. **Correções da Fase 1:** tela cheia, diálogos centralizados, forma do cursor, clique que fecha um menu chega à janela de baixo, e arrasto X11 só na própria janela.
3. **`winux-apps`:** lê arquivos `.desktop`, acha ícones, busca por nome sem acentos e abre programas. Lógica pura, com testes.
4. **`winux-config`:** arquivo TOML em `~/.config/winux/` com papel de parede, programas fixados e alinhamento da barra. Um arquivo inválido gera aviso e usa o padrão.
5. **`winux-shell`, papel de parede:** um processo Iced desenhando pela CPU. Aqui também medimos uma animação; se passar de 16 ms por quadro, testamos a GPU antes de seguir.
6. **Barra de tarefas:** ícones centralizados, fixados e abertos juntos, indicador de janela ativa, relógio, menu de contexto (fixar, fechar). Clicar minimiza ou restaura; várias janelas abrem uma lista.
7. **Menu Iniciar:** busca ao digitar, setas e Enter, fixados, todos os programas e recentes.
8. **Alternador de janelas:** ordem de uso, com ícone e título. Miniaturas ficam para depois.
9. **Vários monitores:** `--outputs 2` simula duas telas numa janela. Barra e papel de parede em cada uma; ao remover uma tela, as janelas voltam para a outra.
10. **Fechamento:** queda da interface não fecha programas, medições, documentação e revisão independente.

## Escolhas que proponho
- **Teclas:** o GNOME captura Super e Alt+Tab, então dentro da janela uso Alt+S para o Iniciar e Alt+Q para alternar. Super e Alt+Tab de verdade ficam configurados para quando rodar direto no hardware.
- **Rust:** continuar no 1.93.1 com `iced_exwlshell` 0.20.1. Atualizar só se um defeito exigir.
- **Visual:** inspirado no Windows 11, com ícones já instalados e desenhos próprios, nada da Microsoft.
- **Limites:** interface e compositor juntos até 300 MiB, 0,5% de CPU em repouso, menu em até 100 ms.

## Fora desta fase
- Bandeja do sistema, rede, som, bateria, notificações, botões de energia e tela de bloqueio (Fase 3).
- Snap, áreas de trabalho, calendário e ícones na área de trabalho (Fase 4).

## Riscos
- Animação pela CPU em 2560x1600 pode ser lenta: por isso a medição vem na etapa 5, antes da barra e do menu.
- Ligar uma janela ao seu ícone falha quando o programa usa outro nome: testo com os programas instalados e mantenho uma pequena lista de exceções.
- Testes com duas telas simuladas não substituem monitores reais; isso fica para a Fase 1b.
