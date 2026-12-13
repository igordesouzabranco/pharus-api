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
                     ORDER BY criada_em DESC, id DESC
                     LIMIT ?",
                )
                .bind_refs([&D1Type::Integer(monitor_id), &D1Type::Integer(limite)])?;
            let res = stmt.all().await?;
            res.results::<Checagem>()
        })
        .await;
        gql(out)
    }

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

#[derive(SimpleObject, Clone, serde::Deserialize)]
struct Checagem {
    id: i32,
    monitor_id: i32,
    status_code: Option<i32>,
    tempo_ms: Option<i32>,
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

#[derive(SimpleObject, Clone, serde::Deserialize)]
struct Incidente {
    id: i32,
    monitor_id: i32,
    inicio: String,
    fim: Option<String>,
}

#[derive(SimpleObject, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventoIncidente {
    tipo: String,
    monitor_id: i32,
    monitor_nome: String,
    momento: String,
}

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

async fn executar_checagem(
    db: &D1Database,
    env: &Env,
    monitor: &Monitor,
) -> worker::Result<Checagem> {
    let controller = AbortController::default();
    let signal = controller.signal();
    wasm_bindgen_futures::spawn_local(async move {
        Delay::from(std::time::Duration::from_secs(10)).await;
        controller.abort();
    });

    let inicio = js_sys::Date::now();
    let resposta = match url::Url::parse(&monitor.url) {
        Ok(u) => Fetch::Url(u).send_with_signal(&signal).await,
        Err(e) => Err(worker::Error::RustError(e.to_string())),
    };
    let tempo_ms = (js_sys::Date::now() - inicio) as i32;

    let (status_code, sucesso) = match resposta {
        Ok(r) => {
            let status = r.status_code();
            (Some(status as i32), (200..300).contains(&status))
        }
        Err(e) => {
            console_log!("Erro ao checar {}: {}", monitor.url, e);
            (None, false)
        }
    };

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

    if checagem.sucesso {
        let stmt = db
            .prepare("UPDATE incidentes SET fim = ? WHERE monitor_id = ? AND fim IS NULL")
            .bind_refs([
                &D1Type::Text(&checagem.criada_em),
                &D1Type::Integer(monitor.id),
            ])?;
        let res = stmt.run().await?;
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
        let aberto = db
            .prepare("SELECT id FROM incidentes WHERE monitor_id = ? AND fim IS NULL")
            .bind_refs([&D1Type::Integer(monitor.id)])?
            .first::<i32>(Some("id"))
            .await?;
        if aberto.is_none() {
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
    }

    Ok(checagem)
}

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

fn validar_url(url: &str) -> Result<()> {
    match url::Url::parse(url) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => Ok(()),
        _ => Err(Error::new(
            "URL inválida: use um endereço completo começando com http:// ou https://",
        )),
    }
}

struct Subscription;

#[Subscription]
impl Subscription {
    async fn incidente_mudou(&self) -> impl Stream<Item = EventoIncidente> {
        futures_util::stream::empty()
    }
}

type PharusSchema = Schema<Query, Mutation, Subscription>;

fn montar_schema(db: D1Database, env: Env) -> PharusSchema {
    Schema::build(Query, Mutation, Subscription)
        .data(db)
        .data(env)
        .finish()
}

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

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    match env.d1("PHARUS") {
        Ok(db) => {
            verificar_pendentes(&db, &env).await;
            limpar_antigas(&db).await;
        }
        Err(e) => console_log!("Erro ao abrir o D1 no cron: {}", e),
    }
}

async fn limpar_antigas(db: &D1Database) {
    let out = SendWrapper::new(async move {
        db.prepare("DELETE FROM checagens WHERE criada_em < datetime('now', '-7 days')")
            .run()
            .await
    })
    .await;
    if let Err(e) = out {
        console_log!("Erro ao limpar checagens antigas: {}", e);
    }
}

#[event(fetch)]
async fn fetch(mut req: Request, env: Env, _ctx: worker::Context) -> worker::Result<Response> {
    match (req.method(), req.path().as_str()) {
        (Method::Get, "/") => Response::from_html(pagina::PAGINA_HTML),
        (Method::Get, "/graphql") => {
            let fonte = GraphiQLSource::build()
                .endpoint("/graphql")
                .subscription_endpoint("/ws") 
                .finish();
            Response::from_html(fonte)
        }
        (Method::Get, "/ws") => {
            let stub = env.durable_object("EVENTOS")?.get_by_name("global")?;
            stub.fetch_with_request(req).await
        }
        // Execução GraphQL — o original servia em POST /graphql
        (Method::Post, "/graphql") => {
            let db = env.d1("PHARUS")?;
            let pedido: async_graphql::Request = req.json().await?;
            let resposta = montar_schema(db, env).execute(pedido).await;
            Response::from_json(&resposta)
        }
        _ => Response::error("Not Found", 404),
    }
}

#[durable_object]
pub struct Eventos {
    state: State,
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
        if req.method() == Method::Post && req.path() == "/evento" {
            let evento: EventoIncidente = req.json().await?;
            self.transmitir(&evento);
            return Response::from_json(&serde_json::json!({ "ok": true }));
        }

        let upgrade = req.headers().get("Upgrade")?.unwrap_or_default();
        if upgrade.eq_ignore_ascii_case("websocket") {
            let pair = WebSocketPair::new()?;
            self.state.accept_web_socket(&pair.server);
            let mut resp = Response::from_websocket(pair.client)?;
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
        self.inscritos.borrow_mut().retain(|(w, _)| w != &ws);
        Ok(())
    }
}

impl Eventos {
    fn transmitir(&self, evento: &EventoIncidente) {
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