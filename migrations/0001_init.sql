-- Esquema do Pharus — idêntico ao CREATE TABLE do projeto original (src/main.rs).
-- As tabelas checagens e incidentes são usadas a partir dos passos 3 e 4.

CREATE TABLE IF NOT EXISTS monitores (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    nome TEXT NOT NULL,
    url TEXT NOT NULL,
    intervalo_segundos INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS checagens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    monitor_id INTEGER NOT NULL,
    status_code INTEGER,
    tempo_ms INTEGER,
    sucesso INTEGER NOT NULL,
    criada_em TEXT NOT NULL,
    FOREIGN KEY (monitor_id) REFERENCES monitores(id)
);

CREATE TABLE IF NOT EXISTS incidentes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    monitor_id INTEGER NOT NULL,
    inicio TEXT NOT NULL,
    fim TEXT,
    FOREIGN KEY (monitor_id) REFERENCES monitores(id)
);
