use async_graphql::http::GraphiQLSource;
use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
use async_graphql_axum::{GraphQLRequest, GraphQLResponse};
use axum::{
    extract::State,
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
use tokio::net::TcpListener;

struct Query;

#[Object]
impl Query {
    async fn ola(&self) -> &str {
        "Pharus no ar!"
    }
}

type PharusSchema = Schema<Query, EmptyMutation, EmptySubscription>;

async fn graphql_handler(
    State(schema): State<PharusSchema>,
    req: GraphQLRequest,
) -> GraphQLResponse {
    schema.execute(req.into_inner()).await.into()
}

async fn graphiql() -> impl IntoResponse {
    Html(GraphiQLSource::build().endpoint("/graphql").finish())
}

#[tokio::main]
async fn main() {
    let schema = Schema::build(Query, EmptyMutation, EmptySubscription).finish();

    let app = Router::new()
        .route("/graphql", get(graphiql).post(graphql_handler))
        .with_state(schema);

    let listener = TcpListener::bind("127.0.0.1:8000").await.unwrap();
    println!("Pharus rodando em http://127.0.0.1:8000/graphql");
    axum::serve(listener, app).await.unwrap();
    println!("Hello, world!");
} 

