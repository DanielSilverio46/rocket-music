# Rocket Music

**Ouça as suas próprias músicas enquanto joga Rocket League.** O Rocket Music é um programa para Linux que toca as suas músicas, solta uma música especial quando você faz gol e deixa trocar de faixa pelo controle, sem sair do jogo.

![Tela principal do Rocket Music, com os álbuns na lista e uma música tocando](docs/musicas.png)

Projeto pessoal, sem vínculo com a Psyonix nem com a Epic Games.

**Nesta página:** [Veja a batida](#veja-a-batida) · [O que ele faz](#o-que-ele-faz) · [Funciona no meu computador?](#funciona-no-meu-computador) · [Como instalar](#como-instalar) · [Dúvidas comuns](#dúvidas-comuns) · [Detalhes técnicos](#detalhes-técnicos)

## Veja a batida

O programa se mexe junto com a música: a caixa do álbum pulsa e o fogo do medidor cresce a cada batida grave, enquanto as barras do fundo sobem e descem com o som. O vídeo abaixo tem 22 segundos. Aperte o play e ligue o som no próprio player:

https://github.com/user-attachments/assets/26eb8c42-430f-459f-adbb-f284ee797e34

<sub>Música do vídeo: "Ghost Fight", de Toby Fox, da trilha sonora de UNDERTALE.</sub>

## O que ele faz

### Toca as suas músicas

Clique em **ADICIONAR MP3** ou arraste os arquivos para a janela. As músicas do mesmo álbum se juntam sozinhas numa caixa, que abre e fecha com um clique, como a de UNDERTALE na primeira imagem.

Na parte de baixo da janela ficam:

- **a música que está tocando**, com a capa;
- **o volume**;
- **o botão PULAR**, que passa para a próxima;
- **o medidor redondo**, inspirado no boost do jogo: ele esvazia conforme a música toca. Clique nele para tocar ou pausar.

Na ordem aleatória, as músicas que tocaram há pouco ficam de fora do sorteio, para não repetir sempre as mesmas.

### Comemora os seus gols

Na lista, clique na bolinha ao lado de uma música para marcá-la como música de gol. Todas as marcadas aparecem na página **GOL**:

![Página Gol, com quatro músicas marcadas e o botão Testar gol](docs/gol.png)

Quando você marca, uma delas é sorteada, começa 3 segundos depois e para no fim do replay. Enquanto ela toca, a janela inteira fica laranja:

![A janela laranja durante uma música de gol](docs/gol-tocando.png)

Quer ver sem entrar numa partida? Clique em **TESTAR GOL**.

### Toca também as músicas do Rocket League

As músicas que já vêm com o jogo aparecem no fim da lista, separadas por álbum e com as capas que o próprio jogo traz:

![Álbuns do Rocket League na lista, com o Monstercat 2024 aberto](docs/musicas-do-jogo.png)

Nada é copiado nem alterado na pasta do jogo. Essas músicas não podem ser apagadas nem usadas como música de gol. Na ordem sequencial, elas tocam depois das suas; na aleatória, só entram se a sua lista estiver vazia, mas você pode clicar em uma para ouvi-la quando quiser.

### Baixa músicas por um link

Na página **BAIXAR**, cole o link de um vídeo e clique no botão:

![Página Baixar, com o campo para colar o link](docs/baixar.png)

O programa guarda só o áudio e procura o título, o artista, o álbum e a capa. Se não tiver certeza de qual é a música, ele pergunta a você. Esta página precisa de [dois programas extras](#4-se-quiser-baixar-músicas-por-link). Baixe apenas o que você tem direito de usar.

### Acompanha o jogo sozinho

- A música **começa quando o Rocket League abre** e pausa quando ele fecha.
- **Apertar o analógico direito do controle (R3)** pula a música, nos menus ou com o jogo pausado. Durante a música de gol, pula só ela.
- **Um aviso com o nome e a capa** da música aparece sobre o jogo, no menu principal e quando a música muda com o jogo pausado.
- **O volume das músicas é igualado**, para nenhuma tocar muito mais alto que a outra. A de gol fica um pouco mais alta de propósito.

### Mostra se está tudo certo

Em **AJUSTES** você escolhe a ordem das músicas, liga ou desliga as do Rocket League e confere se o programa encontrou o jogo e o controle:

![Página Ajustes, com as opções de som e a situação da conexão](docs/ajustes.png)

Na imagem, o jogo estava fechado e o controle, desligado. Com o jogo aberto, a **Stats API** (o recurso do Rocket League que avisa o programa dos gols) deve aparecer como "Conectada".

## Funciona no meu computador?

| Sistema | Situação |
| --- | --- |
| Linux | Funciona (X11 ou Wayland) |
| Windows | Não funciona |
| macOS | Não funciona |

No Linux, depende também de por onde você abre o Rocket League:

| Onde está o jogo | Situação |
| --- | --- |
| Heroic | Tudo é configurado sozinho |
| Steam (Proton) | Funciona, mas é preciso [ativar o aviso de gols à mão](#a-música-de-gol-não-toca) |
| Launcher da Epic | A descoberta automática do seu nome no jogo não foi testada |

## Como instalar

Ainda não há um instalador pronto: o programa é montado no seu computador a partir do código. São alguns comandos para copiar e colar no **Terminal**. Eles valem para Ubuntu, Debian e sistemas parecidos.

### 1. Instale o que é necessário

```bash
sudo apt install git build-essential pkg-config libasound2-dev fonts-noto-core fonts-noto-cjk fonts-liberation
```

Instale também o **Rust**, a ferramenta que monta o programa, seguindo as instruções de [rustup.rs](https://rustup.rs). É preciso a versão 1.88 ou mais nova. Depois, feche e abra o Terminal.

### 2. Baixe o Rocket Music

```bash
git clone https://github.com/DanielSilverio46/rocket-music.git
```

```bash
cd rocket-music
```

### 3. Abra o programa

```bash
cargo run --release
```

A primeira vez demora mais, porque o programa está sendo montado. Para abrir de novo depois, entre na pasta e repita este último comando.

### 4. Se quiser baixar músicas por link

```bash
sudo apt install pipx ffmpeg
```

```bash
pipx install yt-dlp
```

## Dúvidas comuns

### Fechei a janela e a música continuou

É assim mesmo: fechar só esconde a janela. Para encerrar, clique no ícone do Rocket Music perto do relógio e escolha **Fechar**. No GNOME, esse ícone só aparece com a extensão AppIndicator.

### A música de gol não toca

1. Veja se há alguma música marcada na página **GOL**.
2. Na mesma página, confira se o seu nome no jogo está certo. É por ele que o programa sabe quais gols são seus.
3. Em **AJUSTES**, com o jogo aberto, veja se a Stats API está "Conectada". Se não estiver, reinicie o jogo.
4. Se o jogo não é do Heroic, abra o arquivo `TAGame/Config/DefaultStatsAPI.ini`, na pasta do jogo, troque `PacketSendRate=0` por `PacketSendRate=30` e reinicie o jogo.

### O botão R3 não pula a música

Durante a partida, ele só funciona com o menu de pausa aberto. Se em **AJUSTES** o controle aparece como "Não encontrado" mesmo ligado, o seu usuário pode estar sem permissão para ler o controle (em `/dev/input`).

### O aviso não aparece sobre o jogo

O programa reconhece os menus pela imagem, em telas de proporção 16:9 (como 1920x1080). Em outras proporções, ou se uma atualização mudar o desenho dos menus, o aviso pode não aparecer e o R3 pode não funcionar durante a partida.

### Faltam músicas, álbuns ou capas do Rocket League

Entram só as músicas com mais de 1min40 que não estão protegidas por criptografia. Algumas ficam sem álbum ou sem capa porque o programa não encontrou essa informação nos arquivos do jogo, e alguns títulos podem sair imperfeitos.

### Os downloads pararam de funcionar

O YouTube muda com frequência. Atualize o programa que faz o download:

```bash
pipx upgrade yt-dlp
```

### Remover uma música apaga o meu arquivo?

Não. O programa trabalha com uma cópia, guardada em `~/.local/share/rocket-music/`, e só ela é apagada.

### Ele modifica o jogo?

Ele não mexe na memória nem nos programas do jogo. A única mudança é numa configuração: no Heroic, se o aviso de gols (Stats API) estiver desligado, o Rocket Music o liga e guarda uma cópia do arquivo original, terminada em `.ini.bak`.

## Detalhes técnicos

Esta parte é para quem programa ou tem curiosidade. O programa é escrito em Rust.

| O que o app precisa saber | De onde vem |
| --- | --- |
| Se o jogo está aberto | Lista de processos do sistema (`/proc`) |
| Gols, replay e partida | Stats API do próprio jogo, em `127.0.0.1:49123` |
| Botão R3 | Leitura do controle pelo `evdev` |
| Menu principal ou de pausa | Formato, espaçamento e cores das placas e dos botões na imagem do jogo, sem ler as palavras |
| Dados e capa das músicas baixadas | MusicBrainz e Cover Art Archive, a partir do título, do canal e da duração do vídeo |
| Músicas do jogo | Arquivos `.wem` de `TAGame/CookedPCConsole`, na instalação do Heroic ou na pasta padrão da Steam |
| Álbuns e capas do jogo | `TAGame.upk` e os pacotes `Anthem_*` da mesma pasta, só os blocos comprimidos, sem ler o cabeçalho criptografado |
| Seu nome no jogo | Registro do jogo, Heroic ou launcher da Epic (ou o campo da página **Gol**) |

- **Stats API:** no Heroic, o valor `PacketSendRate=0` passa para `30`.
- **Álbuns do jogo:** são descobertos pelos dados do jogo. Duas listas em `src/game_art.rs` completam o resto: uma melhora os nomes estranhos e outra cobre os álbuns que o app não descobre. Uma atualização do jogo pode mudar o formato dos pacotes.
- **Músicas do jogo:** os arquivos criptografados (`.ewem`) ficam de fora.
- **Wayland:** o app roda pelo XWayland.
- **Bandeja:** usa StatusNotifier.

Para rodar os testes:

```bash
cargo test
```

## Fontes

O nome no topo usa a Jost ExtraBold (`assets/jost-extrabold.ttf`, peso 800, chamado de "Heavy" no [repositório da fonte](https://github.com/indestructible-type/Jost)), sob a [SIL Open Font License 1.1](assets/jost-OFL.txt). O menu e os botões usam letras desenhadas em código (`src/lettering.rs`). O restante usa a Ubuntu do sistema ou, sem ela, a Noto Sans.

O título no cartão sobre o jogo pode ser trocado colocando um arquivo `titulo.ttf` ou `titulo.otf` em `~/.local/share/rocket-music/fontes/`.

## Licença

Copyright (C) 2026 daniel

Este programa é software livre: você pode redistribuí-lo e modificá-lo sob os termos da GNU General Public License, versão 3 ou (a seu critério) qualquer versão posterior. Ele é distribuído sem nenhuma garantia. O texto completo está em [LICENSE](LICENSE).

Ficam fora da GPL:

- `assets/jost-extrabold.ttf`: Copyright 2020 The Jost Project Authors, sob a [SIL Open Font License 1.1](assets/jost-OFL.txt).
- `assets/wwise-codebooks.bin`: tabelas do [ww2ogg](https://github.com/hcs64/ww2ogg), no qual também se baseia a leitura das músicas do jogo (`src/wem.rs`), sob a [licença BSD de 3 cláusulas](assets/ww2ogg-LICENSE.txt).
- `docs/batida.mp4`: a música é "Ghost Fight", de Toby Fox (UNDERTALE Soundtrack), e pertence aos seus titulares.
- Capas de álbuns que aparecem nas imagens de `docs/`: pertencem aos seus titulares.
