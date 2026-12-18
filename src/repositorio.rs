//! Acesso a banco dos resolvers GraphQL — atrás de um trait, para que os
//! testes rodem com uma implementação em memória, **nunca** com D1 real.
//!
//! - Produção: o schema carrega `Arc<D1Repositorio>` (o mesmo SQL de antes,
//!   movido para cá) junto com o `Arc<D1Database>` cru (usado por
//!   `checarAgora`, `ultimasChecagens` e `incidentes`, que exigem Env/Fetch
//!   e ficam fora do alcance dos testes — se um teste os chamar, o
//!   `data_unchecked` panica de propósito).
//! - Testes (`#[cfg(test)]`): `Arc<MemoriaRepositorio>` — estado em
//!   `Mutex`, sem D1, sem rede.
//!
//! O trait usa `BoxFuture` (em vez de `async fn`) porque os resolvers
//! guardam `Arc<dyn Repositorio>` — `async fn` não é dyn-compatible.

use std::sync::Arc;

use async_graphql::{Error, Result};
use futures_util::future::BoxFuture;
use send_wrapper::SendWrapper;
use worker::d1::{D1Database, D1Type};

use crate::{Monitor, Usuario, gql};

/// O que os resolvers GraphQL precisam do banco. Mantido mínimo: só as
/// operações que `eu`, `monitores`, `criarMonitor`, `atualizarUrl` e
/// `removerMonitor` usam (os testes de GraphQL cobrem exatamente essas).
pub trait Repositorio: Send + Sync {
    /// Usuário por PK (`eu`). `None` = id não existe mais.
    fn usuario_por_id(&self, id: i32) -> BoxFuture<'_, Result<Option<Usuario>>>;

    /// Só os monitores de quem autenticou.
    fn monitores_do_dono(&self, dono_id: i32) -> BoxFuture<'_, Result<Vec<Monitor>>>;

    /// Insere e devolve a linha criada (RETURNING). Validações (nome, URL,
    /// intervalo) ficam no resolver, antes de chegar aqui.
    fn criar_monitor(
        &self,
        dono_id: i32,
        nome: &str,
        url: &str,
        intervalo_segundos: i32,
    ) -> BoxFuture<'_, Result<Monitor>>;

    /// Atualiza a URL **se** o monitor for do dono. `None` = não encontrado
    /// (id inexistente ou de outro usuário — o resolver vira o erro
    /// "Monitor não encontrado").
    fn atualizar_url(
        &self,
        id: i32,
        dono_id: i32,
        url: &str,
    ) -> BoxFuture<'_, Result<Option<Monitor>>>;

    /// Remove monitor + checagens + incidentes se for do dono.
    /// `false` = não era dele (ou não existe).
    fn remover_monitor(&self, id: i32, dono_id: i32) -> BoxFuture<'_, Result<bool>>;
}

// ---------------------------------------------------------------------------
// Produção — D1
// ---------------------------------------------------------------------------

/// Implementação de produção: o SQL idêntico ao que os resolvers escreviam
/// antes da abstração (mesmas mensagens de erro, mesmo `SendWrapper` para o
/// JsFuture do D1 ser compatível com o bound `Send` do async-graphql).
///
/// `D1Database` não tem `Clone` (é um handle wasm), por isso o `Arc`.
pub struct D1Repositorio(Arc<D1Database>);

impl D1Repositorio {
    pub fn novo(db: Arc<D1Database>) -> Self {
        Self(db)
    }
}

impl Repositorio for D1Repositorio {
    fn usuario_por_id(&self, id: i32) -> BoxFuture<'_, Result<Option<Usuario>>> {
        let db = self.0.clone();
        Box::pin(async move {
            let out = SendWrapper::new(async move {
                let stmt = db
                    .prepare("SELECT id, login, email FROM usuarios WHERE id = ?")
                    .bind_refs([&D1Type::Integer(id)])?;
                let res = stmt.all().await?;
                res.results::<Usuario>()
            })
            .await;
            Ok(gql(out)?.pop())
        })
    }

    fn monitores_do_dono(&self, dono_id: i32) -> BoxFuture<'_, Result<Vec<Monitor>>> {
        let db = self.0.clone();
        Box::pin(async move {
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
        })
    }

    fn criar_monitor(
        &self,
        dono_id: i32,
        nome: &str,
        url: &str,
        intervalo_segundos: i32,
    ) -> BoxFuture<'_, Result<Monitor>> {
        let db = self.0.clone();
        // Cópias ANTES do Box::pin: o futuro precisa ser dono dos dados —
        // um empréstimo (&str) não sobreviveria ao BoxFuture<'_> do trait.
        let nome = nome.to_string();
        let url = url.to_string();
        Box::pin(async move {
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
        })
    }

    fn atualizar_url(
        &self,
        id: i32,
        dono_id: i32,
        url: &str,
    ) -> BoxFuture<'_, Result<Option<Monitor>>> {
        let db = self.0.clone();
        let url = url.to_string();
        Box::pin(async move {
            let out = SendWrapper::new(async move {
                let stmt = db
                    .prepare(
                        "UPDATE monitores SET url = ? WHERE id = ? AND dono_id = ?
                         RETURNING id, nome, url, intervalo_segundos, dono_id",
                    )
                    .bind_refs([
                        &D1Type::Text(&url),
                        &D1Type::Integer(id),
                        &D1Type::Integer(dono_id),
                    ])?;
                let res = stmt.all().await?;
                res.results::<Monitor>()
            })
            .await;
            Ok(gql(out)?.pop())
        })
    }

    fn remover_monitor(&self, id: i32, dono_id: i32) -> BoxFuture<'_, Result<bool>> {
        let db = self.0.clone();
        Box::pin(async move {
            let out = SendWrapper::new(async move {
                // Pré-checagem de posse: sem ela, um DELETE em monitores não
                // afetado (id de outro usuário) deixaria os DELETEs de
                // checagens/incidentes do batch rodarem de graça. A checagem
                // é por índice.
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
                // transaction and commits them together") — substitui o
                // tx.begin() + commit do original. Não se escreve
                // BEGIN/COMMIT aqui: a própria Cloudflare rejeita controle
                // transacional dentro do batch.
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
        })
    }
}

// ---------------------------------------------------------------------------
// Testes — implementação em memória (só existe em #[cfg(test)])
// ---------------------------------------------------------------------------

#[cfg(test)]
use std::sync::Mutex;

/// Repositório em memória para os testes de GraphQL: nem D1, nem rede.
/// Os métodos resolvem de forma síncrona (nada pendura), então os futures
/// estão prontos na primeira poll — o `block_on` dos testes não trava.
#[cfg(test)]
pub struct MemoriaRepositorio {
    usuarios: Mutex<Vec<Usuario>>,
    monitores: Mutex<Vec<Monitor>>,
}

#[cfg(test)]
impl MemoriaRepositorio {
    pub fn novo() -> Self {
        Self {
            usuarios: Mutex::new(Vec::new()),
            monitores: Mutex::new(Vec::new()),
        }
    }

    /// Semeia um usuário (os testes criam 2 para o cenário de dono).
    pub fn inserir_usuario(&self, id: i32, login: &str, email: &str) {
        self.usuarios
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Usuario {
                id,
                login: login.to_string(),
                email: email.to_string(),
            });
    }

    /// Semeia um monitor já existente (cenário de dados pré-existentes).
    pub fn inserir_monitor(&self, id: i32, dono_id: i32, nome: &str, url: &str) {
        self.monitores
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Monitor {
                id,
                nome: nome.to_string(),
                url: url.to_string(),
                intervalo_segundos: 60,
                dono_id: Some(dono_id),
                dono_email: None,
            });
    }

    /// Quantidade de monitores de um dono (para conferir criação/remoção).
    pub fn total_de_monitores(&self, dono_id: i32) -> usize {
        self.monitores
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|m| m.dono_id == Some(dono_id))
            .count()
    }
}

#[cfg(test)]
impl Default for MemoriaRepositorio {
    fn default() -> Self {
        Self::novo()
    }
}

#[cfg(test)]
impl Repositorio for MemoriaRepositorio {
    fn usuario_por_id(&self, id: i32) -> BoxFuture<'_, Result<Option<Usuario>>> {
        let achado = self
            .usuarios
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|u| u.id == id)
            .cloned();
        Box::pin(std::future::ready(Ok(achado)))
    }

    fn monitores_do_dono(&self, dono_id: i32) -> BoxFuture<'_, Result<Vec<Monitor>>> {
        let lista = self
            .monitores
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|m| m.dono_id == Some(dono_id))
            .cloned()
            .collect();
        Box::pin(std::future::ready(Ok(lista)))
    }

    fn criar_monitor(
        &self,
        dono_id: i32,
        nome: &str,
        url: &str,
        intervalo_segundos: i32,
    ) -> BoxFuture<'_, Result<Monitor>> {
        let mut monitores = self.monitores.lock().unwrap_or_else(|e| e.into_inner());
        let id = monitores.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let monitor = Monitor {
            id,
            nome: nome.to_string(),
            url: url.to_string(),
            intervalo_segundos,
            dono_id: Some(dono_id),
            dono_email: None,
        };
        monitores.push(monitor.clone());
        Box::pin(std::future::ready(Ok(monitor)))
    }

    fn atualizar_url(
        &self,
        id: i32,
        dono_id: i32,
        url: &str,
    ) -> BoxFuture<'_, Result<Option<Monitor>>> {
        let achado = {
            let mut monitores = self.monitores.lock().unwrap_or_else(|e| e.into_inner());
            monitores
                .iter_mut()
                .find(|m| m.id == id && m.dono_id == Some(dono_id))
                .map(|m| {
                    m.url = url.to_string();
                    m.clone()
                })
        };
        Box::pin(std::future::ready(Ok(achado)))
    }

    fn remover_monitor(&self, id: i32, dono_id: i32) -> BoxFuture<'_, Result<bool>> {
        let mut monitores = self.monitores.lock().unwrap_or_else(|e| e.into_inner());
        let antes = monitores.len();
        // Mesma semântica do SQL: só remove se id E dono baterem.
        monitores.retain(|m| !(m.id == id && m.dono_id == Some(dono_id)));
        let removido = monitores.len() < antes;
        Box::pin(std::future::ready(Ok(removido)))
    }
}
