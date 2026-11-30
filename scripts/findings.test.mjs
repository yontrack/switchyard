// Tests for scripts/findings.mjs. Run with: node --test scripts/*.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fromCodeqlAlerts, fromGitleaks, fromCargoDeny, chmlFromNpmAudit } from './findings.mjs';

const FIELDS = new Set(['externalId', 'location', 'severity', 'title', 'rawSeverity', 'url']);
const SEVERITIES = new Set(['CRITICAL', 'HIGH', 'MEDIUM', 'LOW', 'UNKNOWN']);

function assertNeutral(report, kind) {
  assert.deepEqual(Object.keys(report).sort(), ['findings', 'kind', 'scanner']);
  assert.equal(report.kind, kind);
  for (const f of report.findings) {
    for (const k of Object.keys(f)) assert.ok(FIELDS.has(k), `unknown field ${k}`);
    assert.ok(SEVERITIES.has(f.severity), f.severity);
    for (const k of ['externalId', 'location', 'title']) assert.equal(typeof f[k], 'string');
  }
}

test('code scanning alerts keep their security severity', () => {
  const report = fromCodeqlAlerts([
    {
      number: 7,
      state: 'open',
      html_url: 'https://github.com/o/r/security/code-scanning/7',
      rule: { id: 'rust/sql-injection', severity: 'error', security_severity_level: 'critical', description: 'SQL injection' },
      most_recent_instance: { location: { path: 'core/src/a.rs', start_line: 12 } },
    },
    {
      number: 8,
      rule: { id: 'js/unused', severity: 'warning', description: 'Unused variable' },
      most_recent_instance: { location: { path: 'ui/src/b.ts', start_line: 3 } },
    },
    { number: 9, state: 'dismissed', rule: { id: 'x', security_severity_level: 'high' } },
  ]);
  assertNeutral(report, 'CODE');
  assert.equal(report.findings.length, 2);
  assert.deepEqual(report.findings[0], {
    externalId: 'rust/sql-injection#7',
    location: 'core/src/a.rs:12',
    severity: 'CRITICAL',
    title: 'SQL injection',
    rawSeverity: 'critical',
    url: 'https://github.com/o/r/security/code-scanning/7',
  });
  assert.equal(report.findings[1].severity, 'LOW');
});

test('no alert gives an empty report', () => {
  const report = fromCodeqlAlerts([]);
  assertNeutral(report, 'CODE');
  assert.deepEqual(report.findings, []);
});

test('a gitleaks leak is a HIGH secret finding', () => {
  const report = fromGitleaks([
    { Description: 'AWS key', File: 'a.txt', StartLine: 4, Commit: 'abc', RuleID: 'aws-access-token', Fingerprint: 'abc:a.txt:aws-access-token:4', Secret: 'REDACTED' },
  ]);
  assertNeutral(report, 'SECRETS');
  assert.deepEqual(report.findings[0], {
    externalId: 'abc:a.txt:aws-access-token:4',
    location: 'a.txt:4',
    severity: 'HIGH',
    title: 'AWS key',
    rawSeverity: 'aws-access-token',
  });
});

test('cargo-deny errors are findings, warnings and the summary are not', () => {
  const lines = [
    '{"fields":{"code":"duplicate","graphs":[{"Krate":{"name":"base64","version":"0.21.7"}}],"message":"found 2 duplicate entries","severity":"warning"},"type":"diagnostic"}',
    '{"fields":{"advisory":{"id":"RUSTSEC-2026-0001","title":"Use after free","url":"https://rustsec.org/advisories/RUSTSEC-2026-0001"},"code":"vulnerability","graphs":[{"Krate":{"name":"time","version":"0.3.1"}}],"message":"Use after free","severity":"error"},"type":"diagnostic"}',
    '{"fields":{"code":"rejected","graphs":[{"Krate":{"name":"gpl-crate","version":"1.0.0"}}],"message":"failed to satisfy license requirements","severity":"error"},"type":"diagnostic"}',
    'not json',
    '{"fields":{"advisories":{"errors":1}},"type":"summary"}',
  ].join('\n');
  const report = fromCargoDeny(lines);
  assertNeutral(report, 'DEPENDENCIES');
  assert.equal(report.findings.length, 2);
  assert.deepEqual(report.findings[0], {
    externalId: 'RUSTSEC-2026-0001:time@0.3.1',
    location: 'time@0.3.1',
    severity: 'HIGH',
    title: 'Use after free',
    rawSeverity: 'vulnerability',
    url: 'https://rustsec.org/advisories/RUSTSEC-2026-0001',
  });
  assert.equal(report.findings[1].externalId, 'rejected:gpl-crate@1.0.0');
});

test('npm audit counts are summed across trees, moderate as medium and info as low', () => {
  const a = { metadata: { vulnerabilities: { info: 1, low: 2, moderate: 3, high: 0, critical: 0, total: 6 } } };
  const b = { metadata: { vulnerabilities: { info: 0, low: 1, moderate: 0, high: 1, critical: 2, total: 4 } } };
  assert.deepEqual(chmlFromNpmAudit([a, b]), { critical: 2, high: 1, medium: 3, low: 4 });
  assert.deepEqual(chmlFromNpmAudit([{}]), { critical: 0, high: 0, medium: 0, low: 0 });
});
