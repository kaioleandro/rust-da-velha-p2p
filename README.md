# Jogo da Velha Distribuído com Auxílio de IA

Simulador de partidas de jogo da velha entre duas pessoas, com fila de partida, jogada P2P e uma IA que pode ajudar o jogador. Este repositório é o **cliente** (Rust + egui). A IA roda em outros dois repositórios, dentro de um cluster Kubernetes (minikube).

Projeto da atividade final de Sistemas Distribuídos (IFG – Inhumas). A atividade pede middleware, um gerenciador de infraestrutura virtual (Kubernetes) e algoritmos próprios de tolerância a falhas e de balanceamento de carga.

> Este README também serve de contexto para quem for continuar o desenvolvimento, inclusive com o Claude Code. A seção [Estado atual e próximos passos](#estado-atual-e-próximos-passos) diz o que já funciona e o que falta.

---

## Sumário

1. [Visão geral](#visão-geral)
2. [Arquitetura](#arquitetura)
3. [O que o cliente faz](#o-que-o-cliente-faz)
4. [Código do cliente](#código-do-cliente)
5. [Contrato da XO Assistant API](#contrato-da-xo-assistant-api)
6. [Como rodar](#como-rodar)
7. [Testes](#testes)
8. [Estado atual e próximos passos](#estado-atual-e-próximos-passos)
9. [Convenções para continuar o código](#convenções-para-continuar-o-código)

---

## Visão geral

- Dois jogadores entram na fila e, quando se encontram, começam uma partida.
- As jogadas vão **direto de um jogador para o outro** (P2P com libp2p), sem servidor no meio.
- Cada jogador escolhe se joga **manualmente** ou **com auxílio da IA**. Nos dois casos é o jogador quem clica; a IA só sugere.
- A IA é um LLM pequeno (Qwen3.5, via llamafile) atrás de uma API Spring (XO Assistant API), ambos em containers no Kubernetes.
- Como o jogo da velha é um jogo resolvido, o cliente tem um **minimax** próprio, que funciona como "fonte da verdade". Ele confere as sugestões do LLM, classifica cada jogada, monta o resumo pós-partida e assume quando a API está fora do ar.

## Arquitetura

```
 Jogador A (cliente Rust)                          Jogador B (cliente Rust)
 ┌──────────────────────┐   libp2p (mDNS +        ┌──────────────────────┐
 │ egui  │ minimax local│◄──── gossipsub) ───────►│ egui  │ minimax local│
 └──────────┬───────────┘   jogadas P2P           └──────────┬───────────┘
            │ HTTP (sugestão de jogada)                       │
            ▼                                                 ▼
 ┌────────────────────────────── Kubernetes (minikube) ──────────────────────┐
 │  [Load balancer WebFlux]  ← planejado, ainda não existe                   │
 │            │                                                              │
 │  xoassistant-api-service (NodePort 30080) → pod XO Assistant API (Spring) │
 │            │ Feign: POST /v1/chat/completions                             │
 │  llamafile-service (ClusterIP 8081)       → pod llamafile (Qwen3.5)       │
 └───────────────────────────────────────────────────────────────────────────┘
```

| Componente | Repositório | Tecnologia | Situação |
|---|---|---|---|
| Cliente do jogo | este (`kaioleandro/rust-da-velha-p2p`) | Rust, egui/eframe, libp2p, tokio, reqwest | Funcionando |
| XO Assistant API | [`ErikPadua/XOAssistantAPI`](https://github.com/ErikPadua/XOAssistantAPI) | Java 21, Spring Boot, OpenFeign | Funcionando (ajustes pendentes) |
| Runtime do modelo | [`ErikPadua/llamafile-runtime`](https://github.com/ErikPadua/llamafile-runtime) | llamafile 0.10, Qwen3.5 em CPU | Funcionando (ajustes pendentes) |
| Load balancer próprio | — | Spring WebFlux (planejado) | **Não existe** |
| Matchmaking (fila) | — | a definir | **Não existe**: hoje o par é formado por mDNS |

### Papel de cada parte

- **Cliente Rust**: interface, regras do jogo, comunicação P2P, minimax, analisador por jogada, resumo pós-partida e chamada HTTP à IA.
- **XO Assistant API**: recebe o tabuleiro, monta o prompt (system + user), chama o llamafile pela API compatível com OpenAI, remove o bloco `<think>...</think>` da resposta, extrai o JSON e devolve `recommendedMove` + `reason`. Usa `temperature 0.2` e `max_tokens 300`.
- **llamafile-runtime**: imagem Ubuntu que baixa o modelo `.llamafile` no build e o executa como servidor na porta 8081. O padrão atual é o `Qwen3.5-4B-Q5_K_S`; os slides citam o `Qwen3.5-0.8B-Q8_0`.

## O que o cliente faz

### Fluxo do usuário

1. **Menu**: o jogador escolhe "Jogar manualmente" ou "Jogar com auxílio da IA". Pode também marcar "Analisar minhas jogadas", que já vem ligado. A URL da API aparece no rodapé.
2. **Fila**: ao escolher o modo, a camada de rede é iniciada e o cliente procura um oponente na rede local.
3. **Partida**: quando o par se forma, cada um recebe X ou O. Quem começa alterna a cada partida. Durante a partida dá para ligar ou desligar o auxílio da IA e o analisador.
4. **Modo IA**: na vez do jogador, a sugestão é pedida automaticamente. A casa sugerida ganha uma borda azul, e a justificativa do modelo aparece abaixo do tabuleiro, junto com:
   - a **verificação do minimax** (ótima / imprecisa / erro, com o motivo);
   - o aviso, quando a IA sugere casa ocupada ou fora do tabuleiro;
   - o tempo de resposta.
5. **Analisador por jogada**: depois de cada jogada sua, aparece a classificação e uma explicação, por exemplo "Erro. Não bloqueou a ameaça do adversário no canto superior direito. Melhor seria: canto superior direito."
6. **Fim da partida**: aparece o **resumo**, com o resultado, a contagem de jogadas ótimas, imprecisas e erradas de cada lado, a chance que o adversário deu (e se você aproveitou), o seu ponto a melhorar e o uso da IA (quantas sugestões, quantas você seguiu, quantas eram ótimas). Há também uma lista "Jogada a jogada" e o botão **Nova partida**.
7. **Placar** de vitórias, derrotas e empates durante a sessão.

### Tolerância a falhas no cliente

- Se a API não responde (erro de conexão, HTTP diferente de 2xx, JSON inesperado ou tempo esgotado), a dica vira **"IA indisponível"**. O cliente mostra a jogada do minimax local como **plano B** e um botão **"Tentar a IA de novo"**.
- Respostas da IA que chegam atrasadas, depois que o tabuleiro já mudou, são descartadas (ver `chave_posicao`).
- Se o oponente cai, o cliente volta para a fila.

## Código do cliente

```
src/
├── main.rs     interface (egui), máquina de estados e orquestração
├── jogo.rs     regras: tabuleiro, vez, vitória/empate, nova partida
├── rede.rs     P2P: libp2p (TCP + Noise + Yamux), mDNS, gossipsub
├── analise.rs  minimax, classificação das jogadas, resumo pós-partida
└── ia.rs       cliente HTTP da XO Assistant API
ferramentas/
└── mock_api.py API simulada para testar sem o cluster
```

### `jogo.rs`

- `Simbolo` (`X`/`O`), `Resultado` (`Vitoria(Simbolo)`/`Empate`) e `LINHAS` (as 8 linhas vencedoras, pública porque o `analise.rs` usa).
- `Jogo { tabuleiro: [Option<Simbolo>; 9], vez, resultado, partida }`.
- `jogar(posicao, simbolo)` recusa jogada fora da vez, em casa ocupada ou com a partida encerrada.
- `nova_partida(n)`: nas partidas pares quem começa é o X; nas ímpares, o O.
- As casas são numeradas de 0 a 8, linha por linha:

```
0 | 1 | 2
3 | 4 | 5
6 | 7 | 8
```

### `rede.rs`

- Roda em uma thread própria, com um runtime tokio, iniciada por `App::entrar_na_fila`.
- A comunicação com a interface é feita por canais: a interface envia `Comando::Publicar(Mensagem)` e a rede devolve `EventoRede` (`OponenteConectado { sou_x }`, `OponenteDesconectado`, `MensagemRecebida`, `Status`, `Erro`).
- **Descoberta**: por mDNS. Para evitar discagem dupla, só o peer com o `PeerId` menor disca.
- **Pareamento**: o primeiro peer que se inscreve no tópico `jogo-da-velha` vira o oponente. O jogador com o `PeerId` menor fica com o X.
- **Mensagens** (JSON via serde, publicadas no gossipsub):
  ```json
  {"Jogada": {"posicao": 4}}
  {"NovaPartida": {"partida": 1}}
  ```
  Só são aceitas mensagens cujo `source` é o oponente atual.
- Gossipsub com heartbeat de 10 s; conexões ociosas fecham depois de 60 s.

### `analise.rs` (minimax)

- `negamax` devolve o valor da posição para quem vai jogar: `10 - profundidade` quando há vitória garantida (ganhar mais cedo vale mais), `0` no empate e valor negativo na derrota. O tabuleiro inteiro é pequeno o bastante para ser calculado sem poda nem cache, em poucos milissegundos no build release.
- `melhor_jogada(t, vez)`: a melhor jogada pelo minimax. No empate de valores, a preferência é centro, depois cantos, depois meios.
- `ameacas(t, s)`: casas onde `s` vence de imediato.
- `analisar_jogada(antes, pos, vez) -> Analise { qualidade, comentario }`:
  - **Ótima**: mantém o melhor resultado possível (vitória, empate ou derrota inevitável).
  - **Imprecisa**: piora o resultado, mas não para derrota (tinha vitória garantida e caiu para empate).
  - **Erro**: piora para derrota.
  - O comentário tenta dar o motivo concreto, nesta ordem: vitória imediata desperdiçada, ameaça do adversário não bloqueada, garfo permitido ao adversário e, se nada disso se aplica, a mudança no resultado esperado. Termina com "Melhor seria: ...".
- `Registro`: uma jogada no histórico (número, símbolo, casa, análise, sugestão da IA e qualidade dessa sugestão).
- `resumo(historico, meu, resultado) -> Vec<String>`: as linhas do resumo pós-partida.
- `NOMES_CASAS`: nomes legíveis das casas ("centro", "canto superior esquerdo" etc.).

### `ia.rs`

- `ServicoIa` tem um runtime tokio próprio (1 worker) e um `reqwest::Client`. O método `pedir_sugestao(chave, tabuleiro, jogador)` dispara a requisição em segundo plano; a resposta (`RespostaIa { chave, resultado, latencia }`) volta pela `std::sync::mpsc` e chama `request_repaint()`.
- `corpo_requisicao` converte o tabuleiro para a matriz 3×3 da API.
- A conversão de volta é `posicao = row * 3 + column`. Valores fora de 0..2 viram `posicao: None`.
- Configuração por variáveis de ambiente:

| Variável | Padrão | Descrição |
|---|---|---|
| `XO_ASSISTANT_URL` | `http://192.168.49.2:30080/api/assistant/next-move` | Endpoint da API (ou do load balancer, quando existir). |
| `XO_ASSISTANT_METHOD` | `GET` | O controller atual usa `@GetMapping` com corpo. Troque para `POST` quando a API mudar. |
| `XO_ASSISTANT_TIMEOUT` | `60` | Tempo máximo de espera em segundos (o modelo roda em CPU). |

### `main.rs`

- **Estados** (`Estado`): `Menu` → `AguardandoOponente` → `Jogando { meu_simbolo }`.
- **Modo** (`Modo`): `Manual` ou `AuxilioIa`.
- **Dica** (`Dica`): `Nenhuma` → `Carregando { chave }` → `Pronta { posicao, motivo, verificacao, latencia }` ou `Falhou { erro, plano_b }`.
- **A cada frame**, o `update` processa os eventos de rede, processa as respostas da IA e, se for a vez do jogador no modo IA e não houver dica, pede uma.
- `chave_posicao()`: `(partida << 8) | número de jogadas`. Identifica a posição do tabuleiro para descartar respostas atrasadas.
- `aplicar_jogada(posicao, simbolo)`: é o único lugar que altera o tabuleiro, tanto para jogadas locais quanto para as recebidas pela rede. Também roda o analisador, grava o `Registro` (com a sugestão da IA, se houver), limpa a dica e atualiza o placar.
- As funções `desenhar_*` só desenham; a lógica fica nos métodos acima.

## Contrato da XO Assistant API

**`GET /api/assistant/next-move`** (sim, GET com corpo; ver pendências)

Requisição:
```json
{
  "board": [
    [null, null, null],
    [null, "O", null],
    [null, null, "X"]
  ],
  "player": "X"
}
```

Resposta (exemplo real):
```json
{
  "recommendedMove": { "row": 2, "column": 0 },
  "reason": "A jogada no canto inferior esquerdo (2,0) é estratégica porque bloqueia..."
}
```

**`GET /api/assistant/test`**: testa a conexão da API com o llamafile.

> Observação: nesse exemplo real a jogada é boa (cria ameaça na linha de baixo), mas a justificativa está errada (fala em "bloquear a coluna 1" e em "diagonal principal"). Modelos pequenos fazem isso com frequência. Por isso o cliente sempre confere a jogada com o minimax e trata o `reason` apenas como texto explicativo.

## Como rodar

### 1. Cluster (na máquina que hospeda a IA)

Pré-requisitos: Docker, minikube, kubectl, JDK 21 e Git.

```bash
# recursos suficientes para o modelo (com o padrão do minikube, o 4B costuma ser morto por falta de memória)
minikube start --driver=docker --cpus=4 --memory=8g
minikube ip                     # no Linux com driver docker: 192.168.49.2

# os YAMLs usam imagePullPolicy: Never → as imagens precisam ser construídas dentro do minikube
eval $(minikube docker-env)                                               # Linux/macOS
# & minikube -p minikube docker-env --shell powershell | Invoke-Expression  # PowerShell

# modelo (baixado no build; a tag precisa ser v1)
git clone https://github.com/ErikPadua/llamafile-runtime && cd llamafile-runtime
docker build -t llamafile-runtime:v1 .
cd ..

# API (o Dockerfile só copia o .jar, então compile antes)
git clone https://github.com/ErikPadua/XOAssistantAPI && cd XOAssistantAPI
./mvnw clean package -DskipTests          # Windows: .\mvnw.cmd clean package -DskipTests
docker build -t xoassistant-api:v1 .
cd ..

# deploy
kubectl apply -f llamafile-runtime/k8s/llamafile.yaml
kubectl apply -f XOAssistantAPI/k8s/xoassistant.yaml
kubectl get pods -w                       # espere os dois ficarem Running
kubectl logs -f deploy/llamafile          # espere o modelo terminar de carregar
```

Para usar o modelo 0.8B, troque no Dockerfile do llamafile a linha `ENV MODEL_NAME=` para `Qwen3.5-0.8B-Q8_0.llamafile` e passe:
`--build-arg MODEL_URL=https://huggingface.co/mozilla-ai/llamafile_0.10/resolve/main/Qwen3.5-0.8B-Q8_0.llamafile`

Depois de reconstruir uma imagem com a mesma tag, reinicie o pod: `kubectl rollout restart deployment/xoassistant-api` (ou `deployment/llamafile`).

### 2. Testar a API

```bash
curl http://192.168.49.2:30080/api/assistant/test

curl -X GET http://192.168.49.2:30080/api/assistant/next-move \
  -H "Content-Type: application/json" \
  -d '{"board":[[null,null,null],[null,"O",null],[null,null,"X"]],"player":"X"}'
```

No PowerShell, salve o JSON em `body.json` e rode `curl.exe -X GET <url> -H "Content-Type: application/json" --data "@body.json"`. O `Invoke-RestMethod` não envia corpo em GET.

**Como acessar o NodePort:**
- `192.168.49.2:30080` só funciona **na própria máquina do cluster, e só no Linux com o driver docker**.
- Windows/macOS (Docker Desktop): rode `minikube service xoassistant-api-service --url` e use a URL que ele mostrar, com o terminal aberto.
- Para outras máquinas da rede: rode na máquina do cluster `kubectl port-forward --address 0.0.0.0 service/xoassistant-api-service 8080:8080` e use `http://<IP-da-máquina-do-cluster>:8080/api/assistant/next-move`. Libere a porta 8080 no firewall.

### 3. Cliente (em cada jogador)

Pré-requisito: [Rust](https://www.rust-lang.org/tools/install) (edição 2024). O primeiro build demora alguns minutos.

```powershell
# PowerShell
$env:XO_ASSISTANT_URL="http://<IP>:<porta>/api/assistant/next-move"
cargo run --release
```
```bash
# Linux/macOS
XO_ASSISTANT_URL=http://<IP>:<porta>/api/assistant/next-move cargo run --release
```

**Alternativa com `.env`**: em vez de exportar a variável toda vez (útil quando o IP
muda a cada rede Wi-Fi diferente), copie `.env.example` para `.env` e edite a URL:

```bash
cp .env.example .env
# edite XO_ASSISTANT_URL dentro do .env com o IP atual
cargo run --release
```

O `.env` é lido automaticamente ao iniciar e é ignorado pelo git (cada jogador tem
o seu, com o IP da rede em que está no momento).

- Os dois jogadores precisam estar **na mesma rede**, com multicast liberado para o mDNS. O Wi-Fi da faculdade costuma bloquear; um roteador do celular resolve.
- No Windows, quando o firewall perguntar, permita o acesso em redes privadas.
- Para testar sozinho, rode duas instâncias em dois terminais da mesma máquina.

### 4. Testar o cliente sem o cluster

```bash
python ferramentas/mock_api.py            # sobe em 127.0.0.1:18080
XO_ASSISTANT_URL=http://127.0.0.1:18080/api/assistant/next-move cargo run --release
```

A API simulada sempre sugere a primeira casa livre, de propósito, para exercitar a verificação do minimax e os avisos de sugestão ruim.

### Problemas comuns

| Sintoma | Causa provável | O que fazer |
|---|---|---|
| Pod do llamafile reiniciando (`OOMKilled` em `kubectl describe pod`) | Pouca memória para o modelo | Aumente `--memory` do minikube ou use o 0.8B |
| "A IA demorou demais para responder" | Modelo em CPU, principalmente o 4B | `XO_ASSISTANT_TIMEOUT=120` ou modelo 0.8B |
| "Não foi possível conectar à XO Assistant API" | URL errada ou túnel/port-forward fechado | Confira a URL e o terminal do `minikube service`/`port-forward` |
| Primeiras dicas falham logo depois do deploy | O pod fica "Running" antes de o modelo carregar (não há readiness probe) | Espere os logs do llamafile ou use o plano B |
| Jogadores não se encontram | Redes diferentes ou multicast bloqueado | Mesma rede ou roteador do celular |
| "Handshake failed" e a fila não anda | Discagem para um peer antigo (de uma execução anterior); o cliente não tenta de novo | Feche e abra os dois clientes (ver pendências) |

## Testes

```bash
cargo test
```

| Teste | O que verifica |
|---|---|
| `analise::testes::tabuleiro_vazio_e_empate` | Do tabuleiro vazio, toda jogada leva a empate com jogo perfeito |
| `analise::testes::exemplo_do_erik_jogada_boa_motivo_errado` | A jogada (2,0) do exemplo real é ótima e o motivo real é a ameaça na casa 7 |
| `analise::testes::nao_bloquear_e_erro` | Deixar de bloquear é classificado como erro |
| `analise::testes::canto_contra_cantos_opostos_permite_garfo` | Com X em cantos opostos e O no centro, O jogar no canto é erro e no meio é ótimo |
| `analise::testes::perder_vitoria_imediata_e_imprecisa` | Desperdiçar uma vitória imediata é detectado |
| `ia::testes::formato_do_corpo_igual_ao_do_erik` | O JSON enviado é idêntico ao formato combinado com a API |

O teste manual completo, com duas instâncias e a API simulada, foi feito em Linux: pareamento por mDNS, dica da IA, verificação, analisador e resumo funcionaram.

## Estado atual e próximos passos

### Já funciona

- [x] Jogo P2P em rede local (mDNS + gossipsub)
- [x] Escolha de modo (manual / auxílio da IA) antes de entrar na fila
- [x] Chamada à XO Assistant API com destaque da casa sugerida e justificativa
- [x] Verificação das sugestões pelo minimax
- [x] Analisador por jogada e resumo pós-partida (determinísticos, locais)
- [x] Plano B com minimax quando a API falha; descarte de respostas atrasadas
- [x] XO Assistant API e llamafile em containers no minikube

### Pendências, por prioridade

**1. Matchmaking (fila de verdade).** Hoje não existe fila: o cliente pareia com o primeiro peer que aparece no tópico único `jogo-da-velha`. Com 3 ou mais jogadores na mesma rede, as partidas se misturam, e mDNS bloqueado impede o pareamento. Opções:
   - *Serviço de matchmaking no cluster* (recomendado): o cliente se registra com `PeerId` e multiaddrs; quando há dois na fila, o serviço devolve aos dois o endereço do adversário, quem é X e um tópico exclusivo `partida-<id>`. As jogadas continuam P2P.
   - *Lobby P2P*: um tópico de lobby no gossipsub e pareamento determinístico entre quem está procurando. É mais simples, mas tem condições de corrida.

   Nos dois casos, o `rede.rs` precisa trocar o `TOPICO` fixo por um tópico por partida.

**2. Reconexão no `rede.rs`.** Depois de um `OutgoingConnectionError`, ninguém tenta de novo, e o mDNS só redescobre o peer muito depois. É preciso implementar uma nova tentativa com backoff e ignorar peers expirados.

**3. Load balancer próprio (WebFlux).** Exigido pela atividade. Ele seria um gateway que distribui `/api/assistant/**` entre réplicas da XO API usando um algoritmo próprio (por exemplo, menos conexões ativas ou menor latência recente), com health check e remoção de réplicas com falha. Ele pode descobrir os pods por um Service *headless*. Quando existir, aponte a `XO_ASSISTANT_URL` para ele e aumente `replicas` nos YAMLs.

**4. Ajustes na XO Assistant API (repositório do Erik).**
   - Trocar `@GetMapping("/next-move")` por `@PostMapping` e, no cliente, usar `XO_ASSISTANT_METHOD=POST`.
   - Configurar timeouts no Feign (o LLM em CPU pode levar dezenas de segundos) e devolver 503/504 com uma mensagem clara, em vez de erro genérico.
   - Validar a jogada do LLM no servidor (casa ocupada ou fora do tabuleiro) e, se inválida, tentar de novo ou cair para o minimax.
   - A variável `LLAMAFILE_BASE_URL` do `xoassistant.yaml` **não é lida** pelo Spring: a propriedade é `ai.llamafile.base-url`, cuja variável equivalente seria `AI_LLAMAFILE_BASEURL`. Hoje funciona só porque o valor do `application.yaml` é o mesmo.
   - Novo endpoint `POST /api/assistant/summary`: recebe o histórico já classificado pelo minimax (lista de `Registro`) e pede ao LLM só a redação do resumo em linguagem natural. Assim o modelo não inventa fatos e a chamada acontece uma vez por partida.

**5. Ajustes no llamafile-runtime (repositório do Erik).**
   - README e slides falam em 0.8B, mas o Dockerfile usa o 4B. É preciso decidir e alinhar; `MODEL_NAME` também poderia virar `ARG`.
   - `containerPort: 8080` no YAML, mas o servidor escuta na 8081.
   - Adicionar `readinessProbe` (o servidor do llama.cpp, base do llamafile, tem `/health`; confirme na versão usada), `resources.requests/limits` e, para tolerância a falhas, `livenessProbe` e mais réplicas.
   - Conferir se o modo de raciocínio do Qwen3.5 não consome os `max_tokens: 300` antes de o JSON sair.

**6. Melhorias no cliente.**
   - Chamar o `/summary` quando existir, mantendo o resumo local como plano B.
   - Mostrar ao adversário que o outro jogador está usando IA (é uma questão de justiça entre os jogadores).
   - Opcional: analisar também as jogadas do adversário durante a partida (hoje elas só aparecem no resumo, para não virar dica no modo manual).

## Convenções para continuar o código

- **Identificadores, mensagens e comentários em português**, como no restante do projeto.
- **O minimax é a fonte da verdade.** O LLM nunca decide sozinho se uma jogada é boa; ele sugere e explica. Qualquer funcionalidade nova que dependa de "qualidade da jogada" deve usar `analise.rs`.
- **Não bloquear a thread da interface.** Rede e HTTP rodam em runtimes tokio separados e falam com a interface por canais, chamando `ctx.request_repaint()` ao enviar algo.
- **Toda alteração do tabuleiro passa por `App::aplicar_jogada`**, para manter histórico, análise e placar consistentes.
- Respostas assíncronas devem carregar uma chave (como `chave_posicao`) para que respostas atrasadas sejam descartadas.
- Antes de commitar: `cargo fmt`, `cargo clippy` e `cargo test`. Regras novas de análise devem vir com teste em `analise.rs`.
- Mudanças no protocolo P2P (`Mensagem`) quebram a compatibilidade entre versões do cliente; os dois jogadores precisam rodar a mesma versão.

## Tecnologias

- [eframe/egui](https://github.com/emilk/egui): interface gráfica
- [libp2p](https://libp2p.io/): rede P2P (mDNS + gossipsub sobre TCP/Noise/Yamux)
- [tokio](https://tokio.rs/): runtime assíncrono
- [reqwest](https://docs.rs/reqwest): cliente HTTP (rustls)
- [serde](https://serde.rs/) / serde_json: serialização
- No cluster: Spring Boot + OpenFeign, llamafile (Qwen3.5), Kubernetes (minikube)
