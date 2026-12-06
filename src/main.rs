use std::str::FromStr;
use std::time::{Duration, Instant};

use async_graphql::http::GraphiQLSource;
use async_graphql::{
    ComplexObject, Context, Error, Object, Result, Schema, SimpleObject, Subscription,
};
use async_graphql_axum::{GraphQLRequest, GraphQLResponse, GraphQLSubscription};
use axum::{
    extract::State,
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{FromRow, SqlitePool};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

#[derive(SimpleObject, FromRow, Clone)]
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
        let pool = ctx.data_unchecked::<SqlitePool>();
        let checagens = sqlx::query_as::<_, Checagem>(
            "SELECT id, monitor_id, status_code, tempo_ms, sucesso, criada_em
             FROM checagens
             WHERE monitor_id = ?
             ORDER BY id DESC
             LIMIT ?",
        )
        .bind(self.id)
        .bind(limite.unwrap_or(5))
        .fetch_all(pool)
        .await?;
        Ok(checagens)
    }

    async fn incidentes(&self, ctx: &Context<'_>) -> Result<Vec<Incidente>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let incidentes = sqlx::query_as::<_, Incidente>(
            "SELECT id, monitor_id, inicio, fim
             FROM incidentes
             WHERE monitor_id = ?
             ORDER BY id DESC",
        )
        .bind(self.id)
        .fetch_all(pool)
        .await?;
        Ok(incidentes)
    }
}

#[derive(SimpleObject, FromRow, Clone)]
struct Checagem {
    id: i32,
    monitor_id: i32,
    status_code: Option<i32>,
    tempo_ms: Option<i32>,
    sucesso: bool,
    criada_em: String,
}

#[derive(SimpleObject, FromRow, Clone)]
struct Incidente {
    id: i32,
    monitor_id: i32,
    inicio: String,
    fim: Option<String>,
}

// O que o Pharus "transmite" quando um incidente abre ou fecha
#[derive(SimpleObject, Clone)]
struct EventoIncidente {
    tipo: String,
    monitor_id: i32,
    monitor_nome: String,
    momento: String,
}

// O "rádio": quem tem um Sender transmite, quem tem um Receiver escuta
type Canal = broadcast::Sender<EventoIncidente>;

struct Query;

#[Object]
impl Query {
    async fn monitores(&self, ctx: &Context<'_>) -> Result<Vec<Monitor>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let monitores = sqlx::query_as::<_, Monitor>(
            "SELECT id, nome, url, intervalo_segundos FROM monitores",
        )
        .fetch_all(pool)
        .await?;
        Ok(monitores)
    }
}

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
        if intervalo_segundos < 5 {
            return Err(Error::new("O intervalo mínimo é de 5 segundos"));
        }
        validar_url(&url)?;

        let pool = ctx.data_unchecked::<SqlitePool>();
        let monitor = sqlx::query_as::<_, Monitor>(
            "INSERT INTO monitores (nome, url, intervalo_segundos)
             VALUES (?, ?, ?)
             RETURNING id, nome, url, intervalo_segundos",
        )
        .bind(nome)
        .bind(url)
        .bind(intervalo_segundos)
        .fetch_one(pool)
        .await?;
        Ok(monitor)
    }

    async fn checar_agora(&self, ctx: &Context<'_>, monitor_id: i32) -> Result<Checagem> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let canal = ctx.data_unchecked::<Canal>();

        let monitor = sqlx::query_as::<_, Monitor>(
            "SELECT id, nome, url, intervalo_segundos FROM monitores WHERE id = ?",
        )
        .bind(monitor_id)
        .fetch_one(pool)
        .await?;

        let checagem = executar_checagem(pool, canal, &monitor).await?;
        Ok(checagem)
    }

    async fn atualizar_url(&self, ctx: &Context<'_>, id: i32, url: String) -> Result<Monitor> {
        validar_url(&url)?;
        let pool = ctx.data_unchecked::<SqlitePool>();
        let monitor = sqlx::query_as::<_, Monitor>(
            "UPDATE monitores SET url = ? WHERE id = ?
             RETURNING id, nome, url, intervalo_segundos",
        )
        .bind(url)
        .bind(id)
        .fetch_one(pool)
        .await?;
        Ok(monitor)
    }
    
    async fn remover_monitor(&self, ctx: &Context<'_>, id: i32) -> Result<bool> {
    let pool = ctx.data_unchecked::<SqlitePool>();
    let mut tx = pool.begin().await?;

    sqlx::query("DELETE FROM checagens WHERE monitor_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM incidentes WHERE monitor_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let resultado = sqlx::query("DELETE FROM monitores WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(resultado.rows_affected() > 0)
    }
}

struct Subscription;

#[Subscription]
impl Subscription {
    async fn incidente_mudou(&self, ctx: &Context<'_>) -> impl Stream<Item = EventoIncidente> {
        let receptor = ctx.data_unchecked::<Canal>().subscribe();
        BroadcastStream::new(receptor).filter_map(|evento| evento.ok())
    }
}

async fn executar_checagem(
    pool: &SqlitePool,
    canal: &Canal,
    monitor: &Monitor,
) -> Result<Checagem, sqlx::Error> {
    let cliente = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();

    let inicio = Instant::now();
    let resposta = cliente.get(&monitor.url).send().await;
    let tempo_ms = inicio.elapsed().as_millis() as i32;

    let (status_code, sucesso) = match resposta {
        Ok(r) => (Some(r.status().as_u16() as i32), r.status().is_success()),
        Err(e) => {
            println!("Erro ao checar {}: {}", monitor.url, e);
            (None, false)
        }
    };

    let checagem = sqlx::query_as::<_, Checagem>(
        "INSERT INTO checagens (monitor_id, status_code, tempo_ms, sucesso, criada_em)
         VALUES (?, ?, ?, ?, datetime('now'))
         RETURNING id, monitor_id, status_code, tempo_ms, sucesso, criada_em",
    )
    .bind(monitor.id)
    .bind(status_code)
    .bind(tempo_ms)
    .bind(sucesso)
    .fetch_one(pool)
    .await?;

    if checagem.sucesso {
        let resultado =
            sqlx::query("UPDATE incidentes SET fim = ? WHERE monitor_id = ? AND fim IS NULL")
                .bind(&checagem.criada_em)
                .bind(monitor.id)
                .execute(pool)
                .await?;

        // Só avisa se de fato fechou algum incidente
        if resultado.rows_affected() > 0 {
            let _ = canal.send(EventoIncidente {
                tipo: "FECHADO".to_string(),
                monitor_id: monitor.id,
                monitor_nome: monitor.nome.clone(),
                momento: checagem.criada_em.clone(),
            });
        }
    } else {
        let aberto: Option<(i32,)> =
            sqlx::query_as("SELECT id FROM incidentes WHERE monitor_id = ? AND fim IS NULL")
                .bind(monitor.id)
                .fetch_optional(pool)
                .await?;

        if aberto.is_none() {
            sqlx::query("INSERT INTO incidentes (monitor_id, inicio) VALUES (?, ?)")
                .bind(monitor.id)
                .bind(&checagem.criada_em)
                .execute(pool)
                .await?;

            let _ = canal.send(EventoIncidente {
                tipo: "ABERTO".to_string(),
                monitor_id: monitor.id,
                monitor_nome: monitor.nome.clone(),
                momento: checagem.criada_em.clone(),
            });
        }
    }

    Ok(checagem)
}

async fn verificar_pendentes(pool: &SqlitePool, canal: &Canal) {
    let pendentes = sqlx::query_as::<_, Monitor>(
        "SELECT m.id, m.nome, m.url, m.intervalo_segundos
         FROM monitores m
         WHERE NOT EXISTS (
             SELECT 1 FROM checagens c
             WHERE c.monitor_id = m.id
               AND c.criada_em > datetime('now', '-' || m.intervalo_segundos || ' seconds')
         )",
    )
    .fetch_all(pool)
    .await;

    if let Ok(monitores) = pendentes {
        for monitor in monitores {
            if let Err(e) = executar_checagem(pool, canal, &monitor).await {
                println!("Erro ao gravar checagem de {}: {}", monitor.nome, e);
            }
        }
    }
}

fn validar_url(url: &str) -> Result<()> {
    match reqwest::Url::parse(url) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => Ok(()),
        _ => Err(Error::new(
            "URL inválida: use um endereço completo começando com http:// ou https://",
        )),
    }
}

type PharusSchema = Schema<Query, Mutation, Subscription>;

async fn graphql_handler(
    State(schema): State<PharusSchema>,
    req: GraphQLRequest,
) -> GraphQLResponse {
    schema.execute(req.into_inner()).await.into()
}

async fn graphiql() -> impl IntoResponse {
    Html(
        GraphiQLSource::build()
            .endpoint("/graphql")
            .subscription_endpoint("/ws")
            .finish(),
    )
}

#[tokio::main]
async fn main() {
    let opcoes = SqliteConnectOptions::from_str("sqlite://pharus.db")
        .unwrap()
        .create_if_missing(true);

    let pool = SqlitePoolOptions::new()
        .connect_with(opcoes)
        .await
        .unwrap();

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS monitores (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            nome TEXT NOT NULL,
            url TEXT NOT NULL,
            intervalo_segundos INTEGER NOT NULL
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS checagens (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            monitor_id INTEGER NOT NULL,
            status_code INTEGER,
            tempo_ms INTEGER,
            sucesso INTEGER NOT NULL,
            criada_em TEXT NOT NULL,
            FOREIGN KEY (monitor_id) REFERENCES monitores(id)
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS incidentes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            monitor_id INTEGER NOT NULL,
            inicio TEXT NOT NULL,
            fim TEXT,
            FOREIGN KEY (monitor_id) REFERENCES monitores(id)
        )",
    )
    .execute(&pool)
    .await
    .unwrap();

    let (canal, _) = broadcast::channel::<EventoIncidente>(100);

    let pool_vigia = pool.clone();
    let canal_vigia = canal.clone();
    tokio::spawn(async move {
        loop {
            verificar_pendentes(&pool_vigia, &canal_vigia).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    let schema = Schema::build(Query, Mutation, Subscription)
        .data(pool)
        .data(canal)
        .finish();

    let app = Router::new()
        .route("/graphql", get(graphiql).post(graphql_handler))
        .route_service("/ws", GraphQLSubscription::new(schema.clone()))
        .with_state(schema);

    let listener = TcpListener::bind("127.0.0.1:8000").await.unwrap();
    println!("Pharus rodando em http://127.0.0.1:8000/graphql");
    axum::serve(listener, app).await.unwrap();
}