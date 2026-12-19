# 14 — Interface

## Princípios

A interface foi desenhada para parecer um aplicativo nativo do macOS, não uma página web genérica. Referências: Arc, Linear, Raycast e o próprio macOS.

- fundo escuro com gradientes radiais discretos;
- painéis com borda de 1 px, blur e sombra suave;
- tipografia do sistema (`-apple-system`, `SF Pro`);
- acento violeta (`#6f6ff2`);
- estados com cores semânticas;
- animações curtas e respeitando `prefers-reduced-motion`.

## Design tokens

Definidos em `extension/src/style.css` com Tailwind CSS 4 (`@theme`):

| Token | Uso |
| --- | --- |
| `ink-950` … `ink-500` | Fundos e bordas |
| `mist-100` … `mist-600` | Texto |
| `accent-400/500/600` | Ações primárias e destaque |
| `success-400`, `warning-400`, `danger-400` | Estados |
| `--font-sans` | Texto do sistema |
| `--font-mono` | Caminhos, URLs e códigos |

Componentes utilitários:

- `.vd-panel`, `.vd-panel-subtle`
- `.vd-btn-primary`, `.vd-btn-ghost`, `.vd-btn-icon`, `.vd-btn-danger`
- `.vd-input`, `.vd-select`, `.vd-label`
- `.vd-chip`, `.vd-chip-accent`, `.vd-chip-success`, `.vd-chip-warning`, `.vd-chip-danger`
- `.vd-scroll`, `.vd-divider`, `.vd-spinner`, `.vd-shimmer`
- animações `.vd-fade-in`, `.vd-slide-up`

## Popup

- Tamanho fixo: 420 × 600 px (`body.popup-root`).
- Cabeçalho com marca, status de conexão e atalho para o gerenciador.
- Conteúdo em coluna com scroll customizado.
- Rodapé com versão ou toast temporário.

Blocos:

1. aviso de conexão (quando desconectado);
2. página atual;
3. fontes detectadas;
4. URL manual;
5. análise (carregando, erro ou resultado);
6. downloads recentes.

Estados visuais:

- **Carregando análise:** spinner + texto “Consultando o yt-dlp…”.
- **Erro:** painel com borda vermelha, mensagem e dica.
- **DRM:** aviso vermelho e botão de download desabilitado.
- **Sucesso:** toast verde por 5 s.
- **Vazio:** estado com ícone e orientação.

## Gerenciador

Página em tamanho de janela, acessível em `manager.html`.

- Barra lateral de 228 px com navegação e status do host.
- Cabeçalho com título, descrição e botão atualizar.
- Conteúdo com largura máxima confortável e scroll independente.

### Downloads

Quatro cartões de estatística e três partições:

1. **Retomar ou reiniciar** (`paused`, `interrupted`, `restart_required`): mostra o motivo real (`resumeReason`/`error`) e oferece **Retomar** somente quando `resumeSupported !== false`, além de **Reiniciar** e **Remover**.
2. **Fila e downloads ativos** (`queued`, `preparing`, `downloading`, `processing`, `resuming`): progresso, velocidade e ETA reais; oferece **Pausar** e **Cancelar**.
3. **Histórico desta sessão** (`completed`, `failed`, `cancelled`): **Mostrar** (arquivo concluído), **Reiniciar** e **Remover**.

`DownloadCard` não inventa progresso: downloads parados mostram bytes já baixados e a tentativa (`attempt`), sem velocidade/ETA. O chip de estado usa os rótulos de `format.ts` (`Pausado`, `Interrompido`, `Precisa reiniciar`, `Retomando` etc.).

### Histórico

Lista compacta com:

- ícone de vídeo/áudio;
- título e chip de estado;
- caminho ou URL truncados no meio;
- tamanho e data;
- ações de Finder/Explorer e remoção em dois cliques.

O histórico completo (`GET_HISTORY`) é separado dos downloads vivos; entradas finais antigas permanecem mesmo quando o host não as devolve em `GET_DOWNLOAD_STATUS`.

### Configurações

Formulário em painéis:

- armazenamento;
- binários;
- padrões;
- diagnóstico.

Feedback de “alterações não salvas” e mensagens de sucesso/erro.

### Sobre

Cartões de versão, plataforma, dependências, limites conhecidos e códigos de erro.

## Componentes Vue

| Componente | Papel |
| --- | --- |
| `Icon.vue` | Ícones SVG inline via `icons.ts` |
| `ProgressBar.vue` | Barra acessível com `role="progressbar"` |
| `ConnectionBadge.vue` | Chip clicável de conexão |
| `DownloadCard.vue` | Cartão de download com ações |
| `EmptyState.vue` | Estado vazio reutilizável |
| `SourceList.vue` | Lista de fontes detectadas no popup |

## Acessibilidade

- `aria-hidden` nos ícones decorativos;
- `role="progressbar"` com valores mínimo, máximo e atual;
- botões com `title` descritivo;
- contraste alto entre texto e fundo;
- foco visível padrão do navegador;
- `prefers-reduced-motion` desativa animações;
- formulários com `<label for>`.

Limitações:

- Não há navegação por teclado testada além do padrão do navegador.
- Não há auditoria formal de contraste (WCAG).
- Toasts não usam `aria-live` nesta versão.

## Responsividade

O gerenciador usa grid com breakpoints (`sm`, `lg`) para os cartões e formulários. O popup tem tamanho fixo por natureza do Chrome.

## O que não existe

- Tema claro.
- Internacionalização; todos os textos estão em pt-BR.
- Capturas de tela automatizadas ou testes visuais.
- Animações de transição entre views do gerenciador.
