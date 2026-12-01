import { join } from 'node:path';

import { build } from 'esbuild';

// Cargo's build script sets DIRBASE_UI_OUT_DIR to its OUT_DIR, which the Rust
// server embeds. Standalone UI builds (e2e, local inspection) write to dist/.
const outDir = process.env.DIRBASE_UI_OUT_DIR ?? 'dist';

await build({
  entryPoints: ['src/main.tsx'],
  bundle: true,
  outfile: join(outDir, 'overview.js'),
  format: 'esm',
  platform: 'browser',
  target: 'es2022',
  sourcemap: false,
  minify: true,
  loader: {
    '.svg': 'dataurl'
  }
});
