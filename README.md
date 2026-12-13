<div align="center">

<img src="assets/img/Pharus.svg" alt="Pharus" width="180">

# Pharus

**Monitor de uptime com API GraphQL, escrito em Rust e rodando na borda da Cloudflare.**

Cadastre sites e APIs, deixe o Pharus visitá-los sozinho, acompanhe o histórico e receba avisos em tempo real quando algo cair ou voltar.

[![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org)
[![WebAssembly](https://img.shields.io/badge/WebAssembly-654FF0?style=for-the-badge&logo=webassembly&logoColor=white)](https://webassembly.org)
[![Cloudflare Workers](https://img.shields.io/badge/Cloudflare_Workers-F38020?style=for-the-badge&logo=cloudflare&logoColor=white)](https://workers.cloudflare.com)
[![GraphQL](https://img.shields.io/badge/GraphQL-E10098?style=for-the-badge&logo=graphql&logoColor=white)](https://graphql.org)
[![SQLite](https://img.shields.io/badge/D1_SQLite-003B57?style=for-the-badge&logo=sqlite&logoColor=white)](https://developers.cloudflare.com/d1/)
[![Licença MIT](https://img.shields.io/badge/Licen%C3%A7a-MIT-22c55e?style=for-the-badge)](LICENSE)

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

## Como funciona

```
Monitor ──< Checagem
Monitor ──< Incidente
```

1. Um monitor tem várias checagens e vários incidentes.
2. A cada 1 minuto o Cron Trigger procura monitores sem checagem recente (mais antiga que `intervalo_segundos - 15` segundos) e visita a URL deles, com limite de 10 segundos de espera.
3. Cada visita vira uma checagem.
4. Se falhou e não há incidente aberto, abre um. Se funcionou e há um aberto, fecha.
5. Ao abrir ou fechar, o worker envia o evento ao Durable Object **Eventos**, que o transmite por WebSocket para todos os clientes inscritos na subscription.
6. No fim de cada execução, o cron apaga as checagens com mais de **7 dias**.

Observações:

- Os horários são gravados em **UTC**.
- O intervalo configurado é um mínimo: como o vigia acorda a cada minuto (com tolerância de 15 s), a checagem pode acontecer até alguns segundos depois.
- Cada execução do cron tem orçamento de CPU curto (10 ms no plano gratuito) — o trabalho pesado das checagens é espera de rede (fetch com timeout de 10 s), não CPU.
- O schema GraphQL é idêntico ao do projeto original: `monitores`, as mutations `criarMonitor`/`checarAgora`/`atualizarUrl`/`removerMonitor` e a `subscription incidenteMudou` (nenhuma query de teste extra).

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
| `http://127.0.0.1:8787/` | Página inicial: documentação do schema, console de requisições e avisos ao vivo |
| `http://127.0.0.1:8787/graphql` | Playground (GraphiQL) e endpoint da API (POST) |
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

# 2. aplique as migrations no banco remoto (0001_init + 0002_indices)
npx wrangler d1 migrations apply pharus --remote

# 3. publique o Worker
npx wrangler deploy
```

> **Já tem o Pharus publicado e só quer os índices?** Rode apenas o passo 2: o `migrations apply` aplica somente as migrations que ainda não foram aplicadas. Se as tabelas foram criadas à mão e o comando reclamar da `0001`, use `npx wrangler d1 execute pharus --remote --file=migrations/0002_indices.sql`.

## Exemplos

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

O campo `tipo` vem como `ABERTO` ou `FECHADO`. No GraphiQL basta rodar a subscription — ele usa o endpoint `/ws`. Fora do GraphiQL, conecte no `wss://.../ws` falando o protocolo [`graphql-transport-ws`](https://github.com/enisdenjo/graphql-ws/blob/master/PROTOCOL.md) (`connection_init` → `connection_ack`, `subscribe` → `next`/`complete`).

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
├── Cargo.toml                 worker 0.9 (d1), async-graphql 7.2.1, chrono, url...
├── wrangler.toml              bindings: D1 (PHARUS), Durable Object (EVENTOS), cron
├── migrations/
│   ├── 0001_init.sql          3 tabelas (SQL idêntico ao original)
│   └── 0002_indices.sql       índices para o cron, as checagens e os incidentes
├── src/
│   ├── lib.rs                 rotas (/, /graphql, /ws), resolvers, cron, retenção, DO "Eventos"
│   └── pagina.rs              página inicial (HTML/CSS/JS servido em GET /)
└── assets/img/                logo e card de compartilhamento
```

## Próximos passos

- [x] Índices e retenção de checagens para reduzir leituras no D1
- [ ] Testes automatizados
- [ ] Autenticação
- [ ] Migrar dados do `pharus.db` original para o D1

## Autor

**Igor de Souza Branco**

[![GitHub](https://img.shields.io/badge/GitHub-igordesouzabranco-181717?style=flat-square&logo=github)](https://github.com/igordesouzabranco)
[![LinkedIn](https://img.shields.io/badge/LinkedIn-Igor_de_Souza_Branco-0A66C2?style=flat-square&logo=linkedin&logoColor=white)](https://linkedin.com/in/igor-de-souza-branco-b68630314)

Distribuído sob a licença [MIT](LICENSE).
