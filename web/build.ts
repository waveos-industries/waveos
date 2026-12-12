import { transformSync } from '@babel/core';
import { mkdir, copyFile, cp } from 'node:fs/promises';

const args = process.argv.slice(2);
if (args.length && (args.length !== 2 || args[0] !== '--outdir' || !args[1]))
  throw new Error('Usage: build.ts [--outdir PATH]');
const outdir = args[1] ?? new URL('../crates/wave-daemon/assets/', import.meta.url).pathname;
await mkdir(outdir, { recursive: true });
const result = await Bun.build({
  entrypoints: ['./src/main.tsx'],
  outdir,
  naming: 'app.[ext]',
  target: 'browser',
  minify: true,
  external: ['/fonts/*'],
  define: { 'process.env.NODE_ENV': '"production"' },
  plugins: [
    {
      name: 'react-compiler',
      setup(build) {
        build.onLoad({ filter: /\.tsx$/ }, async ({ path }) => {
          const source = await Bun.file(path).text();
          const result = transformSync(source, {
            filename: path,
            parserOpts: { plugins: ['typescript', 'jsx'] },
            plugins: [['babel-plugin-react-compiler', {}]],
            configFile: false,
            babelrc: false,
          });
          return { contents: result?.code ?? source, loader: 'tsx' };
        });
      },
    },
  ],
});
if (!result.success) {
  for (const log of result.logs) console.error(log);
  process.exit(1);
}
await copyFile('./index.html', `${outdir}/index.html`);
await cp('./src/fonts', `${outdir}/fonts`, { recursive: true });
console.log(`Built ${result.outputs.length} assets into ${outdir}`);
