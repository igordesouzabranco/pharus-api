pub const PAGINA_HTML: &str = r##"<!DOCTYPE html>
<html lang="pt-BR">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Pharus API — Monitoramento de Uptime em GraphQL</title>
  <meta name="description" content="API GraphQL de monitoramento de uptime em Rust e Cloudflare Workers: login com GitHub, monitores por dono, checagens, incidentes automáticos e avisos em tempo real por WebSocket.">
  <!-- Open Graph + Twitter Card: o LinkedIn usa estas tags para montar o card
       de pré-visualização do link (sem elas, ele falha com "não foi possível
       gerar uma pré-visualização"). A imagem mora no GitHub (repo público),
       porque og:image exige URL absoluta de PNG/JPG — não aceita SVG. -->
  <meta property="og:type" content="website">
  <meta property="og:site_name" content="Pharus API">
  <meta property="og:title" content="Pharus API — Monitoramento de Uptime em GraphQL">
  <meta property="og:description" content="API GraphQL de monitoramento de uptime em Rust e Cloudflare Workers: login com GitHub, monitores por dono, checagens, incidentes automáticos e avisos em tempo real por WebSocket.">
  <meta property="og:url" content="https://pharus.pharus-api.workers.dev/">
  <meta property="og:image" content="https://raw.githubusercontent.com/igordesouzabranco/pharus-api/master/assets/img/og-card.png">
  <meta property="og:image:width" content="1200">
  <meta property="og:image:height" content="630">
  <meta property="og:image:alt" content="Pharus API — Monitoramento de Uptime em GraphQL">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:title" content="Pharus API — Monitoramento de Uptime em GraphQL">
  <meta name="twitter:description" content="API GraphQL de monitoramento de uptime em Rust e Cloudflare Workers: login com GitHub, monitores por dono, checagens, incidentes automáticos e avisos em tempo real por WebSocket.">
  <meta name="twitter:image" content="https://raw.githubusercontent.com/igordesouzabranco/pharus-api/master/assets/img/og-card.png">
  <meta name="twitter:image:alt" content="Pharus API — Monitoramento de Uptime em GraphQL">
  <!-- favicon vazio: evita o 404 do GET /favicon.ico que todo navegador pede -->
  <link rel="icon" href="data:,">
  <style>
    :root {
      --bg: #0b0f14;
      --card: #131920;
      --border: #242d38;
      --text: #e8eef6;
      --muted: #93a1b3;
      --link: #ffab5e;
      --accent: #f38020;
      --accent-claro: #ffb057;
      --accent-fundo: #ff6a00;
      --ok: #3fb950;
      --err: #f85149;
      --warn: #d29922;
      --query: #58a6ff;
      --mutation: #3fb950;
      --subscription: #bc8cff;
    }
    * { box-sizing: border-box; }
    body {
      margin: 0; padding: 2rem 1rem 1rem; color: var(--text);
      /* base escura + brilho laranja no topo (o farol) + toque azul no canto */
      background:
        radial-gradient(900px 420px at 50% -140px, rgba(243, 128, 32, .20), transparent 65%),
        radial-gradient(700px 320px at 88% -60px, rgba(88, 166, 255, .10), transparent 60%),
        var(--bg);
      background-attachment: fixed;
      font-family: system-ui, -apple-system, "Segoe UI", sans-serif; line-height: 1.6;
    }
    main { max-width: 900px; margin: 0 auto; }
    .card {
      background: var(--card); border: 1px solid var(--border);
      border-radius: 14px; padding: 2rem; margin-bottom: 1.5rem;
      box-shadow: 0 8px 28px rgba(0, 0, 0, .25);
    }
    h1 {
      margin: 0; font-size: 2rem; letter-spacing: -.01em; line-height: 1.15;
      background: linear-gradient(95deg, #ffffff 5%, #ffd9b0 55%, var(--accent-claro));
      -webkit-background-clip: text; background-clip: text; color: transparent;
    }
    @supports not ((-webkit-background-clip: text) or (background-clip: text)) {
      h1 { color: var(--text); background: none; }
    }
    h2 {
      font-size: 1.15rem; margin: 0 0 .75rem; position: relative;
      padding: 0 0 .5rem .9rem; border-bottom: 1px solid var(--border);
    }
    h2::before {
      content: ''; position: absolute; left: 0; top: .12em; height: 1.1em; width: 4px;
      border-radius: 3px;
      background: linear-gradient(180deg, var(--accent-claro), var(--accent-fundo));
      box-shadow: 0 0 8px rgba(243, 128, 32, .5);
    }
    h3 { font-size: 1rem; margin: 1.4rem 0 .5rem; color: var(--accent-claro); }
    p { margin: .5rem 0; }
    a { color: var(--link); text-decoration: none; }
    a:hover { text-decoration: underline; }
    code, pre {
      font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
      background: #0b0f14; border: 1px solid var(--border); border-radius: 6px;
      font-size: .88em;
    }
    code { padding: 2px 6px; }
    pre {
      padding: .85rem 1rem; overflow-x: auto; margin: .5rem 0;
      border-left: 3px solid rgba(243, 128, 32, .55);
    }
    .sub { color: var(--muted); margin-top: .35rem; }
    .hero { position: relative; overflow: hidden;
      border-color: rgba(243, 128, 32, .35);
      background:
        linear-gradient(155deg, rgba(243, 128, 32, .14), rgba(19, 25, 32, .5) 45%),
        var(--card);
    }
    /* varredura do farol: cone girando devagar atrás do título */
    .hero::after {
      content: ''; position: absolute; top: -170px; right: -170px;
      width: 460px; height: 460px; pointer-events: none;
      background: conic-gradient(from 210deg, transparent 0 55%,
        rgba(243, 128, 32, .22) 68%, rgba(243, 128, 32, .04) 77%, transparent 86%);
      animation: varredura 16s linear infinite;
    }
    @keyframes varredura { to { transform: rotate(360deg); } }
    .hero-topo { display: flex; align-items: center; gap: 1rem; position: relative; z-index: 1; }
    .marca { width: 54px; height: 54px; flex: none; filter: drop-shadow(0 0 14px rgba(243, 128, 32, .55)); }
    .badges { display: flex; flex-wrap: wrap; gap: .5rem; margin-top: 1.1rem; position: relative; z-index: 1; }
    .badge {
      font-size: .78rem; padding: 3px 10px; border-radius: 999px;
      border: 1px solid var(--border); background: #0b0f14; color: var(--muted);
      display: inline-flex; align-items: center; gap: 6px;
    }
    a.badge:hover { border-color: var(--accent); color: var(--accent-claro); text-decoration: none; }
    .badge.laranja { color: var(--accent-claro); border-color: rgba(243, 128, 32, .45); background: rgba(243, 128, 32, .10); }
    .badge.roxo { color: var(--subscription); border-color: rgba(188, 140, 255, .4); background: rgba(188, 140, 255, .08); }
    .badge.verde { color: var(--ok); border-color: rgba(63, 185, 80, .4); background: rgba(63, 185, 80, .08); }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--muted); }
    .dot.on { background: var(--ok); box-shadow: 0 0 6px var(--ok); animation: pulso 2.2s ease-in-out infinite; }
    .dot.off { background: var(--err); box-shadow: 0 0 6px var(--err); }
    .dot.busy { background: var(--warn); }
    @keyframes pulso { 50% { box-shadow: 0 0 13px var(--ok); } }
    table { width: 100%; border-collapse: collapse; font-size: .9rem; margin: .5rem 0; }
    th, td { text-align: left; padding: .55rem .6rem; border-bottom: 1px solid var(--border); vertical-align: top; }
    th { color: var(--accent-claro); font-weight: 600; font-size: .78rem; text-transform: uppercase; letter-spacing: .05em; }
    thead th { border-bottom: 2px solid rgba(243, 128, 32, .45); }
    tbody tr { transition: background .12s; }
    tbody tr:hover { background: rgba(243, 128, 32, .05); }
    tr:last-child td { border-bottom: none; }
    .m {
      font-weight: 700; font-size: .75rem; letter-spacing: .03em;
      padding: 2px 8px; border-radius: 5px; border: 1px solid currentColor;
      display: inline-block;
    }
    .m.query { color: var(--query); background: rgba(88, 166, 255, .10); }
    .m.mutation { color: var(--mutation); background: rgba(63, 185, 80, .10); }
    .m.subscription { color: var(--subscription); background: rgba(188, 140, 255, .10); }
    .m.ok { color: var(--ok); background: rgba(63, 185, 80, .10); }
    .m.err { color: var(--err); background: rgba(248, 81, 73, .10); }
    .tag { font-size: .85rem; color: var(--muted); }
    .msg { font-size: .88rem; margin-top: .6rem; min-height: 1.2em; }
    .msg.ok { color: var(--ok); }
    .msg.err { color: var(--err); }
    .note { font-size: .85rem; color: var(--warn); }
    .passos { list-style: none; margin: .75rem 0 0; padding: 0; counter-reset: passo; }
    .passos li { position: relative; padding: .15rem 0 .55rem 2.4rem; counter-increment: passo; }
    .passos li::before {
      content: counter(passo);
      position: absolute; left: 0; top: .1rem;
      width: 1.7em; height: 1.7em; border-radius: 50%;
      display: grid; place-items: center;
      font-weight: 700; font-size: .85rem; color: #241202;
      background: linear-gradient(135deg, var(--accent-claro), var(--accent-fundo));
      box-shadow: 0 0 10px rgba(243, 128, 32, .35);
    }
    textarea, input[type="password"] {
      width: 100%; padding: .65rem .75rem; background: #0b0f14; color: var(--text);
      border: 1px solid var(--border); border-radius: 8px;
      font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
      font-size: .88rem; resize: vertical; line-height: 1.55;
    }
    input[type="password"] { margin-bottom: .75rem; }
    textarea:focus, input[type="password"]:focus {
      outline: none; border-color: var(--accent);
      box-shadow: 0 0 0 3px rgba(243, 128, 32, .18);
    }
    button {
      cursor: pointer; border: none; border-radius: 7px;
      padding: .6rem 1.15rem; font-weight: 700; font-size: .92rem; font-family: inherit;
      color: #241202; background: linear-gradient(135deg, var(--accent-claro), var(--accent-fundo));
      box-shadow: 0 4px 14px rgba(243, 128, 32, .28);
      transition: filter .12s, border-color .12s, color .12s;
    }
    button:hover { filter: brightness(1.08); }
    button.sec {
      background: #1b222b; color: var(--text); font-weight: 500;
      border: 1px solid var(--border); box-shadow: none;
    }
    button.sec:hover { border-color: rgba(243, 128, 32, .55); color: var(--accent-claro); filter: none; }
    button.mini { padding: .3rem .7rem; font-size: .8rem; }
    button:disabled { opacity: .45; cursor: not-allowed; filter: none; }
    .atalhos { display: flex; flex-wrap: wrap; gap: .45rem; margin: .6rem 0 1rem; }
    .atalhos button { display: inline-flex; align-items: center; gap: .45rem; }
    .resp-topo { display: flex; align-items: center; gap: .75rem; margin-top: 1rem; flex-wrap: wrap; }
    /* `pre` sem quebra de linha: linha longa rola na horizontal e a
       indentação NUNCA funde com a linha de baixo */
    #resp-corpo {
      max-height: 420px; overflow: auto; white-space: pre;
      border-left-color: rgba(88, 166, 255, .55);
    }
    .barra { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; margin: .75rem 0; }
    .log { list-style: none; margin: .75rem 0 0; padding: 0; max-height: 260px; overflow: auto; }
    .log li {
      display: flex; flex-wrap: wrap; align-items: center; gap: .6rem;
      padding: .45rem .6rem; border: 1px solid var(--border); border-radius: 7px;
      background: #0b0f14; margin-bottom: .4rem; font-size: .88rem;
      border-left: 3px solid rgba(243, 128, 32, .55);
    }
    .log .hora { color: var(--muted); font-family: ui-monospace, Consolas, monospace; font-size: .8rem; }
    .log .vazio { color: var(--muted); border-style: dashed; border-left-style: solid; justify-content: center; }
    footer { color: var(--muted); font-size: .85rem; text-align: center; padding-bottom: 1.5rem; }
    footer .autor { margin-top: .6rem; color: var(--accent-claro); }
    @media (max-width: 560px) {
      .card { padding: 1.25rem; }
      h1 { font-size: 1.6rem; }
      .hero-topo { align-items: flex-start; }
      .marca { width: 44px; height: 44px; }
    }
    @media (prefers-reduced-motion: reduce) {
      .hero::after, .dot.on { animation: none; }
    }
  </style>
</head>
<body>
<main>
  <section class="card hero">
    <div class="hero-topo">
      <!-- marca embutida: o arquivo assets/img/Pharus.svg tem 2 MB (export de
           ferramenta de design), então desenhamos um glifo leve aqui -->
      <svg class="marca" viewBox="0 0 64 64" role="img" aria-label="Pharus">
        <defs>
          <linearGradient id="mg" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stop-color="#ffb057"/>
            <stop offset="1" stop-color="#ff6a00"/>
          </linearGradient>
        </defs>
        <rect x="3" y="3" width="58" height="58" rx="15" fill="url(#mg)"/>
        <polyline points="11,34 21,34 25,23 31,43 36,29 41,34 53,34"
          fill="none" stroke="#2a1503" stroke-width="4.5"
          stroke-linecap="round" stroke-linejoin="round"/>
        <circle cx="53" cy="34" r="3.4" fill="#2a1503"/>
      </svg>
      <div>
        <h1>Pharus API</h1>
        <p class="sub">Monitoramento de <strong>uptime</strong> em GraphQL</p>
      </div>
    </div>
    <p class="sub" style="margin-top:.9rem">Você cadastra sites e APIs, o Pharus visita cada um de
      tempos em tempos, registra as <strong>checagens</strong>, abre e fecha
      <strong>incidentes</strong> sozinho e avisa em <strong>tempo real</strong> quando um site cai
      ou volta. Escrito em Rust, rodando no Cloudflare Workers (wasm), com D1 e Durable Objects.</p>
    <div class="badges">
      <span class="badge"><span class="dot busy" id="dot"></span><span id="status">verificando…</span></span>
      <a class="badge laranja" href="/auth/github" title="Entrar com GitHub e receber o token de acesso">Login com GitHub</a>
      <a class="badge" href="/graphql" title="Abrir o playground GraphiQL">GraphiQL</a>
      <span class="badge roxo">subscription via WebSocket</span>
      <span class="badge">Cron a cada 1 min</span>
      <span class="badge verde">MIT</span>
      <a class="badge" href="https://github.com/igordesouzabranco/pharus-api" target="_blank" rel="noopener">GitHub</a>
    </div>
  </section>

  <section class="card">
    <h2>Começar em 3 passos</h2>
    <ol class="passos">
      <li><strong>Entre com GitHub</strong> — abra <a href="/auth/github"><code>/auth/github</code></a>,
        faça o login e copie o <strong>token</strong> da página final (botão "Copiar token").
        A query pública <code>{ ola }</code> não precisa de token.</li>
      <li><strong>Faça uma <code>POST</code> em <code>/graphql</code></strong> com o token no header:
        <pre>POST /graphql
Content-Type: application/json
Authorization: Bearer SEU_TOKEN

{ "query": "{ eu { id login email } }" }</pre>
      </li>
      <li><strong>Use o <a href="#console">console</a> aqui embaixo</strong> (cole o token no campo),
        veja os <a href="#schema">campos do schema</a> ou acompanhe os avisos
        <a href="#ao-vivo">ao vivo</a>.</li>
    </ol>

    <p class="tag">Sem token, <code>monitores</code>, <code>eu</code> e todas as mutations respondem
      o erro <code>UNAUTHENTICATED</code>. O <a href="/graphql">GraphiQL</a> não envia o header
      <code>Authorization</code> — use-o para introspecção, <code>{ ola }</code> e o console acima.</p>

    <h3>Endpoints</h3>
    <table>
      <thead><tr><th>Método</th><th>Rota</th><th>O que faz</th></tr></thead>
      <tbody>
      <tr><td><span class="m query">GET</span></td><td><code>/</code></td><td>Esta página</td></tr>
      <tr><td><span class="m query">GET</span></td><td><code>/graphql</code></td><td>GraphiQL (playground)</td></tr>
      <tr><td><span class="m mutation">POST</span></td><td><code>/graphql</code></td><td>Executa a query, mutation ou subscription</td></tr>
      <tr><td><span class="m query">GET</span></td><td><code>/auth/github</code></td><td>Login GitHub OAuth — redireciona e devolve a página com o token</td></tr>
      <tr><td><span class="m query">GET</span></td><td><code>/auth/github/callback</code></td><td>Retorno do GitHub: valida o <code>state</code>, cria a sessão e emite o JWT</td></tr>
      <tr><td><span class="m subscription">WS</span></td><td><code>/ws</code></td><td>WebSocket <code>graphql-transport-ws</code> (avisos de incidente; token no <code>connection_init</code>)</td></tr>
      </tbody>
    </table>
  </section>

  <section class="card" id="console">
    <h2>Console de requisições</h2>
    <p class="tag">Faça consultas reais a esta API. Cole o token de <a href="/auth/github"><code>/auth/github</code></a>
      para autenticar (ele fica só nesta aba, no <code>sessionStorage</code>). Sem token, as
      <span class="m mutation">mutations</span> e as queries privadas respondem <code>UNAUTHENTICATED</code> —
      revise a query antes de enviar. O console aceita também
      <span class="m subscription">subscription</span>: como o POST não leva subscription, ao enviar ele
      abre um WebSocket em <code>/ws</code> (exige token no campo acima), empilha os eventos no painel e o
      botão vira <strong>Parar</strong>.</p>

    <form id="form-req">
      <label for="req-token" class="tag">Token (header Authorization)</label>
      <input type="password" id="req-token" placeholder="cole o token de /auth/github — vazio = sem login"
        autocomplete="off" spellcheck="false">
      <label for="req-query" class="tag">Query GraphQL</label>
      <textarea id="req-query" rows="9" spellcheck="false">{
  monitores {
    id
    nome
    url
    intervaloSegundos
  }
}</textarea>
      <div class="atalhos" id="atalhos"></div>
      <button type="submit" id="btn-enviar">Enviar</button>
    </form>

    <div class="resp-topo">
      <span class="m" id="resp-status">—</span>
      <span class="tag" id="resp-tempo"></span>
      <button type="button" class="sec mini" id="btn-copiar-resp" hidden>Copiar</button>
    </div>
    <div class="msg" id="msg"></div>
    <pre id="resp-corpo">A resposta aparece aqui.</pre>
  </section>

  <section class="card" id="ao-vivo">
    <h2>Avisos em tempo real</h2>
    <p class="tag">A subscription <code>incidenteMudou</code> transmite <code>ABERTO</code> e
      <code>FECHADO</code> pelo Durable Object "Eventos" — <strong>com token</strong>: ele vai no
      <code>connection_init</code> (use o campo do <a href="#console">console</a>) e você só recebe
      eventos dos <strong>seus</strong> monitores. Conecte e depois dispare uma falha
      (ex.: <code>checarAgora</code> numa URL ruim) para ver o evento chegar.</p>
    <div class="barra">
      <span class="badge"><span class="dot" id="ws-dot"></span><span id="ws-info">desconectado</span></span>
      <button type="button" class="sec mini" id="btn-ws">Conectar</button>
    </div>
    <ul class="log" id="ws-log">
      <li class="vazio">Nenhum evento ainda.</li>
    </ul>
    <p class="tag" style="margin-top:1rem">Query da subscription:</p>
    <pre>subscription {
  incidenteMudou {
    tipo
    monitorId
    monitorNome
    momento
  }
}</pre>
  </section>

  <section class="card" id="schema">
    <h2>Schema — Query</h2>
    <table>
      <thead><tr><th>Campo</th><th>Tipo</th><th>Descrição</th></tr></thead>
      <tbody>
      <tr>
        <td><code>ola</code></td><td><code>String!</code></td>
        <td>Ping público de saúde — responde sem token.</td>
      </tr>
      <tr>
        <td><code>eu</code></td><td><code>Usuario!</code></td>
        <td>Sessão atual (<code>id</code>, <code>login</code>, <code>email</code>). Exige login.</td>
      </tr>
      <tr>
        <td><code>monitores</code></td><td><code>[Monitor!]!</code></td>
        <td>Os monitores <strong>do usuário autenticado</strong> (cada monitor tem um dono).</td>
      </tr>
      </tbody>
    </table>

    <h3>Mutations</h3>
    <p class="tag">Todas exigem login e só agem em monitor <strong>próprio</strong> — id de outro
      usuário responde como se não existisse.</p>
    <table>
      <thead><tr><th>Mutation</th><th>Retorno</th><th>Descrição</th></tr></thead>
      <tbody>
      <tr>
        <td><code>criarMonitor(nome: String!, url: String!, intervaloSegundos: Int!)</code></td>
        <td><code>Monitor!</code></td>
        <td>Cria um monitor e você vira o dono dele. Nome vazio, intervalo &lt; 60 ou URL sem <code>http(s)://</code> → erro.</td>
      </tr>
      <tr>
        <td><code>checarAgora(monitorId: Int!)</code></td>
        <td><code>Checagem!</code></td>
        <td>Visita a URL na hora, grava a checagem e aplica as regras de incidente (timeout de 10 s).</td>
      </tr>
      <tr>
        <td><code>atualizarUrl(id: Int!, url: String!)</code></td>
        <td><code>Monitor!</code></td>
        <td>Troca a URL do monitor.</td>
      </tr>
      <tr>
        <td><code>removerMonitor(id: Int!)</code></td>
        <td><code>Boolean!</code></td>
        <td>Apaga o monitor com as checagens e incidentes dele (<code>true</code> se existia).</td>
      </tr>
      </tbody>
    </table>

    <h3>Types</h3>
    <table>
      <thead><tr><th>Type</th><th>Campos</th></tr></thead>
      <tbody>
      <tr>
        <td><code>Usuario</code></td>
        <td><code>id: Int!</code> · <code>login: String!</code> · <code>email: String!</code></td>
      </tr>
      <tr>
        <td><code>Monitor</code></td>
        <td><code>id: Int!</code> · <code>nome: String!</code> · <code>url: String!</code> ·
          <code>intervaloSegundos: Int!</code> ·
          <code>ultimasChecagens(limite: Int): [Checagem!]!</code> (padrão 5) ·
          <code>incidentes: [Incidente!]!</code></td>
      </tr>
      <tr>
        <td><code>Checagem</code></td>
        <td><code>id: Int!</code> · <code>monitorId: Int!</code> ·
          <code>statusCode: Int</code> (<code>null</code> = falha/timeout) ·
          <code>tempoMs: Int</code> · <code>sucesso: Boolean!</code> ·
          <code>criadaEm: String!</code> (UTC)</td>
      </tr>
      <tr>
        <td><code>Incidente</code></td>
        <td><code>id: Int!</code> · <code>monitorId: Int!</code> · <code>inicio: String!</code> ·
          <code>fim: String</code> (<code>null</code> = incidente aberto)</td>
      </tr>
      <tr>
        <td><code>EventoIncidente</code><br><span class="tag">(payload da subscription)</span></td>
        <td><code>tipo: String!</code> (<code>ABERTO</code> | <code>FECHADO</code>) ·
          <code>monitorId: Int!</code> · <code>monitorNome: String!</code> ·
          <code>momento: String!</code></td>
      </tr>
      </tbody>
    </table>

    <h3>Exemplos</h3>
    <p class="tag">Monitores com as últimas checagens e incidentes numa query só:</p>
    <pre>{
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
}</pre>
    <p class="tag">Criar um monitor:</p>
    <pre>mutation {
  criarMonitor(
    nome: "Meu site"
    url: "https://exemplo.com"
    intervaloSegundos: 60
  ) {
    id
    nome
  }
}</pre>
  </section>

  <section class="card" id="erros">
    <h2>Erros</h2>
    <p class="tag">O GraphQL responde sempre HTTP <code>200</code>; o erro vem no corpo:</p>
    <pre>{ "errors": [{ "message": "O intervalo mínimo é de 60 segundos" }] }</pre>
    <table>
      <thead><tr><th>Mensagem</th><th>Quando</th></tr></thead>
      <tbody>
      <tr><td><code>Não autenticado: faça login em /auth/github e envie o header Authorization: Bearer &lt;token&gt;</code></td>
        <td><code>eu</code>, <code>monitores</code> ou qualquer mutation sem token — vem com
          <code>extensions.code = "UNAUTHENTICATED"</code></td></tr>
      <tr><td><code>Não autenticado: envie o JWT no payload do connection_init</code></td>
        <td>subscription no <code>/ws</code> sem token (ou com token inválido)</td></tr>
      <tr><td><code>O nome não pode ficar vazio</code></td><td><code>criarMonitor</code> com nome em branco</td></tr>
      <tr><td><code>O intervalo mínimo é de 60 segundos</code></td><td><code>criarMonitor</code> com <code>intervaloSegundos</code> menor que 60</td></tr>
      <tr><td><code>URL inválida: use um endereço completo começando com http:// ou https://</code></td><td><code>criarMonitor</code> / <code>atualizarUrl</code> com URL fora do padrão</td></tr>
      <tr><td><code>Monitor não encontrado</code></td><td><code>checarAgora</code> / <code>atualizarUrl</code> / <code>removerMonitor</code> com id inexistente <strong>ou de outro usuário</strong></td></tr>
      <tr><td><code>Subscription não suportada (esperado incidenteMudou)</code></td><td>subscribe de outra query no <code>/ws</code></td></tr>
      </tbody>
    </table>
  </section>

  <footer>
    <p>
      <a href="https://github.com/igordesouzabranco/pharus-api">Código no GitHub</a> ·
      <a href="https://github.com/igordesouzabranco/pharus-api/blob/master/README.md">README</a> ·
      <a href="/graphql">GraphiQL</a>
    </p>
    <p>Hospedado no Cloudflare Workers — sem servidor dormindo. Os horários são gravados em UTC.</p>
    <p class="autor">Pharus · Igor de Souza Branco</p>
  </footer>
</main>

<script>
  (function () {
    'use strict';

    function pegar(id) { return document.getElementById(id); }

    function mostrarMensagem(caixa, classe, texto) {
      caixa.className = 'msg' + (classe ? ' ' + classe : '');
      caixa.textContent = texto;
    }

    // Endereço do WebSocket graphql-transport-ws — compartilhado entre o
    // console (subscriptions) e a seção "Avisos em tempo real".
    function wsEndereco() {
      var proto = location.protocol === 'https:' ? 'wss://' : 'ws://';
      return proto + location.host + '/ws';
    }

    // ---------- Selo de status: health check real via GraphQL ----------
    // `{ __typename }` é a query mais barata possível — só confirma que o
    // endpoint responde e que o schema está montado.
    var seloPonto = pegar('dot');
    var seloTexto = pegar('status');

    fetch('/graphql', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
      body: JSON.stringify({ query: '{ __typename }' })
    })
      .then(function (r) { return r.json(); })
      .then(function (d) {
        if (d && d.data && d.data.__typename === 'Query') {
          seloPonto.className = 'dot on';
          seloTexto.textContent = 'API online';
        } else {
          throw new Error('resposta inesperada');
        }
      })
      .catch(function () {
        seloPonto.className = 'dot off';
        seloTexto.textContent = 'API indisponível';
      });

    // ---------- Console ----------
    var campoQuery = pegar('req-query');
    var botaoEnviar = pegar('btn-enviar');
    var msg = pegar('msg');
    var campoToken = pegar('req-token');

    // Token: guardado só nesta aba (sessionStorage) — some ao fechar. Nada é
    // enviado a nenhum lugar além do próprio /graphql desta origem.
    try {
      campoToken.value = sessionStorage.getItem('pharus_token') || '';
      campoToken.addEventListener('change', function () {
        try { sessionStorage.setItem('pharus_token', campoToken.value.trim()); } catch (e) { /* sem storage */ }
      });
    } catch (e) { /* sem sessionStorage: o campo continua funcionando */ }

    // Atalhos: queries de leitura enviam na hora; mutations/subscription só
    // preenchem o campo (escrita altera o banco de demonstração — o usuário
    // revisa antes de clicar Enviar). Todas multi-linha, indentadas.
    var ATALHOS = [
      {
        rotulo: 'ola (pública)', tipo: 'query', enviar: true,
        query: '{\n  ola\n}'
      },
      {
        rotulo: 'monitores', tipo: 'query', enviar: true,
        query: '{\n  monitores {\n    id\n    nome\n    url\n    intervaloSegundos\n  }\n}'
      },
      {
        rotulo: 'monitores + checagens + incidentes', tipo: 'query', enviar: true,
        query: '{\n  monitores {\n    nome\n    url\n    ultimasChecagens(limite: 5) {\n      statusCode\n      tempoMs\n      sucesso\n      criadaEm\n    }\n    incidentes {\n      inicio\n      fim\n    }\n  }\n}'
      },
      {
        rotulo: 'criarMonitor', tipo: 'mutation',
        query: 'mutation {\n  criarMonitor(\n    nome: "Meu site"\n    url: "https://exemplo.com"\n    intervaloSegundos: 60\n  ) {\n    id\n    nome\n  }\n}'
      },
      {
        rotulo: 'checarAgora', tipo: 'mutation',
        query: 'mutation {\n  checarAgora(monitorId: 1) {\n    statusCode\n    tempoMs\n    sucesso\n    criadaEm\n  }\n}'
      },
      {
        rotulo: 'atualizarUrl', tipo: 'mutation',
        query: 'mutation {\n  atualizarUrl(id: 1, url: "https://novo-endereco.com") {\n    nome\n    url\n  }\n}'
      },
      {
        rotulo: 'removerMonitor', tipo: 'mutation',
        query: 'mutation {\n  removerMonitor(id: 1)\n}'
      },
      {
        rotulo: 'subscription (GraphiQL / ao vivo)', tipo: 'subscription',
        query: 'subscription {\n  incidenteMudou {\n    tipo\n    monitorId\n    monitorNome\n    momento\n  }\n}'
      }
    ];

    var caixaAtalhos = pegar('atalhos');
    ATALHOS.forEach(function (atalho) {
      var botao = document.createElement('button');
      botao.type = 'button';
      botao.className = 'sec mini';

      var etiqueta = document.createElement('span');
      etiqueta.className = 'm ' + atalho.tipo;
      etiqueta.textContent = atalho.tipo;
      botao.appendChild(etiqueta);
      botao.appendChild(document.createTextNode(' ' + atalho.rotulo));

      botao.addEventListener('click', function () {
        campoQuery.value = atalho.query;
        if (atalho.tipo === 'query' && atalho.enviar) {
          mostrarMensagem(msg, '', '');
          enviar();
        } else if (atalho.tipo === 'subscription') {
          mostrarMensagem(msg, '', 'Subscription preenchida — clique em Enviar para abrir por WebSocket (precisa de token).');
        } else {
          mostrarMensagem(msg, '', 'Mutation preenchida — revise e clique em Enviar.');
          campoQuery.focus();
        }
      });
      caixaAtalhos.appendChild(botao);
    });

    function mostrarResposta(httpStatus, tempo, corpo) {
      var rotulo = pegar('resp-status');
      rotulo.textContent = httpStatus ? httpStatus + ' OK' : 'erro de rede';
      rotulo.className = 'm ' + (httpStatus && httpStatus < 400 ? 'ok' : 'err');
      pegar('resp-tempo').textContent = tempo === null ? '' : tempo + ' ms';

      var texto = corpo ? corpo : '(sem corpo)';
      try { texto = JSON.stringify(JSON.parse(corpo), null, 2); } catch (e) { /* não é JSON */ }
      pegar('resp-corpo').textContent = texto;
      pegar('btn-copiar-resp').hidden = !corpo;
    }

    function copiarTexto(texto, botao) {
      if (!botao.dataset.rotulo) { botao.dataset.rotulo = botao.textContent; }
      function voltar() { setTimeout(function () { botao.textContent = botao.dataset.rotulo; }, 1500); }
      navigator.clipboard.writeText(texto).then(function () {
        botao.textContent = 'Copiado!';
        voltar();
      }).catch(function () {
        botao.textContent = 'Não foi possível copiar';
        voltar();
      });
    }

    pegar('btn-copiar-resp').addEventListener('click', function () {
      copiarTexto(pegar('resp-corpo').textContent, pegar('btn-copiar-resp'));
    });

    function enviar() {
      var consulta = campoQuery.value.trim();

      // Subscription não vai no POST: o GraphQL-over-HTTP responde seco
      // "Subscriptions are not supported on this transport." — o console
      // detecta a palavra-chave e abre um WebSocket em /ws (ver subAbrir).
      var ehSub = ehSubscription(consulta);

      if (subAtiva) {
        // O botão está como "Parar": clicar encerra a assinatura. Se o texto
        // mudou para OUTRA subscription, é uma segunda assinatura — encerra a
        // anterior e abre a nova no lugar (uma por vez).
        if (ehSub && consulta !== subConsulta) { subAbrir(consulta); } else { subParar(); }
        return;
      }

      if (ehSub) {
        subAbrir(consulta);
        return;
      }

      if (!consulta) {
        mostrarMensagem(msg, 'err', 'Escreva uma query primeiro.');
        return;
      }

      botaoEnviar.disabled = true;
      pegar('resp-status').textContent = 'enviando…';
      pegar('resp-status').className = 'm';
      mostrarMensagem(msg, '', '');
      var inicio = Date.now();

      // Token (se houver) vira header Authorization — sem ele a API responde
      // UNAUTHENTICATED nas queries/mutations privadas.
      var cabecalhos = { 'Content-Type': 'application/json', Accept: 'application/json' };
      var token = pegar('req-token').value.trim();
      if (token) { cabecalhos['Authorization'] = 'Bearer ' + token; }

      fetch('/graphql', {
        method: 'POST',
        headers: cabecalhos,
        body: JSON.stringify({ query: consulta })
      })
        .then(function (r) {
          return r.text().then(function (texto) {
            mostrarResposta(r.status, Date.now() - inicio, texto);
            // Erros do GraphQL vêm com HTTP 200 — conferimos o corpo
            try {
              var dados = JSON.parse(texto);
              if (dados.errors && dados.errors.length) {
                mostrarMensagem(msg, 'err', 'GraphQL: ' + dados.errors.map(function (e) { return e.message; }).join(' · '));
              } else if (dados.data) {
                mostrarMensagem(msg, 'ok', 'OK — data recebido.');
              }
            } catch (e) { /* corpo não é JSON: o selo de status já mostra */ }
          });
        })
        .catch(function () {
          mostrarResposta(0, null, 'Falha ao falar com a API.');
          mostrarMensagem(msg, 'err', 'Falha ao falar com a API.');
        })
        .then(function () {
          botaoEnviar.disabled = false;
        });
    }

    pegar('form-req').addEventListener('submit', function (evento) {
      evento.preventDefault();
      enviar();
    });

    // ---------- Subscription pelo console (via WebSocket) ----------
    // O POST /graphql não aceita subscription (o servidor responde "Subscriptions
    // are not supported on this transport."), então o console detecta a
    // palavra-chave e abre um socket próprio em /ws, com o mesmo protocolo
    // graphql-transport-ws da seção "Avisos em tempo real":
    //   connection_init (token) -> connection_ack -> subscribe -> next
    // Socket e estado são separados dos do "ao vivo" para as duas seções
    // conviverem sem se atropelar.
    var subWs = null;       // socket da assinatura do console
    var subAtiva = false;   // há assinatura em andamento (botão = "Parar")
    var subConsulta = '';   // query em execução (comparada para detectar troca)
    var subMotivo = null;   // por que o socket está fechando (lido no onclose)
    var subEventos = [];    // mensagens "next" — a mais nova fica no topo

    // Detecta o início de uma subscription: pula espaços e comentários # antes
    // da palavra-chave; o nome opcional da operação (`subscription MeuNome {`)
    // vem depois dela, então testar o começo do texto já basta.
    function ehSubscription(consulta) {
      var semComentario = String(consulta).replace(/#[^\n]*/g, ' ');
      return /^\s*subscription(?![A-Za-z0-9_])/.test(semComentario);
    }

    function subBotao(texto) { botaoEnviar.textContent = texto; }

    function subStatus(rotulo, classe, tempo) {
      pegar('resp-status').textContent = rotulo;
      pegar('resp-status').className = 'm' + (classe ? ' ' + classe : '');
      pegar('resp-tempo').textContent = tempo;
    }

    // Empilha um "next" no painel de resposta: usa textContent (não innerHTML),
    // então o JSON sai escapado por construção; no máximo 30, a mais nova no topo.
    function subEmpilhar(json) {
      subEventos.unshift(json);
      while (subEventos.length > 30) { subEventos.pop(); }
      pegar('resp-corpo').textContent = subEventos.join('\n\n──────────\n\n');
      pegar('btn-copiar-resp').hidden = false;
    }

    // Encerra a assinatura atual SEM tocar na UI — usado para fechar a anterior
    // antes de abrir outra. Os handlers são desligados primeiro para o onclose
    // do socket velho não sobrescrever a UI da assinatura nova.
    function subDerrubar() {
      subAtiva = false;
      subMotivo = null;
      if (!subWs) { return; }
      var antigo = subWs;
      subWs = null;
      antigo.onopen = antigo.onmessage = antigo.onclose = antigo.onerror = null;
      try { antigo.send(JSON.stringify({ type: 'complete', id: '1' })); } catch (e) { /* sem conexão */ }
      try { antigo.close(); } catch (e) { /* já fechando */ }
    }

    // Botão "Parar": envia `complete` e fecha o socket; a UI volta no onclose.
    function subParar() {
      if (!subWs) { subAtiva = false; subBotao('Enviar'); return; }
      subMotivo = 'parada';
      try { subWs.send(JSON.stringify({ type: 'complete', id: '1' })); } catch (e) { /* sem conexão */ }
      try { subWs.close(); } catch (e) { /* já fechando */ }
    }

    function subAbrir(consulta) {
      var token = campoToken.value.trim();
      if (!token) {
        mostrarMensagem(msg, 'err', 'Subscriptions exigem token: cole o token acima');
        campoToken.focus();
        return;
      }

      subDerrubar(); // uma por vez: encerra a assinatura anterior, se houver

      subConsulta = consulta;
      subEventos = [];
      subMotivo = null;
      subAtiva = true;
      subBotao('Parar');
      mostrarMensagem(msg, '', '');
      subStatus('conectando…', null, '');
      pegar('resp-corpo').textContent = 'Abrindo WebSocket em /ws…';
      pegar('btn-copiar-resp').hidden = true;

      var socket = new WebSocket(wsEndereco(), 'graphql-transport-ws');
      subWs = socket;

      socket.onopen = function () {
        // O token vai SÓ no payload do connection_init — nunca em URL, nunca
        // em log (aqui não há console.log nenhum).
        socket.send(JSON.stringify({
          type: 'connection_init',
          payload: { Authorization: 'Bearer ' + token }
        }));
      };

      socket.onmessage = function (evento) {
        if (subMotivo) { return; } // já está fechando: ignora mensagens tardias
        var m;
        try { m = JSON.parse(evento.data); } catch (e) { return; }

        if (m.type === 'connection_ack') {
          subStatus('WS aberto', 'ok', 'ouvindo…');
          socket.send(JSON.stringify({
            type: 'subscribe',
            id: '1',
            payload: { query: subConsulta }
          }));
          pegar('resp-corpo').textContent = 'Assinatura ativa — aguardando eventos…';
          mostrarMensagem(msg, 'ok', 'Subscription aberta — os eventos novos empilham no topo do painel (máx. 30).');
        } else if (m.type === 'next') {
          var json;
          try { json = JSON.stringify(m, null, 2); } catch (e) { json = String(evento.data); }
          subEmpilhar(json);
        } else if (m.type === 'connection_error') {
          var recusa = (m.payload && m.payload.message) || 'token ausente ou inválido';
          mostrarMensagem(msg, 'err', 'Subscription recusada: ' + recusa);
          subMotivo = 'recusada';
          try { socket.close(); } catch (e) { /* já fechando */ }
        } else if (m.type === 'error') {
          var falha = (m.payload && m.payload[0] && m.payload[0].message) || 'erro desconhecido';
          mostrarMensagem(msg, 'err', 'Erro na subscription: ' + falha);
          subMotivo = 'erro';
          try { socket.close(); } catch (e) { /* já fechando */ }
        } else if (m.type === 'complete') {
          subMotivo = 'encerrada'; // o servidor encerrou a assinatura
          try { socket.close(); } catch (e) { /* já fechando */ }
        }
      };

      socket.onclose = function () {
        var motivo = subMotivo;
        if (subWs === socket) { subWs = null; }
        subAtiva = false;
        subMotivo = null;
        subBotao('Enviar');
        if (motivo === 'parada') {
          subStatus('parada', '', '');
          mostrarMensagem(msg, 'ok', 'Subscription finalizada (complete enviado e WebSocket fechado).');
        } else if (motivo === 'recusada' || motivo === 'erro') {
          // a mensagem específica já foi mostrada em connection_error/error
          subStatus(motivo === 'recusada' ? 'recusada' : 'erro', 'err', '');
        } else if (motivo === 'encerrada') {
          subStatus('concluída', 'ok', '');
          mostrarMensagem(msg, 'ok', 'Subscription encerrada pelo servidor.');
        } else {
          subStatus('WS fechado', 'err', '');
          mostrarMensagem(msg, 'err', 'WebSocket da subscription encerrou de forma inesperada.');
        }
      };

      socket.onerror = function () {
        // onclose dispara em seguida e cuida da UI
      };
    }

    // ---------- Ao vivo: subscription via WebSocket ----------
    // Protocolo graphql-transport-ws (o DO fala à mão):
    //   connection_init -> connection_ack -> subscribe -> next (eventos)
    var ws = null;
    var wsPonto = pegar('ws-dot');
    var wsInfo = pegar('ws-info');
    var wsLog = pegar('ws-log');
    var botaoWs = pegar('btn-ws');

    function wsEstado(classe, texto, rotuloBotao) {
      wsPonto.className = 'dot' + (classe ? ' ' + classe : '');
      wsInfo.textContent = texto;
      botaoWs.textContent = rotuloBotao;
    }

    function wsAdicionarLinha(html) {
      var vazio = wsLog.querySelector('.vazio');
      if (vazio) { vazio.remove(); }
      var li = document.createElement('li');
      li.innerHTML = html;
      wsLog.insertBefore(li, wsLog.firstChild);
      while (wsLog.children.length > 30) { wsLog.removeChild(wsLog.lastChild); }
    }

    function wsEscapar(texto) {
      return String(texto).replace(/[&<>"]/g, function (c) {
        return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c];
      });
    }

    function wsConectar() {
      ws = new WebSocket(wsEndereco(), 'graphql-transport-ws');
      wsEstado('busy', 'conectando…', 'Desconectar');

      ws.onopen = function () {
        // Token no payload do connection_init (o Durable Object valida antes
        // de aceitar o subscribe) — mesmo token do campo do console.
        var init = { type: 'connection_init' };
        var tk = pegar('req-token').value.trim();
        if (tk) { init.payload = { Authorization: 'Bearer ' + tk }; }
        ws.send(JSON.stringify(init));
      };

      ws.onmessage = function (evento) {
        var msg;
        try { msg = JSON.parse(evento.data); } catch (e) { return; }

        if (msg.type === 'connection_ack') {
          wsEstado('on', 'ouvindo eventos', 'Desconectar');
          ws.send(JSON.stringify({
            type: 'subscribe',
            id: '1',
            payload: { query: 'subscription { incidenteMudou { tipo monitorId monitorNome momento } }' }
          }));
          wsAdicionarLinha('<span class="hora">' + new Date().toLocaleTimeString() +
            '</span> Conectado — subscription <code>incidenteMudou</code> ativa.');
        } else if (msg.type === 'next') {
          var ev = msg.payload && msg.payload.data && msg.payload.data.incidenteMudou;
          if (!ev) { return; }
          var aberto = ev.tipo === 'ABERTO';
          wsAdicionarLinha(
            '<span class="hora">' + wsEscapar(ev.momento) + '</span>' +
            '<span class="m ' + (aberto ? 'err' : 'ok') + '">' + wsEscapar(ev.tipo) + '</span>' +
            '<strong>' + wsEscapar(ev.monitorNome) + '</strong>' +
            '<span class="tag">monitor #' + Number(ev.monitorId) + '</span>'
          );
        } else if (msg.type === 'connection_error') {
          var txt = (msg.payload && msg.payload.message) || 'token ausente ou inválido';
          wsEstado('', 'recusado', 'Conectar');
          wsAdicionarLinha('<span class="m err">connection_error</span> ' + wsEscapar(txt) +
            ' — cole o token no console antes de conectar.');
          try { ws.close(); } catch (e) { /* já fechando */ }
        } else if (msg.type === 'error') {
          var textoErro = (msg.payload && msg.payload[0] && msg.payload[0].message) || 'erro';
          wsAdicionarLinha('<span class="m err">erro</span> ' + wsEscapar(textoErro));
        }
      };

      ws.onclose = function () {
        ws = null;
        wsEstado('', 'desconectado', 'Conectar');
      };

      ws.onerror = function () {
        // onclose dispara em seguida e cuida da UI
      };
    }

    botaoWs.addEventListener('click', function () {
      if (ws) {
        try { ws.close(); } catch (e) { /* já fechando */ }
      } else {
        wsConectar();
      }
    });
  })();
</script>
</body>
</html>
"##;
