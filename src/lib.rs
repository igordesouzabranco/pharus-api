//! Pharus no Cloudflare Workers — Passo 6: + Subscription (DO + WebSocket).
//!
//! O aviso ABERTO/FECHADO de incidente é transmitido por um Durable Object
//! ("rádio") via WebSocket, usando o protocolo graphql-transport-ws à mão
//! (o async_graphql::http::WebSocket dá trap no wasm — ver AGENTS.md).
//!
//! Rotas:
//!   GET  /       -> página inicial (pagina.rs) — NOVO, não tinha no original
//!   GET  /graphql -> GraphiQL (igual ao original com axum)
//!   POST /graphql -> executa a query/mutation GraphQL
//!
//! Mudança em relação ao original: o SqlitePool do sqlx vira o binding D1 do
//! Workers (env.d1("PHARUS")). Como o D1 usa JsFuture (não-Send) por baixo e o
//! async-graphql exige futuros Send nos resolvers, todo acesso ao D1 fica
//! dentro de um SendWrapper (seguro: wasm é thread única).

use async_graphql::http::GraphiQLSource;
use async_graphql::{
    ComplexObject, Context, Error, Object, Result, Schema, SimpleObject, Subscription,
};
use futures_util::Stream;
use send_wrapper::SendWrapper;
use std::cell::RefCell;
use worker::d1::{D1Database, D1Type};
use worker::*;

mod pagina;

// ---------------------------------------------------------------------------
// Conversão de erro: o worker::Error vira mensagem de erro do GraphQL
// (no original, o `?` já fazia isso porque async-graphql aceitava sqlx::Error)
// ---------------------------------------------------------------------------

fn gql<T>(resultado: worker::Result<T>) -> Result<T> {
    resultado.map_err(|e| Error::new(e.to_string()))
}

// ---------------------------------------------------------------------------
// Tipos GraphQL — campos idênticos ao original
// ---------------------------------------------------------------------------

#[derive(SimpleObject, Clone, serde::Deserialize)]
#[graphql(complex)]
struct Monitor {
    id: i32,
    nome: String,
    url: String,
    intervalo_segundos: i32,
}

// Resolver complexo do Monitor — SQL idêntico ao original (linhas 33–51):
// SELECT ... WHERE monitor_id = ? ORDER BY id DESC LIMIT ?
// `limite: Option<i32>` + unwrap_or(5) mantém o MESMO schema do original
// (argumento opcional, default 5 aplicado no código).
#[ComplexObject]
impl Monitor {
    async fn ultimas_checagens(
        &self,
        ctx: &Context<'_>,
        limite: Option<i32>,
    ) -> Result<Vec<Checagem>> {
        let db = ctx.data_unchecked::<D1Database>();
        let monitor_id = self.id;
        let limite = limite.unwrap_or(5);
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "SELECT id, monitor_id, status_code, tempo_ms, sucesso, criada_em
                     FROM checagens
                     WHERE monitor_id = ?
                     ORDER BY id DESC
                     LIMIT ?",
                )
                .bind_refs([&D1Type::Integer(monitor_id), &D1Type::Integer(limite)])?;
            let res = stmt.all().await?;
            res.results::<Checagem>()
        })
        .await;
        gql(out)
    }

    // Incidentes do monitor — SQL idêntico ao original (linhas 53–65):
    // SELECT ... WHERE monitor_id = ? ORDER BY id DESC
    async fn incidentes(&self, ctx: &Context<'_>) -> Result<Vec<Incidente>> {
        let db = ctx.data_unchecked::<D1Database>();
        let monitor_id = self.id;
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "SELECT id, monitor_id, inicio, fim
                     FROM incidentes
                     WHERE monitor_id = ?
                     ORDER BY id DESC",
                )
                .bind_refs([&D1Type::Integer(monitor_id)])?;
            let res = stmt.all().await?;
            res.results::<Incidente>()
        })
        .await;
        gql(out)
    }
}

// Checagem — mesmos campos do original (linhas 68–76). O D1 desserializa com
// serde usando os nomes das colunas (snake_case); o async-graphql expõe em
// camelCase no schema (monitorId, statusCode, tempoMs, criadaEm) — igual ao
// original. `incidentes` entra no Passo 4.
#[derive(SimpleObject, Clone, serde::Deserialize)]
struct Checagem {
    id: i32,
    monitor_id: i32,
    status_code: Option<i32>,
    tempo_ms: Option<i32>,
    // Erro de runtime encontrado no teste: o SQLite guarda INTEGER 0/1, o D1
    // devolve como número JS (f64 1.0) e o serde de campo `bool` exige bool
    // puro ("invalid type: floating point 1.0, expected a boolean").
    // Este desserializador aceita bool ou número (número != 0 -> true).
    #[serde(deserialize_with = "bool_ou_numero")]
    sucesso: bool,
    criada_em: String,
}

fn bool_ou_numero<'de, D>(deserializer: D) -> std::result::Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    use serde::Deserialize;
    let valor = serde_json::Value::deserialize(deserializer)?;
    match valor {
        serde_json::Value::Bool(b) => Ok(b),
        serde_json::Value::Number(n) => Ok(n.as_f64().is_some_and(|f| f != 0.0)),
        _ => Err(D::Error::custom("sucesso: esperado booleano ou número 0/1")),
    }
}

// Incidente — mesmos campos do original (linhas 78–84). Sem coluna booleana,
// então não precisa do desserializador custom.
#[derive(SimpleObject, Clone, serde::Deserialize)]
struct Incidente {
    id: i32,
    monitor_id: i32,
    inicio: String,
    fim: Option<String>,
}

// O que o Pharus "transmite" quando um incidente abre ou fecha (original
// linhas 87–93). serde::Serialize com camelCase porque o DO serializa isto
// para o JSON do WebSocket — igual ao que o async-graphql emitia no original.
#[derive(SimpleObject, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventoIncidente {
    tipo: String,
    monitor_id: i32,
    monitor_nome: String,
    momento: String,
}

// ---------------------------------------------------------------------------
// Query
// ---------------------------------------------------------------------------

struct Query;

#[Object]
impl Query {
    async fn monitores(&self, ctx: &Context<'_>) -> Result<Vec<Monitor>> {
        let db = ctx.data_unchecked::<D1Database>();
        let out = SendWrapper::new(async move {
            let stmt = db.prepare("SELECT id, nome, url, intervalo_segundos FROM monitores");
            let res = stmt.all().await?;
            res.results::<Monitor>()
        })
        .await;
        gql(out)
    }
}

// ---------------------------------------------------------------------------
// Mutation — mesmas validações do original, com o mínimo de 60s aprovado
// ---------------------------------------------------------------------------

struct Mutation;

#[Object]
impl Mutation {
    async fn criar_monitor(
        &self,
        ctx: &Context<'_>,
        nome: String,
        url: String,
        intervalo_segundos: i32,
    ) -> Result<Monitor> {
        if nome.trim().is_empty() {
            return Err(Error::new("O nome não pode ficar vazio"));
        }
        if intervalo_segundos < 60 {
            return Err(Error::new("O intervalo mínimo é de 60 segundos"));
        }
        validar_url(&url)?;

        let db = ctx.data_unchecked::<D1Database>();
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "INSERT INTO monitores (nome, url, intervalo_segundos)
                     VALUES (?, ?, ?)
                     RETURNING id, nome, url, intervalo_segundos",
                )
                .bind_refs([
                    &D1Type::Text(&nome),
                    &D1Type::Text(&url),
                    &D1Type::Integer(intervalo_segundos),
                ])?;
            let res = stmt.all().await?;
            res.results::<Monitor>()
        })
        .await;
        let mut lista = gql(out)?;
        lista
            .pop()
            .ok_or_else(|| Error::new("Nenhuma linha retornada"))
    }

    // Original: `checar_agora` (linhas 146–159) — busca o monitor e roda
    // executar_checagem. Diferença: no original, id inexistente virava o erro
    // "No rows returned by a query..." do sqlx; aqui viramos "Monitor não
    // encontrado" (mesma falha, mensagem mais clara).
    async fn checar_agora(&self, ctx: &Context<'_>, monitor_id: i32) -> Result<Checagem> {
        let db = ctx.data_unchecked::<D1Database>();
        let env = ctx.data_unchecked::<Env>();
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare("SELECT id, nome, url, intervalo_segundos FROM monitores WHERE id = ?")
                .bind_refs([&D1Type::Integer(monitor_id)])?;
            let res = stmt.all().await?;
            let mut monitores = res.results::<Monitor>()?;
            let monitor = monitores
                .pop()
                .ok_or_else(|| worker::Error::RustError("Monitor não encontrado".to_string()))?;
            executar_checagem(db, env, &monitor).await
        })
        .await;
        gql(out)
    }

    async fn atualizar_url(&self, ctx: &Context<'_>, id: i32, url: String) -> Result<Monitor> {
        validar_url(&url)?;

        let db = ctx.data_unchecked::<D1Database>();
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "UPDATE monitores SET url = ? WHERE id = ?
                     RETURNING id, nome, url, intervalo_segundos",
                )
                .bind_refs([&D1Type::Text(&url), &D1Type::Integer(id)])?;
            let res = stmt.all().await?;
            res.results::<Monitor>()
        })
        .await;
        let mut lista = gql(out)?;
        lista
            .pop()
            .ok_or_else(|| Error::new("Monitor não encontrado"))
    }

    async fn remover_monitor(&self, ctx: &Context<'_>, id: i32) -> Result<bool> {
        let db = ctx.data_unchecked::<D1Database>();
        let out = SendWrapper::new(async move {
            let checagens = db
                .prepare("DELETE FROM checagens WHERE monitor_id = ?")
                .bind_refs([&D1Type::Integer(id)])?;
            let incidentes = db
                .prepare("DELETE FROM incidentes WHERE monitor_id = ?")
                .bind_refs([&D1Type::Integer(id)])?;
            let monitor = db
                .prepare("DELETE FROM monitores WHERE id = ?")
                .bind_refs([&D1Type::Integer(id)])?;
            // O batch do D1 roda as 3 instruções numa única transação
            // (documentação: "runs the statements in order in one SQLite
            // transaction and commits them together") — substitui o tx.begin()
            // + commit do original. Não se escreve BEGIN/COMMIT aqui: a própria
            // Cloudflare rejeita controle transacional dentro do batch.
            let resultados = db.batch(vec![checagens, incidentes, monitor]).await?;
            // Metadados do DELETE em monitores (índice 2) = rows_affected
            let removidos = resultados
                .get(2)
                .and_then(|r| r.meta().ok().flatten())
                .and_then(|m| m.changes)
                .unwrap_or(0);
            Ok::<_, worker::Error>(removidos > 0)
        })
        .await;
        gql(out)
    }
}

// ---------------------------------------------------------------------------
// executar_checagem — coração do Pharus (original linhas 207–282)
//
// Três trocas em relação ao reqwest/tokio do original:
//   1. Timeout de 10s: `reqwest::Client::builder().timeout(...)` não existe no
//      fetch do Workers → AbortController + Delay: um timer de 10s aborta o
//      fetch. Fetch abortado vira Err (igual ao timeout do reqwest) →
//      status_code NULL, sucesso false.
//   2. `Instant::now()` DÁ TRAP no wasm32 (testado no passo 0) →
//      `js_sys::Date::now()` (ms desde epoch, f64).
//   3. `reqwest::Client` → `worker::Fetch` (fetch nativo do runtime).
// Regras de incidentes (abrir/fechar) + aviso via Durable Object (Passo 6).
// ---------------------------------------------------------------------------
async fn executar_checagem(
    db: &D1Database,
    env: &Env,
    monitor: &Monitor,
) -> worker::Result<Checagem> {
    let controller = AbortController::default();
    let signal = controller.signal();
    // Timer de 10s em background: se o fetch não terminar a tempo, aborta.
    // Depois de o fetch já ter terminado, abortar é no-op (inofensivo).
    wasm_bindgen_futures::spawn_local(async move {
        Delay::from(std::time::Duration::from_secs(10)).await;
        controller.abort();
    });

    let inicio = js_sys::Date::now();
    let resposta = match url::Url::parse(&monitor.url) {
        Ok(u) => Fetch::Url(u).send_with_signal(&signal).await,
        // No original, URL ruim também virava erro dentro de send()
        // (o reqwest só falhava depois) → mesmíssimo resultado: (None, false).
        Err(e) => Err(worker::Error::RustError(e.to_string())),
    };
    let tempo_ms = (js_sys::Date::now() - inicio) as i32;

    // is_success() do reqwest = faixa 200..300
    let (status_code, sucesso) = match resposta {
        Ok(r) => {
            let status = r.status_code();
            (Some(status as i32), (200..300).contains(&status))
        }
        Err(e) => {
            // O original usava println!; no Workers o equivalente é console_log!
            console_log!("Erro ao checar {}: {}", monitor.url, e);
            (None, false)
        }
    };

    // Mesmo INSERT ... RETURNING do original (linhas 229–236). status_code é
    // NULL quando o fetch falhou (D1Type::Null); tempo_ms é sempre medido.
    let arg_status = match status_code {
        Some(v) => D1Type::Integer(v),
        None => D1Type::Null,
    };
    let stmt = db
        .prepare(
            "INSERT INTO checagens (monitor_id, status_code, tempo_ms, sucesso, criada_em)
             VALUES (?, ?, ?, ?, datetime('now'))
             RETURNING id, monitor_id, status_code, tempo_ms, sucesso, criada_em",
        )
        .bind_refs([
            &D1Type::Integer(monitor.id),
            &arg_status,
            &D1Type::Integer(tempo_ms),
            &D1Type::Boolean(sucesso),
        ])?;
    let res = stmt.all().await?;
    let mut lista = res.results::<Checagem>()?;
    let checagem = lista
        .pop()
        .ok_or_else(|| worker::Error::RustError("Nenhuma linha retornada".to_string()))?;

    // Regras de incidente — idênticas ao original (linhas 241–279). O aviso
    // em tempo real (que no original era o canal broadcast do tokio) agora é
    // enviado ao Durable Object "EVENTOS" — o "rádio" que transmite por
    // WebSocket para os inscritos (Passo 6).
    if checagem.sucesso {
        // Fecha qualquer incidente aberto deste monitor
        let stmt = db
            .prepare("UPDATE incidentes SET fim = ? WHERE monitor_id = ? AND fim IS NULL")
            .bind_refs([
                &D1Type::Text(&checagem.criada_em),
                &D1Type::Integer(monitor.id),
            ])?;
        let res = stmt.run().await?;
        // rows_affected > 0 → de fato fechou alguém → avisar (igual ao
        // original, que só enviava FECHADO se rows_affected > 0)
        let fechados = res.meta()?.and_then(|m| m.changes).unwrap_or(0);
        if fechados > 0 {
            notificar_evento(
                env,
                &EventoIncidente {
                    tipo: "FECHADO".to_string(),
                    monitor_id: monitor.id,
                    monitor_nome: monitor.nome.clone(),
                    momento: checagem.criada_em.clone(),
                },
            )
            .await;
        }
    } else {
        // Já existe incidente aberto? (original: fetch_optional no SELECT id)
        let aberto = db
            .prepare("SELECT id FROM incidentes WHERE monitor_id = ? AND fim IS NULL")
            .bind_refs([&D1Type::Integer(monitor.id)])?
            .first::<i32>(Some("id"))
            .await?;
        if aberto.is_none() {
            // Falha sem incidente aberto → abre um novo + avisa (ABERTO)
            db.prepare("INSERT INTO incidentes (monitor_id, inicio) VALUES (?, ?)")
                .bind_refs([
                    &D1Type::Integer(monitor.id),
                    &D1Type::Text(&checagem.criada_em),
                ])?
                .run()
                .await?;
            notificar_evento(
                env,
                &EventoIncidente {
                    tipo: "ABERTO".to_string(),
                    monitor_id: monitor.id,
                    monitor_nome: monitor.nome.clone(),
                    momento: checagem.criada_em.clone(),
                },
            )
            .await;
        }
        // Falha COM incidente aberto → nada (igual ao original)
    }

    Ok(checagem)
}

// Envia o evento ao Durable Object "EVENTOS" (instância "global") via
// POST http://do/evento — o DO repassa para todos os WebSockets inscritos.
// Igual ao `let _ = canal.send(...)` do original: erro aqui NÃO falha a
// checagem, só é logado.
async fn notificar_evento(env: &Env, evento: &EventoIncidente) {
    let resultado: worker::Result<()> = async {
        let ns = env.durable_object("EVENTOS")?;
        let stub = ns.get_by_name("global")?;
        let corpo = wasm_bindgen::JsValue::from_str(&serde_json::to_string(evento)?);
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_body(Some(corpo));
        let mut req = Request::new_with_init("http://do/evento", &init)?;
        req.headers_mut()?.set("content-type", "application/json")?;
        stub.fetch_with_request(req).await?;
        Ok(())
    }
    .await;
    if let Err(e) = resultado {
        console_log!("Erro ao avisar o DO de incidente: {}", e);
    }
}

// Validação igual à do original (reqwest::Url era este mesmo parser url::Url)
fn validar_url(url: &str) -> Result<()> {
    match url::Url::parse(url) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => Ok(()),
        _ => Err(Error::new(
            "URL inválida: use um endereço completo começando com http:// ou https://",
        )),
    }
}

// ---------------------------------------------------------------------------
// Subscription — mesmo schema do original (linhas 197–205):
// subscription { incidenteMudou { tipo monitorId monitorNome momento } }
//
// Diferença fundamental: no original este resolver ligava o "rádio" tokio
// (broadcast) e o async-graphql transmitia pelo WebSocket. Aqui a transmissão
// é feita DIRETAMENTE pelo Durable Object (protocolo graphql-transport-ws à
// mão, porque async_graphql::http::WebSocket dá trap no wasm). Este resolver
// existe para manter o schema idêntico ao original (introspecção/GraphiQL);
// ele devolve um stream vazio — quem entrega os eventos é o DO.
// ---------------------------------------------------------------------------
struct Subscription;

#[Subscription]
impl Subscription {
    async fn incidente_mudou(&self) -> impl Stream<Item = EventoIncidente> {
        futures_util::stream::empty()
    }
}

// ---------------------------------------------------------------------------
// Schema e rotas
// ---------------------------------------------------------------------------

// Passo 6: EmptySubscription virou a Subscription de verdade
type PharusSchema = Schema<Query, Mutation, Subscription>;

fn montar_schema(db: D1Database, env: Env) -> PharusSchema {
    Schema::build(Query, Mutation, Subscription)
        .data(db)
        // Env é Send+Sync (unsafe impl no próprio crate worker) — pode ir pro
        // schema data; executar_checagem usa para avisar o DO de eventos
        .data(env)
        .finish()
}

// ---------------------------------------------------------------------------
// Cron Trigger — Passo 5 (original: verificar_pendentes, linhas 284–304)
//
// Diferenças vs. original:
//   - Tolerância de 15s (decisão do usuário): monitor vencido quando a última
//     checagem é mais antiga que (intervalo_segundos - 15) segundos. Motivo:
//     o cron dispara no segundo 0 e a checagem é gravada alguns segundos
//     depois; sem tolerância, um monitor de 60s estaria "fresco" na janela do
//     disparo e seria pulado → checado só a cada 120s.
//   - O erro do SELECT era silencioso no original; aqui logamos (console_log!).
//   - Sem Canal/aviso de incidente (Passo 6).
// ---------------------------------------------------------------------------
async fn verificar_pendentes(db: &D1Database, env: &Env) {
    let out = SendWrapper::new(async move {
        let stmt = db.prepare(
            "SELECT m.id, m.nome, m.url, m.intervalo_segundos
             FROM monitores m
             WHERE NOT EXISTS (
                 SELECT 1 FROM checagens c
                 WHERE c.monitor_id = m.id
                   AND c.criada_em > datetime('now', '-' || (m.intervalo_segundos - 15) || ' seconds')
             )",
        );
        let res = stmt.all().await?;
        let pendentes = res.results::<Monitor>()?;
        for monitor in &pendentes {
            if let Err(e) = executar_checagem(db, env, monitor).await {
                console_log!("Erro ao gravar checagem de {}: {}", monitor.nome, e);
            }
        }
        Ok::<_, worker::Error>(pendentes.len())
    })
    .await;
    match out {
        Ok(n) => console_log!("Cron: {} monitor(es) verificado(s)", n),
        Err(e) => console_log!("Erro ao buscar monitores pendentes: {}", e),
    }
}

// Handler do Cron Trigger — assinatura exigida pelo macro:
// (ScheduledEvent, Env, ScheduleContext), async, sem retorno obrigatório
// (o glue do macro descarta o retorno, por isso logamos os erros aqui dentro).
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    match env.d1("PHARUS") {
        Ok(db) => verificar_pendentes(&db, &env).await,
        Err(e) => console_log!("Erro ao abrir o D1 no cron: {}", e),
    }
}

#[event(fetch)]
// worker::Result (não o Result do async-graphql, que o import acima sombreia)
async fn fetch(mut req: Request, env: Env, _ctx: worker::Context) -> worker::Result<Response> {
    match (req.method(), req.path().as_str()) {
        // Página inicial (documentação + console) — a rota que faltava
        (Method::Get, "/") => Response::from_html(pagina::PAGINA_HTML),
        // GraphiQL — o original servia em GET /graphql (axum: get(graphiql))
        (Method::Get, "/graphql") => {
            let fonte = GraphiQLSource::build()
                .endpoint("/graphql")
                .subscription_endpoint("/ws") // Passo 6: agora é real
                .finish();
            Response::from_html(fonte)
        }
        // Subscription — o upgrade de WebSocket é encaminhado para o
        // Durable Object "EVENTOS" (instância única "global"), que fala o
        // protocolo graphql-transport-ws com o cliente
        (Method::Get, "/ws") => {
            let stub = env.durable_object("EVENTOS")?.get_by_name("global")?;
            stub.fetch_with_request(req).await
        }
        // Execução GraphQL — o original servia em POST /graphql
        (Method::Post, "/graphql") => {
            let db = env.d1("PHARUS")?;
            let pedido: async_graphql::Request = req.json().await?;
            // env entra no schema (para executar_checagem avisar o DO)
            let resposta = montar_schema(db, env).execute(pedido).await;
            Response::from_json(&resposta)
        }
        _ => Response::error("Not Found", 404),
    }
}

// ---------------------------------------------------------------------------
// Durable Object "Eventos" — o "rádio" do Pharus (Passo 6)
//
// Substitui o canal broadcast do tokio do original. Papéis:
//   1. Recebe o evento de incidente do worker (POST /evento via Stub) e
//      transmite para todos os WebSockets inscritos;
//   2. Fala o protocolo graphql-transport-ws À MÃO com o cliente
//      (async_graphql::http::WebSocket dá trap no wasm — construtor chama
//      Instant::now(); PR #1640 aberto). Mensagens tratadas:
//        connection_init -> connection_ack
//        subscribe       -> valida a query e guarda (ws, id); erros -> error
//        ping            -> pong
//        complete        -> remove a inscrição do cliente
//      Transmissão de evento -> next { id, payload: { data: { incidenteMudou } } }
//
// A instância é única: get_by_name("global") (nome acordado no plano).
// Sem storage: os inscritos vivem em memória na própria struct (RefCell —
// os métodos do DO recebem &self; wasm é thread única).
// ---------------------------------------------------------------------------
#[durable_object]
pub struct Eventos {
    state: State,
    // (WebSocket, id da subscription) de cada subscribe ativo
    inscritos: RefCell<Vec<(WebSocket, String)>>,
}

impl DurableObject for Eventos {
    fn new(state: State, _env: Env) -> Self {
        Self {
            state,
            inscritos: RefCell::new(Vec::new()),
        }
    }

    async fn fetch(&self, mut req: Request) -> worker::Result<Response> {
        // 1) Evento de incidente vindo do worker (notificar_evento)
        if req.method() == Method::Post && req.path() == "/evento" {
            let evento: EventoIncidente = req.json().await?;
            self.transmitir(&evento);
            return Response::from_json(&serde_json::json!({ "ok": true }));
        }

        // 2) Upgrade de WebSocket (encaminhado pelo worker na rota /ws)
        let upgrade = req.headers().get("Upgrade")?.unwrap_or_default();
        if upgrade.eq_ignore_ascii_case("websocket") {
            let pair = WebSocketPair::new()?;
            self.state.accept_web_socket(&pair.server);
            let mut resp = Response::from_websocket(pair.client)?;
            // O cliente graphql-transport-ws pede o subprotocolo e espera
            // que o servidor ecoe — sem isso, clientes estritos recusam.
            resp.headers_mut()
                .set("Sec-WebSocket-Protocol", "graphql-transport-ws")?;
            return Ok(resp);
        }

        Response::error("Not Found", 404)
    }

    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> worker::Result<()> {
        let texto = match message {
            WebSocketIncomingMessage::String(s) => s,
            // O protocolo graphql-transport-ws é texto-only
            WebSocketIncomingMessage::Binary(_) => return Ok(()),
        };
        let msg: serde_json::Value = match serde_json::from_str(&texto) {
            Ok(v) => v,
            Err(e) => {
                console_log!("WS: mensagem não é JSON válido: {}", e);
                return Ok(());
            }
        };
        let tipo = msg.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let id = msg
            .get("id")
            .and_then(|i| i.as_str())
            .map(|s| s.to_string());

        match tipo {
            "connection_init" => {
                let _ = ws.send_with_str(r#"{"type":"connection_ack"}"#);
            }
            "ping" => {
                let _ = ws.send_with_str(r#"{"type":"pong"}"#);
            }
            "subscribe" => {
                let id = id.unwrap_or_default();
                // Heurística documentada: o schema original tem UMA
                // subscription (incidenteMudou); qualquer outra recebe error.
                let query = msg
                    .get("payload")
                    .and_then(|p| p.get("query"))
                    .and_then(|q| q.as_str())
                    .unwrap_or("");
                if query.contains("incidenteMudou") {
                    let mut inscritos = self.inscritos.borrow_mut();
                    if !inscritos.iter().any(|(w, i)| *w == ws && *i == id) {
                        inscritos.push((ws.clone(), id));
                    }
                } else {
                    let erro = serde_json::json!({
                        "type": "error",
                        "id": id,
                        "payload": [{ "message": "Subscription não suportada (esperado incidenteMudou)" }]
                    });
                    let _ = ws.send_with_str(erro.to_string());
                }
            }
            "complete" => {
                // Cliente cancelou a subscription
                if let Some(id) = id {
                    self.inscritos
                        .borrow_mut()
                        .retain(|(w, i)| !(w == &ws && i == &id));
                }
            }
            _ => {}
        }
        Ok(())
    }

    async fn websocket_close(
        &self,
        ws: WebSocket,
        _code: usize,
        _reason: String,
        _was_clean: bool,
    ) -> worker::Result<()> {
        // Limpa as inscrições desta conexão
        self.inscritos.borrow_mut().retain(|(w, _)| w != &ws);
        Ok(())
    }
}

impl Eventos {
    // Envia o evento para cada inscrito, no formato que o async-graphql
    // emitiria no original:
    //   {"type":"next","id":"<id>","payload":{"data":{"incidenteMudou":{...}}}}
    fn transmitir(&self, evento: &EventoIncidente) {
        // clone para não segurar o borrow do RefCell durante os sends
        let inscritos = self.inscritos.borrow().clone();
        for (ws, id) in inscritos {
            let msg = serde_json::json!({
                "type": "next",
                "id": id,
                "payload": { "data": { "incidenteMudou": evento } },
            });
            if let Err(e) = ws.send_with_str(msg.to_string()) {
                console_log!("WS: erro ao transmitir: {}", e);
            }
        }
    }
}
