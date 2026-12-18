//! Rotas de autenticação GitHub OAuth (fora do /graphql).
//!
//! - `GET /auth/github` — gera um `state` aleatório, guarda em cookie
//!   (HttpOnly, Secure, SameSite=Lax, 10 min) e redireciona para o GitHub.
//! - `GET /auth/github/callback` — valida o `state` contra o cookie, troca o
//!   `code` pelo access token, busca o usuário e o e-mail principal
//!   verificado, faz upsert em `usuarios`, emite o JWT e devolve uma página
//!   HTML com o token e instruções de uso.
//!
//! O access token do GitHub é usado só em memória e descartado — nunca é
//! gravado em banco, logado ou devolvido. O `code` também nunca é logado.

use worker::d1::D1Type;
// js_sys/wasm_bindgen/web_sys vêm re-exportados pelo worker (não são deps
// diretas); JsCast é o trait que dá dyn_into nos tipos wasm.
use worker::wasm_bindgen::JsCast;
use worker::{
    Env, Fetch, Method, Request, RequestInit, Response, ResponseBuilder, js_sys, wasm_bindgen,
    web_sys,
};

use crate::email::escapar;
use crate::jwt;

const COOKIE_STATE: &str = "pharus_oauth_state";
/// Validade do `state` (e do cookie) — 10 minutos.
const DURACAO_STATE: u64 = 600;

// ---------------------------------------------------------------------------
// GET /auth/github
// ---------------------------------------------------------------------------

/// Gera o `state`, seta o cookie e redireciona para a página de login do GitHub.
pub fn iniciar(req: &Request, env: &Env) -> worker::Result<Response> {
    let client_id = match env.var("GITHUB_CLIENT_ID") {
        Ok(v) if !v.to_string().trim().is_empty() => v.to_string(),
        _ => {
            return pagina_erro(
                500,
                "Configuração ausente",
                "GITHUB_CLIENT_ID não está configurada. Em desenvolvimento: preencha no .dev.vars. Em produção: npx wrangler secret put GITHUB_CLIENT_ID.",
            );
        }
    };

    let origem = req.url()?.origin().ascii_serialization();
    let redirect_uri = format!("{origem}/auth/github/callback");
    let state = estado_aleatorio();

    let mut qs = url::form_urlencoded::Serializer::new(String::new());
    qs.append_pair("client_id", &client_id);
    qs.append_pair("redirect_uri", &redirect_uri);
    qs.append_pair("scope", "read:user user:email");
    qs.append_pair("state", &state);
    let destino = format!("https://github.com/login/oauth/authorize?{}", qs.finish());

    // Montado à mão: `Response::redirect()` devolve headers imutáveis e não
    // aceita o Set-Cookie junto (TypeError: Can't modify immutable headers).
    Ok(ResponseBuilder::new()
        .with_status(302)
        .with_header("Location", &destino)?
        .with_header(
            "Set-Cookie",
            &format!("{COOKIE_STATE}={state}; Path=/auth/github; HttpOnly; Secure; SameSite=Lax; Max-Age={DURACAO_STATE}"),
        )?
        .empty())
}

// ---------------------------------------------------------------------------
// GET /auth/github/callback
// ---------------------------------------------------------------------------

/// Erro do fluxo de login com status/título prontos para a página.
struct ErroInterno {
    status: u16,
    titulo: String,
    detalhe: String,
}

impl ErroInterno {
    fn novo(status: u16, titulo: &str, detalhe: impl Into<String>) -> Self {
        Self {
            status,
            titulo: titulo.to_string(),
            detalhe: detalhe.into(),
        }
    }
}

impl From<worker::Error> for ErroInterno {
    fn from(e: worker::Error) -> Self {
        // worker::Error nunca contém o code nem o token (vêm de parse/D1/fetch).
        Self::novo(500, "Erro interno", e.to_string())
    }
}

type Fluxo<T> = Result<T, ErroInterno>;

/// Ponto de entrada da rota: devolve a página de sucesso ou a de erro.
pub async fn callback(req: &Request, env: &Env) -> worker::Result<Response> {
    match fluxo(req, env).await {
        Ok(html) => Response::from_html(&html),
        Err(erro) => pagina_erro(erro.status, &erro.titulo, &erro.detalhe),
    }
}

async fn fluxo(req: &Request, env: &Env) -> Fluxo<String> {
    let url = req.url()?;
    let state = parametro(&url, "state");
    let codigo = parametro(&url, "code");
    let erro_github = parametro(&url, "error");

    // 1) `state` precisa bater com o cookie (proteção CSRF) — lógica pura em
    //    `state_valido` (comparação em tempo constante), para testar sem
    //    request/Env.
    let cookie_state = req
        .headers()
        .get("Cookie")?
        .and_then(|cabecalho| extrair_cookie(&cabecalho, COOKIE_STATE));
    if !state_valido(state.as_deref(), cookie_state.as_deref()) {
        return Err(ErroInterno::novo(
            400,
            "Login recusado",
            "State inválido ou expirado (o cookie vale 10 minutos). Refaça o login.",
        ));
    }

    // 2) usuário negou/errou no GitHub?
    if let Some(erro) = erro_github {
        return Err(ErroInterno::novo(
            400,
            "Login cancelado",
            format!("O GitHub devolveu o erro: {erro}."),
        ));
    }

    let codigo = codigo.ok_or_else(|| {
        ErroInterno::novo(
            400,
            "Código ausente",
            "O callback veio sem o parâmetro code.",
        )
    })?;

    // 3) secrets (o code/token NUNCA são logados)
    let client_id = var_obrigatoria(env, "GITHUB_CLIENT_ID")?;
    let client_secret = var_obrigatoria(env, "GITHUB_CLIENT_SECRET")?;
    let jwt_secret = var_obrigatoria(env, "JWT_SECRET")?;

    let origem = url.origin().ascii_serialization();
    let redirect_uri = format!("{origem}/auth/github/callback");

    // 4) troca do `code` pelo access token
    let mut corpo = url::form_urlencoded::Serializer::new(String::new());
    corpo.append_pair("client_id", &client_id);
    corpo.append_pair("client_secret", &client_secret);
    corpo.append_pair("code", &codigo);
    corpo.append_pair("redirect_uri", &redirect_uri);
    let corpo = corpo.finish();

    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(wasm_bindgen::JsValue::from_str(&corpo)));
    let mut pedido = Request::new_with_init("https://github.com/login/oauth/access_token", &init)?;
    pedido
        .headers_mut()?
        .set("content-type", "application/x-www-form-urlencoded")?;
    pedido.headers_mut()?.set("accept", "application/json")?;
    let mut resp = Fetch::Request(pedido).send().await?;
    let json: serde_json::Value = resp.json().await?;
    let token = json
        .get("access_token")
        .and_then(|t| t.as_str())
        .ok_or_else(|| {
            let motivo = json
                .get("error_description")
                .or_else(|| json.get("error"))
                .and_then(|v| v.as_str())
                .unwrap_or("resposta inesperada");
            ErroInterno::novo(
                502,
                "Falha ao entrar com GitHub",
                format!("GitHub recusou a troca do código: {motivo}."),
            )
        })?;
    // A partir daqui `token` é o access token do GitHub: só em memória.

    // 5) usuário + e-mails
    let usuario = github_get(token, "https://api.github.com/user").await?;
    let login = campo_texto(&usuario, "login").ok_or_else(|| {
        ErroInterno::novo(
            502,
            "Falha ao entrar com GitHub",
            "Resposta sem o campo login.",
        )
    })?;
    let github_id = usuario
        .get("id")
        .and_then(|i| i.as_i64())
        .map(|i| i.to_string())
        .ok_or_else(|| {
            ErroInterno::novo(
                502,
                "Falha ao entrar com GitHub",
                "Resposta sem o campo id.",
            )
        })?;

    let emails = github_get(token, "https://api.github.com/user/emails").await?;
    let email = escolher_email(&emails)
        .map(str::to_string)
        .ok_or_else(|| {
            ErroInterno::novo(
                400,
                "E-mail não encontrado",
                "Nenhum e-mail marcado como principal E verificado na sua conta do GitHub. Marque um em GitHub → Settings → Emails e refaça o login.",
            )
        })?;

    // 6) upsert em usuarios por github_id (1 escrita, sem leitura extra:
    //    o RETURNING já devolve o id)
    let db = env.d1("PHARUS")?;
    let id: i32 = db
        .prepare(
            "INSERT INTO usuarios (github_id, login, email, criado_em)
             VALUES (?, ?, ?, datetime('now'))
             ON CONFLICT(github_id) DO UPDATE SET login = excluded.login, email = excluded.email
             RETURNING id",
        )
        .bind_refs([
            &D1Type::Text(&github_id),
            &D1Type::Text(&login),
            &D1Type::Text(&email),
        ])?
        .first::<i32>(Some("id"))
        .await?
        .ok_or_else(|| {
            ErroInterno::novo(500, "Erro interno", "O D1 não devolveu o id do usuário.")
        })?;

    // 7) emite o JWT (7 dias) e devolve a página com o token
    let agora = jwt::agora_segundos();
    let token_jwt = jwt::assinar_token(
        &jwt_secret,
        id,
        &email,
        agora,
        agora + jwt::duracao_sessao(),
    );
    Ok(pagina_token(&login, &token_jwt, &origem))
}

// ---------------------------------------------------------------------------
// Auxiliares
// ---------------------------------------------------------------------------

/// `GET` autenticado na API do GitHub (User-Agent é obrigatório lá).
async fn github_get(token: &str, destino: &str) -> Fluxo<serde_json::Value> {
    let mut pedido = Request::new(destino, Method::Get)?;
    pedido
        .headers_mut()?
        .set("Authorization", &format!("Bearer {token}"))?;
    pedido.headers_mut()?.set("User-Agent", "Pharus")?;
    pedido
        .headers_mut()?
        .set("Accept", "application/vnd.github+json")?;
    let mut resp = Fetch::Request(pedido).send().await?;
    let status = resp.status_code();
    if !(200..300).contains(&status) {
        return Err(ErroInterno::novo(
            502,
            "Falha ao consultar o GitHub",
            format!("A API do GitHub respondeu HTTP {status}."),
        ));
    }
    Ok(resp.json().await?)
}

fn campo_texto(json: &serde_json::Value, campo: &str) -> Option<String> {
    json.get(campo)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn var_obrigatoria(env: &Env, nome: &str) -> Fluxo<String> {
    env.var(nome)
        .map(|v| v.to_string())
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            ErroInterno::novo(
                500,
                "Configuração ausente",
                format!(
                    "{nome} não está configurada. Em desenvolvimento: preencha no .dev.vars. Em produção: npx wrangler secret put {nome}."
                ),
            )
        })
}

fn parametro(url: &url::Url, nome: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == nome)
        .map(|(_, v)| v.into_owned())
}

fn extrair_cookie(cabecalho: &str, nome: &str) -> Option<String> {
    cabecalho
        .split(';')
        .filter_map(|parrafo| {
            let (k, v) = parrafo.trim().split_once('=')?;
            if k == nome { Some(v.to_string()) } else { None }
        })
        .next()
}

/// Confere se o `state` da query bate com o cookie (proteção CSRF) — função
/// pura, sem request/Env. Comparação em tempo constante; o valor do state não
/// é segredo, mas é de graça. Qualquer lado ausente = recusa.
fn state_valido(state: Option<&str>, cookie: Option<&str>) -> bool {
    match (state, cookie) {
        (Some(e), Some(c)) => jwt::comparar_em_tempo_constante(e.as_bytes(), c.as_bytes()),
        _ => false,
    }
}

/// Escolhe o e-mail da resposta de `GET /user/emails` do GitHub: o que é
/// **principal E verificado**. Função pura (sem Fetch) para testar com uma
/// resposta de exemplo. Sem esse par, `None` → a página de erro do fluxo.
fn escolher_email(resposta: &serde_json::Value) -> Option<&str> {
    resposta
        .as_array()?
        .iter()
        .find(|e| {
            e.get("primary").and_then(|p| p.as_bool()) == Some(true)
                && e.get("verified").and_then(|v| v.as_bool()) == Some(true)
        })?
        .get("email")?
        .as_str()
}

/// `state` aleatório: UUID v4 do Web Crypto (globalThis.crypto.randomUUID()),
/// que tem 122 bits de entropia — de sobra para proteger o CSRF por 10 min.
fn estado_aleatorio() -> String {
    let crypto = js_sys::Reflect::get(
        &js_sys::global(),
        &wasm_bindgen::JsValue::from_str("crypto"),
    )
    .ok()
    .and_then(|c| c.dyn_into::<web_sys::Crypto>().ok());
    if let Some(c) = crypto {
        let id = c.random_uuid();
        if !id.is_empty() {
            return id;
        }
    }
    // Reserva (não deve acontecer no Workers): mistura de relógio + aleatório.
    format!("{}-{}", js_sys::Date::now(), js_sys::Math::random())
}

// ---------------------------------------------------------------------------
// Páginas HTML
// ---------------------------------------------------------------------------

fn pagina_erro(status: u16, titulo: &str, detalhe: &str) -> worker::Result<Response> {
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Pharus — {titulo}</title>
<style>body{{font-family:system-ui,sans-serif;max-width:40rem;margin:3rem auto;padding:0 1rem;line-height:1.5}}code{{background:#f2f2f2;padding:.1rem .3rem;border-radius:.25rem}}</style>
</head><body>
<h1>{titulo}</h1>
<p>{detalhe}</p>
<p><a href="/">Voltar ao Pharus</a></p>
</body></html>"#,
        titulo = escapar(titulo),
        detalhe = escapar(detalhe),
    );
    Ok(Response::from_html(&html)?.with_status(status))
}

fn pagina_token(login: &str, token: &str, origem: &str) -> String {
    // Placeholders em vez de format! para não brigar com as chaves do CSS/JS.
    r#"<!DOCTYPE html>
<html lang="pt-BR"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Pharus — login concluído</title>
<style>
body{font-family:system-ui,sans-serif;max-width:44rem;margin:3rem auto;padding:0 1rem;line-height:1.5}
textarea{width:100%;font-family:ui-monospace,monospace;font-size:.85rem;padding:.6rem;border:1px solid #ccc;border-radius:.4rem;box-sizing:border-box}
button{padding:.5rem 1rem;border:0;border-radius:.4rem;background:#24292f;color:#fff;cursor:pointer;font-size:1rem}
code,pre{background:#f2f2f2;border-radius:.3rem}code{padding:.1rem .3rem}pre{padding:.8rem;overflow-x:auto}
#aviso{color:#1a7f37;font-weight:600}
</style>
</head><body>
<h1>&#9989; Login concluído</h1>
<p>Olá, <strong>__LOGIN__</strong>! Este é o seu token de sessão (expira em 7 dias):</p>
<textarea id="token" readonly rows="4">__TOKEN__</textarea>
<p><button onclick="copiar()">Copiar token</button> <span id="aviso"></span></p>
<h2>Como usar</h2>
<p>Envie o token no header <code>Authorization: Bearer &lt;token&gt;</code> de cada request ao endpoint GraphQL:</p>
<pre>curl -X POST __ORIGEM__/graphql \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer __TOKEN__" \
  -d "{\"query\":\"{ eu { id login email } }\"}"</pre>
<p>Com o token você vê só os monitores de quem autenticou e pode criá-los, atualizá-los e removê-los.</p>
<script>
async function copiar() {
  const t = document.getElementById('token');
  try { await navigator.clipboard.writeText(t.value); }
  catch (e) { t.select(); document.execCommand('copy'); }
  document.getElementById('aviso').textContent = 'copiado!';
}
</script>
</body></html>"#
        .replace("__LOGIN__", &escapar(login))
        .replace("__TOKEN__", &escapar(token))
        .replace("__ORIGEM__", &escapar(origem))
}

// ---------------------------------------------------------------------------
// Testes das funções puras — `cargo test` (sem request, Env nem Fetch)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // --- extrair_cookie ---

    #[test]
    fn cookie_presente_devolve_o_valor() {
        assert_eq!(
            extrair_cookie("pharus_oauth_state=abc123", COOKIE_STATE).as_deref(),
            Some("abc123")
        );
    }

    #[test]
    fn cookie_ausente_devolve_none() {
        assert_eq!(extrair_cookie("outro=valor", COOKIE_STATE), None);
        assert_eq!(extrair_cookie("", COOKIE_STATE), None);
    }

    #[test]
    fn cookie_em_lista_com_varios_pares_devolve_o_nosso() {
        let cabecalho = "a=1; pharus_oauth_state=xyz; b=2";
        assert_eq!(
            extrair_cookie(cabecalho, COOKIE_STATE).as_deref(),
            Some("xyz")
        );
    }

    #[test]
    fn cookie_com_valor_vazio_devolve_some_vazio() {
        // Valor vazio NÃO é ausência: o state do callback também seria vazio
        // e a comparação (ambos vazios) decidiria o caso.
        assert_eq!(
            extrair_cookie("pharus_oauth_state=", COOKIE_STATE).as_deref(),
            Some("")
        );
    }

    // --- state_valido ---

    #[test]
    fn state_igual_ao_cookie_e_valido() {
        assert!(state_valido(Some("abc-123"), Some("abc-123")));
    }

    #[test]
    fn state_diferente_do_cookie_e_invalido() {
        assert!(!state_valido(Some("abc-123"), Some("outro-valor")));
        // Mesmo comprimento, um byte diferente (a comparação é de bytes).
        assert!(!state_valido(Some("abc-123"), Some("abc-124")));
    }

    #[test]
    fn state_ausente_de_qualquer_lado_e_invalido() {
        assert!(!state_valido(None, Some("abc-123"))); // query sem state
        assert!(!state_valido(Some("abc-123"), None)); // cookie sem state
        assert!(!state_valido(None, None)); // os dois ausentes
    }

    // --- escolher_email (resposta de exemplo de GET /user/emails) ---

    /// Lista com um primary+verified, um secondary verified e um primary não
    /// verificado — a escolha tem que ser a primeira.
    fn emails_de_exemplo() -> serde_json::Value {
        serde_json::json!([
            {
                "email": "principal@exemplo.com",
                "primary": true,
                "verified": true,
                "visibility": "public"
            },
            {
                "email": "secundario@exemplo.com",
                "primary": false,
                "verified": true,
                "visibility": "private"
            },
            {
                "email": "antigo@exemplo.com",
                "primary": false,
                "verified": false,
                "visibility": "private"
            }
        ])
    }

    #[test]
    fn email_escolhe_o_primary_verificado() {
        assert_eq!(
            escolher_email(&emails_de_exemplo()),
            Some("principal@exemplo.com")
        );
    }

    #[test]
    fn email_primary_nao_verificado_devolve_none() {
        // Sem primary+verified no par, nem um secondary verificado serve
        // (regra do fluxo: precisa ser principal E verificado).
        let resposta = serde_json::json!([
            { "email": "antigo@exemplo.com", "primary": true, "verified": false },
            { "email": "secundario@exemplo.com", "primary": false, "verified": true }
        ]);
        assert_eq!(escolher_email(&resposta), None);
    }

    #[test]
    fn email_nenhum_verificado_devolve_none() {
        let resposta = serde_json::json!([
            { "email": "a@exemplo.com", "primary": true, "verified": false },
            { "email": "b@exemplo.com", "primary": false, "verified": false }
        ]);
        assert_eq!(escolher_email(&resposta), None);
    }

    #[test]
    fn email_lista_vazia_devolve_none() {
        assert_eq!(escolher_email(&serde_json::json!([])), None);
        // Nem é lista (ex.: objeto de erro da API) também não escolhe nada.
        assert_eq!(
            escolher_email(&serde_json::json!({ "message": "Not Found" })),
            None
        );
    }
}
