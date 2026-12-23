# Winux Desktop: janelas com a mesma identidade

**Objetivo:** toda janela parece do Winux: os mesmos botões de minimizar, maximizar e fechar, no mesmo canto e com o mesmo comportamento, e a mesma moldura.

**Pronto quando:** foot, Alacritty, LibreOffice, GIMP, VS Code, Files, Chrome e Firefox abrem pelo menu com esses botões, e o GNOME fica como estava depois de fechar o Winux.

O teste em `spikes/window-buttons` mostrou os botões em Files, Chrome e Firefox, e o visual foi aprovado em 2026-12-23.

## Etapas (um commit e testes em cada uma)
1. **Barra de título do Winux:** o compositor oferece a barra pelos protocolos `xdg-decoration` e do KDE, e a desenha para os programas que aceitarem: ícone, título, três botões, cor diferente na janela sem foco. Arrastar move, clique duplo maximiza. A altura entra nas contas de `winux-wm`: posição, maximizar, redimensionar.
2. **Barra para programas X11** que não desenham a sua, conforme as dicas `_MOTIF_WM_HINTS`. Menus e janelas sem moldura ficam sem ela.
3. **Botões em GTK e libadwaita:** Files, Chrome e outros recebem o tema por variáveis de ambiente que só existem dentro do Winux. Claro e escuro.
4. **Moldura:** cantos arredondados, borda fina e sombra nas janelas com a nossa barra. Maximizadas ficam retas. As que desenham a própria moldura mantêm a delas, para não haver duas sombras.
5. **Firefox e Chrome:** um botão em Configurações que liga o estilo no perfil do Firefox e outro que o desfaz. Só com um clique do usuário, porque altera o perfil. Explica também a opção "Usar GTK" do Chrome.
6. **Fechamento:** medições, documentação, teste com os oito programas no MacBook e revisão independente.

## Escolhas que proponho
- **Abas no topo** em Chrome e Firefox, como no Windows 11, sem uma segunda barra por cima.
- **Texto da barra com `cosmic-text`**, que o Iced já traz: sem dependência nova. O texto só é redesenhado quando o título muda.
- **O tema do libadwaita é gerado ao iniciar**, a partir da versão instalada (`G_RESOURCE_OVERLAYS`). Se falhar, o programa abre com a aparência normal dele.
- **Limites:** os mesmos da Fase 2 (300 MiB no total, 0,5% de CPU em repouso).

## Fora deste plano
- Layouts ao passar o mouse em maximizar, e um menu na barra de título.
- Interior dos programas: menus, cores e controles.

## Riscos
- **O libadwaita não oferece suporte a temas.** Uma atualização pode desfazer os botões. Os testes devem avisar.
- `G_RESOURCE_OVERLAYS` foi feito para depuração e escreve linhas no log dos programas. No teste funcionou; a largura dos botões ainda precisa de ajuste.
- Snaps e Flatpaks trazem o próprio GTK e ignoram o tema. O Firefox tem a etapa 5; outros ficam com os botões deles.
- A moldura arredondada exige recortar o conteúdo dos programas na GPU. Medir no MacBook antes de aceitar.
