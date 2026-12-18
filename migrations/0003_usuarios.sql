-- Autenticação GitHub OAuth: cada monitor ganha um dono (Passo 8).
-- Monitores antigos ficam com dono_id NULL — para eles o alerta de incidente
-- continua sendo enviado para o ALERT_EMAIL (fallback documentado no README).

CREATE TABLE IF NOT EXISTS usuarios (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    -- id numérico do GitHub armazenado como texto (sem risco de precisão de número)
    github_id TEXT NOT NULL UNIQUE,
    login TEXT NOT NULL,
    email TEXT NOT NULL,
    criado_em TEXT NOT NULL
);

-- Dono do monitor. NULL = monitor antigo sem dono.
-- (ADD COLUMN com REFERENCES só é aceito pelo SQLite se o default for NULL — é o caso.)
ALTER TABLE monitores ADD COLUMN dono_id INTEGER REFERENCES usuarios(id);

-- Monitores do usuário logado: WHERE dono_id = ? sem full scan
-- (o alerta de rows_read do D1 pedia índice aqui).
CREATE INDEX IF NOT EXISTS idx_monitores_dono
    ON monitores (dono_id);
