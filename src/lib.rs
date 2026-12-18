use async_graphql::http::GraphiQLSource;
use async_graphql::{
    ComplexObject, Context, Error, ErrorExtensionValues, Object, Result, Schema, SimpleObject,
    Subscription, Value,
};
use futures_util::Stream;
use send_wrapper::SendWrapper;
use std::cell::RefCell;
use worker::d1::{D1Database, D1Type};
use worker::*;

mod auth;
mod email;
mod jwt;
mod pagina;

// ---------------------------------------------------------------------------
// Conversão de erro: o worker::Error vira mensagem de erro do GraphQL
// (no original, o `?` já fazia isso porque async-graphql aceitava sqlx::Error)
// ---------------------------------------------------------------------------

fn gql<T>(resultado: worker::Result<T>) -> Result<T> {
    resultado.map_err(|e| Error::new(e.to_string()))
}

// ---------------------------------------------------------------------------
// Autenticação — usuário extraído do JWT (header Authorization: Bearer <token>)
// ---------------------------------------------------------------------------

/// Usuário logado guardado no contexto do async-graphql (None = sem login).
/// Só o id é necessário aqui — `eu` lê id/login/email do banco por PK.
#[derive(Clone)]
struct UsuarioLogado {
    id: i32,
}

/// Tipo GraphQL de `eu` — id, login e email do usuário autenticado.
#[derive(SimpleObject, Clone, serde::Deserialize)]
struct Usuario {
    id: i32,
    login: String,
    email: String,
}

/// Erro padrão de autenticação — extensions.code = UNAUTHENTICATED.
fn erro_nao_autenticado() -> Error {
    let mut erro = Error::new(
        "Não autenticado: faça login em /auth/github e envie o header Authorization: Bearer <token>",
    );
    let mut ext = ErrorExtensionValues::default();
    ext.set("code", Value::String("UNAUTHENTICATED".to_string()));
    erro.extensions = Some(ext);
    erro
}

/// Usuário logado a partir do contexto — ou UNAUTHENTICATED.
fn usuario_logado(ctx: &Context<'_>) -> Result<UsuarioLogado> {
    ctx.data_unchecked::<Option<UsuarioLogado>>()
        .clone()
        .ok_or_else(erro_nao_autenticado)
}

/// Extrai e valida o Bearer token do header. None = sem login válido (o
/// resolver responde UNAUTHENTICATED). Segredo ausente também vira None.
fn usuario_do_token(env: &Env, cabecalho: Option<&str>) -> Option<UsuarioLogado> {
    // Header primeiro: sem Authorization não há o que validar (e nem logamos).
    let bruto = cabecalho?;
    let (esquema, token) = bruto.split_once(' ')?;
    if !esquema.eq_ignore_ascii_case("Bearer") {
        return None;
    }
    let segredo = match env.var("JWT_SECRET") {
        Ok(v) if !v.to_string().trim().is_empty() => v.to_string(),
        _ => {
            console_log!("JWT_SECRET não configurada: requests serão tratados como anônimos");
            return None;
        }
    };
    let claims = jwt::verificar_token(&segredo, token, jwt::agora_segundos()).ok()?;
    Some(UsuarioLogado { id: claims.sub })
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
    /// Dono do monitor (monitores antigos: NULL). Uso interno — fora do schema.
    #[serde(default)]
    #[graphql(skip)]
    dono_id: Option<i32>,
    /// E-mail do dono, vindo do JOIN com `usuarios` nas queries do vigia.
    #[serde(default)]
    #[graphql(skip)]
    dono_email: Option<String>,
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
    /// Dono do monitor — só o Durable Object usa (filtro de quem recebe a
    /// subscription). Fora do schema GraphQL.
    #[serde(default)]
    #[graphql(skip)]
    dono_id: Option<i32>,
}

struct Query;

#[Object]
impl Query {
    /// Sessão atual: quem é o usuário atrás do token (exige login).
    async fn eu(&self, ctx: &Context<'_>) -> Result<Usuario> {
        let usuario = usuario_logado(ctx)?;
        let db = ctx.data_unchecked::<D1Database>();
        let id = usuario.id;
        let out = SendWrapper::new(async move {
            // O JWT traz sub/email; login vem do banco (leitura por PK).
            let stmt = db
                .prepare("SELECT id, login, email FROM usuarios WHERE id = ?")
                .bind_refs([&D1Type::Integer(id)])?;
            let res = stmt.all().await?;
            res.results::<Usuario>()
        })
        .await;
        let mut lista = gql(out)?;
        lista.pop().ok_or_else(erro_nao_autenticado)
    }

    /// Só os monitores de quem autenticou (índice idx_monitores_dono).
    async fn monitores(&self, ctx: &Context<'_>) -> Result<Vec<Monitor>> {
        let usuario = usuario_logado(ctx)?;
        let db = ctx.data_unchecked::<D1Database>();
        let dono_id = usuario.id;
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "SELECT id, nome, url, intervalo_segundos, dono_id
                     FROM monitores
                     WHERE dono_id = ?",
                )
                .bind_refs([&D1Type::Integer(dono_id)])?;
            let res = stmt.all().await?;
            res.results::<Monitor>()
        })
        .await;
        gql(out)
    }

    /// Ping público (mantida do original — não exige login).
    async fn ola(&self) -> String {
        "olá do Pharus".to_string()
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
        let usuario = usuario_logado(ctx)?;
        if nome.trim().is_empty() {
            return Err(Error::new("O nome não pode ficar vazio"));
        }
        if intervalo_segundos < 60 {
            return Err(Error::new("O intervalo mínimo é de 60 segundos"));
        }
        validar_url(&url)?;

        let db = ctx.data_unchecked::<D1Database>();
        let dono_id = usuario.id;
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "INSERT INTO monitores (nome, url, intervalo_segundos, dono_id)
                     VALUES (?, ?, ?, ?)
                     RETURNING id, nome, url, intervalo_segundos, dono_id",
                )
                .bind_refs([
                    &D1Type::Text(&nome),
                    &D1Type::Text(&url),
                    &D1Type::Integer(intervalo_segundos),
                    &D1Type::Integer(dono_id),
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
    // encontrado" (mesma falha, mensagem mais clara). Com dono: o WHERE leva
    // `dono_id = ?`, então monitor de outro usuário também vira "não
    // encontrado" (mensagem genérica — não revela a existência do id).
    async fn checar_agora(&self, ctx: &Context<'_>, monitor_id: i32) -> Result<Checagem> {
        let usuario = usuario_logado(ctx)?;
        let db = ctx.data_unchecked::<D1Database>();
        let env = ctx.data_unchecked::<Env>();
        let dono_id = usuario.id;
        let out = SendWrapper::new(async move {
            // JOIN com usuarios: o e-mail do dono sai daqui (mesma leitura já
            // feita para achar o monitor — sem consulta extra).
            let stmt = db
                .prepare(
                    "SELECT m.id, m.nome, m.url, m.intervalo_segundos, m.dono_id, u.email AS dono_email
                     FROM monitores m
                     LEFT JOIN usuarios u ON u.id = m.dono_id
                     WHERE m.id = ? AND m.dono_id = ?",
                )
                .bind_refs([&D1Type::Integer(monitor_id), &D1Type::Integer(dono_id)])?;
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
        let usuario = usuario_logado(ctx)?;
        validar_url(&url)?;

        let db = ctx.data_unchecked::<D1Database>();
        let dono_id = usuario.id;
        let out = SendWrapper::new(async move {
            let stmt = db
                .prepare(
                    "UPDATE monitores SET url = ? WHERE id = ? AND dono_id = ?
                     RETURNING id, nome, url, intervalo_segundos, dono_id",
                )
                .bind_refs([&D1Type::Text(&url), &D1Type::Integer(id), &D1Type::Integer(dono_id)])?;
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
        let usuario = usuario_logado(ctx)?;
        let db = ctx.data_unchecked::<D1Database>();
        let dono_id = usuario.id;
        let out = SendWrapper::new(async move {
            // Pré-checagem de posse: sem ela, um DELETE em monitores não
            // afetado (id de outro usuário) deixaria os DELETEs de checagens/
            // incidentes do batch rodarem de graça. A checagem é por índice.
            let posse = db
                .prepare("SELECT id FROM monitores WHERE id = ? AND dono_id = ?")
                .bind_refs([&D1Type::Integer(id), &D1Type::Integer(dono_id)])?
                .first::<i32>(Some("id"))
                .await?;
            if posse.is_none() {
                return Ok::<_, worker::Error>(false);
            }
            let checagens = db
                .prepare("DELETE FROM checagens WHERE monitor_id = ?")
                .bind_refs([&D1Type::Integer(id)])?;
            let incidentes = db
                .prepare("DELETE FROM incidentes WHERE monitor_id = ?")
                .bind_refs([&D1Type::Integer(id)])?;
            let monitor = db
                .prepare("DELETE FROM monitores WHERE id = ? AND dono_id = ?")
                .bind_refs([&D1Type::Integer(id), &D1Type::Integer(dono_id)])?;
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
            Ok(removidos > 0)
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
        // Antes de fechar, lê o início do incidente aberto: é ele que permite
        // calcular a duração da queda para o e-mail de "voltou". (Busca por
        // índice incidentes(monitor_id, fim) — barata a cada checagem.)
        let inicio = db
            .prepare(
                "SELECT inicio FROM incidentes
                 WHERE monitor_id = ? AND fim IS NULL
                 ORDER BY id DESC LIMIT 1",
            )
            .bind_refs([&D1Type::Integer(monitor.id)])?
            .first::<String>(Some("inicio"))
            .await?;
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
                    dono_id: monitor.dono_id,
                },
            )
            .await;
            // E-mail SÓ na transição (fechados > 0) — nunca a cada checagem.
            // Destino: e-mail do dono (vem do JOIN); monitor sem dono cai no
            // ALERT_EMAIL dentro de email::enviar. Falhas são engolidas lá.
            let duracao = inicio
                .as_deref()
                .and_then(|i| email::duracao_entre(i, &checagem.criada_em));
            email::enviar(
                env,
                email::Alerta::Voltou {
                    nome: &monitor.nome,
                    url: &monitor.url,
                    horario: &checagem.criada_em,
                    duracao: duracao.as_deref(),
                },
                monitor.dono_email.as_deref(),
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
                    dono_id: monitor.dono_id,
                },
            )
            .await;
            // E-mail SÓ na transição (só entra aqui quando abriu um incidente
            // novo). Destino: dono via JOIN; sem dono → ALERT_EMAIL. Falhas
            // são engolidas dentro de email::enviar.
            email::enviar(
                env,
                email::Alerta::Caiu {
                    nome: &monitor.nome,
                    url: &monitor.url,
                    horario: &checagem.criada_em,
                },
                monitor.dono_email.as_deref(),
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

fn montar_schema(db: D1Database, env: Env, usuario: Option<UsuarioLogado>) -> PharusSchema {
    Schema::build(Query, Mutation, Subscription)
        .data(db)
        .data(env)
        .data(usuario)
        .finish()
}

async fn verificar_pendentes(db: &D1Database, env: &Env) {
    let out = SendWrapper::new(async move {
        // Mesma query do original, com 2 acréscimos: `m.dono_id` (para o
        // evento da subscription) e o LEFT JOIN que traz o e-mail do dono —
        // sai da mesma leitura já necessária, sem consulta extra (o alerta
        // de rows_read do D1 pedia isso). Monitores antigos (sem dono) chegam
        // com dono_email NULL → ALERT_EMAIL no email::enviar.
        let stmt = db.prepare(
            "SELECT m.id, m.nome, m.url, m.intervalo_segundos, m.dono_id, u.email AS dono_email
             FROM monitores m
             LEFT JOIN usuarios u ON u.id = m.dono_id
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
        // Login GitHub OAuth (fora do /graphql — ver src/auth.rs)
        (Method::Get, "/auth/github") => auth::iniciar(&req, &env),
        (Method::Get, "/auth/github/callback") => auth::callback(&req, &env).await,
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
            // Header ANTES de req.json() consumir o corpo. Token inválido ou
            // ausente vira None (o resolver responde UNAUTHENTICATED).
            let cabecalho = req.headers().get("Authorization")?;
            let usuario = usuario_do_token(&env, cabecalho.as_deref());
            let pedido: async_graphql::Request = req.json().await?;
            let resposta = montar_schema(db, env, usuario).execute(pedido).await;
            Response::from_json(&resposta)
        }
        _ => Response::error("Not Found", 404),
    }
}

#[durable_object]
pub struct Eventos {
    state: State,
    /// Env do DO — de onde sai o JWT_SECRET para validar o connection_init.
    env: Env,
    /// WebSockets autenticados: (ws, id do usuário). Sem entrada = sem login.
    conexoes: RefCell<Vec<(WebSocket, i32)>>,
    /// Inscrições ativas: (ws, id da subscription, id do usuário).
    inscritos: RefCell<Vec<(WebSocket, String, i32)>>,
}

impl DurableObject for Eventos {
    fn new(state: State, env: Env) -> Self {
        Self {
            state,
            env,
            conexoes: RefCell::new(Vec::new()),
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
                // Autenticação: o cliente manda o JWT no payload do
                // connection_init (ex.: {"Authorization": "Bearer <token>"}).
                // Token ausente/inválido → connection_error e a conexão fica
                // sem direito a se inscrever.
                let bruto = msg
                    .get("payload")
                    .and_then(|p| {
                        p.get("Authorization")
                            .or_else(|| p.get("authorization"))
                            .or_else(|| p.get("token"))
                    })
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let usuario = bruto
                    .as_deref()
                    .and_then(|s| {
                        // Aceita "Bearer <token>" ou o token cru.
                        Some(s.strip_prefix("Bearer ").unwrap_or(s))
                    })
                    .and_then(|token| usuario_do_token(&self.env, Some(token)));
                match usuario {
                    Some(u) => {
                        // (re)autentica esta conexão
                        self.conexoes
                            .borrow_mut()
                            .retain(|(w, _)| w != &ws);
                        self.conexoes.borrow_mut().push((ws.clone(), u.id));
                        let _ = ws.send_with_str(r#"{"type":"connection_ack"}"#);
                    }
                    None => {
                        let erro = serde_json::json!({
                            "type": "connection_error",
                            "payload": {
                                "message": "Não autenticado: envie o JWT no payload do connection_init"
                            }
                        });
                        let _ = ws.send_with_str(erro.to_string());
                    }
                }
            }
            "ping" => {
                let _ = ws.send_with_str(r#"{"type":"pong"}"#);
            }
            "subscribe" => {
                let id = id.unwrap_or_default();
                // Só quem passou no connection_init pode se inscrever.
                let usuario_id = self
                    .conexoes
                    .borrow()
                    .iter()
                    .find(|(w, _)| *w == ws)
                    .map(|(_, uid)| *uid);
                let query = msg
                    .get("payload")
                    .and_then(|p| p.get("query"))
                    .and_then(|q| q.as_str())
                    .unwrap_or("");
                match usuario_id {
                    None => {
                        let erro = serde_json::json!({
                            "type": "error",
                            "id": id,
                            "payload": [{ "message": "Não autenticado: envie o JWT no payload do connection_init" }]
                        });
                        let _ = ws.send_with_str(erro.to_string());
                    }
                    Some(uid) => {
                        if query.contains("incidenteMudou") {
                            let mut inscritos = self.inscritos.borrow_mut();
                            if !inscritos.iter().any(|(w, i, _)| *w == ws && *i == id) {
                                inscritos.push((ws.clone(), id, uid));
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
                }
            }
            "complete" => {
                if let Some(id) = id {
                    self.inscritos
                        .borrow_mut()
                        .retain(|(w, i, _)| !(w == &ws && i == &id));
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
        self.inscritos.borrow_mut().retain(|(w, _, _)| w != &ws);
        self.conexoes.borrow_mut().retain(|(w, _)| w != &ws);
        Ok(())
    }
}

impl Eventos {
    fn transmitir(&self, evento: &EventoIncidente) {
        let inscritos = self.inscritos.borrow().clone();
        // Payload sem o campo interno donoId (não existe no schema GraphQL).
        let mut payload = serde_json::to_value(evento).unwrap_or(serde_json::Value::Null);
        if let Some(obj) = payload.as_object_mut() {
            obj.remove("donoId");
        }
        for (ws, id, usuario_id) in inscritos {
            // Só recebe quem é dono do monitor (dono_id None = monitor antigo
            // sem dono → ninguém recebe via WS; o alerta dele é só por e-mail).
            if evento.dono_id != Some(usuario_id) {
                continue;
            }
            let msg = serde_json::json!({
                "type": "next",
                "id": id,
                "payload": { "data": { "incidenteMudou": &payload } },
            });
            if let Err(e) = ws.send_with_str(msg.to_string()) {
                console_log!("WS: erro ao transmitir: {}", e);
            }
        }
    }
}