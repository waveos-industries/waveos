import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import ts from 'typescript';

const web = join(import.meta.dir, '..');
const daemon = join(web, '../crates/wave-daemon/src/web/mod.rs');
const PARAM = '\u0000';

type Route = { method: string; segments: string[] };

function daemonRoutes() {
  const source = readFileSync(daemon, 'utf8');
  const routes: Route[] = [];
  for (const chunk of source.split('.route(').slice(1)) {
    const path = /^\s*"([^"]+)"/.exec(chunk)?.[1];
    if (!path?.startsWith('/api/')) continue;
    const segments = path
      .slice(5)
      .split('/')
      .map(segment => (/^\{.+\}$/.test(segment) ? PARAM : segment));
    for (const [, method] of chunk.matchAll(/\b(get|post|put|delete|patch)\(/g))
      routes.push({ method: method.toUpperCase(), segments });
  }
  return routes;
}

function program() {
  const config = ts.readConfigFile(join(web, 'tsconfig.json'), ts.sys.readFile).config;
  const parsed = ts.parseJsonConfigFileContent(config, ts.sys, web);
  return ts.createProgram(parsed.fileNames, parsed.options);
}

function literals(checker: ts.TypeChecker, node: ts.Expression): string[] | null {
  const type = checker.getTypeAtLocation(node);
  const parts = type.isUnion() ? type.types : [type];
  if (parts.every(part => part.isStringLiteral()))
    return parts.map(part => (part as ts.StringLiteralType).value);
  return null;
}

function paths(checker: ts.TypeChecker, node: ts.Expression): string[] {
  if (ts.isParenthesizedExpression(node)) return paths(checker, node.expression);
  if (ts.isConditionalExpression(node))
    return [...paths(checker, node.whenTrue), ...paths(checker, node.whenFalse)];
  if (ts.isStringLiteralLike(node)) return [node.text];
  if (ts.isTemplateExpression(node)) {
    let results = [node.head.text];
    for (const span of node.templateSpans) {
      const values = literals(checker, span.expression) ?? [PARAM];
      results = results.flatMap(prefix => values.map(value => prefix + value + span.literal.text));
    }
    return results;
  }
  return literals(checker, node) ?? [PARAM];
}

function requests(
  checker: ts.TypeChecker,
  target: ts.Expression,
  verb: ts.Expression | undefined
): [string, string][] {
  if (
    verb &&
    ts.isConditionalExpression(target) &&
    ts.isConditionalExpression(verb) &&
    target.condition.getText() === verb.condition.getText()
  )
    return [
      ...requests(checker, target.whenTrue, verb.whenTrue),
      ...requests(checker, target.whenFalse, verb.whenFalse),
    ];
  const methods = verb ? paths(checker, verb) : ['GET'];
  return paths(checker, target).flatMap(path =>
    methods.map(method => [path, method] as [string, string])
  );
}

function normalize(path: string) {
  const bare = path.replace(/^\/api\//, '').split('?')[0];
  const segments = bare.split('/');
  const cut = segments.findIndex(segment => segment.includes(PARAM) && segment !== PARAM);
  const kept = cut === -1 ? segments : segments.slice(0, cut + 1);
  return kept.map(segment =>
    segment.includes(PARAM) ? segment.split(PARAM)[0] || PARAM : segment
  );
}

function frontendCalls() {
  const built = program();
  const checker = built.getTypeChecker();
  const calls: { where: string; method: string; segments: string[] }[] = [];
  for (const file of built.getSourceFiles()) {
    if (!file.fileName.startsWith(join(web, 'src'))) continue;
    const visit = (node: ts.Node): void => {
      const where = `${file.fileName.slice(web.length + 1)}:${file.getLineAndCharacterOfPosition(node.getStart()).line + 1}`;
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression)) {
        const name = node.expression.text;
        const [target, verb] = node.arguments;
        if ((name === 'api' || name === 'useResource') && target) {
          for (const [path, method] of requests(checker, target, name === 'api' ? verb : undefined))
            calls.push({ where, method, segments: normalize(path) });
        }
      } else if (ts.isStringLiteralLike(node) || ts.isTemplateHead(node)) {
        if (node.text.startsWith('/api/'))
          calls.push({ where, method: 'GET', segments: normalize(node.text) });
      }
      ts.forEachChild(node, visit);
    };
    visit(file);
  }
  return calls;
}

function matches(route: Route, method: string, segments: string[]) {
  return (
    route.method === method &&
    segments.length === route.segments.length &&
    segments.every(
      (segment, index) => segment === route.segments[index] || route.segments[index] === PARAM
    )
  );
}

describe('frontend API calls', () => {
  test('every call matches a daemon route and method', () => {
    const routes = daemonRoutes();
    const calls = frontendCalls();
    expect(routes.length).toBeGreaterThan(50);
    expect(calls.length).toBeGreaterThan(50);
    const missing = calls
      .filter(call => call.segments[0] !== PARAM && call.segments[0] !== '')
      .filter(call => !routes.some(route => matches(route, call.method, call.segments)))
      .map(
        call =>
          `${call.where} ${call.method} /api/${call.segments.join('/').replaceAll(PARAM, '{}')}`
      );
    expect(missing).toEqual([]);
  });
});
