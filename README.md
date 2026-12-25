# Rocket Music

Player de músicas para ouvir os seus próprios MP3 enquanto joga Rocket League, com a aparência dos menus do jogo. É um programa externo, escrito em Rust, que acompanha o que acontece na partida: toca a sua música de gol, mostra o aviso "tocando agora" sobre o jogo e deixa pular faixas pelo controle.

Projeto pessoal, sem vínculo com a Psyonix nem com a Epic Games.

## O que ele faz

- **Sua biblioteca:** adicione arquivos MP3 pelo botão ou arrastando para a janela.
- **Download pelo link:** na página **Baixar**, cole o link de um vídeo. O áudio é baixado em MP3 com o yt-dlp, recebe título, artista, álbum e capa do MusicBrainz e entra na lista. Quando a música não é identificada com segurança, o app pede o nome e a imagem.
- **Acompanha o jogo:** a música começa quando o Rocket League abre e pausa quando ele fecha.
- **Música de gol:** marque uma ou mais músicas com a bolinha da lista. Quando o gol é seu, uma delas é sorteada, entra 3 segundos depois e sai no fim do replay.
- **Pular pelo controle:** aperte o R3 nos menus ou, durante a partida, com o menu de pausa aberto. Durante a música de gol, o R3 pula só ela.
- **Medidor de boost:** no canto da janela, gasta conforme a música toca e enche de novo na próxima; clique nele para tocar ou pausar. O fogo segue a batida dos graves da música. Durante a música de gol, a janela inteira fica laranja.
- **Frequências ao fundo:** barras atrás da interface pulam com a música, do grave à esquerda ao agudo à direita.
- **Aviso sobre o jogo:** um cartão com o título e a capa aparece no menu principal e, na partida, quando a música muda com o menu de pausa aberto.
- **Volume igualado:** as músicas são medidas e niveladas, com a música de gol um pouco mais alta. A faixa baixa suavemente nos últimos 3 segundos.
- **Bandeja do sistema:** fechar a janela só a esconde. Para encerrar, use "Fechar" no ícone da bandeja.

## Como funciona

| O que o app precisa saber | De onde vem |
| --- | --- |
| Se o jogo está aberto | Lista de processos do sistema (`/proc`) |
| Gols, replay e partida | Stats API do próprio jogo, em `127.0.0.1:49123` |
| Botão R3 | Leitura do controle pelo `evdev` |
| Menu principal ou de pausa | Comparação de trechos da imagem do jogo com `assets/menu.png` e `assets/pause.png` |
| Dados e capa das músicas baixadas | MusicBrainz e Cover Art Archive, a partir do título, do canal e da duração do vídeo |
| Seu nome no jogo | Registro do jogo, Heroic ou launcher da Epic (ou o campo da página **Gol**) |

O app não altera os arquivos executáveis nem a memória do jogo. A única mudança que ele faz é na configuração da Stats API: em instalações pelo Heroic, se ela estiver desligada (`PacketSendRate=0`), o valor passa para `30` e uma cópia `.ini.bak` é guardada. Em outras instalações, faça esse ajuste à mão no arquivo `TAGame/Config/DefaultStatsAPI.ini`, na pasta do jogo.

As músicas adicionadas são copiadas para `~/.local/share/rocket-music/`, onde também ficam as preferências. Remover uma faixa apaga só essa cópia, nunca o arquivo original.

## Plataformas

| Sistema | Situação |
| --- | --- |
| Linux (X11) | Funciona |
| Linux (Wayland) | Funciona através do XWayland |
| Windows | Não funciona |
| macOS | Não funciona |

O app depende de recursos do Linux (`/proc`, `evdev`, X11 e sockets Unix) e foi pensado para o jogo rodando com Wine ou Proton.

- **Heroic:** instalação com suporte completo, incluindo a ativação automática da Stats API.
- **Steam (Proton):** ative a Stats API à mão.
- **Launcher da Epic para Linux:** a busca do nome do jogador não foi testada.

Limitações:

- O reconhecimento dos menus usa imagens do jogo **em português**, recortadas em 1920x1080. Em outro idioma o cartão não aparece e o R3 não pula faixas durante a partida.
- O ícone da bandeja precisa de suporte a StatusNotifier. No GNOME, isso exige a extensão AppIndicator.
- Para o R3 funcionar, o seu usuário precisa ter permissão de leitura do controle em `/dev/input`.

## Compilar e executar

Você precisa do [Rust](https://rustup.rs) 1.88 ou mais novo e, no Debian ou Ubuntu, destes pacotes:

```bash
sudo apt install build-essential pkg-config libasound2-dev fonts-noto-core fonts-noto-cjk fonts-liberation
```

Depois:

```bash
cargo run --release
```

Testes:

```bash
cargo test
```

## Download de músicas

A página **Baixar** usa dois programas instalados no sistema. Se algum faltar, o app avisa e mostra os comandos:

```bash
sudo apt install pipx ffmpeg
pipx install yt-dlp
```

O YouTube muda com frequência. Se os downloads pararem de funcionar, atualize com `pipx upgrade yt-dlp`. Baixe apenas o que você tem direito de usar.

## Fontes

O nome no topo usa a Jost ExtraBold (`assets/jost-extrabold.ttf`, peso 800, chamado de "Heavy" no [repositório da fonte](https://github.com/indestructible-type/Jost)), sob a [SIL Open Font License 1.1](assets/jost-OFL.txt). O menu e os botões usam letras desenhadas em código (`src/lettering.rs`). O restante usa a Ubuntu do sistema ou, sem ela, a Noto Sans.

O título no cartão sobre o jogo pode ser trocado colocando um arquivo `titulo.ttf` ou `titulo.otf` em `~/.local/share/rocket-music/fontes/`.

## Licença

Copyright (C) 2026 daniel

Este programa é software livre: você pode redistribuí-lo e modificá-lo sob os termos da GNU General Public License, versão 3 ou (a seu critério) qualquer versão posterior. Ele é distribuído sem nenhuma garantia. O texto completo está em [LICENSE](LICENSE).

Ficam fora da GPL:

- `assets/jost-extrabold.ttf`: Copyright 2020 The Jost Project Authors, sob a [SIL Open Font License 1.1](assets/jost-OFL.txt).
- `assets/menu.png` e `assets/pause.png`: recortes da tela do Rocket League, que pertencem à Psyonix/Epic Games e são usados apenas para reconhecer os menus.
