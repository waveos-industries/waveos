import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { temporary } from '../workflow';
const repo = resolve(import.meta.dir, '../..');
const ci = Bun.YAML.parse(readFileSync(join(repo, '.github/workflows/ci.yml'), 'utf8')) as any;
const audit = Bun.YAML.parse(
  readFileSync(join(repo, '.github/workflows/audit.yml'), 'utf8')
) as any;
const release = Bun.YAML.parse(
  readFileSync(join(repo, '.github/workflows/release.yml'), 'utf8')
) as any;

test('actual aggregate command fails closed for every non-success prerequisite', () => {
  const step = ci.jobs.verify.steps.find((step: any) => step.name === 'Require every prerequisite');
  temporary(directory => {
    for (const result of ['failure', 'cancelled', 'skipped', 'success']) {
      const results = Object.fromEntries(
        ci.jobs.verify.needs.map((name: string) => [
          name,
          { result: name === 'rust' ? result : 'success' },
        ])
      );
      const process = Bun.spawnSync(['bash', '-e', '-c', step.run], {
        cwd: repo,
        env: { ...Bun.env, RESULTS: JSON.stringify(results), RUNNER_TEMP: directory },
        stdout: 'pipe',
        stderr: 'pipe',
      });
      expect(process.exitCode).toBe(result === 'success' ? 0 : 1);
    }
  });
});

test('workflow actions are immutable and publication authority is isolated', () => {
  for (const workflow of [ci, release, audit]) {
    for (const job of Object.values(workflow.jobs) as any[]) {
      expect(job['timeout-minutes']).toBeGreaterThan(0);
      for (const step of job.steps ?? []) {
        if (step.uses && !step.uses.startsWith('./')) expect(step.uses).toMatch(/@[a-f0-9]{40}$/);
        if (step.uses?.startsWith('actions/checkout@'))
          expect(step.with['persist-credentials']).toBe(false);
      }
    }
  }
  const setup = Bun.YAML.parse(
    readFileSync(join(repo, '.github/actions/setup-auditors/action.yml'), 'utf8')
  ) as any;
  for (const step of setup.runs.steps) if (step.uses) expect(step.uses).toMatch(/@[a-f0-9]{40}$/);
  expect(ci.permissions).toEqual({ contents: 'read' });
  expect(release.jobs.publish.environment).toBe('release');
  expect(release.jobs.publish.if).toBe('inputs.publish');
  expect(release.on.workflow_dispatch.inputs.publish.default).toBe(false);
  expect(release.jobs.publish.needs).toContain('package');
  expect(release.concurrency['cancel-in-progress']).toBe(false);
});

test('scoped uploads from the hidden build directory explicitly include their outputs', () => {
  for (const workflow of [ci, release, audit]) {
    for (const job of Object.values(workflow.jobs) as any[]) {
      for (const step of job.steps ?? []) {
        if (
          step.uses?.startsWith('actions/upload-artifact@') &&
          step.with.path.startsWith('.artifacts/')
        ) {
          expect(step.with['include-hidden-files']).toBe(true);
          expect(step.with.path).toMatch(
            /^\.artifacts\/(?:ci\.log|rehearsal-\*\/\*|release\/\*|security-(?:audit|remediation)\/\*)$/
          );
        }
      }
    }
  }
});

test('scheduled repair does not execute dependency code with repository write permission', () => {
  expect(audit.on.schedule).toHaveLength(1);
  expect(audit.on.pull_request_target).toBeUndefined();
  expect(audit.permissions).toEqual({ contents: 'read' });
  expect(audit.jobs.audit.permissions).toBeUndefined();
  expect(audit.jobs.repair.permissions).toBeUndefined();
  expect(audit.jobs.propose.permissions).toEqual({
    contents: 'write',
    'pull-requests': 'write',
    actions: 'write',
  });
  expect(audit.jobs.propose.if).toContain('always()');
  expect(audit.jobs.propose.if).toContain("needs.repair.result == 'success'");
  expect(audit.jobs.propose.if).toContain("needs.repair.outputs.changed == 'true'");
  expect(audit.jobs.propose.if).toContain("github.ref == 'refs/heads/main'");
  expect(
    audit.jobs.propose.steps.filter((step: any) => step.run).map((step: any) => step.run)
  ).toEqual(['bun scripts/security-audit.ts publish']);
});
