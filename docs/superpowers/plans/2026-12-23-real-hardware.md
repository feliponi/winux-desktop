# Fase 1b: o Winux rodando sozinho, sem GNOME por baixo

**Objetivo:** você entra num console de texto (Ctrl+Alt+F3), roda um comando e o Winux ocupa a tela, com teclado e touchpad. O GNOME fica intacto no Ctrl+Alt+F2.

**Pronto quando:** você usa por uma hora no MacBook, vai e volta entre Winux e GNOME sem travar, e sair devolve o console.

## Preciso da sua aprovação: instalar pacotes
- `libgbm-dev`, `libseat-dev`, `libinput-dev` e `libudev-dev`. O comando é seu, com `sudo`; eu passo na hora.
- **Efeito no sistema:** o Mesa (driver de vídeo) vai de 26.0.8 para 26.2.4, e o libdrm também sobe. O GNOME usa os dois. A simulação não remove nada, e a versão vem das atualizações normais do Ubuntu.
- Antes, anoto as versões atuais para tentar voltar se algo piorar. Depois, reiniciar e conferir o GNOME.

## Etapas (um commit e testes em cada uma)
1. **Separar a saída de vídeo:** hoje o compositor só sabe abrir uma janela. Isolo essa parte, sem mudar nada visível e sem pacotes novos.
2. **Imagem na tela do MacBook:** 2560x1600, com escala. O programa escolhe sozinho: janela dentro de outro desktop, tela inteira no console.
3. **Teclado, touchpad e ponteiro:** toque para clicar, rolagem com dois dedos, layout do seu teclado e cursor próprio, que hoje é desenhado pelo GNOME.
4. **Vários monitores** (antecipado em 2026-12-23, a pedido): a área de trabalho se estende, com uma barra de tarefas em cada tela e uma escala para cada uma. Ligar e desligar com o Winux aberto. Os seus dois externos usam DisplayLink: cada um aparece como uma placa separada, sem aceleração, para a qual a imagem é copiada.
   **4b. Página Display nas Settings** (pedida em 2026-12-23), como no Windows 11: arrastar os monitores para posicionar, resolução, frequência, escala, tela principal, ligar e desligar cada tela. As escolhas ficam guardadas por monitor. Uma mudança não confirmada em 15 segundos é desfeita.
5. **Trocar e voltar:** Ctrl+Alt+F1 a F12 (já feito na etapa 2, por segurança), fechar e abrir a tampa, suspender, e sair com o console funcionando.
6. **Fechamento:** uma hora de uso, memória, CPU em repouso, fluidez, documentação e revisão independente.

## Segurança nos testes
- Os primeiros testes **encerram sozinhos após 60 segundos**, por um programa à parte, mesmo se o Winux travar.
- Salve seu trabalho no GNOME antes. No pior caso, será preciso reiniciar pelo botão.
- GDM, inicialização e a sessão do GNOME não são alterados.
- Eu não consigo ver essa tela: a partir da etapa 2, preciso de você para cada teste. Os testes atuais em janela continuam valendo para o resto.

## Depois, nesta ordem
- Entrada "Winux" na tela de login, ao lado do GNOME.
- Bloqueio de tela, energia, pedidos de senha e compartilhamento de tela (fase 3, parte B). **Até lá, o Winux não bloqueia a tela.**
- Molduras das janelas (etapas 3 a 6), fase 4 com os widgets, e pacotes de instalação.
- **Winux AI por último.** A previsão do tempo fica como está. Ao começar, atualizo o roadmap e o site com essa ordem.

## Riscos
- **DisplayLink pode não funcionar bem** fora do GNOME. Se atrapalhar, entrego com a tela do MacBook e trato os externos à parte.
- **Suspender em MacBook com chip T2** pode falhar por causa do Linux, não do Winux. Comparo com o GNOME antes de culpar um dos dois.
