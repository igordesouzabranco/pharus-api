use worker::{Env, Fetch, Method, Request, RequestInit, console_error, console_log, wasm_bindgen};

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
// Envio — webhook (automação) ou API HTTP do Resend
// ---------------------------------------------------------------------------

/// Por onde o alerta sai.
enum Canal {
    /// URL do webhook da automação + segredo opcional (vai no campo `segredo` do JSON).
    Webhook {
        url: String,
        segredo: Option<String>,
    },
    /// Chave da API do Resend.
    Resend { chave: String },
}

/// Lê uma var/secret; vazia conta como ausente.
fn ler(env: &Env, nome: &str) -> Option<String> {
    env.var(nome)
        .ok()
        .map(|v| v.to_string())
        .filter(|v| !v.trim().is_empty())
}

/// Envia o alerta por e-mail. **Nunca propaga erro**: falha de rede, URL/chave
/// inválida ou recusa 4xx/5xx são registradas com `console_error!` e o vigia
/// segue em frente.
///
/// Destinatário: o e-mail do **dono do monitor** (`dono_email`, vindo do JOIN
/// com `usuarios`); se o monitor não tem dono (dono_id NULL — monitores
/// antigos), cai no `ALERT_EMAIL` (fallback). Se nenhum dos dois estiver
/// configurado, o envio é pulado com apenas um `console_log!`.
pub async fn enviar(env: &Env, alerta: Alerta<'_>, dono_email: Option<&str>) {
    let canal = if let Some(url) = ler(env, "MAKE_WEBHOOK_URL") {
        Canal::Webhook {
            url,
            segredo: ler(env, "WEBHOOK_SECRET"),
        }
    } else if let Some(chave) = ler(env, "RESEND_API_KEY") {
        Canal::Resend { chave }
    } else {
        console_log!(
            "Alerta por e-mail pulado: nem MAKE_WEBHOOK_URL nem RESEND_API_KEY configuradas"
        );
        return;
    };

    let para = match dono_email {
        Some(e) if !e.trim().is_empty() => e.to_string(),
        _ => match ler(env, "ALERT_EMAIL") {
            Some(v) => v,
            None => {
                console_log!("Alerta por e-mail pulado: ALERT_EMAIL não definido");
                return;
            }
        },
    };

    let assunto = alerta.assunto();
    let corpo = alerta.corpo();

    let resultado = match &canal {
        Canal::Webhook { url, segredo } => {
            postar_webhook(url, segredo.as_deref(), &para, &assunto, &corpo).await
        }
        Canal::Resend { chave } => {
            // Remetente opcional: sem ALERT_FROM, usa o remetente de teste do
            // Resend (com ele o Resend só entrega no e-mail dono da conta).
            let de = ler(env, "ALERT_FROM")
                .unwrap_or_else(|| "Pharus <onboarding@resend.dev>".to_string());
            postar_resend(chave, &de, &para, &assunto, &corpo).await
        }
    };

    match resultado {
        Ok((status, _)) if (200..300).contains(&status) => {
            console_log!("Alerta por e-mail enviado (HTTP {}): {}", status, assunto);
        }
        Ok((status, detalhe)) => {
            // Webhook desligado/removido (4xx), chave inválida (401),
            // remetente não verificado (403/422)...
            console_error!("Envio do alerta recusado (HTTP {}): {}", status, detalhe);
        }
        // Falha de rede/DNS/timeout do próprio fetch.
        Err(e) => console_error!("Falha ao enviar alerta por e-mail: {}", e),
    }
}

/// Corpo JSON do webhook (puro, testável): o que a automação recebe. O campo
/// `segredo` só entra se `WEBHOOK_SECRET` estiver configurado.
pub fn corpo_webhook(
    para: &str,
    assunto: &str,
    html: &str,
    segredo: Option<&str>,
) -> serde_json::Value {
    let mut corpo = serde_json::json!({
        "para": para,
        "assunto": assunto,
        "html": html,
    });
    if let Some(s) = segredo {
        corpo["segredo"] = serde_json::Value::String(s.to_string());
    }
    corpo
}

/// POST JSON genérico. Devolve o status HTTP e o corpo da resposta (útil para
/// registrar o motivo de uma recusa 4xx/5xx).
async fn postar_json(
    url: &str,
    cabecalhos: &[(&str, &str)],
    corpo: &serde_json::Value,
) -> worker::Result<(u16, String)> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(wasm_bindgen::JsValue::from_str(&corpo.to_string())));
    let mut req = Request::new_with_init(url, &init)?;
    req.headers_mut()?.set("content-type", "application/json")?;
    for (nome, valor) in cabecalhos {
        req.headers_mut()?.set(nome, valor)?;
    }
    let mut resp = Fetch::Request(req).send().await?;
    let status = resp.status_code();
    let detalhe = resp.text().await.unwrap_or_default();
    Ok((status, detalhe))
}

/// POST para o webhook da automação (Make). Se houver segredo, vai no campo
/// `segredo` do JSON para o cenário filtrar chamadas estranhas.
async fn postar_webhook(
    url: &str,
    segredo: Option<&str>,
    para: &str,
    assunto: &str,
    html: &str,
) -> worker::Result<(u16, String)> {
    let corpo = corpo_webhook(para, assunto, html, segredo);
    postar_json(url, &[], &corpo).await
}

/// POST para a API do Resend.
async fn postar_resend(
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
    let auth = format!("Bearer {chave}");
    postar_json(
        "https://api.resend.com/emails",
        &[("authorization", auth.as_str())],
        &corpo,
    )
    .await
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
    fn corpo_do_webhook_tem_os_campos_e_o_segredo_opcional() {
        let v = corpo_webhook("dono@example.com", "🔴 Meu site caiu", "<p>oi</p>", None);
        assert_eq!(v["para"], "dono@example.com");
        assert_eq!(v["assunto"], "🔴 Meu site caiu");
        assert_eq!(v["html"], "<p>oi</p>");
        assert!(v.get("segredo").is_none());

        let v = corpo_webhook("a@b.c", "x", "y", Some("abc123"));
        assert_eq!(v["segredo"], "abc123");
    }

    #[test]
    fn html_escapado_contra_injecao() {
        let corpo = corpo_caiu("<script>", "https://x.com/?a=1&b=2", "\"agora\"");
        assert!(corpo.contains("&lt;script&gt;"));
        assert!(corpo.contains("?a=1&amp;b=2"));
        assert!(!corpo.contains("<script>"));
    }
}
