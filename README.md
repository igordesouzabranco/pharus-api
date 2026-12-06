![alt text](assets/img/Pharus.svg)

API GraphQL de monitoramento de uptime, escrita em **Rust**. Você cadastra sites e APIs, e o Pharus fica visitando cada um de tempos em tempos, registra o resultado, abre e fecha **incidentes** sozinho e avisa em **tempo real** quando um site cai ou volta.

O nome vem de *pharus*, "farol" em latim: algo que vigia de longe e avisa quando acontece alguma coisa.

## Funcionalidades

- Cadastro, atualização e remoção de **monitores** (nome, URL e intervalo de checagem).
- **Vigia em segundo plano**: checa cada monitor respeitando o intervalo configurado, sem precisar de nenhuma chamada.
- **Checagens** guardadas com código de resposta, tempo de resposta e sucesso ou falha.
- **Incidentes** automáticos: abre na primeira falha, ignora as falhas seguintes e fecha na primeira checagem bem-sucedida.
- **Subscription** via WebSocket que transmite os eventos de incidente ABERTO e FECHADO em tempo real.
- Consulta flexível: pedir o monitor já com as últimas checagens e os incidentes numa query só.
- Validação de entrada (URL com `http://` ou `https://`, nome obrigatório, intervalo mínimo de 5 segundos).
- Dados persistidos em SQLite, sem precisar instalar servidor de banco.

## Tecnologias

| Para quê | O que foi usado |
|---|---|
| Linguagem | Rust |
| Servidor web | Axum |
| GraphQL | async-graphql |
| Tarefas assíncronas | Tokio |
| Banco de dados | SQLite com sqlx |
| Requisições HTTP | reqwest |

## Como rodar

Pré-requisito: [Rust instalado](https://rustup.rs). No Windows, também são necessárias as ferramentas de compilação C++ do Visual Studio (Build Tools).

```bash
git clone https://github.com/igordesouzabranco/pharus-api.git
cd pharus-api
cargo run
```

Na primeira vez a compilação demora, porque todas as dependências são compiladas. O arquivo do banco (`pharus.db`) é criado automaticamente.

| Endereço | Para quê |
|---|---|
| `http://127.0.0.1:8000/graphql` | Playground (GraphiQL) e endpoint da API |
| `ws://127.0.0.1:8000/ws` | WebSocket das subscriptions |

## Exemplos

### Criar um monitor

```graphql
mutation {
  criarMonitor(nome: "Meu site", url: "https://exemplo.com", intervaloSegundos: 30) {
    id
    nome
  }
}
```

### Listar monitores com checagens e incidentes

```graphql
{
  monitores {
    nome
    url
    ultimasChecagens(limite: 5) {
      statusCode
      tempoMs
      sucesso
      criadaEm
    }
    incidentes {
      inicio
      fim
    }
  }
}
```

### Receber avisos em tempo real

```graphql
subscription {
  incidenteMudou {
    tipo
    monitorNome
    momento
  }
}
```

O campo `tipo` vem como `ABERTO` ou `FECHADO`.

### Outras operações

```graphql
mutation { checarAgora(monitorId: 1) { statusCode tempoMs sucesso } }
mutation { atualizarUrl(id: 1, url: "https://novo-endereco.com") { nome url } }
mutation { removerMonitor(id: 1) }
```

## Como funciona

```
Monitor ──< Checagem
Monitor ──< Incidente
```

1. Um monitor tem várias checagens e vários incidentes.
2. A cada 5 segundos o vigia procura monitores sem checagem recente (dentro do intervalo configurado) e visita a URL deles, com limite de 10 segundos de espera.
3. Cada visita vira uma checagem.
4. Se falhou e não há incidente aberto, abre um. Se funcionou e há um aberto, fecha.
5. Ao abrir ou fechar, o evento é transmitido por um canal interno (`broadcast`) para todos os clientes conectados na subscription.

Observações:

- Os horários são gravados em **UTC**.
- O intervalo configurado é um mínimo: como o vigia acorda a cada 5 segundos, a checagem pode acontecer até alguns segundos depois.

## Próximos passos

- [ ] Testes automatizados
- [ ] Docker
- [ ] Deploy
- [ ] Autenticação

## Autor

Igor de Souza Branco · [GitHub](https://github.com/igordesouzabranco) · [LinkedIn](https://linkedin.com/in/igor-de-souza-branco-b68630314)