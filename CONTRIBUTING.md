# Contribuindo

Obrigado por querer melhorar o Vydra. O projeto é pessoal e ainda está em evolução; mudanças pequenas e bem explicadas são mais fáceis de revisar.

## Antes de começar

- Abra uma issue para discutir mudanças maiores.
- Não envie URLs privadas, cookies, credenciais, configurações pessoais ou arquivos baixados.
- Não proponha bypass de DRM, paywalls, login ou controles de acesso.

## Desenvolvimento

A branch de trabalho é `development`. `main` é reservada para versões estáveis.

```bash
git clone https://github.com/PedroVinicins/vydra.git
cd vydra
git switch development
git switch -c feat/minha-mudanca
```

Abra pull request apontando para `development`, descrevendo comportamento anterior/novo, testes executados e limitações relevantes.

## Verificações locais

```bash
cd extension
npm ci
npm run build
npm test

cd ../native
cargo fmt --check
cargo check
cargo test
```

Smoke tests são opcionais para contribuições que não alterem protocolo, processos, fila ou downloads. O teste `smoke-test.py` acessa a rede e baixa um arquivo de teste.

## Convenções

- Preserve pt-BR na interface e na documentação existentes.
- Mantenha TypeScript e Rust tipados; não esconda erros de build/teste.
- Não use shell para executar yt-dlp ou FFmpeg; use argumentos separados e valide novas opções.
- Atualize testes e documentação junto do comportamento.
- Evite adicionar dependências sem necessidade clara.

## Processo de release

1. Faça merge das mudanças aprovadas em `development`.
2. Atualize as versões para o mesmo `X.Y.Z` em:
   - `extension/package.json`;
   - `extension/public/manifest.json`;
   - `native/Cargo.toml`.
3. Atualize `CHANGELOG.md` e confirme os testes.
4. Integre `development` em `main`.
5. Crie e publique uma tag anotada a partir de `main`:

   ```bash
   git switch main
   git pull --ff-only origin main
   git merge --ff-only development
   git tag -a vX.Y.Z -m "Vydra vX.Y.Z"
   git push origin main
   git push origin vX.Y.Z
   ```

6. O workflow `.github/workflows/release.yml` verifica versões/testes, cria os pacotes da extensão e do host macOS universal e publica o GitHub Release. Se a ação falhar, corrija e publique uma nova tag; não mova uma tag já publicada.

Use SemVer: patch para correções compatíveis, minor para funcionalidades compatíveis e major para mudanças incompatíveis.
