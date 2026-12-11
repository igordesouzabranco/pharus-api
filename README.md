# Pharus — Cloudflare Workers
![alt text](assets/img/Pharus.svg)
API GraphQL de monitoramento de uptime, escrita em **Rust** e rodando no **Cloudflare Workers** (wasm). Você cadastra sites e APIs, e o Pharus fica visitando cada um de tempos em tempos, registra o resultado, abre e fecha **incidentes** sozinho e avisa em **tempo real** quando um site cai ou volta.

[![Testar ao vivo](https://shields.io/badge/Testar_ao_vivo-GraphiQL-F38020?style=for-the-badge&logo=cloudflare&logoColor=white)](https://pharus.pharus-api.workers.dev/graphql)

## Funcionalidades

- Cadastro, atualização e remoção de **monitores** (nome, URL e intervalo de checagem).
- **Vigia em segundo plano**: um Cron Trigger acorda a cada minuto e checa os monitores pendentes, sem nenhuma chamada externa.
- **Checagens** guardadas com código de resposta, tempo de resposta e sucesso ou falha (timeout de 10 s por visita).
- **Incidentes** automáticos: abre na primeira falha, ignora as falhas seguintes e fecha na primeira checagem bem-sucedida.
- **Subscription** via WebSocket que transmite os eventos de incidente `ABERTO` e `FECHADO` em tempo real.
- Consulta flexível: pedir o monitor já com as últimas checagens e os incidentes numa query só.
- Validação de entrada (URL com `http://` ou `https://`, nome obrigatório, intervalo mínimo de 60 segundos).
- Dados persistidos em **D1** (banco gerenciado da Cloudflare, compatível com SQLite).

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

## Diferenças em relação ao original

| Assunto | Original (Axum) | Aqui (Workers) |
|---|---|---|
| Intervalo mínimo | 5 segundos | **60 segundos** (granularidade mínima do Cron Triggers = 1 minuto) |
| Vigia | task tokio acordando a cada 5 s | Cron Trigger a cada 1 minuto, com **tolerância de 15 s** (ver abaixo) |
| Aviso de incidente | canal `broadcast` do tokio | Durable Object "Eventos" + WebSocket |
| Banco | SQLite local (`pharus.db`) | Cloudflare D1 (banco remoto/gerenciado) |
| Horários | `chrono::Utc::now()` | iguais — tudo em **UTC** |

**Por que a tolerância de 15 s?** O cron dispara no segundo zero e a checagem é gravada alguns segundos depois. O monitor é considerado *pendente* quando a última checagem tem mais de `intervalo_segundos - 15` segundos — sem isso, um monitor de 60 s seria pulado em algumas execuções e checado a cada 120 s.

## Como rodar (desenvolvimento local)

Pré-requisitos:

- [Rust](https://rustup.rs) com o alvo `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`)
- Node.js (o `wrangler` roda via `npx`)
- `worker-build`: `cargo install -q "worker-build@^0.9"` (o `[build]` do `wrangler.toml` também instala sozinho)

```bash
# aplica as tabelas no banco local (primeira vez)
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

Observações:

- Os horários são gravados em **UTC**.
- O intervalo configurado é um mínimo: como o vigia acorda a cada minuto (com tolerância de 15 s), a checagem pode acontecer até alguns segundos depois.
- Cada execução do cron tem orçamento de CPU curto (10 ms no plano gratuito) — o trabalho pesado das checagens é espera de rede (fetch com timeout de 10 s), não CPU.
- O schema é idêntico ao do projeto original: `monitores`, as mutations `criarMonitor`/`checarAgora`/`atualizarUrl`/`removerMonitor` e a `subscription incidenteMudou` (nenhuma query de teste extra).

## Estrutura do projeto

```
├── Cargo.toml              worker 0.9 (d1), async-graphql 7.2.1, chrono, url...
├── wrangler.toml           bindings: D1 (PHARUS), Durable Object (EVENTOS), cron
├── migrations\0001_init.sql  3 tabelas (SQL idêntico ao original)
├── src\lib.rs              rotas (/, /graphql, /ws), resolvers, cron, DO "Eventos"
└── src\pagina.rs           página inicial (HTML/CSS/JS servido em GET /)
```

## Próximos passos

- [ ] Testes automatizados
- [ ] Autenticação
- [ ] Migrar dados do `pharus.db` original para o D1

## Autor

Igor de Souza Branco · [GitHub](https://github.com/igordesouzabranco) · [LinkedIn](https://linkedin.com/in/igor-de-souza-branco-b68630314)
