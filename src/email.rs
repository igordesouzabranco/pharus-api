//! Alertas por e-mail dos incidentes, enviados pela API HTTP do Resend.
//!
//! SMTP (lettre) não roda em Workers/wasm — o runtime só expõe `fetch` —
//! então o envio é um `POST https://api.resend.com/emails` com `worker::Fetch`.
//! A montagem do e-mail (assunto e corpo HTML) fica em funções puras, sem
//! `Env`/`Fetch`, para poder ser testada com `#[test]`.
//!
//! Configuração (ver README, seção "Alertas por e-mail"):
//! - `RESEND_API_KEY` — secret (wrangler secret put / .dev.vars). Sem ela, o
//!   envio é pulado sem erro.
//! - `ALERT_EMAIL`    — destinatário (var no wrangler.toml / .dev.vars).
//! - `ALERT_FROM`     — remetente (opcional; padrão `Pharus <onboarding@resend.dev>`).

use worker::{
    console_error, console_log, wasm_bindgen, Env, Fetch, Method, Request, RequestInit,
};

/// Um alerta a ser enviado. Só carrega dados puros (referências), nada de `Env`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alerta<'a> {
    /// Incidente aberto — o site caiu.
    Caiu {
        nome: &'a str,
        url: &'a str,
        horario: &'a str,
    },
    /// Incidente fechado — o site voltou. `duracao` é a queda já formatada
    /// (ex.: `"5min 12s"`); `None` se não deu para calcular.
    Voltou {
        nome: &'a str,
        url: &'a str,
        horario: &'a str,
        duracao: Option<&'a str>,
    },
}

impl<'a> Alerta<'a> {
    /// Assunto do e-mail (puro).
    pub fn assunto(&self) -> String {
        match self {
            Alerta::Caiu { nome, .. } => assunto_caiu(nome),
            Alerta::Voltou { nome, .. } => assunto_voltou(nome),
        }
    }

    /// Corpo HTML do e-mail (puro).
    pub fn corpo(&self) -> String {
        match self {
            Alerta::Caiu { nome, url, horario } => corpo_caiu(nome, url, horario),
            Alerta::Voltou {
                nome,
                url,
                horario,
                duracao,
            } => corpo_voltou(nome, url, horario, *duracao),
        }
    }
}

// ---------------------------------------------------------------------------
// Montagem do e-mail — funções puras (sem Env/Fetch), testáveis com #[test]
// ---------------------------------------------------------------------------

/// Assunto ao abrir o incidente: "🔴 {nome} caiu".
pub fn assunto_caiu(nome: &str) -> String {
    format!("🔴 {nome} caiu")
}

/// Assunto ao fechar o incidente: "🟢 {nome} voltou".
pub fn assunto_voltou(nome: &str) -> String {
    format!("🟢 {nome} voltou")
}

/// Corpo HTML do alerta de queda: nome, URL e horário.
pub fn corpo_caiu(nome: &str, url: &str, horario: &str) -> String {
    let frase = format!(
        "O monitor <strong>{}</strong> detectou uma queda.",
        escapar(nome)
    );
    corpo_comum(&frase, url, horario, None)
}

/// Corpo HTML do alerta de volta: nome, URL, horário e (se existir) a duração
/// da queda.
pub fn corpo_voltou(nome: &str, url: &str, horario: &str, duracao: Option<&str>) -> String {
    let frase = format!(
        "O monitor <strong>{}</strong> voltou a responder.",
        escapar(nome)
    );
    corpo_comum(&frase, url, horario, duracao)
}

/// Bloco comum dos dois corpos. `frase` já vem escapada (é HTML montado por
/// `corpo_caiu`/`corpo_voltou`); URL, horário e duração são escapados aqui.
fn corpo_comum(frase: &str, url: &str, horario: &str, duracao: Option<&str>) -> String {
    let url_e = escapar(url);
    let mut html = format!(
        "<p>{frase}</p>\n<ul>\n<li><strong>URL:</strong> <a href=\"{url_e}\">{url_e}</a></li>\n<li><strong>Horário (UTC):</strong> {horario}</li>",
        horario = escapar(horario),
    );
    if let Some(d) = duracao {
        html.push_str(&format!(
            "\n<li><strong>Duração da queda:</strong> {}</li>",
            escapar(d)
        ));
    }
    html.push_str("\n</ul>\n<p>Alerta automático do Pharus.</p>");
    html
}

/// Escapa caracteres especiais de HTML — nome, URL, horário e login vêm do
/// usuário (usado também em `auth::pagina_token`).
pub(crate) fn escapar(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Formata uma duração em segundos: `"45s"`, `"5min 12s"`, `"2h 4min"`.
/// Negativos (relógio fora de ordem) viram `"0s"`.
pub fn formatar_duracao(segundos: i64) -> String {
    let s = segundos.max(0);
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}h {m}min")
    } else if m > 0 {
        format!("{m}min {sec}s")
    } else {
        format!("{sec}s")
    }
}

/// Calcula a duração entre dois horários no formato do D1 (`datetime('now')`,
/// ex.: `"2026-12-11 00:54:48"`, UTC). Devolve `None` se algum não parsear.
pub fn duracao_entre(inicio: &str, fim: &str) -> Option<String> {
    let fmt = "%Y-%m-%d %H:%M:%S";
    let a = chrono::NaiveDateTime::parse_from_str(inicio, fmt).ok()?;
    let b = chrono::NaiveDateTime::parse_from_str(fim, fmt).ok()?;
    Some(formatar_duracao((b - a).num_seconds()))
}

// ---------------------------------------------------------------------------
// Envio — API HTTP do Resend
// ---------------------------------------------------------------------------

/// Envia o alerta por e-mail. **Nunca propaga erro**: falha de rede, chave
/// inválida ou recusa 4xx/5xx são registradas com `console_error!` e o vigia
/// segue em frente.
///
/// Destinatário: o e-mail do **dono do monitor** (`dono_email`, vindo do JOIN
/// com `usuarios`); se o monitor não tem dono (dono_id NULL — monitores
/// antigos), cai no `ALERT_EMAIL` (fallback). Se nenhum dos dois estiver
/// configurado, o envio é pulado com apenas um `console_log!`.
pub async fn enviar(env: &Env, alerta: Alerta<'_>, dono_email: Option<&str>) {
    let chave = match env.var("RESEND_API_KEY") {
        Ok(v) if !v.to_string().trim().is_empty() => v.to_string(),
        _ => {
            console_log!("Alerta por e-mail pulado: RESEND_API_KEY não configurada");
            return;
        }
    };
    let para = match dono_email {
        Some(e) if !e.trim().is_empty() => e.to_string(),
        _ => match env.var("ALERT_EMAIL") {
            Ok(v) if !v.to_string().trim().is_empty() => v.to_string(),
            _ => {
                console_log!("Alerta por e-mail pulado: ALERT_EMAIL não definido");
                return;
            }
        },
    };
    // Remetente opcional: sem ALERT_FROM, usa o remetente de teste do Resend
    // (com ele o Resend só entrega no e-mail dono da conta).
    let de = env
        .var("ALERT_FROM")
        .ok()
        .map(|v| v.to_string())
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "Pharus <onboarding@resend.dev>".to_string());

    let assunto = alerta.assunto();
    let corpo = alerta.corpo();

    match postar(&chave, &de, &para, &assunto, &corpo).await {
        Ok((status, _)) if (200..300).contains(&status) => {
            console_log!("Alerta por e-mail enviado (HTTP {}): {}", status, assunto);
        }
        Ok((status, detalhe)) => {
            // Chave inválida (401), remetente não verificado (403/422)...
            console_error!("Resend recusou o alerta (HTTP {}): {}", status, detalhe);
        }
        // Falha de rede/DNS/timeout do próprio fetch.
        Err(e) => console_error!("Falha ao enviar alerta por e-mail: {}", e),
    }
}

/// POST para a API do Resend. Devolve o status HTTP e o corpo da resposta
/// (útil para registrar o motivo de uma recusa 4xx/5xx).
async fn postar(
    chave: &str,
    de: &str,
    para: &str,
    assunto: &str,
    html: &str,
) -> worker::Result<(u16, String)> {
    let corpo = serde_json::json!({
        "from": de,
        "to": [para],
        "subject": assunto,
        "html": html,
    });
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(wasm_bindgen::JsValue::from_str(&corpo.to_string())));
    let mut req = Request::new_with_init("https://api.resend.com/emails", &init)?;
    req.headers_mut()?.set("content-type", "application/json")?;
    req.headers_mut()?
        .set("authorization", &format!("Bearer {chave}"))?;
    let mut resp = Fetch::Request(req).send().await?;
    let status = resp.status_code();
    let detalhe = resp.text().await.unwrap_or_default();
    Ok((status, detalhe))
}

// ---------------------------------------------------------------------------
// Testes das funções puras — `cargo test` (não dependem de Env/Fetch)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assunto_caiu_e_voltou() {
        assert_eq!(assunto_caiu("Meu site"), "🔴 Meu site caiu");
        assert_eq!(assunto_voltou("Meu site"), "🟢 Meu site voltou");
    }

    #[test]
    fn corpo_caiu_tem_nome_url_horario_sem_duracao() {
        let corpo = corpo_caiu("Meu site", "https://exemplo.com", "2026-12-11 00:54:48");
        assert!(corpo.contains("Meu site"));
        assert!(corpo.contains("https://exemplo.com"));
        assert!(corpo.contains("2026-12-11 00:54:48"));
        assert!(!corpo.contains("Duração da queda"));
    }

    #[test]
    fn corpo_voltou_inclui_duracao_quando_existe() {
        let corpo = corpo_voltou(
            "Meu site",
            "https://exemplo.com",
            "2026-12-11 01:00:00",
            Some("5min 12s"),
        );
        assert!(corpo.contains("Meu site"));
        assert!(corpo.contains("2026-12-11 01:00:00"));
        assert!(corpo.contains("Duração da queda"));
        assert!(corpo.contains("5min 12s"));
    }

    #[test]
    fn corpo_voltou_sem_duracao_omite_a_linha() {
        let corpo = corpo_voltou("Meu site", "https://exemplo.com", "agora", None);
        assert!(!corpo.contains("Duração da queda"));
    }

    #[test]
    fn duracao_e_formatada() {
        assert_eq!(formatar_duracao(45), "45s");
        assert_eq!(formatar_duracao(312), "5min 12s");
        assert_eq!(formatar_duracao(7440), "2h 4min");
        assert_eq!(formatar_duracao(-5), "0s");
    }

    #[test]
    fn duracao_entre_dois_horarios_do_d1() {
        assert_eq!(
            duracao_entre("2026-12-11 00:54:48", "2026-12-11 01:00:00").as_deref(),
            Some("5min 12s")
        );
        // Horário fora do formato datetime('now') não calcula.
        assert_eq!(duracao_entre("lixo", "2026-12-11 01:00:00"), None);
    }

    #[test]
    fn html_escapado_contra_injecao() {
        let corpo = corpo_caiu("<script>", "https://x.com/?a=1&b=2", "\"agora\"");
        assert!(corpo.contains("&lt;script&gt;"));
        assert!(corpo.contains("?a=1&amp;b=2"));
        assert!(!corpo.contains("<script>"));
    }
}
