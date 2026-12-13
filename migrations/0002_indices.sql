-- Índices para reduzir leituras no D1.
-- Sem eles, o cron (verificar_pendentes, a cada minuto) e os resolvers fazem
-- full scan em checagens/incidentes.

-- Cron (NOT EXISTS por monitor_id + criada_em) e ultimasChecagens
-- (WHERE monitor_id = ? ORDER BY criada_em DESC, id DESC LIMIT ?).
CREATE INDEX IF NOT EXISTS idx_checagens_monitor_criada
    ON checagens (monitor_id, criada_em);

-- Retenção (DELETE ... WHERE criada_em < ...) sem varrer a tabela inteira.
CREATE INDEX IF NOT EXISTS idx_checagens_criada
    ON checagens (criada_em);

-- Resolver incidentes e fechamento do incidente aberto
-- (WHERE monitor_id = ? AND fim IS NULL).
CREATE INDEX IF NOT EXISTS idx_incidentes_monitor_fim
    ON incidentes (monitor_id, fim);
