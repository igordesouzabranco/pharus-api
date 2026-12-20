<div align="center">

<img src="assets/img/Pharus.svg" alt="Pharus Logo">

# Pharus

**Monitor de uptime com API GraphQL, escrito em Rust e rodando na borda da Cloudflare.**

Cadastre sites e APIs, deixe o Pharus visitá-los sozinho, acompanhe o histórico e receba avisos em tempo real quando algo cair ou voltar.

[![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![WebAssembly](https://img.shields.io/badge/WebAssembly-654FF0?style=for-the-badge&logo=webassembly&logoColor=white)](https://webassembly.org)
[![Cloudflare Workers](https://img.shields.io/badge/Cloudflare_Workers-F38020?style=for-the-badge&logo=cloudflare&logoColor=white)](https://workers.cloudflare.com)
[![GraphQL](https://img.shields.io/badge/GraphQL-E10098?style=for-the-badge&logo=graphql&logoColor=white)](https://graphql.org)
[![SQLite](https://img.shields.io/badge/D1_SQLite-003B57?style=for-the-badge&logo=sqlite&logoColor=white)](https://developers.cloudflare.com/d1/)
[![Licença MIT](https://img.shields.io/badge/Licen%C3%A7a-MIT-22c55e?style=for-the-badge)](LICENSE)

[![CI](https://github.com/igordesouzabranco/pharus-api/actions/workflows/ci.yml/badge.svg)](https://github.com/igordesouzabranco/pharus-api/actions/workflows/ci.yml)

[**Testar ao vivo →**](https://pharus.pharus-api.workers.dev/graphql)

</div>

---

## Sumário

- [Funcionalidades](#funcionalidades)
- [Tecnologias](#tecnologias)
- [Como funciona](#como-funciona)
- [Desempenho e custo no D1](#desempenho-e-custo-no-d1)
- [Como rodar (desenvolvimento local)](#como-rodar-desenvolvimento-local)
- [Publicar na Cloudflare](#publicar-na-cloudflare)
- [CI/CD](#cicd)
- [Alertas por e-mail](#alertas-por-e-mail)
- [Autenticação (GitHub OAuth)](#autenticação-github-oauth)
- [Exemplos](#exemplos)
- [Diferenças em relação ao original](#diferenças-em-relação-ao-original)
- [Estrutura do projeto](#estrutura-do-projeto)
- [Próximos passos](#próximos-passos)
- [Autor](#autor)

## Funcionalidades

- 🧭 Cadastro, atualização e remoção de **monitores** (nome, URL e intervalo de checagem).
- ⏱️ **Vigia em segundo plano**: um Cron Trigger acorda a cada minuto e checa os monitores pendentes, sem nenhuma chamada externa.
- 📊 **Checagens** guardadas com código de resposta, tempo de resposta e sucesso ou falha (timeout de 10 s por visita).
- 🚨 **Incidentes** automáticos: abre na primeira falha, ignora as falhas seguintes e fecha na primeira checagem bem-sucedida.
- 📡 **Subscription** via WebSocket que transmite os eventos de incidente `ABERTO` e `FECHADO` em tempo real.
- 📧 **Alertas por e-mail** (Resend) a cada transição de incidente: `🔴 {nome} caiu` e `🟢 {nome} voltou`, com a duração da queda.
- 🔐 **Login com GitHub (OAuth)**: cada monitor tem um dono; sem token não há monitores, e o alerta de e-mail vai para o dono (monitores antigos usam o `ALERT_EMAIL`).
- 🔎 Consulta flexível: pedir o monitor já com as últimas checagens e os incidentes numa query só.
- ✅ Validação de entrada (URL com `http://` ou `https://`, nome obrigatório, intervalo mínimo de 60 segundos).
- 💾 Dados persistidos em **D1** (banco gerenciado da Cloudflare, compatível com SQLite), com **índices** e **retenção de 7 dias** para manter o uso baixo.

## Tecnologias

| Para quê | O que foi usado |
|---|---|
| Linguagem | Rust (compilado para wasm32) |
| Runtime | Cloudflare Workers (crate `worker` 0.9) |
| GraphQL | async-graphql 7.2.1 |
| Banco de dados | Cloudflare D1 (SQLite) |
| Vigia | Cron Trigger (a cada 1 minuto) |
| Avisos em tempo real | Durable Object + WebSocket (protocolo `graphql-transport-ws`) |
| Requisições HTTP | fetch nativo do runtime (`worker::Fetch`) |
| Alertas por e-mail | API HTTP do [Resend](https://resend.com) (SMTP não roda em wasm) |

## Como funciona

```
Monitor ──< Checagem
Monitor ──< Incidente
```

1. Um monitor tem várias checagens e vários incidentes.
2. A cada 1 minuto o Cron Trigger procura monitores sem checagem recente (mais antiga que `intervalo_segundos - 15` segundos) e visita a URL deles, com limite de 10 segundos de espera.
3. Cada visita vira uma checagem.
4. Se falhou e não há incidente aberto, abre um. Se funcionou e há um aberto, fecha.
5. Ao abrir ou fechar, o worker envia o evento ao Durable Object **Eventos**, que o transmite por WebSocket para todos os clientes inscritos na subscription, e dispara o **e-mail de alerta** (se `MAKE_WEBHOOK_URL` ou `RESEND_API_KEY` estiver configurada — ver [Alertas por e-mail](#alertas-por-e-mail)).
6. No fim de cada execução, o cron apaga as checagens com mais de **7 dias**.

Observações:

- Os horários são gravados em **UTC**.
- O intervalo configurado é um mínimo: como o vigia acorda a cada minuto (com tolerância de 15 s), a checagem pode acontecer até alguns segundos depois.
- Cada execução do cron tem orçamento de CPU curto (10 ms no plano gratuito) — o trabalho pesado das checagens é espera de rede (fetch com timeout de 10 s), não CPU.
- O schema GraphQL mantém as queries e mutations do original (`monitores`, `criarMonitor`/`checarAgora`/`atualizarUrl`/`removerMonitor`, `subscription incidenteMudou`) e agora também a query pública `ola` (ping) e a query `eu` (sessão atual) — a maioria exige login, ver [Autenticação](#autenticação-github-oauth).

## Desempenho e custo no D1

O plano gratuito do D1 permite **5 milhões de linhas lidas por dia**. Como o cron roda 1.440 vezes por dia, uma query sem índice vira um *full scan* a cada minuto e esse limite estoura rápido, mesmo com um banco minúsculo.

O que o Pharus faz para ficar longe do limite:

| Otimização | Onde | Efeito |
|---|---|---|
| Índice `checagens (monitor_id, criada_em)` | `migrations/0002_indices.sql` | O `NOT EXISTS` do cron e o `ultimasChecagens` passam a fazer uma busca por índice em vez de varrer a tabela |
| Índice `checagens (criada_em)` | `migrations/0002_indices.sql` | A limpeza de checagens antigas só toca nas linhas vencidas |
| Índice `incidentes (monitor_id, fim)` | `migrations/0002_indices.sql` | Resolver `incidentes` e fechamento do incidente aberto sem full scan |
| `ORDER BY criada_em DESC, id DESC` em `ultimasChecagens` | `src/lib.rs` | A ordenação sai direto do índice, sem ordenar todas as checagens do monitor |
| Retenção de 7 dias (`limpar_antigas`) | `src/lib.rs` | A tabela `checagens` para de crescer indefinidamente |

Para conferir que os índices estão sendo usados, rode no banco e procure `SEARCH ... USING INDEX` (e não `SCAN`):

```bash
npx wrangler d1 execute pharus --remote --command \
  "EXPLAIN QUERY PLAN SELECT 1 FROM checagens WHERE monitor_id = 1 AND criada_em > datetime('now', '-45 seconds')"
```

O consumo do dia aparece no painel da Cloudflare, em **Storage & Databases → D1**.

## Como rodar (desenvolvimento local)

Pré-requisitos:

- [Rust](https://rustup.rs) com o alvo `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`)
- Node.js (o `wrangler` roda via `npx`)
- `worker-build`: `cargo install -q "worker-build@^0.9"` (o `[build]` do `wrangler.toml` também instala sozinho)

```bash
# aplica as migrations (tabelas + índices) no banco local
npx wrangler d1 migrations apply pharus --local

# sobe o servidor de desenvolvimento em http://127.0.0.1:8787
npx wrangler dev --port 8787
```

| Endereço | Para quê |
|---|---|
| `http://127.0.0.1:8787/` | Página inicial: documentação do schema, console de requisições (queries, mutations **e subscriptions** via WebSocket) e avisos ao vivo |
| `http://127.0.0.1:8787/graphql` | Playground (GraphiQL) e endpoint da API (POST) |
| `http://127.0.0.1:8787/auth/github` | Login GitHub OAuth (redireciona e devolve o token) |
| `ws://127.0.0.1:8787/ws` | WebSocket das subscriptions (`graphql-transport-ws`) |

Notas do desenvolvimento local:

- O cron **não** dispara sozinho no `wrangler dev`; dispare na mão com:
  `POST http://127.0.0.1:8787/cdn-cgi/local/explorer/api/local/scheduled?worker=pharus`
  corpo `{"cron":"* * * * *"}`.
- Os horários do D1 (`datetime('now')`) são **UTC**, igual ao original.

## Publicar na Cloudflare

```bash
# 1. crie o banco e cole o database_id devolvido no wrangler.toml
npx wrangler d1 create pharus

# 2. aplique as migrations no banco remoto (0001_init + 0002_indices + 0003_usuarios)
npx wrangler d1 migrations apply pharus --remote

# 3. publique o Worker
npx wrangler deploy
```

Se você vai usar o login com GitHub, configure também os secrets **antes** do deploy (ver [Autenticação](#autenticação-github-oauth)):

```bash
npx wrangler secret put GITHUB_CLIENT_ID
npx wrangler secret put GITHUB_CLIENT_SECRET
npx wrangler secret put JWT_SECRET
```

> **Já tem o Pharus publicado e só quer os índices?** Rode apenas o passo 2: o `migrations apply` aplica somente as migrations que ainda não foram aplicadas. Se as tabelas foram criadas à mão e o comando reclamar da `0001`, use `npx wrangler d1 execute pharus --remote --file=migrations/0002_indices.sql`.

## CI/CD

Três workflows em `.github/workflows/`, todos com `permissions: contents: read`:

| Workflow | Arquivo | Quando roda | O que faz |
|---|---|---|---|
| **CI** | `ci.yml` | push para `main`/`master` e todo pull request | `cargo fmt --check` → `cargo clippy --all-targets -- -D warnings` → `cargo test` (sem rede, sem D1) → `cargo check --target wasm32-unknown-unknown --release` |
| **Deploy** | `deploy.yml` | só quando a CI termina **verde** num push para `main`/`master` (ação `workflow_run`) | checkout do commit testado, Rust + alvo wasm32, cache e `wrangler deploy` (o `[build]` do `wrangler.toml` roda o `worker-build`) |
| **Migrations** | `migrations.yml` | **manual** (`workflow_dispatch`) | `wrangler d1 migrations apply pharus --remote` — o banco muda só quando você mandar |

O selo no topo do README mostra o estado da CI.

### Segredos do repositório

Criados em **Settings → Secrets and variables → Actions**. Não confundir com os *worker secrets* do `wrangler secret put` (JWT_SECRET, RESEND_API_KEY...), que são outra coisa:

| Secret | Valor |
|---|---|
| `CLOUDFLARE_API_TOKEN` | token da API da Cloudflare com permissão de edição em Workers e D1 |
| `CLOUDFLARE_ACCOUNT_ID` | id da sua conta Cloudflare (Workers & Pages → Settings) |

Nenhum workflow imprime esses valores: a `wrangler-action` os repassa por variáveis de ambiente e o GitHub ainda mascara `${{ secrets.* }}` em todo log.

### Como disparar as migrations

1. Abra a aba **Actions** do repositório → **Migrations (D1)** → **Run workflow**.
2. Veja o log: o wrangler aplica **somente** as migrations pendentes (o que já rodou fica registrado no banco).
3. O deploy **nunca** toca no banco. Se uma release precisar de schema novo, dispare a migration na mão, no momento certo — antes do deploy, para mudanças aditivas.

### Comportamento do deploy

- **Só depois da CI:** o `workflow_run` exige `conclusion == 'success'`, `event == 'push'` e branch `main`/`master` — CI de pull request verde **nunca** dispara deploy sozinha.
- **Nunca dois ao mesmo tempo:** o `concurrency: deploy-production` serializa as execuções e um deploy já iniciado nunca é cancelado no meio.
- **Commit certo:** o checkout usa `head_sha` — o mesmo commit que o CI testou, não a ponta do branch.
- **`environment: production`:** se você adicionar proteções (aprovação obrigatória) nesse environment, o deploy espera a aprovação.
- O repo está em `master`; os workflows aceitam `main` e `master` para sobreviver à renomeação do branch.

## Alertas por e-mail

Quando um incidente é **aberto** (site caiu) ou **fechado** (site voltou), o Pharus envia um e-mail — e **só nessas transições**, nunca a cada checagem. O envio é sempre uma chamada HTTP (`worker::Fetch`), porque SMTP/lettre não funciona em Workers/wasm. Há dois caminhos, escolhidos pela configuração:

- **Webhook de automação (ex.: Make)** — usado se `MAKE_WEBHOOK_URL` existir. Funciona com Gmail e **não precisa de domínio próprio** (ver [Opção A](#opção-a-webhook-de-automação-make-sem-domínio)).
- **Resend** — usado se não houver webhook e `RESEND_API_KEY` existir. Precisa de domínio verificado para entregar a qualquer destinatário (ver [Opção B](#opção-b-resend)).

- 🔴 `{nome} caiu` — corpo com nome, URL e horário da queda.
- 🟢 `{nome} voltou` — corpo com nome, URL, horário e **duração da queda**.

### Opção A: webhook de automação (Make, sem domínio)

O Worker faz um `POST` JSON `{ "para", "assunto", "html" }` para a URL do webhook; a automação manda o e-mail pela conta de quem a configurou (por exemplo, o seu Gmail).

1. No [Make](https://www.make.com), crie um cenário: **Webhooks → Custom webhook** (copie a URL) → **Gmail → Send an email** (To = `para`, Subject = `assunto`, Content = `html`, tipo HTML).
2. Faça uma chamada de teste para o Make aprender a estrutura:
   ```bash
   curl -X POST "URL_DO_WEBHOOK" -H "content-type: application/json" -H "x-pharus-secret: SEU_SEGREDO" \
     -d '{"para":"voce@example.com","assunto":"teste","html":"<p>oi</p>"}'
   ```
3. Entre os dois módulos, adicione um filtro: o cabeçalho `x-pharus-secret` deve ser igual ao seu segredo (ative **Get request headers** no webhook se preciso). Sem isso, qualquer pessoa com a URL consegue disparar e-mails pela sua conta.
4. Configure os secrets e publique:
   ```bash
   npx wrangler secret put MAKE_WEBHOOK_URL
   npx wrangler secret put WEBHOOK_SECRET   # opcional, mas recomendado
   npx wrangler deploy
   ```

Atenção: os e-mails saem da conta Gmail conectada ao Make, e o plano grátis do Make tem limite mensal de operações.

### Opção B: Resend

#### 1. Criar a conta e a chave

1. Crie uma conta em [resend.com](https://resend.com) (plano gratuito: 3.000 e-mails/mês, 100/dia).
2. **Testar sem domínio próprio:** use o remetente de teste `Pharus <onboarding@resend.dev>` — mas atenção, com ele o Resend **só entrega para o e-mail dono da conta** (coloque o seu e-mail de cadastro em `ALERT_EMAIL`).
3. **Enviar para qualquer endereço:** em *Domains → Add Domain*, adicione um domínio seu, siga as instruções de DNS (SPF/DKIM) e use um remetente `Algo@seudominio.com` em `ALERT_FROM`.
4. Gere a chave em *API Keys → Create Key* e copie o valor (começa com `re_`).

#### 2. Configurar (produção)

```bash
# a chave é um SECRET: nunca vai para o repositório
npx wrangler secret put RESEND_API_KEY
```

As variáveis não sensíveis já estão no `wrangler.toml` (troque pelos seus valores):

```toml
[vars]
ALERT_EMAIL = "voce@example.com"
ALERT_FROM = "Pharus <onboarding@resend.dev>"
```

Depois publique de novo: `npx wrangler deploy`.

#### 3. Configurar (desenvolvimento local)

```bash
cp .dev.vars.example .dev.vars   # .dev.vars está no .gitignore — não vai para o repo
# edite .dev.vars e cole sua chave em RESEND_API_KEY
npx wrangler dev --port 8787     # reinicie se já estiver rodando (o wrangler lê o .dev.vars na subida)
```

### Comportamento

- **Sem `MAKE_WEBHOOK_URL` e sem `RESEND_API_KEY` (ou vazias):** o envio é pulado sem erro — aparece `Alerta por e-mail pulado: nem MAKE_WEBHOOK_URL nem RESEND_API_KEY configuradas` no log do `wrangler dev`.
- **Os dois configurados:** o webhook tem prioridade.
- **Falha no envio** (rede, chave inválida, recusa 4xx/5xx do webhook ou do Resend): o erro é registrado com `console_error!` e o vigia segue em frente — o e-mail nunca derruba uma checagem.
- **Só transição:** enquanto o incidente continua aberto (ou o site continua de pé), nenhuma checagem nova envia e-mail.
- O código está em `src/email.rs`; a montagem de assunto/corpo são funções puras (sem `Env`/`Fetch`) cobertas por `cargo test`.

### Testar na prática

```bash
# 1. suba o dev com a chave preenchida no .dev.vars
npx wrangler dev --port 8787

# 2. no GraphiQL (http://127.0.0.1:8787/graphql), cadastre um monitor
#    com URL que vai falhar (o TLD .invalid nunca resolve):
mutation { criarMonitor(nome: "Site de teste", url: "https://nao-existe.invalid", intervaloSegundos: 60) { id } }

# 3. force a checagem → falha → incidente ABERTO → e-mail "🔴 ... caiu"
mutation { checarAgora(monitorId: 1) { sucesso } }

# 4. rode de novo → continua caída, incidente já aberto → NENHUM e-mail novo
mutation { checarAgora(monitorId: 1) { sucesso } }

# 5. aponte para uma URL boa e cheque → incidente FECHADO → e-mail "🟢 ... voltou"
mutation { atualizarUrl(id: 1, url: "https://example.com") { url } }
mutation { checarAgora(monitorId: 1) { sucesso } }

# 6. limpe o teste
mutation { removerMonitor(id: 1) }
```

No log do `wrangler dev` você deve ver: o alerta (enviado ou pulado) no passo 3, **nada** no passo 4, o alerta de volta no passo 5 e nada no passo 6. No e-mail de "voltou", a duração é a diferença entre o `inicio` do incidente e a checagem que o fechou.

## Autenticação (GitHub OAuth)

O Pharus usa **login com GitHub** para dar dono a cada monitor. Sem token:

- `monitores`, `eu` e todas as mutations respondem o erro `UNAUTHENTICATED`;
- a subscription exige o token no `connection_init` e **só transmite incidentes dos monitores de quem autenticou**;
- o `ola` continua **público** (ping de saúde).

Cada monitor tem um `dono_id` (a migration `0003_usuarios.sql` cria a tabela `usuarios`, adiciona a coluna e o índice). **Monitores antigos ficam sem dono** (`dono_id NULL`): eles continuam sendo checados pelo cron e o alerta de e-mail deles vai para o `ALERT_EMAIL` (fallback) — ver [Alertas por e-mail](#alertas-por-e-mail).

### Como funciona o fluxo

1. `GET /auth/github` — gera um `state` aleatório (UUID), guarda em cookie `HttpOnly; Secure; SameSite=Lax` (10 minutos) e redireciona para o GitHub (scope `read:user user:email`).
2. `GET /auth/github/callback` — valida o `state` contra o cookie (rejeita se divergir), troca o `code` pelo access token, busca o usuário e o **e-mail principal verificado** da conta, faz upsert em `usuarios` e emite um **JWT HS256** (7 dias).
3. A página devolvida mostra o token com botão **Copiar** e a instrução de uso — o access token do GitHub é descartado (nunca é gravado nem logado).

O token é usado no header de cada request GraphQL:

```bash
curl -X POST http://127.0.0.1:8787/graphql \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer SEU_TOKEN" \
  -d '{"query":"{ eu { id login email } }"}'
```

Erros de autenticação vêm com `extensions.code = "UNAUTHENTICATED"` no GraphQL. Token expirado, assinatura inválida ou alg ≠ HS256 são recusados (comparação de assinatura em tempo constante).

### 1. Criar o OAuth App

1. Em [github.com/settings/developers](https://github.com/settings/developers) → **New OAuth App**.
2. **Homepage URL:** `http://127.0.0.1:8787` (local) ou a URL pública do Worker.
3. **Authorization callback URL:** `http://127.0.0.1:8787/auth/github/callback` — em produção, `https://<seu-worker>.workers.dev/auth/github/callback`. Tem de bater **exatamente** com a origem usada no login.
4. Copie o **Client ID** e gere um **Client secret**.

### 2. Configurar (produção)

```bash
# os 3 são SECRETS: nunca vão para o repositório
npx wrangler secret put GITHUB_CLIENT_ID
npx wrangler secret put GITHUB_CLIENT_SECRET
npx wrangler secret put JWT_SECRET        # gere um aleatório, ex.: 64 hex
npx wrangler deploy
```

### 3. Configurar (desenvolvimento local)

```bash
# edite .dev.vars (está no .gitignore) e preencha:
#   GITHUB_CLIENT_ID, GITHUB_CLIENT_SECRET, JWT_SECRET
npx wrangler dev --port 8787   # reinicie: o .dev.vars só é lido na subida
```

O modelo com instruções está em `.dev.vars.example`.

### Testar na prática

```bash
# 1. abra no navegador (o login redireciona e volta com o token):
#    http://127.0.0.1:8787/auth/github
# 2. na página final, clique em "Copiar token"
# 3. veja a sessão (sem token → erro UNAUTHENTICATED):
curl -X POST http://127.0.0.1:8787/graphql -H "Content-Type: application/json" \
  -H "Authorization: Bearer SEU_TOKEN" -d '{"query":"{ eu { id login email } }"}'
# 4. crie um monitor (vira dono dele) e liste — só os seus aparecem:
curl -X POST http://127.0.0.1:8787/graphql -H "Content-Type: application/json" \
  -H "Authorization: Bearer SEU_TOKEN" \
  -d '{"query":"mutation { criarMonitor(nome: \"Meu site\", url: \"https://example.com\", intervaloSegundos: 60) { id } }"}'
# 5. derrube o monitor e veja o e-mail chegar para o seu e-mail do GitHub:
curl -X POST http://127.0.0.1:8787/graphql -H "Content-Type: application/json" \
  -H "Authorization: Bearer SEU_TOKEN" \
  -d '{"query":"mutation { atualizarUrl(id: 1, url: \"https://nao-existe.invalid\") { id } }"}'
curl -X POST http://127.0.0.1:8787/graphql -H "Content-Type: application/json" \
  -H "Authorization: Bearer SEU_TOKEN" -d '{"query":"mutation { checarAgora(monitorId: 1) { sucesso } }"}'
# 6. limpe: mutation { removerMonitor(id: 1) }
```

> **Subscription:** o GraphiQL embutido não envia parâmetros de conexão — para testar o `incidenteMudou` autenticado, use um cliente `graphql-transport-ws` enviando o token no payload do `connection_init`, ex.: `{"Authorization": "Bearer SEU_TOKEN"}`.

### Onde está no código

| Arquivo | Papel |
|---|---|
| `src/auth.rs` | rotas `GET /auth/github` e `/auth/github/callback` (state, cookie, troca de código, upsert, página com o token) |
| `src/jwt.rs` | JWT HS256 puro (`assinar_token`/`verificar_token` + testes em `cargo test`) |
| `src/lib.rs` | extração do `Authorization: Bearer`, contexto do usuário, queries `eu`/`ola`, ownership nas mutations, filtro da subscription no Durable Object |
| `migrations/0003_usuarios.sql` | tabela `usuarios`, coluna `monitores.dono_id` e índice |

## Exemplos

> Os exemplos abaixo são para o **GraphiQL** (`/graphql`), que não envia `Authorization`. Para usar a API de verdade, adicione o header `Authorization: Bearer <token>` (veja [Autenticação](#autenticação-github-oauth)) — sem ele, `monitores` e as mutations respondem `UNAUTHENTICATED`.

### Criar um monitor

```graphql
mutation {
  criarMonitor(nome: "Meu site", url: "https://exemplo.com", intervaloSegundos: 60) {
    id
    nome
  }
}
```

### Listar monitores com checagens e incidentes

```graphql
{
  monitores {
    nome
    url
    ultimasChecagens(limite: 5) {
      statusCode
      tempoMs
      sucesso
      criadaEm
    }
    incidentes {
      inicio
      fim
    }
  }
}
```

### Receber avisos em tempo real

```graphql
subscription {
  incidenteMudou {
    tipo
    monitorNome
    momento
  }
}
```

O campo `tipo` vem como `ABERTO` ou `FECHADO`. No GraphiQL basta rodar a subscription — ele usa o endpoint `/ws`. O **console da página inicial** também aceita `subscription`: ao enviar, ele não faz o POST (o HTTP recusa subscription), abre um WebSocket em `/ws` com o token do campo próprio, empilha os eventos `next` no painel (máx. 30) e o botão vira **Parar**. Fora do GraphiQL, conecte no `wss://.../ws` falando o protocolo [`graphql-transport-ws`](https://github.com/enisdenjo/graphql-ws/blob/master/PROTOCOL.md) (`connection_init` → `connection_ack`, `subscribe` → `next`/`complete`).

### Outras operações

```graphql
mutation { checarAgora(monitorId: 1) { statusCode tempoMs sucesso } }
mutation { atualizarUrl(id: 1, url: "https://novo-endereco.com") { nome url } }
mutation { removerMonitor(id: 1) }
```

## Diferenças em relação ao original

| Assunto | Original (Axum) | Aqui (Workers) |
|---|---|---|
| Intervalo mínimo | 5 segundos | **60 segundos** (granularidade mínima do Cron Triggers = 1 minuto) |
| Vigia | task tokio acordando a cada 5 s | Cron Trigger a cada 1 minuto, com **tolerância de 15 s** (ver abaixo) |
| Aviso de incidente | canal `broadcast` do tokio | Durable Object "Eventos" + WebSocket |
| Banco | SQLite local (`pharus.db`) | Cloudflare D1 (banco remoto/gerenciado) |
| Histórico | cresce sem limite | **retenção de 7 dias** + índices |
| Horários | `chrono::Utc::now()` | iguais — tudo em **UTC** |

**Por que a tolerância de 15 s?** O cron dispara no segundo zero e a checagem é gravada alguns segundos depois. O monitor é considerado *pendente* quando a última checagem tem mais de `intervalo_segundos - 15` segundos — sem isso, um monitor de 60 s seria pulado em algumas execuções e checado a cada 120 s.

## Estrutura do projeto

```
├── Cargo.toml                 worker 0.9 (d1), async-graphql 7.2.1, hmac/sha2/base64 (JWT), chrono, url...
├── wrangler.toml              bindings: D1 (PHARUS), Durable Object (EVENTOS), cron, vars de e-mail
├── .dev.vars.example          modelo das vars locais (e-mail + OAuth; o .dev.vars real é gitignorado)
├── migrations/
│   ├── 0001_init.sql          3 tabelas (SQL idêntico ao original)
│   ├── 0002_indices.sql       índices para o cron, as checagens e os incidentes
│   └── 0003_usuarios.sql      tabela usuarios, monitores.dono_id e índice do dono
├── src/
│   ├── lib.rs                 rotas (/, /graphql, /ws, /auth/*), resolvers, cron, DO "Eventos"
│   ├── auth.rs                fluxo GitHub OAuth (state/cookie, troca de código, página do token)
│   ├── jwt.rs                 JWT HS256 (assinar/verificar + testes)
│   ├── email.rs               alertas por e-mail (Resend): montagem pura + envio via Fetch
│   └── pagina.rs              página inicial (HTML/CSS/JS servido em GET /)
└── assets/img/                logo e card de compartilhamento
```

## Próximos passos

- [x] Índices e retenção de checagens para reduzir leituras no D1
- [x] Autenticação (GitHub OAuth + dono por monitor + JWT)
- [ ] Testes automatizados
- [ ] Migrar dados do `pharus.db` original para o D1

## Autor

**Igor de Souza Branco**

[![GitHub](https://img.shields.io/badge/GitHub-igordesouzabranco-181717?style=flat-square&logo=github)](https://github.com/igordesouzabranco)
[![LinkedIn](https://img.shields.io/badge/LinkedIn-Igor_de_Souza_Branco-0A66C2?style=flat-square&logo=linkedin&logoColor=white)](https://linkedin.com/in/igor-de-souza-branco-b68630314)

Distribuído sob a licença [MIT](LICENSE).