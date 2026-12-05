import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { temporary } from '../workflow';
const repo = resolve(import.meta.dir, '../..');
const ci = Bun.YAML.parse(readFileSync(join(repo, '.github/workflows/ci.yml'), 'utf8')) as any;
const release = Bun.YAML.parse(readFileSync(join(repo, '.github/workflows/release.yml'), 'utf8')) as any;

test('actual aggregate command fails closed for every non-success prerequisite', () => {
  const step = ci.jobs.verify.steps.find((step: any) => step.name === 'Require every prerequisite');
  temporary(directory => {
    for (const result of ['failure', 'cancelled', 'skipped', 'success']) {
      const results = Object.fromEntries(ci.jobs.verify.needs.map((name: string) => [name, { result: name === 'rust' ? result : 'success' }]));
      const process = Bun.spawnSync(['bash', '-e', '-c', step.run], { cwd: repo, env: { ...Bun.env, RESULTS: JSON.stringify(results), RUNNER_TEMP: directory }, stdout: 'pipe', stderr: 'pipe' });
      expect(process.exitCode).toBe(result === 'success' ? 0 : 1);
    }
  });
});

test('workflow actions are immutable and publication authority is isolated', () => {
  for (const workflow of [ci, release]) {
    for (const job of Object.values(workflow.jobs) as any[]) {
      expect(job['timeout-minutes']).toBeGreaterThan(0);
      for (const step of job.steps ?? []) {
        if (step.uses) expect(step.uses).toMatch(/@[a-f0-9]{40}$/);
        if (step.uses?.startsWith('actions/checkout@')) expect(step.with['persist-credentials']).toBe(false);
      }
    }
  }
  expect(ci.permissions).toEqual({ contents: 'read' });
  expect(release.jobs.publish.environment).toBe('release');
  expect(release.jobs.publish.if).toBe('inputs.publish');
  expect(release.on.workflow_dispatch.inputs.publish.default).toBe(false);
  expect(release.jobs.publish.needs).toContain('package');
  expect(release.concurrency['cancel-in-progress']).toBe(false);
});

test('scoped uploads from the hidden build directory explicitly include their outputs', () => {
  for (const workflow of [ci, release]) {
    for (const job of Object.values(workflow.jobs) as any[]) {
      for (const step of job.steps ?? []) {
        if (step.uses?.startsWith('actions/upload-artifact@') && step.with.path.startsWith('.artifacts/')) {
          expect(step.with['include-hidden-files']).toBe(true);
          expect(step.with.path).toMatch(/^\.artifacts\/(?:ci\.log|rehearsal-\*\/\*|release\/\*)$/);
        }
      }
    }
  }
});
