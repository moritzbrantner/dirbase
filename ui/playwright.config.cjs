const { defineConfig } = require('@playwright/test');

const port = Number(process.env.E2E_PORT ?? 4510);
const baseURL = `http://127.0.0.1:${port}`;

module.exports = defineConfig({
  testDir: './e2e',
  testMatch: '**/*.spec.cjs',
  workers: 1,
  timeout: 60_000,
  use: {
    baseURL
  },
  webServer: {
    command:
      `bash -lc 'cd ui && bun run build && cd .. && tmpdir=$(mktemp -d) && cp ./ui/e2e/fixtures/* "$tmpdir"/ && cargo run -- --folder "$tmpdir" --bind 127.0.0.1:${port}'`,
    cwd: '..',
    url: baseURL,
    reuseExistingServer: false,
    timeout: 120_000
  }
});
