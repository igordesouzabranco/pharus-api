//! JWT (HS256) da sessão do Pharus — emitido no callback do GitHub OAuth e
//! validado em cada request GraphQL e no Durable Object da subscription.
//!
//! As funções de assinar/verificar são **puras**: recebem o secret e o tempo
//! (`agora`) como parâmetro, não tocam em `Env`/`Fetch` nem no relógio — dá
//! para testá-las com `#[test]`. A única exceção é `agora_segundos`, que lê o
//! relógio do runtime (js_sys) e é só um atalho para os chamadores.
//!
//! Segredos: o secret é o binding `JWT_SECRET` (wrangler secret put / .dev.vars).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
// js_sys não é dependência direta: vem do re-export do crate worker.
use worker::js_sys;

/// Claims do token: sub (usuarios.id), email, iat e exp (7 dias).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    pub sub: i32,
    pub email: String,
    pub iat: i64,
    pub exp: i64,
}

/// Motivo de uma recusa — nunca contém o token em si (seguro de logar).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroToken {
    FormatoInvalido,
    AlgoritmoNaoSuportado,
    AssinaturaInvalida,
    ClaimsInvalidos,
    Expirado,
}

impl std::fmt::Display for ErroToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let texto = match self {
            ErroToken::FormatoInvalido => "token com formato inválido",
            ErroToken::AlgoritmoNaoSuportado => "algoritmo do token não é HS256",
            ErroToken::AssinaturaInvalida => "assinatura do token não confere",
            ErroToken::ClaimsInvalidos => "claims do token inválidas",
            ErroToken::Expirado => "token expirado",
        };
        write!(f, "{texto}")
    }
}

const DURACAO_SEGUNDOS: i64 = 7 * 24 * 3600;

/// Duração padrão da sessão (7 dias), em segundos.
pub fn duracao_sessao() -> i64 {
    DURACAO_SEGUNDOS
}

/// Monta um token `header.payload.assinatura` (HS256, base64url sem padding).
pub fn assinar_token(segredo: &str, sub: i32, email: &str, iat: i64, exp: i64) -> String {
    let header = r#"{"alg":"HS256","typ":"JWT"}"#;
    let payload = serde_json::json!({ "sub": sub, "email": email, "iat": iat, "exp": exp })
        .to_string();
    let parte1 = URL_SAFE_NO_PAD.encode(header.as_bytes());
    let parte2 = URL_SAFE_NO_PAD.encode(payload.as_bytes());
    let assinatura = assinar(segredo, &format!("{parte1}.{parte2}"));
    format!("{parte1}.{parte2}.{assinatura}")
}

/// Valida um token: formato, algoritmo HS256, assinatura (comparação em tempo
/// constante) e expiração. O tempo vem do chamador (`agora`) para ser testável.
pub fn verificar_token(
    segredo: &str,
    token: &str,
    agora: i64,
) -> Result<Claims, ErroToken> {
    let partes: Vec<&str> = token.split('.').collect();
    if partes.len() != 3 {
        return Err(ErroToken::FormatoInvalido);
    }
    let (h, p, s) = (partes[0], partes[1], partes[2]);

    // Header precisa declarar exatamente HS256 (recusa "none" e afins).
    let header_bytes = URL_SAFE_NO_PAD
        .decode(h)
        .map_err(|_| ErroToken::FormatoInvalido)?;
    let header: serde_json::Value =
        serde_json::from_slice(&header_bytes).map_err(|_| ErroToken::FormatoInvalido)?;
    if header.get("alg").and_then(|a| a.as_str()) != Some("HS256") {
        return Err(ErroToken::AlgoritmoNaoSuportado);
    }

    // Assinatura sobre "header.payload", comparada em tempo constante.
    let esperado = assinar(segredo, &format!("{h}.{p}"));
    let recebido = URL_SAFE_NO_PAD
        .decode(s)
        .map_err(|_| ErroToken::FormatoInvalido)?;
    let esperado_bytes = URL_SAFE_NO_PAD
        .decode(esperado)
        .map_err(|_| ErroToken::FormatoInvalido)?;
    if !comparar_em_tempo_constante(&esperado_bytes, &recebido) {
        return Err(ErroToken::AssinaturaInvalida);
    }

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(p)
        .map_err(|_| ErroToken::FormatoInvalido)?;
    let claims: Claims =
        serde_json::from_slice(&payload_bytes).map_err(|_| ErroToken::ClaimsInvalidos)?;

    if claims.exp <= agora {
        return Err(ErroToken::Expirado);
    }
    Ok(claims)
}

/// HMAC-SHA256 em base64url (sem padding).
fn assinar(segredo: &str, dados: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(segredo.as_bytes())
        .expect("HMAC-SHA256 aceita chave de qualquer tamanho");
    mac.update(dados.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Comparação de bytes em tempo constante (não vaza informação pelo tempo).
pub fn comparar_em_tempo_constante(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Relógio do runtime em segundos (js_sys — seguro no wasm).
pub fn agora_segundos() -> i64 {
    (js_sys::Date::now() / 1000.0) as i64
}

// ---------------------------------------------------------------------------
// Testes — `cargo test`
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SEGREDO: &str = "segredo-de-teste";

    #[test]
    fn roundtrip_assinar_verificar() {
        let token = assinar_token(SEGREDO, 7, "dono@example.com", 1_000, 2_000);
        let claims = verificar_token(SEGREDO, &token, 1_500).expect("token válido");
        assert_eq!(claims.sub, 7);
        assert_eq!(claims.email, "dono@example.com");
        assert_eq!(claims.iat, 1_000);
        assert_eq!(claims.exp, 2_000);
    }

    #[test]
    fn rejeita_token_expirado() {
        let token = assinar_token(SEGREDO, 7, "dono@example.com", 1_000, 2_000);
        // exp é inclusivo: no próprio instante do exp já expirou.
        assert_eq!(
            verificar_token(SEGREDO, &token, 2_000),
            Err(ErroToken::Expirado)
        );
        assert_eq!(
            verificar_token(SEGREDO, &token, 2_001),
            Err(ErroToken::Expirado)
        );
    }

    #[test]
    fn rejeita_assinatura_adulterada() {
        let token = assinar_token(SEGREDO, 7, "dono@example.com", 1_000, 9_000);
        let partes: Vec<String> = token.split('.').map(|s| s.to_string()).collect();
        // Troca o sub no payload sem re-assinar.
        let payload_ruim = URL_SAFE_NO_PAD.encode(
            r#"{"sub":999,"email":"dono@example.com","iat":1000,"exp":9000}"#,
        );
        let adulterado = format!("{}.{}.{}", partes[0], payload_ruim, partes[2]);
        assert_eq!(
            verificar_token(SEGREDO, &adulterado, 1_500),
            Err(ErroToken::AssinaturaInvalida)
        );
    }

    #[test]
    fn rejeita_secret_diferente() {
        let token = assinar_token(SEGREDO, 7, "dono@example.com", 1_000, 9_000);
        assert_eq!(
            verificar_token("outro-secret", &token, 1_500),
            Err(ErroToken::AssinaturaInvalida)
        );
    }

    #[test]
    fn rejeita_algoritmo_diferente_de_hs256() {
        // Header "none" com payload e assinatura vazios.
        let h = URL_SAFE_NO_PAD.encode(r#"{"alg":"none","typ":"JWT"}"#);
        let p = URL_SAFE_NO_PAD.encode(r#"{"sub":1,"email":"a@b.c","iat":1,"exp":9999}"#);
        let token = format!("{h}.{p}.");
        assert_eq!(
            verificar_token(SEGREDO, &token, 1_500),
            Err(ErroToken::AlgoritmoNaoSuportado)
        );
    }

    #[test]
    fn rejeita_formato_invalido() {
        assert_eq!(
            verificar_token(SEGREDO, "so-uma-parte", 1_500),
            Err(ErroToken::FormatoInvalido)
        );
        assert_eq!(
            verificar_token(SEGREDO, "a.b", 1_500),
            Err(ErroToken::FormatoInvalido)
        );
        assert_eq!(
            verificar_token(SEGREDO, "", 1_500),
            Err(ErroToken::FormatoInvalido)
        );
    }

    #[test]
    fn comparar_em_tempo_constante_funciona() {
        assert!(comparar_em_tempo_constante(b"abc", b"abc"));
        assert!(!comparar_em_tempo_constante(b"abc", b"abd"));
        assert!(!comparar_em_tempo_constante(b"abc", b"ab"));
        assert!(comparar_em_tempo_constante(b"", b""));
    }
}
