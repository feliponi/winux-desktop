# Winux Desktop, Fase 3: integração com o sistema

**Objetivo:** som, rede, Bluetooth, bateria, brilho, notificações, configurações rápidas e as primeiras páginas de Configurações.

**Pronto quando:** dá para controlar tudo isso pela barra e receber notificações, na janela do MacBook. O critério original, "um dia inteiro sem voltar ao GNOME", só dá para cumprir rodando direto no hardware (Fase 1b), por isso divido a fase em duas.

## Parte A: dentro da janela (um commit e testes em cada etapa)
1. **`winux-system`:** novo crate que conversa com os serviços do Linux por D-Bus (`zbus`) fora da thread da interface. Se um serviço faltar ou cair, o controle some e volta sozinho.
2. **Bateria e brilho:** UPower e logind. Ícone e porcentagem na barra.
3. **Som:** volume, mudo e escolha da saída e do microfone; rolar o mouse sobre o ícone e as teclas de volume funcionam.
4. **Rede:** estado, lista de Wi-Fi, conectar com senha, ligar e desligar, pelo NetworkManager. A senha fica só nele e nunca vai para o log.
5. **Bluetooth:** ligar, desligar e conectar aparelhos já pareados, pelo BlueZ. Parear novos fica para depois.
6. **Configurações rápidas:** painel sobre a barra com os botões e os controles de volume e brilho. O compositor cria o atalho Alt+A.
7. **Notificações:** avisos no canto com botões, central com histórico e modo "não perturbe".
8. **`winux-settings`:** aplicativo à parte, aberto só durante o uso. Páginas: papel de parede, barra, som, rede e "sobre". A interface passa a reler o arquivo de configuração quando ele muda.
9. **Fechamento:** queda de serviços, medições, documentação e revisão independente.

## Parte B: depois da Fase 1b, com outro plano
- Tela de bloqueio, inatividade e suspensão, botões de energia, pedidos de senha de administrador (polkit), captura e compartilhamento de tela (portais).
- Motivo: na janela, o GNOME já cuida disso, e uma tela de bloqueio só protege quando controla a tela de verdade.

## Escolhas que proponho
- **Som pelo protocolo do PulseAudio**, não pela biblioteca do PipeWire prevista na arquitetura: o PipeWire também o aceita, e dá para testar no WSL, que só tem esse.
- **Notificações em um D-Bus próprio da sessão:** o GNOME já ocupa esse nome no barramento dele. Na etapa 7 confirmo que os programas abertos no Winux continuam funcionando assim.
- **Limites:** os mesmos da Fase 2 (300 MiB, 0,5% de CPU em repouso, painéis em até 100 ms). Nada de consultar serviços em intervalos: só reagir a avisos deles.

## Preciso da sua aprovação
- Instalar no WSL `python3-dbusmock` (serviços falsos para os testes), `libpulse-dev` e `pulseaudio-utils`. O comando `apt` eu passo para você rodar; no MacBook seriam os mesmos.

## Riscos
- **Os controles são reais:** no MacBook, desligar o Wi-Fi na janela do Winux desliga o do computador. Os testes automáticos usam só serviços falsos, em um barramento separado.
- O WSL não tem bateria, brilho, Wi-Fi nem Bluetooth: aqui só testo com simulação, e as etapas 2, 4 e 5 precisam de uma conferência sua no MacBook.
- As versões novas do `zbus` podem exigir um Rust mais novo que o 1.93.1: verifico na etapa 1 e fixo uma versão compatível.
- O teste da Fase 2 no MacBook continua pendente. Recomendo fazê-lo antes da etapa 2, para não acumular defeitos.
